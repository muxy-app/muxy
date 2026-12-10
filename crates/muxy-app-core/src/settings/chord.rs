use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

use crate::settings::{Error, Result};

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct KeyChord(String);

pub(super) const MAX_STEPS: usize = 4;

impl KeyChord {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn steps(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.0.split(' ')
    }

    pub fn is_sequence(&self) -> bool {
        self.0.contains(' ')
    }

    pub fn step_count(&self) -> usize {
        self.steps().count()
    }

    pub fn last_step(&self) -> &str {
        self.steps().next_back().unwrap_or_default()
    }

    pub fn starts_with_steps(&self, other: &Self) -> bool {
        let mut steps = self.steps();
        other.steps().all(|step| steps.next() == Some(step))
    }

    pub fn is_prefix_of(&self, other: &Self) -> bool {
        self.step_count() < other.step_count() && other.starts_with_steps(self)
    }

    pub fn prefixes(&self) -> Vec<String> {
        let steps: Vec<&str> = self.steps().collect();
        (1..steps.len()).map(|end| steps[..end].join(" ")).collect()
    }

    pub fn join(&self, step: &Self) -> Result<Self> {
        format!("{self} {step}").parse()
    }

    pub(crate) fn default_binding(value: &str) -> Self {
        value.parse().unwrap_or_else(|_| Self(value.into()))
    }
}

impl FromStr for KeyChord {
    type Err = Error;

    fn from_str(source: &str) -> Result<Self> {
        let steps: Vec<&str> = source.split_whitespace().collect();
        if steps.is_empty() || steps.len() > MAX_STEPS {
            return Err(Error::new("chord", format!("invalid key chord {source:?}")));
        }
        let steps = steps
            .into_iter()
            .map(parse_step)
            .collect::<Result<Vec<_>>>()?;
        Ok(Self(steps.join(" ")))
    }
}

fn parse_step(source: &str) -> Result<String> {
    {
        let invalid = || Error::new("chord", format!("invalid key chord {source:?}"));
        let mut rest = source;
        let mut modifiers = [false; 5];
        let names = ["cmd", "ctrl", "alt", "shift", "fn"];
        while let Some((component, tail)) = rest.split_once('-') {
            let Some(index) = names.iter().position(|name| {
                component.eq_ignore_ascii_case(name)
                    || (*name == "cmd"
                        && (component.eq_ignore_ascii_case("super")
                            || component.eq_ignore_ascii_case("win")))
            }) else {
                break;
            };
            if modifiers[index] {
                return Err(invalid());
            }
            modifiers[index] = true;
            rest = tail;
        }
        let mut key = rest.to_ascii_lowercase();
        key = match key.as_str() {
            "plus" => "+".into(),
            "minus" => "-".into(),
            "return" => "enter".into(),
            "esc" => "escape".into(),
            _ => key,
        };
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_uppercase() {
            modifiers[3] = true;
        }
        if !valid_key(&key) {
            return Err(invalid());
        }
        let mut canonical = String::new();
        for (name, enabled) in names.into_iter().zip(modifiers) {
            if enabled {
                canonical.push_str(name);
                canonical.push('-');
            }
        }
        canonical.push_str(&key);
        Ok(canonical)
    }
}

fn valid_key(key: &str) -> bool {
    (key.chars().count() == 1 && key.chars().all(|c| !c.is_whitespace() && !c.is_control()))
        || matches!(
            key,
            "enter"
                | "escape"
                | "space"
                | "tab"
                | "backspace"
                | "delete"
                | "insert"
                | "home"
                | "end"
                | "pageup"
                | "pagedown"
                | "up"
                | "down"
                | "left"
                | "right"
        )
        || key.strip_prefix('f').is_some_and(|number| {
            number
                .parse::<u8>()
                .is_ok_and(|value| (1..=24).contains(&value) && number == value.to_string())
        })
}

impl TryFrom<String> for KeyChord {
    type Error = Error;

    fn try_from(value: String) -> Result<Self> {
        value.parse()
    }
}

impl From<KeyChord> for String {
    fn from(value: KeyChord) -> Self {
        value.0
    }
}

impl fmt::Display for KeyChord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
