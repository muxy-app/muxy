use std::ops::Range;

use crate::runtime::{self, App, Bounds, Context, Entity, Pixels, Point, Window, point, px, size};
use gpui::{InputHandler, TextRun, UTF16Selection, fill, font, rgb};

use super::{TerminalEvent, TerminalHost};

#[derive(Debug, Default)]
pub struct Composition {
    pub text: String,
    pub selection: Range<usize>,
}

impl Composition {
    fn range(text: &str, range: Range<usize>) -> Range<usize> {
        let start = utf8_offset(text, range.start);
        start..utf8_offset(text, range.end).max(start)
    }

    fn replace(&mut self, range: Option<Range<usize>>, text: &str) -> usize {
        let range = range.map_or(0..self.text.len(), |range| Self::range(&self.text, range));
        let start = self.text[..range.start].encode_utf16().count();
        self.text.replace_range(range, text);
        start
    }
}

fn utf8_offset(text: &str, offset: usize) -> usize {
    let mut utf16 = 0;
    for (index, ch) in text.char_indices() {
        if utf16 >= offset {
            return index;
        }
        utf16 += ch.len_utf16();
    }
    text.len()
}

pub trait TerminalInput: TerminalHost {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = Composition::range(self.ime_text(), range);
        *actual = Some(
            self.ime_text()[..range.start].encode_utf16().count()
                ..self.ime_text()[..range.end].encode_utf16().count(),
        );
        Some(self.ime_text()[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        self.ime_selection().map(|range| UTF16Selection {
            range,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.ime_text().is_empty()).then(|| 0..self.ime_text().encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.event(TerminalEvent::Unmark, cx);
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let marked = !self.ime_text().is_empty();
        let mut composition = Composition {
            text: self.ime_text().into(),
            ..Composition::default()
        };
        composition.replace(range, text);
        self.event(TerminalEvent::Commit(composition.text), cx);
        if marked {
            window.invalidate_character_coordinates();
        }
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(current) = self.ime_selection() else {
            return;
        };
        let mut composition = Composition {
            text: self.ime_text().into(),
            selection: current,
        };
        let start = composition.replace(range, text);
        let length = text.encode_utf16().count();
        composition.selection = selection.map_or(start + length..start + length, |range| {
            start + range.start.min(length)
                ..start + range.end.min(length).max(range.start.min(length))
        });

        self.event(
            TerminalEvent::Composition {
                text: composition.text,
                selection: composition.selection,
            },
            cx,
        );
        window.invalidate_character_coordinates();
    }
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let mut bounds = self.composition_bounds()?;
        let text = self.ime_text().to_owned();
        let start = utf8_offset(&text, range.start);
        let end = utf8_offset(&text, range.end).max(start);
        let prefix = self.composition_width(&text[..start], window);
        let slice = self.composition_width(&text[start..end], window);
        bounds.origin.x += prefix;
        bounds.size.width = if slice > px(0.0) { slice } else { px(1.0) };
        Some(bounds)
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.composition_bounds()?
            .contains(&position)
            .then_some(self.ime_selection().unwrap_or_default().start)
    }
    fn composition_width(&self, text: &str, window: &mut Window) -> Pixels {
        if text.is_empty() {
            return px(0.0);
        }
        let mut base_font = font(
            self.terminal_style()
                .font_families
                .first()
                .map_or_else(|| "Menlo".into(), |family| crate::font::family(family)),
        );
        base_font.fallbacks = Some(gpui::FontFallbacks::from_fonts(
            self.terminal_style()
                .font_families
                .iter()
                .skip(1)
                .map(|family| crate::font::family(family).into())
                .collect(),
        ));
        window
            .text_system()
            .shape_line(
                text.to_owned().into(),
                self.terminal_style().font_size,
                &[TextRun {
                    len: text.len(),
                    font: base_font,
                    color: crate::color::rgb(self.terminal_style().palette.foreground),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                }],
                None,
            )
            .width
    }

    fn composition_bounds(&self) -> Option<Bounds<Pixels>> {
        let (bounds, cell) = self.geometry()?;
        let cursor = self.ime_cursor()?;
        Some(Bounds::new(
            bounds.origin
                + point(
                    cell.width * f32::from(cursor.column),
                    cell.height * f32::from(cursor.row),
                ),
            cell,
        ))
    }
}
impl<H: TerminalHost> TerminalInput for H {}

pub(super) struct Handler<H: TerminalHost> {
    pub view: Entity<H>,
    pub element_bounds: Bounds<Pixels>,
}
impl<H: TerminalHost> InputHandler for Handler<H> {
    fn prefers_ime_for_printable_keys(&mut self, _: &mut Window, _: &mut App) -> bool {
        true
    }

    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection> {
        self.view.update(cx, |view, cx| {
            view.selected_text_range(ignore_disabled_input, window, cx)
        })
    }

    fn marked_text_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        self.view
            .update(cx, |view, cx| view.marked_text_range(window, cx))
    }

    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        self.view.update(cx, |view, cx| {
            view.text_for_range(range_utf16, adjusted_range, window, cx)
        })
    }

    fn replace_text_in_range(
        &mut self,
        replacement_range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.view.update(cx, |view, cx| {
            view.replace_text_in_range(replacement_range, text, window, cx);
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.view.update(cx, |view, cx| {
            view.replace_and_mark_text_in_range(
                range_utf16,
                new_text,
                new_selected_range,
                window,
                cx,
            );
        });
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        self.view
            .update(cx, |view, cx| view.unmark_text(window, cx));
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        self.view.update(cx, |view, cx| {
            view.bounds_for_range(range_utf16, self.element_bounds, window, cx)
        })
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<usize> {
        self.view.update(cx, |view, cx| {
            view.character_index_for_point(point, window, cx)
        })
    }

    fn element_bounds(&mut self, _: &mut Window, _: &mut App) -> Option<Bounds<Pixels>> {
        Some(self.element_bounds)
    }
}

pub(super) fn paint<H: TerminalHost>(view: &Entity<H>, window: &mut Window, cx: &mut App) {
    let (bounds, line, caret_x, foreground, background) = {
        let pane = view.read(cx);
        if pane.ime_text().is_empty() || !pane.focus().is_focused(window) {
            return;
        }
        let Some(mut bounds) = pane.composition_bounds() else {
            return;
        };
        let mut base_font = font(
            pane.terminal_style()
                .font_families
                .first()
                .map_or_else(|| "Menlo".into(), |family| crate::font::family(family)),
        );
        base_font.fallbacks = Some(gpui::FontFallbacks::from_fonts(
            pane.terminal_style()
                .font_families
                .iter()
                .skip(1)
                .map(|family| crate::font::family(family).into())
                .collect(),
        ));
        let foreground = rgb(pane.terminal_style().palette.foreground);
        let background = rgb(pane.terminal_style().palette.background);
        let line = window.text_system().shape_line(
            pane.ime_text().to_owned().into(),
            pane.terminal_style().font_size,
            &[TextRun {
                len: pane.ime_text().len(),
                font: base_font,
                color: foreground.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            }],
            None,
        );
        bounds.size.width = line.width.max(bounds.size.width);
        let caret = utf8_offset(
            pane.ime_text(),
            pane.ime_selection().unwrap_or_default().end,
        );
        let caret_text = pane.ime_text()[..caret].to_owned();
        let caret_x = pane.composition_width(&caret_text, window);
        (bounds, line, caret_x, foreground, background)
    };
    window.paint_quad(fill(bounds, background));
    let _ = line.paint(
        bounds.origin,
        bounds.size.height,
        runtime::TextAlign::Left,
        None,
        window,
        cx,
    );
    window.paint_quad(fill(
        Bounds::new(
            point(bounds.left() + caret_x, bounds.top()),
            size(px(1.5), bounds.size.height),
        ),
        foreground,
    ));
    window.paint_quad(fill(
        Bounds::new(
            point(bounds.left(), bounds.bottom() - px(1.0)),
            size(bounds.size.width, px(1.0)),
        ),
        foreground,
    ));
}
