use super::*;
use muxy_ui::testing::native::NativeFixtures;
use muxy_ui::webview::MenuOption;

impl Webview {
    pub(crate) fn fixture_loaded(&mut self, cx: &mut Context<Self>) {
        assert!(self.native.simulated());
        self.handle(Event::Loaded, cx);
        self.snapshot = render_snapshot(NativeFixtures::snapshot()).map(Arc::new);
        assert!(self.snapshot.is_some());
        cx.notify();
    }

    pub(crate) fn fixture_options(&mut self, open: bool, cx: &mut Context<Self>) {
        let menu = open.then(|| OptionMenu {
            anchor: runtime::Bounds::new(
                runtime::point(px(24.), px(40.)),
                runtime::size(px(210.), px(28.)),
            ),
            options: [
                ("Format", true, false, false),
                ("Unavailable", false, false, false),
                ("Plain text", false, true, true),
                ("Markdown", false, true, false),
            ]
            .map(|(label, heading, enabled, selected)| MenuOption {
                label: label.into(),
                heading,
                enabled,
                selected,
            })
            .into(),
        });
        self.handle(Event::Menu(menu), cx);
    }
}
