use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use muxy_protocol::{ErrorCode, ReplyBody};

use super::*;

const WAIT: Duration = Duration::from_secs(5);

fn hung_up(stream: &mut TcpStream) -> bool {
    let mut buffer = [0; 1];
    match stream.read(&mut buffer) {
        Ok(count) => count == 0,
        Err(error) => matches!(
            error.kind(),
            io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
        ),
    }
}

fn reply_to(connection: &Connection, request: RequestId) -> ReplyBody {
    let deadline = Instant::now() + WAIT;
    let mut stashed = Vec::new();
    loop {
        for message in connection.take_control() {
            match message {
                Message::Reply { id, body } if id == request => return body,
                other => stashed.push(other),
            }
        }
        assert!(Instant::now() < deadline, "no reply to request {request:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn open(
    tunnels: &Tunnels,
    connection: &Arc<Connection>,
    port: u16,
    request: u32,
) -> Result<TunnelId, ErrorCode> {
    tunnels
        .open(port, RequestId(request), Arc::clone(connection))
        .map_err(|error| error.code())?;
    match reply_to(connection, RequestId(request)) {
        ReplyBody::TunnelOpened(id) => Ok(id),
        ReplyBody::Error(error) => Err(error.code),
        other => panic!("unexpected reply {other:?}"),
    }
}

fn service() -> (TcpListener, u16) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

fn read_all(
    tunnels: &Tunnels,
    connection: &Connection,
    tunnel: TunnelId,
    request: u32,
) -> TunnelData {
    match tunnels.read(tunnel, RequestId(request)).unwrap() {
        Some(ReplyBody::TunnelData(data)) => data,
        None => match reply_to(connection, RequestId(request)) {
            ReplyBody::TunnelData(data) => data,
            other => panic!("unexpected reply {other:?}"),
        },
        Some(other) => panic!("unexpected reply {other:?}"),
    }
}

#[test]
fn bytes_travel_both_ways_and_the_end_is_reported() {
    let (listener, port) = service();
    let connection = Arc::new(Connection::new(Arc::default()));
    let tunnels = Tunnels::default();
    let tunnel = open(&tunnels, &connection, port, 1).unwrap();
    let (mut served, _) = listener.accept().unwrap();

    tunnels
        .write(
            TunnelWrite {
                tunnel,
                bytes: b"ping".to_vec(),
                end: false,
            },
            RequestId(2),
        )
        .unwrap();
    assert_eq!(
        reply_to(&connection, RequestId(2)),
        ReplyBody::TunnelWritten
    );
    let mut received = [0; 4];
    served.read_exact(&mut received).unwrap();
    assert_eq!(&received, b"ping");

    served.write_all(b"pong").unwrap();
    let data = read_all(&tunnels, &connection, tunnel, 3);
    assert_eq!(data.bytes, b"pong");
    assert!(!data.end);

    drop(served);
    let mut ended = read_all(&tunnels, &connection, tunnel, 4);
    while !ended.end {
        ended = read_all(&tunnels, &connection, tunnel, 5);
    }
    assert_eq!(ended.bytes, [] as [u8; 0]);
}

#[test]
fn a_read_waits_for_data_instead_of_answering_empty() {
    let (listener, port) = service();
    let connection = Arc::new(Connection::new(Arc::default()));
    let tunnels = Tunnels::default();
    let tunnel = open(&tunnels, &connection, port, 1).unwrap();
    let (mut served, _) = listener.accept().unwrap();

    assert!(tunnels.read(tunnel, RequestId(2)).unwrap().is_none());
    assert_eq!(
        tunnels.read(tunnel, RequestId(3)).unwrap_err().code(),
        ErrorCode::BadRequest
    );
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(connection.take_control(), [] as [Message; 0]);
    served.write_all(b"late").unwrap();
    match reply_to(&connection, RequestId(2)) {
        ReplyBody::TunnelData(data) => assert_eq!(data.bytes, b"late"),
        other => panic!("unexpected reply {other:?}"),
    }
}

#[test]
fn ending_the_write_side_reaches_the_service_while_reads_continue() {
    let (listener, port) = service();
    let connection = Arc::new(Connection::new(Arc::default()));
    let tunnels = Tunnels::default();
    let tunnel = open(&tunnels, &connection, port, 1).unwrap();
    let (mut served, _) = listener.accept().unwrap();

    tunnels
        .write(
            TunnelWrite {
                tunnel,
                bytes: b"request".to_vec(),
                end: true,
            },
            RequestId(2),
        )
        .unwrap();
    assert_eq!(
        reply_to(&connection, RequestId(2)),
        ReplyBody::TunnelWritten
    );
    let mut received = String::new();
    served.read_to_string(&mut received).unwrap();
    assert_eq!(received, "request");
    served.write_all(b"response").unwrap();
    assert_eq!(
        read_all(&tunnels, &connection, tunnel, 3).bytes,
        b"response"
    );
}

#[test]
fn closing_a_tunnel_ends_a_pending_read_and_hangs_up_on_the_service() {
    let (listener, port) = service();
    let connection = Arc::new(Connection::new(Arc::default()));
    let tunnels = Tunnels::default();
    let tunnel = open(&tunnels, &connection, port, 1).unwrap();
    let (mut served, _) = listener.accept().unwrap();

    assert!(tunnels.read(tunnel, RequestId(2)).unwrap().is_none());
    tunnels.close(tunnel);
    match reply_to(&connection, RequestId(2)) {
        ReplyBody::TunnelData(data) => assert!(data.end),
        other => panic!("unexpected reply {other:?}"),
    }
    served.set_read_timeout(Some(WAIT)).unwrap();
    assert!(hung_up(&mut served));
    assert_eq!(
        tunnels.read(tunnel, RequestId(3)).unwrap_err().code(),
        ErrorCode::UnknownChannel
    );
}

#[test]
fn dropping_the_connection_state_hangs_up_every_tunnel() {
    let (listener, port) = service();
    let connection = Arc::new(Connection::new(Arc::default()));
    let tunnels = Tunnels::default();
    open(&tunnels, &connection, port, 1).unwrap();
    let (mut served, _) = listener.accept().unwrap();
    drop(tunnels);
    served.set_read_timeout(Some(WAIT)).unwrap();
    assert!(hung_up(&mut served));
}

#[test]
fn a_port_nothing_listens_on_is_refused_with_a_reason() {
    let (listener, port) = service();
    drop(listener);
    let connection = Arc::new(Connection::new(Arc::default()));
    let tunnels = Tunnels::default();
    assert_eq!(
        open(&tunnels, &connection, port, 1),
        Err(ErrorCode::BadRequest)
    );
    assert_eq!(lock(&tunnels.table).opening, 0);
}

#[test]
fn a_tunnel_that_is_not_open_is_unknown() {
    let tunnels = Tunnels::default();
    let write = TunnelWrite {
        tunnel: TunnelId(99),
        bytes: Vec::new(),
        end: false,
    };
    assert_eq!(
        tunnels.write(write, RequestId(1)).unwrap_err().code(),
        ErrorCode::UnknownChannel
    );
}
