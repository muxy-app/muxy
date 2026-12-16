use std::{
    hash::{BuildHasher, RandomState},
    time::Duration,
};

use muxy_core::{l10n::translate, tr, tr_key};
use muxy_ui_next::{Button, ButtonKind, Kit, OverlayStack};
use rune::Tx;

use super::{Effect, Effects, Msg, S, TimerKey, Win};
use crate::desktop::{Desktop, dispatch};

pub(crate) const FIRST_TIP_DELAY: Duration = Duration::from_mins(10);
pub(crate) const TIP_INTERVAL: Duration = Duration::from_hours(2);
pub(crate) const TIP_RETRY: Duration = Duration::from_secs(60);
pub(crate) const TIP_DURATION: Duration = Duration::from_secs(30);

pub(crate) const TIPS: &[&str] = &[
    tr_key!(
        "Quitting Muxy never ends your terminals. To keep them when closing tabs or panes too, set Settings → General → Closing terminals → When closing tabs or panes to Detach."
    ),
    tr_key!(
        "Right-click a terminal and choose Detach Terminal to put it away without ending it. By default, ⌘⌥T opens Existing Terminals to bring it back."
    ),
    tr_key!(
        "By default, ⌘D splits right, ⌘⇧D splits down, ⌘⌥ plus an arrow moves between panes, and ⌘⇧↩ maximizes or restores the focused pane."
    ),
    tr_key!(
        "By default, ⌘⇧P opens the command palette. Choose Switch Project… to jump to any project or worktree by name."
    ),
    tr_key!(
        "Turn on Settings → Appearance → Show sidebar header to filter the sidebar to one workspace or Focus Current Project. Right-click a project → Workspaces to add it to one."
    ),
    tr_key!(
        "In a Git project, right-click the project and choose Worktrees → Show Worktrees, then New Worktree…, to work on a branch in its own folder with its own tabs."
    ),
    tr_key!(
        "By default, ⌘I opens Composer to draft prompts with files or images, and ⌘↩ sends it. Send to All Split Panes in its menu targets every split."
    ),
    tr_key!(
        "Record a shortcut in Settings → Quick Terminal → Shortcut to open a floating Home shell over any app."
    ),
    tr_key!(
        "To pair a phone or another computer, open Settings → Clients, turn on Allow clients, and click Show Pairing Code, or run muxy mobile enable and then muxy mobile pair."
    ),
    tr_key!(
        "Working over SSH? Run muxy on that machine for tabs and splits in the terminal, and press Ctrl-B then ? to see its keys."
    ),
    tr_key!(
        "Muxy recognizes AI agents like Claude Code and Codex, marks panes, tabs, and projects when they're working or need you, and notifies you when they're in the background."
    ),
    tr_key!(
        "In a Git project, click Commit in the status bar. Choose the AI CLI, whether to include unstaged changes, and whether to push. The CLI writes the message and Muxy commits."
    ),
    tr_key!(
        "Browse extensions in Settings → Extensions. Each one lists the permissions it requests and runs only after you enable it."
    ),
    tr_key!(
        "Click Server in the status bar to connect, restart, or stop the background server. Restarting or stopping ends every terminal on this Mac."
    ),
    tr_key!(
        "By default, ⌘⌃← and ⌘⌃→ go back and forward through tabs you've visited, across projects."
    ),
];

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Hover(bool),
    Dismiss,
    Disable,
}

#[derive(Default)]
pub(super) struct Tips {
    pub(super) index: Option<usize>,
    pub(super) visible: bool,
}

impl S {
    pub(super) fn offer_tip(&mut self, out: &mut Effects) {
        let w = &self.windows[&Win::Main];
        let wait = if !self.settings.appearance.tips_visible {
            TIP_INTERVAL
        } else if !w.active
            || w.modal()
            || w.popup.is_some()
            || w.server_popup.is_some()
            || w.apps.is_open()
            || w.tab_menu.is_open()
            || w.pane_menu.is_open()
            || self.sidebar.menu.is_open()
            || self.agents.popup
            || self.agents.saved.menu.is_open()
            || self.proxy_form.is_some()
            || self.layouts.owner.is_some()
            || self.active(Win::Main).is_some_and(|id| self.browsing(id))
            || self.problems.problem().is_some()
            || self.tips.visible
        {
            TIP_RETRY
        } else {
            self.show_tip(out);
            TIP_INTERVAL
        };
        out.push(Effect::Timer(TimerKey::OfferTip, Some(wait)));
    }

    pub(super) fn show_tip(&mut self, out: &mut Effects) {
        let index = self.tips.index.map_or_else(
            || {
                usize::try_from(RandomState::new().hash_one(()) % TIPS.len() as u64)
                    .unwrap_or_default()
            },
            |n| (n + 1) % TIPS.len(),
        );
        self.tips.index = Some(index);
        self.tips.visible = true;
        out.extend([
            Effect::Timer(TimerKey::HideTip, Some(TIP_DURATION)),
            Effect::RedrawShared,
        ]);
    }

    pub(super) fn tip_action(&mut self, action: Action, out: &mut Effects) {
        if !self.tips.visible {
            return;
        }
        if let Action::Hover(inside) = action {
            out.push(Effect::Timer(
                TimerKey::HideTip,
                (!inside).then_some(TIP_DURATION),
            ));
            return;
        }
        self.tips.visible = false;
        out.extend([Effect::Timer(TimerKey::HideTip, None), Effect::RedrawShared]);
        if let Action::Disable = action {
            let a = &mut self.settings.appearance;
            out.push(Effect::Appearance(Box::new(a.clone())));
            a.tips_visible = false;
            self.problems.notice = Some((tr!("Tips turned off").into_owned(), Some(tr!("You can show tips again in Settings → Appearance → Interface by turning on Show tips.").into_owned())));
        }
    }

    pub(crate) fn tip(&self, k: &Kit, stack: &mut OverlayStack<Desktop>) {
        let Some(index) = self.tips.index.filter(|_| self.tips.visible) else {
            return;
        };
        let button = |kind, label, key| {
            Button::new(kind, label)
                .build_on_card(k)
                .key(key)
                .preserve_focus_on_press(true)
        };
        let actions = [
            button(
                ButtonKind::Secondary,
                tr!("Don't Show Tips"),
                "tip-turn-off",
            )
            .on_press(|d: &mut Desktop, tx: &mut Tx| dispatch(d, Msg::Tip(Action::Disable), tx)),
            button(ButtonKind::Primary, tr!("Got It"), "tip-got-it").on_press(
                |d: &mut Desktop, tx: &mut Tx| dispatch(d, Msg::Tip(Action::Dismiss), tx),
            ),
        ];
        stack.tip(
            tr!("MUXY TIP").as_ref(),
            translate(TIPS[index]).as_ref(),
            self.settings.appearance.status_bar_visible,
            actions,
            |d, inside, tx| dispatch(d, Msg::Tip(Action::Hover(inside)), tx),
        );
    }
}
