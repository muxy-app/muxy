mod background;
mod block;
mod box_drawing;
mod cache;
mod decoration;
mod dots;
mod glyph;
pub(super) mod images;
mod layers;
mod padding;
pub(super) mod shade;

use std::{rc::Rc, sync::Arc};

pub(crate) use cache::Rows;

use super::{
    CellAdjustment, CellSize, CellStyle as Style, Counter, CursorShape, FontOptions, FrameRow,
    GridLimits, GridSize as Size, GridSource, PaletteColor, ProfileSpan, TerminalFrame,
    TerminalHost, TerminalLayout, TerminalPalette as Palette, TerminalProfiler, TerminalStyle,
};
use crate::color::rgb;
use crate::runtime::{
    self, App, Bounds, Color, Entity, FontWeight, IntoElement, Pixels, Point, Window, point, px,
    size,
};
use gpui::{
    FontFeatures, FontStyle, LineLayout, Styled, TextRun, WrappedLine, WrappedLineLayout, canvas,
    fill, font,
};

#[derive(Default)]
struct RowPainting {
    lines: Vec<(Point<Pixels>, WrappedLine)>,
    glyphs: Vec<PaintGlyph>,
    shades: Vec<shade::Shade>,
    backgrounds: Vec<(Bounds<Pixels>, Color)>,
    blocks: Vec<(Bounds<Pixels>, Color)>,
    block_layers: layers::QuadLayers,
    paths: layers::Paths,
    decorations: Vec<(Bounds<Pixels>, Color)>,
}

#[derive(Default)]
struct Painting {
    rows: Vec<Rc<RowPainting>>,
    thicken: f32,
    shade_sprites: Vec<shade::Sprite>,
    images: Vec<images::Placement>,
    selections: Vec<(Bounds<Pixels>, Color)>,
    matches: Vec<(Bounds<Pixels>, bool)>,
    decorations: Vec<(Bounds<Pixels>, Color)>,
    cursor: Option<Bounds<Pixels>>,
    cursor_shape: CursorShape,
    cursor_thickness: CellAdjustment,
    cursor_color: Color,
    cursor_text: Color,
    background_opacity: f32,
    cell: runtime::Size<Pixels>,
}

struct PaintGlyph {
    origin: Point<Pixels>,
    row_top: Pixels,
    font: gpui::FontId,
    id: gpui::GlyphId,
    size: Pixels,
    color: Color,
    emoji: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Run<'a> {
    text: &'a str,
    width: u16,
    style: Style,
}

struct Surface {
    layout: padding::Frame,
    padding: Vec<(Bounds<Pixels>, Color)>,
    header: padding::Header,
}

#[allow(
    clippy::too_many_lines,
    reason = "The canvas pairs layout and paint in one closure pair"
)]
pub(super) fn terminal<H: TerminalHost>(view: Entity<H>, palette: &Palette) -> impl IntoElement {
    let palette = *palette;
    let mouse_view = view.clone();
    canvas(
        move |bounds, window, cx| {
            let _span = H::Profiler::span(ProfileSpan::TerminalPrepaint);
            let host = view.read(cx);
            let state = host.terminal_state().clone();
            let (base_font, font_size, cell) = typography(host.terminal_style(), &palette, window);
            let layout = padding::Frame::configured(
                bounds,
                cell,
                host.terminal_style(),
                host.grid_limits(),
                window.scale_factor(),
            );
            let viewport = layout.viewport;
            #[cfg(target_os = "macos")]
            if let Some(native) = state.0.native.borrow().as_ref() {
                let _span = H::Profiler::span(ProfileSpan::NativeScrollSync);
                let metrics = host.scroll_metrics(viewport.rows);
                let line_height = f64::from(f32::from(cell.height));
                native.sync(crate::native_scroll::ScrollGeometry {
                    bounds,
                    content_height: f64::from(f32::from(bounds.size.height))
                        + metrics.scrollable_rows * line_height,
                    from_bottom: metrics.requested_rows * line_height,
                    line_height,
                    revision: metrics.revision,
                    dark: ((palette.background >> 16) & 0xff) * 299
                        + ((palette.background >> 8) & 0xff) * 587
                        + (palette.background & 0xff) * 114
                        < 128_000,
                });
            }
            let now = cx.background_executor().now();
            view.update(cx, |host, cx| {
                host.scrollbar_mut().place(bounds);
                host.prepaint(now, window, cx);
            });
            let mut surface = Surface {
                layout,
                padding: Vec::new(),
                header: padding::Header::default(),
            };
            let host = view.read(cx);
            let frame = host.frame(cell);
            if frame.as_ref().is_some_and(|frame| frame.slide.offset > 0.0) {
                window.request_animation_frame();
            }
            let mut painting = prepare(
                host,
                frame.as_ref(),
                &mut surface,
                cell,
                &base_font,
                font_size,
                window,
            );
            let header_background = surface.header.finish(&palette);
            let measured = TerminalLayout {
                content: layout.content,
                cell,
                viewport,
                physical_cell: physical_cell(cell, window.scale_factor()),
                header_background,
            };
            let images = frame.as_ref().and_then(|frame| {
                prepare_images(
                    frame,
                    layout.content.origin,
                    cell,
                    window.scale_factor(),
                    cx.background_executor().now(),
                )
            });
            let weak = view.downgrade();
            window.defer(cx, move |window, cx| {
                let _ = weak.update(cx, |host, cx| {
                    if super::surface::bound(host, window) {
                        host.layout_changed(measured, cx);
                    }
                });
            });
            {
                let shades: Vec<_> = painting
                    .rows
                    .iter()
                    .flat_map(|row| row.shades.iter().copied())
                    .collect();
                let mut textures = state.0.shades.borrow_mut();
                painting.shade_sprites =
                    textures.prepare(&shades, layout.content, window.scale_factor());
                for image in textures.retired() {
                    cx.drop_image(image, Some(window));
                }
            }
            if let Some(prepared) = images {
                painting.images = prepared.placements;
                for image in state.0.images.borrow_mut().retired() {
                    cx.drop_image(image, Some(window));
                }
                view.update(cx, |host, cx| {
                    state.animate(prepared.next, cx);
                    super::TerminalState::convert(prepared.conversions, cx);
                    for (image, keys) in prepared.wanted {
                        host.event(super::TerminalEvent::RequestFrames { image, keys }, cx);
                    }
                });
            }
            let scrollbar = super::scrollbar::thumb(view.read(cx), cx.background_executor().now());
            (painting, layout, surface.padding, scrollbar)
        },
        move |bounds, (painting, frame, padding, scrollbar), window, cx| {
            let _span = H::Profiler::span(ProfileSpan::TerminalPaint);
            super::surface::paint(&mouse_view, frame.content, window, cx);
            if mouse_view
                .read(cx)
                .terminal_style()
                .background_opacity_cells
            {
                let clip = frame.grid.intersect(&frame.content);
                let colored = painting
                    .rows
                    .iter()
                    .flat_map(|row| &row.backgrounds)
                    .map(|(bounds, _)| bounds.intersect(&clip))
                    .chain(padding.iter().map(|(bounds, _)| *bounds));
                let mut color: Color = rgb(palette.background);
                color.a = painting.background_opacity;
                for bounds in background::uncovered(bounds, colored) {
                    window.paint_quad(fill(bounds, color));
                }
            }
            for (bounds, mut color) in padding {
                color.a *= painting.background_opacity;
                window.paint_quad(fill(bounds, color));
            }
            window.with_content_mask(
                Some(gpui::ContentMask {
                    bounds: frame.grid.intersect(&frame.content),
                }),
                |window| {
                    paint::<H::Profiler>(painting, &palette, window, cx);
                    super::ime::paint(&mouse_view, window, cx);
                },
            );
            if let Some(thumb) = scrollbar {
                let mut color: Color = rgb(palette.foreground);
                color.a = 0.4;
                window.paint_quad(fill(thumb, color).corner_radii(thumb.size.width / 2.0));
            }
        },
    )
    .size_full()
}

fn prepare_images<H: TerminalHost>(
    frame: &TerminalFrame<'_, H>,
    origin: Point<Pixels>,
    cell: runtime::Size<Pixels>,
    scale: f32,
    now: std::time::Instant,
) -> Option<images::Prepared> {
    let offset = if frame.graphics.is_some() {
        let history = isize::try_from(frame.history_rows).ok()?;
        let start = isize::try_from(frame.first_row).ok()?;
        i16::try_from(history - start).ok()?
    } else {
        0
    };
    let origin = (origin
        + point(
            px(0.0),
            cell.height * f32::from(offset)
                + frame.pixel_remainder
                + cell.height * frame.slide.offset,
        ))
    .map(|value| block::snap(value, scale));
    Some(frame.source.terminal_state().0.images.borrow_mut().prepare(
        frame.graphics.unwrap_or(&super::Graphics::default()),
        frame.live_graphics,
        origin,
        cell,
        now,
        frame.fetch_images,
    ))
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn viewport_size(
    bounds: runtime::Size<Pixels>,
    cell: runtime::Size<Pixels>,
    limits: GridLimits,
) -> Size {
    Size {
        cols: (bounds.width / cell.width)
            .floor()
            .clamp(1.0, f32::from(limits.max_cols)) as u16,
        rows: (bounds.height / cell.height)
            .floor()
            .clamp(1.0, f32::from(limits.max_rows)) as u16,
    }
}

fn typography(
    terminal: &TerminalStyle,
    palette: &Palette,
    window: &Window,
) -> (gpui::Font, Pixels, runtime::Size<Pixels>) {
    let font_size = terminal.font_size;
    let mut base_font = font(
        terminal
            .font_families
            .first()
            .map_or_else(|| "Menlo".into(), |family| crate::font::family(family)),
    );
    base_font.fallbacks = Some(gpui::FontFallbacks::from_fonts(
        terminal
            .font_families
            .iter()
            .skip(1)
            .map(|family| crate::font::family(family).into())
            .collect(),
    ));
    base_font.features = FontFeatures(Arc::new(terminal.font.features.clone()));
    let sample = window.text_system().shape_line(
        "M".into(),
        font_size,
        &[text_run(
            1,
            Style::default(),
            palette.foreground,
            &base_font,
        )],
        None,
    );
    let cell = size(
        px(terminal
            .font
            .cell_width
            .apply(f32::from(sample.width), window.scale_factor())),
        px(terminal.cell_height.apply(
            f32::from(sample.ascent + sample.descent),
            window.scale_factor(),
        )),
    );
    (base_font, font_size, cell)
}

fn baseline(cell_height: Pixels, ascent: Pixels, descent: Pixels, scale: f32) -> Pixels {
    block::snap((cell_height - ascent - descent) / 2.0 + ascent, scale)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn physical_cell(cell: runtime::Size<Pixels>, scale: f32) -> CellSize {
    CellSize {
        width: (f32::from(cell.width) * scale).round().clamp(1.0, 4096.0) as u16,
        height: (f32::from(cell.height) * scale).round().clamp(1.0, 4096.0) as u16,
    }
}

struct RowRenderer<'a> {
    settings: &'a FontOptions,
    cell: runtime::Size<Pixels>,
    palette: &'a Palette,
    base_font: &'a gpui::Font,
    variants: [std::cell::OnceCell<gpui::Font>; 3],
    font_size: Pixels,
    metrics: (Pixels, Pixels),
    window: &'a mut Window,
}

#[allow(
    clippy::too_many_lines,
    reason = "Keep preparation of a complete frame together"
)]
fn prepare<H: TerminalHost>(
    host: &H,
    frame: Option<&TerminalFrame<'_, H>>,
    surface: &mut Surface,
    cell: runtime::Size<Pixels>,
    base_font: &gpui::Font,
    font_size: Pixels,
    window: &mut Window,
) -> Painting {
    let _span = H::Profiler::span(ProfileSpan::TerminalPrepare);
    let style = host.terminal_style();
    let palette = &style.palette;
    let state = &host.terminal_state().0;
    let mut rows = state.rows.borrow_mut();
    let mut painting = Painting {
        cell,
        background_opacity: if style.background_opacity_cells {
            host.background_alpha()
        } else {
            1.0
        },
        ..Painting::default()
    };
    let Some(frame) = frame else {
        rows.clear();
        return painting;
    };
    painting.cursor_thickness = frame.cursor_thickness;
    painting.thicken = frame.thicken;
    let origin = surface.layout.content.origin;
    let height = frame.viewport.rows;
    let remainder = f32::from(frame.pixel_remainder);
    let slide = frame.slide.offset;
    let scale = window.scale_factor();
    let origin = (origin + point(px(0.0), px(remainder) + cell.height * slide))
        .map(|value| block::snap(value, scale));
    let metrics = window.text_system().shape_line(
        "M".into(),
        font_size,
        &[text_run(1, Style::default(), palette.foreground, base_font)],
        None,
    );
    let baseline = baseline(cell.height, metrics.ascent, metrics.descent, scale);

    let mut renderer = RowRenderer {
        settings: &style.font,
        variants: Default::default(),
        cell,
        palette,
        base_font,
        font_size,
        metrics: (baseline, cell.height - baseline),
        window,
    };
    let count = usize::from(height) + usize::from(remainder < 0.0);

    rows.begin(&renderer, count + usize::from(frame.slide.visible()));
    let mut ghost = origin;
    let mut cursor_style = None;
    let cursor_index = frame
        .cursor
        .map(|c| frame.history_rows + usize::from(c.cell.row));
    for row in frame.rows() {
        let y = u16::try_from(row.offset).unwrap_or_default();
        let position = if row.index.is_some() {
            origin + point(px(0.0), cell.height * f32::from(y))
        } else {
            ghost.y -= cell.height;
            ghost
        };
        let (prepared, raw) = rows.prepare::<H::Profiler, _>(
            host,
            &row,
            state.revision.get(),
            position,
            &mut renderer,
        );
        painting.rows.push(prepared);
        if let Some(index) = row.index {
            surface.sample(raw, y, remainder, frame.grid, palette);
            if Some(index) == cursor_index
                && let Some(cursor) = frame.cursor
            {
                let mut column = 0;
                cursor_style = Some(
                    raw.iter()
                        .find(|r| {
                            column += r.width;
                            column > cursor.cell.column
                        })
                        .map_or_else(Style::default, |r| r.style),
                );
            }
            search_highlights(frame, index, position, cell, &mut painting);
            link_highlight(frame, index, position, cell, palette, &mut painting);
            if let Some(columns) = &row.selected {
                let bounds = Bounds::new(
                    position + point(cell.width * f32::from(columns.start), px(0.0)),
                    size(
                        cell.width * f32::from(columns.end - columns.start),
                        cell.height,
                    ),
                );
                let mut color: Color = rgb(palette
                    .selection_background
                    .map_or(palette.indexed(4), |color| {
                        color.resolve(palette.foreground, palette.background)
                    }));
                if palette.selection_background.is_none() {
                    color.a = 0.35;
                }
                painting.selections.push((bounds, color));
                let mut column = 0;
                if let Some(color) = palette.selection_background {
                    for run in raw {
                        let run_bounds = Bounds::new(
                            position + point(cell.width * f32::from(column), px(0.0)),
                            size(cell.width * f32::from(run.width), cell.height),
                        );
                        let selected = run_bounds.intersect(&bounds);
                        if selected.size.width > px(0.0) {
                            let (fg, bg) = palette.style(run.style);
                            painting
                                .selections
                                .push((selected, rgb(color.resolve(fg, bg))));
                        }
                        column += run.width;
                    }
                }
            }
        }
    }
    let measured = usize::from(surface.layout.viewport.rows);
    let partial = remainder < 0.0 && style.padding_color != super::PaddingColor::Background;
    for offset in count..measured + usize::from(partial) {
        let Ok(y) = u16::try_from(offset) else { break };
        let index = frame.first_row + offset;
        if index >= frame.content_rows {
            break;
        }
        let raw = rows.extra(host, index);
        surface.sample(raw, y, remainder, frame.grid, palette);
    }
    if let Some(cursor) = frame.cursor
        && cursor.focused
        && cursor.blink_visible
        && cursor.visible
        && cursor.cell.column < frame.grid.cols
        && cursor.cell.row < height
    {
        painting.cursor_shape = cursor.shape;
        let cursor_style = cursor_style.unwrap_or_else(|| {
            let index = frame.history_rows + usize::from(cursor.cell.row);
            if index >= frame.content_rows {
                return Style::default();
            }
            let mut column = 0;
            host.row(index)
                .iter()
                .find(|run| {
                    column += host.run_width(run);
                    column > cursor.cell.column
                })
                .map_or_else(Style::default, |run| host.run_style(run))
        });
        let (foreground, background) = palette.style(cursor_style);
        painting.cursor_color = rgb(palette.cursor_color.map_or(palette.cursor, |color| {
            color.resolve(foreground, background)
        }));
        painting.cursor_color.a = palette.cursor_opacity;
        painting.cursor_text = rgb(palette.cursor_text.map_or(palette.background, |color| {
            color.resolve(foreground, background)
        }));
        painting.cursor = Some(Bounds::new(
            origin
                + point(
                    cell.width * f32::from(cursor.cell.column),
                    cell.height * f32::from(cursor.cell.row),
                ),
            cell,
        ));
    }
    painting
}

fn text_color(
    palette: &Palette,
    run: &Run<'_>,
    column: u16,
    selected: Option<&std::ops::Range<u16>>,
) -> u32 {
    let (foreground, background) = palette.style(run.style);
    let end = column.saturating_add(run.width);
    if selected.is_some_and(|columns| columns.start < end && column < columns.end) {
        foreground
    } else {
        palette.readable(foreground, background, run.text)
    }
}

impl Surface {
    fn sample(
        &mut self,
        raw: &[cache::Raw],
        y: u16,
        remainder: f32,
        grid: Size,
        palette: &Palette,
    ) {
        if y < self.layout.viewport.rows.min(grid.rows) {
            self.header
                .sample(raw, self.layout.viewport.cols.min(grid.cols), palette);
        }
        if y <= self.layout.viewport.rows {
            self.layout
                .extend_row(raw, y, remainder, palette, &mut self.padding);
        }
    }
}

fn segments<'a>(
    run: Run<'a>,
    column: u16,
    selected: Option<&std::ops::Range<u16>>,
    palette: &Palette,
) -> [Option<Run<'a>>; 3] {
    let Some(selected) = selected else {
        return [Some(run), None, None];
    };
    let end = column + run.width;
    let start_selected = selected.start.max(column).min(end);
    let end_selected = selected.end.max(column).min(end);
    if start_selected >= end_selected {
        return [Some(run), None, None];
    }
    let (foreground, background) = palette.style(run.style);
    let rgb = PaletteColor::Rgb;
    let backdrop = palette.selection_background.map_or_else(
        || super::contrast::mix(palette.indexed(4), background, 0.35),
        |color| color.resolve(foreground, background),
    );
    let style = Style {
        fg: rgb(palette.readable(
            palette
                .selection_foreground
                .map_or(foreground, |color| color.resolve(foreground, background)),
            backdrop,
            run.text,
        )),
        bg: if run.style.inverse {
            rgb(background)
        } else {
            run.style.bg
        },
        inverse: false,
        ..run.style
    };

    if run.text.is_ascii() && run.text.len() == usize::from(run.width) {
        [
            (column, start_selected, run.style),
            (start_selected, end_selected, style),
            (end_selected, end, run.style),
        ]
        .map(|(a, b, style)| {
            (a < b).then(|| Run {
                text: &run.text[usize::from(a - column)..usize::from(b - column)],
                width: b - a,
                style,
            })
        })
    } else {
        [Some(Run { style, ..run }), None, None]
    }
}
#[cfg(test)]
thread_local! {
    static VARIANTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl RowRenderer<'_> {
    fn face(&self, style: Style) -> &gpui::Font {
        let (index, families) = match (style.bold, style.italic) {
            (true, false) => (0, &self.settings.bold),
            (false, true) => (1, &self.settings.italic),
            (true, true) => (2, &self.settings.bold_italic),
            (false, false) => return self.base_font,
        };
        let Some((family, fallbacks)) = families.split_first() else {
            return self.base_font;
        };
        self.variants[index].get_or_init(|| {
            #[cfg(test)]
            VARIANTS.set(VARIANTS.get() + 1);
            let mut font = self.base_font.clone();
            font.family = family.clone().into();
            font.fallbacks = Some(gpui::FontFallbacks::from_fonts(fallbacks.to_vec()));
            font
        })
    }

    fn row<'a>(
        &mut self,
        runs: impl Iterator<Item = Run<'a>>,
        selected: Option<&std::ops::Range<u16>>,
        position: Point<Pixels>,
        painting: &mut RowPainting,
        collect_glyphs: bool,
    ) {
        let mut column = 0_u16;
        let mut text = String::new();
        let mut styles = Vec::new();
        let mut columns = Vec::new();
        for run in runs {
            let background = self.palette.style(run.style).1;
            let foreground_color = text_color(self.palette, &run, column, selected);
            let bounds = Bounds::new(
                position + point(self.cell.width * f32::from(column), px(0.0)),
                size(self.cell.width * f32::from(run.width), self.cell.height),
            );
            if background != self.palette.background
                || run.style.bg != PaletteColor::Default
                || run.style.inverse
            {
                push_quad(&mut painting.backgrounds, bounds, rgb(background));
            }
            let mut foreground: Color = rgb(foreground_color);
            if run.style.faint {
                foreground.a = 0.5;
            }
            if run.style.invisible {
                column = column.saturating_add(run.width);
                continue;
            }
            decoration::prepare(
                &mut painting.decorations,
                run.style,
                bounds,
                foreground,
                self.palette,
                self.window.scale_factor(),
            );
            let mapped = self.settings.codepoints.iter().any(|map| {
                run.text
                    .chars()
                    .any(|ch| (map.start..=map.end).contains(&u32::from(ch)))
            });
            let first_block = painting.blocks.len();
            if !mapped
                && shade::prepare(
                    run.text,
                    bounds,
                    (foreground_color << 8) | if run.style.faint { 127 } else { 255 },
                    &mut painting.shades,
                )
            {
            } else if let Some(quads) = (!mapped)
                .then(|| block::quads(run.text, bounds, foreground, self.window.scale_factor()))
                .flatten()
            {
                painting.blocks.extend(quads);
            } else if !mapped
                && glyph::prepare(
                    run.text,
                    bounds,
                    foreground,
                    self.window.scale_factor(),
                    &mut painting.blocks,
                    &mut painting.paths,
                )
            {
            } else {
                let mut next_column = column;
                for part in font_parts(run, self.settings) {
                    let mut font = self.face(part.style).clone();
                    configure_codepoint(&mut font, &part, self.settings);
                    append_run(
                        &part,
                        next_column,
                        &mut text,
                        &mut styles,
                        &mut columns,
                        foreground_color,
                        &font,
                    );
                    next_column += part.width;
                }
            }
            painting
                .block_layers
                .append_cell(&painting.blocks, first_block);
            column = column.saturating_add(run.width);
        }

        self.shape(
            text,
            &styles,
            &columns,
            column,
            position,
            painting,
            collect_glyphs,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn shape(
        &mut self,
        text: String,
        styles: &[TextRun],
        columns: &[u16],
        column: u16,
        position: Point<Pixels>,
        painting: &mut RowPainting,
        collect_glyphs: bool,
    ) {
        if !text.is_empty() {
            let Ok(mut lines) = self.window.text_system().shape_text(
                text.into(),
                self.font_size,
                styles,
                None,
                None,
            ) else {
                return;
            };
            let Some(mut line) = lines.pop() else {
                return;
            };
            align_to_cells(&mut line, columns, self.cell.width, column, self.metrics);
            let baseline = position
                + point(
                    px(0.0),
                    (self.cell.height - line.ascent() - line.descent()) / 2.0 + line.ascent(),
                );
            for shaped in line.runs().iter().filter(|_| collect_glyphs) {
                for glyph in &shaped.glyphs {
                    let mut end = 0;
                    let color = styles
                        .iter()
                        .find_map(|style| {
                            end += style.len;
                            (glyph.index < end).then_some(style.color)
                        })
                        .unwrap_or_else(|| rgb(self.palette.foreground));
                    painting.glyphs.push(PaintGlyph {
                        origin: baseline + glyph.position,
                        row_top: position.y,
                        font: shaped.font_id,
                        id: glyph.id,
                        size: self.font_size,
                        color,
                        emoji: glyph.is_emoji,
                    });
                }
            }
            painting.lines.push((position, line));
        }
    }
}

fn search_highlights(
    view: &TerminalFrame<'_, impl GridSource>,
    index: usize,
    position: Point<Pixels>,
    cell: runtime::Size<Pixels>,
    painting: &mut Painting,
) {
    for found in view.source.search_highlights(index) {
        let current = found.current;
        let found = found.columns;
        painting.matches.push((
            Bounds::new(
                position + point(cell.width * f32::from(found.start), px(0.0)),
                size(cell.width * f32::from(found.end - found.start), cell.height),
            ),
            current,
        ));
    }
}

fn align_to_cells(
    line: &mut WrappedLine,
    columns: &[u16],
    cell_width: Pixels,
    width: u16,
    metrics: (Pixels, Pixels),
) {
    let mut runs = line.runs().to_vec();
    let last = columns.iter().copied().max().unwrap_or_default();
    let mut anchors = vec![None; usize::from(last) + 1];
    for run in &mut runs {
        let mut glyphs = std::mem::take(&mut run.glyphs).into_vec();
        for glyph in &mut glyphs {
            if let Some(column) = columns.get(glyph.index) {
                let anchor = anchors[usize::from(*column)].get_or_insert(glyph.position.x);
                glyph.position.x = cell_width * f32::from(*column) + glyph.position.x - *anchor;
            }
        }
        run.glyphs = gpui::ShapedGlyphs::from_vec(glyphs);
    }
    **line = Arc::new(WrappedLineLayout {
        unwrapped_layout: Arc::new(LineLayout {
            font_size: line.font_size(),
            width: cell_width * f32::from(width),
            ascent: metrics.0,
            descent: metrics.1,
            runs,
            len: line.len(),
        }),
        wrap_boundaries: line.wrap_boundaries.clone(),
        wrap_width: None,
    });
}

fn append_run(
    run: &Run<'_>,
    column: u16,
    text: &mut String,
    styles: &mut Vec<TextRun>,
    columns: &mut Vec<u16>,
    foreground: u32,
    base_font: &gpui::Font,
) {
    if run.text.bytes().all(|byte| byte == b' ') {
        return;
    }
    let start = text.len();
    text.push_str(run.text);
    text.push('\u{200c}');
    let ascii = run.text.is_ascii();
    columns.extend(run.text.bytes().enumerate().map(|(index, _)| {
        let offset = if ascii {
            u16::try_from(index).unwrap_or(u16::MAX)
        } else {
            0
        };
        column.saturating_add(offset)
    }));
    columns.extend(std::iter::repeat_n(column, '\u{200c}'.len_utf8()));
    styles.push(text_run(
        text.len() - start,
        run.style,
        foreground,
        base_font,
    ));
}

fn font_parts<'a>(run: Run<'a>, settings: &FontOptions) -> impl Iterator<Item = Run<'a>> {
    let split = run.text.is_ascii() && !settings.codepoints.is_empty();
    let family = |ch: u8| {
        settings
            .codepoints
            .iter()
            .rev()
            .find(|m| (m.start..=m.end).contains(&u32::from(ch)))
            .map(|m| m.family.as_ref())
    };
    let mut rest = Some(run.text);
    std::iter::from_fn(move || {
        let text = rest.take()?;
        if !split {
            return Some(run);
        }
        let first = family(*text.as_bytes().first()?);
        let end = text
            .as_bytes()
            .iter()
            .skip(1)
            .position(|ch| family(*ch) != first)
            .map_or(text.len(), |i| i + 1);
        rest = Some(&text[end..]);
        Some(Run {
            text: &text[..end],
            width: u16::try_from(end).unwrap_or(u16::MAX),
            style: run.style,
        })
    })
}

fn configure_codepoint(font: &mut gpui::Font, run: &Run<'_>, settings: &FontOptions) {
    if let Some(mapping) = settings.codepoints.iter().rev().find(|mapping| {
        run.text
            .chars()
            .any(|ch| (mapping.start..=mapping.end).contains(&u32::from(ch)))
    }) {
        font.family = mapping.family.clone();
    }
}

fn text_run(len: usize, style: Style, color: u32, base_font: &gpui::Font) -> TextRun {
    let mut font = base_font.clone();
    font.weight = if style.bold {
        FontWeight::BOLD
    } else {
        FontWeight::NORMAL
    };
    font.style = if style.italic {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    };
    let mut color: Color = rgb(color);
    if style.faint {
        color.a = 0.5;
    }
    TextRun {
        len,
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

fn push_quad(quads: &mut Vec<(Bounds<Pixels>, Color)>, bounds: Bounds<Pixels>, color: Color) {
    if let Some((previous, previous_color)) = quads.last_mut()
        && *previous_color == color
        && previous.origin.y == bounds.origin.y
        && previous.right() == bounds.left()
        && previous.size.height == bounds.size.height
    {
        previous.size.width += bounds.size.width;
    } else {
        quads.push((bounds, color));
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "Keep the terminal paint order explicit"
)]
fn paint<P: TerminalProfiler>(
    painting: Painting,
    palette: &Palette,
    window: &mut Window,
    cx: &mut App,
) {
    let layered = true;
    images::paint(&painting.images, i64::MIN..i64::from(i32::MIN / 2), window);
    for row in &painting.rows {
        layers::quads::<P>(
            &row.backgrounds,
            painting.background_opacity,
            layered,
            window,
        );
    }
    images::paint(&painting.images, i64::from(i32::MIN / 2)..0, window);
    for (bounds, current) in painting.matches {
        let mut color: Color = rgb(palette.indexed(3));
        color.a = if current { 0.65 } else { 0.25 };
        window.paint_quad(fill(bounds, color));
    }
    for (bounds, color) in painting.selections {
        window.paint_quad(fill(bounds, color));
    }
    for &(bounds, color) in painting
        .decorations
        .iter()
        .chain(painting.rows.iter().flat_map(|row| &row.decorations))
    {
        window.paint_quad(fill(bounds, color));
    }
    for row in &painting.rows {
        row.block_layers
            .paint::<P>(&row.blocks, None, layered, window);
    }
    shade::paint(&painting.shade_sprites, window);
    for row in &painting.rows {
        row.paths.paint::<P>(None, layered, window);
    }
    if painting.thicken > 0.0 {
        let amount = px(0.5 / window.scale_factor());
        for glyph in painting
            .rows
            .iter()
            .flat_map(|row| &row.glyphs)
            .filter(|glyph| !glyph.emoji)
        {
            let mut color = glyph.color;
            color.a *= painting.thicken * 0.5;
            for offset in [point(-amount, px(0.0)), point(amount, px(0.0))] {
                let _ = window.paint_glyph(
                    glyph.origin + offset,
                    glyph.font,
                    glyph.id,
                    glyph.size,
                    color,
                );
            }
        }
    }
    for (origin, line) in painting.rows.iter().flat_map(|row| &row.lines) {
        if let Err(error) = line.paint(
            *origin,
            painting.cell.height,
            runtime::TextAlign::Left,
            None,
            window,
            cx,
        ) {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "could not paint terminal text: {error}");
        }
    }
    images::paint(&painting.images, 0..i64::MAX, window);
    if let Some(cursor) = painting.cursor {
        let color = painting.cursor_color;
        let natural = if painting.cursor_shape == CursorShape::Hollow {
            1.0
        } else {
            1.0 / window.scale_factor()
        };
        let thickness = px(painting
            .cursor_thickness
            .apply(natural, window.scale_factor()))
        .min(cursor.size.width)
        .min(cursor.size.height);
        match painting.cursor_shape {
            CursorShape::Bar => window.paint_quad(fill(
                Bounds::new(cursor.origin, size(thickness, cursor.size.height)),
                color,
            )),
            CursorShape::Underline => window.paint_quad(fill(
                Bounds::new(
                    point(cursor.left(), cursor.bottom() - thickness),
                    size(cursor.size.width, thickness),
                ),
                color,
            )),
            CursorShape::Hollow => {
                let mut quad = gpui::outline(cursor, color, gpui::BorderStyle::Solid);
                quad.border_widths = runtime::Edges::all(thickness);
                window.paint_quad(quad);
            }
            CursorShape::Block | CursorShape::Unrecognized(_) => {
                window.paint_quad(fill(cursor, color));
                window.with_content_mask(Some(gpui::ContentMask { bounds: cursor }), |window| {
                    for glyph in painting
                        .rows
                        .iter()
                        .flat_map(|row| &row.glyphs)
                        .filter(|glyph| glyph.row_top == cursor.top())
                    {
                        if glyph.emoji {
                            let _ =
                                window.paint_emoji(glyph.origin, glyph.font, glyph.id, glyph.size);
                            continue;
                        }
                        let _ = window.paint_glyph(
                            glyph.origin,
                            glyph.font,
                            glyph.id,
                            glyph.size,
                            painting.cursor_text,
                        );
                    }
                    for row in &painting.rows {
                        row.paths
                            .paint::<P>(Some(painting.cursor_text), layered, window);
                    }
                    for row in &painting.rows {
                        row.block_layers.paint::<P>(
                            &row.blocks,
                            Some(painting.cursor_text),
                            layered,
                            window,
                        );
                    }
                });
            }
        }
    }
}

fn link_highlight(
    view: &TerminalFrame<'_, impl GridSource>,
    index: usize,
    position: Point<Pixels>,
    cell: runtime::Size<Pixels>,
    palette: &Palette,
    painting: &mut Painting,
) {
    if !view.link.is_empty() {
        let row = isize::try_from(index)
            .ok()
            .and_then(|index| index.checked_sub(isize::try_from(view.history_rows).ok()?));
        for (_, columns) in view.link.iter().filter(|(span, _)| Some(*span) == row) {
            painting.decorations.push((
                Bounds::new(
                    position + point(cell.width * f32::from(columns.start), cell.height - px(2.0)),
                    size(cell.width * f32::from(columns.end - columns.start), px(1.0)),
                ),
                rgb(palette.foreground),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaping_preserves_server_cell_boundaries_and_clusters() {
        for runs in [
            vec![("ل", 1), ("ا", 1), ("x", 1)],
            vec![("👩‍", 2), ("💻", 2), ("x", 1)],
            vec![("👩‍💻", 2), ("x", 1)],
            vec![("❤️", 1), ("x", 1)],
            vec![("❤️", 2), ("x", 1)],
            vec![("e\u{301}", 1), ("x", 1)],
        ] {
            let mut text = String::new();
            let mut styles = Vec::new();
            let mut columns = Vec::new();
            let mut column = 0;
            for (value, width) in runs {
                let start = text.len();
                append_run(
                    &Run {
                        text: value,
                        width,
                        style: Style::default(),
                    },
                    column,
                    &mut text,
                    &mut styles,
                    &mut columns,
                    Palette::new(true).foreground,
                    &font("Menlo"),
                );
                assert_eq!(&text[start..], format!("{value}\u{200c}"));
                assert_eq!(columns[start], column);
                column += width;
            }
            assert_eq!(text.len(), columns.len());
            assert_eq!(styles.iter().map(|run| run.len).sum::<usize>(), text.len());
            let last = text.find('x').map(|index| columns[index]);
            assert_eq!(last, Some(column - 1));
        }
    }

    #[test]
    fn selected_text_is_readable_against_the_selection_it_is_drawn_on() {
        use super::super::OverlayColor as TerminalColor;
        let selection = 0xc3_70_d3;
        let run = Run {
            text: "ls",
            width: 2,
            style: Style {
                bg: PaletteColor::Indexed(0),
                ..Style::default()
            },
        };
        for (selection_foreground, selection_background) in [
            (Some(0x19_17_1f), Some(selection)),
            (Some(0xb0_60_c0), Some(selection)),
            (None, Some(selection)),
            (None, None),
        ] {
            let mut palette = Palette::new(true);
            palette.minimum_contrast = 3.0;
            palette.selection_foreground = selection_foreground.map(TerminalColor::Rgb);
            palette.selection_background = selection_background.map(TerminalColor::Rgb);
            let backdrop = selection_background.unwrap_or_else(|| {
                super::super::contrast::mix(palette.indexed(4), palette.indexed(0), 0.35)
            });
            let selected = 0..2;
            let runs: Vec<_> = segments(run, 0, Some(&selected), &palette)
                .into_iter()
                .flatten()
                .collect();
            let color = text_color(&palette, &runs[0], 0, Some(&selected));
            assert!(
                super::super::contrast::contrast(color, backdrop) >= 3.0,
                "{color:06x} on {backdrop:06x}"
            );
            if selection_foreground == Some(0x19_17_1f) {
                assert_eq!(color, 0x19_17_1f);
            }
        }
    }

    #[test]
    fn glyphs_sit_on_whole_device_pixels() {
        let mut options = TerminalStyle {
            padding_balance: true,
            ..Default::default()
        };
        options.padding_x = [px(2.3), px(0.0)];
        options.padding_y = [px(1.1), px(0.0)];
        let on_pixel = |value: Pixels, scale: f32| {
            let device = f32::from(value) * scale;
            (device - device.round()).abs() < 1e-3
        };
        for scale in [1.0_f32, 1.25, 1.5, 2.0, 3.0] {
            for (ascent, descent) in [(15.375_f32, 5.125_f32), (12.067, 3.066), (13.923, 3.538)] {
                let cell = size(
                    px((8.3 * scale).round() / scale),
                    px(((ascent + descent) * scale).round() / scale),
                );
                let baseline = baseline(cell.height, px(ascent), px(descent), scale);
                assert!(
                    on_pixel(baseline, scale),
                    "baseline {baseline:?} at {scale}x"
                );
                let natural = (cell.height - px(ascent) - px(descent)) / 2.0 + px(ascent);
                assert!(f32::from((baseline - natural).abs()) * scale <= 0.5);
                let outer = Bounds::new(point(px(10.0), px(20.0)), size(px(301.7), px(203.9)));
                let frame = padding::Frame::configured(
                    outer,
                    cell,
                    &options,
                    GridLimits {
                        max_cols: 4096,
                        max_rows: 1024,
                    },
                    scale,
                );
                assert!(on_pixel(frame.content.origin.x, scale));
                assert!(on_pixel(frame.content.origin.y, scale));
            }
        }
    }
}

#[cfg(test)]
mod host_tests;
