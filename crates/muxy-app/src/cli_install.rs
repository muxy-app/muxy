use crate::model::AppModel;
use gpui::Context;
use muxy_core::capability::Feature;
pub(crate) use muxy_desktop_core::cli_install::{
    CAPABILITY, install, installation_message, installed_tool,
};
use muxy_ui::tr;

impl AppModel {
    pub(crate) fn install_command_line(&mut self, cx: &mut Context<Self>) {
        if !self.require(Feature::CommandLineTool, cx) {
            return;
        }
        cx.spawn(async move |model, cx| {
            let result = cx.background_executor().spawn(async { install() }).await;
            let (title, message) = installation_message(result);
            let _ = model.update(cx, |model, cx| {
                model.ask_dialog(
                    model.window,
                    async move |parent, cx| {
                        let _ =
                            muxy_ui::dialog::choose(parent, &title, &message, &[&tr!("OK")], cx)
                                .await;
                    },
                    |_, (), _| {},
                    cx,
                );
            });
        })
        .detach();
    }
}
