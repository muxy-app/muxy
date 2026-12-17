use super::{
    Action, Effect, Effects, El, Icon, Kit, Metrics, Msg, Primary, S, Secondary, State, button,
    col, row, send, steps, text, tr,
};
use muxy_desktop_core::extensions::marketplace::{self, ExtensionDetails};
use steps::{confirmation, note};

#[derive(Default)]
pub(in crate::state) struct Offers {
    list: Vec<Offer>,
    generation: u64,
}

struct Offer {
    name: &'static str,
    selected: bool,
    details: Option<ExtensionDetails>,
    state: Phase,
}

enum Phase {
    Loading,
    Ready,
    Queued,
    Installing,
    Error(String),
}
use Phase::{Error, Installing, Loading, Queued, Ready};

pub(crate) enum Reply {
    Details(u64, usize, Box<Result<ExtensionDetails, String>>),
    Installed(usize, Result<(), String>),
}

impl Offers {
    fn busy(&self) -> bool {
        self.list
            .iter()
            .any(|o| matches!(o.state, Installing | Queued))
    }
    pub(super) fn reset(&mut self) {
        if !self.busy() {
            self.list.clear();
            self.generation += 1;
        }
    }
}

impl S {
    pub(super) fn load_offers(&mut self, out: &mut Effects) {
        let generation = self.offers.generation;
        for (i, name) in ["files", "git"].into_iter().enumerate() {
            if let Some(o) = self.offers.list.get_mut(i) {
                if o.details.is_some() || !matches!(o.state, Error(_)) {
                    continue;
                }
                o.state = Loading;
            } else {
                self.offers.list.push(Offer {
                    name,
                    selected: true,
                    details: None,
                    state: Loading,
                });
            }
            if let Some(e) = self.extensions.extensions.get(name) {
                let o = &mut self.offers.list[i];
                o.details = Some(e.into());
                o.state = Ready;
            } else {
                out.push(Effect::Background(Box::new(move || {
                    Msg::Offer(Reply::Details(
                        generation,
                        i,
                        Box::new(marketplace::detail(name)),
                    ))
                })));
            }
        }
    }
    pub(super) fn install_offers(&mut self, out: &mut Effects) {
        if self.offers.busy() {
            return;
        }
        for o in &mut self.offers.list {
            if o.selected && o.details.is_some() && self.extensions.enabled(o.name).is_none() {
                o.state = Queued;
            }
        }
        self.advance_offer(out);
        out.push(Effect::FocusField("onboarding".into()));
    }
    fn advance_offer(&mut self, out: &mut Effects) {
        let Some((i, o)) = self
            .offers
            .list
            .iter_mut()
            .enumerate()
            .find(|(_, o)| matches!(o.state, Queued))
        else {
            return;
        };
        let Some(details) = o.details.clone() else {
            return;
        };
        o.state = Installing;
        let name = o.name;
        if self.extensions.extensions.contains_key(name) {
            out.push(Msg::Offer(Reply::Installed(i, Ok(()))).dispatch());
        } else {
            let dir = self.extensions.directory();
            out.push(Effect::Background(Box::new(move || {
                let result = marketplace::download(&details, &dir)
                    .and_then(|stage| marketplace::install(&stage, &dir, name));
                Msg::Offer(Reply::Installed(i, result))
            })));
        }
    }
    pub(in crate::state) fn offer_reply(&mut self, reply: Reply, out: &mut Effects) {
        match reply {
            Reply::Details(g, i, result) => {
                if g != self.offers.generation {
                    return;
                }
                let o = &mut self.offers.list[i];
                o.state = match *result {
                    Ok(d) if d.name == o.name => {
                        o.details = Some(d);
                        Ready
                    }
                    Ok(_) => {
                        Error(tr!("The marketplace answered with a different extension.").into())
                    }
                    Err(e) => Error(e),
                };
            }
            Reply::Installed(i, result) => {
                let Some(o) = self
                    .offers
                    .list
                    .get_mut(i)
                    .filter(|o| matches!(o.state, Installing))
                else {
                    return;
                };
                let name = o.name;
                o.state = match result.and_then(|()| {
                    if !self.extensions.extensions.contains_key(name) {
                        self.extensions.reload();
                    }
                    self.extensions.set_enabled(name, true)
                }) {
                    Ok(()) => {
                        self.items = crate::view::rail::items(&self.extensions);
                        Ready
                    }
                    Err(e) => {
                        if self.tour.is_none() {
                            self.problems.set_error(Some(
                                tr!("Could not set up %@: %@", name, e.as_str()).into(),
                            ));
                        }
                        Error(e)
                    }
                };
                self.apply_language();
                self.advance_offer(out);
                if self.tour.is_none()
                    && self
                        .offers
                        .list
                        .iter()
                        .all(|o| !o.selected || matches!(o.state, Ready))
                {
                    self.problems.notice = Some((tr!("Your extensions are ready.").into(), None));
                }
            }
        }
        out.push(Effect::RedrawShared);
    }
    pub(super) fn can_install(&self) -> bool {
        !self.offers.busy()
            && self.offers.list.iter().any(|o| {
                o.selected && o.details.is_some() && self.extensions.enabled(o.name).is_none()
            })
    }
    pub(super) fn install_first(&self) -> bool {
        self.can_install()
            && !self
                .offers
                .list
                .iter()
                .any(|o| matches!(o.state, Error(_)) && o.details.is_some())
    }
    pub(super) fn toggle_offer(&mut self, i: usize) {
        if let Some(o) = self.offers.list.get_mut(i) {
            o.selected = !o.selected;
        }
    }
    pub(super) fn offer_cards(&self, k: &Kit, body: El) -> El {
        let m = k.ext::<Metrics>();
        let caption = |s| note(k, s).font(m.caption().lh(m.space_14()));
        let mut cards = col().gap(m.space_8());
        let mut retry = false;
        let mut actions = row().gap(m.space_8());
        for (i, o) in self.offers.list.iter().enumerate() {
            let (icon, title, summary) = if i == 0 {
                (
                    Icon::Folder,
                    tr!("Files"),
                    tr!("Browse and open your project's files beside your terminals."),
                )
            } else {
                (
                    Icon::GitBranch,
                    tr!("Git"),
                    tr!("Stage, commit, and manage pull requests in a Source Control panel."),
                )
            };
            let control = self.offer_control(k, i, &title);
            let mut card = col()
                .gap(m.space_6())
                .px(m.space_12())
                .py(m.space_12())
                .radius(k.radius.lg)
                .border(m.stroke(), k.c.border_base)
                .fill(k.c.bg_deep)
                .child(
                    row()
                        .gap(m.space_10())
                        .center_y()
                        .child(icon.sized(m.icon_lg(), k.c.text_accent))
                        .child(
                            text(title)
                                .font(Metrics::semibold(m.lead()))
                                .color(k.c.text_base)
                                .grow(1.),
                        )
                        .child(control),
                )
                .child(note(k, summary));
            if let Some(d) = &o.details {
                card.push_child(caption(match &d.permissions {
                    None => tr!("The marketplace did not list this extension's permissions."),
                    Some(p) if p.is_empty() => tr!("No permissions requested."),
                    Some(p) => tr!(
                        "Asks for: %@",
                        p.iter().cloned().collect::<Vec<_>>().join(" · ")
                    ),
                }));
            }
            if let Error(e) = &o.state {
                card.push_child(note(k, e).role("alert").color(k.c.danger.fg));
                retry |= o.details.is_none();
            }
            cards.push_child(card);
        }
        if self
            .offers
            .list
            .iter()
            .any(|o| self.extensions.enabled(o.name).is_none())
        {
            let label = if self.offers.busy() {
                tr!("Installing…")
            } else {
                tr!("Install & Enable")
            };
            actions.push_child(button(
                k,
                "install",
                label,
                Primary,
                Action::Install,
                self.can_install(),
            ));
        }
        if retry {
            actions.push_child(button(
                k,
                "retry",
                tr!("Try Again"),
                Secondary,
                Action::Retry,
                true,
            ));
        }
        body.gap(m.space_16())
            .child(cards)
            .child(caption(tr!(
                "Commands and file or Git changes ask for permission when used."
            )))
            .child(actions)
    }
    fn offer_control(&self, k: &Kit, i: usize, title: &str) -> El {
        let o = &self.offers.list[i];
        if self.extensions.enabled(o.name).is_some() {
            confirmation(k, tr!("Enabled"))
        } else {
            match o.state {
                Loading => note(k, tr!("Loading…")),
                Queued => note(k, tr!("Waiting…")),
                Installing => note(k, tr!("Installing…")),
                _ => muxy_ui_next::checkbox(k, tr!("Install %@", title), o.selected, State::Rest)
                    .key(format!("onboarding-offer-{}", o.name))
                    .on_press(send(Action::Toggle(i))),
            }
        }
    }
}
