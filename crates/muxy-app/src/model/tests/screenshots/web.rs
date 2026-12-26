use super::*;
use crate::model::extensions::Placement;
use crate::views::browser::BrowserView;
use crate::views::webview::{SurfaceKind, Webview};
use muxy_app_core::extensions::Extension;
use muxy_app_core::webview::WebviewDescriptor;
use muxy_ui::testing::native::NativeFixtures;
use serde_json::json;

fn viewer() -> Extension {
    Extension {
        name: "viewer".into(),
        version: "1.0.0".into(),
        directory: Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/webview"),
        manifest: serde_json::from_value(json!({
            "commands": [{"id":"options", "title":"View options"}],
            "topbarItems": [{"id":"tools", "icon":"star", "command":"options", "tooltip":"View options"}],
            "tabTypes": [{"id":"page", "entry":"index.html", "title":"Preview"}],
            "panels": [{"id":"outline", "title":"Outline", "entry":"panel.html", "mode":"pinned"}],
            "popovers": [{"id":"options", "entry":"panel.html", "width":260, "height":180}]
        })).expect("viewer manifest"),
    }
}

impl Screens<'_> {
    pub(super) fn browser_and_webview(&mut self) {
        self.update(|model, _, cx| {
            cx.set_global(NativeFixtures);
            model.appearance.sidebar_expanded = false;
            model.new_browser_tab(cx);
        });
        self.draw();
        let browser = self
            .window
            .update(&mut self.cx, |model, _, _| {
                model.active_browser().expect("active browser")
            })
            .expect("window");
        self.browser_scene(&browser, "browser-tab", "browser-start");
        self.update(|_, _, cx| {
            let pixels = image::RgbaImage::from_pixel(16, 16, image::Rgba([196, 132, 32, 255]));
            let icon = runtime::RenderImage::new([image::Frame::new(pixels)]);
            browser.update(cx, |view, cx| view.set_favicon(Some(Arc::new(icon)), cx));
            cx.notify();
        });
        self.browser_scene(&browser, "browser-favicon", "browser-start");
        self.update(|_, window, cx| {
            browser.update(cx, |view, cx| view.fixture_suggestions(window, cx));
        });
        self.browser_scene(&browser, "browser-suggestions", "browser-suggestions");
        self.web_size(true);
        self.browser_scene(
            &browser,
            "browser-suggestions-narrow",
            "browser-suggestions",
        );
        self.update(|_, window, cx| browser.update(cx, |view, cx| view.fixture_load(window, cx)));
        self.browser_scene(&browser, "browser-loading-narrow", "browser-stop");
        self.update(|_, window, cx| {
            browser.update(cx, |view, cx| {
                view.fixture_address(
                    "http://accounts.docs.example.org/reference/signing-in?step=2",
                    window,
                    cx,
                );
            });
        });
        self.browser_scene(&browser, "browser-insecure-narrow", "browser-not-secure");
        self.web_size(false);
        self.browser_scene(&browser, "browser-insecure", "browser-not-secure");
        self.update(|_, window, cx| {
            browser.update(cx, |view, cx| {
                view.fixture_address(
                    "https://accounts.google.com.sign-in.security-check.evil.example.net/reference/a/very/long/path/that/goes/on?and=on&and=on",
                    window,
                    cx,
                );
            });
        });
        self.browser_scene(&browser, "browser-long-host", "browser-stop");
        self.web_size(true);
        self.browser_scene(&browser, "browser-long-host-narrow", "browser-stop");
        self.update(|_, window, cx| browser.update(cx, |view, cx| view.fixture_load(window, cx)));
        self.update(|_, _, cx| browser.update(cx, BrowserView::fixture_error));
        self.browser_scene(&browser, "browser-error-narrow", "browser-error");
        self.web_size(false);
        self.browser_scene(&browser, "browser-error", "browser-error");
        self.update(|_, window, cx| browser.update(cx, |view, cx| view.fixture_find(window, cx)));
        self.browser_scene(&browser, "browser-find", "browser-find");
        self.web_size(true);
        self.browser_scene(&browser, "browser-find-narrow", "browser-find");
        self.web_size(false);
        self.extension_scenes();
    }

    fn web_size(&mut self, narrow: bool) {
        self.visual.simulate_resize(if narrow {
            size(px(620.), px(640.))
        } else {
            size(px(1180.), px(760.))
        });
        self.update(|model, _, cx| {
            model.appearance.interface_size = if narrow {
                InterfaceSize::Huge
            } else {
                model.settings.appearance.interface_size
            };
            model.refresh_theme(cx);
        });
    }

    fn browser_scene(&mut self, browser: &Entity<BrowserView>, name: &str, state: &'static str) {
        self.draw();
        self.update(|model, _, cx| {
            assert_eq!(model.active_browser().as_ref(), Some(browser));
            let view = browser.read(cx);
            assert!(view.native.simulated());
            if state == "browser-find" || state == "browser-stop" {
                assert!(view.native.visible_bounds().is_some(), "{name}");
            }
        });
        for selector in ["browser-toolbar", "browser-address"] {
            assert!(
                self.visual
                    .debug_bounds(selector)
                    .is_some_and(|area| !area.is_empty()),
                "{name} missing {selector}"
            );
        }
        if state == "browser-stop" {
            self.assert_web_node("Button", "Stop");
        } else {
            assert!(
                self.visual
                    .debug_bounds(state)
                    .is_some_and(|area| !area.is_empty()),
                "{name} missing {state}"
            );
        }
        match state {
            "browser-find" => {
                self.assert_web_node("TextInput", "unmatched");
                self.assert_web_node("Status", "Not found");
            }
            "browser-suggestions" => {
                self.assert_web_node("TextInput", "docs");
                self.assert_web_node("Button", "Getting started");
            }
            "browser-error" => self.assert_web_node("Button", "Try Again"),
            _ => {}
        }
        self.capture(name);
    }

    fn assert_web_node(&mut self, role: &str, text: &str) {
        let tree = muxy_ui::testing::accessibility_tree(&mut self.visual);
        assert!(
            tree.iter().any(
                |node| node["role"] == role && (node["label"] == text || node["value"] == text)
            ),
            "missing {role} {text}"
        );
    }

    fn extension_scenes(&mut self) {
        let descriptor = WebviewDescriptor {
            owner: "viewer".into(),
            kind: "page".into(),
            data: serde_json::Value::Null,
        };
        self.update(|model, _, cx| {
            model
                .state
                .open_webview(PROJECT, descriptor.clone(), "Preview", false)
                .expect("webview");
            cx.notify();
        });
        self.draw();
        assert!(self.visual.debug_bounds("webview-placeholder").is_some());
        self.capture("webview-unavailable");
        let extension = viewer();
        self.update(|model, _, cx| {
            let registry = &mut model.extensions.registry;
            registry
                .extensions
                .insert("viewer".into(), extension.clone());
            registry.set_enabled("viewer", true).expect("enable viewer");
            model.register_extension_surfaces(cx);
        });
        self.draw();
        let page = self
            .window
            .update(&mut self.cx, |model, _, _| {
                let pane = model.active_pane().expect("active pane");
                model
                    .webviews
                    .panes
                    .get(&pane)
                    .expect("registered page")
                    .view
                    .clone()
            })
            .expect("window");
        self.update(|_, _, cx| page.update(cx, Webview::fixture_loaded));
        self.webview_scene(&page, SurfaceKind::Tab, "webview-active");
        self.update(|_, _, cx| {
            let icon = muxy_ui::icon::svg::page_icon(
                br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="14"><circle cx="10" cy="7" r="7" fill="orange"/></svg>"#,
            ).expect("page icon");
            page.update(cx, |view, _| {
                view.icon = Some(crate::views::webview::PageIcon::svg(Arc::new(icon)));
            });
            cx.notify();
        });
        self.webview_scene(&page, SurfaceKind::Tab, "webview-icon");
        self.update(|_, _, cx| page.update(cx, |view, cx| view.fixture_options(true, cx)));
        self.options_scene(&page, "webview-options");
        self.web_size(true);
        self.options_scene(&page, "webview-options-narrow");
        self.web_size(false);
        self.update(|_, _, cx| page.update(cx, |view, cx| view.fixture_options(false, cx)));
        self.panel_scene();
        self.modal_scene(&extension);
        self.popover_scenes();
    }

    fn panel_scene(&mut self) {
        self.update(|model, window, cx| {
            model
                .panel_operation(
                    "viewer",
                    "panels.open",
                    &json!({"panelID":"outline"}),
                    window,
                    cx,
                )
                .expect("panel");
        });
        let panel = self
            .window
            .update(&mut self.cx, |model, _, _| {
                model
                    .webviews
                    .panels
                    .values()
                    .next()
                    .expect("outline")
                    .surface
                    .view
                    .clone()
            })
            .expect("window");
        self.update(|_, _, cx| panel.update(cx, Webview::fixture_loaded));
        self.assert_web_node("Label", "Outline");
        self.webview_scene(&panel, SurfaceKind::Panel, "webview-panel");
        self.update(|model, window, cx| {
            model
                .panel_operation(
                    "viewer",
                    "panels.close",
                    &json!({"panelID":"outline"}),
                    window,
                    cx,
                )
                .expect("dismiss panel");
        });
    }

    fn modal_scene(&mut self, extension: &Extension) {
        self.update(|model, window, cx| {
            model
                .open_extension_modal(extension, &json!({"entry":"modal.html"}), window, cx)
                .expect("modal");
        });
        let modal = self
            .window
            .update(&mut self.cx, |model, _, _| {
                model
                    .webviews
                    .modal
                    .as_ref()
                    .expect("modal")
                    .surface
                    .view
                    .clone()
            })
            .expect("window");
        self.update(|_, _, cx| modal.update(cx, Webview::fixture_loaded));
        self.webview_scene(&modal, SurfaceKind::Modal, "webview-modal");
        self.update(|model, _, cx| model.complete_webview_modal(serde_json::Value::Null, cx));
    }

    fn popover_scenes(&mut self) {
        self.draw();
        self.update(|model, window, cx| {
            model.toggle_extension_popover(
                "viewer",
                "options",
                "top:viewer:tools",
                Placement::Topbar,
                window,
                cx,
            );
        });
        let popover = self
            .window
            .update(&mut self.cx, |model, _, _| {
                let popover = model.webviews.popover.as_ref().expect("popover");
                let anchor = model.popover_anchor(&popover.anchor_key, popover.placement);
                assert!(anchor.get().is_some_and(|area| !area.is_empty()));
                popover.surface.view.clone()
            })
            .expect("window");
        self.update(|_, _, cx| popover.update(cx, Webview::fixture_loaded));
        self.webview_scene(&popover, SurfaceKind::Popover, "webview-popover");
        self.web_size(true);
        self.webview_scene(&popover, SurfaceKind::Popover, "webview-popover-narrow");
    }

    fn options_scene(&mut self, page: &Entity<Webview>, name: &str) {
        self.assert_web_node("MenuItem", "Plain text");
        self.assert_web_node("MenuItem", "Unavailable");
        self.webview_scene(page, SurfaceKind::Tab, name);
    }

    fn webview_scene(&mut self, view: &Entity<Webview>, kind: SurfaceKind, name: &str) {
        self.draw();
        self.update(|_, _, cx| {
            let view = view.read(cx);
            assert_eq!(view.kind, kind);
            assert!(
                view.loaded() && view.native.visible_bounds().is_some(),
                "{name} has no visible native surface"
            );
        });
        assert!(self.visual.debug_bounds("webview-placeholder").is_none());
        self.capture(name);
    }
}
