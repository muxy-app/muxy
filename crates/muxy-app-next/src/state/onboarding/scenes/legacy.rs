use super::super::{Cx, Desktop, El, Icon, Kit, Metrics, S, Step, col, enter, row, text, tr};
use muxy_core::shortcuts::ShortcutId as Id;
use muxy_ui_next::motion::STAGGER;
use rune::Stagger;

fn letters(line: &str) -> impl Iterator<Item = String> + '_ {
    line.chars().map(|c| c.to_string())
}

impl S {
    pub(super) fn illustration(
        &self,
        k: &Kit,
        cx: &Cx<Desktop>,
        step: Step,
    ) -> (std::borrow::Cow<'static, str>, Vec<El>) {
        let terminal = |name: &str, cmd: &str, result: &str| terminal(k, cx, name, cmd, result);
        let tile = |icon, title: &str, detail: &str| panel(k, icon, title, detail);
        let mut items = Vec::new();
        let label = match step {
            Step::Projects => {
                items.push(tile(
                    Icon::FolderOpen,
                    &tr!("All Projects"),
                    "Home    web-app    api    docs",
                ));
                items.push(tile(Icon::GitBranch, "web-app", "main   /   feature/login"));
                let branch = "feature/login";
                items.push(terminal(branch, "git status", "On branch feature/login"));
                tr!("A sidebar of projects with their worktrees.")
            }
            Step::Extensions => {
                items.push(tile(Icon::Folder, &tr!("Files"), "src    /    App.tsx"));
                items.push(terminal("web-app", "git diff", " +  Add login form"));
                items.push(tile(Icon::GitBranch, &tr!("Git"), "main    +12   −3"));
                tr!("File and Git panels sliding in beside a terminal.")
            }
            Step::Agents => {
                items.push(tile(Icon::Claude, "Claude Code", &tr!("Waiting for you")));
                items.push(tile(Icon::Codex, "Codex", &tr!("Working")));
                items.push(tile(Icon::Cursor, "Cursor", &tr!("Done")));
                tr!("AI agents working, waiting for you, and done.")
            }
            Step::Composer | Step::Shortcuts => {
                let key = |icon, title: &str, id| tile(icon, title, &self.chord(id));
                if step == Step::Composer {
                    items.push(splits(k));
                    items.push(key(Icon::Pencil, &tr!("Composer"), Id::ToggleComposer));
                    items.push(typing(cx, "Fix the failing checkout test.", k));
                    items.push(key(Icon::ArrowUp, &tr!("Send"), Id::ComposerSubmit));
                    tr!("The composer open over two terminals, with a prompt being written.")
                } else {
                    items.push(key(Icon::Keyboard, &tr!("Split right"), Id::SplitRight));
                    items.push(splits(k));
                    items.push(key(
                        Icon::Search,
                        &tr!("Command palette"),
                        Id::ToggleCommandPalette,
                    ));
                    tr!("Keys being pressed as a window splits and the palette opens.")
                }
            }
            _ => return (super::description(step), items),
        };
        (label, items)
    }
}
fn terminal(k: &Kit, cx: &Cx<Desktop>, name: &str, command: &str, result: &str) -> El {
    let m = k.ext::<Metrics>();
    let c = k.c;
    let frame = col()
        .w(m.panel_height())
        .h(m.agents_min())
        .gap(m.space_8())
        .fill(c.bg_deep)
        .radius(k.radius.xl)
        .border(m.stroke(), c.border_base)
        .child(
            row()
                .py(m.space_8())
                .px(m.space_12())
                .center_y()
                .gap(m.space_6())
                .children([c.danger.icon, c.warning.icon, c.success.icon].map(|ink| {
                    row()
                        .size(m.space_6(), m.space_6())
                        .radius(k.radius.sm)
                        .fill(ink)
                }))
                .child(text(name).font(k.caption()).color(c.text_base)),
        )
        .child(typing(cx, command, k).mx(m.space_12()))
        .child(
            text(result)
                .font(k.caption())
                .color(c.success.icon)
                .mx(m.space_12())
                .wrap(),
        );
    k.elevate(frame, &k.elevation.floating)
}
fn panel(k: &Kit, icon: Icon, title: &str, detail: &str) -> El {
    let m = k.ext::<Metrics>();
    let c = k.c;
    row()
        .center_y()
        .gap(m.space_12())
        .px(m.space_16())
        .py(m.space_16())
        .w(m.panel_width())
        .fill(c.layer_01)
        .radius(k.radius.xl)
        .border(m.stroke(), c.border_base)
        .child(icon.sized(m.icon_xxl(), c.text_accent))
        .child(
            col()
                .gap(m.space_4())
                .child(text(title).color(c.text_base).font(m.heading()))
                .children(
                    (!detail.is_empty()).then(|| text(detail).font(k.ty.body).color(c.text_muted)),
                ),
        )
}
fn splits(k: &Kit) -> El {
    let m = k.ext::<Metrics>();
    let c = k.c;
    row().gap(m.space_4()).children(["web-app", "api"].map(|s| {
        col()
            .w(m.sidebar_min())
            .h(m.panel_min_height())
            .fill(c.layer_01)
            .radius(k.radius.lg)
            .center()
            .child(text(s).color(c.text_base).font(k.ty.body))
    }))
}
fn typing(cx: &Cx<Desktop>, line: &str, k: &Kit) -> El {
    let stagger = Stagger::new(if cx.is_reduced_motion() { 0. } else { STAGGER });
    row().children(letters(line).enumerate().map(|(i, ch)| {
        let glyph = text(ch)
            .font(k.caption())
            .color(k.c.text_base)
            .key(format!("{line}-{i}"));
        enter(glyph, cx, 0., 0.).enter_delay(stagger.delay(i, line.len()))
    }))
}

#[cfg(test)]
#[test]
fn reveal_preserves_multibyte_characters() {
    let line = "hé🌏";
    assert_eq!(letters(line).take(2).collect::<String>(), "hé");
    assert_eq!(letters(line).collect::<String>(), line);
}
