use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use muxy_app_core::opener::OpenRequest;
use muxy_app_core::settings::{PairingTokens, ProxySettings, ServerEntry};
use muxy_app_core::{PaneId, ServerId, store};
use muxy_client::{ProxyCommand, RemoteEndpoint, SshTarget};
use muxy_core::tr;
use muxy_desktop_core::askpass::Passwords;
use muxy_desktop_core::boot::{Target, Work, Worker, Workers};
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
    workers: Workers,
    passwords: Passwords,
    proxy: Option<ProxyCommand>,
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
        let proxy = settings
            .filter(|s| s.global)
            .and_then(|s| proxy::ssh_command(s).ok());
        Self {
            state_path,
            listener: None,
            workers,
            proxy,
            passwords: Passwords::new(socket),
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
        let mut ssh = if let Some(command) = &entry.ssh_command {
            SshTarget::custom_command(command)?
        } else {
            let mut ssh = SshTarget::new(&entry.ssh)?;
            if let Some(identity) = &entry.identity_file {
                ssh = ssh.with_identity(identity);
            }
            if let Some(proxy) = &self.proxy {
                ssh = ssh.with_proxy(proxy.clone());
            }
            ssh
        };
        if entry.password_login {
            let login = ssh.login()?;
            ssh = ssh.with_askpass(self.passwords.askpass(entry.id, login)?);
        }
        Ok(Target::Ssh(ssh))
    }

    fn timer(&mut self, key: TimerKey, delay: Option<Duration>, tx: &mut Tx) {
        let now = self.clock.now();
        self.timers.set(key, delay.map(|delay| now + delay));
        if crate::desktop::primary(tx) {
            self.timers.arm(now, tx);
        } else if let Some(handle) = &self.handle {
            handle.wake();
        }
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
        let work = match (*work, &self.proxy) {
            (Work::ConnectWithSsh(ssh), Some(proxy)) => {
                Work::ConnectWithSsh(Box::new(ssh.with_proxy(proxy.clone())))
            }
            (work, _) => work,
        };
        if let Err(std::sync::mpsc::SendError((_, work))) = worker.send((epoch.generation, work)) {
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
        if let Then::Moved(moves) = &mut then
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

    fn default_app(&self, model: &S, app: String) -> Msg {
        let mut next = model.settings.clone();
        next.openers.project_target = Some(app.clone());
        match next.save_openers(&self.state_path.with_file_name("settings.toml")) {
            Ok(()) => Msg::DefaultApp(app),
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

    fn run(&mut self, effect: Effect, model: &S, tx: &mut Tx) -> Option<Msg> {
        match effect {
            Effect::StartWorker(epoch, entry) => {
                let result = self
                    .start(epoch, &entry)
                    .map_err(|error| format!("{}: {error}", entry.destination()));
                return Some(Msg::WorkerReady(epoch, result));
            }
            Effect::Startup(epoch, pane, channel, command) => {
                let input = Work::Input(channel, format!("{command}\r").into_bytes());
                return self.send(epoch, Box::new(input), Some((pane, command)));
            }
            Effect::Send(epoch, work) => return self.send(epoch, work, None),
            Effect::ForgetPassword(id) => self.passwords.forget(id),
            Effect::Quit => tx.quit(),
            Effect::CancelQuit => tx.cancel_quit(),
            Effect::ReadIcons(job) => {
                let Some(handle) = self.handle.clone() else {
                    return Some(job());
                };
                return opened(rune::task::spawn_background("project-icons", move || {
                    crate::desktop::post(&handle, job());
                }));
            }
            Effect::ReadPixels(id, batch) => return batch.start(id, self.handle.clone()),
            Effect::ResolveLink(c) => return super::links::resolve(self, model, c),
            Effect::OpenLink(request, at) => return self.open_link(*request, at, model, tx),
            Effect::Files(epoch, job) => return self.files(model, epoch, job),
            Effect::FocusField(key) => tx.focus(key, false),
            Effect::Copy(text) => tx.copy(text),
            Effect::TerminalMenu(id, at, row) => terminal_menu(model, id, at, row, tx),
            Effect::Primary(id) => primary(id, None, tx),
            Effect::PastePrimary(id, epoch, channel) => primary(id, Some((epoch, channel)), tx),
            #[cfg(target_os = "macos")]
            Effect::Visibility(id) => muxy_ui_next::menu_bar::visibility(id),
            Effect::Reply(incoming, reply) => incoming.reply(reply),
            Effect::ReloadTerminal => return reload_terminal(&self.state_path, model),
            Effect::Reload(incoming) => {
                let loaded = super::socket::load(&self.state_path);
                return Some(Msg::Reloaded(incoming, loaded));
            }
            Effect::RefreshBindings => {
                tx.set_font_smoothing(crate::terminal::smoothing(&model.terminal));
                tx.set_keymap(crate::commands::keymap::build(
                    &model.settings,
                    &model.terminal.keybindings,
                ));
                #[cfg(target_os = "macos")]
                return self.refresh_menu(model);
            }
            Effect::Raise => self.raise(),
            Effect::Minimize => tx.minimize(),
            Effect::Zoom => tx.toggle_maximized(),
            Effect::ToggleFullScreen => tx.toggle_full_screen(),
            Effect::DefaultApp(app) => return Some(self.default_app(model, app)),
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
                    Picker::Folder => tx.open_folder(options, on_answer),
                    Picker::Logo(_) => tx.open_file(options, on_answer),
                }
            }
            Effect::CreateFolder(win, path) => return self.create_folder(win, path),
            Effect::Appearance(previous) => {
                return opened(
                    model
                        .settings
                        .appearance
                        .save_changes(&previous, &self.state_path.with_file_name("settings.toml"))
                        .map(drop),
                );
            }
            Effect::Save(edit) => return Some(self.save(edit, model, tx)),
            Effect::Timer(TimerKey::Diagnostics, _) if !diagnostics::enabled() => {}
            Effect::Timer(key, delay) => self.timer(key, delay, tx),
            Effect::Trace(snapshot) => diagnostics::event(
                "model.state",
                format_args!(
                    "project={:?} active={:?}",
                    snapshot.project, snapshot.active
                ),
            ),
            Effect::AnimateLayout => tx.animated(),
            Effect::OpenWindow(id) => {
                if let Some((_, tab, w)) = model.state.tab_window(id) {
                    tx.open_shared_window(crate::view::tab_window::spec(
                        &model.state,
                        tab,
                        w,
                        &model.settings,
                    ));
                }
            }
            Effect::Rows(..) | Effect::Focus(..) | Effect::RedrawShared => {}
        }
        None
    }
}

fn primary(id: PaneId, paste: Option<(Epoch, muxy_protocol::ChannelId)>, tx: &mut Tx) {
    if let Some(channel) = paste {
        let deliver = move |d: &mut Desktop, tx: &mut Tx, text| {
            let live = d.model.pane_runtime.get(&id).and_then(PaneRuntime::live);
            if live == Some(channel) && d.model.active(Win::Main) == Some(id) {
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

pub(crate) fn terminal_menu(
    model: &S,
    id: PaneId,
    [x, y]: [f32; 2],
    row: Option<isize>,
    tx: &mut Tx,
) {
    use super::moves::Moving;
    use muxy_app_core::{ProjectStatus, TabPlace};
    use muxy_core::shortcuts::ShortcutId as Id;
    let win = Win::key(tx.window_key());
    let Some(tab) = model.command_tab(win) else {
        return;
    };
    let Some(owner) = model.state.pane_project(id) else {
        return;
    };
    let split = tab.panes.len() > 1;
    let closable = !tab.pinned || split || tab.detached();
    let items = [
        Id::Copy,
        Id::Paste,
        Id::SelectAll,
        Id::SelectCommandOutput,
        Id::SplitRight,
        Id::SplitDown,
    ]
    .into_iter()
    .chain(split.then_some(Id::ToggleZoomPane))
    .chain(split.then_some(Id::EqualizeSplits))
    .chain(split.then_some(Id::MovePaneToNewTab))
    .chain((!tab.detached() || split).then_some(Id::MovePaneToNewWindow))
    .chain(tab.detached().then_some(Id::MoveTabToMainWindow))
    .chain(closable.then_some(Id::ClosePane))
    .filter_map(|id| crate::commands::all().find(|c| c.id() == id.name()))
    .map(|c| {
        let title = match c.shortcut {
            Some(Id::MoveTabToMainWindow) => tr!("Move to Main Window"),
            Some(Id::MovePaneToNewWindow) => tr!("Move to New Window"),
            Some(Id::MovePaneToNewTab) => tr!("Move to New Tab"),
            _ => c.title(),
        };
        rune::PopupItem::new(c.id(), title)
    });
    let mut menu = rune::PopupMenu::new().items(items);
    let projects = rune::PopupMenu::new().items(
        model
            .state
            .projects()
            .iter()
            .filter(|p| {
                p.id != owner.id
                    && p.server_id == owner.server_id
                    && p.status() == ProjectStatus::Available
            })
            .map(|p| rune::PopupItem::new(p.id.to_string(), &p.name)),
    );
    if !projects.entries().is_empty() {
        menu = menu.submenu(tr!("Move to Project"), projects);
    }
    tx.popup_menu(menu, (x, y), move |d: &mut Desktop, picked, tx| {
        if d.model.active(win) == Some(id)
            && let Some(action) = picked
        {
            tx.focus(format!("pane-{id}"), false);
            if action == Id::SelectCommandOutput.name() {
                let cmd = super::messages::SessionCmd::SelectOutput(id, row);
                dispatch(d, Msg::Session(win, cmd), tx);
            } else if let Ok(p) = action.parse() {
                dispatch(d, Msg::Tab(win, Moving::Pane(id).to(TabPlace::end(p))), tx);
            } else {
                tx.dispatch_action(action);
            }
        }
    });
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
                    PanePaint::new(grid.size, ui.terminal.get(&d.model, id, None))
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
        {
            tx.focus(format!("pane-{id}"), false);
        }
        if matches!(effect, Effect::Quit) {
            d.paint.clear();
        }
        redraw |= matches!(effect, Effect::RedrawShared);
        if let Some(reply) = d.runner.run(effect, &d.model, tx) {
            effects.extend(super::update(&mut d.model, reply).into_iter().rev());
        }
    }
    if redraw {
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
        d.paint.retain(|&(win, id), _| {
            d.model.windows.contains_key(&win)
                && d.model
                    .pane_runtime
                    .get(&id)
                    .is_some_and(|p| p.window == Some(win))
        });
    } else if mounted == Some(Win::Main) && crate::desktop::primary(tx) {
        tx.local_only();
    }
    redraw
}

#[cfg(all(test, feature = "grid-profile"))]
#[path = "perf/mod.rs"]
mod perf;
