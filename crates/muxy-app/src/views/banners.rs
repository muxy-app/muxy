use muxy_ui::controls::IconButton;
use muxy_ui::icon::Icon;
use muxy_ui::runtime::{AnyElement, Context, FluentBuilder, IntoElement, MouseButton, Window};
use muxy_ui::toast::Banner;
use muxy_ui::{
    Align, Cursor, Direction, Identified, Justify, Length, Measure, Paint, Radius, Sides, Space,
    Stack, Style,
};

use crate::l10n::tr;
use crate::model::{AppModel, banners::Toast};

pub(crate) fn render(
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> Option<AnyElement> {
    if model.problem_toast.is_none() && model.notice_toast.is_none() {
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
                    .problem_toast
                    .as_ref()
                    .map(|toast| placed(toast, Some(dismiss_button(style, cx)), model, window, cx)),
            )
            .children(
                model
                    .notice_toast
                    .as_ref()
                    .map(|toast| placed(toast, None, model, window, cx)),
            )
            .into_any_element(),
    )
}

fn dismiss_button(style: &Style, cx: &mut Context<AppModel>) -> Stack<Identified> {
    let id = "dismiss-workspace-toast";
    IconButton::new(style, id, tr!("Dismiss"), Icon::X)
        .on_activate(cx.listener(|model, _, window, cx| {
            model.dismiss_problem(cx);
            model.focus_active(window, cx);
        }))
        .test_selector(|| id.into())
        .margin(Sides::TOP, Space::S1)
        .radius(Radius::MD)
        .hover(|button| button.background(Paint::Hover))
        .tooltip(tr!("Dismiss"))
}

fn placed(
    toast: &Toast,
    close: Option<Stack<Identified>>,
    model: &AppModel,
    window: &Window,
    cx: &mut Context<AppModel>,
) -> Stack {
    let style = &model.style();
    let progress = toast.motion.sample(window);
    let covers = model.toast_covers.clone();
    let owner = window.window_handle().window_id();
    let id = if close.is_some() {
        "workspace-problem-toast"
    } else {
        "workspace-notice-toast"
    };
    Stack::new(style)
        .justify(Justify::Center)
        .max_width(Length::FULL)
        .margin(Sides::TOP, -style.space(Space::S6) * (1.0 - progress))
        .opacity(progress)
        .child(
            Banner::new(style, id, toast.kind, &toast.message, toast.body.as_deref())
                .into_element()
                .accessibility_id(id)
                .min_width(Length::ZERO)
                .when(close.is_none(), |notice| {
                    notice.cursor(Cursor::PointingHand).on_press(
                        MouseButton::Left,
                        cx.listener(|model, _, _, cx| {
                            model.dismiss_notice(cx);
                            cx.stop_propagation();
                        }),
                    )
                })
                .children(close)
                .child(model.webview_occlusion())
                .child(
                    Measure::new(style, move |bounds| {
                        covers.borrow_mut().push((owner, bounds));
                    })
                    .into_element()
                    .inset(Sides::RIGHT | Sides::BOTTOM, Length::auto())
                    .fill(),
                ),
        )
}
