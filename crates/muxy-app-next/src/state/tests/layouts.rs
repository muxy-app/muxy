use super::*;
use muxy_app_core::project_layouts::{Config, Descriptor};
use muxy_ui_next::PickerEvent;

fn layout() -> Descriptor {
    Descriptor {
        name: "dev".into(),
        path: ServerPath::from(".muxy/layouts/dev.yaml"),
    }
}

fn choose(h: &mut Harness, project: ProjectId) -> u64 {
    h.take_work(LOCAL);
    h.send(Msg::Layouts(project));
    let request = h
        .sent(LOCAL)
        .find_map(|work| match work {
            Work::ProjectLayouts {
                project: target,
                request,
            } if target == project => Some(request),
            _ => None,
        })
        .expect("listing");
    h.local(Update::ProjectLayouts {
        project,
        request,
        result: Ok(vec![layout()]),
    });
    h.send(Msg::Layout(Some(PickerEvent::Confirm)));
    assert!(
        sent!(h,Work::LoadProjectLayout{project:target,request:tag,layout:row} if tag==request && target==project && row==layout())
    );
    request
}

fn loaded(project: ProjectId, request: u64, text: &str) -> Update {
    Update::ProjectLayout {
        project,
        request,
        layout: layout(),
        result: Config::parse(text),
    }
}

#[test]
fn replacing_a_pinned_tab_only_starts_commands_and_discards_after_confirmation() {
    let (mut s, project, other, pane, _) = two_projects();
    bind(&mut s, pane, 42);
    acknowledge(&mut s);
    let old = s.pane_tab(pane).expect("tab");
    s.toggle_tab_pin(old).expect("pin");
    let mut h = Harness::new(stub_boot(s));
    h.identify(vec![info(project, 42)]);
    let preserved = h.state().project(other).expect("other").tabs.clone();
    for answer in [Answer::Cancel, Answer::Confirm] {
        let request = choose(&mut h, project);
        h.local(loaded(
            project,
            request,
            "panes: [{tab: nvim}, {tab: 'npm test'}]",
        ));
        assert!(h.state().pane(pane).is_some());
        assert!(!sent!(h, Work::Attach { .. } | Work::Discard(..)));
        h.answer(answer);
    }
    assert_eq!(h.current().id, project);
    assert_eq!(h.current().tabs[0].panes.len(), 2);
    assert_ne!(h.current().tabs[0].id, old);
    assert_eq!(h.state().project(other).expect("other").tabs, preserved);
    assert_eq!(h.saved(), *h.state());
    let work: Vec<_> = h.sent(LOCAL).collect();
    assert!(
        work.iter()
            .any(|w| matches!(w,Work::Discard(id,_) if *id==session(42)))
    );
    assert_eq!(
        work.iter()
            .filter(|w| matches!(w,Work::Attach{project:p,..} if *p==project))
            .count(),
        2
    );
}

#[test]
fn stale_invalid_and_unsaved_layouts_cannot_destroy_sessions() {
    for changed in [false, true] {
        let (s, pane) = terminal();
        let mut h = ready(s, &[42]);
        let id = h.current().id;
        let old = choose(&mut h, id);
        h.send(Msg::Layout(None));
        let next = choose(&mut h, id);
        h.local(loaded(id, old, "tab: stale"));
        h.local(loaded(id, next, "panes: []"));
        assert!(h.desktop.model.windows[&Win::Main].prompts.is_empty());
        assert!(h.desktop.model.problems.error.is_some());
        let next = choose(&mut h, id);
        h.local(loaded(id, next, "tab: nvim"));
        if changed {
            h.desktop
                .model
                .state
                .split_pane(pane, Right)
                .expect("new pane");
        } else {
            h.fail_next_save();
        }
        let original = h.current().tabs.clone();
        h.answer(Answer::Confirm);
        assert_eq!(h.current().tabs, original);
        assert!(!sent!(h, Work::Attach { .. } | Work::Discard(..)));
    }
}

#[test]
fn restored_hidden_layout_commands_survive_retry_and_run_only_once() {
    let (mut s, _) = terminal();
    let config = Config::parse("tabs: ['echo first', 'echo hidden']").expect("layout");
    let hidden = s
        .apply_project_layout(s.current_project_id().expect("home"), &config)
        .expect("panes")[1];
    let mut h = ready(
        serde_json::from_slice(&serde_json::to_vec(&s).expect("save")).expect("restore"),
        &[],
    );
    assert!(sent!(h,Work::Attach{pane,..} if pane==hidden));
    h.failed(hidden, false, None, ErrorCode::BadPath);
    assert_eq!(h.state().startup_command(hidden), Some("echo hidden"));
    h.attached(LOCAL, hidden, session(71), true);
    assert_eq!(h.saved().startup_command(hidden), None);
    h.attached(LOCAL, hidden, session(71), false);
    let commands: Vec<_> = h
        .sent(LOCAL)
        .filter_map(|w| match w {
            Work::Input(_, bytes) => Some(bytes),
            _ => None,
        })
        .collect();
    assert_eq!(commands, [b"echo hidden\r".to_vec()]);
}
