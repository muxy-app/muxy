use muxy_app_core::{Project, ProjectId, ProjectStatus};
use muxy_core::shortcuts::ShortcutId;
use muxy_ui::icon::Icon;
use muxy_ui::picker::{
    Picker, PickerAction, PickerConfig, PickerEvent, PickerItem, PickerLeading, PickerRow,
    PickerStatus,
};
use muxy_ui::runtime::{self, Context, SharedString};

use super::overlays::Overlay;
use super::project_picker::confirmation_shortcut;
use crate::l10n::tr;
use crate::model::AppModel;

const UNHIDE: &str = "unhide";
const REMOVE: &str = "remove";

pub(crate) struct HiddenWorktreesPicker {
    _events: runtime::Subscription,
    pub(crate) project: ProjectId,
    pub(crate) picker: runtime::Entity<Picker>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct HiddenTerminals {
    pub(crate) terminals: usize,
    pub(crate) worktrees: usize,
}

impl HiddenTerminals {
    pub(crate) fn description(self) -> SharedString {
        match (self.terminals, self.worktrees) {
            (1, _) => tr!("1 terminal is running in a hidden worktree"),
            (terminals, 1) => tr!("%lld terminals are running in a hidden worktree", terminals),
            (terminals, worktrees) => tr!(
                "%lld terminals are running in %lld hidden worktrees",
                terminals,
                worktrees
            ),
        }
    }
}

impl AppModel {
    pub(crate) fn hidden_terminals(&self, parent: ProjectId) -> Option<HiddenTerminals> {
        let running: Vec<_> = self
            .state
            .projects()
            .iter()
            .filter(|project| {
                project.parent_id == Some(parent)
                    && project.hidden
                    && !(self.tab_view() && self.state.current_project_id() == Some(project.id))
            })
            .map(|project| self.running_terminals(project.id))
            .filter(|count| *count > 0)
            .collect();
        (!running.is_empty()).then(|| HiddenTerminals {
            terminals: running.iter().sum(),
            worktrees: running.len(),
        })
    }

    pub(crate) fn open_hidden_worktrees(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        if self.dialogs.is_open() || self.hidden_worktrees(project).is_empty() {
            return;
        }
        self.refresh_project_statuses(cx);
        let (picker, events) = self.picker(
            PickerConfig::new("hidden-worktrees", tr!("Search hidden worktrees…")),
            |model, event, cx| match event {
                PickerEvent::Confirmed(selection) => {
                    model.choose_hidden_worktree(selection.id.as_ref(), UNHIDE, cx);
                }
                PickerEvent::SecondaryConfirmed(selection) => {
                    model.choose_hidden_worktree(selection.id.as_ref(), REMOVE, cx);
                }
                PickerEvent::RowAction { row, action } => {
                    model.choose_hidden_worktree(row.as_ref(), action.as_ref(), cx);
                }
                PickerEvent::FooterAction(action) => {
                    if let Some(row) = model.selected_hidden_worktree(cx) {
                        model.choose_hidden_worktree(&row, action.as_ref(), cx);
                    }
                }
                PickerEvent::QueryChanged { .. } | PickerEvent::SelectionChanged(_) => {
                    model.update_hidden_worktrees(cx);
                }
                _ => {}
            },
            cx,
        );
        self.open_overlay(
            Overlay::HiddenWorktrees(HiddenWorktreesPicker {
                _events: events,
                project,
                picker,
            }),
            cx,
        );
        self.update_hidden_worktrees(cx);
        cx.notify();
    }

    pub(crate) fn update_hidden_worktrees(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::HiddenWorktrees(open)) = &self.overlay else {
            return;
        };
        let hidden = self.hidden_worktrees(open.project);
        if hidden.is_empty() {
            self.dismiss_overlay(cx);
            return;
        }
        let query = open.picker.read(cx).query().to_lowercase();
        let items: Vec<_> = hidden
            .into_iter()
            .filter(|project| {
                query.is_empty()
                    || format!("{} {}", project.name, self.project_path_label(project))
                        .to_lowercase()
                        .contains(&query)
            })
            .map(|project| PickerItem::Row(self.hidden_worktree_row(project)))
            .collect();
        let status = if items.is_empty() {
            PickerStatus::Empty(tr!("No matching worktrees"))
        } else {
            PickerStatus::Ready
        };
        open.picker.update(cx, |picker, cx| {
            picker.set_items(items, cx);
            picker.set_status(status, cx);
        });
        let selected = self
            .selected_hidden_worktree(cx)
            .and_then(|id| id.parse().ok())
            .and_then(|id| self.state.project(id));
        let footer = self.hidden_worktree_actions(selected);
        open.picker
            .update(cx, |picker, cx| picker.set_footer_actions(footer, cx));
    }

    fn selected_hidden_worktree(&self, cx: &runtime::App) -> Option<String> {
        let Some(Overlay::HiddenWorktrees(open)) = &self.overlay else {
            return None;
        };
        open.picker.read(cx).selected_row_id().map(str::to_owned)
    }

    fn hidden_worktree_row(&self, project: &Project) -> PickerRow {
        let missing = project.status() != ProjectStatus::Available;
        let enabled = self.can_change_hidden(project);
        let mut row = PickerRow::new(project.id.to_string(), project.name.clone());
        row.detail = Some(self.project_path_label(project).into());
        row.leading = Some(PickerLeading::Icon(Icon::Branch));
        row.current = self.state.current_project_id() == Some(project.id);
        row.badge = missing.then(|| tr!("Folder missing"));
        row.trailing = match self.running_terminals(project.id) {
            0 => None,
            1 => Some(tr!("1 running terminal")),
            count => Some(tr!("%lld running terminals", count)),
        };
        row.actions = vec![
            PickerAction::new(UNHIDE, tr!("Unhide")).disabled(missing || !enabled),
            PickerAction::new(REMOVE, tr!("Remove…"))
                .destructive(true)
                .disabled(!enabled),
        ];
        row
    }

    fn hidden_worktree_actions(&self, selected: Option<&Project>) -> Vec<PickerAction> {
        let missing = selected.is_some_and(|project| project.status() != ProjectStatus::Available);
        let enabled = selected.is_some_and(|project| self.can_change_hidden(project));
        let keymap = &self.settings.keymap;
        let mut unhide = PickerAction::new(UNHIDE, tr!("Unhide")).disabled(missing || !enabled);
        unhide.shortcut = confirmation_shortcut(keymap, ShortcutId::PopoverConfirm).map(Into::into);
        let label = if missing {
            tr!("Remove Worktree…")
        } else {
            tr!("Remove Worktree and Files…")
        };
        let mut remove = PickerAction::new(REMOVE, label).disabled(!enabled);
        remove.shortcut =
            confirmation_shortcut(keymap, ShortcutId::PopoverSecondaryConfirm).map(Into::into);
        vec![unhide, remove]
    }

    fn choose_hidden_worktree(&mut self, row: &str, action: &str, cx: &mut Context<Self>) {
        let Some(Overlay::HiddenWorktrees(open)) = &self.overlay else {
            return;
        };
        let Some(project) = row
            .parse()
            .ok()
            .and_then(|id| self.state.project(id))
            .filter(|project| project.hidden && project.parent_id == Some(open.project))
            .filter(|project| self.can_change_hidden(project))
        else {
            return;
        };
        let id = project.id;
        match action {
            UNHIDE if project.status() == ProjectStatus::Available => {
                self.set_worktree_hidden(id, false, cx);
            }
            REMOVE => {
                self.dismiss_overlay(cx);
                self.start_worktree_removal(id, cx);
            }
            _ => {}
        }
    }
}
