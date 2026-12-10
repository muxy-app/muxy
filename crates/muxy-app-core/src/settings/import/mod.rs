mod herdr;
mod tmux;
mod zellij;

use std::collections::BTreeMap;

use crate::settings::profile::Bindings;
use crate::settings::{KeyChord, Keymap};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    Tmux,
    Zellij,
    Herdr,
}

impl Source {
    pub const ALL: [Self; 3] = [Self::Tmux, Self::Zellij, Self::Herdr];

    pub fn title(self) -> &'static str {
        match self {
            Self::Tmux => "tmux",
            Self::Zellij => "Zellij",
            Self::Herdr => "Herdr",
        }
    }

    pub fn default_path(self) -> &'static str {
        match self {
            Self::Tmux => "~/.tmux.conf",
            Self::Zellij => "~/.config/zellij/config.kdl",
            Self::Herdr => "~/.config/herdr/config.toml",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Issue {
    pub origin: String,
    pub reason: String,
}

impl Issue {
    pub(crate) fn new(origin: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            origin: origin.into(),
            reason: reason.into(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Binding {
    pub action: String,
    pub chord: KeyChord,
    pub origin: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Import {
    pub bindings: Vec<Binding>,
    pub unsupported_actions: Vec<Issue>,
    pub unsupported_syntax: Vec<Issue>,
    pub notes: Vec<Issue>,
}

pub const MAX_SOURCE_BYTES: usize = 1024 * 1024;

pub fn import(source: Source, text: &str) -> Import {
    if text.len() > MAX_SOURCE_BYTES {
        return Import {
            unsupported_syntax: vec![Issue::new(
                source.title(),
                "the configuration is larger than 1 MB",
            )],
            ..Import::default()
        };
    }
    match source {
        Source::Tmux => tmux::parse(text, true),
        Source::Zellij => zellij::parse(text, true),
        Source::Herdr => herdr::parse(text, true),
    }
}

pub(crate) fn preset(source: Source) -> BTreeMap<String, Bindings> {
    let defaults = match source {
        Source::Tmux => tmux::parse("", true),
        Source::Zellij => zellij::parse("", true),
        Source::Herdr => herdr::parse("", true),
    };
    defaults.resolve().table
}

impl Import {
    pub(crate) fn bind(&mut self, action: &str, steps: &[String], origin: &str) {
        match steps.join(" ").parse::<KeyChord>() {
            Ok(chord) => self.bindings.push(Binding {
                action: action.into(),
                chord,
                origin: origin.into(),
            }),
            Err(_) => self.unsupported_syntax.push(Issue::new(
                origin,
                format!("{} is not a shortcut Muxy can record", steps.join(" ")),
            )),
        }
    }

    pub fn resolve(&self) -> Resolution {
        let mut accepted: Vec<&Binding> = Vec::new();
        let mut conflicts = Vec::new();
        let all: Vec<&Binding> = self.bindings.iter().collect();
        if build(&all).is_ok() {
            accepted = all;
        } else {
            for binding in &self.bindings {
                accepted.push(binding);
                if let Err(error) = build(&accepted) {
                    accepted.pop();
                    conflicts.push(Issue::new(binding.origin.clone(), error));
                }
            }
        }
        let defaults = Keymap::default();
        let mut replaced = Vec::new();
        for binding in &accepted {
            if let Some(other) = Keymap::ACTIONS
                .iter()
                .find(|action| defaults.chord(**action) == Some(&binding.chord))
                && other.name() != binding.action
            {
                replaced.push(Issue::new(
                    binding.origin.clone(),
                    format!(
                        "{} replaces the shortcut of {}",
                        binding.chord,
                        other.name().replace('_', " ")
                    ),
                ));
            }
        }
        let mut table: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for binding in &accepted {
            table
                .entry(binding.action.clone())
                .or_default()
                .push(binding.chord.to_string());
        }
        Resolution {
            table: table
                .into_iter()
                .map(|(action, values)| (action, Bindings::Many(values)))
                .collect(),
            conflicts,
            replaced,
        }
    }
}

fn build(bindings: &[&Binding]) -> Result<Keymap, String> {
    let mut table: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for binding in bindings {
        table
            .entry(binding.action.clone())
            .or_default()
            .push(binding.chord.to_string());
    }
    Keymap::from_table(
        "import",
        table
            .into_iter()
            .map(|(action, values)| (action, Bindings::Many(values)))
            .collect(),
    )
    .map_err(|error| error.to_string())
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Resolution {
    pub table: BTreeMap<String, Bindings>,
    pub conflicts: Vec<Issue>,
    pub replaced: Vec<Issue>,
}

impl Resolution {
    pub fn imported(&self) -> usize {
        self.table
            .values()
            .map(|bindings| match bindings {
                Bindings::One(_) => 1,
                Bindings::Many(values) => values.len(),
            })
            .sum()
    }
}

pub(crate) fn modifier_step(modifiers: &[&str], key: &str) -> String {
    let mut step = String::new();
    for modifier in modifiers {
        step.push_str(modifier);
        step.push('-');
    }
    step.push_str(key);
    step
}
