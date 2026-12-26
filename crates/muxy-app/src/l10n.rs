use muxy_core::l10n::{self, Arg};
pub(crate) use muxy_core::tr_key;
use muxy_ui::l10n as ui;
use muxy_ui::runtime::SharedString;

macro_rules! tr {
    ($($input:tt)+) => {
        muxy_ui::runtime::SharedString::from(muxy_core::tr!($($input)+))
    };
}
pub(crate) use tr;

pub(crate) fn translate(key: &'static str) -> SharedString {
    l10n::translate(key).into()
}

pub(crate) fn install() {
    ui::set_translator(translate_ui);
}

fn translate_ui(key: &str, args: &[ui::Arg<'_>]) -> String {
    if args.is_empty() {
        return l10n::translate(key).into_owned();
    }
    let args: Vec<_> = args
        .iter()
        .map(|arg| match arg {
            ui::Arg::Text(text) => Arg::from(text),
            ui::Arg::Int(value) => Arg::Int(*value),
            ui::Arg::UInt(value) => Arg::UInt(*value),
            ui::Arg::Float(value) => Arg::Float(*value),
        })
        .collect();
    l10n::format(key, &args)
}
