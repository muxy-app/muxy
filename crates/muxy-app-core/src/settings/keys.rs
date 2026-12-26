use std::path::PathBuf;

use super::{Error, Result, Settings, TerminalSettings};

pub const TERMINAL: &str = "terminal";
const PROFILES: &str = "keymap_profiles";
const PROFILE_DEPTH: usize = 3;
const READ_ONLY: &[&str] = &["servers"];

#[derive(Clone, Debug)]
pub struct Profile {
    directory: PathBuf,
}

enum Scope {
    App(Vec<String>),
    Terminal(Vec<String>),
}

impl Profile {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    pub fn settings_path(&self) -> PathBuf {
        self.directory.join("settings.toml")
    }

    pub fn terminal_path(&self) -> PathBuf {
        self.directory.join("terminal.toml")
    }

    pub fn effective(&self) -> Result<toml::Table> {
        let settings = Settings::load(&self.settings_path())?;
        let terminal = TerminalSettings::load_native(&self.terminal_path())?;
        let mut table = app_table(&settings)?;
        table.insert(
            TERMINAL.into(),
            toml::Value::Table(to_table(&terminal, "terminal.toml")?),
        );
        Ok(table)
    }

    pub fn list(&self) -> Result<Vec<(String, toml::Value)>> {
        let mut entries = Vec::new();
        flatten(&mut Vec::new(), &self.effective()?, &mut entries);
        Ok(entries)
    }

    pub fn get(&self, key: &str) -> Result<toml::Value> {
        let segments = parse_key(key)?;
        let effective = toml::Value::Table(self.effective()?);
        lookup(&effective, &segments)
            .cloned()
            .ok_or_else(|| unknown(key))
    }

    pub fn set(&self, key: &str, raw: &str) -> Result<toml::Value> {
        let segments = parse_key(key)?;
        refuse_read_only(key, &segments)?;
        let current = self.get(key).ok();
        let value = parse_value(raw, current.as_ref());
        match scope(segments)? {
            Scope::App(segments) => {
                let terminal = TerminalSettings::load_native(&self.terminal_path())?;
                let segments = self.in_active_profile(key, segments)?;
                self.edit_app(key, &segments, &terminal, |document| {
                    insert(document, &segments, value.clone()).map_err(|error| error.to_string())
                })?;
            }
            Scope::Terminal(segments) => {
                let settings = Settings::load(&self.settings_path())?;
                self.edit_terminal(key, &segments, &settings, |table| {
                    insert(table, &segments, value.clone())
                })?;
            }
        }
        Ok(self.get(key).unwrap_or(value))
    }

    pub fn unset(&self, key: &str) -> Result<()> {
        let segments = parse_key(key)?;
        refuse_read_only(key, &segments)?;
        let known = self.get(key).is_ok();
        match scope(segments)? {
            Scope::App(segments) => {
                let terminal = TerminalSettings::load_native(&self.terminal_path())?;
                let target = self.in_active_profile(key, segments.clone())?;
                let redirected = target != segments;
                self.edit_app(key, &target, &terminal, |document| {
                    let removed = match target.split_at_checked(PROFILE_DEPTH) {
                        Some((table, rest))
                            if table[0] == PROFILES && (redirected || !rest.is_empty()) =>
                        {
                            lookup_table_mut(document, table).is_some_and(|table| {
                                if rest.is_empty() {
                                    table.clear();
                                    true
                                } else {
                                    remove(table, rest)
                                }
                            })
                        }
                        _ => remove(document, &target),
                    };
                    if removed || known {
                        Ok(())
                    } else {
                        Err(UNKNOWN.to_owned())
                    }
                })
            }
            Scope::Terminal(segments) => {
                let settings = Settings::load(&self.settings_path())?;
                self.edit_terminal(key, &segments, &settings, |table| {
                    if remove(table, &segments) || known {
                        Ok(())
                    } else {
                        Err(unknown(key))
                    }
                })
            }
        }
    }

    fn in_active_profile(&self, key: &str, mut segments: Vec<String>) -> Result<Vec<String>> {
        if segments.first().map(String::as_str) != Some("keymap") {
            return Ok(segments);
        }
        let settings = Settings::load(&self.settings_path())?;
        if settings.keymap.read_only() {
            return Err(Error::new(
                key,
                "can't be changed in a built-in profile; duplicate the profile first",
            ));
        }
        let active = settings.active_profile();
        if active != super::MUXY_PROFILE {
            segments.splice(..1, [PROFILES, "profiles", active].map(str::to_owned));
        }
        Ok(segments)
    }

    fn edit_app<T>(
        &self,
        key: &str,
        segments: &[String],
        terminal: &TerminalSettings,
        change: impl FnOnce(&mut toml::Table) -> std::result::Result<T, String>,
    ) -> Result<T> {
        super::document::edit_document(&self.settings_path(), |document| {
            let changed = change(document)?;
            let admitted = Settings::admit(document.clone())?;
            let settings = admitted.value;
            settings.validate_command_shortcuts(terminal)?;
            if segments.first().map(String::as_str) == Some(PROFILES) {
                check_profiles(segments, &settings, document)?;
            }
            check_used(
                segments,
                &admitted.kept,
                &app_table(&settings)?,
                document,
                |path| rejects_text::<Settings>(&admitted.kept, path),
            )?;
            Ok(changed)
        })
        .map_err(|error| Error::new(key, error))
    }

    fn edit_terminal<T>(
        &self,
        key: &str,
        segments: &[String],
        settings: &Settings,
        change: impl FnOnce(&mut toml::Table) -> Result<T>,
    ) -> Result<T> {
        let mut changed = None;
        TerminalSettings::edit_native(&self.terminal_path(), |terminal| {
            let mut table = to_table(&*terminal, "terminal.toml")?;
            changed = Some(change(&mut table)?);
            let next: TerminalSettings = toml::Value::Table(table.clone())
                .try_into()
                .map_err(|error| Error::new(key, error))?;
            next.native_source()?;
            settings.validate_command_shortcuts(&next)?;
            check_used(
                segments,
                &table,
                &to_table(&next, "terminal.toml")?,
                &table,
                |path| rejects_text::<TerminalSettings>(&table, path),
            )
            .map_err(|error| Error::new(key, error))?;
            *terminal = next;
            Ok(())
        })?;
        changed.ok_or_else(|| Error::new(key, "was not changed"))
    }
}

pub fn parse_key(key: &str) -> Result<Vec<String>> {
    let mut segments = Vec::new();
    let mut segment = String::new();
    let mut quoted = false;
    let mut characters = key.trim().chars();
    while let Some(character) = characters.next() {
        match character {
            '\\' if quoted => {
                let escaped = characters
                    .next()
                    .ok_or_else(|| Error::new(key, "ends inside an escape"))?;
                segment.push(escaped);
            }
            '"' => quoted = !quoted,
            '.' if !quoted => segments.push(std::mem::take(&mut segment)),
            character => segment.push(character),
        }
    }
    if quoted {
        return Err(Error::new(key, "has an unclosed quote"));
    }
    segments.push(segment);
    if segments.iter().any(String::is_empty) {
        return Err(Error::new(key, "is not a setting key"));
    }
    Ok(segments)
}

pub fn render_key(segments: &[String]) -> String {
    segments
        .iter()
        .map(|segment| {
            if !segment.is_empty()
                && segment
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || "_-".contains(character))
            {
                segment.clone()
            } else {
                format!("\"{}\"", segment.replace('\\', "\\\\").replace('"', "\\\""))
            }
        })
        .collect::<Vec<_>>()
        .join(".")
}

pub fn display(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => text.clone(),
        toml::Value::Table(table) => toml::to_string_pretty(table)
            .unwrap_or_default()
            .trim_end()
            .to_owned(),
        value => value.to_string(),
    }
}

fn scope(mut segments: Vec<String>) -> Result<Scope> {
    if segments.first().map(String::as_str) != Some(TERMINAL) {
        return Ok(Scope::App(segments));
    }
    segments.remove(0);
    if segments.is_empty() {
        return Err(Error::new(
            TERMINAL,
            "name a terminal setting, such as terminal.font_size",
        ));
    }
    Ok(Scope::Terminal(segments))
}

fn refuse_read_only(key: &str, segments: &[String]) -> Result<()> {
    if segments
        .first()
        .is_some_and(|first| READ_ONLY.contains(&first.as_str()))
    {
        return Err(Error::new(
            key,
            "is managed in Settings → Remote Servers and can't be changed here",
        ));
    }
    Ok(())
}

const UNKNOWN: &str =
    "is not a setting, or has no value; run `muxy config list` to see every setting";

fn unknown(key: &str) -> Error {
    Error::new(key, UNKNOWN)
}

fn to_table(value: &impl serde::Serialize, file: &str) -> Result<toml::Table> {
    match toml::Value::try_from(value).map_err(|error| Error::new(file, error))? {
        toml::Value::Table(table) => Ok(table),
        _ => Err(Error::new(file, "is not a table")),
    }
}

fn app_table(settings: &Settings) -> Result<toml::Table> {
    let mut table = to_table(settings, "settings.toml")?;
    let profiles = table
        .entry(PROFILES)
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    if let Some(profiles) = profiles.as_table_mut() {
        profiles.insert("active".into(), settings.active_profile().into());
    }
    Ok(table)
}

fn check_profiles(
    segments: &[String],
    settings: &Settings,
    document: &toml::Table,
) -> std::result::Result<(), Error> {
    let edited = segments.get(PROFILE_DEPTH - 1).filter(|name| {
        lookup_table(
            document,
            &[PROFILES.to_owned(), "profiles".to_owned(), (*name).clone()],
        )
        .is_some()
    });
    if let Some(name) = edited {
        settings.profile_keymap(name)?;
    }
    let chosen = document
        .get(PROFILES)
        .and_then(|profiles| profiles.get("active"))
        .and_then(toml::Value::as_str);
    if let Some(chosen) = chosen
        && chosen != settings.active_profile()
    {
        settings.profile_keymap(chosen)?;
    }
    Ok(())
}

fn lookup_table_mut<'a>(
    table: &'a mut toml::Table,
    segments: &[String],
) -> Option<&'a mut toml::Table> {
    segments.iter().try_fold(table, |table, segment| {
        table.get_mut(segment)?.as_table_mut()
    })
}

fn parse_value(raw: &str, current: Option<&toml::Value>) -> toml::Value {
    let parsed = toml::from_str::<toml::Table>(&format!("value = {raw}"))
        .ok()
        .filter(|table| table.len() == 1)
        .and_then(|mut table| table.remove("value"));
    match (parsed, current) {
        (Some(toml::Value::Integer(number)), Some(toml::Value::Float(_))) =>
        {
            #[allow(clippy::cast_precision_loss, reason = "settings hold small numbers")]
            toml::Value::Float(number as f64)
        }
        (Some(toml::Value::String(text)), _) => toml::Value::String(text),
        (Some(_), Some(toml::Value::String(_))) | (None, _) => toml::Value::String(raw.to_owned()),
        (Some(value), _) => value,
    }
}

fn lookup<'a>(value: &'a toml::Value, segments: &[String]) -> Option<&'a toml::Value> {
    segments
        .iter()
        .try_fold(value, |value, segment| value.as_table()?.get(segment))
}

fn insert(table: &mut toml::Table, segments: &[String], value: toml::Value) -> Result<()> {
    let Some((last, parents)) = segments.split_last() else {
        return Err(Error::new("", "is not a setting key"));
    };
    let mut target = table;
    for (index, segment) in parents.iter().enumerate() {
        let entry = target
            .entry(segment.clone())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        target = entry.as_table_mut().ok_or_else(|| {
            Error::new(
                render_key(&segments[..=index]),
                "holds a value, not other settings",
            )
        })?;
    }
    target.insert(last.clone(), value);
    Ok(())
}

fn remove(table: &mut toml::Table, segments: &[String]) -> bool {
    let Some((first, rest)) = segments.split_first() else {
        return false;
    };
    if rest.is_empty() {
        return table.remove(first).is_some();
    }
    let Some(child) = table.get_mut(first).and_then(toml::Value::as_table_mut) else {
        return false;
    };
    let removed = remove(child, rest);
    if removed && child.is_empty() {
        table.remove(first);
    }
    removed
}

fn check_used(
    segments: &[String],
    kept: &toml::Table,
    saved: &toml::Table,
    edited: &toml::Table,
    known: impl Fn(&[String]) -> bool,
) -> std::result::Result<(), String> {
    let Some(value) = lookup_table(edited, segments) else {
        return Ok(());
    };
    let mut path = segments.to_vec();
    let used = lookup_table(kept, segments) == Some(value)
        && covers(lookup_table(saved, segments), value, &mut path, &known);
    if !used {
        return Err(
            "is not a setting, or that value isn't allowed; run `muxy config list` to see every setting"
                .to_owned(),
        );
    }
    Ok(())
}

fn covers(
    saved: Option<&toml::Value>,
    edited: &toml::Value,
    path: &mut Vec<String>,
    known: &impl Fn(&[String]) -> bool,
) -> bool {
    match (saved, edited) {
        (None, toml::Value::Array(items)) if items.is_empty() => known(path),
        (None, toml::Value::Table(table)) if table.is_empty() => known(path),
        (Some(toml::Value::Table(saved)), toml::Value::Table(edited)) => {
            edited.iter().all(|(key, value)| {
                path.push(key.clone());
                let covered = covers(saved.get(key), value, path, known);
                path.pop();
                covered
            })
        }
        (Some(toml::Value::Array(saved)), toml::Value::Array(edited)) => {
            saved.len() == edited.len()
                && saved
                    .iter()
                    .zip(edited)
                    .all(|(saved, value)| covers(Some(saved), value, path, known))
        }
        (None, _) | (Some(_), toml::Value::Table(_) | toml::Value::Array(_)) => false,
        (Some(_), _) => true,
    }
}

fn rejects_text<T: serde::de::DeserializeOwned>(base: &toml::Table, path: &[String]) -> bool {
    let mut probe = base.clone();
    insert(&mut probe, path, toml::Value::String(String::new())).is_ok()
        && toml::Value::Table(probe).try_into::<T>().is_err()
}

fn lookup_table<'a>(table: &'a toml::Table, segments: &[String]) -> Option<&'a toml::Value> {
    let (first, rest) = segments.split_first()?;
    lookup(table.get(first)?, rest)
}

fn flatten(
    prefix: &mut Vec<String>,
    table: &toml::Table,
    entries: &mut Vec<(String, toml::Value)>,
) {
    for (key, value) in table {
        prefix.push(key.clone());
        match value {
            toml::Value::Table(child) if !child.is_empty() => flatten(prefix, child, entries),
            value => entries.push((render_key(prefix), value.clone())),
        }
        prefix.pop();
    }
}
