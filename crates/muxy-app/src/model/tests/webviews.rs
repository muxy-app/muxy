#![cfg(not(windows))]

use super::*;

#[muxy_ui::test]
fn popovers_mark_the_area_they_cover(cx: &mut TestAppContext) {
    let (boot, _requests) = stub_boot(AppState::bootstrap().expect("state"));
    let (view, cx) = launch(boot, cx);
    view.update_in(cx, |model, window, cx| {
        model.toggle_remote_popover(window, cx);
    });
    cx.run_until_parked();
    let popover = cx
        .debug_bounds("remote-servers-popover")
        .expect("remote servers popover");
    let covers = view.update(cx, |model, _| model.webviews.occlusions.borrow().clone());
    assert!(
        covers
            .iter()
            .any(|(owner, cover)| owner.is_none() && cover.bounds == popover),
        "{covers:?} should cover {popover:?}"
    );
}

#[muxy_ui::test]
fn closing_a_submenu_restores_native_page_input_only_under_that_level(cx: &mut TestAppContext) {
    use crate::views::menu::{Command, Item};
    use muxy_ui::runtime::point;

    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    let covers = view.update_in(cx, |model, window, cx| {
        let project = project_id(&model.state);
        let action = Item::action("Copy", Command::CopyPath(project));
        let menu = Item::submenu("Actions", vec![action]);
        let viewport = window.viewport_size();
        model.open_menu(
            vec![menu],
            point(viewport.width, viewport.height / 2.0),
            window,
            cx,
        );
        model.webviews.occlusions.clone()
    });
    let covered = |at| {
        covers
            .borrow()
            .iter()
            .any(|(owner, cover)| owner.is_none() && cover.bounds.contains(&at))
    };
    cx.run_until_parked();
    cx.simulate_keystrokes("down right");
    let parent = cx.debug_bounds("menu-item-0").expect("parent").center();
    let child = cx
        .debug_bounds("menu-item-1-0")
        .expect("submenu action")
        .center();
    assert!(covered(parent) && covered(child));

    cx.simulate_keystrokes("escape");
    assert!(covered(parent));
    assert!(!covered(child));

    cx.simulate_keystrokes("escape");
    assert!(!covered(parent));
}

#[muxy_ui::test]
fn the_next_page_takes_the_spare_webview_and_only_a_new_one_replaces_it(cx: &mut TestAppContext) {
    use crate::model::webviews::spare::SETTLE;
    use muxy_core::capability::{Capability, Feature};

    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    wait_for_extensions(&view, cx);
    let ready = |cx: &mut VisualTestContext| view.read_with(cx, |m, _| m.webviews.spare.ready());
    let settle = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(SETTLE);
        cx.run_until_parked();
    };
    let set_enabled = |enabled: bool, cx: &mut VisualTestContext| {
        view.update(cx, |model, cx| {
            let registry = &mut model.extensions.registry;
            registry.set_enabled("viewer", enabled).expect("enable");
            model.register_extension_surfaces(cx);
        });
    };
    let panel = |verb: &str, cx: &mut VisualTestContext| {
        view.update_in(cx, |model, window, cx| {
            let args = serde_json::json!({"panelID": "outline"});
            model
                .panel_operation("viewer", verb, &args, window, cx)
                .expect("panel");
        });
        cx.run_until_parked();
    };
    view.update(cx, |model, cx| {
        cx.set_global(muxy_ui::testing::native::NativeFixtures);
        model
            .capabilities
            .set(Feature::ExtensionWebviews, Capability::Supported);
        let folder = model.path.with_file_name("fixture-viewer");
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::write(folder.join("index.html"), "<!doctype html>").expect("page");
        let manifest = serde_json::json!({"name": "viewer", "version": "1.0.0", "muxy": {
            "permissions": ["panels:write"],
            "panels": [{"id": "outline", "title": "Outline", "entry": "index.html"}]
        }});
        std::fs::write(folder.join("package.json"), manifest.to_string()).expect("manifest");
        model
            .extensions
            .registry
            .load_unpacked(&folder)
            .expect("load");
    });
    settle(cx);
    assert!(!ready(cx), "nothing needs a spare before pages can open");

    set_enabled(true, cx);
    assert!(!ready(cx), "the spare waits until startup settles");
    settle(cx);
    assert!(ready(cx));

    panel("panels.open", cx);
    assert!(!ready(cx), "the page took the spare");
    panel("panels.close", cx);
    assert!(!ready(cx), "a used page never becomes the spare");
    settle(cx);
    assert!(ready(cx), "a new spare replaces the one taken");

    set_enabled(false, cx);
    assert!(!ready(cx), "no enabled extension has pages");
    settle(cx);
    assert!(!ready(cx));
}

#[muxy_ui::test]
fn the_close_button_leaves_an_extension_window_that_outside_clicks_keep(cx: &mut TestAppContext) {
    use muxy_app_core::extensions::{Extension, Manifest};
    use muxy_ui::runtime::{Modifiers, point, px};

    let (boot, _requests) = stub_boot(state_with_project());
    let (view, cx) = launch(boot, cx);
    wait_for_extensions(&view, cx);
    let extension = Extension {
        name: "viewer".into(),
        version: "1.0.0".into(),
        directory: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/webview"),
        manifest: Manifest::default(),
    };
    let (_, result) = view.update_in(cx, |model, window, cx| {
        cx.set_global(muxy_ui::testing::native::NativeFixtures);
        model.capabilities.set(
            muxy_core::capability::Feature::ExtensionWebviews,
            muxy_core::capability::Capability::Supported,
        );
        let args = serde_json::json!({"entry": "index.html", "dismissOnOutsideClick": false});
        model
            .open_extension_modal(&extension, &args, window, cx)
            .expect("extension window")
    });
    let page = view.read_with(cx, |model, _| {
        let modal = model.webviews.modal.as_ref().expect("extension window");
        modal.surface.view.clone()
    });
    let click = |at, cx: &mut VisualTestContext| {
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    };
    let allow_close = |cx: &mut VisualTestContext| {
        page.update(cx, |page, _| page.fixture_allows_close());
        cx.run_until_parked();
    };
    cx.run_until_parked();
    click(point(px(2.0), px(2.0)), cx);
    allow_close(cx);
    assert!(result.try_recv().is_err(), "an outside click closed it");

    let close = cx.debug_bounds("close-extension-modal").expect("close");
    click(close.center(), cx);
    assert!(
        cx.update(|window, cx| page.read(cx).focus.is_focused(window)),
        "a page that refuses to close loses the keyboard"
    );
    allow_close(cx);
    assert_eq!(result.try_recv(), Ok(serde_json::Value::Null));
    assert!(view.read_with(cx, |model, _| model.webviews.modal.is_none()));
}
