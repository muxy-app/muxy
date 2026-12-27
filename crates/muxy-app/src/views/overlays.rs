use muxy_ui::picker::{Picker, PickerConfig, PickerEvent};
use muxy_ui::popover::{Popover, PopoverAnchor};
use muxy_ui::runtime::{
    self, AnyElement, App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement,
    MouseButton, Pixels, Point, Render, Subscription, Window,
};
use muxy_ui::{Length, Stack, StackState};

use super::menu::{Item, Menu};
use crate::model::AppModel;

pub(crate) enum Overlay {
    Updates,
    Server,
    Webview,
    Popover,
    Native(Entity<super::native_modal::NativeModal>),
    Commands(super::command_palette::Palette),
    FileOpener(Box<super::file_opener::FileChooser>),
    Git(super::git::GitPicker),
    GitForm(Box<super::git::Form>),
    AiProvider(super::git::AiProviderMenu),
    PullRequest(super::git::PullRequestPopover),
    Sessions(super::session_picker::SessionPicker),
    Worktrees(super::worktree_picker::WorktreePicker),
    HiddenWorktrees(super::hidden_worktrees::HiddenWorktreesPicker),
    Layouts(crate::model::project_layouts::LayoutPicker),
    NewTab(super::new_tab_list::NewTabList),
    Menu(Menu),
    ProjectEditor(super::project_editor::Editor),
    ProjectIcons(super::project_editor::icons::Icons),
    ProjectLogo(super::project_editor::logo::Cropper),
    Projects {
        picker: Entity<super::project_picker::ProjectPicker>,
        _events: Subscription,
    },
    RemoteServers,
    Agents,
    SessionProviders,
    ServerForm(Box<super::remote_servers::ServerForm>),
    PairForm(Box<super::pair_form::PairForm>),
    CommandForm(Box<super::command_form::CommandForm>),
    Password(Box<super::remote_servers::PasswordPrompt>),
    Proxy(Box<super::proxy::ProxyForm>),
    Onboarding,
    ExtensionAgent(super::extension_agent::ExtensionAgentPicker),
}

pub(crate) trait OverlayView {
    fn render(
        &self,
        mark: Option<Mark>,
        model: &AppModel,
        window: &Window,
        cx: &mut Context<AppModel>,
    ) -> AnyElement;

    fn placement(&self, _model: &AppModel) -> Placement {
        Placement::Own
    }

    fn marks_bounds(&self, _model: &AppModel) -> bool {
        false
    }

    fn moves_window(&self) -> bool {
        false
    }

    fn returns_focus_to(&self, _model: &AppModel, _cx: &App) -> Option<FocusHandle> {
        None
    }

    fn on_dismiss(&self, _model: &mut AppModel, _cx: &mut Context<AppModel>) -> Dismissal {
        Dismissal::Close
    }

    fn holds_typed_text(&self, _model: &AppModel, _cx: &App) -> bool {
        false
    }

    fn on_cancel(&self, _model: &mut AppModel, _cx: &mut Context<AppModel>) {}

    fn on_close(&self, _model: &mut AppModel, _cx: &mut Context<AppModel>) {}
}

impl<V: Render + 'static> OverlayView for Entity<V> {
    fn render(
        &self,
        _: Option<Mark>,
        _: &AppModel,
        _: &Window,
        _: &mut Context<AppModel>,
    ) -> AnyElement {
        self.clone().into_any_element()
    }
}

pub(crate) enum Placement {
    Above(PopoverAnchor),
    StatusBar(PopoverAnchor),
    Below(PopoverAnchor),
    Modal,
    Own,
    OwnBackdrop,
}

pub(crate) enum Dismissal {
    Close,
    Reopen(Box<Overlay>),
    Stay,
}

impl Overlay {
    pub(crate) fn view(&self) -> &dyn OverlayView {
        match self {
            Self::Updates => &super::updates::UpdatesPopover,
            Self::Server => &super::server_status::ServerPopover,
            Self::Webview => &super::webview::modal::WebviewModal,
            Self::Popover => &super::webview::popover::ExtensionPopover,
            Self::Native(modal) => modal,
            Self::Commands(palette) => &palette.picker,
            Self::FileOpener(chooser) => &chooser.picker,
            Self::Git(picker) => picker,
            Self::GitForm(form) => form.as_ref(),
            Self::AiProvider(menu) => menu,
            Self::PullRequest(popover) => popover,
            Self::Sessions(picker) => &picker.picker,
            Self::Worktrees(picker) => &picker.picker,
            Self::HiddenWorktrees(picker) => &picker.picker,
            Self::Layouts(picker) => &picker.picker,
            Self::NewTab(list) => list,
            Self::Menu(menu) => menu,
            Self::ProjectEditor(editor) => editor,
            Self::ProjectIcons(icons) => icons,
            Self::ProjectLogo(cropper) => cropper,
            Self::Projects { picker, .. } => picker,
            Self::RemoteServers => &super::remote_servers::RemotePopover,
            Self::Agents => &super::agents_panel::AgentsPopup,
            Self::SessionProviders => &super::agent_sessions::ProvidersMenu,
            Self::ServerForm(form) => form.as_ref(),
            Self::PairForm(form) => form.as_ref(),
            Self::CommandForm(form) => form.as_ref(),
            Self::Password(prompt) => prompt.as_ref(),
            Self::Proxy(form) => form.as_ref(),
            Self::Onboarding => &super::onboarding::OnboardingModal,
            Self::ExtensionAgent(picker) => &picker.picker,
        }
    }

    pub(crate) fn is_git(&self) -> bool {
        matches!(
            self,
            Self::Git(_) | Self::GitForm(_) | Self::PullRequest(_) | Self::AiProvider(_)
        )
    }

    pub(crate) fn mark(&self, model: &AppModel) -> Option<Mark> {
        self.view().marks_bounds(model).then_some(Mark(()))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Mark(());

#[allow(
    clippy::unused_self,
    reason = "Taking the mark is what lets a view mark its bounds"
)]
impl Mark {
    pub(crate) fn of(self, model: &AppModel) -> AnyElement {
        let mut card = Popover::new(&model.style()).surface();
        model.webview_cutout_around(card.cutout())
    }

    pub(crate) fn cut<S: StackState>(self, card: Stack<S>, model: &AppModel) -> Stack<S> {
        model.cut_from_webviews(card, 1.0)
    }

    pub(crate) fn of_except(self, model: &AppModel, owner: runtime::EntityId) -> AnyElement {
        model.webview_occlusion_except(Some(owner))
    }
}

impl AppModel {
    pub(crate) fn picker(
        &mut self,
        config: PickerConfig,
        on_event: impl Fn(&mut Self, &PickerEvent, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> (Entity<Picker>, Subscription) {
        let picker = cx.new(|cx| Picker::new(config, self.theme.clone(), self.metrics, cx));
        self.focus_owner.request(&picker.focus_handle(cx));
        let events = cx.subscribe(&picker, move |model, _, event, cx| match event {
            PickerEvent::Dismissed => model.dismiss_overlay(cx),
            _ => on_event(model, event, cx),
        });
        (picker, events)
    }

    pub(crate) fn open_overlay(&mut self, overlay: Overlay, cx: &mut Context<Self>) {
        if matches!(
            self.surface(),
            crate::model::tab_windows::Surface::Tab(id) if !self.is_float(id)
        ) {
            self.raise_main_window(cx);
        }
        self.put_overlay(overlay, cx);
    }

    fn put_overlay(&mut self, overlay: Overlay, cx: &mut Context<Self>) {
        self.tab_windows.overlay = crate::model::tab_windows::Surface::Main;
        if let Some(previous) = self.overlay.replace(overlay) {
            previous.view().on_close(self, cx);
        }
    }

    pub(crate) fn dismiss_overlay(&mut self, cx: &mut Context<Self>) {
        let Some(overlay) = self.overlay.take() else {
            self.project_logo_task = None;
            self.focus_owner.return_to_pane();
            cx.notify();
            return;
        };
        let view = overlay.view();
        let returns_to = view.returns_focus_to(self, cx);
        match view.on_dismiss(self, cx) {
            Dismissal::Close => {
                view.on_close(self, cx);
                self.overlay_closed(returns_to.as_ref(), cx);
            }
            Dismissal::Reopen(next) => {
                view.on_close(self, cx);
                self.overlay_closed(returns_to.as_ref(), cx);
                self.overlay = Some(*next);
            }
            Dismissal::Stay => self.overlay = Some(overlay),
        }
    }

    pub(crate) fn cancel_overlay(&mut self, cx: &mut Context<Self>) {
        if let Some(overlay) = self.overlay.take() {
            overlay.view().on_cancel(self, cx);
            self.overlay = Some(overlay);
        }
        self.dismiss_overlay(cx);
    }

    pub(crate) fn press_outside_overlay(&mut self, cx: &mut Context<Self>) {
        if self
            .overlay
            .as_ref()
            .is_some_and(|overlay| overlay.view().holds_typed_text(self, cx))
        {
            return;
        }
        self.cancel_overlay(cx);
    }

    pub(crate) fn window_can_move(&self) -> bool {
        if !self.coverage().modal() {
            return true;
        }
        !self.dialogs.is_open()
            && self
                .overlay
                .as_ref()
                .is_some_and(|overlay| overlay.view().moves_window())
    }

    pub(crate) fn close_overlay(&mut self, cx: &mut Context<Self>) {
        let Some(overlay) = self.overlay.take() else {
            self.project_logo_task = None;
            self.focus_owner.return_to_pane();
            cx.notify();
            return;
        };
        let view = overlay.view();
        let returns_to = view.returns_focus_to(self, cx);
        view.on_close(self, cx);
        self.overlay_closed(returns_to.as_ref(), cx);
    }

    fn overlay_closed(&mut self, returns_to: Option<&FocusHandle>, cx: &mut Context<Self>) {
        self.project_logo_task = None;
        let in_main = self.tab_windows.overlay == crate::model::tab_windows::Surface::Main;
        self.focus_owner.overlay_closed(returns_to, in_main);
        cx.notify();
    }

    pub(crate) fn open_menu(
        &mut self,
        items: Vec<Item>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.project_logo_task = None;
        self.put_overlay(Overlay::Menu(Menu::new(items, position)), cx);
        self.tab_windows.overlay = self.surface_of(window);
        self.overlay_focus.focus(window, cx);
        window.prevent_default();
        cx.notify();
    }
}

pub(crate) use muxy_ui::popover::clamp_to_viewport as clamp;

impl AppModel {
    pub(crate) fn status_popover_open(&self) -> bool {
        self.overlay.as_ref().is_some_and(|overlay| {
            matches!(overlay.view().placement(self), Placement::StatusBar(_))
        })
    }
}

pub(crate) fn place(
    placement: Placement,
    content: AnyElement,
    mark: Option<Mark>,
    model: &AppModel,
    cx: &mut Context<AppModel>,
) -> AnyElement {
    let (anchor, above) = match placement {
        Placement::Above(anchor) | Placement::StatusBar(anchor) => (anchor, true),
        Placement::Below(anchor) => (anchor, false),
        Placement::Modal => {
            return Popover::new(&model.style())
                .backdrop(content)
                .into_any_element();
        }
        Placement::Own | Placement::OwnBackdrop => return content,
    };
    let content = match mark {
        Some(mark) => Stack::block(&model.style())
            .relative()
            .child(content)
            .child(mark.of(model))
            .into_any_element(),
        None => content,
    };
    let owner = cx.weak_entity();
    let dismiss = move |_: &mut Window, cx: &mut App| {
        let _ = owner.update(cx, AppModel::dismiss_overlay);
    };
    if above {
        muxy_ui::popover::anchored_popover_above(anchor, content, dismiss)
    } else {
        muxy_ui::popover::anchored_popover(anchor, content, dismiss)
    }
}

pub(crate) fn close_button(
    style: &muxy_ui::Style,
    id: &'static str,
    cx: &mut Context<AppModel>,
) -> Stack<muxy_ui::Identified> {
    let close = crate::l10n::tr!("Close");
    muxy_ui::controls::IconButton::new(style, id, close.clone(), muxy_ui::icon::Icon::X)
        .on_activate(cx.listener(|model, _, _, cx| model.dismiss_overlay(cx)))
        .test_selector(move || id.into())
        .tooltip(close)
}

pub(crate) fn backdrop(model: &AppModel, cx: &mut Context<AppModel>) -> AnyElement {
    Stack::block(&model.style())
        .absolute()
        .top(Length::ZERO)
        .left(Length::ZERO)
        .fill()
        .occlude(true)
        .on_press(
            MouseButton::Left,
            cx.listener(|model, _, _, cx| {
                model.press_outside_overlay(cx);
                cx.stop_propagation();
            }),
        )
        .on_press(
            MouseButton::Right,
            cx.listener(|model, _, _, cx| {
                model.press_outside_overlay(cx);
                cx.stop_propagation();
            }),
        )
        .into_any_element()
}

pub(crate) fn layer(model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> AnyElement {
    let Some(overlay) = &model.overlay else {
        return muxy_ui::empty();
    };
    let view = overlay.view();
    let mark = overlay.mark(model);
    let placement = view.placement(model);
    let places_itself = matches!(placement, Placement::Own | Placement::OwnBackdrop);
    let own_backdrop = matches!(placement, Placement::OwnBackdrop);
    let content = view.render(mark.filter(|_| places_itself), model, window, cx);
    let content = place(placement, content, mark, model, cx);
    if own_backdrop {
        return content;
    }
    Stack::block(&model.style())
        .absolute()
        .top(Length::ZERO)
        .left(Length::ZERO)
        .fill()
        .child(backdrop(model, cx))
        .child(content)
        .into_any_element()
}
