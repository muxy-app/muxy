use std::time::Duration;

use rune::{Edge, Transition, Tx, row};
use rune_kit::{ToastEvent, ToastStack};

use super::OverlayStack;
use crate::{Button, ButtonKind, Size, Status, motion::Token, theme::Metrics, tr};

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
        self.0.step(ToastEvent::Shown {
            key: key.into(),
            secs: toast.timeout.map(|duration| duration.as_secs_f64()),
            options: toast,
            now: tx.clock(),
        });
        tx.animated();
        self.schedule(tx);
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

impl<S: 'static> OverlayStack<'_, S> {
    pub fn toasts(
        &mut self,
        notices: &ToastRegion,
        access: impl Fn(&mut S) -> &mut ToastRegion + Copy + 'static,
        action: impl Fn(&mut S, &str, &mut Tx) + Clone + 'static,
    ) {
        let k = self.k;
        let m = k.ext::<Metrics>();
        let inset = Some(m.space_16());
        let mut region = rune_kit::ToastRegion::new()
            .pin(None, None, inset, inset)
            .gap(m.space_8());
        for entry in notices.0.entries() {
            let toast = &entry.options;
            let key = entry.key.clone();
            let button = |kind, label: &str| {
                Button::new(kind, label)
                    .size(Size::Compact)
                    .build(k)
                    .tab_always(true)
                    .press_on_return()
            };
            let mut footer = row().justify_end().gap(m.space_8()).flex_wrap().child(
                button(ButtonKind::Ghost, &tr!("Dismiss"))
                    .on_press(move |s: &mut S, tx: &mut Tx| access(s).dismiss(&key, tx)),
            );
            if let Some(label) = &toast.action {
                let key = entry.key.clone();
                let action = action.clone();
                footer.push_child(button(ButtonKind::Secondary, label).on_press(
                    move |s: &mut S, tx: &mut Tx| {
                        access(s).dismiss(&key, tx);
                        action(s, &key, tx);
                    },
                ));
            }
            let role = if toast.status == Status::Danger {
                "alert"
            } else {
                "status"
            };
            let surface = rune_kit::Toast::new(format!("notice-{}", entry.id), &toast.title)
                .width(m.notice_width())
                .wrap_title(true)
                .role(role)
                .lead(toast.status.dot(k, self.cx))
                .description(&toast.message)
                .child(footer)
                .build(k)
                .padding(m.space_12())
                .gap(m.space_8())
                .radius(k.radius.lg)
                .border(m.stroke(), k.c.border_base)
                .transition(Transition::move_edge(Edge::Bottom));
            region = region.toast(Token::Standard.apply(surface, self.cx));
        }
        self.layer.push(
            region
                .build(k)
                .on_hover_change(move |s: &mut S, inside, tx| {
                    access(s).hold(inside || tx.focus_within("toast-region"), tx);
                })
                .on_focus_within_change(move |s: &mut S, inside, tx| {
                    access(s).hold(inside || tx.is_hovered("toast-region"), tx);
                }),
        );
    }
}
