#![cfg(unix)]

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use muxy_terminal::pty::{Pty, PtyEvent, PtySize, ReaderHandle, SpawnRequest};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn shell(
    script: &str,
) -> Result<(Pty, ReaderHandle, Receiver<PtyEvent>), Box<dyn std::error::Error>> {
    let pty = Pty::spawn(SpawnRequest {
        program: PathBuf::from("/bin/sh"),
        args: vec!["-c".into(), script.into()],
        cwd: std::env::temp_dir(),
        env: Vec::new(),
        remove: Vec::new(),
        size: PtySize { cols: 80, rows: 24 },
    })?;
    let (sender, receiver) = channel();
    let reader = pty.start_reader(sender)?;
    let mut output = Vec::new();
    while !String::from_utf8_lossy(&output).contains("ready") {
        match receiver.recv_timeout(Duration::from_secs(10)) {
            Ok(PtyEvent::Output(bytes)) => output.extend_from_slice(&bytes),
            _ => return Err("the shell never got ready".into()),
        }
    }
    Ok((pty, reader, receiver))
}

#[test]
fn a_program_that_takes_a_moment_to_handle_a_hang_up_is_let_finish() -> TestResult {
    let (mut pty, _reader, _output) =
        shell("trap 'sleep 0.5; exit 7' HUP; echo ready; while :; do sleep 0.05; done")?;
    pty.hang_up(Duration::from_secs(5))?;
    let status = pty.wait()?;
    assert_eq!((status.code, status.signal), (Some(7), None));
    Ok(())
}

#[test]
fn a_program_that_ignores_a_hang_up_is_killed_once_the_grace_ends() -> TestResult {
    let (mut pty, _reader, _output) =
        shell("trap '' HUP; echo ready; while :; do sleep 0.05; done")?;
    let started = Instant::now();
    pty.hang_up(Duration::from_millis(300))?;
    let status = pty.wait()?;
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(status.signal, Some(9));
    Ok(())
}
