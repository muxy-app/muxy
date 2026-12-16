use muxy_app_core::PaneId;
use muxy_core::tr;
use muxy_ui_next::{GRID_CELL, project_list as list};
use rune::{Cx, El, ScrollSpec, col, grid, text};

use crate::desktop::{Desktop, PanePaint};
use crate::state::window::Win;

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
        .w_full();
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
    let mut body = col()
        .w_full()
        .grow(1.0)
        .gap(list::GAP)
        .scroll(ScrollSpec::default())
        .child(rows);
    for id in d.model.visible_panes() {
        let key = (Win::Main, id);
        if let Some(pane) = d.paint.get(&key) {
            body = body.child(pane.view(key));
        }
    }
    root.child(body)
}

impl PanePaint {
    fn view(&self, key: (Win, PaneId)) -> El {
        let (cw, ch) = GRID_CELL;
        let w = f32::from(self.size.cols) * cw;
        let h = f32::from(self.size.rows) * ch;
        self.region
            .view(format!("pane-{}", key.1), move |d: &Desktop, cx| {
                let pane = &d.paint[&key];
                grid(pane.size.cols, cw, ch, pane.rows.clone())
                    .key(format!("grid-{}", key.1))
                    .size(w, h)
                    .color(list::theme(cx.system_dark()).text)
            })
            .size(w, h)
    }
}
