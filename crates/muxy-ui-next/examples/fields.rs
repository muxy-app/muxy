use std::{env, path::PathBuf};

use muxy_core::shortcuts::ShortcutId;
use muxy_ui_next::{
    Button, ButtonKind, ContentState, Divider, Icon, State, Status, Text, TextInput, help_look,
    keybinding, motion,
    theme::{ColorScheme, Metrics, THEMES},
};
use rune::{
    Cx, El, Env, Runtime, TextEdit, col,
    render::{Gpu, Offscreen, Renderer, write_png},
    row,
};
use rune_kit::Kit;

const CAPTURE_SIZE: (u16, u16) = (1000, 694);

struct Preview {
    kit: Kit,
    edits: [TextEdit; 9],
}

fn inputs(s: &Preview) -> El {
    let k = &s.kit;
    let m = k.ext::<Metrics>();
    let mut group = col().gap(m.space_16());
    let mut line = row().w_full().gap(m.space_24());
    for (i, (name, state)) in [
        ("Placeholder", State::Rest),
        ("Value", State::Rest),
        ("Selection", State::Rest),
        ("Hover", State::Hover),
        ("Pressed", State::Pressed),
        ("Focus", State::Focus),
        ("Disabled", State::Disabled),
        ("Busy", State::Busy),
        ("Invalid", State::Rest),
    ]
    .into_iter()
    .enumerate()
    {
        let field = TextInput::new(name, &s.edits[i], move |s: &mut Preview| &mut s.edits[i])
            .state(state)
            .label(name);
        let field = match i {
            1 => field,
            8 => field
                .invalid("Enter a folder that exists.")
                .icon(Icon::Folder),
            _ => field
                .placeholder("Find a project")
                .icon(Icon::Search)
                .clear_button("Clear search"),
        };
        line.push_child(
            col()
                .grow(1.0)
                .flex_basis(0.0)
                .gap(m.space_8())
                .child(Text::Label.truncated(k, name).color(k.c.text_muted))
                .child(field.build(k)),
        );
        if i % 3 == 2 {
            group.push_child(line);
            line = row().w_full().gap(m.space_24());
        }
    }
    group
}

fn indicators(k: &Kit, cx: &Cx<Preview>) -> El {
    let m = k.ext::<Metrics>();
    let mut badges = row().w_full().center_y().justify_between();
    for (role, name, count) in [
        (Status::Neutral, "Idle", 0),
        (Status::Accent, "New", 12),
        (Status::Success, "Ready", 3),
        (Status::Warning, "Pending", 8),
        (Status::Danger, "Failed", 1),
        (Status::Info, "Running", 42),
    ] {
        badges.push_child(
            row()
                .center_y()
                .gap(m.space_8())
                .child(role.dot(k, cx))
                .child(role.badge(k, cx, name))
                .child(role.count(k, cx, count)),
        );
    }
    let binding = |name: &str, chord| {
        row()
            .center_y()
            .gap(m.space_8())
            .child(Text::Body.truncated(k, name))
            .child(keybinding(k, chord))
    };
    let mut bindings = row().w_full().h(m.control()).center_y().justify_between();
    for (name, id) in [
        ("Commands", ShortcutId::ToggleCommandPalette),
        ("New tab", ShortcutId::NewTab),
        ("Focus left", ShortcutId::FocusPaneLeft),
        ("Zoom out", ShortcutId::DecreaseFontSize),
    ] {
        if let Some(chord) = id.definition().keys.first() {
            bindings.push_child(binding(name, chord));
            bindings.push_child(Divider::vertical().build(k));
        }
    }
    bindings.push_child(binding("All modifiers", "cmd-ctrl-alt-shift-fn-enter"));
    col().gap(m.space_16()).child(badges).child(bindings)
}

fn content(k: &Kit, actions: bool) -> El {
    let m = k.ext::<Metrics>();
    let mut examples = row().w_full().gap(m.space_8());
    for (kind, title, message, label) in [
        (
            ContentState::Empty(Icon::FolderOpen),
            "No projects",
            "Open a folder to get started.",
            "Open folder",
        ),
        (
            ContentState::Loading,
            "Loading projects",
            "Connecting to the server…",
            "Cancel",
        ),
        (
            ContentState::Error,
            "Connection failed",
            "The server is unavailable.",
            "Try again",
        ),
    ] {
        let button = actions.then(|| Button::new(ButtonKind::Secondary, label).build(k));
        let state = kind.build(k, title, message, button);
        examples.push_child(
            col()
                .grow(1.0)
                .flex_basis(0.0)
                .fill(k.c.layer_02)
                .radius(k.radius.lg)
                .child(state),
        );
    }
    examples
}

fn preview(s: &Preview, cx: &mut Cx<Preview>) -> El {
    let k = &s.kit;
    let m = k.ext::<Metrics>();
    cx.help_look(help_look(k));
    motion::root(col(), cx, false)
        .w_full()
        .h_full()
        .padding(m.space_24())
        .gap(m.space_24())
        .fill(k.c.bg_base)
        .child(inputs(s))
        .child(Divider::horizontal().build(k))
        .child(indicators(k, cx))
        .child(Divider::horizontal().build(k))
        .child(
            col()
                .gap(m.space_8())
                .child(content(k, false))
                .child(content(k, true)),
        )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(env::args_os().nth(1).ok_or("Pass a PNG output directory")?);
    let gpu = Gpu::try_new(Gpu::instance(), None)?;
    let (w, h) = CAPTURE_SIZE;
    let target = Offscreen::new(&gpu.device, w.into(), h.into());
    let mut renderer = Renderer::new(&gpu.device, target.format());
    for (name, file) in [("Muxy", "dark.png"), ("Muxy Light", "light.png")] {
        let (_, source) = THEMES
            .iter()
            .find(|(theme, _)| *theme == name)
            .ok_or(name)?;
        let kit = ColorScheme::parse(source).kit(Metrics::new(1.0));
        let env = Env::new(kit.dark, 1.0);
        let edits = [
            "",
            "muxy-ui-next",
            "Project settings",
            "muxy",
            "muxy",
            "muxy",
            "muxy",
            "muxy",
            "~/missing",
        ]
        .map(TextEdit::new);
        let mut rt = Runtime::new(Preview { kit, edits }, preview, (w.into(), h.into()), env);
        rt.frame(0.0);
        rt.update(|s, tx| {
            tx.focus("Selection", false);
            s.edits[2].set_selection(0, "Project".len());
        });
        rt.frame(0.0);
        rt.frame(0.25);
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
        write_png(
            &dir.join(file),
            target.width,
            target.height,
            &target.read(&gpu.device),
        )?;
    }
    Ok(())
}
