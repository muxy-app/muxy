use std::net::{TcpListener, UdpSocket};

use super::*;

const SILENCE: Duration = Duration::from_secs(30);

fn start(source: &str) -> (Script, async_channel::Receiver<Event>) {
    Script::start(source.to_owned()).expect("script")
}

fn next(events: &async_channel::Receiver<Event>) -> Option<Event> {
    let until = Instant::now() + SILENCE;
    loop {
        match events.try_recv() {
            Ok(event) => return Some(event),
            Err(async_channel::TryRecvError::Closed) => return None,
            Err(async_channel::TryRecvError::Empty) => {
                assert!(Instant::now() < until, "the script stayed silent");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

fn call(events: &async_channel::Receiver<Event>) -> Call {
    match next(events) {
        Some(Event::Call(call)) => call,
        other => panic!("expected a call, got {other:?}"),
    }
}

#[test]
fn a_script_gets_each_answer_before_it_goes_on() {
    let (script, events) = start(
        "const sent = 'é'.repeat(1 << 20);
         const got = __muxyNative(sent);
         __muxyNative(String(got === sent));
         throw new Error('boom');",
    );
    let first = call(&events);
    assert_eq!(first.request.chars().count(), 1 << 20);
    first.reply.send(first.request.clone()).expect("reply");
    let second = call(&events);
    assert_eq!(second.request, "true");
    second.reply.send(String::new()).expect("reply");
    assert!(matches!(next(&events), Some(Event::Error(error)) if error == "Error: boom"));
    script.evaluate("__muxyNative('again')".to_owned());
    assert_eq!(call(&events).request, "again");
}

#[test]
fn a_script_waiting_for_an_answer_holds_up_no_other_script() {
    let (_waiting, held) = start("__muxyNative('hold')");
    let unanswered = call(&held);
    let (_other, events) = start("__muxyNative('free')");
    assert_eq!(call(&events).request, "free");
    drop(unanswered);
}

#[test]
fn stopping_ends_a_script_that_waits_or_never_returns() {
    let (script, events) = start("__muxyNative('hold')");
    let held = call(&events);
    drop(script);
    assert!(next(&events).is_none());
    drop(held);

    let (script, events) = start("__muxyNative('running'); for (;;) {}");
    call(&events).reply.send(String::new()).expect("reply");
    std::thread::sleep(Duration::from_millis(300));
    let stopped = Instant::now();
    drop(script);
    assert!(next(&events).is_none());
    assert!(
        stopped.elapsed() < STOP_LIMIT,
        "the loop was not interrupted"
    );
}

#[test]
fn a_script_cannot_reach_the_network_around_the_api() {
    let tcp = TcpListener::bind("127.0.0.1:0").expect("tcp");
    let udp = UdpSocket::bind("127.0.0.1:0").expect("udp");
    tcp.set_nonblocking(true).expect("tcp");
    udp.set_nonblocking(true).expect("udp");
    let web = tcp.local_addr().expect("tcp").port();
    let stun = udp.local_addr().expect("udp").port();
    let (script, events) = start(&format!(
        "const url = 'http://127.0.0.1:{web}/';
         const attempts = [
           () => {{ const r = new XMLHttpRequest(); r.open('GET', url, false); r.send(); }},
           () => fetch(url, {{ mode: 'no-cors' }}),
           () => new WebSocket('ws://127.0.0.1:{web}/'),
           () => new EventSource(url),
           () => new WebTransport('https://127.0.0.1:{stun}/').ready,
           () => navigator.sendBeacon(url, 'x'),
           () => {{ new Image().src = url; }},
           () => {{ window.open(url); }},
           () => {{ new Worker(url); }},
           () => {{ const f = document.createElement('iframe'); f.src = url; document.body.append(f); }},
           ...[
             {{ urls: 'stun:127.0.0.1:{stun}' }},
             {{ urls: 'turn:127.0.0.1:{web}?transport=tcp', username: 'a', credential: 'b' }},
           ].map(server => () => {{
             const peer = new RTCPeerConnection({{ iceServers: [server] }});
             peer.createDataChannel('x');
             return peer.createOffer().then(offer => peer.setLocalDescription(offer));
           }}),
           () => {{ location.href = url; }},
         ];
         for (const attempt of attempts) try {{ attempt()?.catch?.(() => {{}}); }} catch (_) {{}}
         __muxyNative('tried');"
    ));
    call(&events).reply.send(String::new()).expect("reply");
    std::thread::sleep(Duration::from_secs(3));
    script.evaluate("__muxyNative('still here')".to_owned());
    assert_eq!(call(&events).request, "still here");
    assert!(tcp.accept().is_err(), "a connection got out");
    assert!(udp.recv_from(&mut [0; 64]).is_err(), "a datagram got out");
}
