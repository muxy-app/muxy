use std::cell::Cell;

use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, sel,
};
use objc2_app_kit::{NSMenu, NSMenuItem};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSString};

use super::view::Item;
define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Cell<Option<usize>>]
    #[name = "MuxyNativeMenuTarget"]
    struct MenuTarget;

    unsafe impl NSObjectProtocol for MenuTarget {}

    impl MenuTarget {
        #[unsafe(method(choose:))]
        fn choose(&self, item: &NSMenuItem) { self.ivars().set(usize::try_from(item.tag()).ok()); }
    }
);

pub(super) fn show(
    handle: &rune::WindowHandle,
    items: &[Item],
    [x, y, _, h]: [f32; 4],
) -> Option<usize> {
    let mtm = MainThreadMarker::new()?;
    let location = handle
        .with_raw_handle(|handle| {
            let raw_window_handle::RawWindowHandle::AppKit(raw) = handle.as_raw() else {
                return None;
            };
            let view = unsafe { raw.ns_view.cast::<objc2_app_kit::NSView>().as_ref() };
            let y = f64::from(y + h);
            let p = NSPoint::new(
                f64::from(x),
                if view.isFlipped() {
                    y
                } else {
                    view.bounds().size.height - y
                },
            );
            Some(
                view.window()?
                    .convertPointToScreen(view.convertPoint_toView(p, None)),
            )
        })
        .ok()??;
    show_on_main(items, location, mtm)
}
fn show_on_main(items: &[Item], location: NSPoint, mtm: MainThreadMarker) -> Option<usize> {
    let target = MenuTarget::alloc(mtm).set_ivars(Cell::new(None));
    let target: Retained<MenuTarget> = unsafe { msg_send![super(target), init] };
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::new());
    menu.setAutoenablesItems(false);
    for (index, entry) in items.iter().enumerate() {
        if entry.separator {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
        }
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(&entry.label),
                Some(sel!(choose:)),
                &NSString::new(),
            )
        };
        item.setEnabled(entry.enabled);
        item.setState(isize::from(entry.checked));
        item.setTag(isize::try_from(index).ok()?);
        unsafe {
            item.setTarget(Some(&target));
        }
        menu.addItem(&item);
    }
    menu.popUpMenuPositioningItem_atLocation_inView(None, location, None);
    target.ivars().get()
}
