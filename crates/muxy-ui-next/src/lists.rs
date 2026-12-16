use rune::{Cursor, El, col};
use rune_kit::{Kit, shell::SidebarRow};

use crate::{Icon, Size, motion::QUICK, theme::Metrics};

pub fn drag_handle(k: &Kit) -> El {
    Icon::ArrowUpDown
        .build(k, Size::Default, k.c.icon_muted)
        .cursor(Cursor::Grab)
}

pub fn row_actions(actions: El) -> El {
    actions.group_opacity(0.0, 1.0).group_motion(QUICK, QUICK)
}

pub struct ListRow<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub selected: bool,
    pub actions: Option<El>,
}

impl ListRow<'_> {
    pub fn build(self, k: &Kit) -> El {
        self.build_with(k, std::convert::identity)
    }

    fn build_with(self, k: &Kit, configure: impl FnOnce(SidebarRow) -> SidebarRow) -> El {
        let m = k.ext::<Metrics>();
        let mut row = SidebarRow::new(self.label)
            .height(m.control_large())
            .selected(self.selected);
        if let Some(actions) = self.actions {
            row = row.trailing(row_actions(actions));
        }
        configure(row)
            .build(k)
            .key(self.id)
            .px(m.space_8())
            .gap(m.space_8())
            .tab_always(true)
            .press_on_return()
            .focus_ring(m.focus_width(), -m.focus_width(), k.c.border_focus)
            .hover_motion(QUICK, QUICK)
            .help_when_descendant_truncated("label", self.label, None)
    }
}

fn group(name: &str) -> El {
    col()
        .role("list")
        .label(name)
        .focus_group()
        .focus_follows()
        .w_full()
}

pub fn list(k: &Kit, name: &str, rows: impl IntoIterator<Item = El>) -> El {
    group(name)
        .animated_changes()
        .motion(k.motion.control)
        .children(rows)
}

impl std::fmt::Debug for ListRow<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListRow")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}
