use muxy_core::tr;
use muxy_ui_next::project_list as list;
use rune::{Cx, El, ScrollSpec, col, text};

use crate::desktop::Desktop;

pub(crate) fn view(d: &Desktop, cx: &mut Cx<Desktop>) -> El {
    let theme = list::theme(cx.system_dark());
    let title = tr!("Projects");
    let mut root = col()
        .key("main")
        .instant_changes()
        .w_full()
        .h_full()
        .padding(list::PADDING)
        .gap(list::GAP)
        .fill(theme.bg)
        .child(text(title.clone()).font(list::TITLE).color(theme.text));
    let problems = &d.model.problems;
    for message in [&problems.configuration, &problems.error]
        .into_iter()
        .flatten()
    {
        root = root.child(
            text(message.clone())
                .font(list::NAME)
                .color(theme.text_secondary)
                .wrap(),
        );
    }
    let mut rows = col()
        .key("projects")
        .role("list")
        .label(title)
        .gap(list::GAP)
        .w_full()
        .grow(1.0)
        .scroll(ScrollSpec::default());
    for project in d
        .model
        .state
        .projects()
        .iter()
        .filter(|p| p.server_id.is_local())
    {
        rows = rows.child(
            text(project.name.clone())
                .key(format!("project-{}", project.id))
                .role("listitem")
                .label(project.name.clone())
                .font(list::NAME)
                .color(theme.text)
                .truncate(),
        );
    }
    root.child(rows)
}
