use super::*;
use muxy_core::shortcuts::ShortcutId as Id;
use std::borrow::Cow;
type Label = Cow<'static, str>;
impl S {
    fn intro(&self, step: Step) -> (Label, Label) {
        match step {
            Welcome => (
                tr!("Welcome to Muxy"),
                tr!(
                    "Terminals that keep running, organized around your projects. This short tour shows you around and sets up the essentials."
                ),
            ),
            Server => (
                tr!("Your terminals live on a server"),
                tr!(
                    "A small background program, muxy-server, runs every terminal. This app, the muxy command, and your phone are all clients of it."
                ),
            ),
            Projects => (
                tr!("Everything starts with a project"),
                tr!(
                    "A project is a folder with its own tabs, splits, and worktrees. Switch with a click, and everything is where you left it."
                ),
            ),
            Extensions => (
                tr!("Add the essentials"),
                tr!(
                    "Most people start with these two. Find more anytime in Settings → Extensions."
                ),
            ),
            Agents => (
                tr!("Made for AI coding agents"),
                tr!(
                    "Run Claude Code, Codex, Cursor, OpenCode, and more in any terminal. Muxy sees what each one is doing, with no setup."
                ),
            ),
            Composer => (
                tr!("Room to write"),
                tr!(
                    "Press %@ to open the composer, a text box for long prompts and commands. It's made for talking to AI agents.",
                    self.chord(Id::ToggleComposer).as_str()
                ),
            ),
            Remote => (
                tr!("Bring your servers in"),
                tr!(
                    "Add a computer over SSH and its projects sit beside your local ones. Its terminals keep running when you disconnect."
                ),
            ),
            Mobile => (
                tr!("Take your terminals with you"),
                tr!(
                    "Watch agents, answer their questions, and type from your phone. It connects straight to your computer, with no cloud and no account."
                ),
            ),
            Shortcuts => (
                tr!("A few keys to remember"),
                tr!(
                    "Everything else is in the command palette. Change any shortcut in Settings → Keyboard."
                ),
            ),
        }
    }
    fn points(&self, step: Step) -> Vec<(Icon, Label, Label)> {
        match step {
            Welcome => vec![
                (
                    Icon::Puzzle,
                    tr!("Set up the essentials"),
                    tr!("Add a project and the extensions most people start with."),
                ),
                (
                    Icon::Sparkles,
                    tr!("See what makes it different"),
                    tr!("Background terminals, AI agents, remote servers, and your phone."),
                ),
                (
                    Icon::Clock,
                    tr!("About a minute"),
                    tr!("Skip whenever you like. You can replay it from the command palette."),
                ),
            ],
            Server => vec![
                (
                    Icon::Restore,
                    tr!("Quit whenever you like"),
                    tr!("Close the window or quit the app, and your terminals keep running."),
                ),
                (
                    Icon::Overlap,
                    tr!("One terminal, any client"),
                    tr!("Open the same terminal from several apps at once."),
                ),
                (
                    Icon::Sparkles,
                    tr!("Nothing to manage"),
                    tr!("The server starts by itself when an app needs it."),
                ),
            ],
            Projects => vec![
                (
                    Icon::Palette,
                    tr!("Make it yours"),
                    tr!("Right-click a project to change its icon, color, or logo."),
                ),
                (
                    Icon::GitBranch,
                    tr!("Worktrees built in"),
                    tr!(
                        "Press %@ to give a branch its own tabs and terminals.",
                        self.chord(Id::NewWorktree).as_str()
                    ),
                ),
                (
                    Icon::LayoutSplit,
                    tr!("Layouts you can share"),
                    tr!("Keep a layout in .muxy/layouts to reopen the same workspace."),
                ),
            ],
            Agents => vec![
                (
                    Icon::Eye,
                    tr!("Working, waiting, or done"),
                    tr!("Tabs and projects show each agent's state, and waiting comes first."),
                ),
                (
                    Icon::Bell,
                    tr!("Know when you're needed"),
                    tr!(
                        "Get a notification when an agent needs you or finishes. Click it to jump right there."
                    ),
                ),
                (
                    Icon::Dashboard,
                    tr!("All of them at a glance"),
                    tr!(
                        "Press %@ for the agents panel, with every running agent in one list.",
                        self.chord(Id::ToggleAgentsPanel).as_str()
                    ),
                ),
            ],
            Composer => vec![
                (
                    Icon::File,
                    tr!("Files and images"),
                    tr!(
                        "Attach, drop, or paste them. Files go in as paths, and AI tools can read your images."
                    ),
                ),
                (
                    Icon::Columns,
                    tr!("Send it where it's needed"),
                    tr!(
                        "Send to the active terminal, or to every terminal you can see in the project."
                    ),
                ),
                (
                    Icon::Pencil,
                    tr!("Your draft stays"),
                    tr!("Each project keeps its own draft, even across restarts."),
                ),
            ],
            Remote => vec![
                (
                    Icon::Sparkles,
                    tr!("Little to set up"),
                    tr!("When a server lacks Muxy, the app offers to install it there."),
                ),
                (
                    Icon::Network,
                    tr!("No SSH? Pair instead"),
                    tr!("Another computer's Settings → Clients gives you a link to pair with."),
                ),
                (
                    Icon::Tower,
                    tr!("Find them later"),
                    tr!("The Servers section at the bottom of the sidebar manages every server."),
                ),
            ],
            _ => vec![],
        }
    }
}

pub(super) fn caps(key: &str) -> Vec<String> {
    crate::commands::keymap::menu_shortcut(key)
        .map_or_else(|| vec![key.into()], |s| s.menu_keycaps())
}

impl S {
    fn keys(&self, id: Id) -> Vec<String> {
        self.settings
            .keymap
            .chord(id)
            .map(|key| caps(key.as_str()))
            .unwrap_or_default()
    }

    pub(super) fn chord(&self, id: Id) -> String {
        self.keys(id)
            .join(if cfg!(target_os = "macos") { "" } else { "+" })
    }

    pub(super) fn tour_body(&self, k: &Kit, tour: &Tour) -> El {
        let step = tour.step;
        let m = k.ext::<Metrics>();
        let (title, description) = self.intro(step);
        let mut body = col().gap(m.space_20()).child(
            col()
                .gap(m.space_8())
                .child(
                    text(title)
                        .role("heading")
                        .wrap()
                        .font(m.hero())
                        .color(k.c.text_base),
                )
                .child(
                    text(description)
                        .wrap()
                        .font(m.lead())
                        .color(k.c.text_muted),
                ),
        );
        if matches!(step, Projects | Remote) {
            let mut line = row().center_y().gap(m.space_12());
            let (btn, added) = if step == Projects {
                (
                    button(
                        k,
                        "add-project",
                        tr!("Add a Project…"),
                        Secondary,
                        Action::Project,
                        true,
                    ),
                    &tour.added_project,
                )
            } else {
                (
                    button(
                        k,
                        "add-server",
                        tr!("Add a Server…"),
                        Secondary,
                        Action::AddServer,
                        self.capabilities
                            .supports(muxy_core::capability::Feature::SshRemotes),
                    ),
                    &tour.added_server,
                )
            };
            line.push_child(btn);
            if let Some(name) = added {
                line.push_child(confirmation(k, tr!("%@ added", name)));
            }
            body.push_child(line);
        }
        if step == Extensions {
            return self.offer_cards(k, body);
        }
        if step == Shortcuts {
            return body.gap(m.space_16()).child(self.shortcuts(k));
        }
        let mut points = col().gap(m.space_16());
        for (icon, title, detail) in self.points(step) {
            points.push_child(
                row()
                    .gap(m.space_12())
                    .child(
                        row()
                            .center()
                            .size(m.control(), m.control())
                            .radius(k.radius.md)
                            .fill(k.ext::<theme::Colors>().accent_soft)
                            .child(icon.sized(m.icon_md(), k.c.text_accent)),
                    )
                    .child(
                        col()
                            .grow(1.)
                            .min_w(0.)
                            .flex_basis(0.)
                            .gap(m.space_2())
                            .child(
                                text(title)
                                    .font(Metrics::semibold(k.ty.body))
                                    .color(k.c.text_base)
                                    .wrap(),
                            )
                            .child(note(k, detail)),
                    ),
            );
        }
        body.child(points)
    }

    fn shortcuts(&self, k: &Kit) -> El {
        let m = k.ext::<Metrics>();
        let rows = [
            (Id::ToggleCommandPalette, tr!("Command palette")),
            (Id::AddProject, tr!("Add a project")),
            (Id::NewTab, tr!("New tab")),
            (Id::SplitRight, tr!("Split right")),
            (Id::SplitDown, tr!("Split down")),
            (Id::ToggleSidebar, tr!("Show or hide the sidebar")),
            (Id::ToggleAgentsPanel, tr!("Agents panel")),
            (Id::ToggleComposer, tr!("Composer")),
            (Id::OpenSettings, tr!("Settings")),
        ];
        col()
            .gap(m.space_4())
            .children(rows.into_iter().map(|(id, label)| {
                let keys = row()
                    .gap(m.space_2())
                    .children(self.keys(id).into_iter().map(|cap| {
                        row()
                            .min_w(m.space_20())
                            .h(m.space_20())
                            .px(m.space_4())
                            .center()
                            .radius(k.radius.sm)
                            .border(m.stroke(), k.c.border_base)
                            .fill(k.c.bg_deep)
                            .child(text(cap).font(k.caption()).color(k.c.text_muted))
                    }));
                row()
                    .center_y()
                    .h(m.control())
                    .child(
                        text(label)
                            .font(k.ty.body)
                            .color(k.c.text_base)
                            .grow(1.)
                            .shrink()
                            .truncate(),
                    )
                    .child(keys)
            }))
    }
}

pub(super) fn note(k: &Kit, label: impl Into<String>) -> El {
    text(label.into())
        .font(k.caption().lh(k.ext::<Metrics>().space_15()))
        .color(k.c.text_muted)
        .wrap()
}

pub(super) fn confirmation(k: &Kit, label: Label) -> El {
    let m = k.ext::<Metrics>();
    row()
        .gap(m.space_6())
        .center_y()
        .shrink()
        .min_w(0.)
        .child(Icon::CircleCheck.sized(m.icon_md(), k.c.success.icon))
        .child(
            text(label)
                .font(k.caption())
                .color(k.c.text_base)
                .shrink()
                .truncate(),
        )
}
