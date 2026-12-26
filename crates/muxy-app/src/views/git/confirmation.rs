use crate::l10n::tr;
use muxy_ui::dialog::{ConfirmRole, Parent, Question, ask};
use muxy_ui::runtime::AsyncApp;

pub(super) async fn prompt(
    parent: &Parent,
    [title, action, message]: [&str; 3],
    has_hooks: bool,
    cx: &mut AsyncApp,
) -> Option<bool> {
    let teardown = tr!("Run the teardown commands shown above");
    let question = Question::Confirm {
        title,
        message,
        confirm: action,
        checkbox: has_hooks.then_some(teardown.as_ref()),
        role: ConfirmRole::Destructive,
    };
    let answer = ask(parent, question, cx).await.ok()??;
    Some(answer.ticked())
}
