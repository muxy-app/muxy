use muxy_ui_next::{Field, OverlayStack, TextInput, theme::Metrics};
use rune::{El, TextEdit, col};

use super::Gallery;
use rune_kit::{Select, SelectState};

#[derive(Default)]
pub(super) struct Samples {
    name: TextEdit,
    shell: String,
    select: SelectState,
}

pub(super) fn samples(s: &Gallery, stack: &mut OverlayStack<Gallery>) -> El {
    let k = &s.kit;
    let m = k.ext::<Metrics>();
    let name = Field {
        label: "Profile name",
        required: true,
        help: Some("Shown in the profile list."),
        error: s
            .forms
            .name
            .text
            .trim()
            .is_empty()
            .then_some("Enter a profile name."),
        ..Field::default()
    };
    let input = TextInput::new("profile", &s.forms.name, |s: &mut Gallery| {
        &mut s.forms.name
    })
    .label(name.label)
    .placeholder("Development")
    .build(k);
    let shell = Select::new("shell", &["Bash", "Fish", "Zsh"])
        .placeholder("System default")
        .current((!s.forms.shell.is_empty()).then_some(&s.forms.shell))
        .open_state(&s.forms.select, |s: &mut Gallery| &mut s.forms.select)
        .on_choose(|s: &mut Gallery, id, _| s.forms.shell = id.into());
    let left = col()
        .grow(1.0)
        .gap(m.space_16())
        .child(name.build(k, input));
    let right = col()
        .grow(1.0)
        .gap(m.space_16())
        .child(stack.select(Field::new("Shell"), shell));
    rune::row()
        .w_full()
        .gap(m.space_32())
        .children([left, right])
}
