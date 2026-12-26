use std::sync::atomic::{AtomicU64, Ordering};

use muxy_protocol::HistoryCursor;

const RECENT_ROWS: u16 = 200;
const OLDER_ROWS: u16 = 500;

static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HistoryRequest {
    pub token: u64,
    pub before: HistoryCursor,
    pub max_rows: u16,
}

impl HistoryRequest {
    pub fn new(before: HistoryCursor) -> Self {
        Self {
            token: NEXT_REQUEST.fetch_add(1, Ordering::Relaxed),
            before,
            max_rows: if before.0 == 0 {
                RECENT_ROWS
            } else {
                OLDER_ROWS
            },
        }
    }

    pub fn recent() -> Self {
        Self::new(HistoryCursor(0))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchRequest {
    pub token: u64,
    pub query: String,
    pub ignore_case: bool,
    pub before: HistoryCursor,
}
