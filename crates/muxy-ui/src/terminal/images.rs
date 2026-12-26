use super::CellSize;
use crate::Bitmap;
use std::fmt::Debug;
use std::sync::Arc;

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlaybackState {
    #[default]
    Stopped,
    Loading,
    Running,
    Unrecognized(u32),
}

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub struct Playback {
    pub state: PlaybackState,
    pub frame: u32,
    pub loops: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GraphicFrame {
    pub key: u64,
    pub gap: u32,
}

#[derive(Clone, Debug)]
pub struct ImageFrame {
    pub key: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

pub trait SharedPixels: Debug + Send + Sync {
    fn load(&self, width: u32, height: u32) -> Option<Bitmap>;
}

#[derive(Default, Clone, Debug)]
pub enum ImagePixels {
    #[default]
    Deferred,
    Inline(Arc<[u8]>),
    Shared(Arc<dyn SharedPixels>),
}

#[derive(Default, Clone, Debug)]
pub struct GraphicImage {
    pub id: u32,
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: ImagePixels,
    pub frames: Vec<GraphicFrame>,
    pub playback: Playback,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GraphicPlacement {
    pub image: u32,
    pub id: u32,
    pub column: i32,
    pub row: i32,
    pub offset: [u32; 2],
    pub size: [u32; 2],
    pub source: [u32; 4],
    pub z: i32,
}

#[derive(Default, Clone, Debug)]
pub struct Graphics {
    pub cell: CellSize,
    pub images: Vec<GraphicImage>,
    pub placements: Vec<GraphicPlacement>,
}

impl GraphicImage {
    pub(super) fn frame_keys(&self) -> impl Iterator<Item = u64> + '_ {
        let still = self.frames.is_empty().then_some(self.generation);
        still
            .into_iter()
            .chain(self.frames.iter().map(|frame| frame.key))
    }

    pub(super) fn shown_key(&self) -> Option<u64> {
        self.frame_keys().nth(self.playback.frame as usize)
    }
}
