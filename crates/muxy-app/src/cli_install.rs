use crate::l10n::tr;
use crate::model::AppModel;
use muxy_core::capability::Feature;
pub(crate) use muxy_desktop_core::cli_install::{
    CAPABILITY, install, installation_message, installed_tool,
};
use muxy_ui::runtime::Context;
use muxy_ui::task::then;

impl AppModel {
    pub(crate) fn install_command_line(&mut self, cx: &mut Context<Self>) {
        if !self.require(Feature::CommandLineTool, cx) {
            return;
        }
        let executor = cx.background_executor().clone();
        let installing = async move { executor.spawn(async { install() }).await };
        then(cx, installing, move |model, result, cx| {
            let (title, message) = installation_message(result);
            model.ask_dialog(
                model.window,
                async move |parent, cx| {
                    let _ =
                        muxy_ui::dialog::choose(parent, &title, &message, &[&tr!("OK")], cx).await;
                },
                |_, (), _| {},
                cx,
            );
        })
        .detach();
    }
}
