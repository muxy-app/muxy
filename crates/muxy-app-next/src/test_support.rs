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
