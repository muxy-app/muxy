use crate::{
    Text,
    theme::{Colors, LIST_THUMB, Metrics},
};
use rune::{Cursor, El, Key, Phase, Tx, col, el};
use rune_kit::{Kit, ScrollBar, ScrollBarStyle};

impl Panel {
    pub fn action(k: &Kit, icon: crate::Icon, label: impl Into<String>, selected: bool) -> El {
        let m = k.ext::<Metrics>();
        let color = if selected {
            k.c.bg_accent
        } else {
            k.c.icon_muted
        };
        let glyph = if icon == crate::Icon::Pin {
            icon.symbol_glyph("pin", m.space_13(), color)
        } else {
            icon.glyph(m.space_13(), color)
        };
        crate::Button::tool(k, label, m.control_medium(), glyph).radius(k.radius.xl)
    }

    pub fn header(k: &Kit, title: &str, icon: Option<crate::Icon>) -> El {
        let m = k.ext::<Metrics>();
        Self::header_with(
            k,
            title,
            icon.map(|i| {
                if i == crate::Icon::Keyboard {
                    i.glyph(m.space_11(), k.c.icon_muted)
                } else {
                    i.sized(m.caption().size, k.c.icon_muted)
                }
            }),
        )
    }

    pub fn header_with(k: &Kit, title: &str, icon: Option<El>) -> El {
        let m = k.ext::<Metrics>();
        let bar = rune::row()
            .role("toolbar")
            .label(title)
            .no_window_drag()
            .w_full();
        let bar = bar.h(m.panel_header()).pl(m.space_8()).pr(m.space_4());
        let bar = bar.pb(m.stroke()).center_y().gap(m.space_4());
        let bar = bar.border_sides([0., 0., m.stroke(), 0.], k.c.border_base);
        let label = Text::Body
            .truncated(k, title)
            .font(Metrics::semibold(k.ty.body));
        let label = label.role("heading").grow(1.0).shrink().min_w(0.);
        bar.children(icon).child(label)
    }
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
        let bar = Self::header(k, title, None).child(actions);
        self.wrap(k, title, col().h_full().child(bar).child(body), resize)
    }

    pub fn wrap<S: 'static>(
        self,
        k: &Kit,
        title: &str,
        body: El,
        resize: impl Fn(&mut S, [f32; 2], bool, &mut Tx) + Clone + 'static,
    ) -> El {
        use PanelPlacement::{Bottom, Floating, Right};

        let m = k.ext::<Metrics>();
        let [w, h] = self.clamp(self.size);
        let frame = col().role("region").label(title).hit().clip_soft(0.);
        let frame = frame.instant_changes().fill(k.c.bg_base).child(body);
        let edge = Some(0.0);
        let stroke = m.stroke();
        let hit = m.resize_handle_hit_area();
        let vertical = || {
            el().pin(edge, edge, None, edge)
                .w(hit)
                .cursor(Cursor::ResizeEw)
                .orientation(rune::Orientation::Vertical)
        };
        let horizontal = || {
            el().pin(edge, edge, edge, None)
                .h(hit)
                .cursor(Cursor::ResizeNs)
                .orientation(rune::Orientation::Horizontal)
        };
        let step = m.space_8();
        let grip = |key: &str, grip: El, [x, y]: [f32; 2]| {
            let resize = resize.clone();
            let by = move |[w, h]: [f32; 2], dx, dy| self.clamp([w + dx * x, h + dy * y]);
            let grip = grip.key(key);
            let drag = resize.clone();
            grip.role("separator")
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
                        Key::Left if x != 0. => (-step, 0.0),
                        Key::Right if x != 0. => (step, 0.0),
                        Key::Up if y != 0. => (0.0, -step),
                        Key::Down if y != 0. => (0.0, step),
                        _ => return false,
                    };
                    resize(s, by([w, h], dx, dy), true, tx);
                    true
                })
        };
        match self.placement {
            Right => frame
                .w(w + stroke)
                .h_full()
                .pl(stroke)
                .border_sides([0., 0., 0., stroke], k.c.border_base)
                .child(grip("resize", vertical(), [-1., 0.])),
            Bottom => frame
                .w_full()
                .h(h + stroke)
                .pt(stroke)
                .border_sides([stroke, 0., 0., 0.], k.c.border_base)
                .child(grip("resize", horizontal(), [0., -1.])),
            Floating { x, y } => {
                let frame = frame
                    .border(stroke, k.c.border_base)
                    .absolute(x, y)
                    .size(w, h)
                    .radius(k.radius.xl)
                    .clip_rounded(k.radius.xl);
                k.elevate(frame, &k.elevation.floating)
                    .child(grip("resize-leading", vertical(), [-2., 0.]))
                    .child(grip(
                        "resize-trailing",
                        vertical().pin(None, edge, edge, edge),
                        [2., 0.],
                    ))
                    .child(grip(
                        "resize-bottom",
                        horizontal().pin(edge, None, edge, edge),
                        [0., 2.],
                    ))
            }
        }
    }
}

pub fn card(k: &Kit, name: &str, body: El) -> El {
    let m = k.ext::<Metrics>();
    col()
        .role("group")
        .label(name)
        .padding(m.space_12())
        .gap(m.space_8())
        .fill(k.ext::<Colors>().surface)
        .radius(k.radius.lg)
        .border(m.stroke(), k.c.border_base)
        .hover_border(k.c.bg_accent)
        .focus_visible_within_ring(m.stroke(), -m.stroke(), k.c.bg_accent)
        .child(body)
}

pub fn section(k: &Kit, title: &str, body: El) -> El {
    let m = k.ext::<Metrics>();
    let heading = Text::Body
        .truncated(k, title)
        .font(m.form_text(k.ty.body))
        .role("heading")
        .color(k.c.text_muted)
        .pt(m.space_20())
        .pb(m.space_12() + m.stroke())
        .border_sides([0.0, 0.0, m.stroke(), 0.0], k.c.border_base);
    col()
        .role("group")
        .label(title)
        .w_full()
        .child(heading)
        .child(body)
}

pub fn page(k: &Kit, title: &str, actions: El, body: El) -> El {
    page_with_layout(k, title, actions, body, false)
}

pub fn page_with_layout(k: &Kit, title: &str, actions: El, body: El, compact: bool) -> El {
    let m = k.ext::<Metrics>();
    let tag = Text::Heading
        .truncated(k, title)
        .role("heading")
        .font(m.headline())
        .py(m.space_4())
        .px(m.space_7())
        .radius(k.radius.sm)
        .color(k.c.text_accent)
        .fill(k.ext::<Colors>().accent_soft);
    let bar = rune::row()
        .role("toolbar")
        .label(title)
        .h(m.page_header())
        .gap(m.space_12())
        .center_y()
        .child(tag.shrink())
        .child(el().grow(1.0))
        .child(actions);
    col()
        .role("region")
        .label(title)
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .px(if compact { m.space_20() } else { m.space_32() })
        .child(bar)
        .child(body)
}

pub fn settings_scrollbar(k: &Kit) -> ScrollBarStyle {
    let m = k.ext::<Metrics>();
    let ink = k.c.text_base.alpha(LIST_THUMB);
    ScrollBarStyle::menu_scroll(ink, ink)
        .always_visible()
        .webkit_parts(m.space_10(), m.space_2(), m.space_8())
        .track_offset(
            m.settings_scroll_top() - m.page_header() - m.space_10(),
            m.space_3(),
        )
        .min_thumb(m.space_24())
        .thumb_press(ink)
}

pub fn scrollbar(k: &Kit) -> ScrollBarStyle {
    use crate::motion::SCROLL_REVEAL;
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
        .fade(rune::Curve::Instant, rune::Curve::Instant)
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

#[derive(Clone, Copy, Debug)]
pub struct FloatingPanel {
    pub frame: [f32; 4],
    pub area: [f32; 2],
    pub minimum: [f32; 2],
}

impl FloatingPanel {
    #[must_use]
    pub fn bounded(self) -> Self {
        self.limited(self.area)
    }

    #[must_use]
    pub fn limited(mut self, max: [f32; 2]) -> Self {
        for (i, cap) in max.into_iter().enumerate() {
            let extent = self.frame[i + 2];
            let n = if extent.is_finite() {
                extent
            } else {
                self.minimum[i]
            };
            let n = n.clamp(self.minimum[i], cap.min(self.area[i]).max(self.minimum[i]));
            self.frame[i + 2] = n;
            self.frame[i] = self.frame[i].max(0.).min((self.area[i] - n).max(0.));
        }
        self
    }

    pub fn drag(self, d: &mut rune::Drag, edges: [i8; 2], scale: f32) -> [f32; 4] {
        self.drag_limited(d, edges, scale, self.area)
    }

    pub fn drag_limited(
        self,
        d: &mut rune::Drag,
        edges: [i8; 2],
        scale: f32,
        max: [f32; 2],
    ) -> [f32; 4] {
        if d.phase == Phase::Down {
            d.set_data_rect(self.frame);
        }
        let mut r = d.data_rect();
        if d.cancelled() {
            return r;
        }
        for (i, cap) in max.into_iter().enumerate() {
            let delta = [d.dx, d.dy][i] / scale;
            let end = r[i] + r[i + 2];
            let limit = cap.max(self.minimum[i]);
            if edges == [0, 0] {
                r[i] = (r[i] + delta).clamp(0.0, (self.area[i] - r[i + 2]).max(0.0));
            } else if edges[i] < 0 {
                r[i] = (r[i] + delta)
                    .max(end - limit)
                    .max(0.)
                    .min((end - self.minimum[i]).max(0.));
                r[i + 2] = end - r[i];
            } else if edges[i] > 0 {
                r[i + 2] = (r[i + 2] + delta).clamp(
                    self.minimum[i],
                    (self.area[i] - r[i]).min(limit).max(self.minimum[i]),
                );
            }
        }
        r
    }

    pub fn build<S: 'static>(
        self,
        k: &Kit,
        key: &str,
        body: El,
        resize: impl Fn(&mut S, &mut rune::Drag, [i8; 2], &mut Tx) + Copy + 'static,
    ) -> El {
        let m = k.ext::<Metrics>();
        let [x, y, width, height] = self.frame.map(|v| m.scaled(v));
        let frame = col()
            .key(key)
            .absolute(x, y)
            .size(width, height)
            .hit()
            .fill(k.c.bg_base);
        let frame = Self::framed(k, frame).child(body);
        Self::grips(k, key, frame, [width, height], resize)
    }

    pub fn framed(k: &Kit, frame: El) -> El {
        let stroke = k.ext::<Metrics>().stroke();
        let frame = frame
            .padding(stroke)
            .instant_changes()
            .border(stroke, k.c.border_base)
            .radius(k.radius.xl)
            .clip_rounded(k.radius.xl);
        k.elevate(frame, &k.elevation.floating)
    }

    pub fn grips<S: 'static>(
        k: &Kit,
        key: &str,
        mut frame: El,
        [panel_w, panel_h]: [f32; 2],
        resize: impl Fn(&mut S, &mut rune::Drag, [i8; 2], &mut Tx) + Copy + 'static,
    ) -> El {
        let m = k.ext::<Metrics>();
        for a in -1..=1 {
            for b in -1..=1 {
                let cursor = match (a, b) {
                    (0, 0) => continue,
                    (_, 0) => Cursor::ResizeEw,
                    (0, _) => Cursor::ResizeNs,
                    _ if a == b => Cursor::ResizeNwse,
                    _ => Cursor::ResizeNesw,
                };
                let hit = if a * b == 0 {
                    m.space_6()
                } else {
                    m.space_12()
                };
                let edge = |n: f32, side| match side {
                    -1 => (0.0, hit),
                    1 => (n - hit, hit),
                    _ => (m.space_12(), (n - m.space_24()).max(0.0)),
                };
                let (x, width) = edge(panel_w, a);
                let (y, height) = edge(panel_h, b);
                frame.push_child(
                    el().key(format!("{key}-{a}-{b}"))
                        .absolute(x, y)
                        .size(width, height)
                        .cursor(cursor)
                        .focusable(false)
                        .on_drag(move |s, d, tx| resize(s, d, [a, b], tx)),
                );
            }
        }
        frame
    }
}

#[test]
fn restored_floats_recover_from_corrupt_sizes_and_smaller_windows() {
    let fit = |frame| {
        FloatingPanel {
            frame,
            area: [300., 80.],
            minimum: [80., 90.],
        }
        .bounded()
        .frame
    };
    assert_eq!(
        fit([f32::NAN, 15., f32::INFINITY, f32::NAN]),
        [0., 0., 80., 90.]
    );
    assert_eq!(fit([190., 15., 150., 110.]), [150., 0., 150., 90.]);
    assert_eq!(fit([10., 10., 310., 10.]), [0., 0., 300., 90.]);
}
