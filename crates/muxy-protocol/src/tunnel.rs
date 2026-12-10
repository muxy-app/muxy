use minicbor::{Decode, Encode};
use serde::{Deserialize, Serialize};

use crate::ErrorCode;

pub const MAX_TUNNEL_CHUNK: usize = 1024 * 1024;
pub const MAX_TUNNELS: usize = 256;
pub const TUNNEL_IDLE_SECONDS: u64 = 20;

#[derive(
    Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize, Encode, Decode,
)]
#[serde(transparent)]
#[cbor(transparent)]
pub struct TunnelId(#[n(0)] pub u64);

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Encode, Decode)]
pub struct TunnelWrite {
    #[n(0)]
    pub tunnel: TunnelId,
    #[n(1)]
    #[cbor(with = "crate::wire::cbor::bytes")]
    pub bytes: Vec<u8>,
    #[n(2)]
    pub end: bool,
}

impl TunnelWrite {
    pub fn validate(&self) -> Result<(), ErrorCode> {
        if self.bytes.len() > MAX_TUNNEL_CHUNK {
            return Err(ErrorCode::BadRequest);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, Encode, Decode)]
pub struct TunnelData {
    #[n(0)]
    #[cbor(with = "crate::wire::cbor::bytes")]
    pub bytes: Vec<u8>,
    #[n(1)]
    pub end: bool,
}

impl TunnelData {
    pub fn validate(&self) -> Result<(), ErrorCode> {
        if self.bytes.len() > MAX_TUNNEL_CHUNK {
            return Err(ErrorCode::BadRequest);
        }
        Ok(())
    }
}
