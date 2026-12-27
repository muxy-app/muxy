use std::error::Error;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use muxy_client::Client;
use muxy_client::forward::Forwards;
use muxy_core::sha256;
use muxy_protocol::transport::ByteStream;
use muxy_server::{Registry, ServerEvent, ServerSettings};

type Result<T = ()> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

const WAIT: Duration = Duration::from_secs(10);

fn hung_up(stream: &mut TcpStream) -> bool {
    let mut buffer = [0; 1];
    match stream.read(&mut buffer) {
        Ok(count) => count == 0,
        Err(error) => matches!(
            error.kind(),
            std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
        ),
    }
}

struct Server {
    client: Client,
    _events: Receiver<ServerEvent>,
}

fn server() -> Result<Server> {
    let (sender, events) = mpsc::channel();
    let registry = Arc::new(Registry::new(ServerSettings::default(), sender));
    let (client, server) = muxy_protocol::transport::socket_pair()?;
    std::thread::spawn(move || muxy_server::connection::serve(Box::new(server), registry));
    Ok(Server {
        client: Client::from_stream(Box::new(client))?,
        _events: events,
    })
}

fn held_server() -> Result<(Server, Arc<Mutex<()>>)> {
    let (sender, events) = mpsc::channel();
    let registry = Arc::new(Registry::new(ServerSettings::default(), sender));
    let (client, near) = muxy_protocol::transport::socket_pair()?;
    let (far, server) = muxy_protocol::transport::socket_pair()?;
    std::thread::spawn(move || muxy_server::connection::serve(Box::new(server), registry));
    let (mut requests, mut to_client) = Box::new(near).split()?;
    let (mut replies, mut to_server) = Box::new(far).split()?;
    std::thread::spawn(move || std::io::copy(&mut requests, &mut to_server));
    let gate = Arc::new(Mutex::new(()));
    let held = Arc::clone(&gate);
    std::thread::spawn(move || {
        let mut buffer = vec![0; 64 * 1024];
        while let Ok(count) = replies.read(&mut buffer) {
            if count == 0 {
                break;
            }
            let _open = held.lock().unwrap_or_else(PoisonError::into_inner);
            if to_client.write_all(&buffer[..count]).is_err() {
                break;
            }
        }
    });
    let server = Server {
        client: Client::from_stream(Box::new(client))?,
        _events: events,
    };
    Ok((server, gate))
}

fn echo() -> Result<u16> {
    serve_echo(TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?)
}

fn serve_echo(listener: TcpListener) -> Result<u16> {
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let Ok(mut reader) = stream.try_clone() else {
                    return;
                };
                let mut writer = stream;
                let mut buffer = vec![0; 64 * 1024];
                while let Ok(count) = reader.read(&mut buffer) {
                    if count == 0 || writer.write_all(&buffer[..count]).is_err() {
                        break;
                    }
                }
                let _ = writer.shutdown(Shutdown::Write);
            });
        }
    });
    Ok(port)
}

fn reach(port: u16) -> Result<TcpStream> {
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    stream.set_read_timeout(Some(WAIT))?;
    Ok(stream)
}

fn round_trip(port: u16, payload: &[u8]) -> Result<Vec<u8>> {
    exchange(reach(port)?, payload)
}

fn exchange(mut stream: TcpStream, payload: &[u8]) -> Result<Vec<u8>> {
    let mut writing = stream.try_clone()?;
    let payload = payload.to_vec();
    let sender = std::thread::spawn(move || -> std::io::Result<()> {
        writing.write_all(&payload)?;
        writing.shutdown(Shutdown::Write)
    });
    let mut received = Vec::new();
    stream.read_to_end(&mut received)?;
    sender.join().map_err(|_| "the sender panicked")??;
    Ok(received)
}

fn forwards() -> Forwards {
    Forwards::new(|| {})
}

fn forward_past_the_probe(forwards: &Forwards, service: &TcpListener) -> Result<u16> {
    let local = forwards
        .add(service.local_addr()?.port())
        .ok_or("no local port")?;
    drop(service.accept()?);
    Ok(local)
}

#[test]
fn a_forwarded_port_carries_a_large_stream_in_both_directions() -> Result {
    let server = server()?;
    let service = echo()?;
    let forwards = forwards();
    forwards.attach(server.client.clone());
    let local = forwards.add(service).ok_or("no local port")?;
    let payload = (0..5 * 1024 * 1024_u32)
        .map(|index| u8::try_from(index % 251))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let received = round_trip(local, &payload)?;
    assert_eq!(received.len(), payload.len());
    assert_eq!(sha256::digest(&received), sha256::digest(&payload));
    Ok(())
}

#[test]
fn a_forward_keeps_its_local_port_when_the_connection_is_replaced() -> Result {
    let first = server()?;
    let service = echo()?;
    let forwards = forwards();
    forwards.attach(first.client.clone());
    let local = forwards.add(service).ok_or("no local port")?;
    assert_eq!(round_trip(local, b"before")?, b"before");

    first.client.disconnect();
    forwards.detach();
    let mut stranded = reach(local)?;
    let _ = stranded.write_all(b"nobody listens");
    assert!(hung_up(&mut stranded));

    let second = server()?;
    forwards.attach(second.client.clone());
    assert_eq!(forwards.status()[0].local_port, Some(local));
    assert_eq!(round_trip(local, b"after")?, b"after");
    Ok(())
}

#[test]
fn a_forward_added_before_connecting_starts_listening_on_connect() -> Result {
    let server = server()?;
    let service = echo()?;
    let forwards = forwards();
    assert_eq!(forwards.add(service), None);
    assert_eq!(forwards.status()[0].local_port, None);
    forwards.attach(server.client.clone());
    let local = forwards.status()[0].local_port.ok_or("not listening")?;
    assert_eq!(round_trip(local, b"late")?, b"late");
    Ok(())
}

#[test]
fn another_local_port_is_used_when_the_same_one_is_taken() -> Result {
    let server = server()?;
    let service = echo()?;
    let forwards = forwards();
    forwards.attach(server.client.clone());
    let local = forwards.add(service).ok_or("no local port")?;
    assert_ne!(local, service);
    assert_eq!(round_trip(local, b"moved")?, b"moved");
    Ok(())
}

#[test]
fn a_local_service_on_the_ipv6_loopback_moves_the_forward_to_a_free_port() -> Result {
    let server = server()?;
    let service = serve_echo(TcpListener::bind((Ipv6Addr::LOCALHOST, 0))?)?;
    let forwards = forwards();
    forwards.attach(server.client.clone());
    let local = forwards.add(service).ok_or("no local port")?;
    assert_ne!(local, service);
    assert_eq!(round_trip(local, b"ipv4")?, b"ipv4");
    let ipv6 = TcpStream::connect((Ipv6Addr::LOCALHOST, local))?;
    ipv6.set_read_timeout(Some(WAIT))?;
    assert_eq!(exchange(ipv6, b"ipv6")?, b"ipv6");
    Ok(())
}

#[test]
fn a_local_service_on_every_address_moves_the_forward_to_a_free_port() -> Result {
    let server = server()?;
    let forwards = forwards();
    forwards.attach(server.client.clone());
    for address in [
        IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    ] {
        let service = serve_echo(TcpListener::bind((address, 0))?)?;
        let local = forwards.add(service).ok_or("no local port")?;
        assert_ne!(local, service, "the forward took over {address}");
        assert_eq!(round_trip(local, b"moved")?, b"moved");
    }
    Ok(())
}

#[test]
fn a_remote_port_nobody_listens_on_reports_why() -> Result {
    let server = server()?;
    let service = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let closed = service.local_addr()?.port();
    let forwards = forwards();
    forwards.attach(server.client.clone());
    let local = forwards.add(closed).ok_or("no local port")?;
    assert_ne!(local, closed);
    drop(service);
    let mut stream = reach(local)?;
    assert!(hung_up(&mut stream));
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
    Ok(())
}

#[test]
fn removing_a_forward_frees_its_local_port() -> Result {
    let server = server()?;
    let service = echo()?;
    let forwards = forwards();
    forwards.attach(server.client.clone());
    let local = forwards.add(service).ok_or("no local port")?;
    forwards.remove(service);
    let deadline = Instant::now() + WAIT;
    while TcpListener::bind((Ipv4Addr::LOCALHOST, local)).is_err()
        || TcpListener::bind((Ipv6Addr::LOCALHOST, local)).is_err()
    {
        assert!(Instant::now() < deadline, "the port stayed in use");
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

#[test]
fn an_upload_survives_a_service_that_stops_reading_for_a_while() -> Result {
    let server = server()?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let forwards = forwards();
    forwards.attach(server.client.clone());
    let local = forward_past_the_probe(&forwards, &listener)?;
    let receiving = std::thread::spawn(move || -> std::io::Result<Vec<u8>> {
        let (mut stream, _) = listener.accept()?;
        std::thread::sleep(Duration::from_secs(7));
        let mut received = Vec::new();
        stream.read_to_end(&mut received)?;
        Ok(received)
    });
    let payload: Vec<u8> = (0..=250).cycle().take(32 * 1024 * 1024).collect();
    let mut stream = reach(local)?;
    stream.write_all(&payload)?;
    stream.shutdown(Shutdown::Write)?;
    let received = receiving.join().map_err(|_| "the service panicked")??;
    assert_eq!(received.len(), payload.len());
    assert!(received == payload, "the upload arrived changed");
    Ok(())
}

#[test]
fn a_local_client_that_resets_hangs_up_on_the_service() -> Result {
    let muxy = server()?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let forwards = forwards();
    forwards.attach(muxy.client.clone());
    let local = forward_past_the_probe(&forwards, &listener)?;
    let stream = reach(local)?;
    let (mut served, _) = listener.accept()?;
    served.write_all(b"hello")?;
    let mut buffer = [0; 1];
    stream.peek(&mut buffer)?;
    drop(stream);
    served.set_read_timeout(Some(WAIT))?;
    assert!(hung_up(&mut served));
    Ok(())
}

#[test]
fn stopping_a_forward_closes_its_open_connections() -> Result {
    let muxy = server()?;
    let forwards = forwards();
    forwards.attach(muxy.client.clone());
    let stops: [fn(&Forwards, u16); 2] = [
        |forwards, port| forwards.remove(port),
        |forwards, _| forwards.set_ports(&[]),
    ];
    for stop in stops {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let local = forward_past_the_probe(&forwards, &listener)?;
        let mut stream = reach(local)?;
        let (mut served, _) = listener.accept()?;
        served.set_read_timeout(Some(WAIT))?;
        served.write_all(b"open")?;
        stream.read_exact(&mut [0; 4])?;
        stop(&forwards, listener.local_addr()?.port());
        assert!(hung_up(&mut stream), "the local connection stayed open");
        assert!(hung_up(&mut served), "the service connection stayed open");
    }
    Ok(())
}

#[test]
fn a_connection_still_opening_is_closed_with_its_forward() -> Result {
    let (muxy, replies) = held_server()?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let forwards = forwards();
    forwards.attach(muxy.client.clone());
    let local = forward_past_the_probe(&forwards, &listener)?;
    let held = replies.lock().unwrap_or_else(PoisonError::into_inner);
    let mut stream = reach(local)?;
    let (mut served, _) = listener.accept()?;
    served.set_read_timeout(Some(WAIT))?;
    forwards.remove(listener.local_addr()?.port());
    assert!(hung_up(&mut stream), "the local connection stayed open");
    drop(held);
    assert!(hung_up(&mut served), "the service connection stayed open");
    Ok(())
}

#[test]
fn a_tunnel_that_is_slow_to_open_is_still_used() -> Result {
    let (muxy, replies) = held_server()?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let forwards = forwards();
    forwards.attach(muxy.client.clone());
    let local = forward_past_the_probe(&forwards, &listener)?;
    let held = replies.lock().unwrap_or_else(PoisonError::into_inner);
    let mut stream = reach(local)?;
    let (mut served, _) = listener.accept()?;
    std::thread::sleep(Duration::from_secs(6));
    drop(held);
    served.write_all(b"late")?;
    let mut received = [0; 4];
    stream.read_exact(&mut received)?;
    assert_eq!(&received, b"late");
    Ok(())
}

#[test]
fn an_early_reply_survives_an_upload_the_service_stops_reading() -> Result {
    let muxy = server()?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let forwards = forwards();
    forwards.attach(muxy.client.clone());
    let local = forward_past_the_probe(&forwards, &listener)?;
    let reply: Vec<u8> = (0..=250).cycle().take(1024 * 1024).collect();
    let answer = reply.clone();
    let service = std::thread::spawn(move || -> std::io::Result<()> {
        let (mut stream, _) = listener.accept()?;
        stream.read_exact(&mut [0; 1024])?;
        stream.write_all(&answer)?;
        std::thread::sleep(Duration::from_millis(500));
        Ok(())
    });
    let mut stream = reach(local)?;
    stream.write_all(&vec![0; 32 * 1024 * 1024])?;
    stream.shutdown(Shutdown::Write)?;
    let mut received = Vec::new();
    stream.read_to_end(&mut received)?;
    service.join().map_err(|_| "the service panicked")??;
    assert_eq!(received.len(), reply.len());
    assert!(received == reply, "the reply arrived changed");
    Ok(())
}
