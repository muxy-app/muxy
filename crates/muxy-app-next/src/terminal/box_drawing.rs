use rune::{LineCap, Path, Shape};

use super::{Glyph, QUARTER_CIRCLE_CONTROL};

impl Glyph {
    pub(super) fn box_drawing(&self, mut shape: Shape, cp: u32) -> Shape {
        let index = usize::try_from(cp - 0x2500).unwrap_or_default();
        let [left, right, up, down, dash] = STROKES[index].map(|n| n - b'0');
        if (0x256d..=0x2570).contains(&cp) {
            return self.rounded(shape, right != 0, down != 0);
        }
        if (0x2571..=0x2573).contains(&cp) {
            for (code, y) in [(0x2572, self.h), (0x2571, 0.0)] {
                if cp != code {
                    shape = shape.segment(
                        self.point(0.0, y),
                        self.point(self.w, self.h - y),
                        self.px,
                        LineCap::Butt,
                        self.fg,
                    );
                }
            }
            return shape;
        }
        shape = self.axis(shape, true, [left, right, up, down], dash);
        self.axis(shape, false, [up, down, left, right], dash)
    }

    fn rounded(&self, shape: Shape, right: bool, down: bool) -> Shape {
        let x = (self.w / 2.0).floor() + 0.5;
        let y = (self.h / 2.0).floor() + 0.5;
        let end_x = if right { self.w } else { 0.0 };
        let end_y = if down { self.h } else { 0.0 };
        let r = (end_x - x).abs().min((end_y - y).abs());
        let dx = if right { r } else { -r };
        let dy = if down { r } else { -r };
        let path = Path::new()
            .move_to(self.point(end_x, y))
            .line_to(self.point(x + dx, y))
            .cubic_to(
                self.point(x + dx * (1.0 - QUARTER_CIRCLE_CONTROL), y),
                self.point(x, y + dy * (1.0 - QUARTER_CIRCLE_CONTROL)),
                self.point(x, y + dy),
            )
            .line_to(self.point(x, end_y));
        shape.stroke_path(&path, self.px, LineCap::Butt, self.fg)
    }

    fn axis(
        &self,
        mut shape: Shape,
        horizontal: bool,
        [start_weight, end_weight, before, after]: [u8; 4],
        dash: u8,
    ) -> Shape {
        let (length, breadth) = if horizontal {
            (self.w, self.h)
        } else {
            (self.h, self.w)
        };
        let center = (length / 2.0).floor();
        let bends = (before == 3 || after == 3) && (start_weight == 3 || end_weight == 3);
        let through = start_weight == end_weight && !bends;
        for (first, weight) in [(true, start_weight), (false, end_weight)] {
            if weight == 0 || (through && !first) {
                continue;
            }
            let thickness = if weight == 2 { 2.0 } else { 1.0 };
            let offsets: &[f32] = if weight == 3 { &[-1.0, 1.0] } else { &[0.0] };
            for &offset in offsets {
                let cross = ((breadth - thickness) / 2.0).round() + offset;
                let segment = |shape, start, end| {
                    let pos = cross.max(0.0);
                    let size = (cross + thickness).min(breadth) - pos;
                    if horizontal {
                        self.rect(shape, start, pos, end - start, size)
                    } else {
                        self.rect(shape, pos, start, size, end - start)
                    }
                };
                if dash > 0 {
                    let part = length / f32::from(dash);
                    for i in 0..dash {
                        let start = f32::from(i) * part;
                        shape = segment(shape, start.round(), (start + part * 0.65).round());
                    }
                    continue;
                }
                if through {
                    shape = segment(shape, 0.0, length);
                    continue;
                }
                let (low, high) = if bends {
                    let inner = if offset < 0.0 {
                        before == 3
                    } else {
                        after == 3
                    };
                    let turn = center + if first == inner { -1.0 } else { 1.0 };
                    (turn, turn + 1.0)
                } else if before == 2 || after == 2 {
                    let edge = (length / 2.0).round() - 1.0;
                    (edge, edge + 2.0)
                } else {
                    (center, center + 1.0)
                };
                let (start, end) = if first {
                    (0.0, high.min(length))
                } else {
                    (low.max(0.0), length)
                };
                shape = segment(shape, start, end);
            }
        }
        shape
    }
}

const STROKES: [[u8; 5]; 128] = [
    *b"11000", *b"22000", *b"00110", *b"00220", *b"11003", *b"22003", *b"00113", *b"00223",
    *b"11004", *b"22004", *b"00114", *b"00224", *b"01010", *b"02010", *b"01020", *b"02020",
    *b"10010", *b"20010", *b"10020", *b"20020", *b"01100", *b"02100", *b"01200", *b"02200",
    *b"10100", *b"20100", *b"10200", *b"20200", *b"01110", *b"02110", *b"01210", *b"01120",
    *b"01220", *b"02210", *b"02120", *b"02220", *b"10110", *b"20110", *b"10210", *b"10120",
    *b"10220", *b"20210", *b"20120", *b"20220", *b"11010", *b"21010", *b"12010", *b"22010",
    *b"11020", *b"21020", *b"12020", *b"22020", *b"11100", *b"21100", *b"12100", *b"22100",
    *b"11200", *b"21200", *b"12200", *b"22200", *b"11110", *b"21110", *b"12110", *b"22110",
    *b"11210", *b"11120", *b"11220", *b"21210", *b"12210", *b"21120", *b"12120", *b"22210",
    *b"22120", *b"21220", *b"12220", *b"22220", *b"11002", *b"22002", *b"00112", *b"00222",
    *b"33000", *b"00330", *b"03010", *b"01030", *b"03030", *b"30010", *b"10030", *b"30030",
    *b"03100", *b"01300", *b"03300", *b"30100", *b"10300", *b"30300", *b"03110", *b"01330",
    *b"03330", *b"30110", *b"10330", *b"30330", *b"33010", *b"11030", *b"33030", *b"33100",
    *b"11300", *b"33300", *b"33110", *b"11330", *b"33330", *b"01010", *b"10010", *b"10100",
    *b"01100", *b"11000", *b"11000", *b"00000", *b"10000", *b"00100", *b"01000", *b"00010",
    *b"20000", *b"00200", *b"02000", *b"00020", *b"12000", *b"00120", *b"21000", *b"00210",
];
