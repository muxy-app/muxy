use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use muxy_protocol::TunnelId;

use crate::{Client, ClientError};

const UPLINK_CHUNK: usize = 256 * 1024;
const PORT_ATTEMPTS: usize = 16;
const PROBE_TIMEOUT: Duration = Duration::from_millis(100);

type Changed = Arc<dyn Fn() + Send + Sync>;
type Slot = Arc<Mutex<Option<Client>>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ForwardStatus {
    pub port: u16,
    pub local_port: Option<u16>,
    pub error: Option<String>,
    pub connections: usize,
}

pub struct Forwards {
    client: Slot,
    changed: Changed,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    entries: Vec<Entry>,
    active: bool,
}

struct Entry {
    port: u16,
    listener: Option<Listener>,
    failure: Option<String>,
    shared: Arc<EntryState>,
}

#[derive(Default)]
struct EntryState {
    error: Mutex<Option<String>>,
    connections: AtomicUsize,
    accepted: Mutex<Accepted>,
}

#[derive(Default)]
struct Accepted {
    removed: bool,
    last: u64,
    open: HashMap<u64, Open>,
}

struct Open {
    socket: TcpStream,
    client: Client,
    tunnel: Option<TunnelId>,
}

impl EntryState {
    fn admit(&self, local: &TcpStream, client: &Client) -> Option<u64> {
        let socket = local.try_clone().ok()?;
        let mut accepted = lock(&self.accepted);
        if accepted.removed {
            return None;
        }
        accepted.last += 1;
        let id = accepted.last;
        let open = Open {
            socket,
            client: client.clone(),
            tunnel: None,
        };
        accepted.open.insert(id, open);
        Some(id)
    }

    fn opened(&self, id: u64, tunnel: TunnelId) -> bool {
        lock(&self.accepted)
            .open
            .get_mut(&id)
            .map(|open| open.tunnel = Some(tunnel))
            .is_some()
    }

    fn leave(&self, id: u64) {
        lock(&self.accepted).open.remove(&id);
    }

    fn cut(&self) {
        let open = {
            let mut accepted = lock(&self.accepted);
            accepted.removed = true;
            std::mem::take(&mut accepted.open)
        };
        let mut tunnels = Vec::new();
        for connection in open.into_values() {
            let _ = connection.socket.shutdown(Shutdown::Both);
            if let Some(tunnel) = connection.tunnel {
                tunnels.push((connection.client, tunnel));
            }
        }
        if !tunnels.is_empty() {
            let _ = thread::Builder::new()
                .name("muxy-forward-close".into())
                .spawn(move || {
                    for (client, tunnel) in tunnels {
                        let _ = client.close_tunnel(tunnel);
                    }
                });
        }
    }
}

struct Listener {
    local: u16,
    addresses: Vec<SocketAddr>,
    stop: Arc<AtomicBool>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        for address in &self.addresses {
            let _ = TcpStream::connect(address);
        }
    }
}

impl Forwards {
    pub fn new(changed: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            client: Arc::default(),
            changed: Arc::new(changed),
            state: Mutex::default(),
        }
    }

    pub fn set_ports(&self, ports: &[u16]) {
        let mut state = lock(&self.state);
        let before = state.entries.len();
        remove_entries(&mut state, |port| !ports.contains(&port));
        let mut changed = state.entries.len() != before;
        for &port in ports {
            changed |= self.insert(&mut state, port);
        }
        drop(state);
        if changed {
            (self.changed)();
        }
    }

    pub fn add(&self, port: u16) -> Option<u16> {
        let mut state = lock(&self.state);
        self.insert(&mut state, port);
        let local = state
            .entries
            .iter()
            .find(|entry| entry.port == port)
            .and_then(|entry| entry.listener.as_ref().map(|listener| listener.local));
        drop(state);
        (self.changed)();
        local
    }

    pub fn remove(&self, port: u16) {
        remove_entries(&mut lock(&self.state), |removed| removed == port);
        (self.changed)();
    }

    pub fn attach(&self, client: Client) {
        *lock(&self.client) = Some(client);
        let mut state = lock(&self.state);
        state.active = true;
        for entry in &mut state.entries {
            *lock(&entry.shared.error) = None;
            self.bind(entry);
        }
        drop(state);
        (self.changed)();
    }

    pub fn detach(&self) {
        lock(&self.client).take();
        (self.changed)();
    }

    pub fn release(&self) {
        lock(&self.client).take();
        let mut state = lock(&self.state);
        state.active = false;
        for entry in &mut state.entries {
            entry.listener = None;
        }
        drop(state);
        (self.changed)();
    }

    pub fn status(&self) -> Vec<ForwardStatus> {
        lock(&self.state)
            .entries
            .iter()
            .map(|entry| ForwardStatus {
                port: entry.port,
                local_port: entry.listener.as_ref().map(|listener| listener.local),
                error: entry
                    .failure
                    .clone()
                    .or_else(|| lock(&entry.shared.error).clone()),
                connections: entry.shared.connections.load(Ordering::Relaxed),
            })
            .collect()
    }

    fn insert(&self, state: &mut State, port: u16) -> bool {
        if state.entries.iter().any(|entry| entry.port == port) {
            return false;
        }
        let mut entry = Entry {
            port,
            listener: None,
            failure: None,
            shared: Arc::default(),
        };
        if state.active {
            self.bind(&mut entry);
        }
        state.entries.push(entry);
        true
    }

    fn bind(&self, entry: &mut Entry) {
        if entry.listener.is_some() {
            return;
        }
        match listen(entry.port).and_then(|sockets| self.serve(entry, sockets)) {
            Ok(listener) => {
                entry.failure = None;
                entry.listener = Some(listener);
            }
            Err(error) => entry.failure = Some(error.to_string()),
        }
    }

    fn serve(&self, entry: &Entry, sockets: Vec<TcpListener>) -> io::Result<Listener> {
        let addresses = sockets
            .iter()
            .map(TcpListener::local_addr)
            .collect::<io::Result<Vec<_>>>()?;
        let listener = Listener {
            local: addresses.first().map_or(0, SocketAddr::port),
            addresses,
            stop: Arc::default(),
        };
        for socket in sockets {
            let accepting = Accepting {
                remote: entry.port,
                client: Arc::clone(&self.client),
                stop: Arc::clone(&listener.stop),
                shared: Arc::clone(&entry.shared),
                changed: Arc::clone(&self.changed),
            };
            thread::Builder::new()
                .name("muxy-forward".into())
                .spawn(move || accepting.run(&socket))?;
        }
        Ok(listener)
    }
}

impl std::fmt::Debug for Forwards {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Forwards")
            .field("status", &self.status())
            .finish_non_exhaustive()
    }
}

impl Drop for Forwards {
    fn drop(&mut self) {
        self.release();
    }
}

fn remove_entries(state: &mut State, removed: impl Fn(u16) -> bool) {
    state.entries.retain(|entry| {
        let keep = !removed(entry.port);
        if !keep {
            entry.shared.cut();
        }
        keep
    });
}

fn listen(port: u16) -> io::Result<Vec<TcpListener>> {
    let mut listening = if answers_on_loopback(port) {
        Err(io::ErrorKind::AddrInUse.into())
    } else {
        listen_on_loopbacks(port)
    };
    for _ in 0..PORT_ATTEMPTS {
        if listening.is_ok() {
            break;
        }
        listening = listen_on_loopbacks(0);
    }
    listening
}

fn answers_on_loopback(port: u16) -> bool {
    [
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
    ]
    .into_iter()
    .any(|address| {
        TcpStream::connect_timeout(&SocketAddr::new(address, port), PROBE_TIMEOUT).is_ok()
    })
}

fn listen_on_loopbacks(port: u16) -> io::Result<Vec<TcpListener>> {
    let ipv4 = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))?;
    let port = ipv4.local_addr()?.port();
    match TcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, port))) {
        Ok(ipv6) => Ok(vec![ipv4, ipv6]),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
            ) =>
        {
            Err(error)
        }
        Err(_) => Ok(vec![ipv4]),
    }
}

struct Accepting {
    remote: u16,
    client: Slot,
    stop: Arc<AtomicBool>,
    shared: Arc<EntryState>,
    changed: Changed,
}

impl Accepting {
    fn run(self, listener: &TcpListener) {
        for incoming in listener.incoming() {
            if self.stop.load(Ordering::Acquire) {
                return;
            }
            let Ok(local) = incoming else { continue };
            let client = lock(&self.client).clone().filter(Client::is_connected);
            let Some(client) = client else { continue };
            let Some(id) = self.shared.admit(&local, &client) else {
                continue;
            };
            let connection = Connection {
                id,
                remote: self.remote,
                client,
                shared: Arc::clone(&self.shared),
                changed: Arc::clone(&self.changed),
            };
            let spawned = thread::Builder::new()
                .name("muxy-forward-connection".into())
                .spawn(move || connection.run(&local));
            if spawned.is_err() {
                self.shared.leave(id);
            }
        }
    }
}

struct Connection {
    id: u64,
    remote: u16,
    client: Client,
    shared: Arc<EntryState>,
    changed: Changed,
}

impl Connection {
    fn run(&self, local: &TcpStream) {
        self.forward(local);
        self.shared.leave(self.id);
    }

    fn forward(&self, local: &TcpStream) {
        let _ = local.set_nodelay(true);
        let tunnel = match self.client.open_tunnel(self.remote) {
            Ok(tunnel) => {
                self.report(None);
                tunnel
            }
            Err(error) => {
                self.report(Some(describe(&error)));
                return;
            }
        };
        if !self.shared.opened(self.id, tunnel) {
            let _ = self.client.close_tunnel(tunnel);
            return;
        }
        self.shared.connections.fetch_add(1, Ordering::Relaxed);
        (self.changed)();
        let uplink = local.try_clone().and_then(|source| {
            let client = self.client.clone();
            thread::Builder::new()
                .name("muxy-forward-uplink".into())
                .spawn(move || uplink(&client, tunnel, source))
        });
        if let Ok(uplink) = uplink {
            if !self.downlink(tunnel, local) {
                let _ = local.shutdown(Shutdown::Both);
                let _ = self.client.close_tunnel(tunnel);
            }
            let _ = uplink.join();
        }
        let _ = local.shutdown(Shutdown::Both);
        let _ = self.client.close_tunnel(tunnel);
        self.shared.connections.fetch_sub(1, Ordering::Relaxed);
        (self.changed)();
    }

    fn downlink(&self, tunnel: TunnelId, local: &TcpStream) -> bool {
        let mut local = local;
        loop {
            let Ok(data) = self.client.read_tunnel(tunnel) else {
                return false;
            };
            if !data.bytes.is_empty() && local.write_all(&data.bytes).is_err() {
                return false;
            }
            if data.end {
                let _ = local.shutdown(Shutdown::Write);
                return true;
            }
        }
    }

    fn report(&self, error: Option<String>) {
        let mut current = lock(&self.shared.error);
        if *current != error {
            *current = error;
            drop(current);
            (self.changed)();
        }
    }
}

fn uplink(client: &Client, tunnel: TunnelId, mut source: TcpStream) {
    let mut buffer = vec![0; UPLINK_CHUNK];
    loop {
        match source.read(&mut buffer) {
            Ok(0) => {
                let _ = client.write_tunnel(tunnel, Vec::new(), true);
                return;
            }
            Ok(count) => match client.write_tunnel(tunnel, buffer[..count].to_vec(), false) {
                Ok(()) => {}
                Err(ClientError::Server(_)) => {
                    let _ = io::copy(&mut source, &mut io::sink());
                    return;
                }
                Err(_) => {
                    let _ = source.shutdown(Shutdown::Both);
                    return;
                }
            },
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => {
                let _ = client.close_tunnel(tunnel);
                let _ = source.shutdown(Shutdown::Both);
                return;
            }
        }
    }
}

fn describe(error: &ClientError) -> String {
    match error {
        ClientError::Server(reply) => reply.message.clone(),
        other => other.to_string(),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
