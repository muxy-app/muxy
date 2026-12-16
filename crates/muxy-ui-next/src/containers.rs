use rune::{Cursor, El, Key, Phase, Tx, col, el};
use rune_kit::{Divider, Kit, ScrollBar, ScrollBarStyle, shell::Toolbar};

use crate::{Text, theme::Metrics};

fn header(k: &Kit, title: &str, style: Text, actions: El) -> El {
    let heading = style.truncated(k, title).role("heading");
    Toolbar::new()
        .label(title)
        .leading(heading.shrink().min_w(0.0))
        .trailing(actions)
        .build(k)
        .no_window_drag()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelPlacement {
    Right,
    Bottom,
    Floating { x: f32, y: f32 },
}

#[derive(Clone, Copy, Debug)]
pub struct Panel {
    pub placement: PanelPlacement,
    pub size: [f32; 2],
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl Panel {
    fn clamp(self, size: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| size[i].min(self.max[i]).max(self.min[i]))
    }

    pub fn build<S: 'static>(
        self,
        k: &Kit,
        title: &str,
        actions: El,
        body: El,
        resize: impl Fn(&mut S, [f32; 2], bool, &mut Tx) + Clone + 'static,
    ) -> El {
        use PanelPlacement::{Bottom, Floating, Right};

        let m = k.ext::<Metrics>();
        let [w, h] = self.clamp(self.size);
        let frame = col()
            .role("region")
            .label(title)
            .hit()
            .clip_soft(0.0)
            .instant_changes()
            .fill(k.c.layer_01)
            .border(m.stroke(), k.c.border_muted)
            .child(header(k, title, Text::Title, actions))
            .child(Divider::horizontal().build(k))
            .child(body);
        let edge = Some(0.0);
        let grip = el()
            .key("resize")
            .hover(k.c.border_strong)
            .press(k.c.border_focus);
        let (frame, grip) = match self.placement {
            Right => (
                frame.w(w).h_full(),
                grip.pin(edge, edge, None, edge)
                    .orientation(rune::Orientation::Vertical)
                    .w(m.space_6())
                    .cursor(Cursor::ResizeEw),
            ),
            Bottom => (
                frame.w_full().h(h),
                grip.pin(edge, edge, edge, None)
                    .orientation(rune::Orientation::Horizontal)
                    .h(m.space_6())
                    .cursor(Cursor::ResizeNs),
            ),
            Floating { x, y } => (
                k.elevate(
                    frame
                        .absolute(x, y)
                        .size(w, h)
                        .radius(k.radius.lg)
                        .clip_rounded(k.radius.lg),
                    &k.elevation.floating,
                ),
                grip.pin(None, None, edge, edge)
                    .size(m.space_12(), m.space_12())
                    .cursor(Cursor::ResizeNwse),
            ),
        };
        let by = move |[w, h]: [f32; 2], dx, dy| {
            self.clamp(match self.placement {
                Right => [w - dx, h],
                Bottom => [w, h - dy],
                Floating { .. } => [w + dx, h + dy],
            })
        };
        let step = m.space_8();
        let drag = resize.clone();
        let grip = grip
            .role("separator")
            .focusable(true)
            .label(crate::tr!("Resize %@", title))
            .tab_always(true)
            .focus_ring(m.focus_width(), -m.focus_width(), k.c.border_focus)
            .on_drag(move |s, d, tx| {
                if d.phase == Phase::Down {
                    d.set_data_xy([w, h]);
                    return;
                }
                let size = if d.cancelled() {
                    d.data_xy()
                } else {
                    by(d.data_xy(), d.dx, d.dy)
                };
                drag(s, size, d.phase == Phase::Up, tx);
            })
            .on_key(move |s, ev, tx| {
                let (dx, dy) = match ev.key {
                    Key::Left if self.placement != Bottom => (-step, 0.0),
                    Key::Right if self.placement != Bottom => (step, 0.0),
                    Key::Up if self.placement != Right => (0.0, -step),
                    Key::Down if self.placement != Right => (0.0, step),
                    _ => return false,
                };
                resize(s, by([w, h], dx, dy), true, tx);
                true
            });
        frame.child(grip)
    }
}

pub fn card(k: &Kit, name: &str, body: El) -> El {
    rune_kit::Card::new()
        .accent(k.c.border_strong)
        .child(body)
        .build(k)
        .label(name)
        .fill(k.c.layer_01)
        .border(k.ext::<Metrics>().stroke(), k.c.border_muted)
}

pub fn section(k: &Kit, title: &str, body: El) -> El {
    col()
        .role("group")
        .label(title)
        .w_full()
        .gap(k.ext::<Metrics>().space_16())
        .child(Text::Heading.truncated(k, title).role("heading"))
        .child(body)
}

pub fn page(k: &Kit, title: &str, actions: El, body: El) -> El {
    col()
        .role("region")
        .label(title)
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .fill(k.c.bg_base)
        .child(header(k, title, Text::Heading, actions))
        .child(Divider::horizontal().build(k))
        .child(body)
}

pub fn scrollbar(k: &Kit) -> ScrollBarStyle {
    use crate::motion::{QUICK, SCROLL_REVEAL};
    let m = k.ext::<Metrics>();
    ScrollBarStyle::scroll_view(k)
        .scroll_only()
        .thumb_only()
        .thumb(k.c.text_faint)
        .thumb_hover(k.c.text_muted)
        .width(m.scrollbar_width())
        .hover_width(m.scrollbar_width())
        .min_thumb(m.space_24())
        .track_inset(m.space_8())
        .hold(SCROLL_REVEAL)
        .fade(QUICK, QUICK)
}

pub(crate) fn viewport(key: &str, name: &str, body: El) -> El {
    col()
        .key(key)
        .label(name)
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(body)
}

pub fn scroll_area(k: &Kit, key: &str, name: &str, body: El) -> El {
    let width = k.ext::<Metrics>().focus_width();
    viewport(key, name, body)
        .role("region")
        .focusable(true)
        .tab_always(true)
        .focus_ring(width, -width, k.c.border_focus)
        .scroll_bar_styled(scrollbar(k))
}
