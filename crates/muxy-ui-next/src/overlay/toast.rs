use std::time::Duration;

use rune::{El, ScrollSpec, Transition, Tx, col, row, text};
use rune_kit::{ToastEvent, ToastStack};

use super::OverlayStack;
use crate::{Button, ButtonKind, Icon, Kit, Size, Status, motion::Token, theme::Metrics, tr};

#[derive(Debug)]
pub struct Toast {
    pub status: Status,
    pub title: String,
    pub message: String,
    pub action: Option<String>,
    pub timeout: Option<Duration>,
}

#[derive(Debug, Default)]
pub struct ToastRegion(ToastStack<Toast>);

impl ToastRegion {
    pub fn show(&mut self, key: impl Into<String>, toast: Toast, tx: &mut Tx) {
        let timeout = toast.timeout;
        self.insert(key.into(), toast, timeout, tx);
    }

    pub fn show_managed(&mut self, key: &str, toast: Toast, tx: &mut Tx) {
        self.insert(key.into(), toast, None, tx);
    }

    fn insert(&mut self, key: String, toast: Toast, timeout: Option<Duration>, tx: &mut Tx) {
        self.0.step(ToastEvent::Shown {
            key,
            secs: timeout.map(|duration| duration.as_secs_f64()),
            options: toast,
            now: tx.clock(),
        });
        tx.animated();
        self.schedule(tx);
    }

    pub fn get(&self, key: &str) -> Option<&Toast> {
        self.0
            .entries()
            .iter()
            .find(|e| e.key == key)
            .map(|e| &e.options)
    }

    pub fn dismiss(&mut self, key: &str, tx: &mut Tx) {
        if let Some(entry) = self.0.entries().iter().find(|e| e.key == key) {
            self.0.step(ToastEvent::Dismissed {
                id: Some(entry.id),
                now: tx.clock(),
            });
            self.schedule(tx);
        }
    }

    fn schedule(&self, tx: &mut Tx) {
        if let Some(due) = self.0.next_due() {
            tx.wake_at(due);
        }
    }

    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        if self.0.next_due().is_some_and(|due| now >= due) {
            self.0.step(ToastEvent::Tick { now });
            tx.animated();
            self.schedule(tx);
            return true;
        }
        self.schedule(tx);
        false
    }

    fn hold(&mut self, hold: bool, tx: &mut Tx) {
        let now = tx.clock();
        self.0.step(if hold {
            ToastEvent::PointerOver { now }
        } else {
            ToastEvent::PointerLeft { now }
        });
        self.schedule(tx);
    }
}

impl Toast {
    fn headline(&self) -> String {
        let line = self.title.replace(['\r', '\n'], " ");
        if self.status == Status::Warning {
            line.replace('/', "\u{200b}/\u{2060}")
                .replace('-', "-\u{2060}")
        } else {
            line
        }
    }

    fn surface(&self, k: &Kit) -> El {
        let c = k.c;
        let m = k.ext::<Metrics>();
        let problem = matches!(self.status, Status::Warning | Status::Danger);
        let (icon, symbol, ink) = match self.status {
            Status::Warning => (
                Icon::TriangleAlert,
                "exclamationmark.triangle.fill",
                c.warning.icon,
            ),
            Status::Danger => (Icon::OctagonX, "xmark.octagon.fill", c.danger.icon),
            _ => (Icon::CircleCheck, "checkmark.circle.fill", c.success.icon),
        };
        let width = if problem {
            m.toast_problem()
        } else {
            m.toast_text()
        };
        let mut copy = col()
            .shrink()
            .min_w(0.0)
            .gap(m.space_2())
            .max_w(width)
            .child(
                text(self.headline())
                    .font(m.popover_text(k.ty.body))
                    .color(c.text_base)
                    .wrap_anywhere()
                    .max_lines(if problem { 3 } else { 1 }),
            );
        if !self.message.is_empty() {
            let body = text(&self.message)
                .font(m.popover_text(k.caption()))
                .color(c.text_muted)
                .wrap_anywhere();
            copy.push_child(if problem {
                col()
                    .label(&self.title)
                    .max_h(m.toast_scroll())
                    .scroll(ScrollSpec::default())
                    .child(body)
            } else {
                body.max_lines(2)
            });
        }
        let glyph = icon.symbol_glyph(symbol, m.toast_symbol(), ink);
        let card = if problem || !self.message.is_empty() {
            row().items_start()
        } else {
            row().center_y()
        };
        let card = card
            .role(if self.status == Status::Danger {
                "alert"
            } else {
                "status"
            })
            .label(&self.title)
            .max_w_full()
            .px(m.space_14() + m.stroke())
            .py(m.space_8() + m.stroke())
            .gap(m.space_6())
            .fill(c.bg_base)
            .child(glyph)
            .child(copy)
            .transition(Transition::offset(0.0, -m.space_12()).combined(Transition::opacity()));
        if problem {
            card.radius(k.radius.lg).border(m.stroke(), ink)
        } else {
            card.radius(m.radius_full())
                .border(m.stroke(), c.border_base)
        }
    }
}

impl<S: 'static> OverlayStack<'_, S> {
    pub fn toasts(
        &mut self,
        notices: &ToastRegion,
        access: impl Fn(&mut S) -> &mut ToastRegion + Copy + 'static,
        action: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
        dismiss: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
    ) {
        let k = self.k;
        let m = k.ext::<Metrics>();
        if notices.0.entries().is_empty() {
            return;
        }
        let inset = Some(m.space_16());
        let mut region = rune_kit::ToastRegion::new()
            .pin(inset, Some(m.toast_top()), inset, None)
            .gap(m.space_6());
        let priority = |t: &Toast| matches!(t.status, Status::Warning | Status::Danger);
        let entries = notices.0.entries();
        for entry in entries
            .iter()
            .filter(|e| priority(&e.options))
            .chain(entries.iter().filter(|e| !priority(&e.options)))
        {
            let toast = &entry.options;
            let mut surface = toast.surface(k).key(format!("notice-{}", entry.id));
            if let Some(label) = &toast.action {
                let key = entry.key.clone();
                let action = action.clone();
                surface.push_child(
                    Button::new(ButtonKind::Secondary, label)
                        .size(Size::Compact)
                        .build(k)
                        .tab_always(true)
                        .press_on_return()
                        .on_press(move |s: &mut S, tx: &mut Tx| {
                            access(s).dismiss(&key, tx);
                            action(s, &key, tx);
                        }),
                );
            }
            if matches!(toast.status, Status::Warning | Status::Danger) || toast.timeout.is_none() {
                let key = entry.key.clone();
                let dismiss = dismiss.clone();
                surface.push_child(
                    Button::toolbar(k, Icon::X, tr!("Dismiss"), m.control_small(), m.icon_sm())
                        .key(format!("dismiss-{key}"))
                        .on_press(move |s: &mut S, tx: &mut Tx| {
                            access(s).dismiss(&key, tx);
                            dismiss(s, &key, tx);
                        }),
                );
            }
            region = region.toast(Token::Standard.apply(surface, self.cx));
        }
        self.layer.push(
            region
                .build(k)
                .items_center()
                .on_hover_change(move |s: &mut S, inside, tx| {
                    access(s).hold(inside || tx.focus_within("toast-region"), tx);
                })
                .on_focus_within_change(move |s: &mut S, inside, tx| {
                    access(s).hold(inside || tx.is_hovered("toast-region"), tx);
                }),
        );
    }
}

impl<S: 'static> OverlayStack<'_, S> {
    pub fn tip(
        &mut self,
        title: &str,
        message: &str,
        footer: bool,
        actions: [El; 2],
        hover: impl Fn(&mut S, bool, &mut Tx) + 'static,
    ) {
        let k = self.k;
        let m = k.ext::<Metrics>();
        let base = if footer { m.control() } else { 0.0 };
        let bulb = row()
            .size(m.control_small(), m.control_small())
            .center()
            .radius(k.radius.md)
            .fill(k.ext::<crate::theme::Colors>().accent_soft)
            .child(Icon::Lightbulb.glyph(m.icon_xs(), k.c.bg_accent));
        let heading = text(title)
            .font(Metrics::bold(m.space_10()))
            .color(k.c.bg_accent);
        let body = m.popover_text(k.ty.body);
        let trailing_space = text::measure(" ", &[], body, None).0;
        let width = m.card_width().min(self.cx.window_width() - m.space_16());
        let padding = m.space_16() + m.stroke();
        let body_width = width - padding * 2.0 - trailing_space;
        let card = col()
            .key("tip-toast")
            .role("status")
            .label(title)
            .description(message)
            .pin(None, None, Some(m.space_12()), Some(m.space_12() + base))
            .w(width)
            .fill(k.c.bg_base)
            .radius(k.radius.lg)
            .border(m.stroke(), k.c.border_base)
            .gap(m.space_10())
            .px(padding)
            .py(padding)
            .on_hover_change(hover)
            .child(row().center_y().gap(m.space_6()).child(bulb).child(heading))
            .child(
                text(message)
                    .font(body)
                    .max_w(body_width.max(0.0))
                    .color(k.c.text_base)
                    .wrap(),
            )
            .child(
                row()
                    .justify_end()
                    .flex_wrap()
                    .gap(m.space_6())
                    .children(actions),
            )
            .transition(Transition::offset(0.0, m.space_8()).combined(Transition::opacity()));
        self.layer
            .push(Token::Standard.apply(k.elevate(card, &k.elevation.floating), self.cx));
    }
}
