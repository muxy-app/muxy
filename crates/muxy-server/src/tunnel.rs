use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use muxy_protocol::{
    ErrorCode, MAX_TUNNEL_CHUNK, MAX_TUNNELS, Message, ReplyBody, RequestId, TUNNEL_IDLE_SECONDS,
    TunnelData, TunnelId, TunnelWrite,
};

use crate::ServerError;
use crate::connection::Connection;

const BUFFER_LIMIT: usize = 2 * MAX_TUNNEL_CHUNK;
const REPLY_CHUNK: usize = 256 * 1024;
const PENDING_WRITES: usize = 8;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(250);
const IDLE: Duration = Duration::from_secs(TUNNEL_IDLE_SECONDS);

#[derive(Default)]
pub(crate) struct Tunnels {
    table: Arc<Mutex<Table>>,
    next: AtomicU64,
}

#[derive(Default)]
struct Table {
    open: HashMap<TunnelId, Arc<Tunnel>>,
    opening: usize,
    closed: bool,
}

struct Tunnel {
    socket: TcpStream,
    inbound: Mutex<Inbound>,
    space: Condvar,
    writes: Mutex<Option<SyncSender<Pending>>>,
    output: Arc<Connection>,
}

#[derive(Default)]
struct Inbound {
    buffer: Vec<u8>,
    ended: bool,
    closed: bool,
    waiting: Option<(RequestId, Instant)>,
}

struct Pending {
    request: RequestId,
    bytes: Vec<u8>,
    end: bool,
}

impl Drop for Tunnels {
    fn drop(&mut self) {
        let open = {
            let mut table = lock(&self.table);
            table.closed = true;
            std::mem::take(&mut table.open)
        };
        for tunnel in open.into_values() {
            tunnel.close();
        }
    }
}

impl Tunnels {
    pub(crate) fn open(
        &self,
        port: u16,
        request: RequestId,
        output: Arc<Connection>,
    ) -> Result<(), ServerError> {
        {
            let mut table = lock(&self.table);
            if table.open.len() + table.opening >= MAX_TUNNELS {
                return Err(ServerError::new(
                    ErrorCode::BadRequest,
                    "too many forwarded connections",
                ));
            }
            table.opening += 1;
        }
        let id = TunnelId(self.next.fetch_add(1, Ordering::Relaxed) + 1);
        let table = Arc::clone(&self.table);
        let spawned = std::thread::Builder::new()
            .name("tunnel-open".into())
            .spawn({
                let table = Arc::clone(&table);
                move || {
                    let body = match connect(port) {
                        Ok(socket) => attach(&table, id, socket, &output),
                        Err(error) => {
                            lock(&table).opening -= 1;
                            ReplyBody::Error(refused(port, &error).to_reply())
                        }
                    };
                    output.push_control(Message::Reply { id: request, body });
                }
            });
        if let Err(error) = spawned {
            lock(&table).opening -= 1;
            return Err(ServerError::new(ErrorCode::BadRequest, error.to_string()));
        }
        Ok(())
    }

    pub(crate) fn read(
        &self,
        id: TunnelId,
        request: RequestId,
    ) -> Result<Option<ReplyBody>, ServerError> {
        let tunnel = self.get(id)?;
        let mut inbound = lock(&tunnel.inbound);
        if inbound.waiting.is_some() {
            return Err(ServerError::new(
                ErrorCode::BadRequest,
                "the forwarded connection is already being read",
            ));
        }
        if inbound.closed {
            return Ok(Some(ReplyBody::TunnelData(TunnelData {
                bytes: Vec::new(),
                end: true,
            })));
        }
        if inbound.buffer.is_empty() && !inbound.ended {
            inbound.waiting = Some((request, Instant::now() + IDLE));
            return Ok(None);
        }
        let data = take(&mut inbound);
        tunnel.space.notify_all();
        Ok(Some(ReplyBody::TunnelData(data)))
    }

    pub(crate) fn write(&self, write: TunnelWrite, request: RequestId) -> Result<(), ServerError> {
        let tunnel = self.get(write.tunnel)?;
        let writes = lock(&tunnel.writes);
        let Some(sender) = writes.as_ref() else {
            return Err(unknown());
        };
        sender
            .try_send(Pending {
                request,
                bytes: write.bytes,
                end: write.end,
            })
            .map_err(|error| match error {
                TrySendError::Full(_) => ServerError::new(
                    ErrorCode::BadRequest,
                    "too many writes wait on the forwarded connection",
                ),
                TrySendError::Disconnected(_) => unknown(),
            })
    }

    pub(crate) fn close(&self, id: TunnelId) {
        let tunnel = lock(&self.table).open.remove(&id);
        if let Some(tunnel) = tunnel {
            tunnel.close();
        }
    }

    fn get(&self, id: TunnelId) -> Result<Arc<Tunnel>, ServerError> {
        lock(&self.table).open.get(&id).cloned().ok_or_else(unknown)
    }
}

fn unknown() -> ServerError {
    ServerError::new(ErrorCode::UnknownChannel, "unknown forwarded connection")
}

fn refused(port: u16, error: &io::Error) -> ServerError {
    ServerError::new(
        ErrorCode::BadRequest,
        format!("nothing accepted a connection on port {port} of this computer: {error}"),
    )
}

fn connect(port: u16) -> io::Result<TcpStream> {
    let mut last = None;
    for address in [
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
    ] {
        match TcpStream::connect_timeout(&SocketAddr::new(address, port), CONNECT_TIMEOUT) {
            Ok(socket) => return Ok(socket),
            Err(error) => last = Some(error),
        }
    }
    Err(last.unwrap_or_else(|| io::Error::from(io::ErrorKind::ConnectionRefused)))
}

fn attach(
    table: &Arc<Mutex<Table>>,
    id: TunnelId,
    socket: TcpStream,
    output: &Arc<Connection>,
) -> ReplyBody {
    let started = start(socket, output);
    let mut guard = lock(table);
    guard.opening -= 1;
    match started {
        Ok(tunnel) if !guard.closed => {
            guard.open.insert(id, Arc::clone(&tunnel.0));
            drop(guard);
            match tunnel.spawn_workers() {
                Ok(()) => ReplyBody::TunnelOpened(id),
                Err(error) => {
                    lock(table).open.remove(&id);
                    ReplyBody::Error(
                        ServerError::new(ErrorCode::BadRequest, error.to_string()).to_reply(),
                    )
                }
            }
        }
        Ok(tunnel) => {
            drop(guard);
            tunnel.0.close();
            ReplyBody::Error(unknown().to_reply())
        }
        Err(error) => {
            ReplyBody::Error(ServerError::new(ErrorCode::BadRequest, error.to_string()).to_reply())
        }
    }
}

struct Started(Arc<Tunnel>, TcpStream, mpsc::Receiver<Pending>);

fn start(socket: TcpStream, output: &Arc<Connection>) -> io::Result<Started> {
    socket.set_nodelay(true)?;
    socket.set_read_timeout(Some(POLL))?;
    let reader = socket.try_clone()?;
    let (sender, receiver) = mpsc::sync_channel(PENDING_WRITES);
    let tunnel = Arc::new(Tunnel {
        socket,
        inbound: Mutex::default(),
        space: Condvar::default(),
        writes: Mutex::new(Some(sender)),
        output: Arc::clone(output),
    });
    Ok(Started(tunnel, reader, receiver))
}

impl Started {
    fn spawn_workers(self) -> io::Result<()> {
        let Self(tunnel, reader, receiver) = self;
        let writer = Arc::clone(&tunnel);
        let spawned = std::thread::Builder::new()
            .name("tunnel-read".into())
            .spawn({
                let tunnel = Arc::clone(&tunnel);
                move || tunnel.pump(reader)
            })
            .and_then(|_| {
                std::thread::Builder::new()
                    .name("tunnel-write".into())
                    .spawn(move || writer.drain(&receiver))
            });
        if let Err(error) = spawned {
            tunnel.close();
            return Err(error);
        }
        Ok(())
    }
}

impl Tunnel {
    fn pump(&self, mut socket: TcpStream) {
        let mut chunk = vec![0; 64 * 1024];
        loop {
            {
                let mut inbound = lock(&self.inbound);
                while inbound.buffer.len() >= BUFFER_LIMIT && !inbound.closed {
                    inbound = self
                        .space
                        .wait_timeout(inbound, POLL)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
                if inbound.closed {
                    return;
                }
            }
            match socket.read(&mut chunk) {
                Ok(0) => break,
                Ok(count) => {
                    let mut inbound = lock(&self.inbound);
                    inbound.buffer.extend_from_slice(&chunk[..count]);
                    self.deliver(&mut inbound);
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    let mut inbound = lock(&self.inbound);
                    if inbound
                        .waiting
                        .is_some_and(|(_, deadline)| deadline <= Instant::now())
                        && let Some((request, _)) = inbound.waiting.take()
                    {
                        self.reply(
                            request,
                            TunnelData {
                                bytes: Vec::new(),
                                end: false,
                            },
                        );
                    }
                }
                Err(_) => break,
            }
        }
        let mut inbound = lock(&self.inbound);
        inbound.ended = true;
        self.deliver(&mut inbound);
    }

    fn deliver(&self, inbound: &mut Inbound) {
        if inbound.buffer.is_empty() && !inbound.ended {
            return;
        }
        if let Some((request, _)) = inbound.waiting.take() {
            let data = take(inbound);
            self.reply(request, data);
            self.space.notify_all();
        }
    }

    fn drain(&self, writes: &mpsc::Receiver<Pending>) {
        let mut socket = &self.socket;
        for pending in writes {
            let written = if pending.bytes.is_empty() {
                Ok(())
            } else {
                socket.write_all(&pending.bytes)
            };
            let finished = written.and_then(|()| {
                if pending.end {
                    self.socket.shutdown(Shutdown::Write)
                } else {
                    Ok(())
                }
            });
            match finished {
                Ok(()) => self.output.push_control(Message::Reply {
                    id: pending.request,
                    body: ReplyBody::TunnelWritten,
                }),
                Err(error) => {
                    self.output.push_control(Message::Reply {
                        id: pending.request,
                        body: ReplyBody::Error(
                            ServerError::new(ErrorCode::BadRequest, error.to_string()).to_reply(),
                        ),
                    });
                    self.close();
                    return;
                }
            }
        }
    }

    fn reply(&self, request: RequestId, data: TunnelData) {
        self.output.push_control(Message::Reply {
            id: request,
            body: ReplyBody::TunnelData(data),
        });
    }

    fn close(&self) {
        lock(&self.writes).take();
        let _ = self.socket.shutdown(Shutdown::Both);
        let mut inbound = lock(&self.inbound);
        inbound.closed = true;
        inbound.ended = true;
        inbound.buffer.clear();
        if let Some((request, _)) = inbound.waiting.take() {
            self.reply(
                request,
                TunnelData {
                    bytes: Vec::new(),
                    end: true,
                },
            );
        }
        self.space.notify_all();
    }
}

fn take(inbound: &mut Inbound) -> TunnelData {
    let length = inbound.buffer.len().min(REPLY_CHUNK);
    let bytes: Vec<u8> = inbound.buffer.drain(..length).collect();
    TunnelData {
        end: inbound.ended && inbound.buffer.is_empty(),
        bytes,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
