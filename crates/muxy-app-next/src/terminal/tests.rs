#![allow(clippy::expect_used, reason = "Test fixtures and assertions")]

use super::*;
use muxy_app_core::settings::{CellHeight, TerminalOptions};
use muxy_protocol::Style;
use muxy_ui_next::theme::terminal;
use rune::{GridRow, Runtime, grid};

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
        let rt = render(&appearance, appearance.row(&runs, false).text);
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
            .cell(12, 1, "|", style, fg);
        let positions = |row| {
            let rt = render(&appearance, row);
            let mut xs: Vec<_> = rt.instances().iter().map(|i| i.rect[0]).collect();
            xs.sort_by(f32::total_cmp);
            xs
        };
        let reference = positions(Rc::new(expected));
        assert!(reference.len() >= if cfg!(target_os = "macos") { 5 } else { 3 });
        assert_eq!(
            positions(appearance.row(&runs, false).text),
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
    let rt = render(&appearance, appearance.row(&runs, false).text);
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
