use std::{
    ops::Range,
    sync::{Arc, LazyLock},
};

use muxy_app_core::{
    PaneId,
    opener::{OpenContext, OpenRequest, Target},
    selection::{Point, cells},
};
use muxy_client::RunGrid;
use muxy_desktop_core::opener;
use muxy_protocol::Run;
use rune::Mods;

use super::{Effect, Effects, Msg, S, messages::Damage};
use crate::desktop::post;

pub(crate) type Span = (isize, Range<u16>);
type Choice = (String, Vec<Span>);

#[derive(Default)]
struct Line {
    text: String,
    map: Vec<Span>,
}

impl Line {
    fn append(&mut self, row: isize, runs: &[Run], trim: bool, tight: bool, width: u16) -> bool {
        let mut iter = cells(runs).peekable();
        if trim {
            while iter.next_if(|(_, text)| text.trim().is_empty()).is_some() {}
            let Some((col, _)) = iter.peek() else {
                return false;
            };
            if !tight
                && let Some((_, prev)) = self.map.last()
                && (col.start > 0 || prev.end < width)
            {
                self.text.push(' ');
                self.map.push((row, 0..0));
            }
        }
        for (columns, value) in iter {
            self.text.push_str(value);
            self.map
                .extend(std::iter::repeat_n((row, columns), value.len()));
        }
        if trim {
            let end = self.text.trim_end().len();
            self.text.truncate(end);
            self.map.truncate(end);
        }
        self.text.len() <= 65536
    }

    fn byte(&self, point: Point) -> Option<usize> {
        self.map
            .iter()
            .position(|(r, c)| *r == point.row && c.contains(&point.column))
    }

    fn choice(&self, word: &str, byte: usize) -> Option<Choice> {
        let mut value = word
            .trim_start_matches(['(', '[', '<', '"', '\''])
            .trim_end_matches(['.', ',', ';', '!', '"', '\'', '>']);
        if value.len() > muxy_protocol::MAX_LINK_URI {
            return None;
        }
        while let Some(close @ (')' | ']' | '}')) = value.chars().next_back() {
            let open = match close {
                ')' => '(',
                ']' => '[',
                _ => '{',
            };
            if value.matches(close).count() <= value.matches(open).count() {
                break;
            }
            value = &value[..value.len() - 1];
        }
        let range = self.text.substr_range(value)?;
        if !range.contains(&byte) {
            return None;
        }
        let mut spans: Vec<Span> = vec![];
        for (row, columns) in &self.map[range.start..range.end] {
            match spans.last_mut() {
                Some((r, cols)) if r == row => cols.end = columns.end,
                _ if !columns.is_empty() => spans.push((*row, columns.clone())),
                _ => {}
            }
        }
        Some((value.into(), spans))
    }

    fn widen(&self, point: Point) -> Vec<Choice> {
        let Some(byte) = self.byte(point) else {
            return vec![];
        };
        let words: Vec<_> = self
            .text
            .split_whitespace()
            .filter_map(|s| self.text.substr_range(s))
            .collect();
        let Some(i) = words.iter().position(|r| r.contains(&byte)) else {
            return vec![];
        };
        let mut choices = vec![];
        for a in words[..=i].iter().rev() {
            if byte - a.start > muxy_protocol::MAX_LINK_URI {
                break;
            }
            for b in words[i..].iter().take(11) {
                let text = &self.text[a.start..b.end];
                if !text.contains("://")
                    && let Some(choice) = self.choice(text, byte)
                {
                    choices.push(choice);
                    if choices.len() == 128 {
                        return choices;
                    }
                }
            }
        }
        choices
    }
}

pub(super) fn candidates(grid: &RunGrid, point: Point) -> Option<Vec<Choice>> {
    static TOKEN: LazyLock<Option<regex::Regex>> =
        LazyLock::new(|| regex::Regex::new(r#""[^"]*"?|'[^']*'?|\S+"#).ok());
    let row = point.row;
    let index = grid.history.len().checked_add_signed(row)?;
    if let Some(span) = grid
        .content_links(index)
        .iter()
        .find(|s| (s.start..s.end).contains(&point.column))
    {
        return Some(vec![(span.uri.clone(), vec![(row, span.start..span.end)])]);
    }
    let runs = super::selection::borrowed(grid);
    let mut line = Line::default();
    let width = grid.size.cols;
    line.append(row, runs.runs(row)?, false, false, width)
        .then_some(())?;
    let byte = line.byte(point)?;
    let token = TOKEN
        .as_ref()?
        .find_iter(&line.text)
        .find(|m| m.range().contains(&byte))?
        .as_str();
    let start = ["https://", "http://", "file://"]
        .into_iter()
        .filter_map(|s| token.find(s))
        .min()
        .unwrap_or(0);
    let first = line.choice(&token[start..], byte)?;
    let mut result = vec![first];
    if result[0].0.contains("://") {
        return Some(result);
    }
    let start = (row - 3..row)
        .rev()
        .take_while(|&i| {
            runs.runs(i)
                .is_some_and(|r| r.iter().any(|r| !r.text.trim().is_empty()))
        })
        .last()
        .unwrap_or(row);
    let expand = |tight| {
        let mut line = Line::default();
        for i in start..=row + 3 {
            if !runs
                .runs(i)
                .is_some_and(|r| line.append(i, r, true, tight, width))
            {
                break;
            }
        }
        line.widen(point)
    };
    let mut sources = [false, true].map(|tight| expand(tight).into_iter());
    while sources.iter().any(|s| s.len() > 0) {
        for item in sources.iter_mut().filter_map(Iterator::next) {
            if !result.contains(&item) {
                result.push(item);
                if result.len() == 129 {
                    return Some(result);
                }
            }
        }
    }
    Some(result)
}

#[derive(PartialEq)]
pub(crate) struct Candidate {
    context: OpenContext,
    choices: Vec<Choice>,
}

impl Candidate {
    fn resolve(&self) -> Option<(Target, usize)> {
        self.choices
            .iter()
            .enumerate()
            .find_map(|(i, (text, _))| Some((opener::resolve(text, &self.context)?, i)))
    }
}

pub(super) struct Hover {
    candidate: Arc<Candidate>,
    target: Option<(Target, usize)>,
}

impl Hover {
    pub(super) fn spans(&self) -> &[Span] {
        self.target
            .as_ref()
            .map_or(&[], |(_, i)| &self.candidate.choices[*i].1)
    }
}

impl S {
    pub(super) fn resolved(
        &mut self,
        candidate: &Arc<Candidate>,
        found: (Target, usize),
        out: &mut Effects,
    ) {
        let id = candidate.context.pane;
        if let Some(hover) = self.pane_runtime.get_mut(&id).and_then(|p| p.link.as_mut())
            && Arc::ptr_eq(&hover.candidate, candidate)
        {
            hover.target = Some(found);
            out.push(Effect::Rows(id, Damage::Rows(vec![])));
        }
    }

    fn candidate(&self, pane: PaneId, point: Point) -> Option<Candidate> {
        let p = self.pane_runtime.get(&pane)?;
        let choices = candidates(p.displayed()?, point)?;
        let project = self.state.pane_project(pane)?;
        let context = OpenContext {
            pane,
            project: project.id,
            server: project.server_id,
            project_directory: project.directory.clone(),
            directory: p
                .directory
                .as_ref()
                .filter(|d| d.is_absolute())
                .map_or_else(|| project.directory.clone(), |d| d.as_path().into()),
        };
        Some(Candidate { context, choices })
    }

    pub(super) fn link(
        &mut self,
        id: PaneId,
        position: Option<[f32; 2]>,
        slide: f32,
        mods: Mods,
        click: Option<[f32; 2]>,
        out: &mut Effects,
    ) -> bool {
        let Some(p) = self.pane_runtime.get(&id) else {
            return false;
        };
        let held = mods.cmd
            || if cfg!(target_os = "macos") {
                mods.logo
            } else {
                mods.ctrl
            };
        let next = position
            .filter(|[x, y]| {
                held && !mods.shift && *x >= 0.0 && *y >= 0.0 && *y < f32::from(self.size(id).rows)
            })
            .and_then(|xy| p.point_at(xy, slide, false))
            .and_then(|point| self.candidate(id, point));
        let Some(p) = self.pane_runtime.get_mut(&id) else {
            return false;
        };
        if p.link.as_ref().map(|h| h.candidate.as_ref()) != next.as_ref() {
            p.link = next.map(|candidate| {
                let candidate = Arc::new(candidate);
                let target = Target::web_url(&candidate.choices[0].0).map(|t| (t, 0));
                if target.is_none() {
                    out.push(Effect::ResolveLink(candidate.clone()));
                }
                Hover { candidate, target }
            });
            out.push(Effect::Rows(id, Damage::Rows(vec![])));
        }
        if let Some(at) = click
            && let Some(h) = &p.link
            && let Some((target, _)) = &h.target
        {
            out.push(Effect::OpenLink(
                Box::new(OpenRequest {
                    target: target.clone(),
                    context: h.candidate.context.clone(),
                }),
                at,
            ));
            p.stop_drag();
            return true;
        }
        false
    }
}

pub(super) fn resolve(
    runner: &super::effects::Runner,
    model: &S,
    c: Arc<Candidate>,
) -> Option<Msg> {
    let server = c.context.server;
    if !server.is_local() {
        let epoch = model.servers.get(&server)?.epoch(server);
        let roots = super::remote::Roots::new(model, server);
        let home = model.state.server_home_directory(server)?;
        return runner.files(
            model,
            epoch,
            Box::new(move |client| {
                let client = client.ok()?;
                for (i, (text, _)) in c.choices.iter().take(33).enumerate() {
                    if Arc::strong_count(&c) == 1 {
                        return None;
                    }
                    let found =
                        Target::file(text, &c.context.directory, Some(&home), |path| match roots
                            .locate(path)
                        {
                            Some((id, relative)) => client.file_info(id, relative).is_ok(),
                            None => text.starts_with('/') || text.starts_with("file://"),
                        });
                    if let Some(target) = found {
                        return Some(Msg::Resolved(c, (target, i)));
                    }
                }
                None
            }),
        );
    }
    let Some(handle) = runner.handle.clone() else {
        return c.resolve().map(|t| Msg::Resolved(c, t));
    };
    let _ = rune::task::spawn_background("resolve-link", move || {
        if Arc::strong_count(&c) > 1
            && let Some(found) = c.resolve()
        {
            post(&handle, Msg::Resolved(c, found));
        }
    });
    None
}
