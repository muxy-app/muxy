use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use muxy_client::Client;
use muxy_client::forward::Forwards;
use muxy_server::{Registry, ServerEvent, ServerSettings};

const WAIT: Duration = Duration::from_secs(10);

struct Server {
    client: Client,
    _events: Receiver<ServerEvent>,
}

fn server() -> Server {
    let (sender, events) = mpsc::channel();
    let registry = Arc::new(Registry::new(ServerSettings::default(), sender));
    let (client, server) = muxy_protocol::transport::socket_pair().expect("socket pair");
    std::thread::spawn(move || muxy_server::connection::serve(Box::new(server), registry));
    Server {
        client: Client::from_stream(Box::new(client)).expect("connect"),
        _events: events,
    }
}

fn echo() -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let port = listener.local_addr().expect("address").port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let (mut reader, mut writer) = (stream.try_clone().expect("clone"), stream);
                let mut buffer = vec![0; 64 * 1024];
                while let Ok(count) = reader.read(&mut buffer) {
                    if count == 0 || writer.write_all(&buffer[..count]).is_err() {
                        break;
                    }
                }
                let _ = writer.shutdown(std::net::Shutdown::Write);
            });
        }
    });
    port
}

fn reach(port: u16) -> TcpStream {
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("connect");
    stream.set_read_timeout(Some(WAIT)).expect("timeout");
    stream
}

fn round_trip(port: u16, payload: &[u8]) -> Vec<u8> {
    let mut stream = reach(port);
    let mut writing = stream.try_clone().expect("clone");
    let payload = payload.to_vec();
    let sender = std::thread::spawn(move || {
        writing.write_all(&payload).expect("write");
        writing
            .shutdown(std::net::Shutdown::Write)
            .expect("shutdown");
    });
    let mut received = Vec::new();
    stream.read_to_end(&mut received).expect("read");
    sender.join().expect("sender");
    received
}

fn forwards() -> Forwards {
    Forwards::new(|| {})
}

#[test]
fn a_forwarded_port_carries_a_large_stream_in_both_directions() {
    let server = server();
    let service = echo();
    let forwards = forwards();
    forwards.attach(server.client.clone());
    let local = forwards.add(service).expect("a local port");
    let payload: Vec<u8> = (0..5 * 1024 * 1024)
        .map(|index| (index % 251) as u8)
        .collect();
    assert!(round_trip(local, &payload) == payload);
}

#[test]
fn a_forward_keeps_its_local_port_when_the_connection_is_replaced() {
    let first = server();
    let service = echo();
    let forwards = forwards();
    forwards.attach(first.client.clone());
    let local = forwards.add(service).expect("a local port");
    assert_eq!(round_trip(local, b"before"), b"before");

    first.client.disconnect();
    forwards.detach();
    let mut stranded = reach(local);
    let _ = stranded.write_all(b"nobody listens");
    let mut buffer = [0; 1];
    assert_eq!(stranded.read(&mut buffer).unwrap_or(0), 0);

    let second = server();
    forwards.attach(second.client.clone());
    assert_eq!(forwards.status()[0].local_port, Some(local));
    assert_eq!(round_trip(local, b"after"), b"after");
}

#[test]
fn a_forward_added_before_connecting_starts_listening_on_connect() {
    let server = server();
    let service = echo();
    let forwards = forwards();
    assert_eq!(forwards.add(service), None);
    assert_eq!(forwards.status()[0].local_port, None);
    forwards.attach(server.client.clone());
    let local = forwards.status()[0].local_port.expect("listening");
    assert_eq!(round_trip(local, b"late"), b"late");
}

#[test]
fn another_local_port_is_used_when_the_same_one_is_taken() {
    let server = server();
    let service = echo();
    let forwards = forwards();
    forwards.attach(server.client.clone());
    let local = forwards.add(service).expect("a local port");
    assert_ne!(local, service);
    assert_eq!(round_trip(local, b"moved"), b"moved");
}

#[test]
fn a_remote_port_nobody_listens_on_reports_why() {
    let server = server();
    let service = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
    let closed = service.local_addr().expect("address").port();
    let forwards = forwards();
    forwards.attach(server.client.clone());
    let local = forwards.add(closed).expect("a local port");
    assert_ne!(local, closed);
    drop(service);
    let mut stream = reach(local);
    let mut buffer = [0; 1];
    assert_eq!(stream.read(&mut buffer).unwrap_or(0), 0);
    let deadline = Instant::now() + WAIT;
    while forwards.status()[0].error.is_none() {
        assert!(Instant::now() < deadline, "no error was reported");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        forwards.status()[0]
            .error
            .as_deref()
            .is_some_and(|error| error.contains("port"))
    );
}

#[test]
fn removing_a_forward_frees_its_local_port() {
    let server = server();
    let service = echo();
    let forwards = forwards();
    forwards.attach(server.client.clone());
    let local = forwards.add(service).expect("a local port");
    forwards.remove(service);
    let deadline = Instant::now() + WAIT;
    while TcpListener::bind((Ipv4Addr::LOCALHOST, local)).is_err() {
        assert!(Instant::now() < deadline, "the port stayed in use");
        std::thread::sleep(Duration::from_millis(10));
    }
}
