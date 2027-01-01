mod about;
mod ai;
mod appearance;
mod backup;
pub(crate) mod browser;
mod catalog;
mod commands;
mod composer;
pub(crate) mod extensions;
mod fields;
mod files;
mod keyboard;
mod layout;
mod pickers;
mod quick_terminal;
mod results;
mod server;
mod slider;
pub(crate) mod tab;
mod terminal;
mod terminal_lists;

pub(crate) use fields::prompt_setting;
pub(crate) use fields::terminal_field;
pub(crate) use keyboard::recorded_chord;
pub(crate) use pickers::{PickerAnchor, PickerKind, PickerRequest};

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use muxy_app_core::settings::{CustomCommand, Settings, TerminalSettings};
use muxy_core::l10n::searchable;
use muxy_desktop_core::repository_actions::Action as AiAction;
use muxy_ui::controls::{self, Style};
use muxy_ui::form::Form;
use muxy_ui::runtime::{
    self, AnyElement, AppContext, Context, Entity, EventEmitter, FluentBuilder, FocusHandle,
    Focusable, IntoElement, Render, Subscription, Window,
};
use muxy_ui::text_input::{InputEvent, TextInput};
use muxy_ui::theme::{Metrics, Theme};
use muxy_ui::{
    FontFamily, Identified, KeystrokeRecorder, Length, LiveRegion, Measure, Paint, Responsive,
    Sides, Space, Stack, TextStyle,
};

use crate::l10n::{tr, tr_key, translate};
use crate::model::preferences::Change;

pub(crate) fn register_commands(
    registry: &mut muxy_ui::command_palette::Registry<super::command_palette::Handler>,
    model: &crate::model::AppModel,
    cx: &runtime::App,
) {
    super::workspace::commands::register_placed(
        registry,
        model,
        muxy_core::shortcuts::ShortcutId::OpenSettings,
        cx,
    );
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Category {
    General,
    Ai,
    Composer,
    QuickTerminal,
    Appearance,
    Terminal,
    Keyboard,
    Commands,
    Browser,
    LocalServer,
    RemoteServers,
    Clients,
    Extensions,
    Backup,
    About,
}

impl Category {
    pub(crate) const ALL: [Self; 15] = [
        Self::General,
        Self::QuickTerminal,
        Self::Composer,
        Self::Appearance,
        Self::Keyboard,
        Self::Commands,
        Self::Terminal,
        Self::Browser,
        Self::LocalServer,
        Self::RemoteServers,
        Self::Clients,
        Self::Extensions,
        Self::Ai,
        Self::Backup,
        Self::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::General => tr_key!("General"),
            Self::Ai => tr_key!("AI"),
            Self::Composer => tr_key!("Composer"),
            Self::QuickTerminal => tr_key!("Quick Terminal"),
            Self::Appearance => tr_key!("Appearance"),
            Self::Terminal => tr_key!("Terminal"),
            Self::Keyboard => tr_key!("Keyboard"),
            Self::Commands => tr_key!("Commands"),
            Self::Browser => tr_key!("Browser"),
            Self::LocalServer => tr_key!("Local Server"),
            Self::RemoteServers => tr_key!("Remote Servers"),
            Self::Clients => tr_key!("Clients"),
            Self::Extensions => tr_key!("Extensions"),
            Self::Backup => tr_key!("Backup & Restore"),
            Self::About => tr_key!("About"),
        }
    }
}

pub(crate) enum SettingsEvent {
    QuickRecording(bool),
    Backup(backup::Action),
    Change(Change),
    EditCommand(Option<CustomCommand>),
    PreviewTerminal(&'static str, String),
    ResetTerminal,
    Picker(PickerRequest),
    ServerControl { restart: bool },
    OpenLoginItems,
    ReadServer,
    CheckExtensionUpdates,
    CheckForUpdates,
    Connect,
    OpenConfiguration(&'static str),
    DismissProblem,
    Fail(String),
    ShowWelcomeTour,
    AskAgent,
}

#[derive(Clone)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent facts the settings pages read"
)]
pub(crate) struct Snapshot {
    pub(crate) settings: Settings,
    pub(crate) agents_panel: bool,
    pub(crate) tab_view: bool,
    pub(crate) capabilities: muxy_core::capability::Capabilities,
    pub(crate) quick_shortcut_status: String,
    pub(crate) terminal: TerminalSettings,
    pub(crate) server: Option<muxy_protocol::ServerSettingsDoc>,
    pub(crate) connected: bool,
    pub(crate) server_busy: bool,
    pub(crate) server_update: Option<String>,
    pub(crate) pending_server_fields: HashSet<String>,
    pub(crate) ai_installed: Vec<&'static str>,
    pub(crate) extensions_loaded: bool,
    pub(crate) sidebars: Vec<(String, String)>,
    pub(crate) file_openers: Vec<muxy_app_core::opener::FileHandler>,
    pub(crate) languages: Vec<(String, String)>,
    pub(crate) extension_shortcuts: Vec<crate::model::extensions::ExtensionShortcut>,
    pub(crate) browser_profiles: Vec<browser::Profile>,
    pub(crate) browser_sources: Vec<(String, bool)>,
}

struct RecorderFocus {
    chord: FocusHandle,
    recording: Option<FocusHandle>,
    restore: Option<FocusHandle>,
}

impl RecorderFocus {
    fn new(cx: &mut Context<SettingsView>) -> Self {
        Self {
            chord: cx.focus_handle(),
            recording: None,
            restore: None,
        }
    }
}

pub(crate) struct SettingsView {
    backup: backup::State,
    pub(crate) extensions: Option<Entity<extensions::ExtensionsView>>,
    pub(crate) servers: Option<Entity<super::cached::CachedView<crate::model::AppModel>>>,
    pub(crate) clients: Option<Entity<super::cached::CachedView<crate::model::AppModel>>>,
    navigation_view: Entity<super::cached::CachedView<Self>>,
    content_view: Entity<super::cached::CachedView<Self>>,
    quick_recording: Option<(
        muxy_ui::drop_down_panel::ShortcutRecording,
        runtime::Task<()>,
    )>,
    slider: Option<slider::Drag>,
    slider_drag: controls::SliderDrag,
    codepoint_editor: Option<terminal_lists::CodepointEditor>,
    binding_editor: Option<terminal_lists::BindingEditor>,
    pub(crate) focus: FocusHandle,
    snapshot: Snapshot,
    theme: Rc<Theme>,
    metrics: Metrics,
    layout_metrics: Metrics,
    search: Entity<TextInput>,
    query: String,
    results: results::Results,
    scrollbar: muxy_ui::scrollbar::ListScrollbar,
    category: Category,
    section: Option<&'static str>,
    expanded: HashSet<Category>,
    navbar_focus: FocusHandle,
    fields: HashMap<&'static str, Entity<TextInput>>,
    dirty: HashSet<&'static str>,
    pub(crate) errors: HashMap<String, String>,
    recording: Option<String>,
    recorder_focus: RecorderFocus,
    file_rule_editor: Option<files::RuleEditor>,
    focus_initialized: bool,
    compact: bool,
    active_picker: Option<PickerKind>,
    picker_anchors: HashMap<PickerKind, PickerAnchor>,
    subscriptions: Vec<Subscription>,
    _recorder: KeystrokeRecorder,
    #[cfg(test)]
    pub(crate) render_count: usize,
    #[cfg(test)]
    pub(crate) shortcut_row_count: usize,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

#[cfg(test)]
impl SettingsView {
    #[cfg(unix)]
    pub(crate) fn category(&self) -> Category {
        self.category
    }

    pub(crate) fn scale(&self) -> (u32, u32) {
        (
            self.layout_metrics.multiplier().to_bits(),
            self.metrics.multiplier().to_bits(),
        )
    }
}

const CONTENT_SCALE: f32 = 1.15;
const CONTENT_LINE_HEIGHT: f32 = 1.3;

pub(super) fn compact(model: &crate::model::AppModel, cx: &runtime::App) -> bool {
    model
        .settings_tab
        .as_ref()
        .is_some_and(|tab| tab.view.read(cx).compact)
}

pub(crate) fn content_metrics(metrics: Metrics) -> Metrics {
    metrics.times(CONTENT_SCALE)
}

impl SettingsView {
    pub(crate) fn new(
        snapshot: Snapshot,
        theme: Rc<Theme>,
        layout_metrics: Metrics,
        cx: &mut Context<Self>,
    ) -> Self {
        let metrics = content_metrics(layout_metrics);
        let search = cx.new(|cx| {
            TextInput::new(
                controls::ControlSize::Medium
                    .input_style(&Style::new(theme.clone(), layout_metrics)),
                cx,
            )
            .with_placeholder_key(tr_key!("Search settings…"))
            .with_accessibility_id("settings-search")
        });
        let search_subscription = cx.subscribe(&search, |pane: &mut Self, _, event, cx| {
            if matches!(event, InputEvent::Changed) {
                pane.query = pane.search.read(cx).text().trim().to_lowercase();
                pane.results.reset();
            }
            cx.notify();
        });
        let focus = cx.focus_handle();
        let weak = cx.weak_entity();
        let recorder = KeystrokeRecorder::new(&focus, cx, move |key, cx| {
            let _ = weak.update(cx, |pane: &mut Self, cx| {
                if pane
                    .quick_recording
                    .as_ref()
                    .is_some_and(|(recorder, _)| recorder.record(key))
                {
                    cx.stop_propagation();
                } else {
                    pane.record_key(key, cx);
                }
            });
        });
        let mut pane = Self {
            backup: backup::State::default(),
            extensions: None,
            servers: None,
            clients: None,
            navigation_view: super::cached::CachedView::new(|view, _, cx| view.navigation(cx), cx),
            content_view: super::cached::CachedView::new(|view, _, cx| view.content(cx), cx),
            quick_recording: None,
            slider: None,
            slider_drag: controls::SliderDrag::default(),
            codepoint_editor: None,
            binding_editor: None,
            focus,
            snapshot,
            theme,
            metrics,
            layout_metrics,
            search,
            query: String::new(),
            results: results::Results::new(cx),
            scrollbar: muxy_ui::scrollbar::ListScrollbar::default(),
            category: Category::General,
            section: None,
            expanded: HashSet::new(),
            navbar_focus: cx.focus_handle().tab_stop(true),
            fields: HashMap::new(),
            dirty: HashSet::new(),
            errors: HashMap::new(),
            recording: None,
            recorder_focus: RecorderFocus::new(cx),
            file_rule_editor: None,
            focus_initialized: false,
            compact: false,
            active_picker: None,
            picker_anchors: [
                PickerKind::Theme(false),
                PickerKind::Theme(true),
                PickerKind::QuickTheme(false),
                PickerKind::QuickTheme(true),
                PickerKind::AiProvider(AiAction::Commit),
                PickerKind::AiProvider(AiAction::CreatePullRequest),
                PickerKind::PromptProvider,
                PickerKind::ExtensionSidebar,
                PickerKind::FileOpener,
                PickerKind::AppLanguage,
                PickerKind::Category,
            ]
            .into_iter()
            .chain(pickers::FontSlot::ALL.map(PickerKind::Font))
            .chain(fields::terminal_pickers())
            .map(|kind| (kind, PickerAnchor::new(cx)))
            .collect(),
            subscriptions: vec![search_subscription],
            _recorder: recorder,
            #[cfg(test)]
            render_count: 0,
            #[cfg(test)]
            shortcut_row_count: 0,
        };
        pane.create_fields(cx);
        pane.sync_fields(cx);
        pane
    }

    fn create_fields(&mut self, cx: &mut Context<Self>) {
        let style = controls::ControlSize::Medium.input_style(&self.layout_style());
        for (id, multiline) in field_ids() {
            let input = cx.new(|cx| {
                let mut input =
                    TextInput::new(style, cx).with_accessibility_id(format!("settings-field-{id}"));
                if let Some(label) = catalog::control_label(id) {
                    input = input.with_accessible_label(label);
                } else if let Some(index) = palette_index(id) {
                    input.set_accessible_name(tr!("Palette color %@", index));
                }
                if multiline { input.multiline() } else { input }
            });
            let changed = cx.subscribe(&input, move |pane: &mut Self, _, event, cx| {
                if id == "file-pattern" {
                    match event {
                        InputEvent::Submitted => pane.save_file_rule(cx),
                        InputEvent::Cancelled => pane.cancel_file_rule(cx),
                        InputEvent::Changed => cx.notify(),
                    }
                    return;
                }
                if terminal_lists::EDITOR_FIELDS.contains(&id) {
                    match event {
                        InputEvent::Submitted => pane.save_terminal_editor(id, cx),
                        InputEvent::Cancelled => pane.cancel_terminal_editor(id, cx),
                        InputEvent::Changed => cx.notify(),
                    }
                    return;
                }
                match event {
                    InputEvent::Changed => {
                        if id == "browser-profile-name" {
                            pane.errors.remove(id);
                        }
                        pane.dirty.insert(id);
                        pane.results.dirty = true;
                        cx.notify();
                    }
                    InputEvent::Submitted if id == "browser-profile-name" => {
                        pane.add_browser_profile(cx);
                    }
                    InputEvent::Submitted => pane.commit_field(id, cx),
                    InputEvent::Cancelled => {
                        pane.dirty.remove(id);
                        pane.errors.remove(id);
                        pane.results.dirty = true;
                        pane.sync_fields(cx);
                        cx.notify();
                    }
                }
            });
            self.fields.insert(id, input);
            self.subscriptions.push(changed);
        }
    }

    pub(crate) fn sync(
        &mut self,
        snapshot: Snapshot,
        theme: Rc<Theme>,
        layout_metrics: Metrics,
        cx: &mut Context<Self>,
    ) {
        self.results.dirty = true;
        self.snapshot = snapshot;
        self.theme = theme;
        if self.layout_metrics != layout_metrics {
            self.results.reveal_row.set(Some("interface-size"));
        }
        self.layout_metrics = layout_metrics;
        self.metrics = content_metrics(layout_metrics);
        if let Some(extensions) = &self.extensions {
            extensions.update(cx, |view, cx| {
                view.sync_appearance(self.theme.clone(), self.layout_metrics, cx);
            });
        }
        let style = controls::ControlSize::Medium.input_style(&self.layout_style());
        for input in std::iter::once(&self.search).chain(self.fields.values()) {
            input.update(cx, |input, cx| input.set_style(style, cx));
        }
        self.sync_fields(cx);
        cx.notify();
    }

    fn sync_fields(&self, cx: &mut Context<Self>) {
        let resume = self
            .snapshot
            .server
            .as_ref()
            .and_then(|server| server.resume_allowlist.as_ref())
            .map_or_else(String::new, |programs| programs.join(", "));
        for (id, value) in fields::inputs()
            .map(|(field, _)| (field.setting.id, field.value(&self.snapshot)))
            .chain([("resume-allowlist", resume)])
            .chain(terminal::palette_values(&self.snapshot.terminal))
        {
            if !self.dirty.contains(id)
                && self.dragging() != Some(id)
                && !self.errors.contains_key(id)
                && !self.snapshot.pending_server_fields.contains(id)
            {
                self.fields[id].update(cx, |input, cx| {
                    if input.text() != value {
                        input.set_text(value, cx);
                    }
                });
            }
        }
    }

    fn initialize_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_initialized {
            return;
        }
        self.focus_initialized = true;
        self.subscriptions
            .push(cx.on_focus_out(&self.focus, window, |pane, _, _, cx| {
                pane.recording = None;
                pane.cancel_quick_recording(cx);
                pane.results.dirty = true;
                cx.notify();
            }));
        for input in std::iter::once(&self.search).chain(self.fields.values()) {
            self.subscriptions
                .push(cx.on_focus(&input.focus_handle(cx), window, |pane, _, cx| {
                    pane.recording = None;
                    pane.results.dirty = true;
                    cx.notify();
                }));
        }
        for (&id, input) in &self.fields {
            self.subscriptions.push(cx.on_blur(
                &input.focus_handle(cx),
                window,
                move |pane, _, cx| {
                    pane.results.dirty = true;
                    pane.commit_field(id, cx);
                    cx.notify();
                },
            ));
        }
    }

    pub(crate) fn take_changes(&mut self, cx: &Context<Self>) -> Vec<Change> {
        self.recording = None;
        self.results.dirty = true;
        self.dirty
            .drain()
            .map(|id| Change::Field(id, self.fields[id].read(cx).text().trim().to_owned()))
            .collect::<Vec<_>>()
            .into_iter()
            .chain(self.take_slider_change())
            .collect()
    }

    pub(crate) fn take_extension_setting_edits(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<(String, String, Option<serde_json::Value>)> {
        self.extensions
            .as_ref()
            .map_or_else(Vec::new, |extensions| {
                extensions.update(cx, extensions::ExtensionsView::take_setting_edits)
            })
    }

    pub(crate) fn set_error(&mut self, id: &str, error: Option<&str>, cx: &mut Context<Self>) {
        if let Some(error) = error {
            self.errors.insert(id.into(), error.to_owned());
        } else {
            self.errors.remove(id);
            match id {
                "file-rules" => self.file_rule_editor = None,
                "font-codepoint-map" => self.codepoint_editor = None,
                "terminal-keybindings" => self.binding_editor = None,
                "terminal-reset" => {
                    self.codepoint_editor = None;
                    self.binding_editor = None;
                    self.errors.retain(|id, _| !terminal::owns(id));
                }
                _ => (),
            }
        }
        self.results.dirty = true;
        cx.notify();
    }

    fn dismiss_error(&mut self, id: &str, cx: &mut Context<Self>) {
        self.set_error(id, None, cx);
        if id == "application" {
            cx.emit(SettingsEvent::DismissProblem);
        }
    }

    fn commit_field(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if self.dirty.remove(id) {
            let value = self.fields[id].read(cx).text().trim().to_owned();
            cx.emit(SettingsEvent::Change(Change::Field(id, value)));
        }
    }

    fn browse_languages(&mut self, cx: &mut Context<Self>) {
        self.show_extensions(cx);
        if let Some(extensions) = &self.extensions {
            extensions.update(cx, extensions::ExtensionsView::browse_languages);
        }
    }

    pub(crate) fn show_browser(&mut self, cx: &mut Context<Self>) {
        self.category = Category::Browser;
        self.section = None;
        self.query.clear();
        self.results.reset();
        self.search.update(cx, |input, cx| input.set_text("", cx));
        cx.notify();
    }

    pub(crate) fn show_extensions(&mut self, cx: &mut Context<Self>) {
        self.show_page(Category::Extensions, cx);
    }

    pub(crate) fn show_page(&mut self, category: Category, cx: &mut Context<Self>) {
        self.category = category;
        self.section = None;
        self.query.clear();
        self.results.reset();
        self.search.update(cx, |input, cx| input.set_text("", cx));
        match category {
            Category::LocalServer => cx.emit(SettingsEvent::ReadServer),
            Category::Extensions => cx.emit(SettingsEvent::CheckExtensionUpdates),
            _ => {}
        }
        cx.notify();
    }

    pub(crate) fn clients_shown(&self) -> bool {
        self.category == Category::Clients && self.query.is_empty()
    }

    fn page_list_focus(&self) -> &FocusHandle {
        if self.compact {
            &self.picker_anchors[&PickerKind::Category].focus
        } else {
            &self.navbar_focus
        }
    }

    fn matches(&self, category: Category, label: &str) -> bool {
        self.matches_setting(category, label, None)
    }

    fn matches_setting(
        &self,
        category: Category,
        label: &str,
        setting: Option<&catalog::Setting>,
    ) -> bool {
        if self.query.is_empty() {
            category == self.category
                && self
                    .section
                    .is_none_or(|section| setting.is_none_or(|setting| setting.section == section))
        } else {
            let text = setting.map_or_else(
                || format!("{} {}", searchable(category.label()), searchable(label)),
                |setting| {
                    format!(
                        "{} {} {} {} {} {}",
                        searchable(category.label()),
                        searchable(setting.section),
                        setting.id,
                        searchable(label),
                        searchable(setting.description),
                        catalog::search_aliases(setting.id)
                    )
                },
            );
            self.query
                .split_whitespace()
                .all(|word| text.contains(word))
        }
    }

    fn configuration_file(&self) -> &'static str {
        match self.category {
            Category::LocalServer | Category::Clients => "server.toml",
            Category::Terminal => "terminal.toml",
            _ => "settings.toml",
        }
    }

    fn style(&self) -> Style {
        Style::new(self.theme.clone(), self.metrics)
    }

    pub(super) fn confirm_removal(
        &mut self,
        [title, message, label]: [String; 3],
        change: Change,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.recording = None;
        let parent = muxy_ui::dialog::Parent::new(window.window_handle(), self.style());
        cx.spawn(async move |pane, cx| {
            let answer =
                crate::views::confirm::prompt_delete(&parent, &title, &message, &label, cx).await;
            let _ = pane.update(cx, |_, cx| match answer {
                Ok(true) => cx.emit(SettingsEvent::Change(change)),
                Ok(false) => {}
                Err(error) => cx.emit(SettingsEvent::Fail(error)),
            });
        })
        .detach();
    }

    fn layout_style(&self) -> Style {
        Style::new(self.theme.clone(), self.layout_metrics)
    }

    fn text_row(
        &self,
        id: &str,
        label: &str,
        description: Option<&str>,
        control: AnyElement,
        stacked: bool,
    ) -> AnyElement {
        self.framed_row(
            id,
            None,
            Form::new(&self.layout_style()).row(label, description, control, stacked),
        )
    }

    fn framed_row(&self, id: &str, section: Option<&catalog::Setting>, body: Stack) -> AnyElement {
        let focus = self.results.row_focus[id].clone();
        let reveal = self.results.reveal_focus.clone();
        let reveal_row = self.results.reveal_row.get() == Some(id);
        Form::new(&self.layout_style())
            .frame()
            .relative()
            .track_focus(&focus)
            .test_selector({
                let id = id.to_owned();
                move || format!("settings-row-{id}")
            })
            .when_some(section, |row, setting| {
                row.child(self.subsection_heading(setting.category, setting.section))
            })
            .child(body)
            .when_some(self.errors.get(id), |row, error| {
                row.child(announced_error(
                    self.note(error, true).padding_on(Sides::TOP, Space::ZERO),
                    id,
                    error,
                ))
            })
            .when(id == "quick-size", |row| {
                row.children(
                    ["quick-width", "quick-height"]
                        .into_iter()
                        .filter_map(|id| {
                            self.errors.get(id).map(|error| {
                                announced_error(
                                    self.note(error, true)
                                        .padding_on(Sides::TOP, Space::ZERO)
                                        .test_selector(move || format!("settings-error-{id}")),
                                    id,
                                    error,
                                )
                            })
                        }),
                )
            })
            .child(Measure::reveal(&self.style(), focus, reveal, reveal_row))
            .into_any_element()
    }

    fn note(&self, text: &str, error: bool) -> Stack {
        Form::new(&self.style()).note(text, error)
    }

    fn readable_note(&self, id: &'static str, text: &str) -> AnyElement {
        self.note(text, false)
            .id(id)
            .role(runtime::Role::Label)
            .value_only(text.to_owned())
            .into_any_element()
    }

    fn field(&self, id: &'static str) -> AnyElement {
        self.field_with_width(id, 210.0)
    }

    fn field_with_width(&self, id: &'static str, width: f32) -> AnyElement {
        self.text_field(id, (!self.compact).then_some(width))
    }

    fn text_field(&self, id: &'static str, width: Option<f32>) -> AnyElement {
        controls::TextField::new(&self.layout_style(), id, &self.fields[id])
            .width(width.map(|width| self.metrics.scaled(width)))
            .invalid(self.errors.contains_key(id))
            .into_any_element()
    }

    fn toggle(
        &self,
        id: &'static str,
        label: &str,
        value: bool,
        change: Change,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        controls::Switch::new(
            &self.layout_style(),
            format!("settings-toggle-{id}"),
            label,
            value,
        )
        .enabled(enabled)
        .on_activate(cx.listener(move |_, _, _, cx| {
            cx.emit(SettingsEvent::Change(change.clone()));
        }))
        .into_any_element()
    }
}

fn announced_error(note: Stack, id: &str, error: &str) -> Stack<Identified> {
    note.id(runtime::SharedString::from(format!("settings-error-{id}")))
        .label(error.to_owned())
        .live_region(LiveRegion::Assertive)
}

fn field_ids() -> impl Iterator<Item = (&'static str, bool)> {
    ["file-pattern", "resume-allowlist", "browser-profile-name"]
        .into_iter()
        .chain(terminal::PALETTE)
        .chain(terminal_lists::EDITOR_FIELDS)
        .map(|id| (id, false))
        .chain(fields::inputs().map(|(field, multiline)| (field.setting.id, multiline)))
}

fn palette_index(id: &str) -> Option<&str> {
    id.strip_prefix("palette-")
}

fn control_name(id: &str) -> runtime::SharedString {
    catalog::control_label(id).map_or_else(Default::default, translate)
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.render_count += 1;
        }
        self.initialize_focus(window, cx);
        if let Some(focus) = self.recorder_focus.restore.take() {
            focus.focus(window, cx);
        }
        let view = cx.entity();
        let reveal = self.results.reveal_focus.clone();
        let reveal_row = self.results.reveal_row.clone();
        Stack::new(&self.style())
            .id("settings-view")
            .slider_drag(
                &self.slider_drag,
                cx.listener(|view, fraction: &f32, _, cx| view.slide_to(*fraction, cx)),
                cx.listener(|view, (), _, cx| view.finish_slider(cx)),
            )
            .test_selector(|| "settings-view".into())
            .track_focus(&self.focus)
            .tab_group()
            .text_style(
                TextStyle::default()
                    .family(FontFamily::Ui)
                    .line_height(Length::relative(CONTENT_LINE_HEIGHT)),
            )
            .on_action(cx.listener(|view, _: &SearchSettings, window, cx| {
                view.search.focus_handle(cx).focus(window, cx);
            }))
            .on_action(cx.listener(|view, _: &FocusSettingsNavbar, window, cx| {
                view.page_list_focus().focus(window, cx);
            }))
            .on_action(cx.listener(|view, _: &NextSettingsControl, window, cx| {
                view.advance_focus(false, window, cx);
            }))
            .on_action(
                cx.listener(|view, _: &PreviousSettingsControl, window, cx| {
                    view.advance_focus(true, window, cx);
                }),
            )
            .fill()
            .relative()
            .clip(true)
            .background(Paint::Bg)
            .text_paint(Paint::Fg)
            .text_style(TextStyle::BODY)
            .child(Responsive::new(
                &self.style(),
                move |size, cx| view.update(cx, |pane, cx| pane.layout_content(size, cx)),
                move || {
                    reveal.set(false);
                    reveal_row.set(None);
                },
            ))
    }
}

muxy_ui::actions!(
    settings,
    [
        CloseSettings,
        SearchSettings,
        FocusSettingsNavbar,
        NextSettingsControl,
        PreviousSettingsControl
    ]
);

pub(crate) fn register_shortcuts(registry: &mut crate::shortcuts::Registry<'_>) {
    use muxy_core::shortcuts::ShortcutId;
    registry.register(ShortcutId::CloseSettings, &CloseSettings);
    registry.register(ShortcutId::SearchSettings, &SearchSettings);
    registry.register(ShortcutId::FocusSettingsNavbar, &FocusSettingsNavbar);
    registry.register(ShortcutId::NextSettingsControl, &NextSettingsControl);
    registry.register(
        ShortcutId::PreviousSettingsControl,
        &PreviousSettingsControl,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::model::tests::{accessibility_id, accessibility_tree, launch, stub_boot};
    use muxy_core::capability::Feature;
    use muxy_ui::runtime::{TestAppContext, VisualTestContext, px};

    fn settings(cx: &mut TestAppContext) -> (Entity<SettingsView>, &mut VisualTestContext) {
        let (boot, _requests) = stub_boot(muxy_app_core::AppState::bootstrap().unwrap());
        let (model, cx) = launch(boot, cx);
        let view = cx.update(|window, cx| {
            model.update(cx, |model, cx| {
                model.open_settings(window, cx);
                model.settings_tab.as_ref().unwrap().view.clone()
            })
        });
        (view, cx)
    }

    #[muxy_ui::test]
    fn the_interface_size_is_found_by_its_other_names(cx: &mut TestAppContext) {
        let (view, cx) = settings(cx);
        view.update(cx, |view, _| {
            for query in ["zoom", "density"] {
                view.query = query.into();
                let matches = |id| {
                    let setting = catalog::setting(id).unwrap();
                    view.matches_setting(setting.category, setting.label, Some(setting))
                };
                assert!(matches("interface-size"));
                assert!(!matches("sidebar"));
            }
        });
    }

    #[muxy_ui::test]
    fn the_composer_font_is_picked_and_put_back_apart_from_the_terminal_font(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = settings(cx);
        cx.simulate_resize(runtime::size(px(1600.0), px(3000.0)));
        let fonts = |cx: &VisualTestContext| {
            view.read_with(cx, |view, _| {
                (
                    view.snapshot.settings.composer.font_family.clone(),
                    view.snapshot.terminal.font_families.clone(),
                )
            })
        };
        let (standard, terminal) = fonts(cx);
        view.update(cx, |view, cx| {
            view.show_page(Category::Composer, cx);
            view.select_font(pickers::FontSlot::Composer, "Courier".into(), cx);
        });
        cx.run_until_parked();
        assert_eq!(fonts(cx), ("Courier".to_owned(), terminal.clone()));
        crate::model::tests::click(cx, "settings-button-composer-font-default");
        assert_eq!(fonts(cx), (standard, terminal));
    }

    #[test]
    fn every_text_field_has_a_name() {
        for (id, _) in field_ids() {
            assert!(
                catalog::control_label(id).is_some() || palette_index(id).is_some(),
                "{id} has no name"
            );
        }
    }

    #[muxy_ui::test]
    fn a_shortcut_can_be_cancelled_and_recorded_from_the_keyboard(cx: &mut TestAppContext) {
        let (view, cx) = settings(cx);
        view.update(cx, SettingsView::show_keyboard);
        cx.run_until_parked();
        let id = muxy_core::shortcuts::ALL[0].id;
        let binding = |cx: &VisualTestContext| {
            view.read_with(cx, |view, _| {
                view.snapshot.settings.keymap.binding(id).cloned()
            })
        };
        let original = binding(cx);
        let focus = view.read_with(cx, |view, _| view.results.shortcut_focus[0][1].clone());
        cx.update(|window, cx| focus.focus(window, cx));
        cx.simulate_keystrokes("tab shift-tab enter");
        assert_eq!(
            view.read_with(cx, |view, _| view.recording.clone())
                .as_deref(),
            Some(id)
        );
        cx.simulate_keystrokes("escape");
        assert!(view.read_with(cx, |view, _| view.recording.is_none()));
        assert_eq!(binding(cx), original);
        cx.update(|window, cx| {
            assert!(view.read(cx).focus.contains_focused(window, cx));
            focus.focus(window, cx);
        });
        cx.simulate_keystrokes("space ctrl-alt-shift-k");
        cx.run_until_parked();
        assert_eq!(binding(cx), Some("ctrl-alt-shift-k".parse().unwrap()));
        assert!(view.read_with(cx, |view, _| view.recording.is_none()));
    }

    #[muxy_ui::test]
    fn the_keyboard_keeps_its_place_around_reset(cx: &mut TestAppContext) {
        use muxy_core::shortcuts::ShortcutId;

        let (view, cx) = settings(cx);
        view.update(cx, SettingsView::show_keyboard);
        cx.run_until_parked();
        let first = ShortcutId::NewTab;
        let next = ShortcutId::NewHomeTab;
        let recording =
            |cx: &VisualTestContext| view.read_with(cx, |view, _| view.recording.clone());
        let binding = |cx: &VisualTestContext| {
            view.read_with(cx, |view, _| {
                view.snapshot.settings.keymap.binding(first.name()).cloned()
            })
        };
        let original = binding(cx);
        let unassign = view.read_with(cx, |view, _| {
            view.results.shortcut_focus[first as usize][2].clone()
        });
        cx.update(|window, cx| unassign.focus(window, cx));
        cx.simulate_keystrokes("tab enter");
        assert_eq!(recording(cx).as_deref(), Some(next.name()));
        cx.simulate_keystrokes("escape shift-tab shift-tab enter ctrl-alt-shift-k");
        cx.run_until_parked();
        assert_eq!(binding(cx), Some("ctrl-alt-shift-k".parse().unwrap()));
        cx.simulate_keystrokes("shift-tab enter");
        cx.run_until_parked();
        assert_eq!(binding(cx), original);
        cx.simulate_keystrokes("enter");
        assert_eq!(recording(cx).as_deref(), Some(first.name()));
    }

    #[muxy_ui::test]
    fn refreshing_settings_keeps_the_pasted_prompt_and_its_focus(cx: &mut TestAppContext) {
        let (view, cx) = settings(cx);
        let input = view.update(cx, |view, cx| {
            view.show_page(Category::Ai, cx);
            view.fields["ai-commit-prompt"].clone()
        });
        cx.run_until_parked();
        let draft = "First line\nSecond line";
        cx.update(|window, cx| {
            input.focus_handle(cx).focus(window, cx);
            input.update(cx, TextInput::select_all_text);
            cx.write_to_clipboard(runtime::ClipboardItem::new_string(draft.to_owned()));
        });
        cx.dispatch_action(muxy_ui::text_input::Paste);
        cx.run_until_parked();
        view.update(cx, |view, cx| {
            view.sync(
                view.snapshot.clone(),
                view.theme.clone(),
                Metrics::new(1.4),
                cx,
            );
        });
        cx.run_until_parked();
        cx.simulate_input("!");
        cx.update(|window, cx| {
            assert!(input.focus_handle(cx).is_focused(window));
            assert_eq!(input.read(cx).text(), format!("{draft}!"));
        });
    }

    #[muxy_ui::test]
    fn every_picker_and_slider_has_a_name(cx: &mut TestAppContext) {
        let (view, cx) = settings(cx);
        cx.simulate_accessibility_activation();
        cx.simulate_resize(runtime::size(px(1600.0), px(20000.0)));
        for category in Category::ALL {
            let feature = match category {
                Category::QuickTerminal => Some(Feature::QuickTerminal),
                Category::Browser => Some(Feature::BrowserPanes),
                _ => None,
            };
            let unavailable = view.read_with(cx, |view, _| {
                feature.is_some_and(|feature| view.snapshot.capabilities.reason(feature).is_some())
            });
            if fields::sections(category).is_empty() || unavailable {
                continue;
            }
            view.update(cx, |view, cx| view.show_page(category, cx));
            let tree = accessibility_tree(cx);
            let mut named = HashSet::new();
            for node in tree["nodes"].as_object().unwrap().values() {
                let aria = &node["aria"];
                if matches!(aria["role"].as_str(), Some("ComboBox" | "Slider")) {
                    assert!(
                        aria["label"]
                            .as_str()
                            .is_some_and(|label| !label.trim().is_empty()),
                        "{category:?} {node}"
                    );
                    named.insert(node["element_id"].as_str().unwrap());
                }
            }
            view.read_with(cx, |view, _| {
                for id in
                    fields::matching(view, category).flat_map(fields::MatchedField::control_ids)
                {
                    let id = accessibility_id(id);
                    assert!(named.contains(id.as_str()), "missing {id:?}");
                }
            });
        }
    }

    #[muxy_ui::test]
    fn cancelling_a_new_bindings_first_key_leaves_the_keyboard_on_its_recorder(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = settings(cx);
        crate::model::tests::click(cx, "settings-search");
        cx.simulate_input("keys the terminal handles");
        let focused = |cx: &mut VisualTestContext| {
            muxy_ui::testing::accessibility_tree(cx)
                .into_iter()
                .find(|node| node["focused"] == true)
                .map(|node| node["label"].clone())
        };
        let reached = (0..40).any(|_| {
            cx.simulate_keystrokes("tab");
            focused(cx).is_some_and(|label| label == "Add Binding")
        });
        assert!(reached, "Tab cannot reach Add Binding");
        cx.simulate_keystrokes("enter");
        assert!(view.read_with(cx, |view, _| view.recording.is_some()));
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(view.read_with(cx, |view, _| view.recording.is_none()));
        assert_eq!(
            focused(cx).expect("nothing has the keyboard"),
            "Key: Record Key"
        );
    }
}
