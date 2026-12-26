use muxy_app_core::extensions::PanelControl as Hidden;
use muxy_app_core::extensions::panels::{
    FrameSpec, MAX_PANELS, PanelChrome, PanelOptions, PanelScope, Rect, SizeSpec,
};
use muxy_app_core::{PanelSizes, Project, ProjectId};
use muxy_ui::floating::{FloatingFrame, SizeLimits};
use muxy_ui::panel::{
    PanelId, PanelMode, PanelPlacement, PanelPosition, PanelResizeState, PanelSizeBounds,
};
use muxy_ui::runtime::{self, Context, Entity, FocusHandle, Window};
use muxy_ui::task::then;
use muxy_ui::webview::assets::Source;
use serde_json::{Value, json};

use super::panel_sessions::SavedPanel;
use super::{AppModel, Page, Request, Surface, SurfaceKind, Webview};
use crate::l10n::tr;

const DEFAULT_WIDTH: f32 = 360.0;
const DEFAULT_HEIGHT: f32 = 260.0;
const DEFAULT_FRAME: [f32; 4] = [80.0, 80.0, DEFAULT_WIDTH, DEFAULT_HEIGHT];
const CASCADE: f32 = 24.0;
const MIN_SIZE: (f32, f32) = (24.0, 24.0);

#[derive(Clone, Debug, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Mirrors the manifest's independent panel flags"
)]
pub(super) struct Style {
    pub frame: FrameSpec,
    pub min_size: Option<SizeSpec>,
    pub max_size: Option<SizeSpec>,
    pub chrome: PanelChrome,
    pub transparent: Option<bool>,
    pub click_through: bool,
    pub movable: bool,
    pub resizable: bool,
    pub scope: PanelScope,
}

impl Style {
    fn transparent_with(&self, options: &PanelOptions) -> bool {
        options
            .transparent
            .or(self.transparent)
            .unwrap_or(options.chrome.unwrap_or(self.chrome) == PanelChrome::None)
    }
}

#[derive(Clone)]
pub(super) struct Definition {
    pub source: Source,
    pub title: Option<String>,
    pub position: PanelPosition,
    pub mode: PanelMode,
    pub detached: bool,
    pub default_data: Value,
    pub allows_mode_selection: bool,
    pub allows_detach_selection: bool,
    pub style: Style,
}

#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent panel state flags"
)]
pub(crate) struct Panel {
    pub surface: Surface,
    pub owner: String,
    pub kind: String,
    pub instance: Option<String>,
    pub title: Option<String>,
    pub placement: PanelPlacement,
    pub resize: PanelResizeState,
    pub controls: [FocusHandle; 5],
    pub header_controls: Vec<FocusHandle>,
    pub detached: bool,
    pub transparent: bool,
    pub frame: FloatingFrame,
    pub limits: SizeLimits,
    pub chrome: PanelChrome,
    pub click_through: bool,
    pub movable: bool,
    pub resizable: bool,
    pub scope: Option<ProjectId>,
    sized_for: Option<ProjectId>,
    own_size: bool,
    pub hidden_controls: Option<Vec<Hidden>>,
    pub hit_regions: Option<Vec<Rect>>,
    pub drag_regions: Vec<Rect>,
    reported: Option<(u64, Value)>,
    closing: bool,
    focused: bool,
}

impl Panel {
    fn is_focused(&self, window: &Window, cx: &runtime::App) -> bool {
        self.surface.view.read(cx).focus.is_focused(window)
            || self
                .controls
                .iter()
                .chain(&self.header_controls)
                .any(|focus| focus.is_focused(window))
    }

    fn apply_style(&mut self, options: &PanelOptions, area: runtime::Size<f32>) {
        let size = |size: SizeSpec| runtime::Size {
            width: size.width,
            height: size.height,
        };
        if options.min_size.is_some() || options.max_size.is_some() {
            let min = options.min_size.map_or(self.limits.min, size);
            let max = options.max_size.map_or(self.limits.max, size);
            self.limits = SizeLimits::new(min, max);
        }
        if let Some(frame) = options.frame {
            let fitted = FloatingFrame::from_array(frame.over(self.frame.to_array()))
                .clamped(area, self.limits);
            self.frame = FloatingFrame {
                width: frame.width.map_or(self.frame.width, |_| fitted.width),
                height: frame.height.map_or(self.frame.height, |_| fitted.height),
                ..fitted
            };
        }
        self.chrome = options.chrome.unwrap_or(self.chrome);
        self.click_through = options.click_through.unwrap_or(self.click_through);
        self.movable = options.movable.unwrap_or(self.movable);
        self.resizable = options.resizable.unwrap_or(self.resizable);
        if let Some(title) = &options.title {
            self.title = title.clone().into_option();
        }
        if let Some(hidden) = &options.hidden_controls {
            self.hidden_controls = Some(hidden.clone());
        }
        if let Some(regions) = &options.hit_regions {
            self.hit_regions = regions.clone().into_option();
        }
        if let Some(regions) = &options.drag_regions {
            self.drag_regions.clone_from(regions);
        }
    }

    fn place(&mut self, frame: FloatingFrame, area: runtime::Size<f32>) {
        let shown = self.frame.clamped(area, self.limits);
        let keep = |saved: f32, shown: f32, next: f32| {
            if (next - shown).abs() < f32::EPSILON {
                saved
            } else {
                next
            }
        };
        self.frame = FloatingFrame {
            width: keep(self.frame.width, shown.width, frame.width),
            height: keep(self.frame.height, shown.height, frame.height),
            ..frame
        };
    }

    pub(crate) fn pointer_regions(&self) -> Option<&[Rect]> {
        if !self.detached {
            return None;
        }
        match &self.hit_regions {
            Some(regions) => Some(regions),
            None if self.click_through => Some(&[]),
            None => None,
        }
    }

    pub(crate) fn mode_name(&self) -> &'static str {
        if self.detached {
            "detached"
        } else if self.placement.mode == PanelMode::Pinned {
            "pinned"
        } else {
            "floating"
        }
    }
}

fn limits_of(min: Option<SizeSpec>, max: Option<SizeSpec>) -> SizeLimits {
    let min = min.map_or(
        runtime::Size {
            width: MIN_SIZE.0,
            height: MIN_SIZE.1,
        },
        |size| runtime::Size {
            width: size.width,
            height: size.height,
        },
    );
    let max = max.map_or(
        runtime::Size {
            width: f32::INFINITY,
            height: f32::INFINITY,
        },
        |size| runtime::Size {
            width: size.width,
            height: size.height,
        },
    );
    SizeLimits::new(min, max)
}

fn rect_json(frame: FloatingFrame) -> Value {
    json!({"x": frame.x, "y": frame.y, "width": frame.width, "height": frame.height})
}

impl AppModel {
    pub(super) fn register_demo_panels(&mut self) {
        for (id, position) in [
            ("right", PanelPosition::Right),
            ("bottom", PanelPosition::Bottom),
        ] {
            self.webviews.registered_panels.insert(
                ("foundation".into(), id.into()),
                Definition {
                    source: Source {
                        owner: "foundation".into(),
                        directory: std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                            .join("fixtures/webview"),
                        entry: "panel.html".into(),
                    },
                    title: Some("Webview Panel".into()),
                    position,
                    mode: PanelMode::Floating,
                    detached: false,
                    default_data: Value::Null,
                    allows_mode_selection: true,
                    allows_detach_selection: true,
                    style: Style {
                        movable: true,
                        resizable: true,
                        ..Style::default()
                    },
                },
            );
        }
    }

    pub(super) fn register_extension_panel(
        &mut self,
        extension: &muxy_app_core::extensions::Extension,
        panel: &muxy_app_core::extensions::Panel,
    ) {
        use muxy_app_core::extensions::{PanelMode as Mode, PanelPosition as Position};
        self.webviews.registered_panels.insert(
            (extension.name.clone(), panel.id.clone()),
            Definition {
                source: Source {
                    owner: extension.name.clone(),
                    directory: extension.directory.clone(),
                    entry: panel.entry.clone(),
                },
                title: panel.title.clone(),
                position: match panel.position {
                    Position::Right => PanelPosition::Right,
                    Position::Bottom => PanelPosition::Bottom,
                },
                mode: match panel.mode {
                    Mode::Floating | Mode::Detached => PanelMode::Floating,
                    Mode::Pinned => PanelMode::Pinned,
                },
                detached: panel.mode == Mode::Detached,
                default_data: panel.default_data.clone(),
                allows_mode_selection: panel.allows_mode_selection(),
                allows_detach_selection: panel.allows_detach_selection(),
                style: Style {
                    frame: panel.frame.unwrap_or_default(),
                    min_size: panel.min_size,
                    max_size: panel.max_size,
                    chrome: panel.chrome,
                    transparent: panel.transparent,
                    click_through: panel.click_through,
                    movable: panel.movable,
                    resizable: panel.resizable,
                    scope: panel.scope,
                },
            },
        );
    }

    pub(super) fn panel_request(
        &mut self,
        view: &Entity<Webview>,
        request: &Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let args = &request.body["args"];
        let owner = view.read(cx).source.owner.clone();
        self.panel_operation(
            &owner,
            request.body["verb"].as_str().unwrap_or(""),
            args,
            window,
            cx,
        )
    }

    pub(super) fn own_panel_request(
        &mut self,
        id: &PanelId,
        request: &Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let args = &request.body["args"];
        self.measure_panel_area(window);
        match request.body["verb"].as_str().unwrap_or("") {
            "panel.update" => {
                let options = PanelOptions::parse(&args["options"])?;
                self.update_and_announce_panel(id, &options, window, cx)?;
                Ok(self.panel_state(id).unwrap_or(Value::Null))
            }
            "panel.raise" => {
                self.raise_floating(id, cx);
                Ok(Value::Null)
            }
            _ => Ok(self.panel_state(id).unwrap_or(Value::Null)),
        }
    }

    pub(in crate::model) fn panel_operation(
        &mut self,
        owner: &str,
        verb: &str,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        self.open_restored_panel(window, cx);
        self.measure_panel_area(window);
        let owner = owner.to_owned();
        if verb == "panels.list" {
            return Ok(Value::Array(
                self.open_panels(&owner)
                    .filter_map(|id| self.panel_state(id))
                    .collect(),
            ));
        }
        let kind = args["panelID"].as_str().filter(|kind| !kind.is_empty());
        let options = PanelOptions::parse(&args["options"])?;
        let instance = match &args["instance"] {
            Value::Null => options.instance.clone(),
            Value::String(name) if muxy_app_core::extensions::panels::valid_instance(name) => {
                Some(name.clone())
            }
            _ => return Err("instance must be 1 to 64 letters, digits, '.', '_', or '-'".into()),
        };
        if verb == "panels.close" {
            if let Some(kind) = kind {
                self.dismiss_webview_panel(&panel_id(&owner, kind, instance.as_deref()), cx);
            }
            return Ok(Value::Null);
        }
        let kind = kind.ok_or("missing argument 'panel'")?;
        let id = panel_id(&owner, kind, instance.as_deref());
        if verb == "panels.update" {
            if !self.webviews.panels.contains_key(&id) {
                return Err(format!("panel '{kind}' is not open"));
            }
            self.update_and_announce_panel(&id, &options, window, cx)?;
            return Ok(self.panel_state(&id).unwrap_or(Value::Null));
        }
        let definition = self
            .webviews
            .registered_panels
            .get(&(owner.clone(), kind.into()))
            .cloned()
            .ok_or_else(|| format!("unknown panel '{kind}'"))?;
        if verb == "panels.toggle" && self.webview_panel_shown(&id) {
            self.remove_webview_panel(&id, cx);
            return Ok(Value::Null);
        }
        let data = Some(&args["data"]).filter(|data| !data.is_null());
        if let Some(panel) = self.webviews.panels.get(&id) {
            let mut options = options;
            if panel.scope.is_some() {
                options.scope.get_or_insert(PanelScope::Project);
            }
            self.update_webview_panel(&id, &options, window, cx)?;
            let Some(panel) = self.webviews.panels.get(&id) else {
                return Ok(Value::Null);
            };
            panel.surface.view.update(cx, |view, cx| {
                if let Some(data) = data {
                    view.update_content(data.clone(), &self.theme, self.metrics, cx);
                }
                if self.overlay.is_none() {
                    view.focus.focus(window, cx);
                }
            });
            if panel.detached {
                self.raise_floating(&id, cx);
            } else {
                let placement = panel.placement.clone();
                self.place_panel(placement, cx);
            }
            self.focus_owner.settle();
            self.panel_event("panel.opened", &owner, kind, instance.as_deref(), cx);
            return Ok(self.panel_state(&id).unwrap_or(Value::Null));
        }
        let data = data
            .cloned()
            .unwrap_or_else(|| definition.default_data.clone());
        self.create_panel(
            &owner,
            kind,
            instance.as_deref(),
            definition,
            data,
            &options,
            window,
            cx,
        )?;
        if self.overlay.is_none()
            && let Some(panel) = self.webviews.panels.get(&id)
        {
            panel.surface.view.read(cx).focus.clone().focus(window, cx);
        }
        self.focus_owner.settle();
        self.panel_event("panel.opened", &owner, kind, instance.as_deref(), cx);
        cx.notify();
        Ok(self.panel_state(&id).unwrap_or(Value::Null))
    }

    #[allow(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "One panel's whole opening"
    )]
    fn create_panel(
        &mut self,
        owner: &str,
        kind: &str,
        instance: Option<&str>,
        definition: Definition,
        data: Value,
        options: &PanelOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let layout = if instance.is_none() {
            self.settings.panel_layout(owner, kind)
        } else {
            muxy_app_core::settings::PanelLayout::default()
        };
        let detached = match options.mode {
            Some(mode) => mode == muxy_app_core::extensions::PanelMode::Detached,
            None => layout
                .detached
                .filter(|_| definition.allows_detach_selection)
                .unwrap_or(definition.detached),
        };
        let id = panel_id(owner, kind, instance);
        if self.webviews.panels.contains_key(&id) {
            return Err(format!("panel '{kind}' is already open"));
        }
        if self.panel_count(owner) >= MAX_PANELS {
            return Err(format!(
                "an extension keeps at most {MAX_PANELS} panels open"
            ));
        }
        let scope = self.panel_scope(options.scope.unwrap_or(definition.style.scope))?;
        let transparent = definition.style.transparent_with(options);
        let surface = self.create_page_surface(
            Page {
                source: definition.source.clone(),
                instance: kind.into(),
                data,
                kind: SurfaceKind::Panel,
                panel_instance: instance.map(Into::into),
                transparent,
            },
            window,
            cx,
        )?;
        let mode = self.docked_mode(owner, kind, &definition);
        let placement = PanelPlacement::new(id.clone(), definition.position, mode);
        let header_buttons = self
            .extensions
            .registry
            .enabled(owner)
            .and_then(|extension| extension.manifest.panel(kind))
            .map_or(0, |panel| panel.header_buttons.len());
        let sized_for = self.state.current_project_id();
        let own_size = self.detached_size(sized_for, owner, kind, instance);
        let mut base = layout
            .frame
            .unwrap_or_else(|| self.first_frame(owner, &definition.style));
        if let Some([width, height]) = own_size {
            base[2] = width;
            base[3] = height;
        }
        let style = &definition.style;
        self.webviews.panels.insert(
            id.clone(),
            Panel {
                surface,
                owner: owner.into(),
                kind: kind.into(),
                instance: instance.map(Into::into),
                title: definition.title,
                placement,
                resize: PanelResizeState::default(),
                controls: std::array::from_fn(|_| cx.focus_handle()),
                header_controls: (0..header_buttons).map(|_| cx.focus_handle()).collect(),
                detached: false,
                transparent,
                frame: FloatingFrame::from_array(base),
                limits: limits_of(style.min_size, style.max_size),
                chrome: style.chrome,
                click_through: style.click_through,
                movable: style.movable,
                resizable: style.resizable,
                scope,
                sized_for,
                own_size: own_size.is_some(),
                hidden_controls: None,
                hit_regions: None,
                drag_regions: Vec::new(),
                reported: None,
                closing: false,
                focused: false,
            },
        );
        let options = PanelOptions {
            transparent: None,
            mode: options.mode.or(Some(if detached {
                muxy_app_core::extensions::PanelMode::Detached
            } else if mode == PanelMode::Pinned {
                muxy_app_core::extensions::PanelMode::Pinned
            } else {
                muxy_app_core::extensions::PanelMode::Floating
            })),
            ..options.clone()
        };
        if let Err(error) = self.update_webview_panel(&id, &options, window, cx) {
            self.webviews.panels.remove(&id);
            self.panels.remove(&id);
            return Err(error);
        }
        if let Some(panel) = self.webviews.panels.get(&id)
            && !panel.detached
        {
            let placement = panel.placement.clone();
            self.place_panel(placement, cx);
        }
        Ok(())
    }

    fn panel_count(&self, owner: &str) -> usize {
        self.open_panels(owner).count()
    }

    fn open_panels<'a>(&'a self, owner: &'a str) -> impl Iterator<Item = &'a PanelId> + 'a {
        self.webviews
            .panels
            .iter()
            .filter(move |(id, panel)| {
                panel.owner == owner && (panel.detached || self.panels.placement(id).is_some())
            })
            .map(|(id, _)| id)
    }

    fn measure_panel_area(&mut self, window: &Window) {
        let viewport = window.viewport_size();
        self.webviews.area = runtime::Size {
            width: f32::from(viewport.width),
            height: f32::from(viewport.height),
        };
    }

    fn update_and_announce_panel(
        &mut self,
        id: &PanelId,
        options: &PanelOptions,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let shown = self.webview_panel_shown(id);
        self.update_webview_panel(id, options, window, cx)?;
        if !shown
            && self.webview_panel_shown(id)
            && let Some(panel) = self.webviews.panels.get(id)
        {
            self.panel_event(
                "panel.opened",
                &panel.owner,
                &panel.kind,
                panel.instance.as_deref(),
                cx,
            );
        }
        Ok(())
    }

    fn first_frame(&self, owner: &str, style: &Style) -> [f32; 4] {
        #[allow(
            clippy::cast_precision_loss,
            reason = "At most a few dozen detached panels"
        )]
        let cascade = self.detached_count(owner) as f32 * CASCADE;
        style.frame.over([
            DEFAULT_FRAME[0] + cascade,
            DEFAULT_FRAME[1] + cascade,
            DEFAULT_FRAME[2],
            DEFAULT_FRAME[3],
        ])
    }

    fn detached_count(&self, owner: &str) -> usize {
        self.webviews
            .panels
            .values()
            .filter(|panel| panel.owner == owner && panel.detached)
            .count()
    }

    fn panel_scope(&self, scope: PanelScope) -> Result<Option<ProjectId>, String> {
        match scope {
            PanelScope::Global => Ok(None),
            PanelScope::Project => self
                .state
                .current_project()
                .map(Project::root_id)
                .map(Some)
                .ok_or_else(|| "a project-scoped panel requires an active project".into()),
        }
    }

    pub(in crate::model) fn update_webview_panel(
        &mut self,
        id: &PanelId,
        options: &PanelOptions,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        use muxy_app_core::extensions::{PanelMode as Mode, PanelPosition as Position};
        let scope = options
            .scope
            .map(|scope| self.panel_scope(scope))
            .transpose()?;
        let Some(panel) = self.webviews.panels.get(id) else {
            return Err("panel is not open".into());
        };
        if options
            .transparent
            .is_some_and(|transparent| transparent != panel.transparent)
        {
            return Err("transparent can only be chosen when the panel opens".into());
        }
        let root = self.state.current_project().map(Project::root_id);
        if scope
            .unwrap_or(panel.scope)
            .is_none_or(|scope| Some(scope) == root)
        {
            self.size_panel_for_current_project(id, cx);
        }
        let area = self.floating_area_for(id, window);
        let Some(panel) = self.webviews.panels.get_mut(id) else {
            return Err("panel is not open".into());
        };
        let was_detached = panel.detached;
        let mut placement_changed = false;
        if let Some(mode) = options.mode {
            panel.detached = mode == Mode::Detached;
            let docked = match mode {
                Mode::Pinned => Some(PanelMode::Pinned),
                Mode::Floating => Some(PanelMode::Floating),
                Mode::Detached => None,
            };
            if let Some(docked) = docked
                && panel.placement.mode != docked
            {
                panel.placement.mode = docked;
                placement_changed = true;
            }
        }
        if let Some(position) = options.position {
            let position = match position {
                Position::Right => PanelPosition::Right,
                Position::Bottom => PanelPosition::Bottom,
            };
            placement_changed |= panel.placement.position != position;
            panel.placement.position = position;
        }
        if let Some(scope) = scope {
            panel.scope = scope;
        }
        panel.apply_style(options, area);
        let detached = panel.detached;
        let placement = panel.placement.clone();
        panel.resize.end();
        if detached && !was_detached {
            self.panels.remove(id);
            self.floating.stack.raise(id);
        } else if !detached && (was_detached || placement_changed) {
            self.place_panel(placement, cx);
        }
        cx.notify();
        Ok(())
    }

    pub(crate) fn panel_state(&self, id: &PanelId) -> Option<Value> {
        let panel = self.webviews.panels.get(id)?;
        let area = self.webviews.area;
        let frame = panel.frame.clamped(area, panel.limits);
        Some(json!({
            "panelID": panel.kind,
            "instance": panel.instance,
            "mode": panel.mode_name(),
            "position": match panel.placement.position {
                PanelPosition::Right => "right",
                PanelPosition::Bottom => "bottom",
            },
            "visible": self.webview_panel_shown(id),
            "frame": rect_json(frame),
            "bounds": {"width": area.width, "height": area.height},
            "scope": if panel.scope.is_some() { "project" } else { "global" },
            "chrome": match panel.chrome {
                PanelChrome::Standard => "standard",
                PanelChrome::None => "none",
            },
            "transparent": panel.transparent,
            "clickThrough": panel.click_through,
            "movable": panel.movable,
            "resizable": panel.resizable,
            "title": panel.title,
            "focused": panel.focused,
        }))
    }

    pub(crate) fn webview_panel_shown(&self, id: &PanelId) -> bool {
        self.panels.placement(id).is_some()
            || self.webviews.panels.get(id).is_some_and(|panel| {
                panel.detached
                    && panel.scope.is_none_or(|scope| {
                        self.state.current_project().map(Project::root_id) == Some(scope)
                    })
            })
    }

    pub(crate) fn detached_webview_panels(&self) -> Vec<PanelId> {
        self.webviews
            .panels
            .iter()
            .filter(|(id, panel)| panel.detached && self.webview_panel_shown(id))
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub(crate) fn detached_webview_geometry(
        &self,
        id: &PanelId,
        window: &Window,
    ) -> Option<(FloatingFrame, SizeLimits)> {
        let panel = self
            .webviews
            .panels
            .get(id)
            .filter(|panel| panel.detached)?;
        Some((
            panel
                .frame
                .clamped(self.floating_area_for(id, window), panel.limits),
            panel.limits,
        ))
    }

    pub(in crate::model) fn set_detached_webview_frame(
        &mut self,
        id: &PanelId,
        frame: FloatingFrame,
    ) {
        let area = self.webviews.area;
        if let Some(panel) = self.webviews.panels.get_mut(id) {
            panel.place(frame, area);
        }
    }

    pub(in crate::model) fn save_detached_webview_frame(
        &mut self,
        id: &PanelId,
        resized: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self
            .webviews
            .panels
            .get_mut(id)
            .filter(|panel| panel.instance.is_none())
        else {
            return;
        };
        let (owner, kind) = (panel.owner.clone(), panel.kind.clone());
        let (frame, project) = (panel.frame, panel.sized_for);
        panel.own_size |= resized;
        let mut layout = self.settings.panel_layout(&owner, &kind);
        let [width, height] = if resized && project.is_none() {
            [frame.width, frame.height]
        } else {
            self.shared_detached_size(&owner, &kind)
        };
        layout.frame = Some([frame.x, frame.y, width, height]);
        self.save_panel_layout(&owner, &kind, layout, cx);
        if resized
            && let Some(sizes) = project.and_then(|project| self.state.panel_sizes_mut(project))
        {
            let mut size = sizes.get(&owner, &kind);
            size.detached = Some([frame.width, frame.height]);
            sizes.set(&owner, &kind, size);
            self.save(cx);
        }
    }

    fn panel_sizes(&self, project: Option<ProjectId>) -> &PanelSizes {
        project
            .and_then(|project| self.state.project(project))
            .map_or(&self.webviews.projectless_panel_sizes, |project| {
                &project.panel_sizes
            })
    }

    fn panel_sizes_mut(&mut self, project: Option<ProjectId>) -> &mut PanelSizes {
        project
            .and_then(|project| self.state.panel_sizes_mut(project))
            .unwrap_or(&mut self.webviews.projectless_panel_sizes)
    }

    fn detached_size(
        &self,
        project: Option<ProjectId>,
        owner: &str,
        kind: &str,
        instance: Option<&str>,
    ) -> Option<[f32; 2]> {
        if instance.is_some() {
            return None;
        }
        self.panel_sizes(project).get(owner, kind).detached
    }

    fn shared_detached_size(&self, owner: &str, kind: &str) -> [f32; 2] {
        let [_, _, width, height] = self
            .settings
            .panel_layout(owner, kind)
            .frame
            .unwrap_or_else(|| {
                self.webviews
                    .registered_panels
                    .get(&(owner.to_owned(), kind.to_owned()))
                    .map_or(DEFAULT_FRAME, |definition| {
                        definition.style.frame.over(DEFAULT_FRAME)
                    })
            });
        [width, height]
    }

    pub(crate) fn docked_panel_size(&self, panel: &Panel) -> f32 {
        let size = self
            .panel_sizes(panel.sized_for)
            .get(&panel.owner, &panel.kind);
        match panel.placement.position {
            PanelPosition::Right => size.right.unwrap_or(DEFAULT_WIDTH),
            PanelPosition::Bottom => size.bottom.unwrap_or(DEFAULT_HEIGHT),
        }
    }

    pub(crate) fn resize_docked_panel(
        &mut self,
        id: &PanelId,
        dimension: f32,
        bounds: PanelSizeBounds,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.webviews.panels.get(id) else {
            return;
        };
        let (position, project) = (panel.placement.position, panel.sized_for);
        let (owner, kind) = (panel.owner.clone(), panel.kind.clone());
        let resizing = panel.resize.is_active();
        let shown = bounds.clamp(self.docked_panel_size(panel));
        if (dimension - shown).abs() >= f32::EPSILON {
            let sizes = self.panel_sizes_mut(project);
            let mut size = sizes.get(&owner, &kind);
            match position {
                PanelPosition::Right => size.right = Some(dimension),
                PanelPosition::Bottom => size.bottom = Some(dimension),
            }
            sizes.set(&owner, &kind, size);
        }
        if !resizing {
            self.save(cx);
        }
        cx.notify();
    }

    fn switch_panel_sizes(&mut self, cx: &mut Context<Self>) {
        let shown: Vec<_> = self
            .webviews
            .panels
            .keys()
            .filter(|id| self.webview_panel_shown(id))
            .cloned()
            .collect();
        for id in shown {
            self.size_panel_for_current_project(&id, cx);
        }
    }

    fn size_panel_for_current_project(&mut self, id: &PanelId, cx: &mut Context<Self>) {
        let project = self.state.current_project_id();
        if self
            .webviews
            .panels
            .get(id)
            .is_none_or(|panel| panel.sized_for == project)
        {
            return;
        }
        if self
            .floating
            .drag
            .as_ref()
            .is_some_and(|(dragged, _)| dragged == id)
        {
            self.finish_floating_drag(cx);
        }
        let Some(panel) = self.webviews.panels.get(id) else {
            return;
        };
        let own_size = self.detached_size(
            project,
            &panel.owner,
            &panel.kind,
            panel.instance.as_deref(),
        );
        let size = own_size.or_else(|| {
            panel
                .own_size
                .then(|| self.shared_detached_size(&panel.owner, &panel.kind))
        });
        if let Some(panel) = self.webviews.panels.get_mut(id) {
            panel.resize.end();
            panel.sized_for = project;
            panel.own_size = own_size.is_some();
            if let Some([width, height]) = size {
                panel.frame.width = width;
                panel.frame.height = height;
            }
        }
    }

    fn save_panel_layout(
        &mut self,
        owner: &str,
        kind: &str,
        layout: muxy_app_core::settings::PanelLayout,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = self.settings.set_panel_layout(
            owner,
            kind,
            layout,
            &self.path.with_file_name("settings.toml"),
        ) {
            self.fail(
                tr!("Could not save the panel layout: %@", error.to_string()).to_string(),
                cx,
            );
        }
    }

    pub(crate) fn toggle_webview_panel_detached(
        &mut self,
        id: &PanelId,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        use muxy_app_core::extensions::PanelMode as Mode;
        let Some(panel) = self.webviews.panels.get(id) else {
            return;
        };
        let detached = !panel.detached;
        let (owner, kind, unnamed) = (
            panel.owner.clone(),
            panel.kind.clone(),
            panel.instance.is_none(),
        );
        let mode = if detached {
            Mode::Detached
        } else if panel.placement.mode == PanelMode::Pinned {
            Mode::Pinned
        } else {
            Mode::Floating
        };
        let options = PanelOptions {
            mode: Some(mode),
            ..PanelOptions::default()
        };
        if let Err(error) = self.update_webview_panel(id, &options, window, cx) {
            self.fail(error, cx);
            return;
        }
        if unnamed {
            let mut layout = self.settings.panel_layout(&owner, &kind);
            layout.detached = Some(detached);
            self.save_panel_layout(&owner, &kind, layout, cx);
        }
    }

    pub(in crate::model) fn switch_panel_session(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.state.current_project().map(Project::root_id) else {
            return;
        };
        let Some(previous) = self.webviews.panel_sessions.enter(root) else {
            return;
        };
        let open = self
            .webviews
            .panels
            .iter()
            .find(|(id, _)| self.panels.placement(id).is_some())
            .map(|(_, panel)| SavedPanel {
                owner: panel.owner.clone(),
                kind: panel.kind.clone(),
                instance: panel.instance.clone(),
                position: panel.placement.position,
                data: panel.surface.view.read(cx).data().clone(),
            });
        let pending = self.webviews.panel_sessions.pending.take();
        if let Some(panel) = &pending {
            self.panel_event(
                "panel.closed",
                &panel.owner,
                &panel.kind,
                panel.instance.as_deref(),
                cx,
            );
        }
        if let Some(panel) = open.or(pending) {
            self.webviews.panel_sessions.save(previous, panel);
        }
        let docked: Vec<_> = self
            .webviews
            .panels
            .iter()
            .filter(|(_, panel)| !panel.detached)
            .map(|(id, _)| id.clone())
            .collect();
        for id in docked {
            self.remove_webview_panel(&id, cx);
        }
        let state = &self.state;
        self.webviews
            .panel_sessions
            .retain_projects(|project| state.project(project).is_some());
        if self.builtin_panel_open() {
            return;
        }
        if let Some(panel) = self.webviews.panel_sessions.take(root)
            && self
                .webviews
                .registered_panels
                .contains_key(&(panel.owner.clone(), panel.kind.clone()))
            && !self.webviews.panels.contains_key(&panel_id(
                &panel.owner,
                &panel.kind,
                panel.instance.as_deref(),
            ))
        {
            self.panel_event(
                "panel.opened",
                &panel.owner,
                &panel.kind,
                panel.instance.as_deref(),
                cx,
            );
            self.webviews.panel_sessions.pending = Some(panel);
            let window = self.window;
            let model = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    let _ = model.update(cx, |model, cx| model.open_restored_panel(window, cx));
                });
            });
        }
    }

    fn builtin_panel_open(&self) -> bool {
        [
            crate::views::composer::PANEL,
            crate::model::agents_panel::PANEL,
            crate::model::agent_sessions::PANEL,
        ]
        .into_iter()
        .any(|id| self.panels.placement(&PanelId::new(id)).is_some())
    }

    fn open_restored_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.webviews.panel_sessions.pending.take() else {
            return;
        };
        cx.notify();
        let definition = self
            .webviews
            .registered_panels
            .get(&(panel.owner.clone(), panel.kind.clone()))
            .cloned();
        let instance = panel.instance.clone();
        let Some(definition) = definition else {
            self.panel_event(
                "panel.closed",
                &panel.owner,
                &panel.kind,
                instance.as_deref(),
                cx,
            );
            return;
        };
        if self.builtin_panel_open() {
            self.panel_event(
                "panel.closed",
                &panel.owner,
                &panel.kind,
                instance.as_deref(),
                cx,
            );
            self.webviews.panel_sessions.keep(panel);
            return;
        }
        let definition = Definition {
            position: panel.position,
            ..definition
        };
        let (owner, kind) = (panel.owner, panel.kind);
        let docked = if self.docked_mode(&owner, &kind, &definition) == PanelMode::Pinned {
            muxy_app_core::extensions::PanelMode::Pinned
        } else {
            muxy_app_core::extensions::PanelMode::Floating
        };
        let options = PanelOptions {
            mode: Some(docked),
            ..PanelOptions::default()
        };
        if let Err(error) = self.create_panel(
            &owner,
            &kind,
            instance.as_deref(),
            definition,
            panel.data,
            &options,
            window,
            cx,
        ) {
            self.extension_log(
                &owner,
                format!("[muxy] could not reopen panel {kind}: {error}"),
            );
            self.panel_event("panel.closed", &owner, &kind, instance.as_deref(), cx);
        }
    }

    pub(super) fn forget_extension_panels(
        &mut self,
        keep: impl Fn(&str) -> bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(panel) = self
            .webviews
            .panel_sessions
            .pending
            .take_if(|panel| !keep(&panel.owner))
        {
            self.panel_event(
                "panel.closed",
                &panel.owner,
                &panel.kind,
                panel.instance.as_deref(),
                cx,
            );
        }
        self.webviews.panel_sessions.retain_owners(keep);
    }

    fn panel_event(
        &self,
        event: &str,
        owner: &str,
        kind: &str,
        instance: Option<&str>,
        cx: &runtime::App,
    ) {
        let mut payload = json!({"extensionID": owner, "panelID": kind});
        if let Some(instance) = instance {
            payload["instance"] = json!(instance);
        }
        self.emit_extension_event(None, event, &payload, cx);
    }

    fn docked_mode(&self, owner: &str, kind: &str, definition: &Definition) -> PanelMode {
        if definition.allows_mode_selection {
            self.webview_panel_mode(owner, kind, definition.mode)
        } else {
            definition.mode
        }
    }

    fn webview_panel_mode(&self, owner: &str, kind: &str, default: PanelMode) -> PanelMode {
        if self
            .settings
            .panel_pinned(owner, kind, default == PanelMode::Pinned)
        {
            PanelMode::Pinned
        } else {
            PanelMode::Floating
        }
    }

    pub(crate) fn place_panel(&mut self, placement: PanelPlacement, cx: &mut Context<Self>) {
        if let Some(id) = self.panels.place(placement) {
            if id.as_str() == crate::views::composer::PANEL {
                self.dismiss_composer(false, cx);
            } else if id.as_str() == crate::model::agents_panel::PANEL {
                self.agents_panel.drag = None;
                self.agents_panel.resize.end();
                self.set_agents_panel_enabled(false);
                self.save_appearance(cx);
            } else if id.as_str() == crate::model::agent_sessions::PANEL {
                self.appearance.agent_sessions_visible = false;
                self.sync_agent_sessions(cx);
                self.save_appearance(cx);
            } else if let Some(panel) = self.webviews.panels.get(&id) {
                panel.resize.end();
                self.panel_event(
                    "panel.closed",
                    &panel.owner,
                    &panel.kind,
                    panel.instance.as_deref(),
                    cx,
                );
                let named = panel.instance.is_some();
                if named {
                    self.remove_webview_panel(&id, cx);
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn move_webview_panel(
        &mut self,
        id: &PanelId,
        toggle_mode: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(panel) = self.webviews.panels.get_mut(id) else {
            return;
        };
        if toggle_mode {
            if let Err(error) = self.settings.set_panel_pinned(
                &panel.owner,
                &panel.kind,
                panel.placement.mode != PanelMode::Pinned,
                &self.path.with_file_name("settings.toml"),
            ) {
                self.fail(
                    tr!("Could not save panel pin: %@", error.to_string()).to_string(),
                    cx,
                );
                return;
            }
            panel.placement.mode = panel.placement.mode.toggled();
        } else {
            panel.placement.position = panel.placement.position.moved();
        }
        panel.resize.end();
        let placement = panel.placement.clone();
        self.place_panel(placement, cx);
        cx.notify();
    }

    pub(crate) fn dismiss_webview_panel(&mut self, id: &PanelId, cx: &mut Context<Self>) {
        let Some(panel) = self
            .webviews
            .panels
            .get_mut(id)
            .filter(|panel| !panel.closing)
        else {
            return;
        };
        panel.closing = true;
        let entity = panel.surface.view.entity_id();
        let result = panel.surface.view.update(cx, Webview::before_close);
        let id = id.clone();
        then(
            cx,
            async move { result.recv().await.unwrap_or(false) },
            move |model, prevent, cx| {
                if let Some(panel) = model
                    .webviews
                    .panels
                    .get_mut(&id)
                    .filter(|panel| panel.surface.view.entity_id() == entity)
                {
                    panel.closing = false;
                    if !prevent {
                        model.remove_webview_panel(&id, cx);
                    }
                }
            },
        )
        .detach();
    }

    pub(super) fn remove_webview_panel(&mut self, id: &PanelId, cx: &mut Context<Self>) {
        let Some(panel) = self.webviews.panels.remove(id) else {
            return;
        };
        let docked = self.panels.remove(id).is_some();
        self.floating.stack.remove(id);
        if self
            .floating
            .drag
            .as_ref()
            .is_some_and(|(dragged, _)| dragged == id)
        {
            self.floating.drag = None;
        }
        if docked || panel.detached {
            self.panel_event(
                "panel.closed",
                &panel.owner,
                &panel.kind,
                panel.instance.as_deref(),
                cx,
            );
        }
        if panel.focused {
            self.focus_owner.request_active_pane();
        }
        cx.notify();
    }

    pub(super) fn sync_webview_panels(
        &mut self,
        blocked: bool,
        resizing: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.measure_panel_area(window);
        let state = &self.state;
        let orphaned: Vec<_> = self
            .webviews
            .panels
            .iter()
            .filter(|(_, panel)| {
                panel
                    .scope
                    .is_some_and(|project| state.project(project).is_none())
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in orphaned {
            self.remove_webview_panel(&id, cx);
        }
        self.switch_panel_sizes(cx);
        let shortcuts = self.webview_shortcuts();
        let capture_escape = self.layout_drag_pending();
        for panel in self.webviews.panels.values_mut() {
            panel.focused = panel.is_focused(window, cx);
        }
        let shown: Vec<_> = self
            .webviews
            .panels
            .keys()
            .map(|id| (id.clone(), self.webview_panel_shown(id)))
            .collect();
        let reports: Vec<_> = shown
            .iter()
            .filter_map(|(id, _)| self.panel_state(id).map(|state| (id.clone(), state)))
            .collect();
        for (id, visible) in shown {
            let Some(panel) = self.webviews.panels.get_mut(&id) else {
                continue;
            };
            let regions: Option<Vec<_>> = panel.pointer_regions().map(|regions| {
                regions
                    .iter()
                    .map(|rect| {
                        runtime::Bounds::new(
                            runtime::point(runtime::px(rect.x), runtime::px(rect.y)),
                            runtime::size(runtime::px(rect.width), runtime::px(rect.height)),
                        )
                    })
                    .collect()
            });
            let generation = panel.surface.view.read(cx).native.generation();
            let report = reports
                .iter()
                .find(|(reported, _)| *reported == id)
                .map(|(_, state)| state.clone())
                .filter(|state| {
                    panel
                        .reported
                        .as_ref()
                        .is_none_or(|(seen, last)| *seen != generation || last != state)
                });
            if let Some(state) = &report {
                panel.reported = Some((generation, state.clone()));
            }
            panel.surface.view.update(cx, |view, cx| {
                view.native.set_shortcuts(capture_escape, shortcuts.clone());
                view.native.set_mouse_passthrough(resizing);
                view.native.set_hit_regions(regions.as_deref());
                view.set_pass_through(regions.is_some(), cx);
                view.refresh_theme(&self.theme, self.metrics, cx);
                view.present(
                    visible,
                    blocked,
                    window.is_window_active() && view.focus.is_focused(window),
                    0.0,
                    cx,
                );
                if let Some(state) = report {
                    view.native
                        .evaluate(&format!("window.__muxyApplyPanel?.({state});"));
                }
            });
        }
        let natives: Vec<_> = self
            .floating_members()
            .iter()
            .filter_map(|id| self.webviews.panels.get(id))
            .map(|panel| panel.surface.view.read(cx).native.clone())
            .collect();
        let natives: Vec<_> = natives.iter().map(AsRef::as_ref).collect();
        crate::views::webview::NativeWebview::order_front(&natives);
    }
}

pub(super) fn panel_id(owner: &str, kind: &str, instance: Option<&str>) -> PanelId {
    match instance {
        Some(instance) => PanelId::new(format!("webview-instance:{owner}:{instance}:{kind}")),
        None => PanelId::new(format!("webview:{owner}:{kind}")),
    }
}

#[cfg(test)]
mod size_tests;

#[cfg(test)]
mod tests {
    use super::{PanelScope, panel_id};

    #[muxy_ui::test]
    fn switching_back_shows_the_panel_before_the_next_toggle(
        cx: &mut muxy_ui::runtime::TestAppContext,
    ) {
        use crate::model::tests::{launch, project_id, state_with_project, stub_boot};
        use muxy_app_core::ServerId;
        use muxy_core::capability::{Capability, Feature};
        use muxy_ui::runtime::VisualTestContext;
        use serde_json::json;

        let mut state = state_with_project();
        let first = project_id(&state);
        let second = state
            .add_project(ServerId::local(), crate::test_support::directory())
            .expect("second project");
        let (boot, _work) = stub_boot(state);
        let (view, cx) = launch(boot, cx);
        let id = panel_id("foundation", "right", None);
        let args = json!({"panelID": "right", "data": {"file": "notes"}});
        let visible_data = |cx: &VisualTestContext| {
            view.read_with(cx, |model, cx| {
                let panel = model.webviews.panels.get(&id)?;
                let page = panel.surface.view.read(cx);
                page.native.visible_bounds().map(|_| page.data().clone())
            })
        };
        view.update_in(cx, |model, window, cx| {
            cx.set_global(muxy_ui::testing::native::NativeFixtures);
            model
                .capabilities
                .set(Feature::ExtensionWebviews, Capability::Supported);
            model.register_demo_panels();
            model.select_project(first, cx);
            model
                .panel_operation("foundation", "panels.toggle", &args, window, cx)
                .expect("open");
        });
        cx.run_until_parked();
        assert_eq!(visible_data(cx).as_ref(), Some(&args["data"]));

        view.update(cx, |model, cx| model.select_project(second, cx));
        cx.run_until_parked();
        assert!(visible_data(cx).is_none());

        view.update(cx, |model, cx| model.select_project(first, cx));
        cx.run_until_parked();
        assert_eq!(visible_data(cx).as_ref(), Some(&args["data"]));

        view.update_in(cx, |model, window, cx| {
            model
                .panel_operation("foundation", "panels.toggle", &args, window, cx)
                .expect("close");
            assert!(!model.webview_panel_shown(&id));
        });
    }

    #[muxy_ui::test]
    fn detached_panels_cannot_expand_project_scope_when_there_is_no_project(
        cx: &mut muxy_ui::runtime::TestAppContext,
    ) {
        let (boot, _work) =
            crate::model::tests::stub_boot(muxy_app_core::AppState::bootstrap().expect("state"));
        let (view, cx) = crate::model::tests::launch(boot, cx);
        view.update_in(cx, |model, window, cx| {
            model.register_demo_panels();
            let args = serde_json::json!({"panelID":"right", "options":{"mode":"detached", "scope":"project"}});
            let error = model.panel_operation("foundation", "panels.open", &args, window, cx).expect_err("no root");
            assert!(error.contains("project"));
            assert!(model.webviews.panels.is_empty());
            assert_eq!(model.panel_scope(PanelScope::Global), Ok(None));
            let root = model.state.ensure_home_project(muxy_app_core::ServerId::local()).expect("home");
            assert_eq!(model.panel_scope(PanelScope::Project), Ok(Some(root)));
        });
    }

    #[test]
    fn a_named_copy_never_shares_a_key_with_another_panel() {
        assert_ne!(
            panel_id("notes", "note#one", None),
            panel_id("notes", "note", Some("one"))
        );
        assert_ne!(
            panel_id("notes", "a:b", Some("c")),
            panel_id("notes", "b", Some("a:c"))
        );
        assert_ne!(
            panel_id("notes", "note", Some("one")),
            panel_id("notes", "note", Some("two"))
        );
    }
}
