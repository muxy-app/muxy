use std::rc::Rc;

use muxy_core::quick_terminal::keys::KeyCombo;
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::command_palette::{Command, CommandPalette, CommandPaletteEvent, Registry};
use muxy_ui::runtime::{self, AppContext, Context, Entity, Focusable, Window};

use super::overlays::Overlay;
use crate::l10n::tr;
use crate::model::AppModel;

pub(crate) type Handler = Rc<dyn Fn(&mut AppModel, &mut Window, &mut Context<AppModel>)>;

pub(crate) struct Palette {
    _events: runtime::Subscription,
    pub(crate) picker: Entity<CommandPalette<Handler>>,
    pub(crate) dark: bool,
}

pub(crate) fn with_shortcut(
    model: &AppModel,
    id: ShortcutId,
    command: Command<Handler>,
) -> Command<Handler> {
    match model.settings.keymap.chord(id) {
        Some(chord) => command.shortcut(chord_label(chord.as_str())),
        None => command,
    }
}

pub(crate) fn chord_label(chord: &str) -> String {
    runtime::Keystroke::parse_with_os(chord, crate::OS).map_or_else(
        |_| chord.to_string(),
        |key| muxy_ui::shortcuts::label(&key.modifiers, &key.key, crate::OS),
    )
}

pub(crate) fn combo_label(combo: &KeyCombo) -> String {
    combo.keystroke().map_or_else(
        || tr!("Unassigned").to_string(),
        |chord| chord_label(&chord),
    )
}

impl AppModel {
    pub(crate) fn command_registry(
        &mut self,
        dark: bool,
        cx: &mut Context<Self>,
    ) -> Registry<Handler> {
        self.reload_themes(cx);
        let mut registry = Registry::default();
        super::workspace::commands::register_listed(&mut registry, self, cx);
        super::sidebar::register_commands(&mut registry, self, cx);
        super::settings::register_commands(&mut registry, self, cx);
        registry.register(super::theme_picker::command(
            self,
            super::theme_picker::ThemeTarget::App,
            dark,
            cx,
        ));
        if self.supports(muxy_core::capability::Feature::SshRemotes) {
            registry.register(with_shortcut(
                self,
                ShortcutId::ShowServers,
                super::remote_servers::command(self, cx),
            ));
        }
        self.register_extension_commands(&mut registry);
        self.register_custom_commands(&mut registry, cx);
        registry.launcher(self.appearance.command_recent.iter().cloned());
        registry
    }

    pub(crate) fn toggle_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialogs.is_open() {
            return;
        }
        if let Some(Overlay::Commands(Palette { picker, .. })) = &self.overlay
            && !picker.read(cx).is_page(super::theme_picker::PAGE_ID)
        {
            self.dismiss_overlay(cx);
            return;
        }
        self.open_command_palette(None, window, cx);
    }

    pub(crate) fn open_theme_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_palette_page(super::theme_picker::PAGE_ID, window, cx);
    }

    pub(crate) fn toggle_palette_page(
        &mut self,
        page: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Overlay::Commands(Palette { picker, .. })) = &self.overlay
            && picker.read(cx).is_page(page)
        {
            self.dismiss_overlay(cx);
            return;
        }
        self.open_command_palette(Some(page), window, cx);
    }

    fn open_command_palette(
        &mut self,
        page: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialogs.is_open() {
            return;
        }
        let registry = self.command_registry(self.dark, cx);
        self.show_palette(registry, page, window, cx);
    }

    pub(crate) fn show_palette(
        &mut self,
        registry: Registry<Handler>,
        page: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialogs.is_open() {
            return;
        }
        let palette =
            cx.new(|cx| CommandPalette::new(registry, self.theme.clone(), self.metrics, cx));
        if let Some(page) = page {
            let page = page.to_owned();
            let palette = palette.clone();
            cx.defer(move |cx| {
                palette.update(cx, |palette, cx| palette.open_root_page(&page, cx));
            });
        }
        let dark = self.dark;
        let events = cx.subscribe_in(
            &palette,
            window,
            move |model, palette, event, window, cx| {
                if matches!(
                    event,
                    CommandPaletteEvent::Applied(_) | CommandPaletteEvent::Selected(_)
                ) && let Some(command) = palette.read(cx).used().cloned()
                {
                    model.record_command(&command, cx);
                }
                if let CommandPaletteEvent::Applied(handler) = event {
                    handler(model, window, cx);
                    let active = model.themes.active_name(model.appearance.theme(dark), dark);
                    palette.update(cx, |palette, cx| palette.set_current(&active, cx));
                    return;
                }
                model.dismiss_overlay(cx);
                model.focus_active(window, cx);
                model.focus_owner.settle();
                if let CommandPaletteEvent::Selected(handler) = event {
                    handler(model, window, cx);
                }
            },
        );
        palette.focus_handle(cx).focus(window, cx);
        self.open_overlay(
            Overlay::Commands(Palette {
                _events: events,
                picker: palette,
                dark,
            }),
            cx,
        );
        cx.notify();
    }
}
