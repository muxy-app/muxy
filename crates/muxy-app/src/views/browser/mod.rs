use muxy_ui::{Direction, Length, Paint, ScrollState, Stack};

#[cfg(all(test, target_os = "macos"))]
mod fixture;
mod pages;
#[cfg(test)]
mod tests;
mod toolbar;

use crate::l10n::{tr, tr_key};
use crate::model::capabilities::service_error;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use muxy_app_core::browser::{self, SearchEngine};
use muxy_core::capability::Feature;
#[cfg(not(test))]
use muxy_ui::browser::NativeBrowser;
use muxy_ui::browser::polybrowser::{
    BrowserEvent, FindOptions, History, HistoryOrder, HistoryQuery, Profile,
};
use muxy_ui::browser::{Event, Options};
use muxy_ui::runtime::{
    self, AppContext, Color, Context, Entity, EventEmitter, FluentBuilder, FocusHandle, Focusable,
    IntoElement, Pixels, Point, Render, Subscription, Task, Window,
};
use muxy_ui::task::{each, then};
#[cfg(test)]
use muxy_ui::testing::native::NativeBrowser;
use muxy_ui::text_input::{InputEvent, TextInput};
use muxy_ui::theme::{Metrics, Theme};

const SUGGESTIONS: u32 = 8;
const EXTERNAL_LINK_CLICK: std::time::Duration = std::time::Duration::from_secs(2);

pub(crate) enum BrowserViewEvent {
    Shortcut(runtime::Keystroke),
    Escape,
    Navigated(Option<String>),
    HistoryChanged,
    TitleChanged,
    OpenTab(String),
    Close,
    External(String),
    Focus,
    PageClicked,
    Copied,
    Favicon(String),
    Menu(Menu, Point<Pixels>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Menu {
    External,
    Profile,
    Page,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Page {
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub progress: f64,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub error: Option<LoadError>,
    pub loads: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct LoadError {
    pub url: String,
    pub message: String,
}

#[derive(Clone, Debug)]
struct Suggestion {
    url: String,
    title: Option<String>,
}

#[derive(Default)]
struct Suggestions {
    entries: Vec<Suggestion>,
    selected: Option<usize>,
    scroll: ScrollState,
    open: bool,
}

struct FindBar {
    input: Entity<TextInput>,
    found: Option<bool>,
    subscription: Subscription,
}

#[derive(Default)]
struct Presentation {
    focused: bool,
    visible: bool,
    blocked: bool,
}

pub(crate) struct BrowserView {
    pub(crate) native: Rc<NativeBrowser>,
    pub(crate) focus: FocusHandle,
    pub(crate) profile: Profile,
    pub(crate) page: Page,
    pub(crate) favicon: Option<Arc<runtime::RenderImage>>,
    pub(crate) cut_favicon: Option<Arc<runtime::RenderImage>>,
    pub(crate) zoom: f64,
    pub(crate) engine: SearchEngine,
    address: Entity<TextInput>,
    address_bounds: Rc<Cell<runtime::Bounds<Pixels>>>,
    history: Option<History>,
    suggestions: Suggestions,
    find: Option<FindBar>,
    presentation: Presentation,
    snapshot: Option<Arc<runtime::RenderImage>>,
    pointer: Rc<muxy_ui::webview::PointerState>,
    page_origin: Rc<Cell<Point<Pixels>>>,
    cursor: runtime::CursorStyle,
    menu: Option<muxy_ui::webview::OptionMenu>,
    open_menu: Option<Menu>,
    theme: Rc<Theme>,
    metrics: Metrics,
    focus_address: bool,
    editing: bool,
    selecting_element: bool,
    selection_generation: u64,
    subscriptions: Vec<Subscription>,
    _events: Task<()>,
}

impl EventEmitter<BrowserViewEvent> for BrowserView {}

pub(crate) struct Setup<'a> {
    pub profile: Profile,
    pub url: Option<&'a str>,
    pub engine: SearchEngine,
    pub focus_address: bool,
}

impl BrowserView {
    fn style(&self) -> muxy_ui::Style {
        muxy_ui::Style::new(self.theme.clone(), self.metrics)
    }

    pub(crate) fn create(
        setup: Setup<'_>,
        theme: &Rc<Theme>,
        metrics: Metrics,
        window: &mut Window,
        cx: &mut runtime::App,
    ) -> Result<Entity<Self>, String> {
        let (native, events) = NativeBrowser::new(
            #[cfg(test)]
            cx,
            window,
            &Options {
                profile: &setup.profile,
                url: setup.url,
                allows: browser::engine_loads,
            },
        )
        .map_err(|error| service_error(Feature::BrowserPanes, error))?;
        let history = setup.profile.history().ok();
        let url = setup.url.unwrap_or_default().to_owned();
        Ok(cx.new(|cx| {
            cx.on_release(|view: &mut Self, cx| {
                view.native.set_visible(false);
                view.clear_snapshot(cx);
                view.clear_cut_favicon(cx);
            })
            .detach();
            let address = cx.new(|cx| {
                TextInput::new(muxy_ui::find::input_style(theme, &metrics), cx)
                    .with_placeholder_key(tr_key!("Search or enter address"))
                    .with_accessibility_id("browser-address")
                    .with_text(display_address(&url))
            });
            let subscriptions = address_subscriptions(&address, window, cx);
            let events = each(cx, events, Self::handle);
            Self {
                native: Rc::new(native),
                focus: cx.focus_handle(),
                profile: setup.profile,
                page: Page {
                    url,
                    loading: setup.url.is_some(),
                    ..Page::default()
                },
                favicon: None,
                cut_favicon: None,
                zoom: 1.0,
                engine: setup.engine,
                address,
                address_bounds: Rc::default(),
                history,
                suggestions: Suggestions::default(),
                find: None,
                presentation: Presentation::default(),
                snapshot: None,
                pointer: Rc::default(),
                page_origin: Rc::default(),
                cursor: runtime::CursorStyle::Arrow,
                menu: None,
                open_menu: None,
                theme: theme.clone(),
                metrics,
                focus_address: setup.focus_address,
                editing: false,
                selecting_element: false,
                selection_generation: 0,
                subscriptions,
                _events: events,
            }
        }))
    }

    pub(crate) fn follow_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.subscriptions = address_subscriptions(&self.address, window, cx);
        if let Some(input) = self.find.as_ref().map(|find| find.input.clone()) {
            let subscription = find_subscription(&input, window, cx);
            if let Some(find) = &mut self.find {
                find.subscription = subscription;
            }
        }
    }

    pub(crate) fn title(&self) -> Option<&str> {
        browser::display_title(&self.page.title, Some(&self.page.url))
    }

    pub(crate) fn is_blank(&self) -> bool {
        browser::is_blank(&self.page.url) && !self.page.loading
    }

    fn handle(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Page { navigation, event } => {
                if self.native.is_current_navigation(navigation) {
                    self.page_event(event, cx);
                }
            }
            Event::ContextMenu(position) => {
                if self.presentation.visible && !self.presentation.blocked && self.shows_page() {
                    cx.emit(BrowserViewEvent::Menu(
                        Menu::Page,
                        self.page_origin.get() + position,
                    ));
                }
            }
            Event::Surface(event) => match event {
                muxy_ui::webview::Event::Snapshot {
                    id,
                    generation,
                    image,
                } => {
                    if self.native.accept_frame(id, generation)
                        && let Some(image) = render_snapshot(image)
                    {
                        self.clear_snapshot(cx);
                        self.snapshot = Some(Arc::new(image));
                    }
                }
                muxy_ui::webview::Event::Cursor(cursor) => self.cursor = cursor,
                muxy_ui::webview::Event::Copied(text) => {
                    cx.write_to_clipboard(runtime::ClipboardItem::new_string(text));
                }
                muxy_ui::webview::Event::Menu(menu) => self.menu = menu,
                muxy_ui::webview::Event::Failed(message) => {
                    self.page.loading = false;
                    self.fail(self.page.url.clone(), message, cx);
                }
                muxy_ui::webview::Event::Escape => {
                    self.cancel_element_picker(cx);
                    cx.emit(BrowserViewEvent::Escape);
                }
                _ => (),
            },
            Event::Escape => {
                self.cancel_element_picker(cx);
                cx.emit(BrowserViewEvent::Escape);
            }
            Event::Shortcut(keystroke) => cx.emit(BrowserViewEvent::Shortcut(keystroke)),
            Event::Clicked => cx.emit(BrowserViewEvent::PageClicked),
            Event::Snapshot { id, image } => {
                if self.native.is_current_snapshot(id)
                    && let Some(image) = render_snapshot(image)
                {
                    self.clear_snapshot(cx);
                    self.snapshot = Some(Arc::new(image));
                }
            }
        }
        cx.notify();
    }

    fn page_event(&mut self, event: BrowserEvent, cx: &mut Context<Self>) {
        match event {
            BrowserEvent::LoadStarted { .. } => {
                self.cancel_element_picker(cx);
                self.page.loads += 1;
                self.page.loading = true;
                if self.page.error.take().is_some() {
                    self.sync_address(cx);
                }
                self.page.title.clear();
            }
            BrowserEvent::UrlChanged { url } => {
                self.page.url.clone_from(&url);
                self.sync_address(cx);
                cx.emit(BrowserViewEvent::Navigated(Some(url)));
            }
            BrowserEvent::TitleChanged { title } => {
                self.page.title = title;
                cx.emit(BrowserViewEvent::TitleChanged);
            }
            BrowserEvent::LoadFinished { .. } => {
                self.page.loading = false;
                self.page.progress = 1.0;
                if self.presentation.visible && !self.presentation.blocked {
                    self.native.snapshot();
                }
            }
            BrowserEvent::LoadFailed { url, error } => {
                self.page.loading = false;
                self.fail(url, error, cx);
            }
            BrowserEvent::ProgressChanged { progress } => {
                self.page.progress = progress;
                let request_in_flight = progress > 0.0 && progress < 1.0;
                if request_in_flight {
                    self.page.loading = true;
                }
            }
            BrowserEvent::NavigationStateChanged {
                can_go_back,
                can_go_forward,
            } => {
                self.page.can_go_back = can_go_back;
                self.page.can_go_forward = can_go_forward;
                cx.emit(BrowserViewEvent::HistoryChanged);
            }
            BrowserEvent::FaviconChanged { url } => cx.emit(BrowserViewEvent::Favicon(url)),
            BrowserEvent::NewWindowRequested { url } => {
                if browser::engine_loads(&url) {
                    cx.emit(BrowserViewEvent::OpenTab(url));
                }
            }
            BrowserEvent::CloseRequested => cx.emit(BrowserViewEvent::Close),
            BrowserEvent::ExternalLinkRequested { url }
                if self.native.clicked_within(EXTERNAL_LINK_CLICK) =>
            {
                cx.emit(BrowserViewEvent::External(url));
            }
            _ => {}
        }
    }

    pub(crate) fn submit(&mut self, input: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = browser::resolve_input(input, self.engine) else {
            return;
        };
        self.load(&url, cx);
        self.suggestions.open = false;
        self.focus.focus(window, cx);
        self.native.focus();
    }

    pub(crate) fn load(&mut self, url: &str, cx: &mut Context<Self>) {
        self.page.error = None;
        #[cfg(all(test, target_os = "macos"))]
        if self.fixture_navigate(url, cx) {
            return;
        }
        if let Err(error) = self.native.browser().load_url(url) {
            self.fail(url.to_owned(), error.to_string(), cx);
        } else {
            self.page.loading = true;
            self.address
                .update(cx, |input, cx| input.set_text(display_address(url), cx));
        }
        cx.notify();
    }

    fn fail(&mut self, url: String, message: String, cx: &mut Context<Self>) {
        self.page.error = Some(LoadError { url, message });
        self.sync_address(cx);
    }

    fn sync_address(&mut self, cx: &mut Context<Self>) {
        if self.editing {
            return;
        }
        let url = self
            .page
            .error
            .as_ref()
            .map_or(&self.page.url, |error| &error.url);
        let url = display_address(url);
        self.address.update(cx, |input, cx| input.set_text(url, cx));
    }

    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        if let Some(error) = self.page.error.take() {
            self.load(&error.url, cx);
            return;
        }
        let _ = self.native.browser().reload();
        cx.notify();
    }

    pub(crate) fn stop(&mut self, cx: &mut Context<Self>) {
        let _ = self.native.browser().stop();
        self.page.loading = false;
        cx.notify();
    }

    pub(crate) fn go_back(&mut self, cx: &mut Context<Self>) {
        self.page.error = None;
        self.sync_address(cx);
        let _ = self.native.browser().go_back();
        cx.notify();
    }

    pub(crate) fn go_forward(&mut self, cx: &mut Context<Self>) {
        self.page.error = None;
        self.sync_address(cx);
        let _ = self.native.browser().go_forward();
        cx.notify();
    }

    pub(crate) fn set_zoom(&mut self, zoom: f64, cx: &mut Context<Self>) {
        self.zoom = zoom.clamp(browser::MIN_ZOOM, browser::MAX_ZOOM);
        let _ = self.native.browser().set_zoom(self.zoom);
        cx.notify();
    }

    pub(crate) fn toggle_inspector(&mut self) -> Result<(), String> {
        let browser = self.native.browser();
        if browser.is_devtools_open() {
            browser.close_devtools().map_err(|error| error.to_string())
        } else {
            browser.open_devtools().map_err(|error| {
                tr!("Could not open the inspector: %@", error.to_string()).to_string()
            })
        }
    }

    pub(crate) fn toggle_element_picker(&mut self, cx: &mut Context<Self>) {
        if self.selecting_element {
            self.cancel_element_picker(cx);
            return;
        }
        if self.is_blank() || self.page.error.is_some() {
            return;
        }
        self.selection_generation = self.selection_generation.wrapping_add(1);
        let generation = self.selection_generation;
        self.selecting_element = true;
        cx.notify();

        let (sender, result) = async_channel::bounded(1);
        if let Err(error) = self.native.browser().run_script(
            &browser::automation::element_picker_script(&accent_hex(self.theme.accent)),
            move |result| {
                let _ = sender.try_send(result.map_err(|error| error.to_string()));
            },
        ) {
            crate::diagnostics::event("browser.picker", format_args!("start error={error}"));
            self.selecting_element = false;
            cx.notify();
            return;
        }
        then(
            cx,
            async move { result.recv().await },
            move |view, result, cx| {
                if view.selection_generation != generation {
                    return;
                }
                view.selecting_element = false;
                let copied = result
                    .map_err(|error| error.to_string())
                    .and_then(|result| result)
                    .and_then(|json| {
                        let selection = serde_json::from_str::<serde_json::Value>(&json)
                            .map_err(|error| error.to_string())?;
                        if selection.is_null() {
                            Ok(None)
                        } else {
                            element_clipboard_text(&selection)
                                .map(Some)
                                .ok_or_else(|| "invalid element selection".to_owned())
                        }
                    });
                match copied {
                    Ok(Some(text)) => {
                        cx.write_to_clipboard(runtime::ClipboardItem::new_string(text));
                        cx.emit(BrowserViewEvent::Copied);
                    }
                    Ok(None) => (),
                    Err(error) => crate::diagnostics::event(
                        "browser.picker",
                        format_args!("selection error={error}"),
                    ),
                }
                cx.notify();
            },
        )
        .detach();
    }

    fn cancel_element_picker(&mut self, cx: &mut Context<Self>) {
        if !self.selecting_element {
            return;
        }
        self.selecting_element = false;
        self.selection_generation = self.selection_generation.wrapping_add(1);
        if let Err(error) =
            self.native
                .browser()
                .run_script(browser::automation::CANCEL_ELEMENT_PICKER, |result| {
                    if let Err(error) = result {
                        crate::diagnostics::event(
                            "browser.picker",
                            format_args!("cancel error={error}"),
                        );
                    }
                })
        {
            crate::diagnostics::event("browser.picker", format_args!("cancel error={error}"));
        }
        cx.notify();
    }

    pub(crate) fn focus_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_address = false;
        self.native.blur();
        self.address.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn address_focused(&mut self, cx: &mut Context<Self>) {
        self.editing = true;
        self.address.update(cx, TextInput::select_all_text);
        self.update_suggestions("", cx);
        self.suggestions.open = true;
        cx.notify();
    }

    fn address_blurred(&mut self, cx: &mut Context<Self>) {
        self.editing = false;
        self.suggestions.open = false;
        self.sync_address(cx);
        cx.notify();
    }

    fn address_event(
        &mut self,
        input: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Changed => {
                let query = input.read(cx).text().to_owned();
                self.update_suggestions(&query, cx);
                self.suggestions.open = true;
            }
            InputEvent::Submitted => {
                let chosen = self
                    .suggestions
                    .selected
                    .filter(|_| self.suggestions.open)
                    .and_then(|index| self.suggestions.entries.get(index))
                    .map(|suggestion| suggestion.url.clone());
                let text = chosen.unwrap_or_else(|| input.read(cx).text().to_owned());
                self.submit(&text, window, cx);
            }
            InputEvent::Cancelled => {
                if self.suggestions.open {
                    self.suggestions.open = false;
                } else {
                    self.address_blurred(cx);
                    self.focus.focus(window, cx);
                    self.native.focus();
                }
            }
        }
        cx.notify();
    }

    fn update_suggestions(&mut self, query: &str, cx: &mut Context<Self>) {
        let query = query.trim();
        let entries = self
            .history
            .as_ref()
            .and_then(|history| {
                let mut request = HistoryQuery::new().limit(SUGGESTIONS);
                if !query.is_empty() {
                    request = request.text(query).order(HistoryOrder::MostVisited);
                }
                history.entries(&request).ok()
            })
            .unwrap_or_default();
        self.suggestions.entries = entries
            .into_iter()
            .map(|entry| Suggestion {
                url: entry.url,
                title: entry.title.filter(|title| !title.is_empty()),
            })
            .collect();
        self.suggestions.selected = None;
        self.suggestions.scroll.reveal_item(0);
        cx.notify();
    }

    fn leave_suggestion(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.suggestions.selected == Some(index) {
            self.highlight_suggestion(None, cx);
        }
    }

    fn highlight_suggestion(&mut self, selected: Option<usize>, cx: &mut Context<Self>) {
        if self.suggestions.selected != selected {
            self.suggestions.selected = selected;
            cx.notify();
        }
    }

    fn move_suggestion(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        if !self.suggestions.open || self.suggestions.entries.is_empty() {
            return false;
        }
        let count = self.suggestions.entries.len();
        self.suggestions.selected = match (self.suggestions.selected, down) {
            (None, true) => Some(0),
            (None, false) => Some(count - 1),
            (Some(index), true) => (index + 1 < count).then_some(index + 1),
            (Some(index), false) => index.checked_sub(1),
        };
        self.suggestions
            .scroll
            .reveal_item(self.suggestions.selected.unwrap_or(0));
        cx.notify();
        true
    }

    pub(crate) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = &self.find {
            find.input.update(cx, TextInput::select_all_text);
            find.input.focus_handle(cx).focus(window, cx);
            return;
        }
        let (theme, metrics) = (&self.theme, self.metrics);
        let input = cx.new(|cx| {
            TextInput::new(muxy_ui::find::input_style(theme, &metrics), cx)
                .with_placeholder_key(tr_key!("Find on page"))
                .with_accessibility_id("browser-find-input")
                .with_key_context(crate::shortcuts::TERMINAL_SEARCH_INPUT)
        });
        let subscription = find_subscription(&input, window, cx);
        input.focus_handle(cx).focus(window, cx);
        self.native.blur();
        self.find = Some(FindBar {
            input,
            found: None,
            subscription,
        });
        cx.notify();
    }

    pub(crate) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.take().is_some() {
            let _ = self.native.browser().clear_find();
            self.focus_address = false;
            self.focus.focus(window, cx);
            self.native.focus();
            cx.notify();
        }
    }

    pub(crate) fn step_find(&mut self, backwards: bool, cx: &mut Context<Self>) {
        let Some(find) = &self.find else {
            return;
        };
        let query = find.input.read(cx).text().to_owned();
        self.find_text(&query, backwards, cx);
    }

    fn find_text(&mut self, query: &str, backwards: bool, cx: &mut Context<Self>) {
        if query.is_empty() {
            let _ = self.native.browser().clear_find();
            return;
        }
        let options = FindOptions {
            backwards,
            ..FindOptions::default()
        };
        let (sender, found) = async_channel::bounded(1);
        let asked = query.to_owned();
        if self
            .native
            .browser()
            .find(query, options, move |result| {
                let _ = sender.try_send(result.unwrap_or(false));
            })
            .is_err()
        {
            return;
        }
        then(
            cx,
            async move { found.recv().await },
            move |view, result, cx| {
                let Ok(found) = result else {
                    return;
                };
                if let Some(find) = &mut view.find
                    && find.input.read(cx).text() == asked
                {
                    find.found = Some(found);
                    cx.notify();
                }
            },
        )
        .detach();
    }

    pub(crate) fn set_favicon(
        &mut self,
        image: Option<Arc<runtime::RenderImage>>,
        cx: &mut Context<Self>,
    ) {
        self.clear_cut_favicon(cx);
        self.cut_favicon = image.as_deref().and_then(muxy_ui::icon::cut::bitmap);
        self.favicon = image;
        cx.notify();
    }

    pub(crate) fn refresh_theme(
        &mut self,
        theme: &Rc<Theme>,
        metrics: Metrics,
        cx: &mut Context<Self>,
    ) {
        self.theme = theme.clone();
        self.metrics = metrics;
        for input in std::iter::once(&self.address).chain(self.find.iter().map(|find| &find.input))
        {
            input.update(cx, |input, cx| {
                input.set_style(muxy_ui::find::input_style(theme, &metrics), cx);
            });
        }
    }

    pub(crate) fn present(
        &mut self,
        visible: bool,
        blocked: bool,
        focused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !visible || blocked {
            self.cancel_element_picker(cx);
        }
        let focused = focused && visible && !blocked;
        let focus_changed = self.presentation.focused != focused;
        self.presentation.focused = focused;
        self.native
            .set_focused(focused && !self.inputs_focused(window, cx));
        if focus_changed && !focused {
            self.native.blur();
        }
        if self.presentation.visible != visible || self.presentation.blocked != blocked {
            let was_shown =
                self.shows_page() && self.presentation.visible && !self.presentation.blocked;
            if was_shown && visible && blocked {
                self.native.snapshot();
            }
            if !visible {
                self.clear_snapshot(cx);
            }
            self.presentation.visible = visible;
            self.presentation.blocked = blocked;
            self.native
                .set_visible(visible && !blocked && self.shows_page());
            cx.notify();
        }
        if focus_changed && focused {
            if self.focus_address || self.is_blank() {
                self.focus_address(window, cx);
            } else if !self.inputs_focused(window, cx) {
                self.native.focus();
            }
        }
    }

    pub(crate) fn set_open_menu(&mut self, menu: Option<Menu>, cx: &mut Context<Self>) {
        if self.open_menu != menu {
            self.open_menu = menu;
            cx.notify();
        }
    }

    fn choose(&mut self, option: Option<usize>, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            self.native.choose(option);
            cx.notify();
        }
    }

    fn inputs_focused(&self, window: &Window, cx: &runtime::App) -> bool {
        self.address.focus_handle(cx).is_focused(window)
            || self
                .find
                .as_ref()
                .is_some_and(|find| find.input.focus_handle(cx).is_focused(window))
    }

    fn shows_page(&self) -> bool {
        self.page.error.is_none() && !self.is_blank()
    }

    fn clear_cut_favicon(&mut self, cx: &mut runtime::App) {
        if let Some(image) = self.cut_favicon.take() {
            cx.defer(move |cx| cx.drop_image(image, None));
        }
    }

    fn clear_snapshot(&mut self, cx: &mut runtime::App) {
        if let Some(image) = self.snapshot.take() {
            cx.defer(move |cx| cx.drop_image(image, None));
        }
    }
}

impl Focusable for BrowserView {
    fn focus_handle(&self, _: &runtime::App) -> FocusHandle {
        self.focus.clone()
    }
}

fn accent_hex(color: Color) -> String {
    let [r, g, b, _] = muxy_ui::color::channels(color);
    format!(
        "#{:02x}{:02x}{:02x}",
        accent_channel(r),
        accent_channel(g),
        accent_channel(b)
    )
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn accent_channel(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn element_clipboard_text(selection: &serde_json::Value) -> Option<String> {
    use browser::automation::{ELEMENT_HTML_LIMIT, ELEMENT_TEXT_LIMIT};
    let url = selection.get("url")?.as_str()?;
    let html_source = selection.get("html")?.as_str()?;
    let text = selection.get("text")?.as_str()?;
    let html_truncated = selection
        .get("htmlTruncated")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let text_truncated = selection
        .get("textTruncated")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let (html, html_excerpted) = match html_source.char_indices().nth(ELEMENT_HTML_LIMIT) {
        Some((end, _)) => (&html_source[..end], true),
        None => (html_source, false),
    };
    let mut copied = format!("Page: {url}\n\nHTML:\n{html}");
    if html_excerpted || html_truncated {
        copied.push_str("\n… [remaining HTML omitted to save tokens]");
    }
    let (text, text_excerpted) = match text.char_indices().nth(ELEMENT_TEXT_LIMIT) {
        Some((end, _)) => (&text[..end], true),
        None => (text, false),
    };
    if !text.trim().is_empty() {
        copied.push_str("\n\nText:\n");
        copied.push_str(text);
        if text_truncated || text_excerpted {
            copied.push_str("\n\n[Text truncated by Muxy at its 1,000,000-character safety limit]");
        }
    }
    Some(copied)
}

fn display_address(url: &str) -> String {
    if browser::is_blank(url) {
        String::new()
    } else {
        url.to_owned()
    }
}

fn render_snapshot(snapshot: muxy_ui::webview::Snapshot) -> Option<runtime::RenderImage> {
    let pixels = image::RgbaImage::from_raw(snapshot.width, snapshot.height, snapshot.bgra)?;
    Some(runtime::RenderImage::new([image::Frame::new(pixels)]))
}

impl Render for BrowserView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (native, pointer) = (self.native.clone(), self.pointer.clone());
        let page_origin = self.page_origin.clone();
        let cursor = self.cursor;
        let drawn = NativeBrowser::DRAWN_BY_APP;
        #[cfg(test)]
        let drawn = drawn || self.native.simulated();
        let shown = self.presentation.visible && !self.presentation.blocked && self.shows_page();
        let style = &self.style();
        let content = Stack::block(&self.style())
            .relative()
            .flexible()
            .min_height(Length::ZERO)
            .clip(true)
            .background(Paint::Bg)
            .children(
                self.snapshot
                    .clone()
                    .filter(|_| (drawn || self.presentation.blocked) && self.shows_page())
                    .map(|image| muxy_ui::Image::snapshot(style, image, muxy_ui::Radius::px(0.))),
            )
            .when(self.is_blank() && self.page.error.is_none(), |content| {
                content.child(pages::start(self.engine, style, cx))
            })
            .children(
                self.page
                    .error
                    .clone()
                    .map(|error| pages::error(&error, style, cx)),
            )
            .child(pointer.surface(
                style,
                drawn && shown,
                cursor,
                move |bounds, clip, scale| {
                    page_origin.set(bounds.origin);
                    native.sync(bounds, clip, 0.0, scale);
                    native.set_visible(shown);
                },
                self.native.clone().into(),
            ))
            .children(self.menu.as_ref().map(|menu| {
                menu.popup(
                    style,
                    "page-options",
                    super::webview::option_id,
                    cx.listener(|view, choice, _, cx| view.choose(*choice, cx)),
                )
                .into_any_element()
            }));
        Stack::new(&self.style())
            .direction(Direction::Column)
            .track_focus(&self.focus)
            .key_context(crate::shortcuts::BROWSER)
            .when(drawn, |page| {
                page.on_key_down(
                    cx.listener(|view, event: &runtime::KeyDownEvent, window, cx| {
                        if !view.inputs_focused(window, cx) {
                            view.native.key(&event.keystroke, true, || {
                                cx.read_from_clipboard().and_then(|item| item.text())
                            });
                            cx.stop_propagation();
                        }
                    }),
                )
                .on_key_up(cx.listener(
                    |view, event: &runtime::KeyUpEvent, window, cx| {
                        if !view.inputs_focused(window, cx) {
                            view.native.key(&event.keystroke, false, || None);
                            cx.stop_propagation();
                        }
                    },
                ))
            })
            .fill()
            .min_width(Length::ZERO)
            .min_height(Length::ZERO)
            .background(Paint::Bg)
            .on_press(
                runtime::MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(BrowserViewEvent::Focus)),
            )
            .child(toolbar::render(self, window, cx))
            .children(toolbar::find_bar(self, cx))
            .child(content)
            .children(toolbar::suggestions(self, cx))
    }
}

pub(crate) fn placeholder(
    reason: &str,
    disabled: bool,
    style: &muxy_ui::Style,
) -> runtime::AnyElement {
    let hint = disabled.then(|| {
        muxy_ui::accessibility::label(
            "browser-placeholder-hint",
            tr!("Enable it in Settings → Browser."),
        )
    });
    let message = muxy_ui::empty_state::message(
        style,
        muxy_ui::icon::Icon::Globe,
        muxy_ui::accessibility::label("browser-placeholder", reason.to_owned()),
        hint.unwrap_or_else(muxy_ui::empty),
        vec![],
    );
    muxy_ui::empty_state::pane(style, "browser-placeholder-pane", message).into_any_element()
}

fn find_subscription(
    input: &Entity<TextInput>,
    window: &mut Window,
    cx: &mut Context<BrowserView>,
) -> Subscription {
    cx.subscribe_in(
        input,
        window,
        |view, input, event, window, cx| match event {
            InputEvent::Changed => {
                if let Some(find) = &mut view.find {
                    find.found = None;
                }
                let query = input.read(cx).text().to_owned();
                view.find_text(&query, false, cx);
            }
            InputEvent::Submitted => view.step_find(false, cx),
            InputEvent::Cancelled => view.close_find(window, cx),
        },
    )
}

fn address_subscriptions(
    address: &Entity<TextInput>,
    window: &mut Window,
    cx: &mut Context<BrowserView>,
) -> Vec<Subscription> {
    vec![
        cx.subscribe_in(address, window, BrowserView::address_event),
        cx.on_focus(&address.focus_handle(cx), window, |view, _, cx| {
            view.address_focused(cx);
        }),
        cx.on_blur(&address.focus_handle(cx), window, |view, _, cx| {
            view.address_blurred(cx);
        }),
    ]
}
