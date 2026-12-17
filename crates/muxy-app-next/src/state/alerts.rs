use super::{Effect, Effects, S, messages::change};
use crate::desktop::{Bridge, Desktop};
use muxy_app_core::{PaneId, ServerId};
use muxy_core::capability::{Capability, Feature};
#[cfg(not(windows))]
use muxy_core::tr;
use muxy_desktop_core::boot::Work;
use serde_json::json;
use std::collections::HashSet;

#[cfg(windows)]
#[allow(
    unsafe_code,
    dead_code,
    unreachable_pub,
    reason = "Shared Windows toast activator and registration"
)]
#[path = "../../../muxy-ui/src/notifications/windows.rs"]
pub(crate) mod windows;

#[derive(Debug)]
pub(super) enum Event {
    Opened(String),
    Capability(Capability),
}

#[derive(Default)]
pub(super) struct Alerts {
    bridge: Option<Bridge<Event>>,
    pub(super) shown: HashSet<(ServerId, u64)>,
    pending: Option<(ServerId, u64)>,
    #[cfg(windows)]
    service: Option<windows::Service>,
    #[cfg(not(windows))]
    sender: Option<async_channel::Sender<Event>>,
}

fn identifier(server: ServerId, id: u64) -> String {
    if server.is_local() {
        id.to_string()
    } else {
        format!("{server}:{id}")
    }
}
fn target(id: &str) -> Option<(ServerId, u64)> {
    match id.split_once(':') {
        Some((s, n)) => Some((s.parse().ok()?, n.parse().ok()?)),
        None => Some((ServerId::local(), id.parse().ok()?)),
    }
}
#[cfg(not(windows))]
pub(super) fn permission(sender: &async_channel::Sender<Event>, p: rune_notify::Permission) {
    let cap = if p.is_allowed() || p == rune_notify::Permission::NotDetermined {
        Capability::Supported
    } else if p == rune_notify::Permission::Denied {
        Capability::Unavailable(
            tr!("Notifications are turned off for Muxy in System Settings.").into_owned(),
        )
    } else {
        Capability::Unavailable(Feature::Notifications.unsupported_reason().into_owned())
    };
    let _ = sender.try_send(Event::Capability(cap));
}
impl Alerts {
    pub(super) fn refresh(&self) {
        #[cfg(windows)]
        if let Some(service) = &self.service {
            service.refresh();
        }
        #[cfg(not(windows))]
        if let Some(sender) = self.sender.clone() {
            rune_notify::permission(move |p| permission(&sender, p));
        }
    }
    pub(super) fn show(&self, id: &str, title: &str, body: &str, opens: bool) {
        if self.bridge.is_none() {
            return;
        }
        #[cfg(windows)]
        if let Some(service) = &self.service {
            if opens {
                service.deliver(id, title, body);
            } else {
                service.inform(id, title, body);
            }
        }
        #[cfg(not(windows))]
        {
            let notification = rune_notify::Notification::new(id, title)
                .body(body)
                .sound(true)
                .group("muxy");
            let _ = rune_notify::post(&if opens {
                notification.info("activity", id)
            } else {
                notification
            });
        }
    }
    fn clear(&self, ids: &[String]) {
        if ids.is_empty() || self.bridge.is_none() {
            return;
        }
        #[cfg(windows)]
        if let Some(service) = &self.service {
            service.clear(ids);
        }
        #[cfg(not(windows))]
        rune_notify::remove(&ids.iter().map(String::as_str).collect::<Vec<_>>());
    }
}
impl S {
    pub(crate) fn start_alerts(&mut self, handle: rune::AppHandle<Desktop>) {
        #[cfg(windows)]
        let events = match windows::Service::start() {
            Ok((service, events)) => {
                self.capabilities
                    .set(Feature::Notifications, service.capability());
                self.alerts.service = Some(service);
                events
            }
            Err(cap) => {
                self.capabilities.set(Feature::Notifications, cap);
                return;
            }
        };
        #[cfg(not(windows))]
        let events = {
            let channel = muxy_core::release::Channel::current();
            let identity =
                rune_notify::Identity::new(channel.bundle_identifier(), channel.app_name());
            if let Err(e) = rune_notify::register(&identity) {
                self.capabilities
                    .set(Feature::Notifications, Capability::Unavailable(e));
                return;
            }
            let (sender, events) = async_channel::unbounded();
            self.alerts.sender = Some(sender.clone());
            let clicks = sender.clone();
            rune_notify::on_click(move |c| {
                if c.get("activity") == Some(c.id.as_str()) {
                    let _ = clicks.try_send(Event::Opened(c.id));
                }
            });
            let updates = sender.clone();
            rune_notify::on_permission_change(move |p| permission(&updates, p));
            self.alerts.refresh();
            events
        };
        self.alerts.bridge = Some(Bridge::start(events, handle, |event| {
            change(move |s, out| s.alert_event(event, out))
        }));
    }
    pub(super) fn alert_event(&mut self, event: Event, out: &mut Effects) {
        match event {
            Event::Opened(id) => self.alerts.pending = target(&id),
            Event::Capability(c) => self.capabilities.set(Feature::Notifications, c),
        }
        out.push(Effect::RedrawShared);
    }
    pub(super) fn sync_alerts(&mut self, out: &mut Effects) {
        let session = |server, id| {
            self.servers
                .get(&server)?
                .activity
                .snapshot
                .events
                .iter()
                .find(|e| e.id == id && !e.read)
                .map(|e| e.session)
        };
        let mut removed = Vec::new();
        self.alerts.shown.retain(|&(server, id)| {
            if session(server, id)
                .is_some_and(|session| self.state.session_panes(server, session).next().is_some())
            {
                return true;
            }
            removed.push(identifier(server, id));
            false
        });
        self.alerts.clear(&removed);
        if let Some((server, id)) = self.alerts.pending
            && self.servers.get(&server).is_some_and(|r| {
                r.ready() && r.activity.loaded && !r.catalog.pending && r.catalog.restore.is_none()
            })
        {
            self.alerts.pending = None;
            if let Some(session) = session(server, id) {
                let pane = self.state.session_panes(server, session).next();
                let Some(pane) = pane else { return };
                self.acknowledge_activity(pane, out);
                self.reveal_session(server, session, out);
            }
        }
    }

    pub(super) fn notify_activity(
        &mut self,
        server: ServerId,
        ids: &[u64],
        claimed: bool,
        out: &mut Effects,
    ) {
        let mut claims = Vec::new();
        for event in self.servers[&server]
            .activity
            .snapshot
            .events
            .iter()
            .filter(|e| ids.contains(&e.id))
        {
            let Some(pane) = self.state.session_panes(server, event.session).next() else {
                continue;
            };
            if self
                .windows
                .values()
                .filter_map(super::window::WindowUi::focused_pane)
                .any(|p| self.state.pane_session(p) == Some((server, event.session)))
            {
                continue;
            }
            let project = self
                .state
                .project(event.project)
                .map_or("Muxy", |p| p.name.as_str());
            let mut title = format!("{} · {project}", event.provider.name());
            if !claimed {
                self.posted(
                    Some(pane),
                    event.provider.name(),
                    &title,
                    event.kind.description(),
                    out,
                );
                claims.push(event.id);
            } else if self.capabilities.supports(Feature::Notifications)
                && self.alerts.shown.insert((server, event.id))
            {
                if !server.is_local()
                    && let Some(entry) = self.settings.server(server)
                {
                    title.push_str(" · ");
                    title.push_str(&entry.name);
                }
                self.alerts.show(
                    &identifier(server, event.id),
                    &title,
                    event.kind.description(),
                    true,
                );
            }
        }
        if !claims.is_empty() && self.capabilities.supports(Feature::Notifications) {
            out.push(
                self.servers[&server]
                    .epoch(server)
                    .send(Work::ClaimActivity(claims)),
            );
        }
    }

    pub(super) fn posted(
        &self,
        pane: Option<PaneId>,
        source: &str,
        title: &str,
        body: &str,
        out: &mut Effects,
    ) {
        let project = pane
            .and_then(|id| self.state.pane_project(id))
            .or_else(|| self.state.current_project());
        let payload = json!({"source":source,"title":title,"body":body,
            "paneID":pane.map(|p|p.to_string()).unwrap_or_default(),
            "tabID":pane.and_then(|p|self.state.pane_tab(p)).map(|t|t.to_string()).unwrap_or_default(),
            "projectID":project.map(|p|p.parent_id.unwrap_or(p.id).to_string()).unwrap_or_default(),
            "worktreeID":project.map(|p|p.id.to_string()).unwrap_or_default(),
            "worktreePath":project.map(|p|p.directory.display().to_string()).unwrap_or_default()});
        for ext in self
            .extensions
            .active()
            .filter(|e| e.allows_event("notification.posted"))
        {
            let _ = self.emit(&ext.name, "notification.posted", &payload, out);
        }
    }
}
