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

#[muxy_ui::test]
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

#[muxy_ui::test]
fn the_header_text_stays_readable_on_light_and_dark_app_backgrounds(cx: &mut TestAppContext) {
    let pane = cx.new(live_pane);
    pane.update(cx, |pane, _| {
        use muxy_ui::terminal::contrast::contrast;
        pane.appearance.palette.foreground = 0xee_dd_cc;
        pane.appearance.palette.background = 0x11_22_33;
        for background in [0xff_ff_ff, 0x00_00_00] {
            pane.header_background = Some(background);
            let text = pane.header_colors().1;
            let [first, second] = [
                pane.appearance.palette.foreground,
                pane.appearance.palette.background,
            ];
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

#[muxy_ui::test]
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

#[test]
fn the_header_and_grid_share_the_current_palette_across_style_refreshes() {
    let mut cx = TestAppContext::single();
    let mut initial = Palette::new(true);
    initial.cursor_opacity = 0.5;
    let pane = cx.new(|cx| {
        TerminalPane::new(
            initial,
            muxy_app_core::settings::TerminalSettings::default(),
            cx,
        )
    });
    pane.update(&mut cx, |pane, _| {
        assert_eq!(pane.appearance.palette, initial.surface());
        let next = Palette::new(false);
        pane.set_palette(&next);
        assert_eq!(pane.appearance.palette, next.surface());
        let update = pane.appearance.palette;
        pane.refresh_style();
        assert_eq!(pane.appearance.palette, update);
        assert_eq!(
            pane.header_colors().0,
            muxy_ui::color::rgb(update.background)
        );
    });
}
