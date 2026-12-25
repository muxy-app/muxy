use std::cell::RefCell;
use std::collections::HashMap;

use muxy_ui::Truncation;
use muxy_ui::runtime::{App, SharedString};

use crate::model::AppModel;

#[derive(Default)]
pub(crate) struct Truncations(RefCell<HashMap<SharedString, Truncation>>);

impl Truncations {
    pub(crate) fn of(&self, key: impl Into<SharedString>) -> Truncation {
        let key = key.into();
        let mut known = self.0.borrow_mut();
        if let Some(truncation) = known.get(&key) {
            return truncation.clone();
        }
        known.retain(|_, truncation| truncation.is_shared());
        known.entry(key).or_default().clone()
    }
}

impl AppModel {
    pub(crate) fn hides_name_tooltips(&self, cx: &App) -> bool {
        self.tab_drag.lifted().is_some() || self.layout_drag.active() || cx.has_active_drag()
    }
}
