use muxy_ui::controls::IconButton;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{
    AnyElement, ClipboardItem, Context, ElementId, FluentBuilder, IntoElement, MouseButton, Window,
};
use muxy_ui::toast::Banner;
use muxy_ui::{
    Align, Cursor, Direction, Identified, Justify, Length, Measure, Sides, Space, Stack, Style,
};

use crate::l10n::tr;
use crate::model::{
    AppModel,
    banners::{Toast, ToastSource},
};
use muxy_core::shortcuts::ShortcutId;

pub(crate) fn render(
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    if model.problem_toasts.is_empty() && model.notice_toast.is_none() {
        return None;
    }
    let style = &model.style();
    Some(
        Stack::new(style)
            .direction(Direction::Column)
            .absolute()
            .top(Length::scaled(40.0))
            .inset(Sides::HORIZONTAL, Length::ZERO)
            .padding_on(Sides::HORIZONTAL, Space::S7)
            .align(Align::Center)
            .gap(Space::S3)
            .children(
                model
                    .problem_toasts
                    .iter()
                    .enumerate()
                    .map(|(index, toast)| problem(index, toast, model, window, cx)),
            )
            .children(
                model
                    .notice_toast
                    .as_ref()
                    .map(|toast| notice(toast, model, window, cx)),
            )
            .into_any_element(),
    )
}

fn problem(
    index: usize,
    toast: &Toast,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> Stack {
    let style = &model.style();
    let key = match toast.source {
        ToastSource::Error(serial) | ToastSource::Notice(serial) => serial,
        ToastSource::Configuration => u64::MAX,
    };
    let id = "workspace-problem-toast";
    let card = Banner::lasting(
        style,
        ElementId::from((id, key)),
        toast.kind,
        &toast.message,
        toast.body.as_deref(),
    )
    .into_element()
    .accessibility_id(id)
    .child(
        Stack::new(style)
            .fixed()
            .gap(Space::S1)
            .child(copy_button(style, index, key, toast, cx))
            .child(dismiss_button(model, style, index, key, toast.source, cx)),
    );
    placed(toast, card, model, window)
}

fn notice(toast: &Toast, model: &AppModel, window: &Window, cx: &mut Context<AppModel>) -> Stack {
    let style = &model.style();
    let id = "workspace-notice-toast";
    let card = Banner::new(style, id, toast.kind, &toast.message, toast.body.as_deref())
        .into_element()
        .accessibility_id(id)
        .cursor(Cursor::PointingHand)
        .on_hover(cx.listener(|model, hovered, _, cx| model.hover_notice(*hovered, cx)))
        .on_press(
            MouseButton::Left,
            cx.listener(|model, _, _, cx| {
                model.dismiss_notice(cx);
                cx.stop_propagation();
            }),
        );
    placed(toast, card, model, window)
}

fn copy_button(
    style: &Style,
    index: usize,
    key: u64,
    toast: &Toast,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
    let text = match &toast.body {
        Some(body) => format!("{}\n{body}", toast.message),
        None => toast.message.clone(),
    };
    let id = "copy-workspace-toast";
    IconButton::new(style, ElementId::from((id, key)), tr!("Copy"), Icon::Copy)
        .on_activate(cx.listener(move |model, _, window, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            model.show_notice(tr!("Copied to clipboard").to_string(), cx);
            model.focus_active(window, cx);
        }))
        .when(index == 0, |button| button.test_selector(|| id.into()))
        .tooltip(tr!("Copy"))
}

fn dismiss_button(
    model: &AppModel,
    style: &Style,
    index: usize,
    key: u64,
    source: ToastSource,
    cx: &mut Context<AppModel>,
) -> Stack<Identified> {
    let id = "dismiss-workspace-toast";
    IconButton::new(style, ElementId::from((id, key)), tr!("Dismiss"), Icon::X)
        .on_activate(cx.listener(move |model, _, window, cx| {
            model.dismiss_toast(source, cx);
            model.focus_active(window, cx);
        }))
        .when(index == 0, |button| button.test_selector(|| id.into()))
        .tooltip(if index == 0 {
            model.tooltip(tr!("Dismiss"), ShortcutId::DismissNotice)
        } else {
            tr!("Dismiss")
        })
}

fn placed(toast: &Toast, card: Stack<Identified>, model: &AppModel, window: &Window) -> Stack {
    let style = &model.style();
    let progress = toast.motion.sample(window);
    let covers = model.toast_covers.clone();
    let owner = window.window_handle().window_id();
    let card = card.min_width(Length::ZERO).child(
        Measure::new(style, move |bounds| {
            covers.borrow_mut().push((owner, bounds));
        })
        .into_element()
        .inset(Sides::RIGHT | Sides::BOTTOM, Length::auto())
        .fill(),
    );
    Stack::new(style)
        .justify(Justify::Center)
        .max_width(Length::FULL)
        .margin(Sides::TOP, -style.space(Space::S6) * (1.0 - progress))
        .opacity(progress)
        .child(model.cut_from_webviews(card, progress))
}
