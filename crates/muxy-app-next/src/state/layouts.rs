use std::path::PathBuf;

use muxy_app_core::{
    PaneId, Project, ProjectId, ProjectStatus, TabId,
    project_layouts::{Config, Descriptor},
};
use muxy_core::tr;
use muxy_desktop_core::boot::{Update, Work, attach_tag};
use muxy_ui_next::{
    ContentState, Icon, Kit, OverlayStack, Picker, PickerEvent, PickerRow, PickerState, Placement,
    Popover, theme::Metrics,
};

use super::{Effect, Effects, Epoch, Msg, Quitting, S, Then, Win, projects::Prompt};
use crate::desktop::{Desktop, dispatch};

#[derive(Default)]
pub(super) struct Layouts {
    pub(super) owner: Option<(Epoch, ProjectId, u64)>,
    directory: PathBuf,
    listed: Vec<Descriptor>,
    loading: Option<Descriptor>,
    picker: PickerState,
}

pub(super) struct Replacement {
    epoch: Epoch,
    project: ProjectId,
    directory: PathBuf,
    panes: Vec<(TabId, PaneId)>,
    config: Config,
    pub message: String,
}

fn panes(p: &Project) -> Vec<(TabId, PaneId)> {
    p.tabs
        .iter()
        .flat_map(|t| t.panes.iter().map(|p| (t.id, p.id)))
        .collect()
}

impl S {
    pub(crate) fn layout_popup(&self, k: &Kit, stack: &mut OverlayStack<'_, Desktop>) {
        if self.layouts.owner.is_none() {
            return;
        }
        let name = tr!("Apply Layout…");
        let body = Picker {
            key: "layouts",
            name: &name,
            ..Default::default()
        }
        .build(
            k,
            &self.layouts.picker,
            |d: &mut Desktop| &mut d.model.layouts.picker,
            |d, event, tx| dispatch(d, Msg::Layout(Some(event)), tx),
        );
        stack.anchored_popover(
            if self.settings.appearance.top_bar_buttons_visible && self.status.has_layouts {
                "project-layouts-button"
            } else {
                "titlebar"
            },
            Popover {
                name: &name,
                placement: Placement::BottomStart,
                width: Some(k.ext::<Metrics>().notice_width()),
                boundary: None,
                body,
            },
            |d, tx| dispatch(d, Msg::Layout(None), tx),
        );
    }

    pub(super) fn project_target(&self, project: ProjectId) -> Option<(Epoch, &Project)> {
        let p = self.state.project(project)?;
        let server = self.servers.get(&p.server_id)?;
        (server.ready() && p.status() == ProjectStatus::Available)
            .then(|| (server.epoch(p.server_id), p))
    }

    pub(super) fn open_layouts(&mut self, project: ProjectId, out: &mut Effects) {
        let Some((epoch, p)) = self.project_target(project) else {
            return;
        };
        let request = attach_tag();
        self.layouts = Layouts {
            owner: Some((epoch, project, request)),
            directory: p.directory.clone(),
            ..Layouts::default()
        };
        self.layouts.picker.status =
            Some((ContentState::Loading, tr!("Loading…").into(), String::new()));
        out.extend([
            epoch.send(Work::ProjectLayouts { project, request }),
            Effect::RedrawShared,
            Effect::FocusField("layouts-query".into()),
        ]);
    }

    pub(super) fn layout(&mut self, event: Option<PickerEvent>, out: &mut Effects) {
        let Some((epoch, project, request)) = self.layouts.owner else {
            return;
        };
        let l = &mut self.layouts;
        match event {
            None | Some(PickerEvent::Back) => *l = Layouts::default(),
            Some(PickerEvent::Clicked | PickerEvent::Confirm) if l.loading.is_none() => {
                let Some(row) = l
                    .picker
                    .active()
                    .and_then(|r| r.id.parse::<usize>().ok())
                    .and_then(|i| l.listed.get(i))
                else {
                    return;
                };
                l.loading = Some(row.clone());
                out.push(epoch.send(Work::LoadProjectLayout {
                    project,
                    request,
                    layout: row.clone(),
                }));
            }
            _ => return,
        }
        out.push(Effect::RedrawShared);
    }

    pub(super) fn layout_update(&mut self, epoch: Epoch, update: Update, out: &mut Effects) {
        let l = &mut self.layouts;
        match update {
            Update::ProjectLayouts {
                project,
                request,
                result,
            } if l.owner == Some((epoch, project, request)) => {
                l.picker.status = match result {
                    Ok(rows) if rows.is_empty() => Some((
                        ContentState::Empty(Icon::LayoutSplit),
                        tr!("No layouts found").into(),
                        ".muxy/layouts".into(),
                    )),
                    Ok(rows) => {
                        l.picker.set_rows(
                            rows.iter()
                                .enumerate()
                                .map(|(i, r)| {
                                    let mut row = PickerRow::new(i.to_string(), &r.name);
                                    row.badge = String::from_utf8_lossy(&r.path.0).into_owned();
                                    row
                                })
                                .collect(),
                        );
                        l.listed = rows;
                        None
                    }
                    Err(e) => Some((ContentState::Error, e, String::new())),
                };
                out.push(Effect::RedrawShared);
            }
            Update::ProjectLayout {
                project,
                request,
                layout,
                result,
            } if l.owner == Some((epoch, project, request))
                && l.loading.as_ref() == Some(&layout) =>
            {
                l.loading = None;
                match result {
                    Ok(config) => self.confirm_layout(epoch, project, &layout.name, config, out),
                    Err(e) => self.fail(e, out),
                }
            }
            _ => self.status.update(epoch, update, out),
        }
    }

    fn confirm_layout(
        &mut self,
        epoch: Epoch,
        project: ProjectId,
        name: &str,
        config: Config,
        out: &mut Effects,
    ) {
        let directory = std::mem::take(&mut self.layouts).directory;
        out.push(Effect::RedrawShared);
        let Some((_, p)) = self
            .project_target(project)
            .filter(|(e, p)| *e == epoch && p.directory == directory)
        else {
            return;
        };
        let message=tr!("Apply “%@” to “%@”? This replaces all of this project's tabs, including pinned tabs, and runs the layout's commands. Terminals no longer shown by any app will end. Only apply layouts you trust.",name,&p.name).to_string();
        let change = Replacement {
            epoch,
            project,
            directory,
            panes: panes(p),
            config,
            message,
        };
        self.ask(Win::Main, Prompt::Layout(Box::new(change)));
    }

    pub(super) fn apply_layout(&mut self, change: Replacement, out: &mut Effects) {
        if self.quitting != Quitting::Idle || self.close_request.is_some() {
            return;
        }
        let Replacement {
            epoch,
            project,
            directory,
            panes: expected,
            config,
            ..
        } = change;
        if self
            .project_target(project)
            .is_none_or(|(e, p)| e != epoch || p.directory != directory || panes(p) != expected)
        {
            self.fail(
                tr!("The project's tabs changed. Choose the layout again to confirm replacement.")
                    .to_string(),
                out,
            );
            return;
        }
        out.push(Effect::edit(move |state| {
            Ok(Then::Layout(
                epoch.server,
                state.apply_project_layout(project, &config)?,
            ))
        }));
    }
}
