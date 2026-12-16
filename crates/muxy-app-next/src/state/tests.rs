#![allow(clippy::expect_used, reason = "Test fixtures and assertions")]

mod remote_parity;
mod timers;

use std::time::Duration;

use muxy_app_core::settings::ServerEntry;
use muxy_app_core::{AppState, ServerId};
use muxy_client::ClientEvent;
use muxy_desktop_core::boot::{Update, Work};

use super::messages::{Msg, ServerCmd};
use crate::test_support::{Harness, remote_boot};

fn entry(id: ServerId) -> ServerEntry {
    ServerEntry {
        id,
        name: "box".into(),
        ssh: "dev@box".into(),
        ssh_command: None,
        identity_file: None,
        password_login: false,
        group: None,
        paired: None,
    }
}
