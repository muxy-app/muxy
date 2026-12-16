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
pub(crate) fn empty_boot() -> Result<Boot, AppError> {
    let profile = muxy_desktop_core::test_support::directory();
    Ok(boot(
        AppState::bootstrap()?,
        Vec::new(),
        &profile,
        Requests::default(),
    ))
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
            let app = crate::app(&model.state, &model.settings, &[]).with_state(self.desktop);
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
        pub(crate) fn post(&self, msg: Msg) {
            post(&self.handle, msg);
        }

        pub(crate) fn frame(&mut self, by: Duration) -> bool {
            self.rt.frame(by.as_secs_f64())
        }

        pub(crate) fn row_builds(&self, window: Win, pane: PaneId) -> usize {
            self.rt.state.paint[&(window, pane)].builds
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
