use muxy_ui::runtime::Color;

use crate::model::AppModel;

impl AppModel {
    pub(crate) fn sidebar_background(&self) -> Color {
        if self.sidebar_peeking() {
            muxy_ui::color::transparent_black()
        } else if self.appearance.sidebar_expanded {
            self.theme.sidebar()
        } else {
            self.theme.bg
        }
    }
}
