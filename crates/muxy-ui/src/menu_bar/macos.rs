use std::cell::RefCell;

use async_channel::{Receiver, Sender};
use objc2::rc::Retained;
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext, CGImageAlphaInfo,
    CGImageByteOrderInfo, CGMutablePath,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSSize, NSString};

use super::{Action, State};

const TAG_CONNECT: isize = 1;
const TAG_RESTART: isize = 2;
const TAG_STOP: isize = 3;
const TAG_SETTINGS: isize = 4;
const TAG_HIDE: isize = 7;
const TAG_QUIT: isize = 5;
const TAG_END_ALL: isize = 6;

const ICON_PIXELS: usize = 72;
const ICON_PIXELS_F64: f64 = 72.0;
const ICON_POINTS: f64 = 18.0;

const LEFT_CHEVRON: [(f64, f64); 6] = [
    (266.0, 237.0),
    (564.89, 512.0),
    (266.0, 787.0),
    (266.0, 667.43),
    (433.38, 512.0),
    (266.0, 356.57),
];

const RIGHT_CHEVRON: [(f64, f64); 6] = [
    (460.0, 237.0),
    (758.89, 512.0),
    (460.0, 787.0),
    (460.0, 667.43),
    (627.38, 512.0),
    (460.0, 356.57),
];

fn action_from_tag(tag: isize) -> Option<Action> {
    match tag {
        TAG_CONNECT => Some(Action::ConnectServer),
        TAG_RESTART => Some(Action::RestartServer),
        TAG_STOP => Some(Action::StopServer),
        TAG_SETTINGS => Some(Action::OpenSettings),
        TAG_HIDE => Some(Action::HideMenuBar),
        TAG_QUIT => Some(Action::Quit),
        TAG_END_ALL => Some(Action::EndAllAndQuit),
        _ => None,
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Sender<Action>]
    #[name = "MuxyUIMenuBarTarget"]
    #[derive(Debug)]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(choose:))]
        fn choose(&self, item: &NSMenuItem) {
            if let Some(action) = action_from_tag(item.tag()) {
                let _ = self.ivars().try_send(action);
            }
        }
    }
);

#[derive(Debug)]
struct Item {
    status: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    target: Retained<Target>,
}

impl Drop for Item {
    fn drop(&mut self) {
        self.status.setMenu(None);
        NSStatusBar::systemStatusBar().removeStatusItem(&self.status);
    }
}

#[derive(Debug)]
pub(super) struct Service {
    actions: Sender<Action>,
    item: RefCell<Option<Item>>,
}

impl Service {
    pub(super) fn start() -> Option<(Self, Receiver<Action>)> {
        let _ = MainThreadMarker::new()?;
        let (actions, receiver) = async_channel::bounded(32);
        Some((
            Self {
                actions,
                item: RefCell::new(None),
            },
            receiver,
        ))
    }

    pub(super) fn update(&self, state: &State) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        if !state.visible {
            self.item.borrow_mut().take();
            return;
        }
        let mut slot = self.item.borrow_mut();
        let item = slot.get_or_insert_with(|| create_item(self.actions.clone(), state, mtm));
        sync_item(item, state, mtm);
    }

    pub(super) fn remove(&self) {
        if MainThreadMarker::new().is_some() {
            self.item.borrow_mut().take();
        }
    }
}

fn create_item(actions: Sender<Action>, state: &State, mtm: MainThreadMarker) -> Item {
    let target = Target::alloc(mtm).set_ivars(actions);
    let target: Retained<Target> = unsafe { msg_send![super(target), init] };
    let menu = NSMenu::initWithTitle(
        NSMenu::alloc(mtm),
        &NSString::from_str(&state.labels.app_name),
    );
    menu.setAutoenablesItems(false);
    let status = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    if let Some(button) = status.button(mtm) {
        if let Some(image) = template_icon(&state.labels.app_name) {
            button.setImage(Some(&image));
        } else {
            button.setTitle(&NSString::from_str(&state.labels.app_name));
        }
    }
    status.setMenu(Some(&menu));
    Item {
        status,
        menu,
        target,
    }
}

fn sync_item(item: &Item, state: &State, mtm: MainThreadMarker) {
    if let Some(button) = item.status.button(mtm) {
        let tooltip = format!("{} — {}", state.labels.app_name, state.labels.server_status);
        button.setToolTip(Some(&NSString::from_str(&tooltip)));
    }
    let menu = &item.menu;
    menu.setTitle(&NSString::from_str(&state.labels.app_name));
    menu.removeAllItems();
    menu.addItem(&info_item(&state.labels.server_status, mtm));
    menu.addItem(&info_item(&state.labels.app_version, mtm));
    if let Some(server_version) = &state.labels.server_version {
        menu.addItem(&info_item(server_version, mtm));
    }
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    if state.show_connect {
        menu.addItem(&action_item(
            &state.labels.connect,
            TAG_CONNECT,
            state.can_connect,
            &item.target,
            mtm,
        ));
    } else {
        menu.addItem(&action_item(
            &state.labels.restart,
            TAG_RESTART,
            state.can_restart,
            &item.target,
            mtm,
        ));
        menu.addItem(&action_item(
            &state.labels.stop,
            TAG_STOP,
            state.can_stop,
            &item.target,
            mtm,
        ));
    }
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    menu.addItem(&action_item(
        &state.labels.settings,
        TAG_SETTINGS,
        true,
        &item.target,
        mtm,
    ));
    menu.addItem(&action_item(
        &state.labels.hide,
        TAG_HIDE,
        state.can_quit,
        &item.target,
        mtm,
    ));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    menu.addItem(&action_item(
        &state.labels.quit,
        TAG_QUIT,
        state.can_quit,
        &item.target,
        mtm,
    ));
    menu.addItem(&action_item(
        &state.labels.end_all_and_quit,
        TAG_END_ALL,
        state.can_end_all,
        &item.target,
        mtm,
    ));
}

fn info_item(title: &str, mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            None,
            &NSString::new(),
        )
    };
    item.setEnabled(false);
    item
}

fn action_item(
    title: &str,
    tag: isize,
    enabled: bool,
    target: &Target,
    mtm: MainThreadMarker,
) -> Retained<NSMenuItem> {
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            Some(sel!(choose:)),
            &NSString::new(),
        )
    };
    item.setEnabled(enabled);
    item.setTag(tag);
    unsafe {
        item.setTarget(Some(target));
    }
    item
}

fn template_icon(description: &str) -> Option<Retained<objc2_app_kit::NSImage>> {
    let space = CGColorSpace::new_device_rgb()?;
    let context = unsafe {
        CGBitmapContextCreate(
            std::ptr::null_mut(),
            ICON_PIXELS,
            ICON_PIXELS,
            8,
            0,
            Some(&space),
            CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0,
        )
    }?;
    CGContext::set_rgb_fill_color(Some(&context), 0.0, 0.0, 0.0, 1.0);
    let scale = ICON_PIXELS_F64 * 0.78 / 550.0;
    let center_x = 512.445;
    let center_y = 512.0;
    let half = ICON_PIXELS_F64 * 0.5;
    for polygon in [LEFT_CHEVRON, RIGHT_CHEVRON] {
        let path = CGMutablePath::new();
        for (index, (x, y)) in polygon.into_iter().enumerate() {
            let px = (x - center_x) * scale + half;
            let py = (y - center_y) * scale + half;
            if index == 0 {
                unsafe { CGMutablePath::move_to_point(Some(&path), std::ptr::null(), px, py) };
            } else {
                unsafe { CGMutablePath::add_line_to_point(Some(&path), std::ptr::null(), px, py) };
            }
        }
        CGMutablePath::close_subpath(Some(&path));
        CGContext::add_path(Some(&context), Some(&path));
    }
    CGContext::fill_path(Some(&context));
    let cg_image = CGBitmapContextCreateImage(Some(&context))?;
    let image = objc2_app_kit::NSImage::initWithCGImage_size(
        objc2_app_kit::NSImage::alloc(),
        &cg_image,
        NSSize::new(ICON_POINTS, ICON_POINTS),
    );
    image.setTemplate(true);
    image.setAccessibilityDescription(Some(&NSString::from_str(description)));
    Some(image)
}
