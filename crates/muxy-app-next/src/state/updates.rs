use super::{Effect, Effects, Epoch, Msg, Quitting, S, ServerId, TimerKey, Win, projects::Prompt};
use muxy_core::{
    capability::{Capability, Feature::Updates},
    tr,
};
use muxy_desktop_core::{
    boot::{Update, Work},
    server::{
        UpdateMode::{self, EndSessions, Preserve, WhenIdle},
        newer_build,
    },
    updater::{self, Installation, PreparedUpdate},
};
use muxy_ui_next::{ButtonKind, Dialog, DialogButton};
use std::{path::PathBuf, time::Duration};

const LOCAL: ServerId = ServerId::local();
use super::messages::change;
fn job<T: Send + 'static>(
    run: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&mut S, T, &mut Effects) + Send + 'static,
) -> Effect {
    Effect::Background(Box::new(move || {
        let result = run();
        change(move |s, out| done(s, result, out))
    }))
}

enum Phase {
    Checking,
    Downloading,
}
#[derive(Default)]
pub(crate) struct Updater {
    record: PathBuf,
    installation: Option<Installation>,
    pub(super) ready: Option<PreparedUpdate>,
    manual: Option<Win>,
    pub open: bool,
    pub scheduled: bool,
    phase: Option<Phase>,
    pub error: Option<String>,
    sessions: usize,
    pub(super) replacing: bool,
    retry: Option<(Epoch, UpdateMode)>,
    installing: Option<(UpdateMode, muxy_protocol::ServerInfo)>,
}

impl Updater {
    pub(super) fn new(state: &std::path::Path) -> Self {
        Self {
            record: state.with_file_name("pending-update.json"),
            ..Self::default()
        }
    }
    pub(crate) fn version(&self) -> Option<&str> {
        Some(&self.ready.as_ref()?.version)
    }
    pub(super) fn save(
        &mut self,
        update: PreparedUpdate,
        out: &mut Effects,
    ) -> updater::Result<()> {
        let saved = update.persist(&self.record, self.scheduled);
        let discard = if saved.is_ok() {
            self.retry = None;
            self.ready.replace(update)
        } else {
            Some(update)
        };
        if let Some(old) = discard {
            let socket = self.record.with_file_name("server.sock");
            out.push(job(move || old.discard(&socket), |_, _, _| {}));
        }
        saved
    }
}
impl S {
    pub(super) fn start_updates(&self, out: &mut Effects) {
        if !self.capabilities.supports(Updates) {
            return;
        }
        let path = self.updates.record.clone();
        let detect = move || {
            Installation::detect().map(|i| {
                let pending = i.restore(&path);
                let _ = i.cleanup(&path.with_file_name("server.sock"));
                (i, pending)
            })
        };
        out.push(job(detect, |s, r, out| match r {
            Err(e) => s
                .capabilities
                .set(Updates, Capability::Unavailable(e.to_string())),
            Ok((i, pending)) => {
                s.updates.installation = Some(i);
                match pending {
                    Ok(Some((u, scheduled))) => {
                        s.updates.ready = Some(u);
                        s.updates.scheduled = scheduled;
                    }
                    Ok(None) => {}
                    Err(e) => s.fail(e.to_string(), out),
                }
                s.check_updates(None, out);
                s.poll_update(out);
            }
        }));
    }
    pub(super) fn check_updates(&mut self, win: Option<Win>, out: &mut Effects) {
        let u = &mut self.updates;
        if win.is_none() {
            out.push(Effect::Timer(
                TimerKey::AppUpdates,
                Some(Duration::from_secs(3600)),
            ));
        }
        if self.quitting != Quitting::Idle {
            return;
        }
        u.manual = win.or(u.manual);
        if u.phase.is_some() {
            return;
        }
        let Some(i) = u.installation.clone() else {
            if let Some(w) = u.manual.take() {
                let reason = self
                    .capabilities
                    .reason(Updates)
                    .unwrap_or_else(|| tr!("The updater is starting. Try again shortly."));
                alert(w, &reason, out);
            }
            return;
        };
        u.phase = Some(Phase::Checking);
        u.error = None;
        out.push(job(Installation::latest, move |s, r, out| match r {
            Ok(Some(v)) if s.updates.version().is_none_or(|old| v.is_newer_than(old)) => {
                s.updates.phase = Some(Phase::Downloading);
                out.push(job(
                    move || i.prepare(v),
                    |s, r, out| {
                        let saved = r.and_then(|v| s.updates.save(v, out));
                        s.checked_release(saved, out);
                    },
                ));
            }
            other => s.checked_release(other.map(drop), out),
        }));
    }
    fn checked_release(&mut self, r: updater::Result<()>, out: &mut Effects) {
        let u = &mut self.updates;
        u.phase = None;
        u.error = r.err().map(|e| {
            tr!(
                "Could not check for or download the latest app update: %@",
                e.to_string()
            )
            .into()
        });
        if let Some(w) = u.manual.take() {
            if let Some(e) = &u.error {
                alert(w, e, out);
            } else if u.ready.is_none() {
                alert(w, &tr!("Muxy is up to date."), out);
            } else {
                self.review(w, out);
            }
        }
        self.updates.open = false;
    }
    fn review(&mut self, win: Win, out: &mut Effects) {
        let u = &self.updates;
        let local = &self.servers[&LOCAL];
        let (Some(v), Some(info)) = (u.ready.as_ref(), local.info.as_ref()) else {
            return alert(
                win,
                &tr!(
                    "Connect to the server so Muxy can check whether terminal sessions can be preserved."
                ),
                out,
            );
        };
        if self.windows.values().any(|w| !w.prompts.is_empty()) {
            return;
        }
        let version = &v.version;
        let title = tr!("Muxy Update");
        let later = tr!("Not Now");
        let mut d = if u.scheduled {
            Dialog::confirm(
                title,
                tr!(
                    "Muxy %@ will install and restart the app when all terminal sessions end. Currently %lld sessions are running, including idle shells and detached sessions.",
                    version,
                    u.sessions
                ),
                tr!("Cancel Scheduled Update"),
                tr!("Keep Waiting"),
            )
        } else if v.compatible_with(info) {
            let mut d = Dialog::confirm(
                title,
                tr!(
                    "Install Muxy %@ and restart the app? Running terminals will continue, and the server will update when all terminal sessions end. Restarting the server now ends all terminal sessions on this computer, including sessions used by other clients.",
                    version
                ),
                tr!("Update and Restart App"),
                later,
            );
            d.checkbox = Some(tr!("Also restart the server").into());
            d
        } else {
            Dialog::confirm(
                title,
                tr!(
                    "Muxy %@ requires a server restart. You can update automatically when all terminal sessions end, or end them now. Terminal panes will close. App-only panes and settings will remain.",
                    version
                ),
                tr!("Update When Sessions End"),
                later,
            )
        };
        if u.scheduled {
            d.default = 1;
        }
        if d.checkbox.is_none() {
            d.buttons.push(DialogButton::new(
                ButtonKind::Danger,
                tr!("Update and End Sessions…"),
            ));
        }
        self.ask(
            win,
            Prompt::Update(Box::new(d), local.epoch(LOCAL), version.clone()),
        );
    }
    pub(super) fn choose_update(
        &mut self,
        win: Win,
        epoch: Epoch,
        version: String,
        index: usize,
        checked: bool,
        out: &mut Effects,
    ) {
        let u = &self.updates;
        let local = &self.servers[&LOCAL];
        let (Some(v), Some(info)) = (&u.ready, &local.info) else {
            return;
        };
        if u.phase.is_some() || epoch != local.epoch(LOCAL) || version != v.version {
            return;
        }
        if index == 2 {
            let message = tr!(
                "All terminal processes on this computer will end, including sessions used by other clients. Terminal panes will close. App-only panes and settings will remain."
            );
            let d = Dialog::confirm(
                tr!("Update and End All Sessions?"),
                message,
                tr!("Update and End Sessions"),
                tr!("Cancel"),
            )
            .danger();
            self.confirm(
                win,
                d,
                change(move |s, out| {
                    s.choose_update(win, epoch, version, 0, true, out);
                })
                .dispatch(),
            );
        } else if index == 0 {
            if checked {
                self.begin_update(EndSessions, out);
            } else if u.scheduled || !v.compatible_with(info) {
                self.schedule(!u.scheduled, out);
            } else {
                self.begin_update(Preserve, out);
            }
        }
    }
    fn schedule(&mut self, on: bool, out: &mut Effects) {
        let u = &mut self.updates;
        if let Some(v) = &u.ready {
            match v.persist(&u.record, on) {
                Ok(()) => u.scheduled = on,
                Err(e) => self.fail(e.to_string(), out),
            }
        }
    }
    fn available(&self) -> bool {
        let l = &self.servers[&LOCAL];
        self.quitting == Quitting::Idle
            && l.ready()
            && !l.stopping
            && l.restarting.is_none()
            && self.local_settings.busy.is_none()
            && self.updates.phase.is_none()
            && !self.updates.replacing
            && self.windows.values().all(|w| w.prompts.is_empty())
    }
    pub(super) fn poll_update(&mut self, out: &mut Effects) {
        out.push(Effect::Timer(
            TimerKey::ServerUpdates,
            Some(Duration::from_secs(5)),
        ));
        let l = &self.servers[&LOCAL];
        if !self.available()
            || self.updates.error.is_some()
            || !l.discarding.is_empty()
            || self.pending.values().any(|p| p.owner.server == LOCAL)
        {
            return;
        }
        let epoch = l.epoch(LOCAL);
        if let Some((e, mode)) = self.updates.retry.take()
            && e == epoch
        {
            return self.begin_update(mode, out);
        }
        let replace = self.server_pending() && !self.updates.scheduled;
        self.updates.replacing = replace;
        out.push(epoch.send(Work::CheckServerUpdate { replace }));
    }
    fn server_pending(&self) -> bool {
        self.updates.installation.is_some() && self.server_version(LOCAL).is_some_and(newer_build)
    }
    fn begin_update(&mut self, mode: UpdateMode, out: &mut Effects) {
        if self.available()
            && self.updates.ready.is_some()
            && let Some(server) = self.servers[&LOCAL].info.clone()
        {
            self.quit(false, out);
            if self.quitting == Quitting::Preserve {
                self.quitting = Quitting::Update;
                self.updates.installing = Some((mode, server));
            }
        }
    }
    pub(super) fn prepare_update(&mut self, out: &mut Effects) {
        let u = &self.updates;
        if let (Some(update), Some((mode, server))) = (u.ready.clone(), u.installing.clone()) {
            out.push(self.servers[&LOCAL].epoch(LOCAL).send(Work::PrepareUpdate {
                update,
                mode,
                server,
            }));
        }
    }
    pub(super) fn update_result(&mut self, result: Update, out: &mut Effects) {
        let u = &mut self.updates;
        match result {
            Update::ServerChecked(r) => {
                u.replacing = false;
                match r {
                    Ok(v) if v.replaced => {
                        self.disconnect(LOCAL, out);
                        self.connect(LOCAL, Work::ReconnectAfterUpdate(v.server.instance), out);
                    }
                    Ok(v) => {
                        u.sessions = v.sessions;
                        if u.scheduled && u.error.is_none() && v.sessions == 0 {
                            self.begin_update(WhenIdle, out);
                        }
                    }
                    Err(e) => {
                        u.error =
                            Some(tr!("Could not update the server: %@", e.to_string()).into());
                    }
                }
                self.sync_screens(out);
            }
            Update::PreparedForInstall(r) if self.quitting == Quitting::Update => {
                let (Some((mode, info)), Some(v)) = (u.installing.take(), u.ready.clone()) else {
                    return;
                };
                match r {
                    Ok(Some(lock)) => {
                        let path = u.record.clone();
                        self.disconnect(LOCAL, out);
                        out.push(job(
                            move || {
                                v.install(lock, &info)?;
                                let _ = std::fs::remove_file(path);
                                Ok(())
                            },
                            Self::installed,
                        ));
                        return;
                    }
                    Ok(None) if mode != WhenIdle => {
                        u.retry = Some((self.servers[&LOCAL].epoch(LOCAL), mode));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        if matches!(&e, muxy_client::ClientError::Io(e) if e.kind() == std::io::ErrorKind::InvalidData)
                        {
                            u.ready = None;
                            u.scheduled = false;
                            let _ = std::fs::remove_file(&u.record);
                        }
                        u.error =
                            Some(tr!("Could not prepare the app update: %@", e.to_string()).into());
                        self.fail(e.to_string(), out);
                    }
                }
                self.cancel_quit(out);
            }
            _ => {}
        }
    }
    fn installed(&mut self, r: updater::Result<()>, out: &mut Effects) {
        if let Err(e) = r {
            self.cancel_quit(out);
            self.connect(LOCAL, Work::Connect, out);
            self.updates.error =
                Some(tr!("Could not install the app update: %@", e.to_string()).into());
            self.fail(e.to_string(), out);
        } else {
            out.push(Effect::Quit);
        }
    }
}
fn alert(win: Win, text: &str, out: &mut Effects) {
    let d = Dialog::alert(tr!("Muxy Update"), text, tr!("OK"));
    out.push(Msg::Alert(win, Box::new(d)).dispatch());
}
type Label = std::borrow::Cow<'static, str>;
impl S {
    pub(crate) fn update_status(&self) -> Option<(Label, Label, Option<Label>)> {
        let u = &self.updates;
        let l = &self.servers[&LOCAL];
        let count = u.sessions;
        macro_rules! status {
            (@action) => {None};
            (@action $label:expr) => {Some($label)};
            ($($when:expr => $title:expr, $body:expr $(, $action:expr)?;)+) => {
                $(if $when { return Some(($title, $body, status!(@action $($action)?))); })+
                None
            }
        }
        let ready = u.ready.as_ref();
        status! {
            self.quitting == Quitting::Update => tr!("Updating app…"),
                tr!("Installing the app update and restarting Muxy.");
            l.restarting.is_some() => tr!("Restarting server…"),
                tr!("Starting the server and reconnecting to Muxy.");
            matches!(u.phase, Some(Phase::Downloading)) => tr!("Downloading app update…"),
                tr!("Downloading and verifying the latest release. You can keep working.");
            u.phase.is_some() => tr!("Checking for updates…"),
                tr!("Looking for the newest release on your update channel.");
            u.error.is_some() => tr!("App update failed"), Label::Owned(u.error.clone()?), tr!("Retry app update");
            u.retry.is_some() => tr!("App update waiting"),
                tr!("Another update is in progress. Muxy will retry when it finishes.");
            ready.is_some() && l.info.is_none() => tr!("App update ready"),
                tr!("Connect to the server so Muxy can check whether terminal sessions can be preserved."), tr!("Connect to server");
            u.scheduled && count == 1 => tr!("App update waiting for %lld session", count),
                tr!("Muxy will update and restart when all %lld terminal session end, including idle and detached sessions. Keep Muxy open to finish the update.", count),
                tr!("Manage scheduled update…");
            u.scheduled => tr!("App update waiting for %lld sessions", count),
                tr!("Muxy will update and restart when all %lld terminal sessions end, including idle and detached sessions. Keep Muxy open to finish the update.", count),
                tr!("Manage scheduled update…");
            ready.is_some() && ready?.compatible_with(l.info.as_ref()?) => tr!("App update ready"),
                tr!("Restart the app to install the update. Your terminal sessions will keep running. You can update the server afterward."),
                tr!("Update and restart app…");
            ready.is_some() => tr!("App update requires a server restart"),
                tr!("This release needs a new server. Wait for all terminal sessions to end, or confirm ending them to update now."),
                tr!("Review app update…");
            self.server_pending() => tr!("Server update pending"),
                tr!("The app is updated. The server will update when all terminal sessions end, or you can restart it now. Restarting ends all sessions, including idle and detached sessions."),
                tr!("Restart server…");
        }
    }
    pub(super) fn update_action(&mut self, cancel: bool, out: &mut Effects) {
        self.updates.open = false;
        if cancel {
            self.schedule(false, out);
        } else if self.updates.error.is_some() {
            self.check_updates(Some(Win::Main), out);
        } else if !self.servers[&LOCAL].ready() {
            self.connect(LOCAL, Work::Connect, out);
        } else if self.updates.ready.is_some() {
            self.review(Win::Main, out);
        } else if self.server_pending() {
            self.ask(Win::Main, Prompt::Server(LOCAL, true));
        }
    }
}
