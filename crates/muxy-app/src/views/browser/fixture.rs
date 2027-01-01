use super::*;
use muxy_ui::testing::native::NativeFixtures;

impl BrowserView {
    pub(crate) fn address_focused_in(&self, window: &Window, cx: &runtime::App) -> bool {
        self.address.focus_handle(cx).is_focused(window)
    }

    pub(crate) fn suggesting(&self) -> bool {
        self.suggestions.open
    }

    pub(crate) fn address_url(&self) -> &str {
        &self.page.url
    }

    pub(crate) fn address_text<'a>(&self, cx: &'a runtime::App) -> &'a str {
        self.address.read(cx).text()
    }

    pub(crate) fn fixture_event(&mut self, event: BrowserEvent, cx: &mut Context<Self>) {
        self.page_event(event, cx);
    }

    pub(super) fn fixture_navigate(&mut self, url: &str, cx: &mut Context<Self>) -> bool {
        let simulated = self.native.simulated();
        if simulated {
            url.clone_into(&mut self.page.url);
            cx.notify();
        }
        simulated
    }

    pub(crate) fn open_menu(&self) -> Option<Menu> {
        self.open_menu
    }

    pub(crate) fn fixture_suggestions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_address(window, cx);
        self.address
            .update(cx, |field, cx| field.set_text("docs", cx));
        self.suggestions.entries = [
            ("https://docs.example.org/guide", Some("Getting started")),
            ("https://docs.example.org/reference", None),
            ("https://docs.example.org/settings", Some("Settings")),
        ]
        .map(|(url, title)| Suggestion {
            url: url.into(),
            title: title.map(String::from),
        })
        .into();
        self.suggestions.open = true;
        self.suggestions.selected = Some(1);
        cx.notify();
    }

    pub(crate) fn fixture_load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.suggestions.open = false;
        self.page.url = "https://docs.example.org/reference".into();
        self.page.loading = true;
        self.page.progress = 0.6;
        self.page.can_go_back = true;
        self.address
            .update(cx, |field, cx| field.set_text(self.page.url.clone(), cx));
        cx.notify();
    }

    pub(crate) fn fixture_address(
        &mut self,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.fixture_load(window, cx);
        url.clone_into(&mut self.page.url);
        self.sync_address(cx);
        cx.notify();
    }

    pub(crate) fn fixture_error(&mut self, cx: &mut Context<Self>) {
        self.handle(
            Event::Surface(muxy_ui::webview::Event::Failed(
                "The server did not respond.".into(),
            )),
            cx,
        );
    }

    pub(crate) fn fixture_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.page.error = None;
        self.page.loading = false;
        self.snapshot = render_snapshot(NativeFixtures::snapshot()).map(Arc::new);
        assert!(self.snapshot.is_some());
        self.open_find(window, cx);
        let Some(find) = self.find.as_mut() else {
            return;
        };
        find.input
            .update(cx, |input, cx| input.set_text("unmatched", cx));
        find.matches = Some(Matches::default());
        cx.notify();
    }
}
