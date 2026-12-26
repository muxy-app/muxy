use std::sync::Arc;

use muxy_app_core::localization;
use muxy_ui::runtime::Context;
use muxy_ui::task::then;

use super::AppModel;
use crate::l10n::tr;

impl AppModel {
    pub(crate) fn app_languages(&self) -> Vec<(String, String)> {
        localization::providers(&self.extensions.registry)
            .into_iter()
            .map(|provider| {
                let label = tr!("%@ — %@", &provider.title, &provider.extension).to_string();
                (provider.selection(), label)
            })
            .collect()
    }

    pub(crate) fn sync_language(&mut self, cx: &mut Context<Self>) {
        if !self.extensions_loaded() {
            return;
        }
        let provider = localization::provider(&self.extensions.registry, &self.appearance.language);
        let executor = cx.background_executor().clone();
        let load = async move {
            match provider {
                Some(provider) => {
                    let owner = provider.extension.clone();
                    let loaded = executor
                        .spawn(async move { localization::load(&provider) })
                        .await;
                    Some((owner, loaded))
                }
                None => None,
            }
        };
        self.language_task = Some(then(cx, load, move |model, loaded, cx| {
            let language = match loaded {
                Some((_, Ok(language))) => Some(Arc::new(language)),
                Some((owner, Err(error))) => {
                    model.extension_log(&owner, format!("Language pack failed to load: {error}"));
                    None
                }
                None => None,
            };
            muxy_core::l10n::set_language(language);
            cx.set_menus(crate::menus());
            model.sync_preferences(cx);
            cx.refresh_windows();
        }));
    }
}
