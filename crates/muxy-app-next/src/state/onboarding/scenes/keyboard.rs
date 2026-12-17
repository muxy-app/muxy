use super::{
    DIM, EDGE, El, H, Icon, M, MUTED, S, W, WHITE, band, bold, card, chip, col, cursor, cyan, dot,
    ease, fg, green, indigo, label, mono, progress, raised, rect, rise, rule, shadow, span, stack,
    strip, tint, tr, typed, units, violet, window,
};
use muxy_core::shortcuts::ShortcutId::{
    self as Id, ComposerSubmit, SplitDown, SplitRight, ToggleCommandPalette, ToggleComposer,
    ToggleSidebar,
};
use muxy_ui_next::theme::art::{BLACK, selected};

impl S {
    fn key_art(
        &self,
        t: f32,
        top: f32,
        id: Id,
        caption: &str,
        [start, end, press]: [f32; 3],
    ) -> El {
        let show = span(t, start, end, 0.25);
        let caps = self.keys(id);
        if show <= 0. || caps.is_empty() {
            return col();
        }
        let pressed = span(t, press - 0.02, press + 0.46, 0.08);
        let result = progress(t, press + 0.1, 0.25);
        let rim = tint(WHITE, 0.14 + pressed * 0.4);
        let depth = shadow(3. - 3. * pressed, 0., 0., tint(BLACK, 0.7));
        let glow = shadow(0., 18., 0., tint(violet(), pressed * 0.45));
        let cap = |s| {
            let shift = 3. * pressed;
            chip(52., 11.44, 10.4, raised())
                .min_w(M.settings_value())
                .mt(shift)
                .border(EDGE, rim)
                .box_shadow(depth)
                .box_shadow(glow)
                .child(label(21.84, fg(0.82 + pressed * 0.18), s))
        };
        let y = top + 10. * (1. - show);
        compose!(rect(0., y, W, H-y).opacity(show);
            band(0., 0., W, 58.).center().gap(M.space_8()).children(caps.into_iter().map(cap)),
            compose!(band(0., 72., W, 17.).center().gap(M.space_6()).opacity(result);
                dot(6., green()), label(12., fg(0.92), caption)))
    }
    pub(super) fn composer_art(&self, t: f32) -> El {
        let local = t % 12.;
        let show = rise(local, 0.9, 0.35) * (1. - ease(progress(local, 6.65, 0.3)));
        let first = tr!("Fix the failing checkout test.");
        let second = tr!("Keep the API the same and add a regression test.");
        let delivered = progress(local, 6.85, 0.2) * (1. - progress(local, 11.4, 0.45));
        let working = progress(local, 7.5, 0.2);
        let pane = |x, program| {
            let line = |s: &str| mono(9.5, fg(0.9), s);
            compose!(stack(4.).absolute(x, 37.);
                compose!(strip(5.); mono(9.5, cyan(), "❯"), line(program)),
                compose!(stack(4.).opacity(delivered); line(&first), line(&tr!("Keep the API the same and")),
                    line(&tr!("add a regression test.")), mono(9.5, MUTED, tr!("[Image 1]")),
                    mono(9.5, violet(), tr!("✻ Working")).opacity(working)))
        };
        let mut tick = rect(12., 141., 13., 13.)
            .radius(M.space_3())
            .border(EDGE, DIM)
            .center();
        let all = local >= 5.;
        if all {
            tick = tick
                .fill(indigo())
                .border(EDGE, indigo())
                .child(Icon::Check.glyph(10., WHITE));
        }
        let card = card(24., 214. - 24. * show, 388., 168.)
            .fill(raised())
            .opacity(show);
        let attached = rise(local, 4.3, 0.25);
        let writing = (1.3..4.3).contains(&local);
        let line = |s: &str, at| mono(10.5, fg(0.94), typed(s, local, at, 30.));
        let composer = compose!(card;
            bold(10.5, tr!("Composer")).absolute(13., 8.), rule(0., 30., 388., 1.),
            line(&first, 1.3).absolute(13., 43.),
            compose!(strip(3.).absolute(13., 63.); line(&second, 2.5))
                .children(writing.then(|| cursor(t, 10.5))),
            compose!(strip(5.).absolute(13., 83.).opacity(attached);
                Icon::File.glyph(11., violet()), mono(10., violet(), tr!("[Image 1]"))),
            rule(0., 131., 388., 1.), tick,
            label(10., if all { fg(0.92) } else { MUTED }, tr!("Send to all splits")).absolute(32., 142.),
            chip(22., 12., 5., indigo()).absolute(326., 138.).child(label(10., WHITE, tr!("Send"))));
        compose!(col();
            compose!(window(28., 44., 436., 372.);
                chip(18., 8., 5., selected(true)).absolute(46., 4.).child(label(9.5, fg(0.92), "web-app")),
                rule(0., 26., 436., 1.), rule(218., 26., 1., 346.), pane(10., "claude"), pane(229., "codex"), composer),
            self.key_art(local, 432., ToggleComposer, &tr!("Open the composer"), [0.2, 3.4, 0.8]),
            self.key_art(local, 432., ComposerSubmit, &tr!("Send it"), [5.7, 8.6, 6.5]))
    }
    pub(super) fn shortcuts_art(&self, t: f32) -> El {
        let local = t % 12.;
        let done = 1. - progress(local, 11.3, 0.6);
        let arrive = |at: f32| ease(progress(local, at + 0.08, 0.32)) * done;
        let left = 96. * (1. - arrive(9.));
        let right = (424. - left) * 0.5 * arrive(0.9);
        let lower = 137. * arrive(3.6);
        let split = 424. - right;
        let pane = |x, y, w, h, cmd, focus: bool| {
            let prompt = mono(9.5, tint(cyan(), 0.92), cmd);
            let line = strip(4.)
                .absolute(10., 10.)
                .child(prompt)
                .children(focus.then(|| cursor(t, 9.5)));
            compose!(rect(x, y, w, h).clip_rounded(0.);
                rule(0., 0., w, 1.), rule(0., 0., 1., h), line)
        };
        let mut frame = compose!(window(34., 76., 424., 300.);
            rule(left, 26., 424.-left, 1.), pane(left, 27., split-left, 274., "❯ nvim", true));
        if right > 1. {
            frame.push_child(pane(
                split,
                27.,
                right,
                274. - lower,
                "❯ npm run dev",
                false,
            ));
            if lower > 1. {
                frame.push_child(pane(split, 301. - lower, right, lower, "❯ claude", false));
            }
        }
        if left > 0. {
            let bg = tint(raised(), 0.7);
            let mut rail = rect(0., 0., left, 300.).fill(bg).clip_corners([
                M.space_10(),
                0.,
                0.,
                M.space_10(),
            ]);
            let names = [tr!("Home"), "web-app".into(), "api".into(), "docs".into()];
            for (i, name) in names.into_iter().enumerate() {
                let bg = selected(i == 1);
                let item = band(6., 30. + 23. * units(i), 84., 20.)
                    .fill(bg)
                    .radius(M.space_4());
                rail.push_child(item.child(label(9.5, fg(0.82), name).ml(M.space_6())));
            }
            frame.push_child(rail.child(rule(left - 1., 0., 1., 300.)));
        }
        let show = span(local, 6.38, 8.6, 0.2);
        let mut palette = compose!(card(88., 22.+show*8., 248., 150.).opacity(show).fill(raised());
            label(10., DIM, tr!("Search commands…")).absolute(11., 10.), rule(0., 32., 248., 1.));
        let rows = [
            tr!("New Tab"),
            tr!("Split Right"),
            tr!("Toggle Composer"),
            tr!("Settings…"),
        ];
        for (i, name) in rows.into_iter().enumerate() {
            let bg = tint(violet(), if i == 0 { 0.18 } else { 0. });
            let item = band(1., 33. + 28. * units(i), 246., 28.).fill(bg);
            palette.push_child(item.child(label(10., fg(0.92), name).ml(M.space_10())));
        }
        let keys = [
            (SplitRight, tr!("Split right")),
            (SplitDown, tr!("Split down")),
            (ToggleCommandPalette, tr!("Command palette")),
            (ToggleSidebar, tr!("Show or hide the sidebar")),
        ];
        let mut scene = col().child(frame.child(palette));
        for (i, (id, name)) in keys.into_iter().enumerate() {
            let at = 0.3 + 2.7 * units(i);
            scene.push_child(self.key_art(local, 402., id, &name, [at, at + 2.7, at + 0.6]));
        }
        scene
    }
}
