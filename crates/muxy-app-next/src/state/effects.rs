use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use muxy_app_core::opener::OpenRequest;
use muxy_app_core::settings::{PairingTokens, ProxySettings, ServerEntry};
use muxy_app_core::{PaneId, ServerId, store};
use muxy_client::{ProxyCommand, RemoteEndpoint};
use muxy_core::tr;
use muxy_desktop_core::askpass::Passwords;
use muxy_desktop_core::boot::{Target, Work, Worker, Workers};
use muxy_desktop_core::diagnostics::event;
use muxy_desktop_core::{diagnostics, proxy};
use muxy_protocol::DeviceCredential;
use rune::{AppHandle, Tx};

use super::messages::{Effect, Epoch, FileJob, Msg, Picker, Then};
use super::socket::reload_terminal;
use super::timers::{Clock, TimerKey, Timers};
use super::window::Win;
use super::{PaneRuntime, S};
use crate::desktop::{Bridge, Desktop};
use crate::terminal::PanePaint;

pub(crate) struct Runner {
    pub(crate) state_path: PathBuf,
    listener: Option<super::socket::Listener>,
    pub(super) workers: Workers,
    pub(super) passwords: Passwords,
    pub(super) proxy: Option<ProxyCommand>,
    ssh: BTreeMap<ServerId, (muxy_client::SshTarget, Option<muxy_client::SshTarget>)>,
    senders: BTreeMap<ServerId, Worker>,
    pub(crate) handle: Option<AppHandle<Desktop>>,
    pub(crate) timers: Timers,
    pub(crate) clock: Clock,
    pub(crate) bridge: Option<Bridge<crate::desktop::WorkerUpdate>>,
    #[cfg(any(target_os = "linux", windows))]
    pub(crate) launches: Option<Bridge<Vec<String>>>,
    #[cfg(test)]
    pub(crate) raises: usize,
    #[cfg(test)]
    pub(super) project_launches: Vec<(PathBuf, String)>,
    #[cfg(test)]
    pub(super) links: Vec<OpenRequest>,
    #[cfg(test)]
    pub(crate) fail_next_save: bool,
}

impl Effect {
    pub(super) fn diagnostics_timer() -> Self {
        Self::Timer(TimerKey::Diagnostics, Some(Duration::from_secs(2)))
    }

    pub(super) fn save_soon() -> Self {
        Self::Timer(TimerKey::Save, Some(Duration::from_millis(200)))
    }
}

impl Runner {
    pub(super) fn new(
        state_path: PathBuf,
        work: Worker,
        workers: Workers,
        clock: Clock,
        settings: Option<&ProxySettings>,
    ) -> Self {
        let socket = state_path.with_file_name(format!("askpass-{}.sock", std::process::id()));
        proxy::use_for_app(settings);
        let proxy = settings
            .filter(|s| s.global)
            .and_then(|s| proxy::ssh_command(s).ok());
        Self {
            state_path,
            listener: None,
            workers,
            proxy,
            passwords: Passwords::new(socket),
            ssh: BTreeMap::new(),
            senders: BTreeMap::from([(ServerId::local(), work)]),
            handle: None,
            timers: Timers::default(),
            clock,
            bridge: None,
            #[cfg(any(target_os = "linux", windows))]
            launches: None,
            #[cfg(test)]
            raises: 0,
            #[cfg(test)]
            project_launches: Vec::new(),
            #[cfg(test)]
            links: Vec::new(),
            #[cfg(test)]
            fail_next_save: false,
        }
    }

    pub(super) fn save_proxy(&mut self, settings: Option<&ProxySettings>) -> Result<(), String> {
        let path = self.state_path.with_file_name("proxy.toml");
        let command = settings
            .filter(|s| s.global)
            .map(proxy::ssh_command)
            .transpose()
            .map_err(|e| e.to_string())?;
        match settings {
            Some(s) => s.save(&path),
            None => ProxySettings::remove(&path),
        }
        .map_err(|e| e.to_string())?;
        proxy::use_for_app(settings);
        self.proxy = command;
        Ok(())
    }

    pub(crate) fn listen(&mut self, handle: AppHandle<Desktop>) {
        self.listener = super::socket::listen(&self.state_path, handle);
    }

    pub(crate) fn stop(&self, epoch: Epoch) {
        if let Some(worker) = self.senders.get(&epoch.server) {
            let _ = worker.send((epoch.generation, Work::Stop));
        }
    }

    fn start(&mut self, epoch: Epoch, entry: &ServerEntry) -> io::Result<()> {
        let target = self.target(entry)?;
        self.ssh.remove(&entry.id);
        if let Target::Ssh(ssh) = &target {
            self.ssh.insert(entry.id, (ssh.clone(), None));
        }
        let worker = self.workers.start(entry.id, target)?;
        if let Some(old) = self.senders.insert(entry.id, worker) {
            let _ = old.send((epoch.generation, Work::Stop));
        }
        Ok(())
    }

    fn target(&mut self, entry: &ServerEntry) -> io::Result<Target> {
        if let Some(paired) = &entry.paired {
            let tokens = self.state_path.with_file_name("paired-servers.toml");
            let token = PairingTokens::load(&tokens)
                .map_err(|error| io::Error::other(error.to_string()))?
                .token(entry.id)
                .ok_or_else(|| {
                    io::Error::other(
                        tr!("This computer has no pairing for it. Pair again with a new link.")
                            .to_string(),
                    )
                })?;
            let fingerprint = paired.fingerprint().ok_or_else(|| {
                io::Error::other(tr!("Its saved certificate fingerprint is invalid.").to_string())
            })?;
            return Ok(Target::Paired {
                endpoint: RemoteEndpoint {
                    hosts: paired.hosts.clone(),
                    port: paired.port,
                    fingerprint,
                },
                credential: DeviceCredential {
                    device: paired.device,
                    token,
                },
            });
        }
        let mut ssh = muxy_desktop_core::remote_servers::ssh_target(entry, self.proxy.as_ref())?;
        if entry.password_login {
            let login = ssh.login()?;
            ssh = ssh.with_askpass(self.passwords.askpass(entry.id, login)?);
        }
        Ok(Target::Ssh(ssh))
    }

    pub(crate) fn timer(&mut self, key: TimerKey, delay: Option<Duration>, tx: &mut Tx) {
        let now = self.clock.now();
        self.timers.set(key, delay.map(|delay| now + delay));
        if crate::desktop::primary(tx) {
            self.timers.arm(now, tx);
        } else if let Some(handle) = &self.handle {
            handle.wake();
        }
    }

    fn worker_command(&mut self, epoch: Epoch, work: Box<Work>) -> Option<Msg> {
        let work = match (*work, &self.proxy) {
            (Work::ConnectWithSsh(ssh), Some(proxy)) => {
                Work::ConnectWithSsh(Box::new(ssh.with_proxy(proxy.clone())))
            }
            (work, _) => work,
        };
        if let Some((_, active)) = self.ssh.get_mut(&epoch.server) {
            match &work {
                Work::ConnectWithSsh(target) => *active = Some(*target.clone()),
                Work::Connect => *active = None,
                Work::Stop => {
                    self.ssh.remove(&epoch.server);
                }
                _ => {}
            }
        }
        self.send(epoch, Box::new(work), None)
    }
    fn send(
        &self,
        epoch: Epoch,
        work: Box<Work>,
        startup: Option<(PaneId, String)>,
    ) -> Option<Msg> {
        let Some(worker) = self.senders.get(&epoch.server) else {
            return Some(Msg::SendFailed(epoch, work, startup));
        };
        if let Err(std::sync::mpsc::SendError((_, work))) = worker.send((epoch.generation, *work)) {
            return Some(Msg::SendFailed(epoch, Box::new(work), startup));
        }
        None
    }

    fn raise(&mut self) {
        #[cfg(test)]
        {
            self.raises += 1;
        }
        if let Some(handle) = &self.handle {
            handle.open();
        }
    }

    fn save(&mut self, edit: super::messages::Edit, model: &S, tx: &mut Tx) -> Msg {
        let mut candidate = Box::new(model.state.clone());
        let mut then = match edit(&mut candidate) {
            Ok(then) => then,
            Err(error) => return Msg::EditFailed(error),
        };
        if let Then::Moved(moves, _) = &mut then
            && let Err(error) = model.prepare_moves(&mut candidate, moves)
        {
            return Msg::EditFailed(super::EditError::Change(error));
        }
        if let Then::Import(current, legacy) = &mut then
            && let Err(error) = super::projects::keep_preferences(
                &self.state_path.with_file_name("settings.toml"),
                current,
                legacy,
            )
        {
            return Msg::Stored(candidate, then, Err(error));
        }
        self.timer(TimerKey::Save, None, tx);
        #[cfg(test)]
        if std::mem::take(&mut self.fail_next_save) {
            return Msg::Stored(candidate, then, Err("save failed".into()));
        }
        let result = store::save(&self.state_path, &candidate).map_err(|error| error.to_string());
        Msg::Stored(candidate, then, result)
    }

    #[cfg(target_os = "macos")]
    fn refresh_menu(&self, model: &S) -> Option<Msg> {
        if rune::is_headless() {
            return None;
        }
        opened(crate::commands::menu::refresh(
            self.handle.as_ref()?,
            &model.settings.keymap,
            &model.capabilities,
        ))
    }

    fn open_link(
        &mut self,
        request: OpenRequest,
        at: [f32; 2],
        model: &S,
        tx: &mut Tx,
    ) -> Option<Msg> {
        if let muxy_app_core::opener::Target::File(file) = &request.target
            && !request.context.server.is_local()
        {
            model.remote_menu(request.context.server, &file.path, at, tx);
            return None;
        }
        if rune::is_headless() || cfg!(test) {
            #[cfg(test)]
            self.links.push(request);
            return None;
        }
        let settings = model.settings.openers.clone();
        let handle = self.handle.clone()?;
        opened(rune::task::spawn("open-link", move || {
            if let Some(msg) = opened(muxy_desktop_core::opener::open(&request, &settings)) {
                crate::desktop::post(&handle, msg);
            }
        }))
    }

    pub(super) fn files(&self, model: &S, epoch: Epoch, job: FileJob) -> Option<Msg> {
        let (send, recv) = async_channel::bounded(1);
        if model.servers.get(&epoch.server).is_some_and(|s| {
            s.ready() && s.catalog.restore.is_none() && s.generation == epoch.generation
        }) {
            self.send(epoch, Box::new(Work::ExtensionClient(send)), None);
        } else {
            drop(send);
        }
        let handle = self.handle.clone()?;
        opened(rune::task::spawn_background("terminal-files", move || {
            let client = recv
                .recv_blocking()
                .ok()
                .flatten()
                .ok_or_else(|| tr!("Disconnected").to_string());
            if let Some(reply) = job(client) {
                crate::desktop::post(&handle, reply);
            }
        }))
    }

    fn create_folder(&self, win: Win, path: PathBuf) -> Option<Msg> {
        let create = move || {
            let result = std::fs::create_dir_all(&path)
                .map(|()| Some(path))
                .map_err(|error| tr!("Could not create folder: %@", error.to_string()).to_string());
            Msg::Picked(win, Picker::Folder, result)
        };
        if let Some(handle) = self.handle.clone() {
            std::thread::spawn(move || {
                let msg = create();
                handle.update(move |d, tx| crate::desktop::dispatch(d, msg, tx));
            });
        } else {
            return Some(create());
        }
        None
    }

    fn openers(&self, model: &S, settings: muxy_app_core::settings::OpenerSettings) -> Msg {
        let mut next = model.settings.clone();
        next.openers = settings;
        match next.save_openers(&self.state_path.with_file_name("settings.toml")) {
            Ok(()) => Msg::Openers(Box::new(next.openers)),
            Err(e) => Msg::EditFailed(super::EditError::Change(
                tr!("Could not save the default app: %@", e.to_string()).into_owned(),
            )),
        }
    }
    fn launch(&mut self, path: PathBuf, app: String) -> Option<Msg> {
        if cfg!(test) || rune::is_headless() {
            #[cfg(test)]
            self.project_launches.push((path, app));
            return None;
        }
        let handle = self.handle.clone()?;
        opened(rune::task::spawn_background("open-project", move || {
            if let Err(e) = muxy_desktop_core::opener::open_project(&path, &app) {
                crate::desktop::post(&handle, Msg::LaunchFailed(e.to_string()));
            }
        }))
    }

    pub(super) fn background(&self, job: Box<dyn FnOnce() -> Msg + Send>) -> Option<Msg> {
        let Some(handle) = self.handle.clone() else {
            return Some(job());
        };
        opened(rune::task::spawn_background("desktop-job", move || {
            crate::desktop::post(&handle, job());
        }))
    }

    #[allow(
        clippy::too_many_lines,
        reason = "One dispatch table for desktop effects"
    )]
    fn run(&mut self, effect: Effect, model: &S, tx: &mut Tx) -> Option<Msg> {
        let prefs = || self.state_path.with_file_name("settings.toml");
        match effect {
            Effect::Remote(epoch, cmd) => {
                let (configured, active) = self.ssh.get(&epoch.server)?;
                let target = active.as_ref().unwrap_or(configured).clone();
                let run = self.workers.run();
                return self.background(Box::new(move || {
                    Msg::RemoteResult(epoch, run(&target, &cmd, None))
                }));
            }
            Effect::Manage(job) => return self.manage(model, job),
            Effect::StartWorker(epoch, entry) => {
                let result = self
                    .start(epoch, &entry)
                    .map(|()| self.passwords.has(entry.id))
                    .map_err(|error| format!("{}: {error}", entry.destination()));
                return Some(Msg::WorkerReady(epoch, result));
            }
            Effect::Startup(epoch, pane, channel, command) => {
                let input = Work::Input(channel, format!("{command}\r").into_bytes());
                return self.send(epoch, Box::new(input), Some((pane, command)));
            }
            Effect::Send(epoch, work) => return self.worker_command(epoch, work),
            Effect::ForgetPassword(id) => self.passwords.forget(id),
            Effect::RevokePassword(id) => self.passwords.revoke(id),
            Effect::Quit => tx.quit(),
            Effect::CancelQuit => tx.cancel_quit(),
            Effect::PrepareAgent(request) => {
                return self.background(request.prepare(&self.state_path));
            }
            Effect::Background(job) => return self.background(job),
            Effect::ReadPixels(id, batch) => return batch.start(id, self.handle.clone()),
            Effect::ResolveLink(c) => return super::links::resolve(self, model, c),
            Effect::OpenLink(request, at) => return self.open_link(*request, at, model, tx),
            Effect::Files(epoch, job) => return self.files(model, epoch, job),
            Effect::SaveWorktrees => return opened(model.settings.save_worktrees(&prefs())),
            Effect::SaveComposer => return opened(model.settings.save_composer(&prefs())),
            Effect::SaveQuickTheme => {
                return opened(model.settings.quick_terminal.save(&prefs()));
            }
            Effect::FocusField(key) => tx.focus(key, false),
            Effect::FocusRow(key) => tx.focus(key, true),
            Effect::Copy(text) => tx.copy(text),
            Effect::Primary(id) => primary(id, None, tx),
            Effect::PastePrimary(id, epoch, channel) => primary(id, Some((epoch, channel)), tx),
            #[cfg(target_os = "macos")]
            Effect::Visibility(id) => muxy_ui_next::menu_bar::visibility(id),
            Effect::Reply(incoming, reply) => incoming.reply(reply),
            Effect::Modify(id, change) => return Some(change.save(id, &self.state_path, model)),
            Effect::Preference(id, v) => return Some(model.save_setting(&self.state_path, id, &v)),
            Effect::ReloadTerminal => return reload_terminal(&self.state_path, model),
            Effect::Reload(call) => {
                return Some(Msg::Reloaded(call, super::socket::load(&self.state_path)));
            }
            Effect::RefreshBindings => {
                tx.set_font_smoothing(crate::terminal::smoothing(&model.terminal));
                tx.set_keymap(crate::commands::keymap::active(model));
                #[cfg(target_os = "macos")]
                {
                    tx.set_window_transparent(crate::terminal::transparent(&model.terminal));
                    return self.refresh_menu(model);
                }
            }
            Effect::Raise => self.raise(),
            Effect::Minimize => tx.minimize(),
            Effect::Zoom => tx.toggle_maximized(),
            Effect::ToggleFullScreen => tx.toggle_full_screen(),
            Effect::Openers(settings) => return Some(self.openers(model, *settings)),
            Effect::Launch(path, app) => return self.launch(path, app),
            Effect::OpenLoginItems => {
                let url = "x-apple.systempreferences:com.apple.LoginItems-Settings.extension";
                return opened(tx.open_url(url));
            }
            Effect::Reveal(path) => return opened(tx.reveal_path(path)),
            Effect::Dispatch(msg) => return Some(*msg),
            Effect::Pick(win, picker, directory) => {
                let options = rune::FileDialogOptions {
                    directory,
                    ..Default::default()
                };
                let on_answer =
                    move |d: &mut Desktop, result: rune::FileDialogResult, tx: &mut Tx| {
                        let result = result.map_err(|error| error.to_string());
                        dispatch(d, Msg::Picked(win, picker, result), tx);
                    };
                match picker {
                    Picker::Project | Picker::Folder => tx.open_folder(options, on_answer),
                    Picker::Logo(_) => tx.open_file(options, on_answer),
                }
            }
            Effect::CreateFolder(win, path) => return self.create_folder(win, path),
            Effect::Appearance(previous) => {
                let appearance = &model.settings.appearance;
                return opened(appearance.save_changes(&previous, &prefs()).map(drop));
            }
            Effect::Save(edit) => return Some(self.save(edit, model, tx)),
            Effect::Timer(TimerKey::Diagnostics, _) if !diagnostics::enabled() => {}
            Effect::Timer(key, delay) => self.timer(key, delay, tx),
            Effect::Trace(s) => event(
                "model.state",
                format_args!("project={:?} active={:?}", s.project, s.active),
            ),
            Effect::AnimateLayout => tx.animated(),
            Effect::Activate(win) => win.activate(tx),
            Effect::OpenWindow(id) => {
                crate::view::tab_window::open(model, id, self.handle.clone(), tx);
            }
            #[cfg(not(windows))]
            Effect::Page(..) | Effect::PageCall(..) => {}
            Effect::Desktop(_)
            | Effect::Profile(..)
            | Effect::Rows(..)
            | Effect::Focus(..)
            | Effect::RedrawShared
            | Effect::DismissNotice => {}
        }
        None
    }
}

fn primary(id: PaneId, paste: Option<(Epoch, muxy_protocol::ChannelId)>, tx: &mut Tx) {
    if let Some(channel) = paste {
        let deliver = move |d: &mut Desktop, tx: &mut Tx, text| {
            let live = d.model.pane_runtime.get(&id).and_then(PaneRuntime::live);
            if live == Some(channel) && d.model.active(Win::key(tx.window_key())) == Some(id) {
                super::input::paste(d, &rune::ClipboardContent::new(text), tx);
            }
        };
        tx.read_primary_selection(move |d: &mut Desktop, text, tx| {
            if let Some(text) = text {
                deliver(d, tx, text);
            } else if !rune::is_headless()
                && std::env::var_os("WAYLAND_DISPLAY").is_some()
                && let Some(handle) = d.runner.handle.clone()
            {
                let _ = rune::task::spawn_background("wayland-primary", move || {
                    use muxy_core::process::{Limits, run};
                    let mut cmd = std::process::Command::new("wl-paste");
                    cmd.args(["--primary", "--no-newline", "--type", "text"]);
                    let limits = Limits::new(Duration::from_secs(3), 16 << 20);
                    if let Ok(data) = run(&mut cmd, limits)
                        && data.status.success()
                        && !data.stdout.truncated
                        && let Ok(text) = String::from_utf8(data.stdout.bytes)
                    {
                        handle.update(move |d, tx| deliver(d, tx, text));
                    }
                });
            }
        });
    } else {
        tx.offer_primary_selection(move |d: &Desktop| {
            let pane = d.model.pane_runtime.get(&id);
            pane.and_then(PaneRuntime::selected_text)
                .unwrap_or_default()
        });
    }
}

fn opened(result: Result<(), impl ToString>) -> Option<Msg> {
    result
        .err()
        .map(|error| Msg::EditFailed(super::EditError::Change(error.to_string())))
}

pub(crate) fn dispatch(d: &mut Desktop, msg: Msg, tx: &mut Tx) -> bool {
    d.model.frame_time = tx.clock();
    let mut effects = super::update(&mut d.model, msg);
    effects.reverse();
    let mut redraw = false;
    let mut mounted = None;
    while let Some(effect) = effects.pop() {
        if let Effect::Rows(id, damage) = effect {
            if let Some(pane) = d.model.pane_runtime.get(&id)
                && let (Some(win), Some(grid)) = (pane.window, pane.displayed())
                && let Some(ui) = d.model.windows.get(&win)
            {
                let paint = d.paint.entry((win, id)).or_insert_with(|| {
                    PanePaint::new(grid.size, ui.terminal.get(&d.model, win, id, None))
                });
                let page = (pane.scroll.view.is_some() || pane.exit.is_some())
                    .then(|| (pane.start(grid), pane.height(), pane.scroll.offset));
                let animate = d.model.terminal.options.output_scroll_animation
                    && pane.live().is_some()
                    && !pane.reports_wheel(true)
                    && d.model
                        .state
                        .pane_session(id)
                        .is_some_and(|(owner, session)| {
                            !d.model.servers[&owner].agents.contains(&session)
                        });
                redraw |= !paint.patch(
                    grid,
                    &damage,
                    page,
                    animate.then_some(d.model.frame_time),
                    crate::terminal::Highlights {
                        pictures: pane.images.as_ref().map_or(&[], |i| &i.pictures),
                        links: pane.link.as_ref().map_or(&[], super::links::Hover::spans),
                        selection: pane.selection,
                        find: pane.find.as_deref(),
                    },
                );
                if animate && paint.sliding() {
                    d.runner
                        .timer(TimerKey::Slide(id), Some(Duration::ZERO), tx);
                }
                redraw |= mounted.replace(win).is_some_and(|previous| previous != win);
            }
            continue;
        }
        if let Effect::Focus(win, id) = effect
            && win == Win::key(tx.window_key())
            && d.model.active(win) == Some(id)
        {
            tx.focus(format!("pane-{id}"), false);
        }
        #[cfg(not(windows))]
        if let Effect::PageCall(id, call) = effect {
            super::webview::automation::call(d, id, call);
            continue;
        }
        #[cfg(not(windows))]
        if let Effect::Page(id, action) = effect {
            super::webview::perform(d, id, action, tx);
            redraw = true;
            continue;
        }
        if let Effect::Desktop(f) = effect {
            f(d, tx);
            continue;
        }
        if let Effect::Profile(id, delete) = effect {
            super::preferences::browser::clear(d, tx, id, delete);
            continue;
        }
        if matches!(effect, Effect::DismissNotice) {
            d.model.problems.toasts.dismiss("notice", tx);
            continue;
        }
        #[cfg(target_os = "macos")]
        if matches!(effect, Effect::RefreshBindings) {
            d.pages.refresh_keys(&d.model, &d.runner);
        }
        if matches!(effect, Effect::Quit) {
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            {
                d.pages = super::webview::Pages::default();
            }
            d.paint.clear();
        }
        redraw |= matches!(effect, Effect::RedrawShared);
        if let Some(reply) = d.runner.run(effect, &d.model, tx) {
            effects.extend(super::update(&mut d.model, reply).into_iter().rev());
        }
    }
    if redraw {
        refresh_views(d, tx);
    } else if mounted == Some(Win::Main) && crate::desktop::primary(tx) {
        tx.local_only();
    }
    redraw
}

fn refresh_views(d: &mut Desktop, tx: &mut Tx) {
    let win = Win::key(tx.window_key());
    if matches!(win, Win::Tab(_)) && !d.model.windows.contains_key(&win) {
        tx.focus_window(crate::desktop::MAIN);
        tx.close_window();
    }
    if crate::desktop::primary(tx) {
        tx.set_title(d.model.window_title());
        let selected = d.model.main_tab().map(|t| t.id);
        if let Some(ui) = d.model.windows.get_mut(&Win::Main)
            && std::mem::replace(&mut ui.shown_tab, selected) != selected
            && let Some(id) = selected
        {
            tx.scroll_into_view(format!("tab-cell-{id}"));
        }
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    d.pages.prune(&d.model);
    if !d.model.browser_enabled() {
        d.model.browsers.clear();
    }
    d.paint.retain(|&(win, id), _| {
        d.model.windows.contains_key(&win)
            && d.model
                .pane_runtime
                .get(&id)
                .is_some_and(|p| p.window == Some(win))
    });
}

#[cfg(all(test, feature = "grid-profile"))]
#[path = "perf/mod.rs"]
mod perf;
