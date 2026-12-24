use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{AppState, ProjectId};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelSize {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detached: Option<[f32; 2]>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PanelSizes(BTreeMap<String, BTreeMap<String, PanelSize>>);

impl PanelSizes {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, owner: &str, panel: &str) -> PanelSize {
        self.0
            .get(owner)
            .and_then(|panels| panels.get(panel))
            .copied()
            .unwrap_or_default()
    }

    pub fn set(&mut self, owner: &str, panel: &str, size: PanelSize) {
        if [size.right, size.bottom]
            .into_iter()
            .chain(size.detached.into_iter().flatten().map(Some))
            .flatten()
            .all(f32::is_finite)
        {
            self.0
                .entry(owner.into())
                .or_default()
                .insert(panel.into(), size);
        }
    }
}

impl AppState {
    pub fn panel_sizes_mut(&mut self, project: ProjectId) -> Option<&mut PanelSizes> {
        self.project_mut(project)
            .ok()
            .map(|project| &mut project.panel_sizes)
    }
}
