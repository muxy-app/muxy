use muxy_ui_next::{Field, OverlayStack, TextInput, theme::Metrics};
use rune::{El, TextEdit, col};

use super::Gallery;

#[derive(Default)]
pub(super) struct Samples {
    name: TextEdit,
}

pub(super) fn samples(s: &Gallery, _stack: &mut OverlayStack<Gallery>) -> El {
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
    col().w_full().gap(m.space_16()).child(name.build(k, input))
}
