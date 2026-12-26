use super::{Cover, NativeSurface};
use crate::activity::Spinners;
use gpui::{AnyElement, Bounds, CursorStyle, EntityId, IntoElement, Pixels, Styled, canvas};
use std::cell::RefCell;
use std::rc::Rc;

type Occlusion = (Option<EntityId>, Cover);
type Grip = (Option<EntityId>, Bounds<Pixels>, CursorStyle);

pub type Covers = Rc<RefCell<Vec<Occlusion>>>;
pub type Grips = Rc<RefCell<Vec<Grip>>>;

#[derive(Debug)]
pub struct SurfaceRegions {
    covers: Covers,
    grips: Grips,
    active: Vec<(EntityId, NativeSurface, bool)>,
    detached: Vec<NativeSurface>,
}

impl SurfaceRegions {
    pub fn new(covers: &Covers, grips: &Grips) -> Self {
        Self {
            covers: covers.clone(),
            grips: grips.clone(),
            active: Vec::new(),
            detached: Vec::new(),
        }
    }

    pub fn include(&mut self, id: EntityId, surface: NativeSurface, shared_grips: bool) {
        self.active.push((id, surface, shared_grips));
    }

    pub fn clear(&mut self, surface: NativeSurface) {
        self.detached.push(surface);
    }

    pub fn present<const HEADLESS: bool>(self, spinners: &Spinners<HEADLESS>) -> AnyElement {
        let spinners = spinners.clone();
        let covers = self.covers.clone();
        canvas(
            move |_, window, _| {
                for surface in self.detached {
                    surface.0.update_regions(&[], &[], window);
                }
                for (id, surface, shared_grips) in self.active {
                    let covers = occlusions_for(id, &self.covers.borrow());
                    let grips = grips_for(id, shared_grips, &self.grips.borrow());
                    surface.0.update_regions(&covers, &grips, window);
                }
            },
            move |_, (), _, _| spinners.present(&covers.borrow()),
        )
        .absolute()
        .size_full()
        .into_any_element()
    }
}

fn grips_for(id: EntityId, shared: bool, grips: &[Grip]) -> Vec<(Bounds<Pixels>, CursorStyle)> {
    grips
        .iter()
        .filter(|(owner, _, _)| *owner == Some(id) || (shared && owner.is_none()))
        .map(|(_, bounds, cursor)| (*bounds, *cursor))
        .collect()
}

fn occlusions_for(id: EntityId, occlusions: &[Occlusion]) -> Vec<Cover> {
    let start = occlusions
        .iter()
        .position(|(owner, _)| *owner == Some(id))
        .map_or(0, |index| index + 1);
    occlusions[start..]
        .iter()
        .filter(|(_, cover)| !cover.bounds.is_empty())
        .map(|(_, cover)| cover.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webview::{Pointer, input::Surface};
    use gpui::{AppContext, Context, Render, TestAppContext, Window, point, px, size};

    #[derive(Default)]
    struct Recording {
        covers: RefCell<Vec<Cover>>,
        grips: RefCell<Vec<(Bounds<Pixels>, CursorStyle)>>,
    }

    impl Surface for Recording {
        fn send(&self, _: Pointer) {}

        fn update_regions(
            &self,
            covers: &[Cover],
            grips: &[(Bounds<Pixels>, CursorStyle)],
            _: &mut Window,
        ) {
            self.covers.replace(covers.to_vec());
            self.grips.replace(grips.to_vec());
        }
    }

    struct Preview {
        front: EntityId,
        back: Rc<Recording>,
        panel: Rc<Recording>,
        detached: bool,
    }

    impl Render for Preview {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let covers = Covers::default();
            let grips = Grips::default();
            let mut regions = SurfaceRegions::new(&covers, &grips);
            regions.include(cx.entity_id(), NativeSurface(self.back.clone()), true);
            if self.detached {
                regions.clear(NativeSurface(self.panel.clone()));
            } else {
                regions.include(self.front, NativeSurface(self.panel.clone()), false);
            }
            let surface = regions.present(&Spinners::<true>::default());
            let panel = area(20.);
            let popup = area(40.);
            covers.borrow_mut().extend([
                (Some(self.front), panel.into()),
                (None, Cover::default()),
                (None, popup.into()),
            ]);
            grips.borrow_mut().extend([
                (None, panel, CursorStyle::ResizeLeftRight),
                (Some(self.front), popup, CursorStyle::Arrow),
            ]);
            surface
        }
    }

    fn area(x: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(0.)), size(px(100.), px(100.)))
    }

    #[gpui::test]
    fn native_surfaces_only_receive_overlays_above_them_and_their_own_grips(
        cx: &mut TestAppContext,
    ) {
        let back = Rc::new(Recording::default());
        let panel = Rc::new(Recording::default());
        let owner = cx.new(|_| ());
        let (preview, cx) = cx.add_window_view(|_, _| Preview {
            front: owner.entity_id(),
            back: back.clone(),
            panel: panel.clone(),
            detached: false,
        });
        assert_eq!(
            *back.covers.borrow(),
            [Cover::from(area(20.)), Cover::from(area(40.))]
        );
        assert_eq!(*panel.covers.borrow(), [Cover::from(area(40.))]);
        assert_eq!(
            *back.grips.borrow(),
            [(area(20.), CursorStyle::ResizeLeftRight)]
        );
        assert_eq!(*panel.grips.borrow(), [(area(40.), CursorStyle::Arrow)]);
        preview.update(cx, |view, cx| {
            view.detached = true;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(panel.covers.take(), []);
        assert_eq!(panel.grips.take(), []);
    }
}
