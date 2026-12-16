use muxy_ui_next::{Field, NumberRange, OverlayStack, PathPicker, TextInput, theme::Metrics};
use rune::{El, TextEdit, col};

use super::Gallery;
use rune_kit::{Combobox, ComboboxOption, ComboboxState, Select, SelectState};

#[derive(Default)]
pub(super) struct Samples {
    name: TextEdit,
    paths: [String; 3],
    recorder: muxy_ui_next::ShortcutRecorder,
    chord: String,
    size: rune_kit::NumberFieldState,
    shell: String,
    font: Option<String>,
    select: SelectState,
    combo: ComboboxState,
}

impl Samples {
    pub(super) fn new() -> Self {
        Self {
            chord: "ctrl-[".into(),
            size: rune_kit::NumberFieldState::new(Some(14.0)),
            ..Self::default()
        }
    }
}

pub(super) fn samples(s: &Gallery, stack: &mut OverlayStack<Gallery>) -> El {
    let k = &s.kit;
    let m = k.ext::<Metrics>();
    let empty = s.forms.name.text.trim().is_empty();
    let name = Field {
        label: "Profile name",
        required: true,
        help: Some("Shown in the profile list."),
        error: empty.then_some("Enter a profile name."),
        ..Field::default()
    };
    let input = TextInput::new("profile", &s.forms.name, |s: &mut Gallery| {
        &mut s.forms.name
    })
    .placeholder("Development")
    .in_field(k, name);
    let shell_field = Field {
        help: Some("Used for new terminals."),
        ..Field::new("Shell")
    };
    let shell = Select::new("shell", &["Bash", "Fish", "Zsh"])
        .placeholder("System default")
        .current((!s.forms.shell.is_empty()).then_some(&s.forms.shell))
        .open_state(&s.forms.select, |s: &mut Gallery| &mut s.forms.select)
        .on_choose(|s: &mut Gallery, id, _| s.forms.shell = id.into());
    let fonts =
        ["Fira Code", "JetBrains Mono", "Menlo", "SF Mono"].map(|v| ComboboxOption::new(v, v));
    let font = Combobox::new("font", &s.forms.combo, &fonts, |s: &mut Gallery| {
        &mut s.forms.combo
    })
    .current(s.forms.font.as_deref())
    .placeholder("System monospace")
    .on_choose(|s, id, _| s.forms.font = Some(id.into()));
    let range = NumberRange {
        min: 8.0,
        max: 32.0,
        step: 0.5,
    };
    let size = range.slider_field(
        k,
        "size",
        "Font size",
        &s.forms.size,
        |s: &mut Gallery| &mut s.forms.size,
        |_, _, _, _| {},
    );
    let recorder = s.forms.recorder.build(
        k,
        "shortcut",
        Field::new("Previous project"),
        Some(&s.forms.chord),
        |s: &mut Gallery| &mut s.forms.recorder,
        |s, v, _| s.forms.chord = v,
    );
    let path = |kind: PathPicker, label: &str, i: usize| {
        let options = rune::FileDialogOptions {
            title: label.into(),
            ..Default::default()
        };
        let mut field = Field::new(label);
        if matches!(kind, PathPicker::File) && s.forms.shell.is_empty() {
            field.state = muxy_ui_next::State::Disabled;
        }
        kind.build(
            k,
            label,
            field,
            &s.forms.paths[i],
            options,
            move |s: &mut Gallery, result, _| match result {
                Ok(Some(paths)) => {
                    s.forms.paths[i] = paths
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                }
                Ok(None) => {}
                Err(e) => s.forms.paths[i] = e.to_string(),
            },
        )
    };
    let left = col()
        .grow(1.0)
        .gap(m.space_16())
        .child(input)
        .child(Field::new("Font size").build(k, size))
        .child(recorder)
        .child(path(PathPicker::Files, "Configuration files", 0));
    let right = col()
        .grow(1.0)
        .gap(m.space_16())
        .child(stack.select(shell_field, shell))
        .child(stack.combobox(Field::new("Font"), font))
        .child(path(PathPicker::Folder, "Working directory", 1))
        .child(path(PathPicker::File, "Startup script", 2));
    rune::row()
        .w_full()
        .gap(m.space_32())
        .children([left, right])
}
