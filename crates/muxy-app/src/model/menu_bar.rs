use gpui::Context;
use muxy_app_core::ServerId;
use muxy_ui::l10n::translate;
use muxy_ui::menu_bar::{Action, Labels, State};
use muxy_ui::task::each;
use muxy_ui::tr;

use super::preferences::Change;
use super::{AppModel, Quitting, ServerStatus};

impl AppModel {
    pub(super) fn menu_bar_state(&self) -> State {
        let local = ServerId::local();
        let status = self.status_of(local);
        let app_name = crate::app_name().to_owned();
        let show_connect = matches!(
            status,
            ServerStatus::Disconnected | ServerStatus::Connecting
        );
        State {
            visible: self.appearance.menu_bar_visible,
            show_connect,
            can_connect: self.connect_enabled(local),
            can_restart: self.control_enabled(local) && self.restartable(local),
            can_stop: self.control_enabled(local),
            can_quit: self.quitting == Quitting::Idle,
            can_end_all: self.quitting == Quitting::Idle && self.ready(local),
            labels: Labels {
                server_status: format!("{} · {}", tr!("Local Server"), translate(status.label())),
                app_version: tr!("App %@", env!("CARGO_PKG_VERSION")).to_string(),
                server_version: self
                    .ready(local)
                    .then(|| self.server_version(local))
                    .flatten()
                    .map(|version| tr!("Server %@", version).to_string()),
                connect: tr!("Connect").to_string(),
                restart: tr!("Restart Server").to_string(),
                stop: tr!("Stop Server").to_string(),
                settings: tr!("Settings…").to_string(),
                hide: tr!("Hide Menu Bar Item…").to_string(),
                quit: tr!("Quit %@", &app_name).to_string(),
                end_all_and_quit: tr!("End All Sessions and Quit").to_string(),
                app_name,
            },
        }
    }

    pub(super) fn sync_menu_bar(&mut self) {
        let next = self.menu_bar_state();
        if self.menu_bar_state.as_ref() != Some(&next) {
            self.menu_bar.update(&next);
            self.menu_bar_state = Some(next);
        }
    }

    pub(super) fn follow_menu_bar(
        actions: async_channel::Receiver<Action>,
        cx: &mut Context<Self>,
    ) {
        each(cx, actions, move |model, action, cx| {
            let local = ServerId::local();
            match action {
                Action::ConnectServer => {
                    if model.connect_enabled(local) {
                        model.connect_server(local, cx);
                        cx.notify();
                    }
                }
                Action::RestartServer => {
                    if model.control_enabled(local) && model.restartable(local) {
                        model.stop_server(local, true, cx);
                        cx.notify();
                    }
                }
                Action::StopServer => {
                    if model.control_enabled(local) {
                        model.stop_server(local, false, cx);
                        cx.notify();
                    }
                }
                Action::OpenSettings => {
                    let window = model.window;
                    let weak = cx.weak_entity();
                    cx.activate(true);
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, cx| {
                            window.activate_window();
                            let _ = weak.update(cx, |model, cx| model.open_settings(window, cx));
                        });
                    });
                }
                Action::HideMenuBar => {
                    let window = model.window;
                    let weak = cx.weak_entity();
                    cx.activate(true);
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, cx| {
                            window.activate_window();
                            let _ = weak.update(cx, AppModel::confirm_hide_menu_bar);
                        });
                    });
                }
                Action::Quit => {
                    model.quit(cx);
                    cx.notify();
                }
                Action::EndAllAndQuit => {
                    model.end_all_and_quit(cx);
                    cx.notify();
                }
            }
        })
        .detach();
    }

    fn confirm_hide_menu_bar(&mut self, cx: &mut Context<Self>) {
        if self.quitting != Quitting::Idle {
            return;
        }
        self.ask_once(
            super::dialogs::Question::HideMenuBar,
            self.window,
            async |parent, cx| crate::views::confirm::prompt_hide_menu_bar(parent, cx).await,
            |model, response, cx| match response {
                Ok(true) => {
                    if let Err(error) = model.try_change_preference(Change::MenuBar(false), cx) {
                        model.fail(error, cx);
                    }
                }
                Ok(false) => {}
                Err(error) => model.fail(error, cx),
            },
            cx,
        );
    }

    #[cfg(test)]
    pub(crate) fn install_menu_bar(
        &mut self,
        menu_bar: muxy_ui::menu_bar::MenuBar,
        actions: async_channel::Receiver<Action>,
        cx: &mut Context<Self>,
    ) {
        self.menu_bar.remove();
        self.menu_bar = menu_bar;
        self.menu_bar_state = None;
        Self::follow_menu_bar(actions, cx);
        self.sync_menu_bar();
    }
}
