use muxy_desktop_core::repository_actions::Action as AiAction;
use muxy_ui::command_palette::{CommandPalette, CommandPaletteEvent};
use muxy_ui::picker::{DropdownWidth, Picker, PickerConfig, PickerEvent, PickerItem, PickerRow};
use muxy_ui::runtime::{
    AnyElement, App, AppContext, Context, Entity, Focusable, IntoElement, MouseButton, Render,
    SharedString, Subscription, WeakEntity, Window,
};
use muxy_ui::task::then;
use muxy_ui::theme::Metrics;
use muxy_ui::{Length, Stack};

use super::{Category, PickerRequest, SettingsEvent, SettingsView, pickers};
use crate::l10n::{tr, translate};
use crate::model::AppModel;
use crate::model::preferences::Change;
use crate::views::{
    command_palette::Handler,
    font_picker::{FontEvent, FontPicker},
    theme_picker, workspace,
};

pub(crate) enum SettingsOverlay {
    Themes {
        picker: Entity<CommandPalette<Handler>>,
        source: PickerRequest,
        _events: Subscription,
    },
    Fonts {
        picker: Entity<FontPicker>,
        source: PickerRequest,
        _events: Subscription,
    },
    FieldPicker {
        picker: Entity<Picker>,
        source: PickerRequest,
        _events: Subscription,
    },
}

impl SettingsOverlay {
    pub(crate) fn source(&self) -> &PickerRequest {
        match self {
            Self::Themes { source, .. }
            | Self::Fonts { source, .. }
            | Self::FieldPicker { source, .. } => source,
        }
    }
}

pub(crate) struct SettingsTab {
    pub(super) model: WeakEntity<AppModel>,
    pub(crate) view: Entity<SettingsView>,
    pub(crate) overlay: Option<SettingsOverlay>,
    pub(crate) overlay_view: Entity<crate::views::cached::CachedView<Self>>,
    active: bool,
    clients_shown: bool,
    _subscriptions: Vec<Subscription>,
}

const MIN_DROPDOWN_WIDTH: f32 = 160.0;

fn dropdown_width(request: &PickerRequest, metrics: Metrics) -> f32 {
    request
        .anchor
        .bounds
        .get()
        .map_or(MIN_DROPDOWN_WIDTH, |bounds| {
            (f32::from(bounds.size.width) / metrics.multiplier()).max(MIN_DROPDOWN_WIDTH)
        })
}

fn extension_choices(
    built_in: SharedString,
    extensions: &[(String, String)],
) -> impl Iterator<Item = (String, SharedString)> {
    std::iter::once((String::new(), built_in)).chain(
        extensions
            .iter()
            .map(|(id, label)| (id.clone(), label.clone().into())),
    )
}

fn field_choices<F: Into<SharedString>>(
    choices: impl Iterator<Item = (impl Into<SharedString>, impl Into<SharedString>)>,
    current: &str,
    unavailable_label: impl FnOnce() -> F,
) -> Vec<PickerRow> {
    let mut rows: Vec<_> = choices
        .map(|(id, label)| {
            let mut row = PickerRow::new(id, label);
            row.current = row.id == current;
            row
        })
        .collect();
    if !rows.iter().any(|row| row.current) {
        let mut row = PickerRow::new(current.to_owned(), unavailable_label());
        row.current = true;
        row.disabled = true;
        rows.push(row);
    }
    rows
}

impl SettingsTab {
    pub(crate) fn new(
        model: WeakEntity<AppModel>,
        view: Entity<SettingsView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let events = cx.subscribe_in(&view, window, |root: &mut Self, _, event, window, cx| {
            root.handle_event(event, window, cx);
        });
        let appearance = cx.observe(&view, |root: &mut Self, _, cx| {
            let view = root.view.read(cx);
            let theme = view.theme.clone();
            let metrics = view.metrics;
            let clients_shown = view.clients_shown();
            if root.clients_shown != clients_shown {
                root.clients_shown = clients_shown;
                let _ = root.model.update(cx, |model, cx| {
                    model.set_clients_page_open(clients_shown, cx);
                });
            }
            if let Some(overlay) = &root.overlay {
                match overlay {
                    SettingsOverlay::Themes { picker, source, .. } => {
                        let model = root.model.upgrade();
                        let active =
                            source
                                .kind
                                .theme()
                                .zip(model)
                                .map(|((target, dark), model)| {
                                    theme_picker::current(model.read(cx), target, dark)
                                });
                        picker.update(cx, |picker, cx| {
                            picker.set_appearance(theme, metrics, cx);
                            if let Some(active) = &active {
                                picker.set_current(active, cx);
                            }
                        });
                    }
                    SettingsOverlay::Fonts { picker, .. } => {
                        picker.update(cx, |picker, cx| picker.set_appearance(theme, metrics, cx));
                    }
                    SettingsOverlay::FieldPicker { picker, .. } => {
                        picker.update(cx, |picker, cx| picker.set_appearance(theme, metrics, cx));
                    }
                }
            }
            cx.notify();
        });
        let focus_lost = cx.on_focus_lost(window, |root: &mut Self, window, cx| {
            if root.active {
                root.focus(window, cx);
            }
        });
        let activation = cx.observe_window_activation(window, |root, window, cx| {
            if window.is_window_active() && root.active {
                root.reload_terminal(cx);
            } else {
                root.view.update(cx, |view, cx| {
                    view.cancel_quick_recording(cx);
                });
            }
        });
        let mut subscriptions = vec![events, appearance, focus_lost, activation];
        if let Some(model) = model.upgrade() {
            subscriptions.push(cx.observe(&model, |root: &mut Self, model, cx| {
                let error = model.read(cx).visible_error().map(str::to_owned);
                root.view.update(cx, |view, cx| {
                    if view.errors.get("application") != error.as_ref() {
                        view.set_error("application", error.as_deref(), cx);
                    }
                });
            }));
        }
        Self {
            model,
            view,
            overlay: None,
            overlay_view: crate::views::cached::CachedView::new(|root, _, cx| root.overlay(cx), cx),
            active: false,
            clients_shown: false,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &mut App) {
        match &self.overlay {
            Some(SettingsOverlay::Themes { picker, .. }) => {
                picker.focus_handle(cx).focus(window, cx);
            }
            Some(SettingsOverlay::Fonts { picker, .. }) => {
                picker.focus_handle(cx).focus(window, cx);
            }
            Some(SettingsOverlay::FieldPicker { picker, .. }) => {
                picker.focus_handle(cx).focus(window, cx);
            }
            None => {
                let focus = self.view.read(cx).focus.clone();
                if !focus.contains_focused(window, cx) {
                    focus.focus(window, cx);
                }
            }
        }
    }

    pub(crate) fn dismiss_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(overlay) = self.overlay.take() {
            self.view.update(cx, |view, cx| {
                view.active_picker = None;
                cx.notify();
            });
            let source = overlay.source();
            if source.anchor.bounds.get().is_some() {
                source.anchor.focus.focus(window, cx);
            }
        }
        self.focus(window, cx);
        cx.notify();
    }

    fn open_picker(&mut self, request: PickerRequest, window: &mut Window, cx: &mut Context<Self>) {
        if self.view.read(cx).active_picker == Some(request.kind) {
            self.dismiss_overlay(window, cx);
            return;
        }
        if request.anchor.bounds.get().is_none() {
            return;
        }
        let _ = self.model.update(cx, AppModel::flush_preferences);
        match request.kind {
            super::PickerKind::Font(slot) => {
                let view = self.view.read(cx);
                let active = view.active_font(slot);
                let (theme, metrics) = (view.theme.clone(), view.metrics);
                let width = dropdown_width(&request, metrics);
                let picker = cx.new(|cx| FontPicker::new(active, width, theme, metrics, cx));
                let events = cx.subscribe_in(&picker, window, move |root, _, event, window, cx| {
                    if let FontEvent::Selected(name) = event {
                        root.view
                            .update(cx, |view, cx| view.select_font(slot, name.clone(), cx));
                    }
                    root.dismiss_overlay(window, cx);
                });
                self.overlay = Some(SettingsOverlay::Fonts {
                    _events: events,
                    picker,
                    source: request,
                });
            }
            super::PickerKind::Theme(_) | super::PickerKind::QuickTheme(_) => {
                self.open_theme_picker(request, window, cx);
            }
            super::PickerKind::Terminal(id) => self.open_terminal_picker(id, request, window, cx),
            super::PickerKind::AiProvider(action) => {
                self.open_provider_picker(Some(action), request, window, cx);
            }
            super::PickerKind::PromptProvider => {
                self.open_provider_picker(None, request, window, cx);
            }
            super::PickerKind::ExtensionSidebar => self.open_sidebar_picker(request, window, cx),
            super::PickerKind::FileOpener => self.open_file_opener_picker(request, window, cx),
            super::PickerKind::AppLanguage => self.open_app_language_picker(request, window, cx),
            super::PickerKind::Category => self.open_category_picker(request, window, cx),
        }
        self.view.update(cx, |view, cx| {
            view.active_picker = self.overlay.as_ref().map(|overlay| overlay.source().kind);
            cx.notify();
        });
        cx.notify();
    }

    fn open_theme_picker(
        &mut self,
        request: PickerRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((target, dark)) = request.kind.theme() else {
            return;
        };
        let Ok(registry) = self.model.update(cx, |model, cx| match target {
            theme_picker::ThemeTarget::App => model.command_registry(dark, cx),
            theme_picker::ThemeTarget::QuickTerminal => {
                model.reload_themes(cx);
                let mut registry = muxy_ui::command_palette::Registry::default();
                registry.register(theme_picker::command(model, target, dark, cx));
                registry
            }
        }) else {
            return;
        };
        let view = self.view.read(cx);
        let (theme, metrics) = (view.theme.clone(), view.metrics);
        let width = dropdown_width(&request, metrics);
        let picker = cx.new(|cx| CommandPalette::dropdown(registry, width, theme, metrics, cx));
        picker.update(cx, |picker, cx| {
            picker.open_root_page(target.page_id(), cx);
        });
        let events = cx.subscribe_in(&picker, window, move |root, picker, event, window, cx| {
            let keep_open = matches!(event, CommandPaletteEvent::Applied(_));
            if !keep_open {
                root.dismiss_overlay(window, cx);
            }
            if let CommandPaletteEvent::Selected(handler) | CommandPaletteEvent::Applied(handler) =
                event
                && let Some(model) = root.model.upgrade()
            {
                let workspace = model.read(cx).window;
                let handler = handler.clone();
                let picker = picker.clone();
                cx.defer(move |cx| {
                    let _ = workspace.update(cx, |_, window, cx| {
                        model.update(cx, |model, cx| {
                            handler(model, window, cx);
                            if keep_open {
                                let active = theme_picker::current(model, target, dark);
                                picker.update(cx, |picker, cx| {
                                    picker.set_current(&active, cx);
                                });
                            }
                        });
                    });
                });
            }
        });
        self.overlay = Some(SettingsOverlay::Themes {
            _events: events,
            picker,
            source: request,
        });
    }

    fn open_field_picker(
        &mut self,
        request: PickerRequest,
        config: PickerConfig,
        rows: Vec<PickerRow>,
        choose: impl Fn(&mut Self, &str, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.view.read(cx);
        let (theme, metrics) = (view.theme.clone(), view.metrics);
        let searchable = rows.len() > 1;
        let config = PickerConfig {
            width: Some(dropdown_width(&request, metrics)),
            searchable,
            placeholder: if searchable {
                config.placeholder
            } else {
                request.name.clone()
            },
            ..config
        };
        let below =
            (request.kind == super::PickerKind::Category).then(|| request.anchor.bounds.clone());
        let picker = cx.new(|cx| {
            let picker = Picker::new(config, theme, metrics, cx);
            match below {
                Some(anchor) => picker.with_dropdown_anchor(anchor, DropdownWidth::Natural),
                None => picker,
            }
        });
        let choices: Vec<_> = rows
            .into_iter()
            .map(|row| {
                let text = if request.kind == super::PickerKind::FileOpener {
                    row.title.to_lowercase()
                } else {
                    format!("{} {}", row.title, row.id).to_lowercase()
                };
                (text, PickerItem::Row(row))
            })
            .collect();
        let filter = move |query: &str| {
            let query = query.to_lowercase();
            let words = query.split_whitespace();
            choices
                .iter()
                .filter(|(text, _)| words.clone().all(|word| text.contains(word)))
                .map(|(_, item)| item.clone())
                .collect()
        };
        picker.update(cx, |picker, cx| picker.set_items(filter(""), cx));
        let events =
            cx.subscribe_in(
                &picker,
                window,
                move |root, picker, event, window, cx| match event {
                    PickerEvent::QueryChanged { query, .. } => {
                        picker.update(cx, |picker, cx| picker.set_items(filter(query), cx));
                    }
                    PickerEvent::Confirmed(selection) => {
                        choose(root, &selection.id, cx);
                        root.dismiss_overlay(window, cx);
                    }
                    PickerEvent::Dismissed => root.dismiss_overlay(window, cx),
                    _ => (),
                },
            );
        picker.focus_handle(cx).focus(window, cx);
        self.overlay = Some(SettingsOverlay::FieldPicker {
            _events: events,
            picker,
            source: request,
        });
    }

    fn open_terminal_picker(
        &mut self,
        id: &'static str,
        request: PickerRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.view.read(cx);
        let (selected, choices) = super::fields::choices(view, id);
        let rows = choices
            .iter()
            .map(|&(id, label)| {
                let mut row = PickerRow::new(id, translate(label));
                row.current = id == selected;
                row
            })
            .collect();
        self.open_field_picker(
            request,
            PickerConfig::popover(id, tr!("Search options…")),
            rows,
            move |root, value, cx| {
                root.view
                    .update(cx, |view, cx| view.choose_terminal_option(id, value, cx));
            },
            window,
            cx,
        );
    }

    fn open_category_picker(
        &mut self,
        request: PickerRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.view.read(cx);
        let current = view.query.is_empty().then_some(view.category);
        let rows = Category::ALL
            .into_iter()
            .map(|category| {
                let mut row = PickerRow::new(category.label(), translate(category.label()));
                row.current = current == Some(category);
                row
            })
            .collect();
        self.open_field_picker(
            request,
            PickerConfig::popover("category", tr!("Search options…")),
            rows,
            |root, label, cx| {
                if let Some(category) = Category::ALL
                    .into_iter()
                    .find(|category| category.label() == label)
                {
                    root.view
                        .update(cx, |view, cx| view.show_page(category, cx));
                }
            },
            window,
            cx,
        );
    }

    fn open_sidebar_picker(
        &mut self,
        request: PickerRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.view.read(cx);
        let current = &view.snapshot.settings.appearance.extension_sidebar;
        let sidebars = extension_choices(tr!("Built-in"), &view.snapshot.sidebars);
        let rows = field_choices(sidebars, current, || {
            super::appearance::sidebar_label(&view.snapshot, current)
        });
        self.open_field_picker(
            request,
            PickerConfig::popover("extension-sidebar", tr!("Search sidebars…")),
            rows,
            |root, id, cx| {
                let _ = root.model.update(cx, |model, cx| {
                    model.change_preference(Change::ExtensionSidebar(id.to_owned()), cx);
                });
            },
            window,
            cx,
        );
    }

    fn open_file_opener_picker(
        &mut self,
        request: PickerRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.view.read(cx);
        let Some(editor) = &view.file_rule_editor else {
            return;
        };
        let current = &editor.rule.opener;
        let openers = [
            ("ask".into(), tr!("Always ask").to_string()),
            (
                "system.finder".into(),
                translate(crate::opener::FILE_MANAGER).to_string(),
            ),
        ]
        .into_iter()
        .chain(
            view.snapshot
                .file_openers
                .iter()
                .map(|handler| (handler.id.clone(), handler.title.clone())),
        );
        let rows = field_choices(openers, current, || {
            super::files::opener_label(&view.snapshot, current)
        });
        self.open_field_picker(
            request,
            PickerConfig::popover("file-opener", tr!("Search openers…")),
            rows,
            |root, opener, cx| {
                root.view.update(cx, |view, cx| {
                    if let Some(editor) = &mut view.file_rule_editor {
                        opener.clone_into(&mut editor.rule.opener);
                    }
                    cx.notify();
                });
            },
            window,
            cx,
        );
    }

    fn open_app_language_picker(
        &mut self,
        request: PickerRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.view.read(cx);
        let current = &view.snapshot.settings.appearance.language;
        let languages = extension_choices(tr!("English"), &view.snapshot.languages);
        let rows = field_choices(languages, current, || {
            super::appearance::language_label(&view.snapshot, current)
        });
        self.open_field_picker(
            request,
            PickerConfig::popover("app-language", tr!("Search languages…")),
            rows,
            |root, id, cx| {
                let _ = root.model.update(cx, |model, cx| {
                    model.change_preference(Change::Language(id.to_owned()), cx);
                });
            },
            window,
            cx,
        );
    }

    fn open_provider_picker(
        &mut self,
        action: Option<AiAction>,
        request: PickerRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(not(test))]
        let _ = self.model.update(cx, AppModel::refresh_ai_installed);
        let view = self.view.read(cx);
        let installed = &view.snapshot.ai_installed;
        let key = action.map_or(crate::prompt::PROMPT_PROVIDER, AiAction::key);
        let current = view
            .snapshot
            .settings
            .ai
            .providers
            .get(key)
            .map_or("", |id| id.trim());
        let picker_id = if action.is_some() {
            "ai-provider"
        } else {
            "prompt-provider"
        };
        let choices =
            std::iter::once(("", tr!("Auto"))).chain(crate::ai::PROVIDERS.iter().map(|provider| {
                let title = if installed.contains(&provider.id) {
                    SharedString::from(provider.name)
                } else {
                    tr!("%@ · Not installed", provider.name)
                };
                (provider.id, title)
            }));
        let rows = field_choices(choices, current, || tr!("%@ · Unsupported", current));
        self.open_field_picker(
            request,
            PickerConfig::popover(picker_id, tr!("Search providers…")),
            rows,
            move |root, id, cx| {
                let _ = root.model.update(cx, |model, cx| match action {
                    Some(action) => model.set_ai_provider(action, id, cx),
                    None => model.set_prompt_provider(id, cx),
                });
            },
            window,
            cx,
        );
    }

    pub(crate) fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.active == active {
            return;
        }
        self.active = active;
        let root = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = root.update(cx, |root, cx| {
                if root.active {
                    root.reload_terminal(cx);
                } else {
                    root.overlay = None;
                    root.view.update(cx, |view, cx| {
                        if view.active_picker.take().is_some() {
                            cx.notify();
                        }
                        view.cancel_quick_recording(cx);
                    });
                    let _ = root.model.update(cx, AppModel::flush_preferences);
                }
                cx.notify();
            });
        });
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        let _ = self.model.update(cx, |model, cx| {
            if let Some((_, tab)) = model.state.settings_tab() {
                model.close_tab(tab, cx);
            }
        });
    }

    fn handle_event(&mut self, event: &SettingsEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            SettingsEvent::QuickRecording(recording) => {
                let _ = self
                    .model
                    .update(cx, |model, cx| model.record_quick_shortcut(*recording, cx));
            }
            SettingsEvent::Backup(action) => self.backup_action(*action, cx),
            SettingsEvent::PreviewTerminal(id, value) => {
                let _ = self.model.update(cx, |model, cx| {
                    model.preview_terminal_preference(id, value, cx);
                });
            }
            SettingsEvent::Change(change) => {
                let _ = self
                    .model
                    .update(cx, |model, cx| model.change_preference(change.clone(), cx));
            }
            SettingsEvent::EditCommand(command) => {
                let _ = self
                    .model
                    .update(cx, |model, cx| model.open_command_form(command.clone(), cx));
            }
            SettingsEvent::ResetTerminal => {
                let _ = self.model.update(cx, |model, cx| {
                    model.confirm_terminal_reset(window.window_handle(), cx);
                });
            }
            SettingsEvent::Picker(request) => self.open_picker(request.clone(), window, cx),
            SettingsEvent::ServerControl { restart } => {
                let _ = self.model.update(cx, |model, cx| {
                    model.confirm_server_control(
                        muxy_app_core::ServerId::local(),
                        *restart,
                        window.window_handle(),
                        cx,
                    );
                });
            }
            SettingsEvent::OpenLoginItems => {
                let _ = self.model.update(cx, AppModel::open_login_items);
            }
            SettingsEvent::ReadServer => {
                let _ = self.model.update(cx, AppModel::read_server_settings);
            }
            SettingsEvent::CheckExtensionUpdates => {
                let _ = self.model.update(cx, AppModel::check_extension_updates);
            }
            SettingsEvent::CheckForUpdates => {
                let _ = self
                    .model
                    .update(cx, |model, cx| model.check_for_updates(true, cx));
            }
            SettingsEvent::Connect => {
                let _ = self.model.update(cx, AppModel::connect);
            }
            SettingsEvent::OpenConfiguration(filename) => {
                self.open_configuration(filename, cx);
            }
            SettingsEvent::DismissProblem => {
                let _ = self.model.update(cx, AppModel::dismiss_error);
            }
            SettingsEvent::Fail(error) => {
                let _ = self
                    .model
                    .update(cx, |model, cx| model.fail(error.clone(), cx));
            }
            SettingsEvent::ShowWelcomeTour => {
                let _ = self.model.update(cx, AppModel::open_onboarding);
            }
            SettingsEvent::AskAgent => {
                let _ = self.model.update(cx, AppModel::open_settings_agent);
            }
        }
    }

    fn reload_terminal(&self, cx: &mut Context<Self>) {
        if let Ok(Some(error)) = self.model.update(cx, |model, cx| {
            model.configuration_path("terminal.toml").exists().then(|| {
                model.reload_configuration(cx);
                model.configuration_error.clone()
            })
        }) {
            self.view.update(cx, |view, cx| {
                view.set_error("configuration", error.as_deref(), cx);
            });
        }
    }

    fn open_configuration(&self, filename: &'static str, cx: &mut Context<Self>) {
        let Ok(path) = self
            .model
            .update(cx, |model, _| model.configuration_path(filename))
        else {
            return;
        };
        let executor = cx.background_executor().clone();
        let open = async move {
            executor
                .spawn(async move {
                    std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&path)?;
                    crate::opener::open_in_text_editor(&path)
                })
                .await
        };
        then(cx, open, move |root, result, cx| {
            root.view.update(cx, |view, cx| {
                view.set_error(
                    "configuration",
                    result
                        .err()
                        .map(|error| {
                            tr!("Could not open %@: %@", filename, error.to_string()).to_string()
                        })
                        .as_deref(),
                    cx,
                );
            });
        })
        .detach();
    }

    fn overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(overlay) = &self.overlay else {
            return muxy_ui::empty();
        };
        let picker = match overlay {
            SettingsOverlay::Themes { picker, .. } => picker.clone().into_any_element(),
            SettingsOverlay::Fonts { picker, .. } => picker.clone().into_any_element(),
            SettingsOverlay::FieldPicker { picker, .. } => picker.clone().into_any_element(),
        };
        let picker = pickers::dropdown(
            &self.view.read(cx).style(),
            picker,
            overlay.source().clone(),
            cx,
        );
        self.actions(cx)
            .id("settings-tab-picker")
            .absolute()
            .top(Length::ZERO)
            .left(Length::ZERO)
            .fill()
            .child(
                Stack::block(&self.view.read(cx).style())
                    .id("settings-picker-backdrop")
                    .absolute()
                    .top(Length::ZERO)
                    .left(Length::ZERO)
                    .fill()
                    .occlude(true)
                    .on_press(
                        MouseButton::Left,
                        cx.listener(|root, _, window, cx| {
                            window.prevent_default();
                            root.dismiss_overlay(window, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .on_press(
                        MouseButton::Right,
                        cx.listener(|root, _, window, cx| {
                            root.dismiss_overlay(window, cx);
                            cx.stop_propagation();
                        }),
                    ),
            )
            .child(picker)
            .into_any_element()
    }

    fn actions(&self, cx: &Context<Self>) -> Stack {
        Stack::block(&self.view.read(cx).style())
            .key_context(crate::shortcuts::SETTINGS_TAB)
            .on_action(cx.listener(|root, _: &super::CloseSettings, _, cx| root.close(cx)))
            .on_action(
                cx.listener(|root, _: &workspace::OpenSettings, window, cx| root.focus(window, cx)),
            )
            .on_action(
                cx.listener(|root, _: &workspace::OpenConfiguration, _, cx| {
                    let file = root.view.read(cx).configuration_file();
                    root.open_configuration(file, cx);
                }),
            )
    }
}

impl Render for SettingsTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.actions(cx)
            .id("settings-tab")
            .relative()
            .fill()
            .clip(true)
            .child(self.view.clone())
    }
}
