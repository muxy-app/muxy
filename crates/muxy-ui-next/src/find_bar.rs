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
        use FindEvent::{Case, Change, Close, Step};
        let m = k.ext::<Metrics>();
        let send = move |event| move |s: &mut S, tx: &mut Tx| notify(s, event, tx);
        let input = TextInput::new(self.key, edit, access);
        let input = if self.options.is_none() {
            input.icon(Icon::Search)
        } else {
            input
        };
        let input = input
            .label(self.name)
            .placeholder(self.name)
            .inline_search()
            .on_change(send(Change))
            .on_submit(move |s, tx| notify(s, Step(tx.mods().shift), tx))
            .on_cancel(send(Close))
            .build(k)
            .key_context("TerminalSearchInput")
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
            .h(m.control_medium() + m.space_8() + m.stroke())
            .pb(m.space_4() + m.stroke())
            .border_sides([0.0, 0.0, m.stroke(), 0.0], k.c.border_base)
            .child(
                row()
                    .px(m.space_4())
                    .min_w(0.0)
                    .flex_basis(0.0)
                    .grow(1.0)
                    .child(input),
            )
            .child(
                Text::Caption
                    .truncated(k, self.counter)
                    .color(k.c.text_muted)
                    .font(m.caption())
                    .max_w(m.find_counter_width())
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
            let ignore = !options.case_sensitive;
            let name = tr!("Ignore Case");
            let button = rune::text("Aa")
                .key("find-ignore-case")
                .role("switch")
                .label(name.as_ref())
                .checked(ignore)
                .cursor(rune::Cursor::Pointer)
                .focusable(true)
                .px(m.space_4())
                .font(k.ty.body)
                .color(if ignore {
                    k.c.bg_accent
                } else {
                    k.c.text_muted
                })
                .on_press(send(Case));
            bar = bar.child(Tooltip::new(name).build(button));
        }
        bar.child(icon(Icon::X, tr!("Close search").into(), close, Close))
    }
}
