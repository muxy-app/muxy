use std::sync::Mutex;
use std::time::Duration;

use muxy_core::sync::Unpoison;
use zbus::blocking::{Connection, connection::Builder};

pub fn session() -> zbus::Result<Connection> {
    static SESSION: Mutex<Option<Connection>> = Mutex::new(None);
    let mut session = SESSION.lock().unpoison();
    if let Some(connection) = session.as_ref() {
        return Ok(connection.clone());
    }
    let connection = Builder::session()?
        .method_timeout(Duration::from_secs(10))
        .build()?;
    *session = Some(connection.clone());
    Ok(connection)
}
