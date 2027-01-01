use muxy_desktop_core::repository_actions::Action as AiAction;
pub(crate) use muxy_ui::field::PickerAnchor;
use muxy_ui::runtime::{self, Context, IntoElement, SharedString};
use muxy_ui::{Stack, controls};

use super::{SettingsEvent, SettingsView};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum FontSlot {
    Regular,
    Fallback,
    Bold,
    Italic,
    BoldItalic,
    Codepoint,
    Composer,
}

impl FontSlot {
    pub(super) const ALL: [Self; 7] = [
        Self::Regular,
        Self::Fallback,
        Self::Bold,
        Self::Italic,
        Self::BoldItalic,
        Self::Codepoint,
        Self::Composer,
    ];

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Regular => "font-family",
            Self::Fallback => "font-fallbacks",
            Self::Bold => "font-family-bold",
            Self::Italic => "font-family-italic",
            Self::BoldItalic => "font-family-bold-italic",
            Self::Codepoint => "font-codepoint-map",
            Self::Composer => "composer-font",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum PickerKind {
    Font(FontSlot),
    Terminal(&'static str),
    Theme(bool),
    QuickTheme(bool),
    AiProvider(AiAction),
    PromptProvider,
    ExtensionSidebar,
    FileOpener,
    AppLanguage,
    Category,
}

impl PickerKind {
    pub(super) fn theme(self) -> Option<(crate::views::theme_picker::ThemeTarget, bool)> {
        use crate::views::theme_picker::ThemeTarget;
        match self {
            Self::Theme(dark) => Some((ThemeTarget::App, dark)),
            Self::QuickTheme(dark) => Some((ThemeTarget::QuickTerminal, dark)),
            _ => None,
        }
    }

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Font(slot) => slot.id(),
            Self::Terminal(id) => id,
            Self::Theme(false) => "light-theme",
            Self::Theme(true) => "dark-theme",
            Self::QuickTheme(false) => "quick-light-theme",
            Self::QuickTheme(true) => "quick-dark-theme",
            Self::AiProvider(action) => super::ai::provider_id(action),
            Self::PromptProvider => "prompt-provider",
            Self::ExtensionSidebar => "extension-sidebar",
            Self::FileOpener => "file-opener",
            Self::AppLanguage => "app-language",
            Self::Category => "category",
        }
    }
}

#[derive(Clone)]
pub(crate) struct PickerRequest {
    pub(crate) kind: PickerKind,
    pub(crate) name: SharedString,
    pub(crate) anchor: PickerAnchor,
}

impl SettingsView {
    pub(super) fn picker(
        &self,
        kind: PickerKind,
        name: &str,
        value: &str,
        cx: &mut Context<Self>,
    ) -> runtime::AnyElement {
        let anchor = &self.picker_anchors[&kind];
        let width = if matches!(kind, PickerKind::Terminal(id) if id.starts_with("adjust-")) {
            100.0
        } else {
            controls::CONTROL_WIDTH
        };
        let request = PickerRequest {
            kind,
            name: name.to_owned().into(),
            anchor: anchor.clone(),
        };
        let trigger = controls::PickerTrigger::new(&self.layout_style(), kind.id(), name, value)
            .width((!self.compact).then(|| self.metrics.scaled(width)))
            .open(self.active_picker == Some(kind))
            .on_toggle(cx.listener(move |pane, _, _, cx| {
                pane.recording = None;
                cx.emit(SettingsEvent::Picker(request.clone()));
            }))
            .max_height(self.metrics.control_medium());
        muxy_ui::field::picker(trigger, anchor)
    }
}

pub(crate) fn dropdown(
    style: &muxy_ui::Style,
    picker: runtime::AnyElement,
    source: PickerRequest,
    cx: &mut Context<super::tab::SettingsTab>,
) -> runtime::AnyElement {
    let model = cx.weak_entity();
    muxy_ui::popover::anchored_popover(
        source.anchor.bounds,
        Stack::block(style)
            .test_selector(|| "settings-dropdown".into())
            .child(picker)
            .into_any_element(),
        move |window, cx| {
            let _ = model.update(cx, |model, cx| {
                if model
                    .overlay
                    .as_ref()
                    .map(super::tab::SettingsOverlay::source)
                    .is_some_and(|current| current.kind == source.kind)
                {
                    model.dismiss_overlay(window, cx);
                }
            });
        },
    )
}
