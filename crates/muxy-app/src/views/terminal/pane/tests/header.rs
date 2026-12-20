use super::*;
use muxy_ui::runtime::{self, Color};

fn painted(cols: u16, background: muxy_protocol::Color) -> Vec<Run> {
    vec![Run {
        text: " ".repeat(usize::from(cols)),
        width: cols,
        style: Style {
            bg: background,
            ..Style::default()
        },
    }]
}

fn header_background(pane: &Entity<TerminalPane>, cx: &mut runtime::VisualTestContext) -> Color {
    pane.read_with(cx, |pane, _| pane.header_colors().0)
}

#[gpui::test]
fn the_header_follows_the_color_a_program_paints_the_screen_in(cx: &mut TestAppContext) {
    let (pane, cx) = cx.add_window_view(|_, cx| live_pane(cx));
    let changes = record(&pane, cx, |event| {
        matches!(event, PaneEvent::HeaderBackground).then_some(())
    });
    cx.run_until_parked();
    let terminal: Color = muxy_ui::color::rgb(Palette::new(true).background);
    assert_eq!(header_background(&pane, cx), terminal);
    assert_eq!(changes.borrow().len(), 0);

    pane.update(cx, |pane, cx| {
        let grid = pane.grid.as_mut().unwrap();
        let cols = grid.size.cols;
        for row in &mut grid.rows {
            *row = painted(cols, muxy_protocol::Color::Rgb(0x30, 0x40, 0x50));
        }
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(
        header_background(&pane, cx),
        muxy_ui::color::rgb(0x30_40_50)
    );
    assert_eq!(changes.borrow().len(), 1);

    pane.update(cx, |pane, cx| {
        for row in &mut pane.grid.as_mut().unwrap().rows {
            row.clear();
        }
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(header_background(&pane, cx), terminal);
    assert_eq!(changes.borrow().len(), 2);
}

#[gpui::test]
fn the_header_text_stays_readable_on_light_and_dark_app_backgrounds(cx: &mut TestAppContext) {
    let pane = cx.new(live_pane);
    pane.update(cx, |pane, _| {
        use crate::views::terminal::contrast::contrast;
        pane.palette.foreground = 0xee_dd_cc;
        pane.palette.background = 0x11_22_33;
        for background in [0xff_ff_ff, 0x00_00_00] {
            pane.header_background = Some(background);
            let text = pane.header_colors().1;
            let [first, second] = [pane.palette.foreground, pane.palette.background];
            let (chosen, other) = if text == muxy_ui::color::rgb(first) {
                (first, second)
            } else {
                assert_eq!(text, muxy_ui::color::rgb(second));
                (second, first)
            };
            assert!(contrast(chosen, background) > contrast(other, background));
        }
    });
}

#[gpui::test]
fn the_header_names_the_shell_instead_of_its_folder(cx: &mut TestAppContext) {
    let pane = cx.new(live_pane);
    pane.update(cx, |pane, cx| {
        assert_eq!(pane.header_title(), None);
        pane.metadata(MetadataEvent::Directory("/home/dev/muxy".into()), cx);
        assert_eq!(pane.header_title(), None);
        pane.metadata(
            MetadataEvent::ForegroundProcess {
                name: "-zsh".into(),
                is_shell: true,
            },
            cx,
        );
        assert_eq!(pane.header_title().as_deref(), Some("zsh"));
        pane.metadata(MetadataEvent::Title("~/muxy".into()), cx);
        assert_eq!(pane.header_title().as_deref(), Some("~/muxy"));
    });
}
