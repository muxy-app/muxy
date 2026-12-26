use muxy_ui::runtime::{self, FocusHandle, WeakFocusHandle, Window};

#[derive(Default)]
pub(crate) struct FocusOwner {
    next: Option<Target>,
    origin: Option<WeakFocusHandle>,
}

enum Target {
    ActivePane,
    Return(WeakFocusHandle),
    Origin(WeakFocusHandle),
    Element(WeakFocusHandle),
}

pub(crate) enum Next {
    ActivePane,
    Element(FocusHandle),
}

impl FocusOwner {
    pub(crate) fn request_active_pane(&mut self) {
        if matches!(self.next, None | Some(Target::Origin(_))) {
            self.next = Some(Target::ActivePane);
        }
    }

    pub(crate) fn request(&mut self, focus: &FocusHandle) {
        self.next = Some(Target::Element(focus.downgrade()));
    }

    pub(crate) fn place(
        &mut self,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut runtime::App,
    ) {
        self.next = None;
        focus.focus(window, cx);
    }

    pub(crate) fn wants_active_pane(&self) -> bool {
        matches!(self.next, Some(Target::ActivePane))
    }

    pub(crate) fn settle(&mut self) {
        self.next = None;
    }

    pub(crate) fn note_origin(&mut self, window: &Window, cx: &runtime::App) {
        self.origin = window
            .last_input_was_keyboard()
            .then(|| window.focused(cx))
            .flatten()
            .map(|focus| focus.downgrade());
    }

    pub(crate) fn return_to_pane(&mut self) {
        self.next = Some(Target::ActivePane);
    }

    pub(crate) fn overlay_closed(&mut self, returns_to: Option<&FocusHandle>, in_main: bool) {
        let origin = self.origin.as_ref().filter(|_| in_main);
        self.next = Some(match (returns_to, &self.next, origin) {
            (Some(focus), ..) => Target::Return(focus.downgrade()),
            (None, Some(Target::ActivePane), _) | (None, _, None) => Target::ActivePane,
            (None, _, Some(origin)) => Target::Origin(origin.clone()),
        });
    }

    pub(crate) fn returns_to(&self, focus: &FocusHandle) -> bool {
        matches!(
            &self.next,
            Some(Target::Return(other) | Target::Origin(other) | Target::Element(other)) if other == focus
        )
    }

    pub(crate) fn forget(&mut self, focus: &FocusHandle) {
        if self.returns_to(focus) {
            self.next = Some(Target::ActivePane);
        }
    }

    pub(crate) fn take(&mut self, overlay_open: bool) -> Option<Next> {
        let next = self.next.take()?;
        if overlay_open && !matches!(next, Target::Element(_)) {
            self.next = Some(next);
            return None;
        }
        if let Target::Return(focus) | Target::Origin(focus) | Target::Element(focus) = next
            && let Some(focus) = focus.upgrade()
        {
            return Some(Next::Element(focus));
        }
        if overlay_open {
            self.next = Some(Target::ActivePane);
            return None;
        }
        Some(Next::ActivePane)
    }
}
