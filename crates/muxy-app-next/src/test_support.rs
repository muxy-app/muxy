use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};

use muxy_app_core::settings::{ServerEntry, Settings, TerminalSettings};
use muxy_app_core::{AppError, AppState, ServerId};
use muxy_desktop_core::boot::{Boot, Work, Workers};

type Requests = Rc<RefCell<HashMap<ServerId, Receiver<(u64, Work)>>>>;

fn boot(state: AppState, servers: Vec<ServerEntry>, profile: &Path, requests: Requests) -> Boot {
    let (work, local) = mpsc::channel();
    requests.borrow_mut().insert(ServerId::local(), local);
    let workers = Workers::with(move |server, _| {
        let (worker, receiver) = mpsc::channel();
        requests.borrow_mut().insert(server, receiver);
        Ok(worker)
    });
    Boot {
        import_message: None,
        stopped_in_background: false,
        show_onboarding: false,
        fresh: false,
        composer: muxy_app_core::composer::ComposerStore::load_from(profile),
        state,
        state_path: profile.join("desktop-state.json"),
        settings: Settings {
            servers,
            ..Settings::default()
        },
        terminal: TerminalSettings::default(),
        work,
        workers,
        updates: async_channel::unbounded().1,
    }
}

#[cfg(feature = "tooling")]
pub(crate) fn tooling_boot() -> Result<Boot, AppError> {
    let profile = muxy_desktop_core::test_support::directory();
    let fixture = std::env::var("MUXY_RESTORE_FIXTURE");
    let state = if fixture.is_ok() {
        restore_fixture()?
    } else {
        AppState::bootstrap()?
    };
    let mut boot = boot(state, Vec::new(), &profile, Requests::default());
    boot.stopped_in_background = fixture.as_deref() == Ok("background");
    Ok(boot)
}

pub(crate) fn restore_fixture() -> Result<AppState, AppError> {
    use muxy_app_core::{Branch, Direction, store};
    use muxy_desktop_core::test_support::directory;
    let mut state = AppState::bootstrap()?;
    let local = ServerId::local();
    let space = state.create_workspace("Studio")?;
    let docs = state.add_project(local, directory())?;
    state.set_workspace_member(space, docs, true)?;
    state.open_terminal_tab(docs)?;
    let app = state.add_project(local, directory())?;
    state.set_workspace_member(space, app, true)?;
    state.select_workspace(Some(space))?;
    state.open_terminal_tab(app)?;
    let tab = state.open_terminal_tab(app)?;
    let left = state
        .window()
        .active_pane
        .ok_or_else(|| AppError::InvalidState("missing fixture pane".into()))?;
    let top = state.split_pane(left, Direction::Right)?;
    let bottom = state.split_pane(top, Direction::Down)?;
    state.set_ratio(tab, &[], 0.6)?;
    state.set_ratio(tab, &[Branch::Second], 0.4)?;
    for (pane, title) in [(left, "Editor"), (top, "Build"), (bottom, "Tests")] {
        state.set_pane_title(pane, title)?;
    }
    let file = directory().join("desktop-state.json");
    store::save(&file, &state)?;
    store::load(file)
}

#[cfg(test)]
pub(crate) use harness::*;

#[cfg(test)]
mod harness {
    use std::time::Duration;

    use muxy_app_core::{PaneId, store};
    use muxy_desktop_core::boot::Update;
    use rune::{AppHandle, Env, Runtime, Tx};
    use tempfile::TempDir;

    use super::*;
    use crate::desktop::{Desktop, dispatch, post};
    use crate::state::messages::Msg;
    use crate::state::timers::Clock;
    use crate::state::window::Win;

    pub(crate) struct FakeBoot {
        pub(crate) boot: Boot,
        pub(crate) requests: Requests,
        pub(crate) profile: TempDir,
    }

    pub(crate) fn stub_boot(state: AppState) -> FakeBoot {
        remote_boot(state, Vec::new())
    }

    #[allow(clippy::expect_used, reason = "Test profile setup")]
    pub(crate) fn remote_boot(state: AppState, servers: Vec<ServerEntry>) -> FakeBoot {
        let profile = tempfile::tempdir().expect("create test profile");
        let requests = Requests::default();
        let boot = boot(state, servers, profile.path(), Rc::clone(&requests));
        FakeBoot {
            boot,
            requests,
            profile,
        }
    }

    pub(crate) struct Harness {
        pub(crate) desktop: Desktop,
        pub(crate) requests: Requests,
        pub(crate) profile: TempDir,
    }

    impl Harness {
        pub(crate) fn new(fake: FakeBoot) -> Self {
            Self {
                desktop: Desktop::new(fake.boot, Clock::Manual(Duration::ZERO), None),
                requests: fake.requests,
                profile: fake.profile,
            }
        }

        pub(crate) fn send(&mut self, msg: Msg) {
            dispatch(&mut self.desktop, msg, &mut Tx::default());
        }

        pub(crate) fn reply(&mut self, server: ServerId, generation: u64, update: Update) {
            self.send(Msg::ingress(server, generation, update));
        }

        pub(crate) fn take_work(&mut self, server: ServerId) -> Vec<(u64, Work)> {
            self.requests.borrow()[&server].try_iter().collect()
        }

        pub(crate) fn advance(&mut self, by: Duration) {
            self.desktop.runner.clock.advance(by);
            self.desktop.drain_timers(&mut Tx::default());
        }

        pub(crate) fn fail_next_save(&mut self) {
            self.desktop.runner.fail_next_save = true;
        }

        pub(crate) fn reload(&self) -> Result<AppState, AppError> {
            store::load(&self.desktop.runner.state_path)
        }

        pub(crate) fn into_headless(self, size: (f32, f32), env: Env) -> Headless {
            let elapsed = self.desktop.runner.clock.now();
            let model = &self.desktop.model;
            let app = crate::app(
                &model.state,
                &model.settings,
                &model.terminal.keybindings,
                &[],
            )
            .with_state(self.desktop);
            let handle = app.handle();
            let mut rt = app.headless_runtime(size, env);
            if !elapsed.is_zero() {
                rt.frame(elapsed.as_secs_f64());
            }
            Headless {
                rt,
                handle,
                requests: self.requests,
                _profile: self.profile,
            }
        }
    }

    pub(crate) struct Headless {
        pub(crate) rt: Runtime<Desktop>,
        handle: AppHandle<Desktop>,
        pub(crate) requests: Requests,
        _profile: TempDir,
    }

    impl Headless {
        pub(crate) fn listen(&mut self) {
            self.rt.state.runner.listen(self.handle.clone());
        }

        pub(crate) fn post(&self, msg: Msg) {
            post(&self.handle, msg);
        }

        pub(crate) fn frame(&mut self, by: Duration) -> bool {
            self.rt.frame(by.as_secs_f64())
        }

        pub(crate) fn row_builds(&self, window: Win, pane: PaneId) -> usize {
            self.rt.state.paint[&(window, pane)].builds()
        }
    }

    #[allow(dead_code, reason = "Headless input for interactive views")]
    impl Headless {
        #[track_caller]
        pub(crate) fn click(&mut self, key: &str) {
            self.rt.click(key);
        }

        pub(crate) fn key(&mut self, event: rune::KeyEvent) {
            self.rt.key(event);
        }
    }
}
