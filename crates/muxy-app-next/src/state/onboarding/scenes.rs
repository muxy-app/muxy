use super::{Cx, Desktop, El, Icon, Kit, Metrics, S, Step, col, enter, row, text, theme, tr};
use muxy_core::shortcuts::ShortcutId as Id;
use muxy_ui_next::motion::STAGGER;
use rune::Stagger;

fn letters(line: &str) -> impl Iterator<Item = String> + '_ {
    line.chars().map(|c| c.to_string())
}

impl S {
    pub(super) fn scene(&self, k: &Kit, cx: &Cx<Desktop>, step: Step, width: f32) -> El {
        let m = k.ext::<Metrics>();
        let dark = self.scheme("Muxy", true).kit(*m);

        let (label, items) = self.illustration(&dark, cx, step);
        let stagger = Stagger::new(if cx.is_reduced_motion() { 0. } else { STAGGER });
        let count = items.len();
        let scene = col()
            .center()
            .gap(m.space_20())
            .children(items.into_iter().enumerate().map(|(i, el)| {
                let el = el.key(format!("scene-{step:?}-{i}"));
                enter(el, cx, 0., m.space_16()).enter_delay(stagger.delay(i, count))
            }));
        col()
            .key("onboarding-art")
            .role("img")
            .label(label)
            .w(width * Metrics::ART_SHARE - m.space_12())
            .mx(m.space_6())
            .my(m.space_6())
            .clip_rounded(k.radius.xl)
            .fill(theme::illustration())
            .center()
            .window_drag_only()
            .child(scene.a11y_hidden())
    }

    fn illustration(
        &self,
        k: &Kit,
        cx: &Cx<Desktop>,
        step: Step,
    ) -> (std::borrow::Cow<'static, str>, Vec<El>) {
        let m = k.ext::<Metrics>();
        let c = k.c;
        let terminal = |name: &str, cmd: &str, result: &str| terminal(k, cx, name, cmd, result);
        let tile = |icon, title: &str, detail: &str| panel(k, icon, title, detail);
        let mut items = Vec::new();
        let label = match step {
            Step::Welcome => {
                let logo = row().children([c.info.icon, c.bg_accent].map(|ink| {
                    Icon::ChevronRight
                        .sized(m.agents_min(), ink)
                        .mx(-m.picker_top())
                }));
                let web = "VITE ready in 312 ms\n→ Local: localhost:5173";
                let tests = "Finished in 1.84s\n128 passed";
                let claude = "✻ Fixing the failing test\n✓ All tests pass";
                let web = terminal("npm run dev", "npm run dev", web);
                let tests = terminal("cargo watch", "cargo watch -x test", tests);
                let claude = terminal("claude", "claude", claude);
                items.extend([
                    logo,
                    row().child(web).child(tests.mt(-m.space_20())),
                    claude.mt(-m.settings_axis()),
                ]);
                tr!("Muxy's logo above terminals running side by side.")
            }
            Step::Server => {
                let clients = |a: (Icon, &str), b: (Icon, &str)| {
                    row().gap(m.space_24()).children(
                        [a, b].map(|(icon, title)| tile(icon, title, "").w(m.sidebar_min())),
                    )
                };
                items.push(clients(
                    (Icon::Monitor, &tr!("Desktop app")),
                    (Icon::Terminal, &tr!("Terminal UI")),
                ));
                items.push(tile(Icon::Server, "muxy-server", &tr!("Always running")));
                items.push(clients(
                    (Icon::Terminal, "muxy command"),
                    (Icon::Network, &tr!("Phone")),
                ));
                tr!(
                    "The desktop app, terminal UI, command line, and phone all connected to one server."
                )
            }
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
            Step::Remote => {
                items.push(Icon::Network.sized(m.settings_axis(), c.bg_accent));
                items.push(tile(Icon::Monitor, &tr!("Local Server"), "web-app"));
                items.push(tile(Icon::Server, "ssh devbox", &tr!("Connected")));
                tr!("This computer connected to remote servers over SSH.")
            }
            Step::Mobile => {
                items.push(self.handset(k));
                tr!("A phone beside the code that pairs it.")
            }
        };
        (label, items)
    }
    fn handset(&self, k: &Kit) -> El {
        let m = k.ext::<Metrics>();
        let c = k.c;
        let phone = col()
            .center()
            .gap(m.space_16())
            .w(m.floating_min_height())
            .h(m.servers_width())
            .radius(m.space_24())
            .border(m.space_4(), c.border_base)
            .fill(c.layer_01)
            .child(Icon::Claude.sized(m.settings_axis(), c.bg_accent))
            .child(
                text(tr!("Waiting for you"))
                    .font(k.ty.body)
                    .color(c.warning.icon),
            );
        let qr = self.phone.code(k).unwrap_or_else(|| {
            text(tr!("Your code appears here"))
                .font(k.ty.body)
                .color(c.text_muted)
        });

        row().gap(m.space_16()).center_y().child(phone).child(qr)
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
