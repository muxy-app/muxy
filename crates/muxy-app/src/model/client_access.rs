use std::time::{Duration, SystemTime, UNIX_EPOCH};

use muxy_app_core::ServerId;
use muxy_protocol::{
    DeviceId, ListenerStatus, PairingOffer, RemoteAccessSettings, RemoteAccessState,
};
use muxy_ui::runtime::{AnyWindowHandle, ClipboardItem, Context, Task};
use muxy_ui::task::after;

use super::{AppModel, Quitting};
use crate::boot::Work;
use crate::l10n::tr;
use crate::views::clients::Pairing;

#[derive(Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "The running request and the follow-ups it owes"
)]
pub(crate) struct ClientAccess {
    pub(crate) state: Option<RemoteAccessState>,
    pub(crate) pairing: Option<Pairing>,
    page_open: bool,
    page_shown: bool,
    copied: bool,
    pub(crate) busy: bool,
    starting: bool,
    show_code: bool,
    commit_port: bool,
    port_read: bool,
    switch_to: Option<bool>,
    held: Vec<(DeviceChange, u64)>,
    stale: bool,
    cancel: bool,
    copy_link: bool,
    pub(super) restore_off: bool,
    pub(crate) error: Option<String>,
    pub(crate) port_error: Option<String>,
    expiry: Option<Task<()>>,
}

#[derive(Clone, Copy)]
enum DeviceChange {
    Revoke(DeviceId),
    ResetPush(DeviceId),
}

impl ClientAccess {
    pub(super) fn show_page(&mut self) {
        self.page_open = true;
    }

    pub(super) fn hide_page(&mut self) {
        self.page_open = false;
    }

    pub(crate) fn showing_code(&self) -> bool {
        self.starting || self.show_code
    }

    pub(super) fn after_disconnect(&self) -> Self {
        Self {
            page_open: self.page_open,
            restore_off: self.restore_off,
            ..Self::default()
        }
    }
}

impl AppModel {
    pub(crate) fn client_access(&self) -> &ClientAccess {
        &self.client_access
    }

    pub(crate) fn client_access_available(&self) -> bool {
        self.quitting == Quitting::Idle && self.ready(ServerId::local())
    }

    fn clients_page_open(&self) -> bool {
        self.client_access.page_open
            && self.state.settings_tab().is_some()
            && self
                .visible_panes()
                .into_iter()
                .any(|pane| self.state.is_settings_pane(pane))
    }

    pub(crate) fn set_clients_page_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.client_access.page_open != open {
            self.client_access.page_open = open;
            self.sync_clients_page(open, cx);
        }
    }

    fn client_access_shown(&self) -> bool {
        self.clients_page_open() || self.onboarding_pairing_shown()
    }

    pub(crate) fn sync_clients_page(&mut self, opened: bool, cx: &mut Context<Self>) {
        let page = self.clients_page_open();
        let returned = page && !self.client_access.page_shown;
        self.client_access.page_shown = page;
        if !self.client_access_shown() {
            self.withdraw_pairing(cx);
        } else if opened || returned {
            self.read_remote_access(cx);
        }
    }

    pub(crate) fn read_remote_access(&mut self, cx: &mut Context<Self>) {
        if !self.client_access_available() {
            return;
        }
        if self.client_access.busy {
            self.client_access.stale = true;
            return;
        }
        self.client_access.busy = self.send(ServerId::local(), Work::ReadRemoteAccess, cx);
        cx.notify();
    }

    pub(super) fn remote_access_changed(&mut self, cx: &mut Context<Self>) {
        if self.client_access_shown() {
            self.read_remote_access(cx);
        }
    }

    pub(crate) fn set_client_access(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let result = self.write_remote_access(
            |settings| RemoteAccessSettings {
                enabled,
                ..settings
            },
            cx,
        );
        self.finish_access_change(result, cx);
    }

    pub(crate) fn push_notifications_available(&self) -> bool {
        self.client_access_available()
            && self.server_supports(
                ServerId::local(),
                muxy_protocol::Feature::PUSH_NOTIFICATIONS,
            )
    }

    pub(crate) fn set_push_notifications(
        &mut self,
        on: bool,
        window: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.client_access.state.as_ref() else {
            self.switch_push_notifications(on, cx);
            return;
        };
        let affected = state.push_notifications
            && !on
            && state.devices.iter().any(|device| device.push.is_some());
        let enabling = on && !state.push_notifications;
        if !affected && !enabling {
            self.switch_push_notifications(on, cx);
            return;
        }
        let generation = self.servers.local.generation;
        let question = if on {
            super::dialogs::Question::EnablePush
        } else {
            super::dialogs::Question::PausePush
        };
        self.ask_once(
            question,
            window,
            async move |parent, cx| {
                if on {
                    crate::views::confirm::prompt_enable_push(parent, cx).await
                } else {
                    crate::views::confirm::prompt_pause_push(parent, cx).await
                }
            },
            move |model, response, cx| match response {
                Ok(true) if generation == model.servers.local.generation => {
                    model.switch_push_notifications(on, cx);
                }
                Err(error) => model.client_access.error = Some(error),
                Ok(_) => {}
            },
            cx,
        );
    }

    pub(crate) fn switch_push_notifications(&mut self, on: bool, cx: &mut Context<Self>) {
        let result = if !self.push_notifications_available() {
            Err(tr!("Connect to the server before changing client access").to_string())
        } else if self.client_access.busy {
            Err(tr!("Wait for the current client access change to finish").to_string())
        } else if self
            .client_access
            .state
            .as_ref()
            .is_some_and(|state| state.push_notifications != on)
        {
            self.client_access.busy =
                self.send(ServerId::local(), Work::SetPushNotifications(on), cx);
            if self.client_access.busy {
                Ok(())
            } else {
                Err(tr!("Could not send the change to the server").to_string())
            }
        } else {
            Ok(())
        };
        self.finish_access_change(result, cx);
    }

    pub(crate) fn confirm_reset_push(
        &mut self,
        device: DeviceId,
        window: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = self.client_access.state.as_ref().and_then(|state| {
            state
                .devices
                .iter()
                .find(|paired| paired.id == device)
                .map(|paired| paired.name.clone())
        }) else {
            return;
        };
        let generation = self.servers.local.generation;
        self.ask_once(
            super::dialogs::Question::ResetPush(device),
            window,
            async move |parent, cx| {
                crate::views::confirm::prompt_reset_push(parent, &name, cx).await
            },
            move |model, response, cx| match response {
                Ok(true) => model.change_device(DeviceChange::ResetPush(device), generation, cx),
                Err(error) => model.client_access.error = Some(error),
                Ok(_) => {}
            },
            cx,
        );
    }

    fn typed_port(&self, cx: &Context<Self>) -> Result<Option<u16>, String> {
        let Some(input) = self
            .servers_page
            .port_input()
            .filter(|_| self.servers_page.port_edited)
        else {
            return Ok(None);
        };
        let port = input
            .read(cx)
            .text()
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|port| {
                RemoteAccessSettings {
                    enabled: true,
                    port: *port,
                }
                .validate()
                .is_ok()
            })
            .ok_or_else(|| tr!("Use a port from 1024 to 65535").to_string())?;
        Ok(Some(port))
    }

    pub(crate) fn commit_client_port(&mut self, cx: &mut Context<Self>) {
        if !self.servers_page.port_edited {
            return;
        }
        if self.client_access.busy {
            self.client_access.commit_port = true;
            return;
        }
        if !matches!(self.typed_port(cx), Ok(Some(port)) if Some(port) != self.saved_client_port())
        {
            self.save_typed_port(cx);
            return;
        }
        if !self.client_access_available() {
            let error = tr!("Connect to the server before changing client access").to_string();
            self.finish_port_change(Err(error), cx);
            return;
        }
        self.read_remote_access(cx);
        self.client_access.port_read = self.client_access.busy;
        if !self.client_access.busy {
            let error = tr!("Could not send the change to the server").to_string();
            self.finish_port_change(Err(error), cx);
        }
    }

    fn saved_client_port(&self) -> Option<u16> {
        self.client_access
            .state
            .as_ref()
            .map(|state| state.settings.port)
    }

    fn save_typed_port(&mut self, cx: &mut Context<Self>) {
        let saved = self.saved_client_port();
        let result = match self.typed_port(cx) {
            Ok(Some(port)) if Some(port) != saved => {
                self.write_remote_access(|settings| RemoteAccessSettings { port, ..settings }, cx)
            }
            Ok(_) => {
                self.servers_page.port_edited = false;
                Ok(())
            }
            Err(error) => Err(error),
        };
        self.finish_port_change(result, cx);
    }

    pub(crate) fn switch_client_access(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.client_access.busy {
            self.client_access.switch_to = Some(enabled);
            return;
        }
        if !enabled {
            let result = self.write_remote_access(
                |settings| RemoteAccessSettings {
                    enabled: false,
                    ..settings
                },
                cx,
            );
            self.finish_access_change(result, cx);
            return;
        }
        let port = match self.typed_port(cx) {
            Ok(port) => port,
            Err(error) => {
                self.client_access.port_error = Some(error);
                cx.notify();
                return;
            }
        };
        let result = self.write_remote_access(
            |settings| RemoteAccessSettings {
                enabled,
                port: port.unwrap_or(settings.port),
            },
            cx,
        );
        if port.is_some() {
            self.finish_port_change(result, cx);
        } else {
            self.finish_access_change(result, cx);
        }
    }

    pub(crate) fn revert_client_port(&mut self, cx: &mut Context<Self>) {
        self.servers_page.port_edited = false;
        self.client_access.commit_port = false;
        self.client_access.port_error = None;
        self.show_client_port(cx);
        cx.notify();
    }

    fn finish_port_change(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        self.client_access.port_error = result.err();
        cx.notify();
    }

    fn finish_access_change(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        self.client_access.error = result.err();
        cx.notify();
    }

    fn write_remote_access(
        &mut self,
        change: impl FnOnce(RemoteAccessSettings) -> RemoteAccessSettings,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if !self.client_access_available() {
            return Err(tr!("Connect to the server before changing client access").to_string());
        }
        if self.client_access.busy {
            return Err(tr!("Wait for the current client access change to finish").to_string());
        }
        let current = self
            .client_access
            .state
            .as_ref()
            .map(|state| state.settings)
            .ok_or_else(|| tr!("Load client access first").to_string())?;
        let settings = change(current);
        settings
            .validate()
            .map_err(|_| tr!("Use a port from 1024 to 65535").to_string())?;
        if settings != current {
            self.client_access.busy =
                self.send(ServerId::local(), Work::WriteRemoteAccess(settings), cx);
            if !self.client_access.busy {
                return Err(tr!("Could not send the change to the server").to_string());
            }
        }
        Ok(())
    }

    pub(crate) fn show_pairing_code(&mut self, cx: &mut Context<Self>) {
        if !self.client_access_available() || self.client_access.starting {
            return;
        }
        if self.client_access.busy {
            self.client_access.show_code = true;
            cx.notify();
        } else {
            self.client_access.error = None;
            self.client_access.busy = self.send(ServerId::local(), Work::StartPairing, cx);
            self.client_access.starting = self.client_access.busy;
            cx.notify();
        }
    }

    pub(crate) fn copy_pairing_link(&mut self, cx: &mut Context<Self>) {
        self.dismiss_overlay(cx);
        if !self.client_access_available() {
            self.fail(
                tr!("Connect to the local server to copy its pairing link.").to_string(),
                cx,
            );
            return;
        }
        self.client_access.copy_link = true;
        let code_may_be_stale = !self.clients_page_open();
        if code_may_be_stale && !self.client_access.busy {
            self.read_remote_access(cx);
        }
        self.continue_link_copy(cx);
    }

    fn continue_link_copy(&mut self, cx: &mut Context<Self>) {
        if !self.client_access.copy_link || self.client_access.busy {
            return;
        }
        if let Some(pairing) = &self.client_access.pairing {
            cx.write_to_clipboard(ClipboardItem::new_string(pairing.link().to_owned()));
            self.client_access.copy_link = false;
            self.client_access.copied = true;
            self.show_notice(tr!("Pairing link copied").to_string(), cx);
            return;
        }
        let Some(state) = &self.client_access.state else {
            return;
        };
        if state.status == ListenerStatus::Listening {
            self.show_pairing_code(cx);
            return;
        }
        self.client_access.copy_link = false;
        let reason = if state.settings.enabled {
            tr!("This computer isn't listening for clients yet. Try again in a moment.")
        } else {
            tr!("Turn on Allow clients in Settings → Clients to copy a pairing link.")
        };
        self.fail(reason.to_string(), cx);
    }

    pub(crate) fn cancel_pairing(&mut self, cx: &mut Context<Self>) {
        self.client_access.copy_link = false;
        self.client_access.copied = false;
        self.client_access.pairing = None;
        self.client_access.expiry = None;
        if self.client_access.busy {
            self.client_access.cancel = true;
        } else if self.client_access_available() {
            self.client_access.busy = self.send(ServerId::local(), Work::CancelPairing, cx);
        }
        cx.notify();
    }

    pub(super) fn withdraw_pairing(&mut self, cx: &mut Context<Self>) {
        self.client_access.show_code = false;
        let shown = self.client_access.pairing.is_some() && !self.client_access.copied;
        let starting = self.client_access.starting && !self.client_access.copy_link;
        if shown || starting {
            self.cancel_pairing(cx);
        }
    }

    fn change_device(&mut self, change: DeviceChange, generation: u64, cx: &mut Context<Self>) {
        let (device, allowed, work) = match change {
            DeviceChange::Revoke(device) => (
                device,
                self.client_access_available(),
                Work::RevokeDevice(device),
            ),
            DeviceChange::ResetPush(device) => (
                device,
                self.push_notifications_available(),
                Work::ResetPush(device),
            ),
        };
        let paired = self
            .client_access
            .state
            .as_ref()
            .is_some_and(|state| state.devices.iter().any(|paired| paired.id == device));
        if generation != self.servers.local.generation || !allowed || !paired {
            self.report_unsent(change, cx);
            return;
        }
        if self.client_access.busy {
            self.client_access.held.push((change, generation));
        } else {
            self.client_access.busy = self.send(ServerId::local(), work, cx);
        }
    }

    fn report_unsent(&mut self, change: DeviceChange, cx: &mut Context<Self>) {
        let message = match change {
            DeviceChange::Revoke(_) => tr!(
                "The client wasn't revoked because the server disconnected or the client is no longer paired. Check the Clients list and try again."
            ),
            DeviceChange::ResetPush(_) => tr!(
                "Notifications weren't reset because the server disconnected or the client is no longer paired. Check the Clients list and try again."
            ),
        };
        self.fail(message.to_string(), cx);
    }

    pub(super) fn reset_client_access(&mut self, cx: &mut Context<Self>) {
        let held = std::mem::take(&mut self.client_access.held);
        self.client_access = self.client_access.after_disconnect();
        for (change, _) in held {
            self.report_unsent(change, cx);
        }
    }

    pub(crate) fn confirm_revoke(
        &mut self,
        device: DeviceId,
        window: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = self.client_access.state.as_ref().and_then(|state| {
            state
                .devices
                .iter()
                .find(|paired| paired.id == device)
                .map(|paired| paired.name.clone())
        }) else {
            return;
        };
        let generation = self.servers.local.generation;
        self.ask_once(
            super::dialogs::Question::RevokeDevice(device),
            window,
            async move |parent, cx| crate::views::confirm::prompt_revoke(parent, &name, cx).await,
            move |model, response, cx| match response {
                Ok(true) => model.change_device(DeviceChange::Revoke(device), generation, cx),
                Err(error) => model.client_access.error = Some(error),
                Ok(_) => {}
            },
            cx,
        );
    }

    pub(super) fn receive_remote_access(
        &mut self,
        result: Result<RemoteAccessState, muxy_client::ClientError>,
        cx: &mut Context<Self>,
    ) {
        self.client_access.busy = false;
        match result {
            Ok(state) => {
                if state.pairing_expires_at.is_none() {
                    self.client_access.pairing = None;
                    self.client_access.copied = false;
                    self.client_access.expiry = None;
                }
                self.client_access.error = None;
                self.client_access.state = Some(state);
                self.show_client_port(cx);
                if !self.servers_page.port_edited {
                    self.client_access.port_error = None;
                }
            }
            Err(error) => {
                self.client_access.port_read = false;
                self.client_access.error = Some(error.to_string());
            }
        }
        self.finish_client_access_request(cx);
    }

    pub(super) fn receive_pairing(
        &mut self,
        result: Result<PairingOffer, muxy_client::ClientError>,
        cx: &mut Context<Self>,
    ) {
        self.client_access.busy = false;
        self.client_access.starting = false;
        match result {
            Ok(_)
                if self.client_access.cancel
                    || !(self.client_access_shown() || self.client_access.copy_link) =>
            {
                self.client_access.cancel = true;
            }
            Ok(offer) => {
                let lifetime = offer.expires_at.saturating_sub(
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs(),
                );
                self.client_access.expiry = Some(after(
                    cx,
                    Duration::from_secs(lifetime),
                    move |model, cx| {
                        model.client_access.pairing = None;
                        model.client_access.copied = false;
                        model.read_remote_access(cx);
                        cx.notify();
                    },
                ));
                self.client_access.pairing = Some(Pairing::new(&offer));
                self.client_access.copied = false;
                self.client_access.error = None;
            }
            Err(error) => self.client_access.error = Some(error.to_string()),
        }
        self.finish_client_access_request(cx);
    }

    fn finish_client_access_request(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.client_access.cancel) && self.client_access_available() {
            self.client_access.busy = self.send(ServerId::local(), Work::CancelPairing, cx);
        }
        if std::mem::take(&mut self.client_access.stale) {
            self.read_remote_access(cx);
        }
        if !self.client_access.busy
            && let Some(enabled) = self.client_access.switch_to.take()
        {
            self.switch_client_access(enabled, cx);
        }
        if !self.client_access.busy && std::mem::take(&mut self.client_access.port_read) {
            self.save_typed_port(cx);
        }
        if !self.client_access.busy && std::mem::take(&mut self.client_access.commit_port) {
            self.commit_client_port(cx);
        }
        while !self.client_access.busy && !self.client_access.held.is_empty() {
            let (change, generation) = self.client_access.held.remove(0);
            self.change_device(change, generation, cx);
        }
        if !self.client_access.busy && std::mem::take(&mut self.client_access.show_code) {
            let listening = self
                .client_access
                .state
                .as_ref()
                .is_some_and(|state| state.status == ListenerStatus::Listening);
            if listening && self.clients_page_open() {
                self.show_pairing_code(cx);
            }
        }
        if let Some(error) = self
            .client_access
            .error
            .clone()
            .filter(|_| self.client_access.copy_link)
        {
            self.client_access.copy_link = false;
            self.fail(error, cx);
        }
        self.continue_link_copy(cx);
        self.settle_restored_access(cx);
        self.continue_onboarding_pairing(cx);
        cx.notify();
    }

    pub(super) fn settle_restored_access(&mut self, cx: &mut Context<Self>) {
        if !self.client_access.restore_off
            || self.client_access.busy
            || !self.client_access_available()
        {
            return;
        }
        let Some(enabled) = self
            .client_access
            .state
            .as_ref()
            .map(|state| state.settings.enabled)
        else {
            if self.client_access.error.is_none() {
                self.read_remote_access(cx);
            }
            return;
        };
        if !enabled {
            self.client_access.restore_off = false;
        } else if self.client_access.error.is_none() {
            self.set_client_access(false, cx);
        }
    }
}
