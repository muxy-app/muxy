use gpui::Hsla;

use crate::model::AppModel;

impl AppModel {
    pub(crate) fn sidebar_background(&self) -> Hsla {
        if self.sidebar_peeking() {
            gpui::transparent_black()
        } else if self.appearance.sidebar_expanded {
            self.theme.sidebar()
        } else {
            self.theme.bg
        }
    }
}
