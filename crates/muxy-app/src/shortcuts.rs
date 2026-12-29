use muxy_core::shortcuts::{ShortcutId, ShortcutSettings};
use muxy_ui::runtime::Action;
use muxy_ui::shortcuts::Binding;
use muxy_ui::{components, form, menu, picker, text_input};

pub(crate) const WORKSPACE: &str = "WorkspaceTabs";
pub(crate) const BROWSER: &str = "Browser";
pub(crate) const COMPOSER: &str = "Composer";
pub(crate) const QUICK_TERMINAL: &str = "QuickTerminal";
pub(crate) const QUICK_TERMINAL_CONFIRMATION: &str = "QuickTerminalConfirmation";
pub(crate) const TERMINAL_PANE: &str = "TerminalPane";
pub(crate) const TERMINAL_FIND_OPEN: &str = "TerminalFindOpen";
pub(crate) const TERMINAL_SEARCH_INPUT: &str = "TerminalSearchInput";
pub(crate) const SETTINGS_TAB: &str = "SettingsTab";

const UI_ACTIONS: &[(ShortcutId, &dyn Action)] = &[
    (ShortcutId::TextInputBackspace, &text_input::Backspace),
    (ShortcutId::TextInputDelete, &text_input::Delete),
    (ShortcutId::TextInputLeft, &text_input::Left),
    (ShortcutId::TextInputRight, &text_input::Right),
    (ShortcutId::TextInputWordLeft, &text_input::WordLeft),
    (ShortcutId::TextInputWordRight, &text_input::WordRight),
    (ShortcutId::TextInputHome, &text_input::Home),
    (ShortcutId::TextInputEnd, &text_input::End),
    (ShortcutId::TextInputSelectLeft, &text_input::SelectLeft),
    (ShortcutId::TextInputSelectRight, &text_input::SelectRight),
    (
        ShortcutId::TextInputSelectWordLeft,
        &text_input::SelectWordLeft,
    ),
    (
        ShortcutId::TextInputSelectWordRight,
        &text_input::SelectWordRight,
    ),
    (ShortcutId::TextInputSelectHome, &text_input::SelectHome),
    (ShortcutId::TextInputSelectEnd, &text_input::SelectEnd),
    (ShortcutId::TextInputSelectAll, &text_input::SelectAll),
    (ShortcutId::TextInputCopy, &text_input::Copy),
    (ShortcutId::TextInputCut, &text_input::Cut),
    (ShortcutId::TextInputPaste, &text_input::Paste),
    (ShortcutId::TextInputUndo, &text_input::Undo),
    (ShortcutId::TextInputRedo, &text_input::Redo),
    (
        ShortcutId::TextInputDocumentStart,
        &text_input::DocumentStart,
    ),
    (ShortcutId::TextInputDocumentEnd, &text_input::DocumentEnd),
    (
        ShortcutId::TextInputShowCharacterPalette,
        &text_input::ShowCharacterPalette,
    ),
    (
        ShortcutId::TextInputInsertNewline,
        &text_input::InsertNewline,
    ),
    (ShortcutId::TextInputUp, &text_input::Up),
    (ShortcutId::TextInputDown, &text_input::Down),
    (ShortcutId::TextInputSelectUp, &text_input::SelectUp),
    (ShortcutId::TextInputSelectDown, &text_input::SelectDown),
    (ShortcutId::TextInputDeleteWord, &text_input::DeleteWord),
    (ShortcutId::TextInputPageUp, &text_input::PageUp),
    (ShortcutId::TextInputPageDown, &text_input::PageDown),
    (ShortcutId::TextInputSelectPageUp, &text_input::SelectPageUp),
    (
        ShortcutId::TextInputSelectPageDown,
        &text_input::SelectPageDown,
    ),
    (
        ShortcutId::TextInputSelectDocumentStart,
        &text_input::SelectDocumentStart,
    ),
    (
        ShortcutId::TextInputSelectDocumentEnd,
        &text_input::SelectDocumentEnd,
    ),
    (ShortcutId::TextInputSubmit, &text_input::Submit),
    (ShortcutId::TextInputCancel, &text_input::Cancel),
    (ShortcutId::PopoverSelectNext, &picker::SelectNext),
    (ShortcutId::PopoverSelectPrevious, &picker::SelectPrevious),
    (ShortcutId::PopoverConfirm, &picker::Confirm),
    (
        ShortcutId::PopoverSecondaryConfirm,
        &picker::SecondaryConfirm,
    ),
    (ShortcutId::PopoverTabPressed, &picker::TabPressed),
    (ShortcutId::PopoverShiftTabPressed, &picker::ShiftTabPressed),
    (ShortcutId::PopoverNavigateBack, &picker::NavigateBack),
    (ShortcutId::PopoverDismiss, &picker::Dismiss),
    (ShortcutId::PopoverNextTab, &picker::NextTab),
    (ShortcutId::PopoverPreviousTab, &picker::PreviousTab),
    (ShortcutId::ButtonActivate, &components::ActivateButton),
    (ShortcutId::FormNextControl, &form::NextControl),
    (ShortcutId::FormPreviousControl, &form::PreviousControl),
    (ShortcutId::MenuDismissMenu, &menu::DismissMenu),
    (ShortcutId::MenuHighlightPrevious, &menu::HighlightPrevious),
    (ShortcutId::MenuHighlightNext, &menu::HighlightNext),
    (ShortcutId::MenuHighlightFirst, &menu::HighlightFirst),
    (ShortcutId::MenuHighlightLast, &menu::HighlightLast),
    (
        ShortcutId::MenuConfirmHighlighted,
        &menu::ConfirmHighlighted,
    ),
    (ShortcutId::MenuOpenSubmenu, &menu::OpenSubmenu),
    (ShortcutId::MenuCloseSubmenu, &menu::CloseSubmenu),
];

pub(crate) struct Registry<'a> {
    settings: &'a dyn ShortcutSettings,
    bindings: Vec<Binding>,
}

impl<'a> Registry<'a> {
    pub(crate) fn new(settings: &'a dyn ShortcutSettings) -> Self {
        Self {
            settings,
            bindings: Vec::new(),
        }
    }

    pub(crate) fn register(&mut self, id: ShortcutId, action: &dyn Action) {
        let shortcut = id.definition();
        for &context in shortcut.contexts {
            for key in self.settings.keys(shortcut.id, context) {
                self.bindings.push(Binding::new(key, action, context));
            }
        }
    }

    pub(crate) fn register_ui(&mut self) {
        for &(id, action) in UI_ACTIONS {
            self.register(id, action);
        }
    }

    pub(crate) fn into_bindings(self) -> Vec<Binding> {
        self.bindings
    }
}

#[cfg(test)]
mod tests;
