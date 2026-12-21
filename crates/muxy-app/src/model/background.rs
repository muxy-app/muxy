use muxy_ui::runtime::Context;

use super::AppModel;

const LOGIN_ITEMS: &str = "x-apple.systempreferences:com.apple.LoginItems-Settings.extension";

impl AppModel {
    pub(crate) fn open_login_items(&mut self, cx: &mut Context<Self>) {
        self.open_externally(LOGIN_ITEMS.into(), None, cx);
    }

    pub(super) fn explain_background_stop(&mut self, cx: &mut Context<Self>) {
        self.ask_dialog(
            self.window,
            async |parent, cx| crate::views::confirm::prompt_background_activity(parent, cx).await,
            |model, open, cx| {
                if open == Ok(true) {
                    model.open_login_items(cx);
                }
            },
            cx,
        );
    }
}
