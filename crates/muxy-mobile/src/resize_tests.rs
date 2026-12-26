use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use muxy_client::Client;
use muxy_protocol::transport::{LocalStream, socket_pair};
use muxy_protocol::wire::{Decoder, Encoder};
use muxy_protocol::{
    AttachSnapshot, CONTROL, ChannelId, Cursor, CursorShape, Graphics, Message, Modes, ReplyBody,
    RequestBody, ScreenFrame, ServerInfo, ServerPath, Size,
};

use crate::{Connection, ConnectionEvent, ConnectionListener, ResizeMode};

const PHONE: Size = Size { cols: 4, rows: 2 };
const DESKTOP: Size = Size { cols: 20, rows: 4 };
const FIRST_CHANNEL: ChannelId = ChannelId(1);
const WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, Eq, PartialEq)]
enum Sent {
    Attach(Size),
    AttachWithoutResize,
    Resize(Size),
    Input,
}

struct Listener(Sender<ConnectionEvent>);

impl ConnectionListener for Listener {
    fn on_event(&self, event: ConnectionEvent) {
        let _ = self.0.send(event);
    }
}

struct Server {
    encoder: Arc<Mutex<Encoder<LocalStream>>>,
    sent: Receiver<Sent>,
    events: Receiver<ConnectionEvent>,
}

impl Server {
    fn start() -> (Self, Arc<Connection>) {
        let (client, server) = socket_pair().expect("socket pair");
        let mut decoder = Decoder::new(server.try_clone().expect("clone"));
        let encoder = Arc::new(Mutex::new(Encoder::new(server)));
        let replies = Arc::clone(&encoder);
        let (record, sent) = mpsc::channel();
        thread::spawn(move || {
            decoder.next().expect("hello");
            send(
                &replies,
                CONTROL,
                &Message::HelloReply {
                    versions: muxy_protocol::SUPPORTED.to_vec(),
                    server: ServerInfo::current(),
                    features: Vec::new(),
                },
            );
            let mut channels = 0;
            while let Ok((_, message)) = decoder.next() {
                let (id, body) = match message {
                    Message::Request { id, body } => (id, body),
                    Message::Input(_) => {
                        let _ = record.send(Sent::Input);
                        continue;
                    }
                    _ => continue,
                };
                let body = match body {
                    RequestBody::DeferImages => ReplyBody::ImagesDeferred,
                    RequestBody::WatchSessionMetadata => ReplyBody::SessionMetadataWatched,
                    RequestBody::Attach { size, .. } => {
                        let _ = record.send(Sent::Attach(size));
                        channels += 1;
                        attached(ChannelId(channels), size)
                    }
                    RequestBody::AttachWithoutResize(_) => {
                        let _ = record.send(Sent::AttachWithoutResize);
                        channels += 1;
                        attached(ChannelId(channels), DESKTOP)
                    }
                    RequestBody::Resize { size, .. } => {
                        let _ = record.send(Sent::Resize(size));
                        ReplyBody::Resized
                    }
                    _ => continue,
                };
                send(&replies, CONTROL, &Message::Reply { id, body });
            }
        });
        let client = Client::from_stream(Box::new(client)).expect("connect");
        let (listener, events) = mpsc::channel();
        let connection =
            Connection::start(client, Arc::new(Listener(listener)), false).expect("connection");
        let server = Self {
            encoder,
            sent,
            events,
        };
        (server, connection)
    }

    fn desktop_resizes(&self, seq: u64) {
        send(
            &self.encoder,
            FIRST_CHANNEL,
            &Message::Frame(ScreenFrame {
                size: DESKTOP,
                graphics: None,
                seq,
                reset: true,
                rows: Vec::new(),
                cursor: cursor(),
                modes: Modes::default(),
            }),
        );
        while !matches!(
            self.events.recv_timeout(WAIT).expect("screen change"),
            ConnectionEvent::ScreenChanged { .. }
        ) {}
    }

    fn sent(&self) -> Sent {
        self.sent.recv_timeout(WAIT).expect("request")
    }
}

fn send(encoder: &Mutex<Encoder<LocalStream>>, channel: ChannelId, message: &Message) {
    let _ = encoder
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .send(channel, message);
}

fn attached(channel: ChannelId, size: Size) -> ReplyBody {
    ReplyBody::Attached {
        snapshot: Box::new(AttachSnapshot {
            links: None,
            graphics: Graphics::default(),
            prompts: Vec::new(),
            channel,
            size,
            rows: Vec::new(),
            cursor: cursor(),
            modes: Modes::default(),
            title: String::new(),
            directory: ServerPath(b"/tmp".to_vec()),
            history: Vec::new(),
            history_cursor: None,
            history_total: 0,
            history_graphics: None,
        }),
        process: None,
    }
}

fn cursor() -> Cursor {
    Cursor {
        shape: CursorShape::Block,
        row: 0,
        col: 0,
        visible: true,
    }
}

#[test]
fn automatic_resizing_takes_the_phones_size_back_when_typing() {
    let (server, connection) = Server::start();
    let terminal = connection
        .attach(7, PHONE.cols, PHONE.rows)
        .expect("attach");
    assert_eq!(server.sent(), Sent::Attach(PHONE));
    server.desktop_resizes(1);
    terminal.send_input(b"a".to_vec()).expect("input");
    assert_eq!(server.sent(), Sent::Resize(PHONE));
    assert_eq!(server.sent(), Sent::Input);
}

#[test]
fn manual_resizing_changes_the_size_only_when_asked() {
    let (server, connection) = Server::start();
    connection.set_resize_mode(ResizeMode::Manual);
    let terminal = connection
        .attach(7, PHONE.cols, PHONE.rows)
        .expect("attach");
    assert_eq!(server.sent(), Sent::AttachWithoutResize);
    terminal.resize(PHONE.cols, PHONE.rows).expect("resize");
    assert_eq!(server.sent(), Sent::Resize(PHONE));
    server.desktop_resizes(1);
    terminal.send_input(b"a".to_vec()).expect("input");
    assert_eq!(server.sent(), Sent::Input);
}

#[test]
fn a_phone_that_never_resizes_leaves_the_desktop_size_alone() {
    let (server, connection) = Server::start();
    let terminal = connection
        .attach(7, PHONE.cols, PHONE.rows)
        .expect("attach");
    assert_eq!(server.sent(), Sent::Attach(PHONE));
    connection.set_resize_mode(ResizeMode::Never);
    server.desktop_resizes(1);
    terminal.resize(PHONE.cols, PHONE.rows).expect("resize");
    terminal.send_input(b"a".to_vec()).expect("input");
    assert_eq!(server.sent(), Sent::Input);
    assert_eq!(terminal.screen().columns, DESKTOP.cols);
    connection
        .attach(8, PHONE.cols, PHONE.rows)
        .expect("attach");
    assert_eq!(server.sent(), Sent::AttachWithoutResize);
}
