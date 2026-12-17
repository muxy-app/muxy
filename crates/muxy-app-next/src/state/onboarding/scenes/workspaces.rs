use super::super::offers::Phase;
use super::{
    DIM, EDGE, El, Icon, LINE, M, MUTED, Path, S, Shape, TAU, Tour, WHITE, amber, band, bold,
    caption, card, chip, col, cursor, cyan, dot, drawing, ease, fg, green, indigo, label, letter,
    mono, orchid, paper, pink, progress, raised, rect, rise, rule, span, stack, strip, tile, tint,
    tr, typed, units, violet, wave, window,
};
use muxy_ui_next::theme::art::{blue, selected};
use rune::LineCap;

pub(super) fn projects(t: f32, tour: &Tour) -> El {
    let local = t % 12.;
    let visible = 1. - rise(local, 11.3, 0.55);
    let expand = rise(local, 1.5, 0.5) * visible;
    let branch = rise(local, 3.4, 0.25) * visible;
    let recolor = rise(local, 7.4, 0.4) * visible;
    let show = span(local, 6.2, 10.4, 0.3);
    let name = tour.added_project.as_deref().unwrap_or("api-server");
    let initial = name.chars().take(1).collect::<String>().to_uppercase();
    let web = indigo().mix(pink(), recolor);
    let rows = [
        (Icon::House.glyph(13., MUTED), tr!("Home")),
        (letter(15., cyan(), &initial), name.into()),
        (letter(15., web, "W"), "web-app".into()),
        (letter(15., green(), "M"), "mobile".into()),
        (letter(15., orchid(), "D"), "docs".into()),
    ];
    let mut rail = tile(152., 394., 0., tint(raised(), 0.55))
        .absolute(0., 0.)
        .clip_corners([M.space_10(), 0., 0., M.space_10()]);
    for (i, (icon, title)) in rows.into_iter().enumerate() {
        let slide = rise(t, 0.2 + units(i) * 0.13, 0.45);
        let y = 52. + units(i) * 26. + if i > 2 { 66. * expand } else { 0. };
        let bg = selected(i == 2 && branch < 0.5);
        let item = band(14. * slide - 8., y, 140., 24.)
            .radius(M.space_5())
            .fill(bg)
            .opacity(slide);
        rail.push_child(compose!(item.px(M.space_6()).gap(M.space_7());
            icon, label(10.5, fg(0.9), title).shrink().truncate()));
    }
    let names = ["main".into(), "feature/login".into(), tr!("+ New Worktree")];
    for (i, title) in names.into_iter().enumerate() {
        let item = band(16., 130. + units(i) * 22. * expand, 130., 20.).opacity(expand);
        let bg = selected(i == 1 && branch >= 0.5);
        let c = if i == 2 { DIM } else { fg(0.8) };
        rail.push_child(
            item.px(M.space_6())
                .gap(M.space_6())
                .radius(M.space_5())
                .fill(bg)
                .children((i < 2).then(|| Icon::GitBranch.glyph(10., DIM)))
                .child(label(9.5, c, title)),
        );
    }
    let colors = [cyan(), indigo(), violet(), orchid(), pink(), green()];
    let swatches = strip(6.).children(colors.into_iter().enumerate().map(|(i, c)| {
        let rim = if i == if recolor > 0.5 { 4 } else { 1 } {
            WHITE
        } else {
            c
        };
        dot(19., c).border(M.space_2(), rim)
    }));
    let menu = card(144., 102. - show * 6., 176., 116.)
        .fill(raised())
        .opacity(show);
    let tabs = |time, a, first, second, cmd, result, log, c| {
        let ready = progress(time, 1.4, 0.2);
        let started = progress(time, 0.8, 0.2);
        let watching = progress(time, 1.8, 0.2);
        let command = mono(9.5, fg(0.9), typed(cmd, time, 0.3, 16.));
        compose!(rect(152., 0., 284., 394.).opacity(a);
            compose!(strip(4.).absolute(8., 5.);
                chip(20., 8., 5., selected(true)).child(label(9.5, fg(0.95), first)),
                label(9.5, DIM, second).ml(M.space_8())),
            compose!(strip(4.).absolute(10., 40.); mono(9.5, cyan(), "❯"), command, cursor(t, 9.5)),
            mono(9.5, green(), result).absolute(10., 57.).opacity(ready),
            mono(9.5, c, log).absolute(152., 40.).opacity(started),
            mono(9.5, DIM, "watching for changes").absolute(152., 57.).opacity(watching))
    };
    compose!(col();
        compose!(window(28., 62., 436., 394.); rail, rule(151., 0., 1., 394.),
            label(9.5, DIM, tr!("All Projects")).absolute(12., 30.),
            compose!(strip(6.).absolute(12., 368.); Icon::Plus.glyph(11., DIM), label(10., DIM, tr!("Add Project"))),
            rule(152., 29., 284., 1.), rule(293., 30., 1., 364.),
            tabs(local, 1.-branch, "claude", "dev", "npm run dev", "ready on :5173", "GET /checkout 200", blue()),
            tabs(local-3.4, branch, "login-form", "tests", "cargo test login", "12 passed", "building feature/login", violet()),
            compose!(menu.padding(M.space_11()).gap(M.space_9()); bold(10.5, "web-app"), swatches,
                label(10., MUTED, tr!("Change Icon…")), label(10., MUTED, tr!("Set Logo…")))),
        caption(476., span(local, 0., 3.4, 0.25), MUTED, tr!("Every project keeps its own tabs and splits.")),
        caption(476., span(local, 3.4, 6.2, 0.25), MUTED, tr!("Give a branch its own worktree.")),
        caption(476., span(local, 6.2, 12., 0.25), MUTED, tr!("Right-click a project to make it yours.")))
}

impl S {
    pub(super) fn extension_art(&self, t: f32) -> El {
        let local = t % 10.5;
        let slide = rise(local, 0.7, 0.55) * (1. - ease(progress(local, 9.7, 0.55)));
        let git = ease(progress(local, 5.2, 0.45));
        let files = 1. - git;
        let lines = [
            ("❯ git status", paper(), 0.2),
            ("modified: checkout.ts", amber(), 0.7),
            ("modified: checkout.test.ts", amber(), 0.9),
            ("❯ npm test", paper(), 1.6),
            ("✓ 128 tests passed", green(), 2.3),
        ];
        let terminal = stack(5.)
            .absolute(12., 41.)
            .children(lines.map(|(s, c, at)| {
                let a = progress(local, at, 0.2);
                mono(10., tint(c, 0.9), s).opacity(a)
            }))
            .child(cursor(t, 10.));
        let x = 436. - 184. * slide;
        let panel = rect(x, 28., 184., 326.).fill(raised()).clip_rounded(0.);
        let mut scene = compose!(rect(0., 0., 436., 354.).clip_rounded(M.space_10());
            rule(0., 28., 436., 1.), terminal,
            compose!(panel; rule(0., 0., 1., 326.), rule(0., 0., 184., 1.),
                file_tree().absolute(11.-184.*git, 11.).opacity(files),
                changes().absolute(11.+184.*files, 11.).opacity(git)));
        let mut frame = col();
        let offers = [
            ("files", Icon::Folder, tr!("Files")),
            ("git", Icon::GitBranch, tr!("Git")),
        ];
        for (i, (name, icon, title)) in offers.into_iter().enumerate() {
            let on = slide > 0.5 && (git >= 0.5) == (i == 1);
            let bg = tint(cyan(), if on { 0.14 } else { 0. });
            let mark = icon.glyph(12., if on { cyan() } else { DIM });
            scene.push_child(
                tile(20., 20., 5., bg)
                    .absolute(376. + 24. * units(i), 4.)
                    .child(mark),
            );
            let done = self.extensions.enabled(name).is_some();
            let installed = self.extensions.extensions.contains_key(name);
            let phase = self.offers.phase(name);
            let (s, c) = match phase {
                _ if done => (tr!("Enabled"), green()),
                Some(Phase::Queued) => (tr!("Waiting…"), MUTED),
                Some(Phase::Installing) if installed => (tr!("Enabling…"), cyan()),
                Some(Phase::Installing) => (tr!("Installing…"), cyan()),
                Some(Phase::Error(_)) if installed => (tr!("Could not enable"), amber()),
                Some(Phase::Error(_)) => (tr!("Not installed"), amber()),
                _ if installed => (tr!("Installed, not enabled"), MUTED),
                _ => (tr!("Not installed yet"), MUTED),
            };
            let rim = if done { tint(green(), 0.45) } else { LINE };
            let mut status = card(28. + 224. * units(i), 437., 212., 64.).border(EDGE, rim);
            if done {
                status.push_child(Icon::CircleCheck.glyph(16., green()).absolute(183., 24.));
            } else if matches!(phase, Some(Phase::Queued | Phase::Installing)) {
                let left = 282. * (t % 1.3) / 1.3 - 70.;
                let bar = tile(70., 2., 0., cyan()).absolute(left, 0.);
                status.push_child(rect(0., 61., 212., 2.).clip_rounded(0.).child(bar));
            }
            frame.push_child(compose!(status;
                tile(32., 32., 8., tint(violet(), 0.16)).absolute(13., 16.).child(icon.glyph(16., violet())),
                compose!(stack(1.).absolute(55., 16.); bold(11.5, title), label(10., c, s))));
        }
        frame.child(window(28., 67., 436., 354.).child(scene))
    }
}
fn file_tree() -> El {
    use Icon::{File, Folder, FolderOpen};
    let entries = [
        (0., FolderOpen, "src"),
        (1., FolderOpen, "checkout"),
        (2., File, "checkout.ts"),
        (2., File, "checkout.test.ts"),
        (1., File, "main.ts"),
        (0., Folder, "docs"),
        (0., Folder, "tests"),
        (0., File, "package.json"),
        (0., File, "README.md"),
    ];
    let mut tree = col().child(bold(10.5, tr!("Files")));
    for (i, (depth, icon, s)) in entries.into_iter().enumerate() {
        let bg = selected(i == 2);
        let item = band(0., 24. + units(i) * 24., 164., 20.)
            .radius(M.space_4())
            .fill(bg);
        let inset = 6. + depth * 11.;
        tree.push_child(compose!(item.pl(inset).gap(M.space_6());
            icon.glyph(11., violet()), label(10., fg(0.88), s)));
    }
    tree
}
fn changes() -> El {
    let rows = [
        ("checkout.ts", "+24", "−8"),
        ("checkout.test.ts", "+61", "−2"),
        ("cart.ts", "+3", "−1"),
    ];
    let field = tile(164., 40., 5., raised()).border(EDGE, LINE);
    let header = compose!(stack(7.); bold(10.5, tr!("Source Control")),
        compose!(strip(5.); Icon::GitBranch.glyph(10., pink()), mono(9.5, MUTED, "feature/login")),
        field.child(label(9.5, DIM, tr!("Commit message")).absolute(8., 8.)),
        tile(164., 22., 5., indigo()).child(label(10., WHITE, tr!("Commit"))),
        label(9.5, DIM, tr!("Changes")).mt(M.space_3()));
    header.children(rows.map(|(s, plus, minus)| {
        compose!(strip(5.).h(M.space_18());
        mono(9.5, amber(), "M"), label(9.5, fg(0.88), s).grow(1.),
        mono(9., green(), plus), mono(9., pink(), minus))
    }))
}
pub(super) fn agents(t: f32) -> El {
    use Icon::{
        Antigravity, Claude, Codex, Copilot, Cursor, Factory, Grok, Kiro, Omp, OpenCode, Pi, Xal,
    };
    let local = t % 13.;
    let tasks = [
        (
            Claude,
            tr!("Fix the checkout test"),
            "Claude Code · web-app",
        ),
        (Codex, tr!("Write the API docs"), "Codex · api-server"),
        (OpenCode, tr!("Refactor login"), "OpenCode · feature/login"),
        (Cursor, tr!("Update dependencies"), "Cursor · mobile"),
    ];
    let waiting = [(3.2..7.6).contains(&local), false, local >= 9.4, false];
    let done = [local >= 10.6, local >= 5.6, local < 1.8, local >= 8.2];
    let count = done.iter().filter(|&&d| !d).count();
    let provider = |icon: Icon, pt| icon.sized(pt, icon.brand(tint(WHITE, 0.9)));
    let mut list = compose!(card(36., 72., 420., 272.);
        bold(12., tr!("Agents")).absolute(14., 12.),
        chip(14., 8., 7., selected(true)).absolute(344., 13.)
            .child(label(10., MUTED, tr!("%lld running", count))));
    let mut marks = Shape::new();
    for (i, (icon, task, project)) in tasks.into_iter().enumerate() {
        let y = 40. + units(i) * 58.;
        let pulse = wave(t, 1.4);
        let (mark, s, c) = if waiting[i] {
            let glow = tint(amber(), 0.05 + pulse * 0.07);
            list.push_child(rect(0., y, 420., 58.).fill(glow));
            (
                dot(9., tint(amber(), 0.55 + pulse * 0.45)),
                tr!("Waiting"),
                amber(),
            )
        } else if done[i] {
            (Icon::Check.glyph(11., green()), tr!("Done"), green())
        } else {
            let angle = t * TAU * 1.1;
            let arc = Path::arc([375.5, 101. + y], 5.5, angle, angle + TAU * 0.72);
            marks = marks.stroke_path(&arc, 1.6, LineCap::Butt, cyan());
            (col(), tr!("Working"), cyan())
        };
        list = compose!(list; rule(0., y, 420., 1.),
            tile(32., 32., 8., tint(WHITE, 0.07)).absolute(14., y+13.).child(provider(icon, 18.)),
            label(11.5, fg(0.96), task).absolute(58., y+14.),
            label(9.5, DIM, project).absolute(58., y+30.),
            band(334., y, 11., 58.).center().child(mark), label(10.5, c, s).absolute(351., y+22.));
    }
    let a = span(local, 3.4, 7.6, 0.4);
    let rim = tint(amber(), 0.4);
    let notice = card(76., 372. - a * 14., 340., 58.)
        .fill(raised())
        .border(EDGE, rim)
        .opacity(a);
    let providers = [
        Claude,
        Codex,
        OpenCode,
        Cursor,
        Copilot,
        Factory,
        Pi,
        Grok,
        Kiro,
        Xal,
        Antigravity,
        Omp,
    ];
    let mut scene = compose!(col(); list, drawing(marks),
        compose!(notice;
            provider(Claude, 22.).absolute(13., 18.),
            bold(11., tr!("Claude Code needs you")).absolute(46., 15.),
            label(9.5, MUTED, tr!("Allow it to run the test suite?")).absolute(46., 30.),
            Icon::Bell.glyph(14., amber()).absolute(313., 22.)));
    for (i, icon) in providers.into_iter().enumerate() {
        let index = units(i);
        let distance = (index + 2. - (t * 2.2) % 16.).abs();
        let show = rise(t, 0.2 + index * 0.05, 0.4) * (1. - distance.min(2.) * 0.25);
        scene.push_child(
            provider(icon, 22.)
                .absolute(37. + 36. * index, 447.)
                .opacity(show),
        );
    }
    scene
}
