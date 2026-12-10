use gpui::Context;
use muxy_app_core::ServerId;
use muxy_app_core::settings::MAX_FORWARDS;
use muxy_client::forward::ForwardStatus;
use muxy_protocol::Feature;
use muxy_ui::tr;

use super::{AppModel, ConnectionState};

pub(crate) fn parse_port(text: &str) -> Result<u16, String> {
    text.trim()
        .parse::<u16>()
        .ok()
        .filter(|port| *port > 0)
        .ok_or_else(|| tr!("Enter a port from 1 to 65535").to_string())
}

impl AppModel {
    pub(crate) fn server_forwards(&self, server: ServerId) -> Vec<ForwardStatus> {
        if server.is_local() {
            return Vec::new();
        }
        self.servers
            .get(server)
            .map(|runtime| runtime.forwards.status())
            .unwrap_or_default()
    }

    pub(crate) fn forwards_unsupported(&self, server: ServerId) -> bool {
        !server.is_local()
            && self.servers.get(server).is_some_and(|runtime| {
                runtime.connection == ConnectionState::Ready
                    && !runtime.features.contains(&Feature::PORT_FORWARDING)
            })
    }

    pub(crate) fn connect_forwarding_servers(&mut self, cx: &mut Context<Self>) {
        let servers: Vec<_> = self
            .settings
            .servers
            .iter()
            .filter(|entry| !entry.forwards.is_empty())
            .map(|entry| entry.id)
            .collect();
        let servers: Vec<_> = servers
            .into_iter()
            .filter(|server| !self.server_needs_password(*server))
            .collect();
        for server in servers {
            self.connect_on_demand(server, cx);
        }
    }

    pub(crate) fn add_server_forward(
        &mut self,
        server: ServerId,
        port: u16,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(entry) = self
            .settings
            .server(server)
            .filter(|_| !server.is_local())
            .cloned()
        else {
            return Err(tr!("This remote server is no longer listed").to_string());
        };
        if self.forwards_unsupported(server) {
            return Err(tr!(
                "Muxy on %@ is too old to forward ports. Update it there.",
                entry.name
            )
            .to_string());
        }
        if entry.forwards.contains(&port) {
            return Err(tr!("Port %lld is already forwarded", i64::from(port)).to_string());
        }
        if entry.forwards.len() >= MAX_FORWARDS {
            return Err(tr!(
                "A server can forward at most %lld ports",
                i64::try_from(MAX_FORWARDS).unwrap_or(i64::MAX)
            )
            .to_string());
        }
        let mut ports = entry.forwards;
        ports.push(port);
        let path = self.path.with_file_name("settings.toml");
        self.settings
            .set_server_forwards(server, ports, &path)
            .map_err(|error| error.to_string())?;
        if let Some(runtime) = self.servers.get(server) {
            runtime.forwards.add(port);
        }
        self.connect_on_demand(server, cx);
        cx.notify();
        Ok(())
    }

    pub(crate) fn remove_server_forward(
        &mut self,
        server: ServerId,
        port: u16,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.settings.server(server) else {
            return;
        };
        let ports: Vec<u16> = entry
            .forwards
            .iter()
            .copied()
            .filter(|forwarded| *forwarded != port)
            .collect();
        let path = self.path.with_file_name("settings.toml");
        if let Err(error) = self.settings.set_server_forwards(server, ports, &path) {
            self.fail(error.to_string(), cx);
            return;
        }
        if let Some(runtime) = self.servers.get(server) {
            runtime.forwards.remove(port);
        }
        cx.notify();
    }

    pub(crate) fn open_server_forward(
        &mut self,
        server: ServerId,
        port: u16,
        cx: &mut Context<Self>,
    ) {
        let local = self
            .server_forwards(server)
            .into_iter()
            .find(|forward| forward.port == port)
            .and_then(|forward| forward.local_port);
        match local {
            Some(local) => self.open_url_in_browser(format!("http://localhost:{local}"), cx),
            None => self.fail(
                tr!(
                    "Port %lld is not forwarded yet. Connect to the server first.",
                    i64::from(port)
                )
                .to_string(),
                cx,
            ),
        }
    }
}
