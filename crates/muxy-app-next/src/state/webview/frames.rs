use rune::Pixels;

#[derive(Default)]
pub(super) struct Frame {
    pub(super) rgba: Vec<u8>,
    pub(super) size: (u32, u32),
}

impl Frame {
    pub(super) fn capture(
        &mut self,
        size: (u32, u32),
        stride: usize,
        bgra: &[u8],
        damage: &mut Vec<[u32; 4]>,
    ) -> bool {
        let (w, h) = size;
        let row = w as usize * 4;
        if w == 0 || h == 0 || stride < row || bgra.len() / stride < h as usize {
            return false;
        }
        if self.size != size {
            self.size = size;
            self.rgba.resize(row * h as usize, 0);
            damage.clear();
            damage.push([0, 0, w, h]);
        }
        for [x, y, width, height] in damage.iter_mut() {
            *width = (*width).min(w.saturating_sub(*x));
            *height = (*height).min(h.saturating_sub(*y));
        }
        damage.retain(|r| r[2] > 0 && r[3] > 0);
        for &[x, y, width, height] in damage.iter() {
            let start = x as usize * 4;
            let len = width as usize * 4;
            for line in y as usize..(y + height) as usize {
                let src = line * stride + start;
                let dst = line * row + start;
                self.rgba[dst..dst + len].copy_from_slice(&bgra[src..src + len]);
            }
        }
        !damage.is_empty()
    }

    pub(super) fn convert(&mut self, damage: &[[u32; 4]], opaque: bool) {
        let row = self.size.0 as usize * 4;
        for &[x, y, w, h] in damage {
            for line in y as usize..(y + h) as usize {
                let start = line * row + x as usize * 4;
                let pixels = self.rgba[start..start + w as usize * 4]
                    .as_chunks_mut::<4>()
                    .0;
                for pixel in &mut *pixels {
                    pixel.swap(0, 2);
                    if opaque {
                        pixel[3] = 255;
                    }
                }
                if !opaque {
                    for pixel in pixels {
                        let a = u32::from(pixel[3]);
                        if a != 255 {
                            for c in &mut pixel[..3] {
                                let v = (u32::from(*c) * 255 + a / 2).checked_div(a).unwrap_or(0);
                                *c = u8::try_from(v).unwrap_or(255);
                            }
                        }
                    }
                }
            }
        }
    }

    pub(super) fn publish(&self, pixels: &Pixels, damage: &[[u32; 4]]) {
        pixels.update_rects(self.size.0, self.size.1, &self.rgba, damage);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cairo_channels_are_straight_rgba_even_at_transparent_edges() {
        let mut frame = Frame::default();
        let pixels = Pixels::new();
        let mut damage = vec![];
        let data = [64, 1, 128, 128, 30, 40, 50, 0, 0, 1, 2, 1, 21, 32, 43, 255];
        assert!(frame.capture((4, 1), 16, &data, &mut damage));
        frame.convert(&damage, false);
        frame.publish(&pixels, &damage);
        assert_eq!(
            pixels.rgba(),
            [
                255, 2, 128, 128, 0, 0, 0, 0, 255, 255, 0, 1, 43, 32, 21, 255
            ]
        );
    }

    #[test]
    fn only_damaged_texels_change_until_resize() {
        let mut frame = Frame::default();
        let pixels = Pixels::new();
        let mut send = |w, data: &[u8], mut damage: Vec<_>| {
            if frame.capture((w, 2), 16, data, &mut damage) {
                frame.convert(&damage, true);
                frame.publish(&pixels, &damage);
            }
        };
        send(3, &[1; 32], vec![]);
        let mut changed = [9; 32];
        changed[20..24].copy_from_slice(&[4, 5, 6, 0]);
        send(
            3,
            &changed,
            vec![[2, 0, u32::MAX, 1], [1, 1, 1, 3], [7, 1, 3, 3]],
        );
        let mut expected = [1, 1, 1, 255].repeat(6);
        expected[8..12].copy_from_slice(&[9, 9, 9, 255]);
        expected[16..20].copy_from_slice(&[6, 5, 4, 255]);
        assert_eq!(pixels.rgba(), expected);
        send(3, &[2; 22], vec![[0, 0, 3, 2]]);
        assert_eq!(pixels.rgba(), expected);
        send(2, &[7; 32], vec![[0, 0, 1, 1]]);
        assert_eq!(pixels.rgba(), [7, 7, 7, 255].repeat(4));
    }
}
