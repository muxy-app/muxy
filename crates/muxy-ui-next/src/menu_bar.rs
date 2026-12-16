use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::NSString;
use rune::{AppHandle, MenuError, MenuItem, MenuLocation};

pub fn replace<S: 'static>(
    handle: &AppHandle<S>,
    title: &str,
    mut items: Vec<MenuItem<S>>,
    shortcut: Option<MenuItem<S>>,
) -> Result<(), MenuError> {
    let Some(mtm) = MainThreadMarker::new() else {
        return Err(MenuError::Backend("AppKit needs the main thread".into()));
    };
    let app = NSApplication::sharedApplication(mtm);
    let bar = NSMenu::new(mtm);
    let mut previous = None;
    for item in &items {
        let name = match item.location() {
            MenuLocation::App => title,
            MenuLocation::Named(name) => name,
            _ => continue,
        };
        if previous == Some(name) {
            continue;
        }
        previous = Some(name);
        let text = NSString::from_str(name);
        let menu = NSMenu::new(mtm);
        menu.setTitle(&text);
        let top = NSMenuItem::new(mtm);
        top.setTitle(&text);
        top.setSubmenu(Some(&menu));
        bar.addItem(&top);
    }
    let hidden = shortcut
        .filter(|item| item.key_equivalent_shortcut().is_some())
        .map(|item| {
            let name = item.title().to_owned();
            items.push(item.menu("Window"));
            name
        });
    handle.set_menu(items)?;
    app.setMainMenu(Some(&bar));
    handle.update_if(move |_, _| {
        if let Some(mtm) = MainThreadMarker::new() {
            let app = NSApplication::sharedApplication(mtm);
            if let Some(bar) = app.mainMenu() {
                let submenu = |menu: &NSMenu, name: &str| {
                    menu.itemWithTitle(&NSString::from_str(name))?.submenu()
                };
                if let Some(menu) = bar.itemAtIndex(0).and_then(|i| i.submenu())
                    && let Some(services) = submenu(&menu, &crate::tr!("Services"))
                {
                    services.setAutoenablesItems(true);
                    app.setServicesMenu(Some(&services));
                }
                let window = submenu(&bar, "Window");
                if let Some(name) = &hidden
                    && let Some(item) = window
                        .as_ref()
                        .and_then(|m| m.itemWithTitle(&NSString::from_str(name)))
                {
                    item.setHidden(true);
                    item.setAllowsKeyEquivalentWhenHidden(true);
                }
                app.setWindowsMenu(window.as_deref());
            }
        }
        false
    });
    Ok(())
}

pub fn visibility(action: muxy_core::shortcuts::ShortcutId) {
    use muxy_core::shortcuts::ShortcutId as Id;
    if !rune::is_headless()
        && let Some(mtm) = MainThreadMarker::new()
    {
        let app = NSApplication::sharedApplication(mtm);
        match action {
            Id::HideApp => app.hide(None),
            Id::HideOthers => app.hideOtherApplications(None),
            Id::ShowAll => app.unhideAllApplications(None),
            _ => {}
        }
    }
}
