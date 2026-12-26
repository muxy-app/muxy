use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Weak;

use super::{FontOptions, Pixels, Point, Rc, RowRenderer, Run, Style, text_run};

const RECENT_WORDS: usize = 2048;

thread_local! {
    static SHARED: RefCell<Vec<Weak<Words>>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Face {
    bold: bool,
    italic: bool,
    mapping: Option<usize>,
}

pub(super) struct WordGlyph {
    pub index: usize,
    pub position: Point<Pixels>,
    pub font: gpui::FontId,
    pub id: gpui::GlyphId,
    pub emoji: bool,
}

type Shaped = HashMap<Face, HashMap<Box<str>, Rc<[WordGlyph]>>>;

pub(super) struct Words {
    settings: FontOptions,
    font: gpui::Font,
    size: Pixels,
    generations: RefCell<Generations>,
}

#[derive(Default)]
struct Generations {
    recent: Shaped,
    older: Shaped,
    count: usize,
}

impl Words {
    pub(super) fn shared(settings: &FontOptions, font: &gpui::Font, size: Pixels) -> Rc<Self> {
        SHARED.with_borrow_mut(|shared| {
            shared.retain(|words| words.strong_count() > 0);
            if let Some(words) = shared.iter().filter_map(Weak::upgrade).find(|words| {
                words.size == size && words.font == *font && words.settings == *settings
            }) {
                return words;
            }
            let words = Rc::new(Self {
                settings: settings.clone(),
                font: font.clone(),
                size,
                generations: RefCell::default(),
            });
            shared.push(Rc::downgrade(&words));
            words
        })
    }

    pub(super) fn shaped(
        &self,
        text: &str,
        style: Style,
        renderer: &RowRenderer<'_>,
    ) -> Rc<[WordGlyph]> {
        let face = Face {
            bold: style.bold,
            italic: style.italic,
            mapping: renderer.settings.codepoints.iter().rposition(|mapping| {
                text.chars()
                    .any(|ch| (mapping.start..=mapping.end).contains(&u32::from(ch)))
            }),
        };
        let mut generations = self.generations.borrow_mut();
        let Generations {
            recent,
            older,
            count,
        } = &mut *generations;
        if let Some(word) = recent.get(&face).and_then(|words| words.get(text)) {
            return word.clone();
        }
        let word = older
            .get_mut(&face)
            .and_then(|words| words.remove(text))
            .unwrap_or_else(|| shape(text, style, face, renderer));
        if *count == RECENT_WORDS {
            *older = std::mem::take(recent);
            *count = 0;
        }
        *count += 1;
        recent
            .entry(face)
            .or_default()
            .insert(text.into(), word.clone());
        word
    }
}

fn shape(text: &str, style: Style, face: Face, renderer: &RowRenderer<'_>) -> Rc<[WordGlyph]> {
    #[cfg(test)]
    super::SHAPED.set(super::SHAPED.get() + 1);
    let mut font = renderer.face(style).clone();
    if let Some(mapping) = face
        .mapping
        .and_then(|index| renderer.settings.codepoints.get(index))
    {
        font.family = mapping.family.clone();
    }
    let layout = renderer.window.text_system().layout_line(
        text,
        renderer.font_size,
        &[text_run(text.len(), style, 0, &font)],
        None,
    );
    let ascii = text.is_ascii();
    let mut anchors = vec![None; if ascii { text.len() } else { 1 }];
    layout
        .runs
        .iter()
        .flat_map(|run| run.glyphs.iter().map(|glyph| (run.font_id, glyph)))
        .filter_map(|(font, glyph)| {
            let anchor = anchors.get_mut(if ascii { glyph.index } else { 0 })?;
            let anchor = *anchor.get_or_insert(glyph.position.x);
            (!ascii || text.as_bytes().get(glyph.index) != Some(&b' ')).then(|| WordGlyph {
                index: if ascii { glyph.index } else { 0 },
                position: gpui::point(glyph.position.x - anchor, glyph.position.y),
                font,
                id: glyph.id,
                emoji: glyph.is_emoji,
            })
        })
        .collect()
}

pub(super) fn split<'a>(run: &Run<'a>) -> impl Iterator<Item = (usize, &'a str)> {
    let text = run.text;
    let bytes = text.as_bytes();
    let ascii = text.is_ascii();
    let mut next = 0;
    std::iter::from_fn(move || {
        if !ascii {
            return (std::mem::replace(&mut next, text.len()) == 0 && !text.is_empty())
                .then_some((0, text));
        }
        let start = next + bytes.get(next..)?.iter().position(|byte| *byte != b' ')?;
        let end = bytes
            .get(start..)?
            .iter()
            .position(|byte| *byte == b' ')
            .map_or(bytes.len(), |length| start + length);
        next = end;
        let first = start.saturating_sub(1);
        Some((first, text.get(first..(end + 1).min(bytes.len()))?))
    })
}
