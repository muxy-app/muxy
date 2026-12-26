use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyView, App, AppContext, Empty, FontWeight, SharedString, Window, px};

use crate::components::Tooltip;
use crate::{Measure, Style};

#[derive(Clone, Debug, Default)]
pub struct Truncation(Rc<Cell<bool>>);

impl Truncation {
    pub fn set(&self, cut: bool) {
        self.0.set(cut);
    }

    #[must_use]
    pub fn is_cut(&self) -> bool {
        self.0.get()
    }

    #[must_use]
    pub fn is_shared(&self) -> bool {
        Rc::strong_count(&self.0) > 1
    }

    #[track_caller]
    pub fn watch(&self, style: &Style, text: impl Into<SharedString>) -> Measure {
        self.watch_parts(style, vec![(text.into(), None)])
    }

    #[track_caller]
    pub fn watch_parts(
        &self,
        style: &Style,
        parts: Vec<(SharedString, Option<FontWeight>)>,
    ) -> Measure {
        let cut = self.0.clone();
        Measure::during_layout(style, move |bounds, window, _| {
            let style = window.text_style();
            let size = style.font_size.to_pixels(window.rem_size());
            let mut text = String::new();
            let mut runs = Vec::new();
            for (part, weight) in parts.into_iter().filter(|(part, _)| !part.is_empty()) {
                let part = part.replace('\n', " ");
                let mut run = style.to_run(part.len());
                run.font.weight = weight.unwrap_or(run.font.weight);
                runs.push(run);
                text.push_str(&part);
            }
            let line = window
                .text_system()
                .shape_line(text.into(), size, &runs, None);
            cut.set(line.width > bounds.size.width + px(0.5));
        })
    }

    pub fn tooltip(
        &self,
        text: SharedString,
        style: &Style,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static + use<> {
        let cut = self.0.clone();
        let tooltip = Tooltip::themed(text, &style.theme);
        move |_, cx| {
            if cut.get() {
                cx.new(|_| tooltip.clone()).into()
            } else {
                cx.new(|_| Empty).into()
            }
        }
    }
}
