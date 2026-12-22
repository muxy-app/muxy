use crate::model::AppModel;
use muxy_ui::runtime::{AnyElement, App, CursorStyle, EntityId, IntoElement};
use muxy_ui::webview::{Cover, Cutout, NativeSurface, SurfaceRegions};
use muxy_ui::{Length, Measure, Sides, Stack, StackState};

impl AppModel {
    pub(crate) fn webview_occlusion(&self) -> AnyElement {
        self.webview_occlusion_except(None)
    }

    pub(crate) fn webview_occlusion_except(&self, except: Option<EntityId>) -> AnyElement {
        let covers = self.webviews.occlusions.clone();
        Measure::new(&self.style(), move |bounds| {
            covers.borrow_mut().push((except, bounds.into()));
        })
        .into_element()
        .inset(Sides::RIGHT | Sides::BOTTOM, Length::auto())
        .fill()
        .into_any_element()
    }

    pub(crate) fn cut_from_webviews<S: StackState>(
        &self,
        mut card: Stack<S>,
        opacity: f32,
    ) -> Stack<S> {
        let cutout = card.cutout().opacity(opacity);
        card.child(cutout.inside(&self.style(), self.report_cover()))
    }

    pub(crate) fn webview_cutout_around(&self, cutout: Cutout) -> AnyElement {
        cutout
            .around(&self.style(), self.report_cover())
            .into_any_element()
    }

    fn report_cover(&self) -> impl FnOnce(Cover) + 'static {
        let covers = self.webviews.occlusions.clone();
        move |cover| covers.borrow_mut().push((None, cover))
    }

    pub(crate) fn webview_layer(&self, owner: EntityId) -> AnyElement {
        let covers = self.webviews.occlusions.clone();
        Measure::new(&self.style(), move |_| {
            covers.borrow_mut().push((Some(owner), Cover::default()));
        })
        .into_element()
        .inset(Sides::ALL, Length::auto())
        .size(Length::ZERO)
        .into_any_element()
    }

    pub(crate) fn webview_grips(
        &self,
        owner: Option<EntityId>,
    ) -> impl Fn(CursorStyle) -> AnyElement + 'static {
        let grips = self.webviews.grips.clone();
        let style = self.style();
        move |cursor| {
            let grips = grips.clone();
            Measure::drop_zone(&style, move |_, bounds| {
                grips.borrow_mut().push((owner, bounds, cursor));
            })
            .into_element()
            .inset(Sides::ALL, Length::auto())
            .fill()
            .into_any_element()
        }
    }

    pub(crate) fn webview_grip(&self, owner: Option<EntityId>, cursor: CursorStyle) -> AnyElement {
        self.webview_grips(owner)(cursor)
    }

    pub(crate) fn apply_webview_regions(&self, cx: &App) -> AnyElement {
        let main = self.window.window_id();
        let mut regions = SurfaceRegions::new(&self.webviews.occlusions, &self.webviews.grips);
        for (pane, surface) in &self.webviews.panes {
            let native = NativeSurface::from(surface.view.read(cx).native.clone());
            if self.page_window(*pane) == main {
                regions.include(surface.view.entity_id(), native, true);
            } else {
                regions.clear(native);
            }
        }
        let panels = self
            .webviews
            .panels
            .values()
            .map(|panel| &panel.surface.view);
        let sidebar = self
            .webviews
            .sidebar
            .iter()
            .map(|sidebar| &sidebar.surface.view);
        for view in panels.chain(sidebar) {
            regions.include(view.entity_id(), view.read(cx).native.clone().into(), false);
        }
        for (pane, surface) in &self.browsers.views {
            let native = NativeSurface::from(surface.view.read(cx).native.clone());
            if self.page_window(*pane) == main {
                regions.include(surface.view.entity_id(), native, true);
            } else {
                regions.clear(native);
            }
        }
        regions.present(&self.spinners)
    }
}
