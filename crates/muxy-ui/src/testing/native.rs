use crate::{ServiceError, browser, webview};
use async_channel::Receiver;
use gpui::{App, Bounds, CursorStyle, Keystroke, Pixels, Rgba, Window};
use std::cell::Cell;
use std::rc::Rc;

#[derive(Debug)]
pub struct NativeFixtures;

impl gpui::Global for NativeFixtures {}

#[derive(Debug)]
pub struct Surface<T> {
    live: Option<T>,
    bounds: Cell<Option<Bounds<Pixels>>>,
    visible: Cell<bool>,
}

pub type NativeWebview = Surface<webview::NativeWebview>;
pub type NativeBrowser = Surface<browser::NativeBrowser>;

impl<T> Surface<T> {
    fn create<E, Error>(
        cx: &App,
        open: impl FnOnce() -> Result<(T, Receiver<E>), Error>,
    ) -> Result<(Self, Receiver<E>), Error> {
        let (live, events) = if cx.has_global::<NativeFixtures>() {
            (None, async_channel::unbounded().1)
        } else {
            let (live, events) = open()?;
            (Some(live), events)
        };
        Ok((
            Self {
                live,
                bounds: Cell::default(),
                visible: Cell::default(),
            },
            events,
        ))
    }

    pub fn simulated(&self) -> bool {
        self.live.is_none()
    }

    pub fn visible_bounds(&self) -> Option<Bounds<Pixels>> {
        self.bounds
            .get()
            .filter(|area| self.visible.get() && !area.is_empty())
    }
}

impl<T> std::ops::Deref for Surface<T> {
    type Target = T;

    #[allow(
        clippy::expect_used,
        reason = "Unmodelled native calls must fail the screenshot test"
    )]
    fn deref(&self) -> &T {
        self.live
            .as_ref()
            .expect("unexpected native call in a surface fixture")
    }
}

macro_rules! surface {
    ($native:ty) => {
        impl Surface<$native> {
            pub const DRAWN_BY_APP: bool = <$native>::DRAWN_BY_APP;

            pub fn move_to_window(&self, window: &Window) -> Result<(), String> {
                self.live
                    .as_ref()
                    .map_or(Ok(()), |live| live.move_to_window(window))
            }

            pub fn set_visible(&self, visible: bool) {
                self.visible.set(visible);
                if let Some(live) = &self.live {
                    live.set_visible(visible);
                }
            }

            forward! {
                focus();
                blur();
                set_focused(focused: bool);
                set_shortcuts(modal: bool, shortcuts: Rc<Vec<Keystroke>>);
                set_mouse_passthrough(enabled: bool);
                set_grips(grips: &[(Bounds<Pixels>, CursorStyle)]);
                occlude(covers: &[webview::Cover], window: &mut Window);
                occlude_also(cover: impl Into<webview::Cover>);
                pointer(event: webview::Pointer);
            }
        }
    };
}

macro_rules! forward {
    ($($method:ident($($arg:ident: $ty:ty),*);)*) => {
        $(pub fn $method(&self, $($arg: $ty),*) {
            if let Some(live) = &self.live {
                live.$method($($arg),*);
            }
        })*
    };
}

surface!(browser::NativeBrowser);
surface!(webview::NativeWebview);

#[cfg(target_os = "linux")]
type BrowserError = ServiceError<webview::Failure>;
#[cfg(not(target_os = "linux"))]
type BrowserError = ServiceError;

impl NativeBrowser {
    pub fn find(
        &self,
        query: &str,
        step: browser::FindStep,
        done: impl FnOnce(Option<browser::Matches>) + Send + 'static,
    ) {
        if let Some(live) = &self.live {
            live.find(query, step, done);
        }
    }

    pub fn clear_find(&self) {
        if let Some(live) = &self.live {
            live.clear_find();
        }
    }

    pub fn new(
        cx: &App,
        window: &Window,
        options: &browser::Options<'_>,
    ) -> Result<(Self, Receiver<browser::Event>), BrowserError> {
        Self::create(cx, || browser::NativeBrowser::new(window, options))
    }

    pub fn sync(&self, bounds: Bounds<Pixels>, clip: Bounds<Pixels>, radius: f64, scale: f32) {
        self.bounds.set(Some(bounds.intersect(&clip)));
        if let Some(live) = &self.live {
            live.sync(bounds, clip, radius, scale);
        }
    }

    pub fn snapshot(&self) -> u64 {
        self.live
            .as_ref()
            .map_or(1, browser::NativeBrowser::snapshot)
    }
}

#[derive(Debug)]
pub struct Spare(Option<webview::Spare>);

impl Spare {
    pub fn new(cx: &App) -> Result<Self, ServiceError> {
        if cx.has_global::<NativeFixtures>() {
            return Ok(Self(None));
        }
        webview::Spare::new().map(|spare| Self(Some(spare)))
    }

    pub fn ready(&self) -> bool {
        self.0.as_ref().is_none_or(webview::Spare::ready)
    }
}

impl NativeWebview {
    pub fn square_top_corners(&self) {
        if let Some(live) = &self.live {
            live.square_top_corners();
        }
    }

    pub fn new(
        cx: &App,
        window: &Window,
        spare: Option<Spare>,
        source: webview::assets::Source,
        script: &str,
        background: Rgba,
    ) -> Result<(Self, Receiver<webview::Event>), ServiceError> {
        Self::create(cx, || {
            let spare = spare.and_then(|spare| spare.0);
            webview::NativeWebview::new(window, spare, source, script, background)
        })
    }

    pub fn sync(
        &self,
        bounds: Bounds<Pixels>,
        clip: Bounds<Pixels>,
        background: Rgba,
        radius: f64,
        scale: f32,
    ) {
        self.bounds.set(Some(bounds.intersect(&clip)));
        if let Some(live) = &self.live {
            live.sync(bounds, clip, background, radius, scale);
        }
    }

    pub fn order_front(views: &[&Self]) {
        let live: Vec<_> = views.iter().filter_map(|view| view.live.as_ref()).collect();
        if !live.is_empty() {
            webview::NativeWebview::order_front(&live);
        }
    }

    pub fn generation(&self) -> u64 {
        self.live
            .as_ref()
            .map_or(1, webview::NativeWebview::generation)
    }

    forward! {
        snapshot();
        evaluate(script: &str);
        install_script(script: &str);
        set_hit_regions(regions: Option<&[Bounds<Pixels>]>);
    }
}

impl NativeFixtures {
    pub fn snapshot() -> webview::Snapshot {
        let mut bgra = Vec::new();
        for y in 0..96 {
            for x in 0..144 {
                let color = if y < 10 {
                    [114, 85, 59, 255]
                } else if (12..130).contains(&x) && y % 16 < 3 && y > 16 {
                    [116, 95, 78, 255]
                } else {
                    [69, 52, 41, 255]
                };
                bgra.extend(color);
            }
        }
        webview::Snapshot {
            width: 144,
            height: 96,
            bgra,
        }
    }
}
