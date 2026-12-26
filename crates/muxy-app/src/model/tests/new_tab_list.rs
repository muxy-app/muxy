use muxy_app_core::settings::{Appearance, SidebarView};
use muxy_ui::picker::PickerItem;
use muxy_ui::runtime::{TestAppContext, VisualTestContext};

use super::sidebar_filter::{Places, press, write};
use super::*;
use crate::views::overlays::Overlay;

fn open(
    change: impl FnOnce(&mut Appearance),
    cx: &mut TestAppContext,
) -> (Entity<AppModel>, Places, &mut VisualTestContext) {
    let (view, places, cx) = sidebar_filter::open(
        |appearance| {
            appearance.sidebar_view = SidebarView::Tabs;
            change(appearance);
        },
        cx,
    );
    click(cx, "new-tab-in");
    redraw(cx);
    (view, places, cx)
}

fn listed(view: &Entity<AppModel>, cx: &VisualTestContext) -> Vec<(ProjectId, bool)> {
    view.read_with(cx, |model, cx| {
        let Some(Overlay::NewTab(list)) = &model.overlay else {
            panic!("the list is closed");
        };
        list.picker
            .read(cx)
            .items()
            .iter()
            .map(|item| {
                let PickerItem::Row(row) = item else {
                    panic!("only rows");
                };
                (row.id.parse().expect("project"), row.nested)
            })
            .collect()
    })
}

fn worktrees(view: &Entity<AppModel>, places: &Places, cx: &VisualTestContext) -> [ProjectId; 2] {
    view.read_with(cx, |model, _| {
        let ids: Vec<_> = model
            .listed_worktrees(places.muxy)
            .into_iter()
            .map(|worktree| worktree.id)
            .collect();
        ids.try_into().expect("two worktrees")
    })
}

fn selected(view: &Entity<AppModel>, cx: &VisualTestContext) -> Option<ProjectId> {
    view.read_with(cx, |model, cx| match &model.overlay {
        Some(Overlay::NewTab(list)) => list
            .picker
            .read(cx)
            .selected_row_id()
            .map(|id| id.parse().expect("project")),
        _ => None,
    })
}

fn tabs(view: &Entity<AppModel>, project: ProjectId, cx: &VisualTestContext) -> usize {
    view.read_with(cx, |model, _| {
        model.state.project(project).expect("project").tabs.len()
    })
}

#[muxy_ui::test]
fn the_plus_lists_the_current_project_first_then_the_last_used(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    let [first, second] = worktrees(&view, &places, cx);
    assert_eq!(
        listed(&view, cx),
        [
            (places.vito, false),
            (places.muxy, false),
            (first, true),
            (second, true)
        ],
        "also places without tabs"
    );
    assert_eq!(selected(&view, cx), Some(places.vito));

    press("escape", cx);
    view.update(cx, |model, cx| {
        model.select_project(second, cx);
    });
    redraw(cx);
    click(cx, "new-tab-in");
    assert_eq!(
        listed(&view, cx),
        [
            (places.muxy, false),
            (second, true),
            (first, true),
            (places.vito, false)
        ]
    );
    assert_eq!(selected(&view, cx), Some(second));
}

#[muxy_ui::test]
fn choosing_a_found_worktree_opens_a_tab_there(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    view.update(cx, |model, cx| {
        model.set_group_folded(places.login, true, cx);
    });
    let before = tabs(&view, places.login, cx);
    write("login", cx);
    assert_eq!(listed(&view, cx), [(places.login, false)]);
    press("enter", cx);
    assert_eq!(tabs(&view, places.login, cx), before + 1);
    view.read_with(cx, |model, _| {
        assert!(model.overlay.is_none());
        assert_eq!(model.state.current_project_id(), Some(places.login));
        assert!(
            !model.appearance.sidebar_folded.contains(&places.login),
            "the new tab can be seen"
        );
    });
}

#[muxy_ui::test]
fn the_best_match_is_selected_not_the_first(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    view.update(cx, |model, cx| {
        model
            .state
            .rename_project(places.muxy, "Muxy docs")
            .expect("name");
        cx.notify();
    });
    write("docs", cx);
    assert_eq!(listed(&view, cx).first(), Some(&(places.muxy, false)));
    assert_eq!(selected(&view, cx), Some(places.docs));
}

#[muxy_ui::test]
fn a_missing_folder_takes_no_new_tab(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    let before = tabs(&view, places.login, cx);
    let folder = view.read_with(cx, |model, _| {
        model
            .state
            .project(places.login)
            .expect("project")
            .directory
            .clone()
    });
    std::fs::remove_dir_all(folder).expect("delete the folder");
    let row: &'static str = format!("picker-row-{}", places.login).leak();
    click(cx, row);
    redraw(cx);
    assert_eq!(tabs(&view, places.login, cx), before);
    write("login", cx);
    press("enter", cx);
    assert_eq!(tabs(&view, places.login, cx), before);
    assert_eq!(listed(&view, cx).len(), 1, "it stays listed");
}

#[muxy_ui::test]
fn add_project_opens_the_folder_picker(cx: &mut TestAppContext) {
    let (view, _places, cx) = open(|_| (), cx);
    click(cx, "picker-footer-add-project");
    redraw(cx);
    view.read_with(cx, |model, cx| {
        let Some(Overlay::Projects { picker, .. }) = &model.overlay else {
            panic!("no folder picker");
        };
        assert_eq!(
            picker.read(cx).purpose(),
            crate::views::project_picker::Purpose::AddProject
        );
    });
}

#[muxy_ui::test]
fn the_projects_view_has_no_plus(cx: &mut TestAppContext) {
    let (view, _places, cx) = open(|appearance| appearance.sidebar_expanded = false, cx);
    assert!(cx.debug_bounds("new-tab-in").is_some(), "sidebar hidden");
    view.update(cx, |model, cx| {
        model.appearance.sidebar_view = SidebarView::Projects;
        cx.notify();
    });
    redraw(cx);
    assert!(cx.debug_bounds("new-tab-in").is_none());
}

#[muxy_ui::test]
fn worktrees_with_open_tabs_stay_when_a_projects_worktrees_are_off(cx: &mut TestAppContext) {
    let (view, places, cx) = open(|_| (), cx);
    press("escape", cx);
    view.update(cx, |model, cx| {
        model.appearance.worktrees_off.insert(places.muxy);
        cx.notify();
    });
    redraw(cx);
    click(cx, "new-tab-in");
    redraw(cx);
    let nested: Vec<_> = listed(&view, cx)
        .into_iter()
        .filter_map(|(project, nested)| nested.then_some(project))
        .collect();
    assert_eq!(nested, [places.login]);
}
