use super::*;
use muxy_protocol::{ChannelId, MetadataEvent, SessionMetadata};

fn open_attached_tab(model: &mut AppModel, cx: &mut Context<AppModel>) -> PaneId {
    connect_local(model, cx);
    model.new_tab(cx);
    let pane = model.active_pane().expect("pane");
    let generation = model.generation(ServerId::local());
    let attached = Update::Attached {
        pane,
        session: SessionId::new(42).expect("session"),
        attachment: attachment(),
        created: true,
    };
    model.receive(local(generation, attached), cx);
    shell_says(model, MetadataEvent::Title("~/work".into()), cx);
    pane
}

fn shell_says(model: &mut AppModel, event: MetadataEvent, cx: &mut Context<AppModel>) {
    model.receive_event(
        ServerId::local(),
        ClientEvent::Metadata {
            channel: ChannelId(1),
            event,
        },
        cx,
    );
}

fn shown_titles(
    view: &Entity<AppModel>,
    pane: PaneId,
    cx: &mut VisualTestContext,
) -> (String, Option<String>) {
    view.read_with(cx, |model, cx| {
        let tab = model
            .tab(model.state.pane_tab(pane).expect("tab"))
            .expect("tab");
        (
            tab.title(Some(pane)).to_owned(),
            model
                .terminal(&pane)
                .expect("view")
                .view
                .read(cx)
                .header_title(),
        )
    })
}

#[muxy_ui::test]
fn a_new_pane_shows_its_title_when_the_shell_first_prompts(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let pane = view.update(cx, open_attached_tab);
    cx.run_until_parked();
    assert_eq!(shown_titles(&view, pane, cx), (String::new(), None));

    view.update(cx, |model, cx| {
        model.receive_event(
            ServerId::local(),
            ClientEvent::SessionMetadata {
                session: SessionId::new(42).expect("session"),
                metadata: SessionMetadata {
                    title: "~/work".into(),
                    directory: local_home_directory(),
                    process: None,
                },
            },
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(shown_titles(&view, pane, cx), (String::new(), None));

    view.update(cx, |model, cx| {
        shell_says(
            model,
            MetadataEvent::ScreenPrompts {
                seq: 1,
                rows: vec![0],
            },
            cx,
        );
    });
    cx.run_until_parked();
    let title = String::from("~/work");
    assert_eq!(shown_titles(&view, pane, cx), (title.clone(), Some(title)));
}

#[muxy_ui::test]
fn a_new_pane_without_a_prompt_shows_its_title_after_a_short_wait(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let pane = view.update(cx, open_attached_tab);
    cx.run_until_parked();
    assert_eq!(shown_titles(&view, pane, cx), (String::new(), None));

    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    let title = String::from("~/work");
    assert_eq!(shown_titles(&view, pane, cx), (title.clone(), Some(title)));
}

#[muxy_ui::test]
fn a_new_pane_that_never_attaches_still_gets_a_title(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let pane = view.update(cx, |model, cx| {
        model.new_tab(cx);
        model.active_pane().expect("pane")
    });
    cx.run_until_parked();
    assert_eq!(shown_titles(&view, pane, cx).0, "");

    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    assert_eq!(shown_titles(&view, pane, cx).0, "Terminal");
}

#[muxy_ui::test]
fn a_new_pane_hidden_before_it_attaches_still_gets_a_title(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let first = state.open_terminal_tab(project_id(&state)).expect("tab");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    let pane = view.update(cx, |model, cx| {
        model.new_tab(cx);
        model.active_pane().expect("pane")
    });
    cx.run_until_parked();
    view.update(cx, |model, cx| model.select_tab(first, cx));
    cx.run_until_parked();
    let title = |cx: &mut VisualTestContext| {
        view.read_with(cx, |model, _| {
            model.state.pane(pane).expect("pane").title.clone()
        })
    };
    assert_eq!(title(cx), "");

    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    assert_eq!(title(cx), "Terminal");
}

#[muxy_ui::test]
fn a_pane_shown_again_keeps_its_header_until_it_reattaches(cx: &mut TestAppContext) {
    let mut state = state_with_project();
    let project = project_id(&state);
    let first = state.open_terminal_tab(project).expect("tab");
    let second = state.open_terminal_tab(project).expect("tab");
    let pane = first_project(&state).tabs[0].panes[0].id;
    state
        .set_pane_session(pane, SessionId::new(7))
        .expect("session");
    state.select_tab(project, first).expect("select");
    let (boot, _requests) = stub_boot(state);
    let (view, cx) = launch(boot, cx);
    view.update(cx, |model, cx| {
        attach_panes(model, &[pane], cx);
        let header = |model: &AppModel, cx: &Context<AppModel>| {
            model
                .terminal(&pane)
                .map(|terminal| terminal.view.read(cx).header_title())
        };
        let shown = header(model, cx);
        assert_eq!(shown, Some(Some("sh".into())));
        for _ in 0..2 {
            model.select_tab(second, cx);
            assert_eq!(header(model, cx), None);
            model.select_tab(first, cx);
            assert_eq!(header(model, cx), shown);
        }
    });
}
