use rune::{El, TextEdit, Tx, row};

use crate::{
    Button, ButtonKind::Ghost, Icon, Kit, Size, Text, TextInput, Tooltip, theme::Metrics, tr,
};

#[derive(Clone, Copy, Debug)]
pub enum FindEvent {
    Change,
    Step(bool),
    Case,
    Regex,
    Close,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub regex: bool,
}

#[derive(Debug)]
pub struct FindBar<'a> {
    pub key: String,
    pub name: &'a str,
    pub counter: String,
    pub options: Option<FindOptions>,
    pub shortcuts: [&'a str; 3],
}

impl FindBar<'_> {
    pub fn build<S: 'static>(
        self,
        k: &Kit,
        edit: &TextEdit,
        access: impl Fn(&mut S) -> &mut TextEdit + 'static,
        notify: impl Fn(&mut S, FindEvent, &mut Tx) + Copy + 'static,
    ) -> El {
        use FindEvent::{Case, Change, Close, Regex, Step};
        let m = k.ext::<Metrics>();
        let send = move |event| move |s: &mut S, tx: &mut Tx| notify(s, event, tx);
        let input = TextInput::new(self.key, edit, access)
            .label(self.name)
            .placeholder(self.name)
            .icon(Icon::Search)
            .on_change(send(Change))
            .on_submit(move |s, tx| notify(s, Step(tx.mods().shift), tx))
            .on_cancel(send(Close))
            .build(k)
            .key_context("TerminalSearchInput")
            .flex_basis(0.0)
            .grow(1.0)
            .min_w(0.0);
        let icon = |glyph, name: String, key: &str, action| {
            let button = Button::icon_only(Ghost, glyph, &name)
                .size(Size::Compact)
                .build(k);
            Tooltip::new(name)
                .shortcut(key)
                .build(button)
                .on_press(send(action))
        };
        let [prev, next, close] = self.shortcuts;
        let mut bar = row()
            .role("group")
            .label(self.name)
            .w_full()
            .items_center()
            .gap(m.space_4())
            .padding(m.space_4())
            .fill(k.c.layer_01)
            .child(input)
            .child(
                Text::Caption
                    .truncated(k, self.counter)
                    .color(k.c.text_muted)
                    .max_w(m.notice_width())
                    .shrink(),
            )
            .child(icon(
                Icon::ChevronUp,
                tr!("Previous match").into(),
                prev,
                Step(true),
            ))
            .child(icon(
                Icon::ChevronDown,
                tr!("Next match").into(),
                next,
                Step(false),
            ));
        if let Some(options) = self.options {
            for (text, name, checked, action) in [
                ("Aa", tr!("Ignore Case"), !options.case_sensitive, Case),
                (".*", tr!("Regex"), options.regex, Regex),
            ] {
                let button = Button::new(Ghost, text)
                    .size(Size::Compact)
                    .selected(checked)
                    .build(k)
                    .label(name.as_ref())
                    .on_press(send(action));
                bar = bar.child(Tooltip::new(name).build(button));
            }
        }
        bar.child(icon(Icon::X, tr!("Close search").into(), close, Close))
    }
}
