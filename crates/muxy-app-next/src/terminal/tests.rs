#![allow(clippy::expect_used, reason = "Test fixtures and assertions")]

use super::*;
use muxy_app_core::settings::{CellHeight, TerminalOptions};
use muxy_protocol::Style;
use muxy_ui_next::theme::terminal;
use rune::{GridRow, Runtime, Shape, grid, shape::Op};

fn run(text: &str, width: u16) -> Run {
    Run {
        text: text.into(),
        width,
        style: Style::default(),
    }
}

#[test]
fn cell_contrast_preserves_graphics_and_equal_colours() {
    let mut options = TerminalOptions::default();
    let scheme = ColorScheme::named("Muxy", true);
    let palette = Palette::new(&scheme, &options);
    let mut dim = run("text", 4);
    dim.style.fg = Ink::Rgb(48, 48, 64);
    let (fg, bg) = palette.style(dim.style);
    let lifted = palette.readable(&dim, fg, bg);
    assert!((lifted.luminance() + 0.05) / (bg.luminance() + 0.05) >= 3.0);
    assert_eq!(palette.readable(&dim, fg, fg), fg);
    for s in ["\u{e0b0}", "▀▄█", "─┼─", "\u{1fb00}"] {
        assert_eq!(palette.readable(&run(s, 1), fg, bg), fg);
    }
    assert_eq!(palette.readable(&run("│ name │", 8), fg, bg), lifted);
    options.minimum_contrast = 1.0;
    assert_eq!(Palette::new(&scheme, &options).readable(&dim, fg, bg), fg);
}

impl PanePaint {
    pub(crate) fn rendered_row(&self, index: usize) -> String {
        let cache = self.cache.borrow();
        let rt = render(&cache.appearance, cache.displayed.borrow()[index].clone());
        rt.accessibility_tree()
            .nodes
            .iter()
            .find(|(_, n)| n.character_positions().is_some())
            .and_then(|(_, n)| n.value())
            .expect("rendered text")
            .trim_end()
            .to_owned()
    }
}

fn render(appearance: &Appearance, row: Rc<GridRow>) -> Runtime<(Rc<GridRow>, f32, f32)> {
    let (cw, ch) = (appearance.font.width, appearance.font.height);
    let mut rt = Runtime::new(
        (row, cw, ch),
        |(row, cw, ch), _| grid(64, *cw, *ch, vec![row.clone()]).w_full().h_full(),
        (64.0 * cw, ch),
        Env::default(),
    );
    rt.frame(0.0);
    rt
}

#[test]
fn shaping_preserves_server_cell_boundaries_and_clusters() {
    let appearance = Appearance::new(
        &TerminalSettings::default(),
        &ColorScheme::named("Muxy", true),
        Env::default(),
    );
    for parts in [
        vec![("ل", 1), ("ا", 1)],
        vec![("👩‍", 2), ("💻", 2)],
        vec![("👩‍💻", 2)],
        vec![("❤️", 1)],
        vec![("❤️", 2)],
        vec![("e\u{301}", 1)],
    ] {
        let mut runs = Vec::new();
        let mut text = String::new();
        let mut positions = Vec::new();
        let mut col = 0u16;
        for (s, width) in parts.into_iter().chain([("x", 1)]) {
            runs.push(run(s, width));
            text.push_str(s);
            positions.extend(s.chars().map(|_| f32::from(col) * appearance.font.width));
            col += width;
        }
        let rt = render(&appearance, appearance.row(0, &runs, false).text);
        let tree = rt.accessibility_tree();
        let (_, row) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.character_positions().is_some())
            .expect("terminal row");
        assert_eq!(row.value(), Some(text.as_str()));
        assert_eq!(row.character_positions(), Some(positions.as_slice()));
    }
}

#[test]
fn pinned_glyphs_and_the_following_text_stay_on_their_columns() {
    for size in [11.0, 15.0] {
        let mut settings = TerminalSettings {
            font_size: size,
            ..TerminalSettings::default()
        };
        settings.font.cell_width = CellHeight::Pixels(1);
        settings
            .font
            .codepoints
            .push(muxy_app_core::settings::FontMap {
                start: 0x2500,
                end: 0x257f,
                family: "monospace".into(),
            });
        let scheme = ColorScheme::named("Muxy", true);
        let appearance = Appearance::new(&settings, &scheme, Env::default());
        let style = appearance.font.style.tracking(0.0);
        let fg = scheme.foreground.expect("ink");
        let mut runs = [
            run("secret", 6),
            run("B", 1),
            run("i", 1),
            run("漢", 2),
            run("🚀", 2),
            run("╬", 1),
            run("|", 1),
        ];
        runs[0].style.invisible = true;
        runs[1].style.bold = true;
        runs[2].style.italic = true;
        let mut bold = style;
        bold.weight = terminal::BOLD;
        let expected = GridRow::new("", vec![], style)
            .cell(6, 1, "B", bold, fg)
            .cell(7, 1, "i", style.italic(), fg)
            .cell(8, 2, "漢", style, fg)
            .cell(10, 2, "🚀", style, fg)
            .cell(12, 1, "╬", style.family(rune::Family::SystemMono), fg)
            .cell(13, 1, "|", style, fg);
        let positions = |row| {
            let rt = render(&appearance, row);
            let mut xs: Vec<_> = rt.instances().iter().map(|i| i.rect[0]).collect();
            xs.sort_by(f32::total_cmp);
            xs
        };
        let reference = positions(Rc::new(expected));
        assert!(reference.len() >= if cfg!(target_os = "macos") { 5 } else { 3 });
        assert_eq!(
            positions(appearance.row(0, &runs, false).text),
            reference,
            "{size} pt"
        );
    }
}

#[test]
fn unavailable_primary_face_falls_back_to_system_monospace() {
    let settings = TerminalSettings {
        font_families: vec![
            "Muxy missing preferred font".to_owned(),
            "monospace".to_owned(),
        ],
        ..TerminalSettings::default()
    };
    let face = Font::new(&settings, 1.0).style.tracking(0.0);
    let system = face.family(rune::Family::SystemMono);
    assert_eq!(
        rune::text::primary_extents(face),
        rune::text::primary_extents(system)
    );
    assert_eq!(
        rune::text::ascii_metrics(face),
        rune::text::ascii_metrics(system)
    );
}

#[test]
fn underlines_span_pinned_cells_and_trailing_blanks_but_skip_hidden_text() {
    let appearance = Appearance::new(
        &TerminalSettings::default(),
        &ColorScheme::named("Muxy", true),
        Env::default(),
    );
    let mut runs = [run("x", 1), run("漢", 2), run("i", 1), run("   ", 3)];
    for r in &mut runs {
        r.style.underline = muxy_protocol::Underline::Single;
        r.style.underline_color = Ink::Rgb(255, 0, 0);
    }
    runs[0].style.invisible = true;
    runs[2].style.italic = true;
    let rt = render(&appearance, appearance.row(0, &runs, false).text);
    let mut edges = Vec::new();
    for i in rt.instances() {
        if i.fill[0] > 0.99 && i.fill[1] < 0.01 && i.fill[2] < 0.01 {
            edges.push([i.rect[0], i.rect[0] + i.rect[2]]);
        }
    }
    let w = appearance.font.width;
    assert_eq!(
        edges,
        [[w, 3.0 * w], [3.0 * w, 4.0 * w], [4.0 * w, 7.0 * w]]
    );
}

fn symbol(text: &str, scale: f32, row: usize, col: u16) -> Shape {
    let mut line = Line::default();
    let cells = Cells::new(7.0, 15.0, scale);
    assert!(cells.symbol(&mut line, row, col, &run(text, 1), rune::Color::default()));
    line.shape
}

#[test]
fn slant_glyphs_are_drawn_over_the_whole_cell() {
    for ch in '\u{e0b8}'..='\u{e0bf}' {
        let shape = symbol(&ch.to_string(), 2.0, 0, 3);
        let endpoints = match shape.ops.as_slice() {
            [Op::Fill { points, .. }] => Some((points[0], points[2])),
            [Op::Segment { a, b, .. }] => Some((*a, *b)),
            _ => None,
        };
        let ([x, y], [u, v]) = endpoints.expect("a triangular fill or diagonal stroke");
        assert_eq!(
            [x.min(u), x.max(u), y.min(v), y.max(v)],
            [21.0, 28.0, 0.0, 15.0]
        );
    }
}

#[test]
fn box_junctions_meet_horizontal_and_vertical_neighbours() {
    for scale in [1.0, 2.0] {
        let edge = |s, axis: usize, far: bool| {
            let mut bands = Vec::new();
            for op in symbol(s, scale, 0, 0).ops {
                if let Op::Rect { rect, .. } = op {
                    let end = if far {
                        [7.0, 15.0][axis] - rect[axis + 2]
                    } else {
                        0.0
                    };
                    if (rect[axis] - end).abs() < f32::EPSILON {
                        bands.push([rect[1 - axis], rect[3 - axis]]);
                    }
                }
            }
            bands
        };
        for (junction, horizontal, vertical) in [("┼", "─", "│"), ("╋", "━", "┃"), ("╬", "═", "║")]
        {
            for (axis, line) in [horizontal, vertical].into_iter().enumerate() {
                let bands = edge(line, axis, false);
                assert_eq!(bands.len(), if junction == "╬" { 2 } else { 1 });
                assert_eq!(edge(junction, axis, true), bands);
                assert_eq!(edge(junction, axis, false), edge(line, axis, true));
            }
        }
    }
}

#[test]
fn shade_density_stays_continuous_across_odd_cell_dimensions() {
    for (s, fraction) in [("░", 0.25), ("▒", 0.5), ("▓", 0.75)] {
        let mut area = 0.0;
        for row in 0..2 {
            for col in 0..2 {
                for op in symbol(s, 1.0, row, col).ops {
                    if let Op::Rect { rect, .. } = op {
                        area += rect[2] * rect[3];
                    }
                }
            }
        }
        assert!((area / (14.0 * 30.0) - fraction).abs() < f32::EPSILON);
    }
}

#[test]
fn scrolling_rebuilds_shades_only_when_the_pattern_shifts() {
    let size = Size { cols: 1, rows: 4 };
    let mut grid = RunGrid::from_saved(muxy_protocol::SavedScreen {
        size,
        graphics: muxy_protocol::Graphics::default(),
        cursor: muxy_protocol::Cursor {
            row: 0,
            col: 0,
            shape: muxy_protocol::CursorShape::default(),
            visible: false,
        },
        rows: vec![],
        reason: None,
    });
    let scheme = ColorScheme::named("Muxy", true);
    for (height, shift, reuse) in [(15.0, 1, false), (15.0, 2, true), (16.0, 1, true)] {
        let mut appearance = Appearance::new(&TerminalSettings::default(), &scheme, Env::default());
        appearance.font.height = height;
        let mut pane = PanePaint::new(size, Rc::new(appearance));
        grid.rows = ["a", "b", "▒", "╬"].map(|s| vec![run(s, 1)]).into();
        pane.patch(&grid, &Damage::All, None, None, Highlights::default());
        let shade = pane.row(2);
        let joint = pane.row(3);
        grid.rows.rotate_left(shift);
        pane.patch(&grid, &Damage::All, None, None, Highlights::default());
        assert_eq!(Rc::ptr_eq(&shade, &pane.row(2 - shift)), reuse);
        assert!(Rc::ptr_eq(&joint, &pane.row(3 - shift)));
    }
}

#[test]
fn balanced_padding_and_glyphs_land_on_device_pixels() {
    let mut settings = TerminalSettings {
        font_size: 11.0,
        ..TerminalSettings::default()
    };
    settings.options.padding_balance = true;
    settings.options.padding_x = [2.3, 5.2];
    settings.options.padding_y = [1.1, 4.3];
    for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
        let env = Env::new(true, scale);
        let style = Appearance::new(&settings, &ColorScheme::named("Muxy", true), env);
        let cell = [style.font.width, style.font.height];
        let mut face = style.font.style.tracking(0.0);
        face.size *= scale;
        face.line_height *= scale;
        if let Some((ascent, descent)) = rune::text::primary_extents(face) {
            let baseline = rune::text::measure_line_metrics("M", face, None)[0].baseline;
            let centered = f32::midpoint(cell[1] * scale, (ascent - descent) * face.size);
            assert!(
                (baseline - centered).abs() <= 0.501,
                "{scale}: {baseline} vs {centered}"
            );
        }
        let bounds = [10.25, 20.25, 301.7, 203.9];
        let frame = Frame::new(bounds, cell, scale, &settings.options);
        let on_pixel = |x: f32| (x * scale - (x * scale).round()).abs() < 1e-3;
        assert!(on_pixel(bounds[0] + frame.x) && on_pixel(bounds[1] + frame.y));
        assert!(on_pixel(cell[0]) && on_pixel(cell[1]));
        let x = (bounds[2] - cell[0] * f32::from(frame.size.cols) + 2.3 - 5.2) / 2.0;
        assert!((frame.x - x).abs() * scale <= 0.501);
        let rows = Rows(vec![style.row(0, &[run("M", 1)], false)]);
        let mut rt = Runtime::new(
            (style, rows, frame, bounds),
            |(style, rows, frame, bounds), _| {
                frame
                    .draw(rows, style, "grid".into(), 0.0, &[])
                    .absolute(bounds[0], bounds[1])
            },
            (400.0, 300.0),
            env,
        );
        rt.set_font_smoothing(rune::FontSmoothing::Off);
        rt.frame(0.0);
        let glyph = rt.instances().last().expect("rasterized glyph");
        assert!(
            glyph.rect[1].fract().abs() < 1e-3,
            "{scale}: {:?}",
            glyph.rect
        );
    }
}

#[test]
fn header_uses_a_strict_majority_of_visible_edge_backgrounds() {
    let a = Appearance::new(
        &TerminalSettings::default(),
        &ColorScheme::named("Muxy", true),
        Env::default(),
    );
    let mut blue = run("  ", 2);
    blue.style.bg = Ink::Indexed(4);
    let mut red = run("  ", 2);
    red.style.fg = Ink::Rgb(180, 0, 0);
    red.style.inverse = true;
    let bg = |cols, lines: &[&[Run]]| {
        let rows = Rows(
            lines
                .iter()
                .enumerate()
                .map(|(i, r)| a.row(i, r, false))
                .collect(),
        );
        rows.header_background(
            Size {
                cols,
                rows: u16::MAX,
            },
            &a.palette,
        )
    };
    let panel = [blue.clone(), red.clone(), blue.clone()];
    let split = [blue.clone(), red.clone()];
    let blue_ink = a.palette.style(blue.style).1;
    assert_eq!(bg(6, &[&panel, &panel, &[]]), Some(blue_ink));
    assert_eq!(bg(2, &[&[red.clone()]]), Some(a.palette.style(red.style).1));
    assert_eq!(bg(4, &[&split]), None);
    assert_eq!(bg(6, &[&panel, &[]]), None);
    assert_eq!(bg(2, &[&split]), Some(blue_ink));
}

fn check_numeric_update(before: &[Run], after: &[Run]) {
    let settings = TerminalSettings::default();
    let appearance = Appearance::new(&settings, &ColorScheme::named("Muxy", true), Env::default());
    let mut rt = render(&appearance, appearance.row(0, before, false).text);
    rt.update(|s, _| s.0 = appearance.row(0, after, false).text);
    rt.frame(0.0);
    assert_eq!(rt.stats.shaped, 0);
    let tree = rt.accessibility_tree();
    let (_, line) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.character_positions().is_some())
        .expect("terminal row");
    let text: String = after.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(line.value(), Some(text.as_str()));
    let expected: Vec<_> = (0_u16..)
        .zip(text.bytes())
        .map(|(i, _)| f32::from(i) * appearance.font.width)
        .collect();
    assert_eq!(line.character_positions(), Some(expected.as_slice()));
}

#[test]
fn updating_numeric_fields_reuses_the_layout_and_preserves_cell_positions() {
    let row = |a: &str, b: &str| {
        let mut runs = [run(a, 16), run(b, 18)];
        runs[1].style.fg = Ink::Indexed(3);
        runs
    };
    check_numeric_update(
        &row("worker 1234     ", "queue 5678 healthy"),
        &row("worker 4321     ", "queue 8765 healthy"),
    );
}

#[test]
fn numbered_output_reuses_the_layout_and_preserves_leading_zeroes() {
    check_numeric_update(
        &[run("001234 compiling workspace dependencies", 39)],
        &[run("004321 compiling workspace dependencies", 39)],
    );
}

#[test]
fn selected_text_meets_contrast_on_its_actual_fill() {
    use muxy_app_core::settings::TerminalColor;
    let mut settings = TerminalSettings::default();
    settings.options.selection_background = Some(TerminalColor::Rgb(0xc3_70_d3));
    settings.options.selection_foreground = Some(TerminalColor::Rgb(0xb0_60_c0));
    let a = Appearance::new(&settings, &ColorScheme::named("Muxy", true), Env::default());
    let rt = render(
        &a,
        a.highlight(
            0,
            &[run("ls", 2)],
            false,
            &Marks {
                selected: 0..2,
                ..Marks::default()
            },
        )
        .text,
    );
    let mut luminance = rt.instances().iter().map(|i| {
        let [r, g, b, _] = i.fill.map(rune::theme::srgb_decode);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    });
    let bg = luminance.next().expect("fill");
    let fg = luminance.next().expect("text");
    assert!((bg.max(fg) + 0.05) / (bg.min(fg) + 0.05) >= settings.options.minimum_contrast);
}
