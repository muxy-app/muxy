pub(in crate::model) mod panel_sessions;
mod panels;
mod popover;
mod results;
mod sidebar;

use std::collections::HashMap;
use std::rc::Rc;

use muxy_app_core::{
    PaneContent, PaneId, Tab,
    webview::{ModalOptions, ModalResult, WebviewDescriptor},
};
use muxy_core::capability::Feature;
use muxy_ui::runtime::{self, Color, Context, Entity, Subscription, Window};
use muxy_ui::task::then;
use muxy_ui::webview::Cover;
use muxy_ui::webview::assets::Source;
use serde_json::{Value, json};

use super::AppModel;
use crate::views::{
    overlays::Overlay,
    webview::{Page, Request, SurfaceEvent, SurfaceKind, Webview},
};

struct Registered {
    source: Source,
    title: String,
}

pub(crate) struct Surface {
    pub view: Entity<Webview>,
    kind: String,
    subscription: Subscription,
}

pub(crate) struct Modal {
    pub id: String,
    pub surface: Surface,
    pub options: ModalOptions,
    result: ModalResult,
    completion: async_channel::Sender<Value>,
    closing: bool,
    opener: Option<runtime::WeakEntity<Webview>>,
}

impl Drop for Modal {
    fn drop(&mut self) {
        if let Some(result) = self.result.complete(Value::Null) {
            let _ = self.completion.try_send(result);
        }
    }
}

type Occlusion = (Option<runtime::EntityId>, Cover);
type Grip = (
    Option<runtime::EntityId>,
    runtime::Bounds<runtime::Pixels>,
    runtime::CursorStyle,
);

struct Target {
    pane: Option<PaneId>,
    panel: Option<muxy_ui::panel::PanelId>,
    modal: bool,
    popover: bool,
}

#[derive(Default)]
pub(crate) struct Webviews {
    registered: HashMap<(String, String), Registered>,
    pub panes: HashMap<PaneId, Surface>,
    pub modal: Option<Modal>,
    pub panels: std::collections::BTreeMap<muxy_ui::panel::PanelId, panels::Panel>,
    registered_panels: HashMap<(String, String), panels::Definition>,
    pub(in crate::model) panel_sessions: panel_sessions::PanelSessions,
    pub panel_size: panels::PanelSize,
    pub area: runtime::Size<f32>,
    pub popover: Option<popover::Popover>,
    pub sidebar: Option<sidebar::SidebarSurface>,
    sidebar_failure: Option<(String, String)>,
    pub occlusions: Rc<std::cell::RefCell<Vec<Occlusion>>>,
    grips: Rc<std::cell::RefCell<Vec<Grip>>>,
    results: results::Results,
    sequence: u64,
    close_sequence: u64,
    restore_focus: Option<runtime::WeakEntity<Webview>>,
}

fn page_subscription(
    view: &Entity<Webview>,
    window: &mut Window,
    cx: &mut Context<AppModel>,
) -> Subscription {
    cx.subscribe_in(view, window, |model, view, event, window, cx| match event {
        SurfaceEvent::Request(request) => {
            model.webview_request(view, request, window, cx);
        }
        SurfaceEvent::Navigated => model.forget_expired_calls(cx),
        SurfaceEvent::Escape => model.webview_escape(view.read(cx).kind, cx),
        SurfaceEvent::Shortcut(key) => {
            dispatch_shortcut(key.clone(), window, cx);
        }
    })
}

impl AppModel {
    pub(crate) fn sync_webviews(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_extension_sidebar(window, cx);
        let descriptors = self.ensure_webview_panes(window, cx);
        let visible = self.visible_panes();
        if self.overlay.is_none()
            && let Some(view) = self
                .webviews
                .restore_focus
                .take()
                .and_then(|view| view.upgrade())
        {
            let live =
                self.webviews
                    .panes
                    .iter()
                    .any(|(id, surface)| visible.contains(id) && surface.view == view)
                    || self.webviews.panels.iter().any(|(id, panel)| {
                        self.webview_panel_shown(id) && panel.surface.view == view
                    });
            if live {
                self.focus_owner
                    .place(&view.read(cx).focus.clone(), window, cx);
            }
        }
        self.webviews.occlusions.borrow_mut().clear();
        self.webviews.grips.borrow_mut().clear();
        let coverage = self.coverage();
        let blocked = coverage.hides_webviews();
        let resizing = self.resizing_surfaces(window, cx);
        self.spinners.set_blocked(self.spinners_hidden(window, cx));
        let shortcuts = self.webview_shortcuts();
        self.present_page_panes(&descriptors, blocked, resizing, window, cx);
        self.sync_webview_panels(blocked, resizing, window, cx);
        self.sync_extension_surfaces(&shortcuts, coverage, resizing, window, cx);
        if let Some(modal) = &self.webviews.modal
            && let Err(error) = modal.surface.view.read(cx).native.move_to_window(window)
        {
            self.set_banner_error(Some(error));
        }
        if let Some(modal) = &self.webviews.modal {
            modal
                .surface
                .view
                .read(cx)
                .native
                .set_shortcuts(true, Rc::default());
            modal.surface.view.update(cx, |view, cx| {
                view.refresh_theme(&self.theme, self.metrics, cx);
                view.present(
                    true,
                    coverage.hides_overlay_webviews(),
                    window.is_window_active() && view.focus.is_focused(window),
                    f64::from(f32::from(self.metrics.radius_xl())),
                    cx,
                );
            });
        }
    }

    pub(crate) fn present_page_panes(
        &mut self,
        descriptors: &HashMap<PaneId, WebviewDescriptor>,
        blocked: bool,
        resizing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.rehome_pages(window, cx);
        let here = window.window_handle().window_id();
        let visible = self.visible_panes();
        let shortcuts = self.webview_shortcuts();
        for (id, surface) in &self.webviews.panes {
            if self.page_window(*id) != here {
                continue;
            }
            surface
                .view
                .read(cx)
                .native
                .set_shortcuts(self.layout_drag_pending(), shortcuts.clone());
            let Some(descriptor) = descriptors.get(id) else {
                continue;
            };
            let command_drag = window.modifiers().platform && self.pane_drag_available(*id);
            surface.view.update(cx, |view, cx| {
                view.native.set_mouse_passthrough(resizing || command_drag);
                view.update_content(descriptor.data.clone(), &self.theme, self.metrics, cx);
                view.present(
                    visible.contains(id),
                    blocked,
                    window.is_window_active() && view.focus.is_focused(window),
                    0.0,
                    cx,
                );
            });
        }
        self.sync_browsers(blocked, resizing, window, cx);
    }

    pub(crate) fn page_window(&self, pane: PaneId) -> runtime::WindowId {
        self.tab_windows
            .page_home(pane)
            .unwrap_or_else(|| self.window.window_id())
    }

    fn rehome_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = window.window_handle().window_id();
        for pane in self.visible_panes() {
            if self.page_window(pane) == here {
                continue;
            }
            let moved = if let Some(surface) = self.webviews.panes.get(&pane) {
                let view = surface.view.clone();
                let moved = view.read(cx).native.move_to_window(window);
                if moved.is_ok()
                    && let Some(surface) = self.webviews.panes.get_mut(&pane)
                {
                    surface.subscription = page_subscription(&view, window, cx);
                }
                Some(moved)
            } else if let Some(view) = self.browser_view(pane).cloned() {
                let moved = view.read(cx).native.move_to_window(window);
                if moved.is_ok() {
                    self.resubscribe_browser(pane, &view, window, cx);
                }
                Some(moved)
            } else {
                None
            };
            match moved {
                Some(Ok(())) => {
                    self.tab_windows
                        .set_page_home(pane, here, self.window.window_id());
                    if self.active_pane() == Some(pane) {
                        self.focus_owner.request_active_pane();
                    }
                    window.refresh();
                }
                Some(Err(error)) => self.set_banner_error(Some(error)),
                None => {}
            }
        }
    }

    fn resizing_surfaces(&self, window: &Window, cx: &runtime::App) -> bool {
        self.layout_drag_pending() || self.moving_surfaces(window, cx)
    }

    pub(crate) fn spinners_hidden(&self, window: &Window, cx: &runtime::App) -> bool {
        self.coverage().hides_spinners()
            || self.tab_drag.is_active()
            || self.layout_drag.active()
            || self.moving_surfaces(window, cx)
    }

    fn moving_surfaces(&self, window: &Window, cx: &runtime::App) -> bool {
        self.sidebar_resize.is_some()
            || self.agents_panel.resize.is_active()
            || self.split_resize.active()
            || self.floating.drag.is_some()
            || self
                .webviews
                .panels
                .values()
                .any(|panel| panel.resize.is_active())
            || self
                .composer
                .view
                .as_ref()
                .is_some_and(|view| view.read(cx).sizing(window).resize_state().is_active())
    }

    pub(super) fn pane_drag_available(&self, pane: PaneId) -> bool {
        self.state
            .pane_tab(pane)
            .and_then(|tab| self.tab(tab))
            .is_some_and(|tab| tab.zoomed.is_none())
    }

    fn sync_extension_surfaces(
        &self,
        shortcuts: &Rc<Vec<runtime::Keystroke>>,
        coverage: super::coverage::Coverage,
        resizing: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(sidebar) = &self.webviews.sidebar {
            let visible = self.extension_sidebar_shown();
            sidebar.surface.view.update(cx, |view, cx| {
                view.native
                    .set_shortcuts(self.layout_drag_pending(), shortcuts.clone());
                view.native.set_mouse_passthrough(resizing);
                view.refresh_theme(&self.theme, self.metrics, cx);
                view.present(
                    visible,
                    coverage.hides_webviews(),
                    window.is_window_active() && view.focus.is_focused(window),
                    0.0,
                    cx,
                );
            });
        }
        if let Some(popover) = &self.webviews.popover {
            popover.surface.view.update(cx, |view, cx| {
                view.native.set_shortcuts(true, shortcuts.clone());
                view.refresh_theme(&self.theme, self.metrics, cx);
                view.present(
                    true,
                    coverage.hides_overlay_webviews(),
                    window.is_window_active() && view.focus.is_focused(window),
                    f64::from(f32::from(self.metrics.radius_lg())),
                    cx,
                );
            });
        }
    }

    pub(crate) fn ensure_webview_panes(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> HashMap<PaneId, WebviewDescriptor> {
        let descriptors: HashMap<_, _> = self
            .state
            .panes()
            .filter_map(|placed| {
                if let PaneContent::Webview(descriptor) = &placed.pane.content {
                    Some((placed.pane.id, descriptor.clone()))
                } else {
                    None
                }
            })
            .collect();
        self.webviews.panes.retain(|id, surface| {
            descriptors.get(id).is_some_and(|descriptor| {
                descriptor.owner == surface.view.read(cx).source.owner
                    && descriptor.kind == surface.kind
            })
        });
        let visible = self.visible_panes();
        for (id, descriptor) in &descriptors {
            if !self.webviews.panes.contains_key(id) && visible.contains(id) {
                let Some(registered) = self
                    .webviews
                    .registered
                    .get(&(descriptor.owner.clone(), descriptor.kind.clone()))
                else {
                    continue;
                };
                match self.create_webview(
                    registered.source.clone(),
                    id.to_string(),
                    descriptor.data.clone(),
                    SurfaceKind::Tab,
                    window,
                    cx,
                ) {
                    Ok(mut surface) => {
                        surface.kind.clone_from(&descriptor.kind);
                        self.tab_windows.set_page_home(
                            *id,
                            window.window_handle().window_id(),
                            self.window.window_id(),
                        );
                        self.webviews.panes.insert(*id, surface);
                    }
                    Err(error) => {
                        self.set_banner_error(Some(error));
                    }
                }
            }
        }
        descriptors
    }

    pub(in crate::model) fn forget_expired_calls(&mut self, cx: &mut Context<Self>) {
        self.prune_extension_jobs(cx);
        self.prune_webview_results(cx);
    }

    fn prune_webview_results(&mut self, cx: &runtime::App) {
        let live_documents = self
            .webviews
            .panes
            .values()
            .map(|surface| &surface.view)
            .chain(
                self.webviews
                    .panels
                    .values()
                    .map(|panel| &panel.surface.view),
            )
            .chain(self.webviews.modal.iter().map(|modal| &modal.surface.view))
            .chain(
                self.webviews
                    .popover
                    .iter()
                    .map(|popover| &popover.surface.view),
            )
            .chain(
                self.webviews
                    .sidebar
                    .iter()
                    .map(|sidebar| &sidebar.surface.view),
            )
            .map(|view| (view.entity_id(), view.read(cx).native.generation()));
        self.webviews.results.retain(live_documents);
    }

    pub(super) fn start_webview_demo(&mut self, cx: &mut Context<Self>) {
        if !(cfg!(debug_assertions)
            && std::env::var("MUXY_WEBVIEW_DEMO").is_ok_and(|value| value == "1")
            && std::env::var_os("MUXY_DIR").is_some())
        {
            return;
        }
        self.webviews.registered.insert(
            ("foundation".into(), "demo".into()),
            Registered {
                source: Source {
                    owner: "foundation".into(),
                    directory: std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("fixtures/webview"),
                    entry: "index.html".into(),
                },
                title: "Webview Foundation".into(),
            },
        );
        self.register_demo_panels();
        let descriptor = WebviewDescriptor {
            owner: "foundation".into(),
            kind: "demo".into(),
            data: json!({"message":"Foundation harness"}),
        };
        let restored = self.state.panes().any(|placed| matches!(&placed.pane.content,
            PaneContent::Webview(saved) if saved.owner == descriptor.owner && saved.kind == descriptor.kind));
        if !restored {
            let _ = self.open_webview_tab(descriptor, true, cx);
        }
    }

    fn create_webview(
        &mut self,
        source: Source,
        id: String,
        data: Value,
        kind: SurfaceKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Surface, String> {
        self.create_page_surface(
            Page {
                source,
                instance: id,
                data,
                kind,
                panel_instance: None,
                transparent: false,
            },
            window,
            cx,
        )
    }

    fn create_page_surface(
        &mut self,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Surface, String> {
        self.capabilities.check(Feature::ExtensionWebviews)?;
        let view = Webview::create(page, &self.theme, self.metrics, window, cx)?;
        let subscription = page_subscription(&view, window, cx);
        cx.observe_release(&view, |model, _, cx| model.forget_expired_calls(cx))
            .detach();
        Ok(Surface {
            view,
            kind: String::new(),
            subscription,
        })
    }

    pub(super) fn webview_escape(&mut self, kind: SurfaceKind, cx: &mut Context<Self>) {
        if self.cancel_layout_drag(cx) {
            return;
        }
        match kind {
            SurfaceKind::Modal => self.dismiss_webview_modal(cx),
            SurfaceKind::Popover => self.close_extension_popover(cx),
            _ => {}
        }
    }

    pub(crate) fn open_webview_tab(
        &mut self,
        descriptor: WebviewDescriptor,
        singleton: bool,
        cx: &mut Context<Self>,
    ) -> Result<PaneId, String> {
        let project = self
            .state
            .current_project_id()
            .ok_or_else(|| "no project is open".to_owned())?;
        self.open_webview_tab_in(project, descriptor, singleton, cx)
    }

    pub(crate) fn open_webview_tab_in(
        &mut self,
        project: muxy_app_core::ProjectId,
        descriptor: WebviewDescriptor,
        singleton: bool,
        cx: &mut Context<Self>,
    ) -> Result<PaneId, String> {
        self.capabilities.check(Feature::ExtensionWebviews)?;
        let registered = self
            .webviews
            .registered
            .get(&(descriptor.owner.clone(), descriptor.kind.clone()))
            .ok_or("webview type is not registered")?;
        registered
            .source
            .entry_url()
            .map_err(|error| error.to_string())?;
        let title = registered.title.clone();
        let (_, pane) = self
            .transact(
                |state| {
                    state
                        .open_webview(project, descriptor, &title, singleton)
                        .map_err(|error| error.to_string())
                },
                cx,
            )?
            .ok_or("could not save webview tab")?;
        self.sync_visible(cx);
        if !self.raise_pane_window(pane, cx) {
            self.show_main_window(cx);
            self.focus_owner.request_active_pane();
        }
        cx.notify();
        Ok(pane)
    }

    fn webview_request(
        &mut self,
        view: &Entity<Webview>,
        request: &Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if view.read(cx).native.generation() != request.generation {
            return;
        }
        if let Err(error) = self.authorize_page(
            &view.read(cx).source.owner,
            request.body["verb"].as_str().unwrap_or(""),
            &request.body["args"],
        ) {
            view.read(cx).reply(request, Err(error));
            return;
        }
        let result = self.dispatch_webview(view, request, window, cx);
        if let Some(result) = result {
            view.read(cx).reply(request, result);
        }
        cx.notify();
    }

    fn dispatch_webview(
        &mut self,
        view: &Entity<Webview>,
        request: &Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<Value, String>> {
        let args = &request.body["args"];
        let Some(target) = self.webview_target(view) else {
            return Some(Err("surface is no longer registered".into()));
        };
        let (pane, panel) = (target.pane, target.panel);
        let (is_modal, is_popover) = (target.modal, target.popover);
        let result = match request.body["verb"].as_str().unwrap_or("") {
            "surface.focus" => {
                if view.read(cx).native.take_click() {
                    self.focus_webview(view, pane, is_modal || is_popover, window, cx);
                }
                Ok(Value::Null)
            }
            "tabs.setTitle" | "tabs.setIcon" => {
                return Self::webview_metadata(view, request, pane, cx);
            }
            "tabs.open" if view.read(cx).source.owner == "foundation" => {
                self.open_page_tab(view, args, cx)
            }
            "panels.open" | "panels.toggle" | "panels.close" | "panels.update" | "panels.list" => {
                self.panel_request(view, request, window, cx)
            }
            "panel.update" | "panel.get" | "panel.raise" => match &panel {
                Some(panel) => self.own_panel_request(panel, request, window, cx),
                None => Err("only a panel can change its own frame and options".into()),
            },
            "modal.openWebview" => self
                .open_webview_modal(view, args, window, cx)
                .map(|id| json!({"requestID":id})),
            "modal.awaitWebview" => {
                let id = args["requestID"].as_str().unwrap_or("");
                match self
                    .webviews
                    .results
                    .take(id, view.entity_id(), request.generation)
                {
                    Ok(result) => {
                        let view = view.downgrade();
                        let request = request.clone();
                        cx.spawn(async move |_, cx| {
                            let result = result.recv().await.unwrap_or(Value::Null);
                            let _ = view.update(cx, |view, _| view.reply(&request, Ok(result)));
                        })
                        .detach();
                        return None;
                    }
                    Err(error) => Err(error),
                }
            }
            "modal.submitWebview" if is_modal => {
                view.read(cx).reply(request, Ok(Value::Null));
                self.complete_webview_modal(args["result"].clone(), cx);
                return None;
            }
            "modal.closeWebview" => {
                let owner = &view.read(cx).source.owner;
                if self
                    .webviews
                    .modal
                    .as_ref()
                    .is_some_and(|modal| &modal.surface.view.read(cx).source.owner == owner)
                {
                    self.dismiss_webview_modal(cx);
                }
                Ok(Value::Null)
            }
            "lifecycle.closeSelf" => {
                view.read(cx).reply(request, Ok(Value::Null));
                if is_modal {
                    self.complete_webview_modal(Value::Null, cx);
                } else if is_popover {
                    self.close_extension_popover(cx);
                } else if let Some(panel) = panel {
                    self.remove_webview_panel(&panel, cx);
                } else if let Some(pane) = pane
                    && let Ok(Some(())) = self.transact(|state| state.close_pane(pane), cx)
                {
                    self.sync_visible(cx);
                    self.focus_owner.request_active_pane();
                }
                return None;
            }
            _ => {
                self.extension_page_request(view, request, window, cx);
                return None;
            }
        };
        Some(result)
    }

    fn webview_target(&self, view: &Entity<Webview>) -> Option<Target> {
        let target = Target {
            pane: self
                .webviews
                .panes
                .iter()
                .find_map(|(id, surface)| (surface.view == *view).then_some(*id)),
            panel: self
                .webviews
                .panels
                .iter()
                .find_map(|(id, panel)| (panel.surface.view == *view).then_some(id.clone())),
            modal: self
                .webviews
                .modal
                .as_ref()
                .is_some_and(|modal| modal.surface.view == *view),
            popover: self
                .webviews
                .popover
                .as_ref()
                .is_some_and(|popover| popover.surface.view == *view),
        };
        let sidebar = self
            .webviews
            .sidebar
            .as_ref()
            .is_some_and(|sidebar| sidebar.surface.view == *view);
        (target.pane.is_some()
            || target.panel.is_some()
            || target.modal
            || target.popover
            || sidebar)
            .then_some(target)
    }

    fn focus_webview(
        &mut self,
        view: &Entity<Webview>,
        pane: Option<PaneId>,
        in_overlay: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if (self.overlay.is_some() && !in_overlay)
            || self.dialogs.is_open()
            || pane.is_some_and(|pane| !self.visible_panes().contains(&pane))
            || (view.read(cx).kind == SurfaceKind::Panel
                && !self
                    .webviews
                    .panels
                    .iter()
                    .any(|(id, panel)| panel.surface.view == *view && self.webview_panel_shown(id)))
        {
            return;
        }
        if let Some(id) = self
            .webviews
            .panels
            .iter()
            .find(|(_, panel)| panel.surface.view == *view && panel.detached)
            .map(|(id, _)| id.clone())
        {
            self.raise_floating(&id, cx);
        }
        if let Some(pane) = pane {
            self.focus_pane(pane, cx);
        }
        self.focus_owner
            .place(&view.read(cx).focus.clone(), window, cx);
        if !in_overlay {
            let outside: Vec<_> = self
                .webviews
                .panels
                .iter()
                .filter_map(|(id, panel)| {
                    (self.panels.placement(id).is_some()
                        && panel.placement.mode == muxy_ui::panel::PanelMode::Floating
                        && panel.surface.view != *view)
                        .then_some(id.clone())
                })
                .collect();
            for id in outside {
                self.dismiss_webview_panel(&id, cx);
            }
        }
    }

    fn open_page_tab(
        &mut self,
        view: &Entity<Webview>,
        args: &Value,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let target = &args["extension"];
        let owner = view.read(cx).source.owner.clone();
        if args["kind"] != "extensionWebView" || target["id"].as_str() != Some(&owner) {
            Err("only registered webviews belonging to this owner are available before extension authorization".into())
        } else {
            let descriptor = WebviewDescriptor {
                owner,
                kind: target["tabType"].as_str().unwrap_or("").into(),
                data: target["data"].clone(),
            };
            self.open_webview_tab(
                descriptor,
                target["singleton"].as_bool().unwrap_or(false),
                cx,
            )
            .map(|id| json!(id.to_string()))
        }
    }

    fn open_webview_modal(
        &mut self,
        opener: &Entity<Webview>,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        self.webviews.results.check_capacity()?;
        let mut source = opener.read(cx).source.clone();
        source.entry = args["entry"].as_str().ok_or("entry is required")?.into();
        source.entry_url().map_err(|error| error.to_string())?;
        self.webviews.sequence += 1;
        let id = format!("webview:{}:{}", source.owner, self.webviews.sequence);
        let options = ModalOptions {
            width: args["width"].as_f64().unwrap_or(480.0),
            height: args["height"].as_f64().unwrap_or(320.0),
            dismiss_on_outside_click: args["dismissOnOutsideClick"].as_bool().unwrap_or(true),
        }
        .normalized();
        let surface = self.create_webview(
            source,
            id.clone(),
            args["data"].clone(),
            SurfaceKind::Modal,
            window,
            cx,
        )?;
        let completion = self.webviews.results.reserve(
            id.clone(),
            opener.entity_id(),
            opener.read(cx).native.generation(),
        )?;
        surface.view.read(cx).focus.clone().focus(window, cx);
        self.show_webview_modal(
            Modal {
                id: id.clone(),
                surface,
                options,
                completion,
                result: ModalResult::default(),
                closing: false,
                opener: Some(opener.downgrade()),
            },
            cx,
        );
        Ok(id)
    }

    fn show_webview_modal(&mut self, modal: Modal, cx: &mut Context<Self>) {
        self.open_overlay(Overlay::Webview, cx);
        self.modal_event("modal.opened", &modal, cx);
        self.webviews.modal = Some(modal);
        cx.notify();
    }

    pub(crate) fn drop_webview_modal(&mut self, cx: &mut Context<Self>) {
        if let Some(modal) = self.webviews.modal.take() {
            self.modal_event("modal.closed", &modal, cx);
            cx.notify();
        }
    }

    fn modal_event(&self, event: &str, modal: &Modal, cx: &runtime::App) {
        self.emit_extension_event(
            None,
            event,
            &json!({
                "extensionID": modal.surface.view.read(cx).source.owner,
                "modalID": modal.id,
            }),
            cx,
        );
    }

    pub(crate) fn complete_webview_modal(&mut self, value: Value, cx: &mut Context<Self>) {
        if let Some(mut modal) = self.webviews.modal.take() {
            self.webviews.restore_focus.clone_from(&modal.opener);
            self.modal_event("modal.closed", &modal, cx);
            if let Some(result) = modal.result.complete(value) {
                let _ = modal.completion.try_send(result);
            }
            if matches!(self.overlay, Some(Overlay::Webview)) {
                self.overlay = None;
            }
            self.focus_owner.request_active_pane();
            cx.notify();
        }
    }

    pub(crate) fn dismiss_webview_modal(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = self.webviews.modal.as_mut().filter(|modal| !modal.closing) else {
            return;
        };
        modal.closing = true;
        let id = modal.id.clone();
        let result = modal.surface.view.update(cx, Webview::before_close);
        then(
            cx,
            async move { result.recv().await.unwrap_or(false) },
            move |model, prevent, cx| {
                if let Some(modal) = model.webviews.modal.as_mut().filter(|modal| modal.id == id) {
                    modal.closing = false;
                    if !prevent {
                        model.complete_webview_modal(Value::Null, cx);
                    }
                }
            },
        )
        .detach();
    }

    pub(crate) fn check_webview_closes(&mut self, cx: &mut Context<Self>) {
        let Some(request) = &self.close_request else {
            return;
        };
        let replies: Vec<_> = request
            .panes
            .iter()
            .filter_map(|id| self.webviews.panes.get(id))
            .map(|surface| surface.view.clone())
            .collect();
        if replies.is_empty() {
            self.check_next_close(cx);
            return;
        }
        self.webviews.close_sequence += 1;
        let sequence = self.webviews.close_sequence;
        let panes = request.panes.clone();
        cx.spawn(async move |model, cx| {
            let mut prevent = false;
            for view in replies {
                if !model
                    .update(cx, |model, _| {
                        model.webviews.close_sequence == sequence
                            && model
                                .close_request
                                .as_ref()
                                .is_some_and(|request| request.panes == panes)
                    })
                    .unwrap_or(false)
                {
                    return;
                }
                let reply = view.update(cx, Webview::before_close);
                if reply.recv().await.unwrap_or(true) {
                    prevent = true;
                    break;
                }
            }
            let _ = model.update(cx, |model, cx| {
                if model.webviews.close_sequence == sequence
                    && model
                        .close_request
                        .as_ref()
                        .is_some_and(|request| request.panes == panes)
                {
                    if prevent {
                        model.close_request = None;
                    } else {
                        model.check_next_close(cx);
                    }
                }
            });
        })
        .detach();
    }

    pub(crate) fn webview_title<'a>(&'a self, tab: &'a Tab, cx: &'a runtime::App) -> &'a str {
        if let Some(title) = &tab.custom_title {
            return title;
        }
        tab.displayed_pane(self.state.shown_pane(tab))
            .map_or("", |pane| self.pane_title(pane, cx))
    }

    pub(crate) fn pane_title<'a>(
        &'a self,
        pane: &'a muxy_app_core::Pane,
        cx: &'a runtime::App,
    ) -> &'a str {
        if let Some(surface) = self.webviews.panes.get(&pane.id)
            && let Some(title) = &surface.view.read(cx).title
        {
            return title;
        }
        if matches!(pane.content, PaneContent::Browser(_))
            && let Some(title) = self.browser_title(pane.id, cx)
        {
            return title;
        }
        &pane.title
    }
}

pub(super) fn dispatch_shortcut(key: runtime::Keystroke, window: &Window, cx: &mut runtime::App) {
    window.defer(cx, move |window, cx| {
        window.dispatch_keystroke(key, cx);
    });
}

impl AppModel {
    pub(crate) fn blur_webviews(&self, cx: &runtime::App) {
        for surface in self.browsers.views.values() {
            surface.view.read(cx).native.blur();
        }
        for view in self
            .webviews
            .panes
            .values()
            .map(|surface| &surface.view)
            .chain(
                self.webviews
                    .panels
                    .values()
                    .map(|panel| &panel.surface.view),
            )
            .chain(
                self.webviews
                    .sidebar
                    .iter()
                    .map(|sidebar| &sidebar.surface.view),
            )
        {
            view.read(cx).native.blur();
        }
    }

    pub(crate) fn webview_occlusion(&self) -> runtime::AnyElement {
        self.webview_occlusion_except(None)
    }

    pub(crate) fn webview_occlusion_except(
        &self,
        except: Option<runtime::EntityId>,
    ) -> runtime::AnyElement {
        use gpui::Styled;
        use muxy_ui::runtime::IntoElement;
        let occlusions = self.webviews.occlusions.clone();
        gpui::canvas(
            move |bounds, _, _| occlusions.borrow_mut().push((except, bounds.into())),
            |_, (), _, _| (),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    pub(crate) fn webview_layer(&self, owner: runtime::EntityId) -> runtime::AnyElement {
        use gpui::Styled;
        use muxy_ui::runtime::IntoElement;
        let occlusions = self.webviews.occlusions.clone();
        gpui::canvas(
            move |_, _, _| {
                occlusions
                    .borrow_mut()
                    .push((Some(owner), Cover::default()));
            },
            |_, (), _, _| (),
        )
        .absolute()
        .size_0()
        .into_any_element()
    }

    pub(crate) fn webview_grips(
        &self,
        owner: Option<runtime::EntityId>,
    ) -> impl Fn(runtime::CursorStyle) -> runtime::AnyElement + 'static {
        use gpui::Styled;
        use muxy_ui::runtime::IntoElement;
        let grips = self.webviews.grips.clone();
        move |cursor| {
            let grips = grips.clone();
            gpui::canvas(
                move |bounds, window, _| {
                    let visible = bounds.intersect(&window.content_mask().bounds);
                    grips.borrow_mut().push((owner, visible, cursor));
                },
                |_, (), _, _| (),
            )
            .absolute()
            .size_full()
            .into_any_element()
        }
    }

    pub(crate) fn webview_grip(
        &self,
        owner: Option<runtime::EntityId>,
        cursor: runtime::CursorStyle,
    ) -> runtime::AnyElement {
        use gpui::Styled;
        use muxy_ui::runtime::IntoElement;
        let grips = self.webviews.grips.clone();
        gpui::canvas(
            move |bounds, window, _| {
                let visible = bounds.intersect(&window.content_mask().bounds);
                grips.borrow_mut().push((owner, visible, cursor));
            },
            |_, (), _, _| (),
        )
        .absolute()
        .size_full()
        .into_any_element()
    }

    pub(crate) fn apply_webview_regions(&self, cx: &runtime::App) -> runtime::AnyElement {
        use gpui::Styled;
        use muxy_ui::runtime::IntoElement;
        let main = self.window.window_id();
        let pages_elsewhere: Vec<_> = self
            .webviews
            .panes
            .iter()
            .filter(|(pane, _)| self.page_window(**pane) != main)
            .map(|(_, surface)| surface.view.read(cx).native.clone())
            .collect();
        let browsers_elsewhere: Vec<_> = self
            .browsers
            .views
            .iter()
            .filter(|(pane, _)| self.page_window(**pane) != main)
            .map(|(_, surface)| surface.view.read(cx).native.clone())
            .collect();
        let views: Vec<_> = self
            .webviews
            .panes
            .iter()
            .filter(|(pane, _)| self.page_window(**pane) == main)
            .map(|(_, surface)| (&surface.view, true))
            .chain(
                self.webviews
                    .panels
                    .values()
                    .map(|panel| (&panel.surface.view, false)),
            )
            .chain(
                self.webviews
                    .sidebar
                    .iter()
                    .map(|sidebar| (&sidebar.surface.view, false)),
            )
            .map(|(view, pane)| (view.entity_id(), view.read(cx).native.clone(), pane))
            .collect();
        let browsers: Vec<_> = self
            .browsers
            .views
            .iter()
            .filter(|(pane, _)| self.page_window(**pane) == main)
            .map(|(_, surface)| {
                (
                    surface.view.entity_id(),
                    surface.view.read(cx).native.clone(),
                )
            })
            .collect();
        let occlusions = self.webviews.occlusions.clone();
        let covers = self.webviews.occlusions.clone();
        let grips = self.webviews.grips.clone();
        let spinners = self.spinners.clone();
        gpui::canvas(
            move |_, window, _| {
                for view in &pages_elsewhere {
                    view.occlude(&[], window);
                    view.set_grips(&[]);
                }
                for view in &browsers_elsewhere {
                    view.occlude(&[], window);
                    view.set_grips(&[]);
                }
                for (id, view, pane) in &views {
                    view.occlude(&occlusions_for(*id, &occlusions.borrow()), window);
                    view.set_grips(&grips_for(*id, *pane, &grips.borrow()));
                }
                for (id, view) in &browsers {
                    view.occlude(&occlusions_for(*id, &occlusions.borrow()), window);
                    view.set_grips(&grips_for(*id, true, &grips.borrow()));
                }
            },
            move |_, (), _, _| {
                spinners.present(&covers.borrow());
            },
        )
        .absolute()
        .size_full()
        .into_any_element()
    }
}

fn surface_shortcuts(keymap: &muxy_app_core::settings::Keymap) -> Vec<runtime::Keystroke> {
    use muxy_core::shortcuts::{ALL, ShortcutSettings};
    ALL.iter()
        .filter(|shortcut| !matches!(shortcut.id, "find" | "find_next" | "find_previous"))
        .flat_map(|shortcut| {
            shortcut
                .contexts
                .iter()
                .filter(|context| {
                    context.is_none() || **context == Some(crate::shortcuts::WORKSPACE)
                })
                .flat_map(|context| keymap.keys(shortcut.id, *context))
        })
        .filter_map(|key| runtime::Keystroke::parse_with_os(&key, crate::OS).ok())
        .collect()
}

impl AppModel {
    pub(super) fn webview_shortcuts(&mut self) -> Rc<Vec<runtime::Keystroke>> {
        if let Some(shortcuts) = &self.webview_shortcuts {
            return shortcuts.clone();
        }
        let mut shortcuts = surface_shortcuts(&self.settings.keymap);
        shortcuts.extend(self.extension_keystrokes());
        let shortcuts = Rc::new(shortcuts);
        self.webview_shortcuts = Some(shortcuts.clone());
        shortcuts
    }

    pub(super) fn invalidate_webview_shortcuts(&mut self) {
        self.webview_shortcuts = None;
        self.invalidate_browser_shortcuts();
    }

    fn webview_metadata(
        view: &Entity<Webview>,
        request: &Request,
        pane: Option<PaneId>,
        cx: &mut Context<Self>,
    ) -> Option<Result<Value, String>> {
        if pane.is_none() {
            return Some(Err("only a tab may set its title or icon".into()));
        }
        let args = &request.body["args"];
        let revision = view.update(cx, |view, _| {
            if request.body["verb"] == "tabs.setIcon" {
                view.icon_revision += 1;
            }
            view.icon_revision
        });
        if request.body["verb"] == "tabs.setTitle" {
            let title = args["title"]
                .as_str()
                .unwrap_or("")
                .trim()
                .chars()
                .take(512)
                .collect::<String>();
            view.update(cx, |view, _| {
                view.title = (!title.is_empty()).then_some(title);
            });
        } else if args["icon"].is_null() {
            view.update(cx, |view, _| view.icon = None);
        } else if let Some(symbol) = args["icon"]
            .as_str()
            .or_else(|| args["icon"]["symbol"].as_str())
        {
            let icon = crate::views::webview::PageIcon::Symbol(symbol.chars().take(200).collect());
            view.update(cx, |view, _| view.icon = Some(icon));
        } else if let Some(svg) = args["icon"]["svg"].as_str() {
            let root = view.read(cx).source.directory.clone();
            let svg = svg.to_owned();
            let load = crate::extensions::io::run(move || {
                use std::io::Read;
                let path = muxy_ui::webview::assets::resolve(&root, &svg)
                    .map_err(|error| error.to_string())?;
                let mut bytes = Vec::new();
                std::fs::File::open(path)
                    .and_then(|file| file.take(256 * 1024 + 1).read_to_end(&mut bytes))
                    .map_err(|error| error.to_string())?;
                if bytes.len() > 256 * 1024 {
                    return Err("icon exceeds 256 KiB".into());
                }
                muxy_ui::icon::svg::page_icon(&bytes)
                    .map(std::sync::Arc::new)
                    .ok_or_else(|| "icon is not a readable SVG or is too complex".to_owned())
            });
            let view = view.downgrade();
            let request = request.clone();
            cx.spawn(async move |model, cx| {
                let result: Result<std::sync::Arc<runtime::Image>, String> = load.await;
                let _ = view.update(cx, |view, _| {
                    if view.native.generation() != request.generation {
                        return;
                    }
                    let result = result.map(|image| {
                        if view.icon_revision != revision {
                            return Value::Null;
                        }
                        view.icon = Some(crate::views::webview::PageIcon::Svg(image));
                        Value::Null
                    });
                    view.reply(&request, result);
                });
                let _ = model.update(cx, |_, cx| cx.notify());
            })
            .detach();
            return None;
        } else {
            return Some(Err("expected a symbol name, SVG resource, or null".into()));
        }
        Some(Ok(Value::Null))
    }

    pub(crate) fn webview_glyph(
        &self,
        tab: &Tab,
        size: runtime::Pixels,
        foreground: Color,
        cx: &runtime::App,
    ) -> Option<runtime::AnyElement> {
        let pane = tab.displayed_pane(self.state.shown_pane(tab))?;
        if tab.pinned {
            return None;
        }
        self.page_glyph(pane, size, foreground, cx)
    }

    pub(crate) fn page_glyph(
        &self,
        pane: &muxy_app_core::Pane,
        size: runtime::Pixels,
        foreground: Color,
        cx: &runtime::App,
    ) -> Option<runtime::AnyElement> {
        use gpui::Styled;
        use muxy_ui::runtime::IntoElement;
        if matches!(pane.content, PaneContent::Browser(_)) {
            return Some(self.browser_glyph(pane.id, size, foreground, cx));
        }
        if !matches!(pane.content, PaneContent::Webview(_)) {
            return None;
        }
        let icon = self
            .webviews
            .panes
            .get(&pane.id)
            .and_then(|surface| surface.view.read(cx).icon.as_ref());
        Some(
            if let Some(crate::views::webview::PageIcon::Svg(image)) = icon {
                gpui::img(image.clone()).size(size).into_any_element()
            } else {
                let fallback = muxy_ui::icon::Icon::Puzzle.name();
                let symbol = if let Some(crate::views::webview::PageIcon::Symbol(symbol)) = icon {
                    symbol.clone()
                } else {
                    fallback.into()
                };
                muxy_ui::components::SymbolGlyph::new(symbol, size, foreground)
                    .or(fallback)
                    .into_any_element()
            },
        )
    }
}

fn grips_for(
    id: runtime::EntityId,
    pane: bool,
    grips: &[Grip],
) -> Vec<(runtime::Bounds<runtime::Pixels>, runtime::CursorStyle)> {
    grips
        .iter()
        .filter(|(owner, _, _)| *owner == Some(id) || (pane && owner.is_none()))
        .map(|(_, bounds, cursor)| (*bounds, *cursor))
        .collect()
}

fn occlusions_for(id: runtime::EntityId, occlusions: &[Occlusion]) -> Vec<Cover> {
    let start = occlusions
        .iter()
        .position(|(owner, _)| *owner == Some(id))
        .map_or(0, |index| index + 1);
    occlusions[start..]
        .iter()
        .filter(|(_, cover)| !cover.bounds.is_empty())
        .map(|(_, cover)| cover.clone())
        .collect()
}

impl AppModel {
    pub(super) fn register_extension_surfaces(&mut self, cx: &mut Context<Self>) {
        self.bind_extension_keys(cx);
        let extensions: Vec<_> = self.extensions.registry.active().cloned().collect();
        for extension in &extensions {
            for surface in &extension.manifest.tab_types {
                self.webviews.registered.insert(
                    (extension.name.clone(), surface.id.clone()),
                    Registered {
                        source: Source {
                            owner: extension.name.clone(),
                            directory: extension.directory.clone(),
                            entry: surface.entry.clone(),
                        },
                        title: surface.title.clone(),
                    },
                );
            }
            for panel in &extension.manifest.panels {
                self.register_extension_panel(extension, panel);
            }
        }
        cx.notify();
    }

    pub(super) fn remove_extension_surfaces(&mut self, cx: &mut Context<Self>) {
        self.remove_owner_surfaces(None, cx);
    }

    pub(in crate::model) fn remove_owner_surfaces(
        &mut self,
        owner: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let keep = |name: &str| name == "foundation" || owner.is_some_and(|owner| owner != name);
        self.webviews.registered.retain(|(owner, _), _| keep(owner));
        self.webviews
            .registered_panels
            .retain(|(owner, _), _| keep(owner));
        self.webviews
            .panes
            .retain(|_, surface| keep(&surface.view.read(cx).source.owner));
        let panels: Vec<_> = self
            .webviews
            .panels
            .iter()
            .filter(|(_, panel)| !keep(&panel.surface.view.read(cx).source.owner))
            .map(|(id, _)| id.clone())
            .collect();
        for id in panels {
            self.remove_webview_panel(&id, cx);
        }
        self.forget_extension_panels(keep, cx);
        if self
            .webviews
            .modal
            .as_ref()
            .is_some_and(|modal| !keep(&modal.surface.view.read(cx).source.owner))
        {
            self.complete_webview_modal(Value::Null, cx);
        }
        if self
            .webviews
            .popover
            .as_ref()
            .is_some_and(|popover| !keep(&popover.owner))
        {
            self.close_extension_popover(cx);
        }
        if self
            .webviews
            .sidebar
            .as_ref()
            .is_some_and(|sidebar| !keep(&sidebar.owner))
        {
            self.webviews.sidebar = None;
            self.webviews.sidebar_failure = None;
        }
        if owner.is_none() && matches!(self.overlay, Some(Overlay::Native(_))) {
            self.overlay = None;
        }
    }

    pub(super) fn open_extension_modal(
        &mut self,
        extension: &muxy_app_core::extensions::Extension,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(String, async_channel::Receiver<Value>), String> {
        let entry = args["entry"].as_str().ok_or("entry is required")?;
        self.webviews.sequence += 1;
        let id = format!("webview:{}:{}", extension.name, self.webviews.sequence);
        let source = Source {
            owner: extension.name.clone(),
            directory: extension.directory.clone(),
            entry: entry.into(),
        };
        let options = ModalOptions {
            width: args["width"].as_f64().unwrap_or(480.0),
            height: args["height"].as_f64().unwrap_or(320.0),
            dismiss_on_outside_click: args["dismissOnOutsideClick"].as_bool().unwrap_or(true),
        }
        .normalized();
        let surface = self.create_webview(
            source,
            id.clone(),
            args["data"].clone(),
            SurfaceKind::Modal,
            window,
            cx,
        )?;
        let (completion, result) = async_channel::bounded(1);
        surface.view.read(cx).focus.clone().focus(window, cx);
        self.show_webview_modal(
            Modal {
                id: id.clone(),
                surface,
                options,
                result: ModalResult::default(),
                completion,
                closing: false,
                opener: None,
            },
            cx,
        );
        Ok((id, result))
    }
}

impl AppModel {
    pub(crate) fn extension_close_checks(
        &mut self,
        owner: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Vec<Entity<Webview>> {
        self.webviews
            .panes
            .values()
            .map(|surface| &surface.view)
            .chain(
                self.webviews
                    .panels
                    .values()
                    .map(|panel| &panel.surface.view),
            )
            .chain(self.webviews.modal.iter().map(|modal| &modal.surface.view))
            .filter(|view| owner.is_none_or(|owner| view.read(cx).source.owner == owner))
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod open_failure_tests {
    use muxy_app_core::webview::WebviewDescriptor;
    use muxy_app_core::{AppState, ServerId};
    use muxy_core::capability::{Capability, Feature};
    use muxy_ui::runtime::TestAppContext;

    use super::{Registered, Source};
    use crate::model::tests::{launch, stub_boot};

    #[gpui::test]
    fn a_tab_that_cannot_open_in_a_missing_project_leaves_nothing_behind(cx: &mut TestAppContext) {
        let root = tempfile::tempdir().expect("directory");
        let folder = root.path().join("project");
        std::fs::create_dir(&folder).expect("folder");
        let mut state = AppState::bootstrap().expect("state");
        state
            .add_project(ServerId::local(), folder.clone())
            .expect("project");
        let (boot, _requests) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        view.update(cx, |model, cx| {
            model
                .capabilities
                .set(Feature::ExtensionWebviews, Capability::Supported);
            model.webviews.registered.insert(
                ("owner".into(), "kind".into()),
                Registered {
                    source: Source {
                        owner: "owner".into(),
                        directory: std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                            .join("fixtures/webview"),
                        entry: "index.html".into(),
                    },
                    title: "Title".into(),
                },
            );
            std::fs::remove_dir(&folder).expect("remove");
            model.state.refresh_project_statuses();
            let before = model.state.clone();

            let descriptor = WebviewDescriptor {
                owner: "owner".into(),
                kind: "kind".into(),
                data: serde_json::Value::Null,
            };
            assert!(model.open_webview_tab(descriptor, false, cx).is_err());
            assert_eq!(model.state, before, "webview tab");

            let browser = crate::model::browsers::OpenBrowser {
                url: None,
                profile: None,
                project: model.state.current_project_id().expect("project"),
                split: false,
                select: true,
                focus_address: false,
            };
            assert!(model.open_browser(browser, cx).is_err());
            assert_eq!(model.state, before, "browser tab");
        });
    }
}
