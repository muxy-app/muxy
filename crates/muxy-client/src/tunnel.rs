use std::time::Duration;

use muxy_protocol::{
    Feature, ReplyBody, RequestBody, TUNNEL_IDLE_SECONDS, TunnelData, TunnelId, TunnelWrite,
};

use crate::{Client, ClientError};

const REPLY_TIMEOUT: Duration = Duration::from_secs(TUNNEL_IDLE_SECONDS + 40);
const WRITE_TIMEOUT: Duration = Duration::from_secs(600);

impl Client {
    pub fn can_forward_ports(&self) -> bool {
        self.supports(Feature::PORT_FORWARDING)
    }

    pub fn open_tunnel(&self, port: u16) -> Result<TunnelId, ClientError> {
        match self.request_with_timeout(RequestBody::OpenTunnel(port), REPLY_TIMEOUT)? {
            ReplyBody::TunnelOpened(tunnel) => Ok(tunnel),
            other => Err(ClientError::UnexpectedReply(Box::new(other))),
        }
    }

    pub fn read_tunnel(&self, tunnel: TunnelId) -> Result<TunnelData, ClientError> {
        match self.request_with_timeout(RequestBody::TunnelRead(tunnel), REPLY_TIMEOUT)? {
            ReplyBody::TunnelData(data) => Ok(data),
            other => Err(ClientError::UnexpectedReply(Box::new(other))),
        }
    }

    pub fn write_tunnel(
        &self,
        tunnel: TunnelId,
        bytes: Vec<u8>,
        end: bool,
    ) -> Result<(), ClientError> {
        match self.request_with_timeout(
            RequestBody::TunnelWrite(TunnelWrite { tunnel, bytes, end }),
            WRITE_TIMEOUT,
        )? {
            ReplyBody::TunnelWritten => Ok(()),
            other => Err(ClientError::UnexpectedReply(Box::new(other))),
        }
    }

    pub fn close_tunnel(&self, tunnel: TunnelId) -> Result<(), ClientError> {
        match self.request(RequestBody::CloseTunnel(tunnel))? {
            ReplyBody::TunnelClosed => Ok(()),
            other => Err(ClientError::UnexpectedReply(Box::new(other))),
        }
    }
}
