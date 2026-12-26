use std::collections::HashMap;

use muxy_protocol::{ChannelId, Size};

#[derive(Default)]
pub(super) struct Resizes {
    sending: HashMap<ChannelId, Option<Size>>,
}

impl Resizes {
    pub(super) fn reset(&mut self) {
        self.sending.clear();
    }

    pub(super) fn request(&mut self, channel: ChannelId, size: Size) -> Option<Size> {
        if let Some(next) = self.sending.get_mut(&channel) {
            *next = Some(size);
            return None;
        }
        self.sending.insert(channel, None);
        Some(size)
    }

    pub(super) fn finish(&mut self, channel: ChannelId) -> Option<Size> {
        let next = self.sending.get_mut(&channel)?.take();
        if next.is_none() {
            self.sending.remove(&channel);
        }
        next
    }
}
