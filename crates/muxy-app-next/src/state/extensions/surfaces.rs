#[cfg(not(windows))]
use super::Win;
use super::{Effect, Effects, ResultView, S, Value, json};
#[cfg(not(windows))]
use crate::desktop::{Desktop, dispatch};
use crate::state::{Msg, Then, messages::change};
#[cfg(not(windows))]
use muxy_app_core::extensions::{PanelControl, PanelPosition as Position};
use muxy_app_core::{
    PaneContent, PaneId, ProjectId,
    extensions::{
        Action, Panel, PanelMode as Mode,
        panels::{MAX_PANELS, PanelOptions, PanelScope},
    },
    webview::WebviewDescriptor,
};
use muxy_core::capability::Feature;
#[cfg(not(windows))]
use muxy_core::tr;
use muxy_ui_next::theme::Metrics;
#[cfg(not(windows))]
use muxy_ui_next::{
    FloatingPanel, Icon, Kit, OverlayStack, Panel as Frame, PanelPlacement, Placement, Popover,
};
#[cfg(not(windows))]
use rune::{Cx, El, Tx, col, row};
use serde_json::Value as V;

pub(crate) struct Surface {
    pub(crate) descriptor: WebviewDescriptor,
    #[cfg(not(windows))]
    pub(crate) entry: String,
    pub(crate) kind: &'static str,
    pub(crate) instance: Option<String>,
    pub(crate) title: String,
    pub(crate) project: Option<ProjectId>,
    panel: Option<Panel>,
    anchor: Option<String>,
    dismiss_on_outside_click: bool,
    frame: Option<[f32; 4]>,
    pub(super) order: u64,
    pub(in crate::state) focused: bool,
}

impl Surface {
    fn new(owner: &str, kind: &'static str, id: &str, entry: &str, data: Value) -> Self {
        #[cfg(windows)]
        let _ = entry;
        Self {
            descriptor: WebviewDescriptor {
                owner: owner.into(),
                kind: id.into(),
                data,
            },
            kind,
            #[cfg(not(windows))]
            entry: entry.into(),
            title: id.into(),
            instance: None,
            project: None,
            panel: None,
            anchor: None,
            dismiss_on_outside_click: true,
            frame: None,
            order: 0,
            focused: false,
        }
    }
    #[cfg(not(windows))]
    pub(crate) fn transparent(&self) -> bool {
        self.panel
            .as_ref()
            .is_some_and(|p| p.transparent.unwrap_or(false))
    }
    fn dock(&self) -> bool {
        self.panel
            .as_ref()
            .is_some_and(|p| p.mode != Mode::Detached)
    }
    pub(crate) fn visible(&self, s: &S) -> bool {
        self.project.is_none() || self.project == s.panel_project()
    }
}

pub(crate) fn command(owner: String, id: String, anchor: Option<String>) -> Msg {
    change(move |s, out| {
        if let Err(e) = s.run_extension(&owner, &id, anchor, out) {
            s.fail(e, out);
        }
    })
}

impl S {
    pub(crate) fn extension_key(&self, key: &str) -> Option<Msg> {
        self.extensions.active().find_map(|e| {
            e.manifest
                .commands
                .iter()
                .find(|c| format!("extension.{}.{}", e.name, c.id) == key)
                .map(|c| command(e.name.clone(), c.id.clone(), None))
        })
    }
    pub(in crate::state) fn run_extension(
        &mut self,
        owner: &str,
        id: &str,
        anchor: Option<String>,
        out: &mut Effects,
    ) -> ResultView {
        let ext = self
            .extensions
            .enabled(owner)
            .ok_or_else(|| format!("{owner} is turned off. Run muxy extension enable {owner}."))?;
        let cmd = ext
            .manifest
            .command(id)
            .ok_or_else(|| format!("{owner} has no command '{id}'"))?;
        if let Some(p) = cmd.action.permission()
            && !ext.allows(p)
        {
            return Err(format!("permission denied ({p})"));
        }
        match cmd.action.clone() {
            Action::Event => self.emit(
                owner,
                &format!("command.{id}"),
                &json!({"extension":owner,"command":id}),
                out,
            )?,
            Action::RunScript { script } => self.start_script(owner, &script, false, out)?,
            Action::TogglePanel { panel, toggle } => {
                self.panel_call(
                    owner,
                    if toggle {
                        "panels.toggle"
                    } else {
                        "panels.open"
                    },
                    &json!({"panelID":panel}),
                    out,
                )?;
            }
            Action::OpenTab { tab_type, data } => {
                self.open_extension_tab(owner, &tab_type, data, out)?;
            }
            Action::OpenModal {
                entry,
                data,
                width,
                height,
                dismiss_on_outside_click,
            } => {
                self.open_modal(
                    owner,
                    &entry,
                    data,
                    [width, height],
                    dismiss_on_outside_click,
                    out,
                )?;
            }
            Action::OpenPopover { popover } => {
                let key = anchor.ok_or("popover needs a bar item")?;
                let p = ext.manifest.popover(&popover).ok_or("missing popover")?;
                let mut view =
                    Surface::new(owner, "popover", &popover, &p.entry, p.default_data.clone());
                view.title = p.title.clone().unwrap_or(popover);
                view.frame = Some(dimensions([Some(p.width), Some(p.height)]));
                view.anchor = Some(key);
                self.host.views.retain(|_, v| v.kind != "popover");
                self.add_view(view, out);
            }
        }
        Ok(V::Null)
    }

    pub(in crate::state) fn open_extension_tab(
        &self,
        owner: &str,
        id: &str,
        data: V,
        out: &mut Effects,
    ) -> Result<(), String> {
        let project = self.state.current_project_id().ok_or("no project")?;
        let (desc, title) = self.extension_tab_descriptor(owner, id, data)?;
        super::super::transact(out, Then::Changed, move |s| {
            s.open_webview(project, desc, &title, false).map(drop)
        });
        Ok(())
    }
    pub(super) fn extension_tab_descriptor(
        &self,
        owner: &str,
        id: &str,
        data: V,
    ) -> Result<(WebviewDescriptor, String), String> {
        self.capabilities.check(Feature::ExtensionWebviews)?;
        let tab = self
            .extensions
            .enabled(owner)
            .and_then(|e| e.manifest.tab_type(id))
            .ok_or("unknown extension tab type")?;
        let title = tab.title.clone();
        let desc = WebviewDescriptor {
            owner: owner.into(),
            kind: id.into(),
            data: if data.is_null() {
                tab.default_data.clone()
            } else {
                data
            },
        };
        Ok((desc, title))
    }

    pub(in crate::state) fn open_modal(
        &mut self,
        owner: &str,
        entry: &str,
        data: V,
        size: [Option<f64>; 2],
        dismiss_on_outside_click: bool,
        out: &mut Effects,
    ) -> Result<PaneId, String> {
        self.capabilities.check(Feature::ExtensionWebviews)?;
        self.extensions
            .enabled(owner)
            .ok_or("disabled")?
            .resource(entry)?;
        if self.host.views.values().any(|v| v.kind == "modal") {
            return Err("another modal is open".into());
        }
        let mut v = Surface::new(owner, "modal", entry, entry, data);
        v.frame = Some(dimensions(size));
        v.dismiss_on_outside_click = dismiss_on_outside_click;
        Ok(self.add_view(v, out))
    }

    fn add_view(&mut self, v: Surface, out: &mut Effects) -> PaneId {
        let id = PaneId::new();
        self.host.views.insert(id, v);
        out.push(Effect::RedrawShared);
        id
    }

    pub(in crate::state) fn sync_sidebar_view(&mut self) {
        let owner = &self.settings.appearance.extension_sidebar;
        self.host
            .views
            .retain(|_, v| v.kind != "sidebar" || v.descriptor.owner == *owner);
        if !self.host.views.values().any(|v| v.kind == "sidebar")
            && let Some(p) = self
                .extensions
                .enabled(owner)
                .and_then(|e| e.manifest.sidebar.as_ref())
        {
            self.host.views.insert(
                PaneId::new(),
                Surface::new(owner, "sidebar", &p.id, &p.entry, p.default_data.clone()),
            );
        }
    }

    fn panel_project(&self) -> Option<ProjectId> {
        self.state
            .current_project()
            .map(|p| p.parent_id.unwrap_or(p.id))
    }
    pub(in crate::state) fn displace_extension(&mut self) {
        let project = self.panel_project();
        self.host
            .views
            .retain(|_, v| !v.dock() || v.project.is_some() && v.project != project);
    }

    fn dock_extension(&mut self, out: &mut Effects) {
        self.displace_composer(out);
        self.claim_dock(out);
    }
    pub(in crate::state) fn claim_dock(&mut self, out: &mut Effects) {
        self.displace_extension();
        let a = &mut self.settings.appearance;
        let old = Box::new(a.clone());
        if !a.agents_panel_detached && !super::super::agents::left(a) {
            a.agents_panel_visible = false;
        }
        if !a.agent_sessions_detached {
            a.agent_sessions_visible = false;
        }
        if *a != *old {
            out.push(Effect::Appearance(old));
        }
    }

    pub(in crate::state) fn panel_call(
        &mut self,
        owner: &str,
        verb: &str,
        args: &V,
        out: &mut Effects,
    ) -> ResultView {
        self.capabilities.check(Feature::ExtensionWebviews)?;
        let name = args["panelID"].as_str().ok_or("missing panelID")?;
        let mut p = self
            .extensions
            .enabled(owner)
            .and_then(|e| e.manifest.panel(name))
            .ok_or("unknown panel")?
            .clone();
        if !self
            .extensions
            .enabled(owner)
            .is_some_and(|e| e.allows("panels:write"))
        {
            return Err("permission denied (panels:write)".into());
        }
        let options = PanelOptions::parse(&args["options"])?;
        let instance = options
            .instance
            .clone()
            .or_else(|| args["instance"].as_str().map(str::to_owned));
        let current = self
            .host
            .views
            .iter()
            .find(|(_, v)| {
                v.visible(self)
                    && v.panel.is_some()
                    && v.descriptor.owner == owner
                    && v.descriptor.kind == name
                    && v.instance == instance
            })
            .map(|(&id, _)| id);
        if verb == "panels.isOpen" {
            return Ok(json!(current.is_some()));
        }
        if verb == "panels.close" || verb == "panels.toggle" && current.is_some() {
            if let Some(id) = current {
                self.request_surface_close(id, out);
            }
            return Ok(V::Null);
        }
        if !matches!(verb, "panels.open" | "panels.toggle" | "panels.update") {
            return Err("invalid panel operation".into());
        }
        if verb == "panels.update" && current.is_none() {
            return Err("panel closed".into());
        }
        if current.is_none() && self.host.views.len() >= MAX_PANELS {
            return Err("too many open panels".into());
        }
        let scope = options.scope.unwrap_or_else(|| {
            current
                .and_then(|id| self.host.views.get(&id)?.panel.as_ref().map(|p| p.scope))
                .unwrap_or(p.scope)
        });
        let project = if scope == PanelScope::Project {
            Some(
                self.panel_project()
                    .ok_or("a project-scoped panel requires an active project")?,
            )
        } else {
            None
        };
        let data = args
            .get("data")
            .cloned()
            .unwrap_or_else(|| p.default_data.clone());
        let mut v = current
            .and_then(|id| self.host.views.remove(&id))
            .unwrap_or_else(|| Surface::new(owner, "panel", name, &p.entry, data));
        if let Some(existing) = v.panel.take() {
            p = existing;
        }
        apply_options(&mut v, &mut p, options);
        if let Some(data) = args.get("data") {
            v.descriptor.data = data.clone();
        }
        if p.mode != Mode::Detached {
            self.dock_extension(out);
        }
        v.title = p.title.clone().unwrap_or_else(|| name.into());
        v.project = project;
        v.instance = instance;
        v.panel = Some(p);
        let id = current.unwrap_or_default();
        if verb != "panels.update" {
            self.host.next += 1;
            v.order = self.host.next;
        }
        self.host.views.insert(id, v);
        if current.is_some() {
            if let Some(data) = args.get("data") {
                super::runtime::evaluate(id, format!("globalThis.__muxyApplyData?.({data})"), out);
            }
            self.announce_panel(id, out);
        }
        out.push(Effect::RedrawShared);
        Ok(V::Null)
    }

    pub(in crate::state) fn panel_state(&self, id: PaneId) -> Option<V> {
        let v = self.host.views.get(&id)?;
        let p = v.panel.as_ref()?;
        let [x, y, frame_width, frame_height] = v.frame.unwrap_or_else(|| {
            p.frame.map_or(Metrics::EXTENSION_FRAME, |f| {
                f.over(Metrics::EXTENSION_FRAME)
            })
        });
        let [width, height] = self.state.window().bounds.map_or_else(
            || self.settings.window.default_size.map(f64::from),
            |b| [b.width, b.height],
        );
        let scale = f64::from(self.settings.appearance.interface_size.multiplier());
        Some(json!({"panelID":p.id,"instance":v.instance,"title":v.title,
            "visible":v.visible(self),"scope":if v.project.is_some(){"project"}else{"global"},
            "chrome":format!("{:?}",p.chrome).to_lowercase(),"transparent":p.transparent.unwrap_or(false),
            "clickThrough":p.click_through,"resizable":p.resizable,"movable":p.movable,"focused":v.focused,"mode":format!("{:?}",p.mode).to_lowercase(),"position":format!("{:?}",p.position).to_lowercase(),"frame":{"x":x,"y":y,"width":frame_width,"height":frame_height},"bounds":{"width":width/scale,"height":height/scale}}))
    }
    fn announce_panel(&self, id: PaneId, out: &mut Effects) {
        if let Some(data) = self.panel_state(id) {
            super::runtime::evaluate(id, format!("globalThis.__muxyApplyPanel?.({data})"), out);
        }
    }

    pub(crate) fn extension_descriptor(&self, id: PaneId) -> Option<&WebviewDescriptor> {
        self.host.views.get(&id).map(|v| &v.descriptor).or_else(|| {
            match &self.state.pane(id)?.content {
                PaneContent::Webview(w) => Some(w),
                _ => None,
            }
        })
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "Core normalizes modal dimensions"
)]
fn dimensions([w, h]: [Option<f64>; 2]) -> [f32; 4] {
    let mut m = muxy_app_core::webview::ModalOptions::default();
    m.width = w.unwrap_or(m.width);
    m.height = h.unwrap_or(m.height);
    let m = m.normalized();
    [0., 0., m.width as f32, m.height as f32]
}

#[cfg(not(windows))]
#[allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "Panel layout and input closures share the same bounded frame"
)]
pub(crate) fn panels(
    d: &Desktop,
    k: &Kit,
    cx: &Cx<Desktop>,
    mut workspace: El,
    stack: &mut OverlayStack<Desktop>,
) -> (El, Vec<El>) {
    let s = &d.model;
    let m = *k.ext::<Metrics>();
    let scale = m.multiplier();
    let mut floats = vec![];
    let mut views: Vec<_> = s
        .host
        .views
        .iter()
        .filter(|(_, v)| v.visible(s) && v.kind != "sidebar")
        .collect();
    views.sort_by_key(|(_, v)| v.order);
    for (&id, v) in views {
        let key = format!("extension-{id}");
        let close = move |d: &mut Desktop, tx: &mut Tx| {
            dispatch(
                d,
                change(move |s, out| {
                    s.request_surface_close(id, out);
                }),
                tx,
            );
        };
        let content = col().key(format!("pane-{id}")).w_full().h_full();
        let page = super::super::webview::pane(d, Win::Main, id, content, k);
        let Some(p) = v.panel.as_ref() else {
            let [_, _, w, h] = v.frame.unwrap_or(Metrics::AGENTS_FRAME);
            if let Some(anchor) = &v.anchor {
                let page = page.h((h * scale).min(cx.window_height() - m.panel_margin()));
                stack.anchored_popover(
                    anchor,
                    Popover {
                        name: &v.title,
                        placement: Placement::BottomEnd,
                        boundary: None,
                        width: Some(w * scale),
                        body: page,
                    },
                    close,
                );
            } else {
                stack.page_dialog(
                    &key,
                    &v.title,
                    page,
                    [w * scale, h * scale],
                    v.dismiss_on_outside_click,
                    close,
                );
            }
            continue;
        };
        let bottom = p.position == Position::Bottom;
        let frame = v.frame.unwrap_or_else(|| {
            p.frame.map_or(Metrics::EXTENSION_FRAME, |f| {
                f.over(Metrics::EXTENSION_FRAME)
            })
        });
        let floating = FloatingPanel {
            frame,
            area: [cx.window_width() / scale, cx.window_height() / scale],
            minimum: p
                .min_size
                .map_or(Metrics::AGENTS_MIN, |m| [m.width, m.height]),
        }
        .bounded();
        let drag = move |d: &mut Desktop, g: &mut rune::Drag, edge, tx: &mut Tx| {
            if let Some(v) = d.model.host.views.get_mut(&id) {
                if edge != [0, 0] && v.panel.as_ref().is_some_and(|p| !p.resizable) {
                    return;
                }
                v.frame = Some(floating.drag(g, edge, scale));
                tx.instant();
                dispatch(d, change(move |s, out| s.announce_panel(id, out)), tx);
            }
        };
        let mut body = col().w_full().h_full();
        if !v.transparent() {
            body = body.fill(k.c.bg_base);
        }
        if !p.hide_topbar && p.chrome != muxy_app_core::extensions::panels::PanelChrome::None {
            let mut bar = Frame::header(k, &v.title, None).gap(0.);
            let mut button = |control,
                              icon,
                              label: std::borrow::Cow<'static, str>,
                              mode: Option<Mode>,
                              pos: Option<Position>| {
                if p.hides(control) {
                    return;
                }
                let owner = v.descriptor.owner.clone();
                let args = json!({"panelID":p.id,"instance":v.instance,"options":{"mode":mode.map(|x|format!("{x:?}").to_lowercase()),"position":pos.map(|x|format!("{x:?}").to_lowercase())}});
                let btn = Frame::action(k, icon, label, false);
                bar.push_child(btn.on_press(move |d: &mut Desktop, tx: &mut Tx| {
                    if mode.is_none() && pos.is_none() {
                        return close(d, tx);
                    }
                    let (owner, mut a) = (owner.clone(), args.clone());
                    if let Some(o) = a["options"].as_object_mut() {
                        o.retain(|_, v| !v.is_null());
                    }
                    dispatch(
                        d,
                        change(move |s, out| {
                            if let Err(e) = s.panel_call(&owner, "panels.update", &a, out) {
                                s.fail(e, out);
                            }
                        }),
                        tx,
                    );
                }));
            };
            if p.mode == Mode::Detached {
                button(
                    PanelControl::Detach,
                    Icon::PanelRight,
                    tr!("Dock Panel"),
                    Some(Mode::Pinned),
                    None,
                );
            } else {
                button(
                    PanelControl::Position,
                    if bottom {
                        Icon::PanelRight
                    } else {
                        Icon::PanelBottom
                    },
                    if bottom {
                        tr!("Move to Right")
                    } else {
                        tr!("Move to Bottom")
                    },
                    None,
                    Some(if bottom {
                        Position::Right
                    } else {
                        Position::Bottom
                    }),
                );
                if p.mode == Mode::Pinned {
                    button(
                        PanelControl::Pin,
                        Icon::PinOff,
                        tr!("Float Panel"),
                        Some(Mode::Floating),
                        None,
                    );
                } else {
                    button(
                        PanelControl::Pin,
                        Icon::Pin,
                        tr!("Dock Panel"),
                        Some(Mode::Pinned),
                        None,
                    );
                }
                button(
                    PanelControl::Detach,
                    Icon::Maximize,
                    tr!("Pop Out Panel"),
                    Some(Mode::Detached),
                    None,
                );
            }
            button(PanelControl::Close, Icon::X, tr!("Close"), None, None);
            if p.mode == Mode::Detached && p.movable {
                bar = bar.on_drag(move |d, g, tx| drag(d, g, [0, 0], tx));
            }
            body.push_child(bar);
        }
        body.push_child(page.min_h(0.).flex_basis(0.).grow(1.));
        if p.mode == Mode::Detached {
            if p.chrome == muxy_app_core::extensions::panels::PanelChrome::None {
                let [x, y, w, h] = floating.frame.map(|v| v * scale);
                floats.push(body.key(key).absolute(x, y).size(w, h));
            } else {
                floats.push(floating.build(k, &key, body, drag));
            }
            continue;
        }
        let [_, _, w, h] = frame;
        let size = [w * scale, h * scale];
        let frame = Frame {
            placement: if bottom {
                PanelPlacement::Bottom
            } else {
                PanelPlacement::Right
            },
            size,
            min: [m.panel_min_width(), m.panel_min_height()],
            max: [m.panel_max_width(), m.panel_max_height()],
        };
        let panel = frame
            .wrap(k, &v.title, body, move |d: &mut Desktop, [w, h], _, _| {
                if let Some(v) = d.model.host.views.get_mut(&id) {
                    v.frame = Some([0., 0., w / scale, h / scale]);
                }
            })
            .key(key);
        workspace = if p.mode == Mode::Floating {
            workspace.child(panel.pin(None, None, Some(0.), Some(0.)))
        } else {
            let host = if bottom { col() } else { row() };
            host.grow(1.)
                .min_h(0.)
                .min_w(0.)
                .flex_basis(0.)
                .child(workspace)
                .child(panel)
        };
    }
    (workspace, floats)
}

fn apply_options(v: &mut Surface, p: &mut Panel, options: PanelOptions) {
    if options.min_size.is_some() {
        p.min_size = options.min_size;
    }
    if options.max_size.is_some() {
        p.max_size = options.max_size;
    }
    if options.transparent.is_some() {
        p.transparent = options.transparent;
    }
    p.chrome = options.chrome.unwrap_or(p.chrome);
    p.movable = options.movable.unwrap_or(p.movable);
    p.resizable = options.resizable.unwrap_or(p.resizable);
    p.click_through = options.click_through.unwrap_or(p.click_through);
    if let Some(mode) = options.mode {
        p.mode = mode;
    }
    if let Some(pos) = options.position {
        p.position = pos;
    }
    if let Some(frame) = options.frame {
        p.frame = Some(frame);
        v.frame = Some(frame.over(v.frame.unwrap_or(Metrics::EXTENSION_FRAME)));
    }
    if let Some(t) = options.title {
        p.title = t.into_option();
    }
    if let Some(controls) = options.hidden_controls {
        p.hidden_controls = controls;
    }
    p.scope = options.scope.unwrap_or(p.scope);
}
