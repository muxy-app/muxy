use muxy_protocol::{CellSize, GraphicPlacement, Size};
use rune::{El, Pixels, el};

use super::{Cache, Rows};

#[derive(Clone)]
pub(crate) struct Picture {
    pub z: i32,
    pub pixels: Pixels,
    rect: [f32; 4],
    source: [u32; 4],
}

impl Picture {
    #[allow(clippy::cast_precision_loss)]
    pub(crate) fn new(p: &GraphicPlacement, cell: CellSize, pixels: &Pixels) -> Self {
        let w = f32::from(cell.width);
        let h = f32::from(cell.height);
        Self {
            z: p.z,
            pixels: pixels.clone(),
            rect: [
                p.column as f32 + p.offset[0] as f32 / w,
                p.row as f32 + p.offset[1] as f32 / h,
                p.size[0] as f32 / w,
                p.size[1] as f32 / h,
            ],
            source: p.source,
        }
    }

    pub(super) fn visible(&self, size: Size, offset: f32, shift: f32) -> Option<Self> {
        let [x, y, w, h] = self.rect;
        let y = y + offset;
        (x < f32::from(size.cols)
            && x + w > 0.0
            && y + shift < f32::from(size.rows)
            && y + shift + h > 0.0)
            .then(|| Self {
                rect: [x, y, w, h],
                ..self.clone()
            })
    }

    pub(super) fn middle(&self) -> bool {
        (i32::MIN / 2..0).contains(&self.z)
    }

    #[allow(clippy::cast_precision_loss)]
    fn element(&self, cw: f32, ch: f32) -> El {
        let [x, y, w, h] = self.rect;
        let [sx, sy, sw, sh] = self.source;
        let (width, height) = self.pixels.size();
        let dx = cw * w / sw.max(1) as f32;
        let dy = ch * h / sh.max(1) as f32;
        el().absolute(cw * x, ch * y)
            .size(cw * w, ch * h)
            .clip_rounded(0.0)
            .child(
                el().absolute(-(sx as f32) * dx, -(sy as f32) * dy)
                    .size(width as f32 * dx, height as f32 * dy)
                    .pixels(&self.pixels),
            )
    }
}

impl Cache {
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    pub(super) fn place(
        &mut self,
        images: &[Picture],
        grid: &muxy_client::RunGrid,
        page: Option<(usize, usize, f64)>,
    ) -> bool {
        if images.is_empty() && self.pictures.is_empty() {
            return false;
        }
        let previous = self.pictures.iter().any(Picture::middle);
        let mut size = grid.size;
        let (offset, shift) = if let Some((start, height, p)) = page {
            size.rows = u16::try_from(height).unwrap_or(size.rows);
            (
                grid.history.len() as f32 - start as f32,
                (p - p.ceil()) as f32,
            )
        } else {
            let lag = self.slide.shift;
            (lag.ceil(), lag - lag.ceil())
        };
        self.pictures.clear();
        self.pictures
            .extend(images.iter().filter_map(|p| p.visible(size, offset, shift)));
        let split = self.pictures.iter().any(Picture::middle);
        if previous != split {
            self.rows.0.clear();
            for (i, row) in self.slide.outgoing.iter_mut().enumerate() {
                *row = self
                    .appearance
                    .highlight(i, &row.runs, split, &super::Marks::default());
            }
        }
        split
    }
}

impl Rows {
    pub(super) fn composite(
        &self,
        mut layer: El,
        cols: u16,
        cell: [f32; 2],
        key: String,
        images: &[Picture],
    ) -> El {
        let [cw, ch] = cell;
        let mut middle = None;
        for picture in images.iter().take_while(|p| p.z < 0) {
            let item = picture.element(cw, ch);
            if picture.middle() {
                let group = middle
                    .take()
                    .unwrap_or_else(|| el().absolute(0.0, 0.0).w_full().h_full());
                middle = Some(group.child(item));
            } else {
                layer = layer.child(item);
            }
        }
        layer = self.draw(cols, cw, ch, Some(key), layer, middle);
        for picture in images.iter().filter(|p| p.z >= 0) {
            layer = layer.child(picture.element(cw, ch));
        }
        layer
    }
}
