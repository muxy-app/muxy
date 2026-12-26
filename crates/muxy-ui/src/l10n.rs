use std::borrow::Cow;
use std::fmt::Write;

use gpui::SharedString;

pub use crate::{tr, tr_key};

#[macro_export]
macro_rules! tr {
    ($key:literal $(, $arg:expr)* $(,)?) => {
        $crate::l10n::format($key, &[$($crate::l10n::Arg::from($arg)),*])
    };
}

#[macro_export]
macro_rules! tr_key {
    ($key:literal $(,)?) => {
        $key
    };
}

#[derive(Clone, Debug, PartialEq)]
pub enum Arg<'a> {
    Text(Cow<'a, str>),
    Int(i64),
    UInt(u64),
    Float(f64),
}

impl<'a, T: AsRef<str> + ?Sized> From<&'a T> for Arg<'a> {
    fn from(text: &'a T) -> Self {
        Self::Text(Cow::Borrowed(text.as_ref()))
    }
}

impl From<String> for Arg<'_> {
    fn from(text: String) -> Self {
        Self::Text(Cow::Owned(text))
    }
}

impl<'a> From<Cow<'a, str>> for Arg<'a> {
    fn from(text: Cow<'a, str>) -> Self {
        Self::Text(text)
    }
}

macro_rules! numbers {
    ($variant:ident, $target:ty: $($source:ty),+) => {
        $(impl From<$source> for Arg<'_> {
            #[allow(clippy::cast_lossless, clippy::cast_possible_wrap, reason = "every source fits")]
            fn from(value: $source) -> Self {
                Self::$variant(value as $target)
            }
        })+
    };
}

numbers!(Int, i64: i8, i16, i32, i64, isize);
numbers!(UInt, u64: u8, u16, u32, u64, usize);
numbers!(Float, f64: f32, f64);

pub type Translator = fn(&str, &[Arg<'_>]) -> String;

#[cfg(not(any(test, feature = "test-support")))]
static TRANSLATOR: std::sync::Mutex<Translator> = std::sync::Mutex::new(english);

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static TRANSLATOR: std::cell::Cell<Translator> = const { std::cell::Cell::new(english) };
}

pub fn set_translator(translator: Translator) {
    #[cfg(not(any(test, feature = "test-support")))]
    {
        *crate::sync::lock(&TRANSLATOR) = translator;
    }
    #[cfg(any(test, feature = "test-support"))]
    TRANSLATOR.set(translator);
}

pub fn translate(key: &str) -> SharedString {
    format(key, &[])
}

pub fn format(key: &str, args: &[Arg<'_>]) -> SharedString {
    #[cfg(not(any(test, feature = "test-support")))]
    let translator = *crate::sync::lock(&TRANSLATOR);
    #[cfg(any(test, feature = "test-support"))]
    let translator = TRANSLATOR.get();
    translator(key, args).into()
}

pub fn plural<'a>(count: impl Into<Arg<'a>>, one: &str, other: &str) -> SharedString {
    let count = count.into();
    let key = match count {
        Arg::Int(-1 | 1) | Arg::UInt(1) => one,
        _ => other,
    };
    format(key, &[count])
}

pub fn english(key: &str, args: &[Arg<'_>]) -> String {
    let mut out = String::with_capacity(key.len());
    let mut rest = key;
    let mut args = args.iter();
    while let Some((text, spec)) = rest.split_once('%') {
        out.push_str(text);
        if let Some(after) = spec.strip_prefix('%') {
            out.push('%');
            rest = after;
            continue;
        }
        let Some(after) = spec.strip_prefix('@').or_else(|| spec.strip_prefix("lld")) else {
            return key.to_owned();
        };
        let _ = match args.next() {
            Some(Arg::Text(text)) => out.write_str(text),
            Some(Arg::Int(value)) => write!(out, "{value}"),
            Some(Arg::UInt(value)) => write!(out, "{value}"),
            Some(Arg::Float(value)) => write!(out, "{value}"),
            None => return key.to_owned(),
        };
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests;
