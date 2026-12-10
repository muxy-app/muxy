use std::error::Error;
use std::io::{self, Write};
use std::thread;
use std::time::Duration;

use muxy_client::Start;
use muxy_client::forward::{ForwardStatus, Forwards};

use crate::target::Target;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const WATCH: Duration = Duration::from_millis(500);

pub(crate) fn run(ports: &[u16], target: &Target) -> Result {
    let forwards = Forwards::new(|| {});
    forwards.set_ports(ports);
    let mut failures = 0;
    let mut shown = Shown::new();
    loop {
        match target.connect(Start::IfNeeded) {
            Ok(client) => {
                if !client.can_forward_ports() {
                    return Err(format!(
                        "{} is too old to forward ports; update Muxy there",
                        target.describe()
                    )
                    .into());
                }
                failures = 0;
                forwards.attach(client.clone());
                while client.is_connected() {
                    report(&forwards.status(), &mut shown)?;
                    thread::sleep(WATCH);
                }
                forwards.detach();
                shown.clear();
                writeln!(
                    io::stderr(),
                    "muxy: lost the connection to {}; reconnecting",
                    target.describe()
                )?;
            }
            Err(error) => {
                failures += 1;
                if let Some(reason) = error.remote_reason()
                    && !reason.recoverable()
                {
                    return Err(target.explain(error));
                }
                writeln!(io::stderr(), "muxy: {}", target.explain(error))?;
            }
        }
        thread::sleep(target.retry_delay(failures));
    }
}

type Shown = Vec<(u16, Option<u16>, Option<String>)>;

fn report(status: &[ForwardStatus], shown: &mut Shown) -> Result {
    let mut out = io::stdout().lock();
    let current: Shown = status
        .iter()
        .map(|forward| (forward.port, forward.local_port, forward.error.clone()))
        .collect();
    for (forward, key) in status.iter().zip(&current) {
        if shown.contains(key) {
            continue;
        }
        match (&forward.local_port, &forward.error) {
            (_, Some(error)) => writeln!(out, "port {}: {error}", forward.port)?,
            (Some(local), None) => writeln!(out, "localhost:{local} -> port {}", forward.port)?,
            (None, None) => continue,
        }
    }
    out.flush()?;
    *shown = current;
    Ok(())
}
