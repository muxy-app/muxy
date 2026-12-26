use std::path::Path;
use std::sync::Arc;

use muxy_app_core::qr::QrCode;
use muxy_app_core::{ProjectId, ServerId};
use muxy_protocol::{DeviceId, ListenerStatus, RemoteAccessSettings};
use muxy_ui::runtime::{self, AppContext as _, Context, Entity};
use muxy_ui::task::then;

use super::AppModel;
use super::extensions::ActiveInstall;
use crate::boot::Work;
use crate::extensions::io;
use crate::extensions::marketplace::{self, ExtensionDetails};
use crate::l10n::tr;
use crate::views::onboarding::art::ArtView;
use crate::views::overlays::Overlay;

pub(crate) const APP_STORE_URL: &str = "https://apps.apple.com/app/muxy/id6762464046";
pub(crate) const PLAY_STORE_URL: &str =
    "https://play.google.com/store/apps/details?id=com.muxy.app";

const OFFERED: [&str; 2] = ["files", "git"];

type Fetch = fn(&str) -> Result<ExtensionDetails, String>;
type Download = fn(&ExtensionDetails, &Path) -> Result<tempfile::TempDir, String>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Step {
    Welcome,
    Server,
    Projects,
    Extensions,
    Agents,
    Composer,
    Remote,
    Mobile,
    Shortcuts,
}

impl Step {
    pub(crate) const ALL: [Self; 9] = [
        Self::Welcome,
        Self::Server,
        Self::Projects,
        Self::Extensions,
        Self::Agents,
        Self::Composer,
        Self::Remote,
        Self::Mobile,
        Self::Shortcuts,
    ];

    pub(crate) fn index(self) -> usize {
        self as usize
    }

    pub(crate) fn next(self) -> Option<Self> {
        Self::ALL.get(self.index() + 1).copied()
    }

    pub(crate) fn previous(self) -> Option<Self> {
        Self::ALL.get(self.index().checked_sub(1)?).copied()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum OfferState {
    Loading,
    Unavailable(String),
    Ready,
    Queued,
    Installing,
    Enabling,
    Done,
    Failed(String),
}

impl OfferState {
    fn can_start(&self) -> bool {
        matches!(self, Self::Ready | Self::Done | Self::Failed(_))
    }
}

pub(crate) struct Offer {
    pub(crate) name: &'static str,
    pub(crate) selected: bool,
    pub(crate) details: Option<ExtensionDetails>,
    pub(crate) state: OfferState,
    pub(crate) wanted: bool,
    pub(crate) reported: bool,
    pub(crate) lookup: u64,
}

#[derive(Default)]
pub(crate) struct PairAttempt {
    pub(crate) wanted: bool,
    turned_on: bool,
    known: Option<Vec<DeviceId>>,
    pub(crate) paired: Option<String>,
}

pub(crate) struct Tour {
    pub(crate) step: Step,
    pub(crate) art: Entity<ArtView>,
    pub(crate) pair: PairAttempt,
    known_projects: Option<Vec<ProjectId>>,
    known_servers: Option<Vec<ServerId>>,
    pub(crate) store_codes: [Option<Arc<QrCode>>; 2],
    pub(crate) added_project: Option<String>,
    pub(crate) added_server: Option<String>,
}

pub(crate) struct Onboarding {
    pub(crate) tour: Option<Tour>,
    pub(crate) offers: Vec<Offer>,
    pub(super) fetch: Fetch,
    pub(super) download: Download,
    lookups: u64,
}

impl Default for Onboarding {
    fn default() -> Self {
        Self {
            tour: None,
            offers: Vec::new(),
            fetch: marketplace::detail,
            download: marketplace::download,
            lookups: 0,
        }
    }
}

impl Onboarding {
    pub(crate) fn installing(&self) -> bool {
        self.offers.iter().any(|offer| {
            matches!(
                offer.state,
                OfferState::Queued | OfferState::Installing | OfferState::Enabling
            )
        })
    }

    fn pending(&self) -> bool {
        self.installing() || self.offers.iter().any(|offer| offer.wanted)
    }
}

impl AppModel {
    pub(crate) fn open_onboarding(&mut self, cx: &mut Context<Self>) {
        if self.onboarding.tour.is_none() {
            if !self.onboarding.pending() {
                self.onboarding.offers.clear();
            }
            let model = cx.weak_entity();
            let art = cx.new(|cx| ArtView::new(model, cx));
            self.onboarding.tour = Some(Tour {
                step: Step::Welcome,
                art,
                pair: PairAttempt::default(),
                known_projects: None,
                known_servers: None,
                store_codes: [APP_STORE_URL, PLAY_STORE_URL]
                    .map(|url| QrCode::encode(url).map(Arc::new)),
                added_project: None,
                added_server: None,
            });
        }
        self.open_overlay(Overlay::Onboarding, cx);
        self.focus_owner.request(&self.overlay_focus);
        cx.notify();
    }

    fn project_ids(&self) -> Vec<ProjectId> {
        self.state
            .projects()
            .iter()
            .map(|project| project.id)
            .collect()
    }

    fn server_ids(&self) -> Vec<ServerId> {
        self.settings.servers.iter().map(|entry| entry.id).collect()
    }

    pub(crate) fn step_onboarding(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(tour) = &self.onboarding.tour else {
            return;
        };
        let target = if forward {
            tour.step.next()
        } else {
            tour.step.previous()
        };
        match target {
            Some(step) => self.show_onboarding_step(step, cx),
            None if forward => self.finish_onboarding(cx),
            None => {}
        }
    }

    pub(crate) fn continue_onboarding(&mut self, cx: &mut Context<Self>) {
        let on_extensions = self
            .onboarding
            .tour
            .as_ref()
            .is_some_and(|tour| tour.step == Step::Extensions);
        if on_extensions {
            let registry = &self.extensions.registry;
            for offer in &mut self.onboarding.offers {
                if continue_wants(offer, registry) {
                    offer.wanted = true;
                }
            }
            self.start_wanted_offers(cx);
        }
        self.step_onboarding(true, cx);
    }

    pub(crate) fn show_onboarding_step(&mut self, step: Step, cx: &mut Context<Self>) {
        let Some(tour) = &mut self.onboarding.tour else {
            return;
        };
        if tour.step == step {
            return;
        }
        let left_pairing = (tour.step == Step::Mobile).then(|| std::mem::take(&mut tour.pair));
        tour.step = step;
        let art = tour.art.clone();
        if let Some(attempt) = left_pairing {
            self.leave_onboarding_pairing(attempt.turned_on, cx);
        }
        match step {
            Step::Extensions => self.load_offers(cx),
            Step::Mobile => self.read_remote_access(cx),
            _ => {}
        }
        art.update(cx, |art, cx| art.show(step, cx));
        self.focus_owner.request(&self.overlay_focus);
        cx.notify();
    }

    pub(crate) fn finish_onboarding(&mut self, cx: &mut Context<Self>) {
        let tour = self.onboarding.tour.take();
        if matches!(self.overlay, Some(Overlay::Onboarding)) {
            self.close_overlay(cx);
        }
        if let Some(tour) = tour {
            self.leave_onboarding_pairing(tour.pair.turned_on, cx);
            self.report_offer_failures(cx);
        }
        if !self.appearance.onboarding_completed {
            self.appearance.onboarding_completed = true;
            self.save_appearance(cx);
        }
        cx.notify();
    }

    pub(crate) fn add_project_from_onboarding(
        &mut self,
        window: &mut runtime::Window,
        cx: &mut Context<Self>,
    ) {
        let known = self.project_ids();
        if let Some(tour) = &mut self.onboarding.tour {
            tour.known_projects = Some(known);
        }
        self.open_project_picker_on(ServerId::local(), window, cx);
    }

    pub(crate) fn add_server_from_onboarding(&mut self, cx: &mut Context<Self>) {
        let known = self.server_ids();
        if let Some(tour) = &mut self.onboarding.tour {
            tour.known_servers = Some(known);
        }
        self.open_server_form(None, cx);
    }

    pub(crate) fn sync_onboarding(&mut self, cx: &mut Context<Self>) {
        self.note_onboarding_additions();
        if self.overlay.is_some() || self.onboarding.tour.is_none() {
            return;
        }
        self.overlay = Some(Overlay::Onboarding);
        self.focus_owner.request(&self.overlay_focus);
        if self.onboarding_pairing_shown() {
            self.read_remote_access(cx);
        }
        cx.notify();
    }

    fn note_onboarding_additions(&mut self) {
        let Some(tour) = &mut self.onboarding.tour else {
            return;
        };
        if let Some(known) = &tour.known_projects
            && let Some(project) = self
                .state
                .projects()
                .iter()
                .rfind(|project| !known.contains(&project.id))
        {
            tour.added_project = Some(project.name.clone());
            tour.known_projects = None;
        }
        if let Some(known) = &tour.known_servers
            && let Some(entry) = self
                .settings
                .servers
                .iter()
                .rfind(|entry| !known.contains(&entry.id))
        {
            tour.added_server = Some(entry.name.clone());
            tour.known_servers = None;
        }
    }

    pub(super) fn onboarding_pairing_shown(&self) -> bool {
        matches!(self.overlay, Some(Overlay::Onboarding))
            && self
                .onboarding
                .tour
                .as_ref()
                .is_some_and(|tour| tour.step == Step::Mobile)
    }

    pub(crate) fn onboarding_hidden(&mut self, cx: &mut Context<Self>) {
        if !self.onboarding_pairing_shown() {
            self.withdraw_pairing(cx);
        }
    }

    pub(crate) fn hold_onboarding_focus(
        &self,
        window: &mut runtime::Window,
        cx: &mut runtime::App,
    ) {
        if matches!(self.overlay, Some(Overlay::Onboarding))
            && !self.dialogs.is_open()
            && !self.overlay_focus.contains_focused(window, cx)
        {
            self.overlay_focus.focus(window, cx);
        }
    }

    fn load_offers(&mut self, cx: &mut Context<Self>) {
        if self.onboarding.offers.is_empty() {
            self.onboarding.offers = OFFERED
                .into_iter()
                .map(|name| Offer {
                    name,
                    selected: true,
                    details: None,
                    state: OfferState::Unavailable(String::new()),
                    wanted: false,
                    reported: false,
                    lookup: 0,
                })
                .collect();
        }
        let fetch = self.onboarding.fetch;
        let registry = &self.extensions.registry;
        for offer in &mut self.onboarding.offers {
            if !matches!(offer.state, OfferState::Unavailable(_)) {
                continue;
            }
            if let Some(extension) = registry.extensions.get(offer.name) {
                offer.details = Some(ExtensionDetails::from(extension));
                offer.state = OfferState::Ready;
                continue;
            }
            offer.state = OfferState::Loading;
            self.onboarding.lookups += 1;
            offer.lookup = self.onboarding.lookups;
            fetch_offer(fetch, offer.name, offer.lookup, cx);
        }
        cx.notify();
    }

    fn receive_offer(
        &mut self,
        name: &str,
        lookup: u64,
        result: Result<ExtensionDetails, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(offer) = self
            .offer_mut(name)
            .filter(|offer| offer.state == OfferState::Loading && offer.lookup == lookup)
        else {
            return;
        };
        let error = match result {
            Ok(details) if details.name == name => {
                offer.details = Some(details);
                offer.state = OfferState::Ready;
                None
            }
            Ok(_) => Some(tr!("The marketplace answered with a different extension.").to_string()),
            Err(error) => Some(error),
        };
        match error {
            Some(error) if std::mem::take(&mut offer.wanted) => {
                self.settle_offer(name, Err(error), cx);
            }
            Some(error) => offer.state = OfferState::Unavailable(error),
            None => self.start_wanted_offers(cx),
        }
        cx.notify();
    }

    fn offer_mut(&mut self, name: &str) -> Option<&mut Offer> {
        self.onboarding
            .offers
            .iter_mut()
            .find(|offer| offer.name == name)
    }

    pub(crate) fn retry_offers(&mut self, cx: &mut Context<Self>) {
        self.load_offers(cx);
    }

    pub(crate) fn toggle_offer(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(offer) = self.offer_mut(name) {
            offer.selected = !offer.selected;
            cx.notify();
        }
    }

    pub(crate) fn offers_to_install(&self) -> usize {
        if !self.extensions_loaded() || self.onboarding.installing() {
            return 0;
        }
        self.onboarding
            .offers
            .iter()
            .filter(|offer| {
                offer.selected
                    && offer.state.can_start()
                    && self.extensions.registry.enabled(offer.name).is_none()
            })
            .count()
    }

    pub(crate) fn continue_installs_offers(&self) -> bool {
        self.onboarding
            .offers
            .iter()
            .any(|offer| continue_wants(offer, &self.extensions.registry))
    }

    pub(super) fn start_wanted_offers(&mut self, cx: &mut Context<Self>) {
        if !self.extensions_loaded() {
            return;
        }
        self.mark_enabled_offers_done();
        let registry = &self.extensions.registry;
        let mut queued = false;
        for offer in &mut self.onboarding.offers {
            if !offer.wanted {
                continue;
            }
            if registry.enabled(offer.name).is_some() {
                offer.wanted = false;
            } else if matches!(offer.state, OfferState::Ready | OfferState::Done) {
                offer.wanted = false;
                offer.reported = false;
                offer.state = OfferState::Queued;
                queued = true;
            }
        }
        if queued {
            self.advance_offers(cx);
        } else {
            self.report_offer_failures(cx);
        }
        cx.notify();
    }

    pub(crate) fn install_offers(&mut self, cx: &mut Context<Self>) {
        if self.offers_to_install() == 0 {
            return;
        }
        let fetch = self.onboarding.fetch;
        let registry = &self.extensions.registry;
        for offer in &mut self.onboarding.offers {
            if offer.selected && offer.state.can_start() && registry.enabled(offer.name).is_none() {
                offer.reported = false;
                if offer.details.is_some() {
                    offer.state = OfferState::Queued;
                } else {
                    offer.wanted = true;
                    offer.state = OfferState::Loading;
                    self.onboarding.lookups += 1;
                    offer.lookup = self.onboarding.lookups;
                    fetch_offer(fetch, offer.name, offer.lookup, cx);
                }
            }
        }
        self.advance_offers(cx);
        self.focus_owner.request(&self.overlay_focus);
        cx.notify();
    }

    fn advance_offers(&mut self, cx: &mut Context<Self>) {
        loop {
            if self.extensions.installs.active.is_some()
                || self.onboarding.offers.iter().any(|offer| {
                    matches!(offer.state, OfferState::Installing | OfferState::Enabling)
                })
            {
                return;
            }
            let Some(offer) = self
                .onboarding
                .offers
                .iter()
                .find(|offer| offer.state == OfferState::Queued)
            else {
                return;
            };
            let name = offer.name;
            let details = offer.details.clone();
            let registry = &self.extensions.registry;
            let enabled = registry.enabled(name).is_some();
            let installed = registry.extensions.contains_key(name);
            if enabled {
                self.settle_offer(name, Ok(()), cx);
            } else if installed {
                self.enable_offer(name, cx);
                return;
            } else if let Some(details) = details {
                if let Some(offer) = self.offer_mut(name) {
                    offer.state = OfferState::Installing;
                }
                let download = self.onboarding.download;
                if self.install_marketplace_extension_with(details, download, cx) {
                    return;
                }
                let error = tr!("The extension could not be installed.").to_string();
                self.settle_offer(name, Err(error), cx);
            } else {
                let error = tr!("The extension could not be found.").to_string();
                self.settle_offer(name, Err(error), cx);
            }
        }
    }

    pub(super) fn onboarding_install_finished(&mut self, cx: &mut Context<Self>) {
        let installing = self
            .onboarding
            .offers
            .iter()
            .find(|offer| offer.state == OfferState::Installing)
            .map(|offer| offer.name);
        let Some(name) = installing else {
            if self.onboarding.installing() {
                self.surface_finished_job(cx);
            }
            self.advance_offers(cx);
            return;
        };
        let finished = self.extensions.installs.finished.as_ref();
        let ours = finished.is_some_and(|finished| {
            matches!(&finished.job, ActiveInstall::Install { name: job } | ActiveInstall::Update { name: job } if job == name)
        });
        if !ours {
            return;
        }
        let error = self
            .extensions
            .installs
            .finished
            .take()
            .and_then(|finished| finished.error);
        match error {
            Some(error) => {
                self.settle_offer(name, Err(error), cx);
                self.advance_offers(cx);
            }
            None => self.enable_offer(name, cx),
        }
    }

    fn surface_finished_job(&mut self, cx: &mut Context<Self>) {
        let Some(finished) = self.extensions.installs.finished.take() else {
            return;
        };
        if let Some(error) = finished.error {
            self.fail(error, cx);
        } else if let Some(status) = finished.status {
            self.show_notice(status, cx);
        }
    }

    fn enable_offer(&mut self, name: &'static str, cx: &mut Context<Self>) {
        if let Some(offer) = self.offer_mut(name) {
            offer.state = OfferState::Enabling;
        }
        let task = self.set_extension_enabled(name, true, cx);
        then(cx, task, move |model, result, cx| {
            model.settle_offer(name, result, cx);
            model.advance_offers(cx);
        })
        .detach();
    }

    fn settle_offer(&mut self, name: &str, result: Result<(), String>, cx: &mut Context<Self>) {
        let succeeded = result.is_ok();
        if let Some(offer) = self.offer_mut(name) {
            offer.state = match result {
                Ok(()) => OfferState::Done,
                Err(error) => OfferState::Failed(error),
            };
        }
        if !self.report_offer_failures(cx)
            && succeeded
            && self.onboarding.tour.is_none()
            && !self.onboarding.pending()
            && !self
                .onboarding
                .offers
                .iter()
                .any(|offer| matches!(offer.state, OfferState::Failed(_)))
        {
            self.show_notice(tr!("Your extensions are ready.").to_string(), cx);
        }
        cx.notify();
    }

    fn mark_enabled_offers_done(&mut self) {
        let registry = &self.extensions.registry;
        for offer in &mut self.onboarding.offers {
            if matches!(offer.state, OfferState::Failed(_))
                && registry.enabled(offer.name).is_some()
            {
                offer.state = OfferState::Done;
            }
        }
    }

    fn report_offer_failures(&mut self, cx: &mut Context<Self>) -> bool {
        self.mark_enabled_offers_done();
        if self.onboarding.tour.is_some() || self.onboarding.pending() {
            return false;
        }
        let failures = self
            .onboarding
            .offers
            .iter_mut()
            .filter(|offer| offer.selected && !offer.reported)
            .filter_map(|offer| match &offer.state {
                OfferState::Failed(error) => {
                    offer.reported = true;
                    Some(tr!("Could not set up %@: %@", offer.name, error).to_string())
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        if failures.is_empty() {
            return false;
        }
        self.fail(failures.join("\n"), cx);
        true
    }

    pub(crate) fn pair_phone_in_onboarding(&mut self, cx: &mut Context<Self>) {
        if !self.onboarding_pairing_shown() {
            return;
        }
        if let Some(tour) = &mut self.onboarding.tour {
            tour.pair.wanted = true;
            tour.pair.paired = None;
            tour.pair.known = None;
        }
        self.client_access.error = None;
        if self.client_access.state.is_none() {
            self.read_remote_access(cx);
        }
        self.continue_onboarding_pairing(cx);
        cx.notify();
    }

    pub(crate) fn cancel_onboarding_pairing(&mut self, cx: &mut Context<Self>) {
        if let Some(tour) = &mut self.onboarding.tour {
            tour.pair.wanted = false;
        }
        self.cancel_pairing(cx);
        self.focus_owner.request(&self.overlay_focus);
    }

    pub(super) fn restore_client_access_before_quit(&mut self, cx: &mut Context<Self>) {
        let turned_on = self
            .onboarding
            .tour
            .as_ref()
            .is_some_and(|tour| tour.pair.turned_on);
        if !(turned_on || self.client_access.restore_off) || !self.client_access_available() {
            return;
        }
        let Some(settings) = self
            .client_access
            .state
            .as_ref()
            .map(|state| state.settings)
        else {
            return;
        };
        self.send(
            ServerId::local(),
            Work::WriteRemoteAccess(RemoteAccessSettings {
                enabled: false,
                ..settings
            }),
            cx,
        );
    }

    pub(super) fn continue_onboarding_pairing(&mut self, cx: &mut Context<Self>) {
        if !self.onboarding_pairing_shown() {
            return;
        }
        let Some(tour) = &mut self.onboarding.tour else {
            return;
        };
        let Some(state) = &self.client_access.state else {
            return;
        };
        if tour.pair.wanted && tour.pair.known.is_none() {
            tour.pair.known = Some(state.devices.iter().map(|device| device.id).collect());
        }
        if let Some(known) = &tour.pair.known
            && let Some(device) = state
                .devices
                .iter()
                .find(|device| !known.contains(&device.id))
        {
            tour.pair.paired = Some(device.name.clone());
            tour.pair.known = None;
            tour.pair.wanted = false;
            tour.pair.turned_on = false;
        }
        if tour.pair.wanted && self.client_access.error.is_some() {
            tour.pair.wanted = false;
            return;
        }
        if !tour.pair.wanted || self.client_access.busy {
            return;
        }
        if self.client_access.pairing.is_some() {
            tour.pair.wanted = false;
            return;
        }
        if !state.settings.enabled {
            tour.pair.turned_on = true;
            self.set_client_access(true, cx);
            if !self.client_access.busy
                && let Some(tour) = &mut self.onboarding.tour
            {
                tour.pair.wanted = false;
            }
            return;
        }
        match &state.status {
            ListenerStatus::Listening => {
                tour.pair.wanted = false;
                self.show_pairing_code(cx);
            }
            ListenerStatus::Failed(message) => {
                tour.pair.wanted = false;
                self.client_access.error = Some(tr!("Not listening: %@", message).to_string());
            }
            _ => {}
        }
    }

    fn leave_onboarding_pairing(&mut self, turned_on: bool, cx: &mut Context<Self>) {
        self.withdraw_pairing(cx);
        if turned_on {
            self.client_access.restore_off = true;
            self.settle_restored_access(cx);
        }
    }
}

fn continue_wants(offer: &Offer, registry: &muxy_app_core::extensions::Registry) -> bool {
    offer.selected
        && registry.enabled(offer.name).is_none()
        && matches!(
            offer.state,
            OfferState::Loading | OfferState::Ready | OfferState::Done
        )
}

fn fetch_offer(fetch: Fetch, name: &'static str, lookup: u64, cx: &mut Context<AppModel>) {
    then(
        cx,
        async move { io::network(move || fetch(name)).await },
        move |model, result, cx| model.receive_offer(name, lookup, result, cx),
    )
    .detach();
}
