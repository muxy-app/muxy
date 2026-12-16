use muxy_app_core::{Axis, Branch, Layout};
use rune::{Cursor, Orientation, Phase, el};

use super::{Cx, Desktop, El, Kit, Metrics, Msg, TabCmd, Win, dispatch, tr};
use crate::state::tabs::SplitOwner;

pub(super) fn tree<L: Copy>(
    root: El,
    owner: SplitOwner,
    layout: &Layout<L>,
    k: &Kit,
    cx: &Cx<Desktop>,
    mut leaf: impl FnMut(L) -> El,
) -> El {
    let key = owner.key();
    let mut root = root.key(key.clone()).w_full().h_full();
    if let Layout::Leaf(id) = layout {
        return root.child(leaf(*id));
    }
    let Some([width, height]) = cx.layout_size(&key) else {
        return root;
    };
    let mut tree = Tree {
        owner,
        scale: cx.env().scale,
        k,
        panes: Vec::new(),
        grips: Vec::new(),
        path: Vec::new(),
    };
    tree.place(layout, [0.0, 0.0, width, height], &mut leaf);
    for child in tree.panes.into_iter().chain(tree.grips) {
        root = root.child(child);
    }
    root
}

struct Tree<'a> {
    owner: SplitOwner,
    scale: f32,
    k: &'a Kit,
    panes: Vec<El>,
    grips: Vec<El>,
    path: Vec<Branch>,
}

impl Tree<'_> {
    fn place<L: Copy>(
        &mut self,
        layout: &Layout<L>,
        bounds: [f32; 4],
        leaf: &mut impl FnMut(L) -> El,
    ) {
        match layout {
            Layout::Leaf(id) => {
                let [x, y, w, h] = bounds;
                self.panes.push(leaf(*id).absolute(x, y).size(w, h));
            }
            Layout::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let i = usize::from(*axis == Axis::Vertical);
                let line = self.k.ext::<Metrics>().stroke().min(bounds[i + 2]);
                let space = bounds[i + 2] - line;
                let cut = ((space * ratio * self.scale).round() / self.scale).clamp(0.0, space);
                let mut a = bounds;
                a[i + 2] = cut;
                let mut b = bounds;
                b[i] += cut + line;
                b[i + 2] = space - cut;
                self.path.push(Branch::First);
                self.place(first, a, leaf);
                self.path.pop();
                self.path.push(Branch::Second);
                self.place(second, b, leaf);
                self.path.pop();
                let mut divider = bounds;
                divider[i] += cut;
                divider[i + 2] = line;
                self.grip(divider, i, *ratio, space.max(1.0));
            }
        }
    }

    fn grip(&mut self, bounds: [f32; 4], axis: usize, ratio: f32, space: f32) {
        let [x, y, w, h] = bounds;
        let metrics = self.k.ext::<Metrics>();
        let mut hit = bounds;
        hit[axis] -= (metrics.resize_handle_hit_area() - hit[axis + 2]) * 0.5;
        hit[axis + 2] = metrics.resize_handle_hit_area();
        let owner = self.owner;
        let path = self.path.clone();
        let key = format!("divider-{}-{path:?}", owner.key());
        let (orientation, cursor) = if axis == 0 {
            (Orientation::Vertical, Cursor::ResizeEw)
        } else {
            (Orientation::Horizontal, Cursor::ResizeNs)
        };
        let [left, top, width, height] = hit;
        let grip = el()
            .key(key)
            .absolute(left, top)
            .size(width, height)
            .role("separator")
            .label(tr!("Resize panes"))
            .orientation(orientation)
            .cursor(cursor)
            .focusable(false)
            .child(
                el().absolute(x - left, y - top)
                    .size(w, h)
                    .fill(self.k.c.border_muted),
            )
            .on_drag(move |d: &mut Desktop, drag, tx| {
                tx.instant();
                match drag.phase {
                    Phase::Down => drag.set_data_xy([ratio, space]),
                    Phase::Move => {
                        let [start, extent] = drag.data_xy();
                        let next = start + [drag.dx, drag.dy][axis] / extent;
                        let cmd = TabCmd::Divider(owner, path.clone(), next);
                        dispatch(d, Msg::Tab(Win::key(tx.window_key()), cmd), tx);
                    }
                    Phase::Up => dispatch(
                        d,
                        Msg::Tab(Win::key(tx.window_key()), TabCmd::EndResize),
                        tx,
                    ),
                }
            });
        self.grips.push(grip);
    }
}
