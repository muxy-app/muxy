use muxy_app_core::{
    Color, PaneContent, PaneId, Project, ProjectId, TabCloseScope, TabId, TabSide,
};
use muxy_ui::runtime::SharedString;

use super::menu::{Command, Item, color_items};
use crate::l10n::tr;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Action {
    New(TabSide),
    Rename,
    ResetTitle,
    SetColor(usize),
    ResetColor,
    TogglePin,
    Close,
    CloseTabs(TabCloseScope),
    MoveToWindow,
    MoveToProject(ProjectId),
    ReturnToMainWindow,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Order {
    Across,
    Down,
}

pub(crate) fn move_to_project(
    destinations: &[(ProjectId, SharedString)],
    command: impl Fn(ProjectId) -> Command,
) -> Option<Item> {
    if destinations.is_empty() {
        return None;
    }
    Some(Item::submenu(
        tr!("Move to Project"),
        destinations
            .iter()
            .map(|(project, name)| Item::action(name.clone(), command(*project)))
            .collect(),
    ))
}

pub(crate) fn items(
    project: &Project,
    id: TabId,
    order: Order,
    shown: Option<PaneId>,
    destinations: &[(ProjectId, SharedString)],
) -> Vec<Item> {
    let Some(tab) = project.tabs.iter().find(|tab| tab.id == id) else {
        return Vec::new();
    };
    let item = |label: SharedString, action| Item::action(label, Command::Tab(id, action));
    let [new_before, new_after, close_before, close_after] = match order {
        Order::Across => [
            tr!("New Tab to the Left"),
            tr!("New Tab to the Right"),
            tr!("Close Tabs to the Left"),
            tr!("Close Tabs to the Right"),
        ],
        Order::Down => [
            tr!("New Tab Above"),
            tr!("New Tab Below"),
            tr!("Close Tabs Above"),
            tr!("Close Tabs Below"),
        ],
    };
    let mut items = if tab.detached() {
        vec![item(tr!("Move to Main Window"), Action::ReturnToMainWindow)]
    } else {
        vec![
            item(new_before, Action::New(TabSide::Left)),
            item(new_after, Action::New(TabSide::Right)),
            item(tr!("Move to New Window"), Action::MoveToWindow).separated_if(true),
        ]
    };
    items.extend(move_to_project(destinations, |project| {
        Command::Tab(id, Action::MoveToProject(project))
    }));
    items.extend(
        tab.panes
            .iter()
            .find(|pane| {
                Some(pane.id) == shown && matches!(pane.content, PaneContent::Terminal { .. })
            })
            .map(|pane| {
                Item::action(tr!("Copy Session ID"), Command::CopySessionId(pane.id))
                    .separated_if(true)
                    .enabled(pane.session().is_some())
            }),
    );
    items.push(item(tr!("Rename Tab"), Action::Rename).separated_if(true));
    if tab.detached() {
        items.push(item(tr!("Close Tab"), Action::Close).separated_if(true));
        return items;
    }
    if tab.custom_title.is_some() {
        items.push(item(tr!("Reset Title"), Action::ResetTitle));
    }
    let mut palette = color_items(tab.color.as_ref().map(Color::as_str), |index| {
        Command::Tab(id, Action::SetColor(index))
    })
    .into_iter();
    let mut colors = vec![item(tr!("Default"), Action::ResetColor).checked_if(tab.color.is_none())];
    colors.extend(palette.next().map(|item| item.separated_if(true)));
    colors.extend(palette);
    items.push(Item::submenu(tr!("Color"), colors));
    let pin = if tab.pinned {
        tr!("Unpin Tab")
    } else {
        tr!("Pin Tab")
    };
    items.push(item(pin, Action::TogglePin).separated_if(true));
    if !tab.pinned {
        items.push(item(tr!("Close Tab"), Action::Close).separated_if(true));
    }
    for (label, scope) in [
        (tr!("Close Other Tabs"), TabCloseScope::Other),
        (close_before, TabCloseScope::Left),
        (close_after, TabCloseScope::Right),
    ] {
        items.push(
            item(label, Action::CloseTabs(scope))
                .separated_if(tab.pinned && scope == TabCloseScope::Other)
                .enabled(!project.closable_tabs(id, scope).is_empty()),
        );
    }
    items
}
