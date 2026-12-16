use muxy_client::RunGrid;
use muxy_ui_next::motion::SCROLL_TIME;

use super::{Damage, Row, Rows};

#[derive(Default)]
pub(super) struct Slide {
    started: f64,
    from: f64,
    pub shift: f32,
    pub(super) outgoing: Vec<Row>,
}

impl Slide {
    fn remaining(&self, now: f64) -> f64 {
        let progress = ((now - self.started) / f64::from(SCROLL_TIME)).clamp(0.0, 1.0);
        self.from * (1.0 - progress).powi(3)
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(super) fn update(&mut self, old: &Rows, grid: &RunGrid, damage: &Damage, now: Option<f64>) {
        let Some(now) = now.filter(|_| !matches!(damage, Damage::All)) else {
            *self = Self::default();
            return;
        };
        let mut lag = self.remaining(now);
        if let Damage::Growth(hint) = damage {
            let Some(count) = shift(&old.0, grid, *hint) else {
                *self = Self::default();
                return;
            };
            if lag == 0.0 {
                self.outgoing.clear();
            }
            self.outgoing.extend_from_slice(&old.0[..count]);
            self.started = now;
            lag = (lag + f64::from(u16::try_from(count).unwrap_or_default())).min(4.0);
            self.from = lag;
        }
        self.shift = lag as f32;
        let remove = self
            .outgoing
            .len()
            .saturating_sub(self.shift.ceil() as usize);
        self.outgoing.drain(..remove);
    }

    pub(super) fn rows(&self, rows: &Rows) -> Rows {
        Rows(self.outgoing.iter().chain(&rows.0).cloned().collect())
    }
}

fn shift(before: &[Row], grid: &RunGrid, hint: u64) -> Option<usize> {
    let n = before.len();
    let limit = n / 2;
    let hint = usize::try_from(hint).ok()?;
    if grid.rows.len() != n || n < 4 || hint > limit {
        return None;
    }
    let mismatches = |rows| {
        let mut changed = 0;
        let mut solid = 0;
        for (row, next) in before[rows..].iter().zip(&grid.rows) {
            if *row.runs != **next {
                changed += 1;
                if changed > 2 {
                    return None;
                }
            } else if next.iter().any(|r| !r.text.trim().is_empty()) {
                solid += 1;
            }
        }
        (solid * 2 >= n - rows).then_some((changed, rows))
    };
    if hint > 0 && mismatches(hint).is_some() {
        return Some(hint);
    }
    (1..=limit)
        .filter_map(mismatches)
        .min()
        .map(|(_, rows)| rows)
}
