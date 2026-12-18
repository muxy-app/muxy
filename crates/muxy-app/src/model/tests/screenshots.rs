use std::path::Path;
use std::sync::Arc;

use gpui::{AnyWindowHandle, HeadlessAppContext, IntoElement, ParentElement, Render, Styled, div};
use muxy_ui::controls::{Choice, Style, segmented};
use muxy_ui::theme::{ColorScheme, Metrics, Theme};

use super::*;

struct Component;

impl Render for Component {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::from_scheme(&ColorScheme::default());
        let metrics = Metrics::new(1.0);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.bg)
            .child(segmented(
                Style {
                    theme: &theme,
                    metrics: &metrics,
                },
                "theme",
                "Appearance",
                &[
                    Choice::new("system", "System"),
                    Choice::new("light", "Light"),
                    Choice::new("dark", "Dark"),
                ],
                "dark",
                |_, _, _| {},
            ))
    }
}

fn capture(cx: &mut HeadlessAppContext, handle: AnyWindowHandle, folder: &Path, name: &str) {
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| window.draw(cx).clear(cx))
        .expect("draw");
    cx.capture_screenshot(handle)
        .expect("Metal frame")
        .save(folder.join(name))
        .expect("save PNG");
}

fn canned_terminal() -> muxy_client::Attachment {
    let mut attachment = attachment();
    let grid = &mut attachment.terminal.grid;
    for (row, text) in [
        "$ cargo test -p muxy-ui",
        "    Finished test profile",
        "     Running unit tests",
        "",
        "test result: ok. All tests passed.",
        "",
        "$ ",
    ]
    .into_iter()
    .enumerate()
    {
        grid.rows[row] = vec![muxy_protocol::Run {
            text: text.into(),
            width: text.len().try_into().expect("short ASCII row"),
            style: muxy_protocol::Style::default(),
        }];
    }
    grid.cursor.row = 6;
    grid.cursor.col = 2;
    attachment
}

#[test]
#[ignore = "Renders with Core Text and Metal on macOS"]
fn render_screens() {
    let folder = PathBuf::from(std::env::var_os("MUXY_SHOTS").expect("set MUXY_SHOTS"));
    std::fs::create_dir_all(&folder).expect("screenshot directory");
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(gpui_platform_apple::AppleTextSystem::new()),
        Arc::new(muxy_ui::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    let component = cx
        .open_window(size(px(420.), px(108.)), |_, cx| cx.new(|_| Component))
        .expect("component");
    capture(&mut cx, component.into(), &folder, "component.png");

    let mut state = state_with_home();
    let project = project_id(&state);
    state.open_terminal_tab(project).expect("tab");
    let pane = first_project(&state).tabs[0].panes[0].id;
    let session = SessionId::new(1).expect("session");
    state
        .set_pane_session(pane, Some(session))
        .expect("pane session");
    let (boot, _requests) = stub_boot(state);
    cx.update(|cx| crate::views::workspace::bind_keys(&boot.settings.keymap, cx));
    let workspace = cx
        .open_window(size(px(1180.), px(760.)), |window, cx| {
            cx.new(|cx| AppModel::new(boot, window, cx))
        })
        .expect("workspace");
    workspace
        .update(&mut cx, |model, _, cx| {
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Connected(vec![SessionInfo {
                        project,
                        id: session,
                        directory: local_home_directory(),
                    }]),
                ),
                cx,
            );
            acknowledge_catalog(model, cx);
            model.receive(
                (
                    ServerId::local(),
                    1,
                    Update::Attached {
                        pane,
                        session,
                        attachment: canned_terminal(),
                        created: false,
                    },
                ),
                cx,
            );
        })
        .expect("attach grid");
    capture(&mut cx, workspace.into(), &folder, "workspace.png");
    workspace
        .update(&mut cx, |model, window, cx| {
            model.show_settings_category(crate::views::settings::Category::Appearance, window, cx);
        })
        .expect("open appearance");
    capture(&mut cx, workspace.into(), &folder, "appearance.png");
}
