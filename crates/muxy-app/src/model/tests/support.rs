use super::*;
use muxy_ui::runtime;

pub(super) fn test_model(boot: Boot, window: &mut Window, cx: &mut Context<AppModel>) -> AppModel {
    crate::l10n::install();
    cx.background_executor().allow_parking();
    AppModel::new(boot, window, cx)
}

pub(crate) fn launch(
    boot: Boot,
    cx: &mut TestAppContext,
) -> (Entity<AppModel>, &mut VisualTestContext) {
    let (model, cx) = cx.add_window_view(|window, cx| test_model(boot, window, cx));
    cx.simulate_resize(size(px(1200.0), px(800.0)));
    cx.run_until_parked();
    (model, cx)
}

pub(in crate::model) fn saved_state(model: &mut AppModel, cx: &mut Context<AppModel>) -> AppState {
    model.finish_saves(cx);
    store::load(&model.path).expect("saved state")
}

pub(in crate::model) fn state_with_project() -> AppState {
    let mut state = AppState::bootstrap().expect("state");
    state
        .add_project(ServerId::local(), crate::test_support::directory())
        .expect("project");
    let operation = state.project_intents(ServerId::local())[0].operation;
    state
        .complete_project_intent(ServerId::local(), operation, true)
        .expect("acknowledged project");
    state
}

pub(in crate::model) fn state_with_home() -> AppState {
    let mut state = AppState::bootstrap().expect("state");
    state
        .ensure_home_project(ServerId::local())
        .expect("home project");
    let operation = state.project_intents(ServerId::local())[0].operation;
    state
        .complete_project_intent(ServerId::local(), operation, true)
        .expect("acknowledged home");
    state
}

pub(in crate::model) fn acknowledge_catalog(model: &mut AppModel, cx: &mut Context<AppModel>) {
    if let Some(sessions) = &mut model.servers.local.catalog.restore {
        for session in sessions {
            if let Some(project) = model
                .state
                .panes()
                .find(|placed| placed.pane.session() == Some(session.id))
                .and_then(|placed| placed.project)
            {
                session.project = project.id;
            }
        }
    }

    while let Some(intent) = model
        .state
        .project_intents(ServerId::local())
        .first()
        .cloned()
    {
        model
            .state
            .complete_project_intent(ServerId::local(), intent.operation, true)
            .expect("fixture server acknowledged project");
    }
    send_local_catalog(model, cx);
}

pub(crate) fn connect_local(model: &mut AppModel, cx: &mut Context<AppModel>) {
    let generation = model.generation(ServerId::local());
    model.receive(local(generation, Update::Connected(Vec::new())), cx);
    acknowledge_catalog(model, cx);
}

pub(crate) fn attach(
    model: &mut AppModel,
    pane: PaneId,
    attachment: muxy_client::Attachment,
    cx: &mut Context<AppModel>,
) {
    let generation = model.generation(ServerId::local());
    let update = Update::Attached {
        pane,
        session: model.state.pane_session(pane).expect("session").1,
        attachment,
        created: false,
    };
    model.receive(local(generation, update), cx);
}

pub(in crate::model) fn attach_panes(
    model: &mut AppModel,
    panes: &[PaneId],
    cx: &mut Context<AppModel>,
) {
    model.servers.local.connection = ConnectionState::Ready;
    for (channel, pane) in (1..).zip(panes) {
        attach(model, *pane, attachment_on(channel), cx);
    }
}

pub(in crate::model) fn local(generation: u64, update: Update) -> (ServerId, u64, Update) {
    (ServerId::local(), generation, update)
}

pub(crate) fn stub_boot(state: AppState) -> (Boot, std::sync::mpsc::Receiver<(u64, Work)>) {
    let (boot, requests, _) = remote_boot(state, Vec::new());
    (boot, requests)
}

pub(in crate::model) type Remotes =
    Rc<std::cell::RefCell<HashMap<ServerId, std::sync::mpsc::Receiver<(u64, Work)>>>>;

pub(in crate::model) fn remote_boot(
    state: AppState,
    servers: Vec<muxy_app_core::settings::ServerEntry>,
) -> (Boot, std::sync::mpsc::Receiver<(u64, Work)>, Remotes) {
    let (work, requests) = std::sync::mpsc::channel();
    let (_, updates) = async_channel::unbounded();
    let directory = crate::test_support::directory();
    let remotes = Remotes::default();
    let started = Rc::clone(&remotes);
    let workers = crate::boot::Workers::with(move |server, _| {
        let (sender, receiver) = std::sync::mpsc::channel();
        started.borrow_mut().insert(server, receiver);
        Ok(sender)
    });
    let settings = muxy_app_core::settings::Settings {
        servers,
        ..muxy_app_core::settings::Settings::default()
    };
    (
        Boot {
            import_message: None,
            stopped_in_background: false,
            show_onboarding: false,
            fresh: false,
            composer: muxy_app_core::composer::ComposerStore::load_from(&directory),
            state,
            state_path: directory.join("state.json"),
            settings,
            terminal: muxy_app_core::settings::TerminalSettings::default(),
            work,
            workers,
            updates,
        },
        requests,
        remotes,
    )
}

pub(crate) fn click(cx: &mut VisualTestContext, selector: &'static str) {
    redraw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector}"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

pub(in crate::model) fn menu_item(
    view: &Entity<AppModel>,
    cx: &mut VisualTestContext,
    wanted: impl Fn(crate::views::menu::Command) -> bool,
) -> &'static str {
    let index = view.read_with(cx, |model, _| {
        let Some(Overlay::Menu(menu)) = &model.overlay else {
            panic!("no menu is open");
        };
        menu.popup
            .items
            .iter()
            .position(|item| item.command().is_some_and(&wanted))
            .expect("the menu lists the item")
    });
    format!("menu-item-{index}").leak()
}

pub(crate) fn redraw(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

pub(crate) fn accessibility_id(id: String) -> String {
    let element = runtime::ElementId::from(runtime::SharedString::from(id));
    format!("{element:?}")
}

pub(crate) fn accessibility_tree(cx: &mut VisualTestContext) -> serde_json::Value {
    redraw(cx);
    let tree = cx
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("accessibility tree");
    serde_json::from_str(&tree).expect("tree")
}

pub(super) fn wait_for_extensions(model: &Entity<AppModel>, cx: &mut VisualTestContext) {
    pump_until(cx, |cx| {
        model.read_with(cx, |model, _| model.extensions_loaded())
    });
}

#[track_caller]
pub(crate) fn pump_until(
    cx: &mut VisualTestContext,
    done: impl FnMut(&mut VisualTestContext) -> bool,
) {
    assert!(pumped(cx, done), "the background work did not finish");
}

pub(crate) fn pumped(
    cx: &mut VisualTestContext,
    mut done: impl FnMut(&mut VisualTestContext) -> bool,
) -> bool {
    for _ in 0..2000 {
        cx.run_until_parked();
        if done(cx) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

pub(crate) fn drain_work(requests: &std::sync::mpsc::Receiver<(u64, Work)>) -> Vec<Work> {
    requests.try_iter().map(|(_, work)| work).collect()
}

pub(in crate::model) fn attachment() -> muxy_client::Attachment {
    attachment_on(1)
}

pub(in crate::model) fn attachment_on(channel: u32) -> muxy_client::Attachment {
    let screen = saved_screen();
    let grid = muxy_client::RunGrid {
        graphics: muxy_protocol::Graphics::default(),
        prompts: std::collections::BTreeSet::default(),
        prompt_state: muxy_client::ScreenPrompts::default(),
        links: muxy_client::ScreenLinks::default(),
        size: screen.size,
        rows: screen.rows.into_iter().map(|row| row.runs).collect(),
        cursor: screen.cursor,
        modes: muxy_protocol::Modes::default(),
        history: std::collections::VecDeque::new(),
        history_cursor: None,
        history_total: 0,
        history_fresh: true,
    };
    muxy_client::Attachment {
        terminal: muxy_client::AttachedTerminal::new(muxy_protocol::ChannelId(channel), grid),
        server_input: false,
        title: String::new(),
        directory: muxy_protocol::ServerPath(b"/tmp".to_vec()),
        process: Some(muxy_protocol::ForegroundProcess {
            name: "sh".into(),
            is_shell: true,
        }),
    }
}
