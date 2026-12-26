use muxy_app_core::{ProjectId, TabId};

const LIMIT: usize = 100;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Location {
    pub(crate) project: ProjectId,
    pub(crate) tab: Option<TabId>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Step {
    Page,
    Location(usize, Location),
}

#[derive(Default)]
pub(crate) struct Navigation {
    entries: Vec<Location>,
    cursor: usize,
    held: bool,
}

impl Navigation {
    pub(crate) fn record(&mut self, location: Location) {
        if self.held || self.entries.get(self.cursor) == Some(&location) {
            return;
        }
        self.entries.truncate(self.cursor.saturating_add(1));
        self.entries.push(location);
        if self.entries.len() > LIMIT {
            self.entries.remove(0);
        }
        self.cursor = self.entries.len() - 1;
    }

    pub(crate) fn recent(&self) -> impl Iterator<Item = Location> + '_ {
        let end = self.cursor.saturating_add(1).min(self.entries.len());
        self.entries[..end].iter().rev().copied()
    }

    pub(crate) fn hold(&mut self) -> bool {
        std::mem::replace(&mut self.held, true)
    }

    pub(crate) fn release(&mut self, held: bool) {
        self.held = held;
    }

    pub(crate) fn step(
        &self,
        forward: bool,
        page: bool,
        current: Option<Location>,
        resolve: impl Fn(Location) -> Option<Location>,
    ) -> Option<Step> {
        if page {
            return Some(Step::Page);
        }
        let reachable = |index: usize| {
            let location = self.entries[index];
            resolve(location)
                .filter(|resolved| Some(*resolved) != current)
                .map(|_| Step::Location(index, location))
        };
        if forward {
            (self.cursor + 1..self.entries.len()).find_map(reachable)
        } else {
            (0..self.cursor.min(self.entries.len()))
                .rev()
                .find_map(reachable)
        }
    }

    pub(crate) fn arrive(&mut self, index: usize, location: Location) {
        if let Some(entry) = self.entries.get_mut(index) {
            *entry = location;
            self.cursor = index;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(project: ProjectId, tab: Option<TabId>) -> Location {
        Location { project, tab }
    }

    fn back(navigation: &Navigation, current: Location) -> Option<Step> {
        navigation.step(false, false, Some(current), Some)
    }

    #[test]
    fn projects_without_tabs_are_steps_of_their_own() {
        let (a, b, c) = (ProjectId::new(), ProjectId::new(), ProjectId::new());
        let tab = TabId::new();
        let mut navigation = Navigation::default();
        for location in [at(a, None), at(b, None), at(c, Some(tab))] {
            navigation.record(location);
        }
        assert_eq!(
            back(&navigation, at(c, Some(tab))),
            Some(Step::Location(1, at(b, None)))
        );
        navigation.arrive(1, at(b, None));
        assert_eq!(
            back(&navigation, at(b, None)),
            Some(Step::Location(0, at(a, None)))
        );
        assert_eq!(
            navigation.step(true, false, Some(at(b, None)), Some),
            Some(Step::Location(2, at(c, Some(tab))))
        );
    }

    #[test]
    fn steps_skip_gone_places_and_places_that_look_the_same() {
        let (a, b, gone) = (ProjectId::new(), ProjectId::new(), ProjectId::new());
        let tab = TabId::new();
        let mut navigation = Navigation::default();
        for location in [at(a, None), at(gone, None), at(b, None), at(b, Some(tab))] {
            navigation.record(location);
        }
        let resolve = |location: Location| match location {
            Location { project, .. } if project == gone => None,
            Location { project, tab: None } if project == b => Some(at(b, Some(tab))),
            location => Some(location),
        };
        assert_eq!(
            navigation.step(false, false, Some(at(b, Some(tab))), resolve),
            Some(Step::Location(0, at(a, None)))
        );
    }

    #[test]
    fn the_page_history_goes_first() {
        let (a, b) = (ProjectId::new(), ProjectId::new());
        let mut navigation = Navigation::default();
        navigation.record(at(a, None));
        navigation.record(at(b, None));
        assert_eq!(
            navigation.step(false, true, Some(at(b, None)), Some),
            Some(Step::Page)
        );
        assert_eq!(navigation.step(true, true, None, Some), Some(Step::Page));
        assert_eq!(navigation.step(true, false, Some(at(b, None)), Some), None);
    }

    #[test]
    fn a_new_place_after_going_back_drops_the_forward_history() {
        let (a, b, c) = (ProjectId::new(), ProjectId::new(), ProjectId::new());
        let mut navigation = Navigation::default();
        navigation.record(at(a, None));
        navigation.record(at(b, None));
        navigation.arrive(0, at(a, None));
        navigation.record(at(c, None));
        assert_eq!(navigation.step(true, false, Some(at(c, None)), Some), None);
        assert_eq!(
            back(&navigation, at(c, None)),
            Some(Step::Location(0, at(a, None)))
        );
    }

    #[test]
    fn nothing_is_recorded_while_held() {
        let (a, b, c) = (ProjectId::new(), ProjectId::new(), ProjectId::new());
        let mut navigation = Navigation::default();
        navigation.record(at(a, None));
        let held = navigation.hold();
        navigation.record(at(b, None));
        navigation.release(held);
        navigation.record(at(c, None));
        assert_eq!(
            back(&navigation, at(c, None)),
            Some(Step::Location(0, at(a, None)))
        );
    }
}
