use super::Composer;
use crate::l10n::tr;
use crate::views::menu::{Command as MenuCommand, Item};
use muxy_app_core::settings::ComposerPresentation;
use muxy_ui::runtime::{self, Context};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Command {
    Broadcast,
    Insert,
    ClearAfter,
    ClearClose,
    Presentation,
    ResetSize,
}

impl Composer {
    pub(crate) fn menu_items(&self, id: runtime::EntityId) -> Vec<Item> {
        let item = |label: runtime::SharedString, action| {
            Item::action(label, MenuCommand::Composer(id, action))
        };
        let broadcast = if self.settings.broadcast {
            tr!("Send to Active Pane")
        } else {
            tr!("Send to All Split Panes")
        };
        let floating = self.settings.presentation == ComposerPresentation::Floating;
        let presentation = if floating {
            tr!("Use Composer Panel")
        } else {
            tr!("Use Floating Composer")
        };
        let mut items = vec![
            item(broadcast, Command::Broadcast),
            item(tr!("Send Without Enter"), Command::Insert).enabled(!self.sending),
            item(tr!("Clear After Sending"), Command::ClearAfter)
                .checked_if(self.settings.clear_after_sending)
                .checkmark(muxy_ui::menu::Checkmark::WhenChecked)
                .separated_if(true),
            item(tr!("Clear on Close"), Command::ClearClose)
                .checked_if(self.settings.clear_on_close)
                .checkmark(muxy_ui::menu::Checkmark::WhenChecked),
            item(presentation, Command::Presentation).separated_if(true),
        ];
        if floating {
            items.push(item(tr!("Reset Composer Size"), Command::ResetSize));
        }
        items
    }

    pub(crate) fn menu_action(&mut self, command: Command, cx: &mut Context<Self>) {
        match command {
            Command::Insert => {
                self.submit(false, cx);
                return;
            }
            Command::Broadcast => self.settings.broadcast = !self.settings.broadcast,
            Command::ClearAfter => {
                self.settings.clear_after_sending = !self.settings.clear_after_sending;
            }
            Command::ClearClose => self.settings.clear_on_close = !self.settings.clear_on_close,
            Command::Presentation => {
                self.settings.presentation =
                    if self.settings.presentation == ComposerPresentation::Panel {
                        ComposerPresentation::Floating
                    } else {
                        ComposerPresentation::Panel
                    }
            }
            Command::ResetSize => {
                self.settings.expanded = false;
                self.settings.floating_width = 570.0;
                self.settings.floating_height = 236.0;
            }
        }
        self.preferences(cx);
    }
}
