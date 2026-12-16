use rune::{Cx, El, Side, Transition, Tx, memo};
use rune_kit::{Kit, Placement};

use crate::{motion::Token, theme::Metrics};

mod dialog;
pub use dialog::{Dialog, DialogAnswer, DialogButton, DialogState, DialogStyle};
mod menu;
mod toast;
pub use menu::{Menu, MenuEntry, MenuItem, MenuMark, MenuState, in_window_popup_menus};
pub use toast::{Toast, ToastRegion};

#[cfg(test)]
mod tests;

pub struct OverlayStack<'a, S: 'static> {
    k: &'a Kit,
    cx: &'a Cx<S>,
    layer: Vec<El>,
}

pub struct Popover<'a> {
    pub name: &'a str,
    pub placement: Placement,
    pub boundary: Option<&'a str>,
    pub width: Option<f32>,
    pub body: El,
}

impl<'a, S: 'static> OverlayStack<'a, S> {
    pub fn new(k: &'a Kit, cx: &'a Cx<S>) -> Self {
        Self {
            k,
            cx,
            layer: Vec::new(),
        }
    }

    pub fn mount(self, root: El) -> El {
        root.children(self.layer)
    }

    fn floating(&mut self, surface: El, side: Side) {
        let m = self.k.ext::<Metrics>();
        let side = surface
            .key_ref()
            .and_then(memo::anchor_placement)
            .map_or(side, |p| p.0);
        let d = m.space_4();
        let (x, y) = match side {
            Side::Bottom => (0.0, d),
            Side::Top => (0.0, -d),
            Side::Left => (-d, 0.0),
            Side::Right => (d, 0.0),
        };
        let transition = Transition::offset(x, y).combined(Transition::opacity());
        let surface = surface.anchored_margin(m.space_8()).transition(transition);
        self.layer.push(Token::Standard.apply(surface, self.cx));
    }

    pub fn popover(
        &mut self,
        key: &str,
        trigger: El,
        open: Option<Popover<'_>>,
        close: impl Fn(&mut S, &mut Tx) + Clone + 'static,
    ) -> El {
        let trigger = trigger
            .key(key)
            .press_on_return()
            .tab_always(true)
            .expanded(open.is_some())
            .has_popup(rune::HasPopup::Dialog);
        let Some(p) = open else { return trigger };
        let m = self.k.ext::<Metrics>();
        let mut popup = rune_kit::Popover::new(key)
            .anchor_key(key)
            .label(p.name)
            .placement(p.placement)
            .gutter(m.space_4())
            .padding(m.space_12())
            .open(true)
            .child(p.body);
        if let Some(width) = p.width {
            popup = popup.width(width);
        }
        if let Some(boundary) = p.boundary {
            popup = popup.boundary(boundary);
        }
        popup.build_overlay(self.k, &mut self.layer);
        if let Some(surface) = self.layer.pop() {
            self.floating(surface.modal_tx(true, close.clone()), p.placement.split().0);
        }
        trigger.on_unmount(close)
    }
}

impl<S> std::fmt::Debug for OverlayStack<'_, S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OverlayStack")
            .field("elements", &self.layer.len())
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Popover<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Popover")
            .field("name", &self.name)
            .field("placement", &self.placement)
            .field("boundary", &self.boundary)
            .finish_non_exhaustive()
    }
}
