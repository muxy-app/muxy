use super::{
    Graphics, ImageFrame, SlideClock, TerminalHost,
    element::{Rows, images, shade},
};
use crate::runtime::{App, Context, Subscription, Task};
use crate::task::{after, then};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct TerminalState<R>(pub(super) Rc<State<R>>);

pub(super) struct State<R> {
    pub rows: RefCell<Rows<R>>,
    pub shades: RefCell<shade::Textures>,
    pub images: RefCell<images::Textures>,
    pub revision: Cell<u64>,
    pub clock: SlideClock,
    pub window: RefCell<Option<super::surface::Binding>>,
    pub grab: Cell<Option<super::surface::Grab>>,
    pub lost_grab: Cell<Option<super::surface::LostGrab>>,
    pub generation: Cell<u64>,
    #[cfg(target_os = "macos")]
    pub native: RefCell<Option<crate::native_scroll::NativeScrollView>>,
    #[cfg(target_os = "macos")]
    pub native_epoch: Cell<u64>,
    #[cfg(target_os = "macos")]
    pub native_sequence: Cell<u64>,
    animation: RefCell<Option<(Instant, Task<()>)>>,
    retry: RefCell<Option<Task<()>>>,
    _keys: Subscription,
}

impl<R: Clone + PartialEq + 'static> TerminalState<R> {
    pub fn new<H: TerminalHost<Run = R>>(cx: &mut Context<H>) -> Self {
        cx.on_release(|host, cx| host.terminal_state().teardown(cx))
            .detach();
        let weak = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |ev, window, cx| {
            let _ = weak.update(cx, |host, cx| {
                host.event(super::TerminalEvent::Intercept(&ev.keystroke, window), cx)
            });
        });
        Self(Rc::new(State {
            rows: RefCell::default(),
            shades: RefCell::default(),
            images: RefCell::default(),
            revision: Cell::default(),
            clock: SlideClock::default(),
            window: RefCell::default(),
            grab: Cell::default(),
            lost_grab: Cell::default(),
            generation: Cell::default(),
            #[cfg(target_os = "macos")]
            native: RefCell::default(),
            #[cfg(target_os = "macos")]
            native_epoch: Cell::default(),
            #[cfg(target_os = "macos")]
            native_sequence: Cell::default(),
            animation: RefCell::default(),
            retry: RefCell::default(),
            _keys: keys,
        }))
    }

    pub fn slide_clock(&self) -> SlideClock {
        self.0.clock.clone()
    }

    pub fn source_changed<H: TerminalHost<Run = R>>(&self, host: &H) {
        self.invalidate();
        self.0.rows.borrow_mut().rows_changed(
            host,
            self.0.revision.get(),
            None::<std::iter::Empty<usize>>,
        );
    }

    pub fn rows_changed<H: TerminalHost<Run = R>>(
        &self,
        host: &H,
        indices: impl Iterator<Item = usize>,
    ) {
        self.0
            .rows
            .borrow_mut()
            .rows_changed(host, self.0.revision.get(), Some(indices));
    }

    fn invalidate(&self) {
        self.0.revision.set(self.0.revision.get().wrapping_add(1));
    }

    pub fn reset(&self) {
        self.invalidate();
        self.0.images.borrow_mut().reset();
        self.0.animation.take();
        self.0.retry.take();
        self.0.clock.clear();
    }

    pub fn teardown(&self, cx: &mut App) {
        self.0.window.take();
        #[cfg(target_os = "macos")]
        self.0.native.take();
        self.0.rows.borrow_mut().clear();
        for image in self
            .0
            .images
            .borrow_mut()
            .drain()
            .chain(self.0.shades.borrow_mut().drain())
        {
            cx.drop_image(image, None);
        }
    }

    pub fn update<H: TerminalHost<Run = R>>(
        &self,
        shown: &[&Graphics],
        cx: &mut Context<H>,
    ) -> bool {
        let work = self.0.images.borrow_mut().convert(shown);
        Self::convert(work, cx);
        self.0.images.borrow().idle()
    }

    pub(super) fn convert<H: TerminalHost<Run = R>>(
        work: Vec<images::Conversion>,
        cx: &Context<H>,
    ) {
        for job in work {
            let task = cx.background_executor().spawn(async move { job.run() });
            then(cx, task, |host, converted, cx| {
                let idle = host
                    .terminal_state()
                    .0
                    .images
                    .borrow_mut()
                    .converted(converted);
                if idle {
                    host.images_idle(cx);
                }
                cx.notify();
            })
            .detach();
        }
    }

    pub fn receive<H: TerminalHost<Run = R>>(
        &self,
        image: u32,
        keys: &[u64],
        frames: Option<Vec<ImageFrame>>,
        cx: &mut Context<H>,
    ) {
        if !self.0.images.borrow_mut().receive(image, keys, frames) {
            cx.notify();
            return;
        }
        if self.0.retry.borrow().is_none() {
            self.0
                .retry
                .replace(Some(after(cx, Duration::from_secs(1), |host, cx| {
                    host.terminal_state().0.images.borrow_mut().retry();
                    host.terminal_state().0.retry.take();
                    cx.notify();
                })));
        }
    }

    pub(super) fn animate<H: TerminalHost<Run = R>>(&self, next: Option<Instant>, cx: &Context<H>) {
        if self.0.animation.borrow().as_ref().map(|(due, _)| *due) == next {
            return;
        }
        self.0.animation.replace(next.map(|due| {
            let wait = due
                .saturating_duration_since(cx.background_executor().now())
                .max(Duration::from_millis(8));
            (
                due,
                after(cx, wait, |host, cx| {
                    host.terminal_state().0.animation.take();
                    cx.notify();
                }),
            )
        }));
    }

    #[cfg(feature = "test-support")]
    pub fn has_frame(&self, image: u32, key: u64) -> bool {
        self.0.images.borrow().has_frame(image, key)
    }

    #[cfg(target_os = "macos")]
    pub fn accept_native_sequence(&self, sequence: u64) -> bool {
        if sequence <= self.0.native_sequence.get() {
            return false;
        }
        self.0.native_sequence.set(sequence);
        true
    }

    #[cfg(target_os = "macos")]
    pub fn forward_wheel(&self) -> Option<crate::native_scroll::ScrollPosition> {
        self.0.native.borrow().as_ref()?.forward_wheel()
    }

    pub fn set_native_visible(&self, visible: bool) {
        #[cfg(target_os = "macos")]
        if let Some(native) = self.0.native.borrow().as_ref() {
            native.set_visible(visible);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = visible;
    }
}

impl<R> std::fmt::Debug for TerminalState<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalState")
            .field("revision", &self.0.revision.get())
            .finish_non_exhaustive()
    }
}
