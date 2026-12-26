use super::*;
use crate::views::terminal::{
    pane::TerminalPane,
    selection::{Point, Selection},
    slide::Growth,
};
use muxy_protocol::{self as wire, Color, CursorShape, Run, Style, Underline};

fn run(text: &str, width: u16, style: Style) -> Run {
    Run {
        text: text.into(),
        width,
        style,
    }
}
fn ascii(text: &str) -> Run {
    run(
        text,
        u16::try_from(text.len()).expect("short line"),
        Style::default(),
    )
}

const SHAPES: [CursorShape; 4] = [
    CursorShape::Block,
    CursorShape::Bar,
    CursorShape::Underline,
    CursorShape::Hollow,
];

fn underlines() -> Vec<Run> {
    [
        Underline::None,
        Underline::Single,
        Underline::Double,
        Underline::Curly,
        Underline::Dotted,
        Underline::Dashed,
    ]
    .into_iter()
    .zip(0_u8..)
    .map(|(underline, i)| {
        run(
            "abc ",
            4,
            Style {
                underline,
                fg: Color::Indexed(i + 2),
                underline_color: Color::Rgb(249, 125, 94),
                ..Style::default()
            },
        )
    })
    .collect()
}

fn fill(pane: &mut TerminalPane, shape: CursorShape, cx: &mut Context<TerminalPane>) {
    let grid = pane.grid.as_mut().expect("attached");
    assert!(grid.size.rows >= 10 && grid.size.cols >= 26);
    grid.rows[0] = underlines();
    grid.rows[1] = vec![
        run(
            "Bold ",
            5,
            Style {
                bold: true,
                fg: Color::Indexed(3),
                ..Style::default()
            },
        ),
        run(
            "Italic ",
            7,
            Style {
                italic: true,
                faint: true,
                ..Style::default()
            },
        ),
        run(
            "Inverse",
            7,
            Style {
                inverse: true,
                bold: true,
                italic: true,
                ..Style::default()
            },
        ),
        run(
            "Hide",
            4,
            Style {
                invisible: true,
                bg: Color::Indexed(2),
                ..Style::default()
            },
        ),
    ];
    grid.rows[2] = vec![
        run(
            "selected text",
            13,
            Style {
                strikethrough: true,
                overline: true,
                fg: Color::Rgb(240, 170, 50),
                bg: Color::Rgb(26, 42, 87),
                ..Style::default()
            },
        ),
        run("界", 2, Style::default()),
        run("e\u{301}", 1, Style::default()),
    ];
    grid.rows[3] = "┌─┬─┐│└─┴─┘ ▀▄▖▜█░▒▓⣿⡗"
        .chars()
        .map(|ch| {
            run(
                &ch.to_string(),
                1,
                Style {
                    fg: Color::Rgb(18, 52, 86),
                    ..Style::default()
                },
            )
        })
        .collect();
    grid.rows[4] = vec![ascii("https://example.com")];
    grid.rows[5] = vec![ascii("find this match")];
    grid.rows[6] = vec![ascii("$ edit")];
    grid.cursor = wire::Cursor {
        row: 6,
        col: 2,
        shape,
        visible: true,
    };
    pane.cursor_blink.enabled = false;
    pane.cursor_blink.reset();
    pane.selection = Some(Selection {
        anchor: Point { row: 2, column: 3 },
        head: Point { row: 2, column: 15 },
    });
    cx.notify();
}

impl Screens<'_> {
    pub(super) fn terminal_scenes(&mut self, panes: [PaneId; 4], scale: &str) {
        self.draw();
        self.draw();
        for focused in [true, false] {
            self.update(|model, _, cx| {
                for (id, shape) in panes.into_iter().zip(SHAPES) {
                    model
                        .terminal(&id)
                        .expect("terminal")
                        .view
                        .update(cx, |pane, cx| {
                            pane.focused = focused;
                            fill(pane, shape, cx);
                        });
                }
            });
            let state = if focused { "focused" } else { "unfocused" };
            self.capture(&format!("terminal-{scale}-{state}"));
            self.update(|model, _, cx| {
                for (id, shape) in panes.into_iter().zip(SHAPES) {
                    let pane = model.terminal(&id).expect("terminal").view.read(cx);
                    let grid = pane.displayed_grid().expect("screen");
                    assert_eq!(pane.focused, focused);
                    assert_eq!(grid.cursor.shape, shape);
                    assert!(
                        pane.cursor_blink.visible
                            && grid.cursor.visible
                            && pane.scroll.view.is_none()
                    );
                    assert!(
                        pane.selection.is_some()
                            && grid.rows[0].len() == 6
                            && grid.rows[3].len() > 19
                    );
                    assert_eq!(grid.rows[2][1].width, 2);
                }
            });
        }
        let view = self
            .window
            .update(&mut self.cx, |model, _, _| {
                model
                    .terminal(&model.active_pane().expect("active"))
                    .expect("terminal")
                    .view
                    .clone()
            })
            .expect("pane");
        self.find_link(&view, scale);
        if scale == "regular" {
            self.visual.simulate_modifiers_change(Modifiers::none());
            self.draw();
            self.terminal_details(&view);
        }
    }

    fn find_link(&mut self, view: &Entity<TerminalPane>, scale: &str) {
        self.update(|model, window, cx| {
            view.update(cx, |pane, cx| {
                pane.focused = true;
                pane.open_find(&model.theme, model.metrics, window, cx);
                let find = pane.find.as_mut().expect("find open");
                find.input
                    .update(cx, |input, cx| input.set_text("match", cx));
            });
        });
        self.draw();
        let (position, modifier) = self
            .window
            .update(&mut self.cx, |_, _, cx| {
                view.update(cx, |pane, cx| {
                    let grid = pane.grid.as_ref().expect("grid");
                    let find = pane.find.as_mut().expect("find");
                    find.results.query = "match".into();
                    find.results.total_rows = grid.history_total;
                    find.results.matches = vec![wire::SearchMatch {
                        row: grid.history_total + 5,
                        start: 10,
                        end: 15,
                    }];
                    find.results.current = Some(0);
                    cx.notify();
                    let (bounds, cell) = pane.geometry.expect("layout");
                    (
                        bounds.origin + point(cell.width * 3.0, cell.height * 4.5),
                        Modifiers::secondary_key(cx),
                    )
                })
            })
            .expect("pointer");
        self.visual.simulate_modifiers_change(modifier);
        self.visual.simulate_mouse_move(position, None, modifier);
        self.capture_after(
            &format!("terminal-{scale}-find-link"),
            self.window.into(),
            Duration::from_millis(10),
        );
        self.update(|_, window, cx| {
            view.update(cx, |pane, cx| {
                let grid = pane.displayed_grid().expect("grid");
                assert_eq!(
                    pane.find
                        .as_ref()
                        .expect("find")
                        .results
                        .highlights(grid, grid.history.len() + 5)
                        .len(),
                    1
                );
                assert!(pane.link_hover.target.is_some() && !pane.link_hover.spans.is_empty());
                pane.close_find(window, cx);
            });
        });
    }

    fn terminal_details(&mut self, view: &Entity<TerminalPane>) {
        self.update(|_, window, cx| {
            view.update(cx, |pane, cx| {
                pane.focus.focus(window, cx);
                pane.composition.text = "にほん語".into();
                let grid = pane.grid.as_ref().expect("grid");
                let frame = wire::ScreenFrame {
                    size: grid.size,
                    seq: 7,
                    reset: false,
                    rows: Vec::new(),
                    cursor: grid.cursor,
                    modes: grid.modes,
                    graphics: Some(wire::Graphics {
                        images: vec![wire::GraphicImage {
                            id: 9,
                            generation: 2,
                            width: 2,
                            height: 2,
                            rgba: vec![
                                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 225, 0, 255,
                            ]
                            .into(),
                            ..Default::default()
                        }],
                        placements: vec![wire::GraphicPlacement {
                            image: 9,
                            id: 1,
                            column: 14,
                            row: 6,
                            offset: [0, 0],
                            size: [40, 40],
                            source: [0, 0, 2, 2],
                            z: 1,
                        }],
                        ..Default::default()
                    }),
                };
                assert_eq!(pane.apply(&frame, cx), None);
            });
        });
        self.capture("terminal-images-ime");
        self.terminal_history(view);
    }

    fn terminal_history(&mut self, view: &Entity<TerminalPane>) {
        self.update(|_, window, cx| {
            view.update(cx, |pane, cx| {
                assert!(pane.focus.is_focused(window) && !pane.composition.text.is_empty());
                pane.check_picture();
                pane.composition.text.clear();
                let grid = pane.grid.as_mut().expect("grid");
                grid.history = (0..60)
                    .map(|index| wire::Row {
                        index,
                        runs: vec![ascii("history")],
                    })
                    .collect();
                grid.history_total = 60;
                grid.history_fresh = true;
                pane.scroll_rows(2.5, cx);
            });
        });
        self.capture_after(
            "terminal-history-thumb",
            self.window.into(),
            Duration::from_millis(20),
        );
        self.update(|_, _, cx| {
            view.update(cx, |pane, cx| {
                assert!(
                    pane.scroll.view.is_some()
                        && pane.scroll.pixel_remainder(pane.cell_height) < 0.0
                );
                pane.check_thumb(cx);
                pane.scroll_to_bottom(cx);
                pane.terminal.options.output_scroll_animation = true;
                pane.agent_running = false;
                let grid = pane.grid.as_mut().expect("grid");
                for row in &mut grid.rows[7..] {
                    *row = vec![ascii("scrolling")];
                }
                let mut before = grid.rows.clone();
                before.rotate_right(1);
                before[0] = vec![ascii("outgoing")];
                pane.slide.observe(
                    &before,
                    &grid.rows,
                    Growth::Rows(1),
                    cx.background_executor().now(),
                );
                assert!(pane.slide.rows(cx.background_executor().now()) > 0.0);
                cx.notify();
            });
        });
        self.capture_after(
            "terminal-slide",
            self.window.into(),
            Duration::from_millis(25),
        );
        self.update(|_, _, cx| {
            view.update(cx, |pane, cx| {
                let offset = pane.sample_slide(cx.background_executor().now());
                assert!(offset > 0.0 && offset < 1.0 && pane.slide.ghosts().count() == 1);
            });
        });
    }
}
