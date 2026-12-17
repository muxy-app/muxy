use std::sync::{
    Arc,
    atomic::{AtomicI32, Ordering},
};
use std::time::Duration;

use rune::WindowHandle as Window;
use rune::raw_window_handle::RawWindowHandle;
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xproto::{self, ConnectionExt, EventMask, InputFocus, PropMode, StackMode, WindowClass},
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use super::Settings;

#[derive(Debug)]
pub(super) struct PanelAdapter {
    connection: Arc<RustConnection>,
    window: u32,
    root: u32,
    active_window: u32,
    previous: Option<u32>,
    visible: bool,
    top: i32,
    height: i32,
    focus_on_map: FocusOnMap,
}

#[allow(clippy::unused_self, reason = "Shared panel backend interface")]
impl PanelAdapter {
    pub(super) fn configure(window: &Window) -> Result<Self, String> {
        let native = window.with_raw_handle(|handle| -> Result<u32, String> {
            Ok(match handle.as_raw() {
                RawWindowHandle::Xcb(handle) => handle.window.get(),
                RawWindowHandle::Xlib(handle) => {
                    u32::try_from(handle.window).map_err(|error| error.to_string())?
                }
                _ => return Err(muxy_core::tr!("Quick Terminal needs an X11 window").into_owned()),
            })
        })??;
        Self::native(native)
    }

    fn native(native: u32) -> Result<Self, String> {
        let (connection, screen) = x11rb::connect(None).map_err(|error| error.to_string())?;
        let connection = Arc::new(connection);
        let root = connection.setup().roots[screen].root;
        let active_window = atom(&connection, b"_NET_ACTIVE_WINDOW")?;
        let focus_on_map = FocusOnMap::start(connection.clone(), root, native, active_window)?;
        let panel = Self {
            connection,
            window: native,
            root,
            active_window,
            previous: None,
            visible: false,
            top: 0,
            height: 0,
            focus_on_map,
        };
        panel.configure_properties()?;
        Ok(panel)
    }

    fn configure_properties(&self) -> Result<(), String> {
        let connection = &self.connection;
        let window_type = atom(connection, b"_NET_WM_WINDOW_TYPE")?;
        let utility = atom(connection, b"_NET_WM_WINDOW_TYPE_UTILITY")?;
        connection
            .change_property32(
                PropMode::REPLACE,
                self.window,
                window_type,
                xproto::AtomEnum::ATOM,
                &[utility],
            )
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| error.to_string())?;
        let state = atom(connection, b"_NET_WM_STATE")?;
        let states = [
            b"_NET_WM_STATE_ABOVE".as_slice(),
            b"_NET_WM_STATE_SKIP_TASKBAR",
            b"_NET_WM_STATE_SKIP_PAGER",
            b"_NET_WM_STATE_STICKY",
        ]
        .into_iter()
        .map(|name| atom(connection, name))
        .collect::<Result<Vec<_>, _>>()?;
        connection
            .change_property32(
                PropMode::REPLACE,
                self.window,
                state,
                xproto::AtomEnum::ATOM,
                &states,
            )
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| error.to_string())?;
        let desktop = atom(connection, b"_NET_WM_DESKTOP")?;
        connection
            .change_property32(
                PropMode::REPLACE,
                self.window,
                desktop,
                xproto::AtomEnum::CARDINAL,
                &[u32::MAX],
            )
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| error.to_string())?;
        connection
            .unmap_window(self.window)
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "Panel dimensions are bounded and converted between device and logical pixels"
    )]
    pub(super) fn prepare(
        &mut self,
        configuration: &Settings,
        window: &Window,
        scale: f32,
    ) -> Result<(), String> {
        let geometry = self
            .connection
            .get_geometry(self.root)
            .map_err(|error| error.to_string())?
            .reply()
            .map_err(|error| error.to_string())?;
        let pointer = self
            .connection
            .query_pointer(self.root)
            .map_err(|error| error.to_string())?
            .reply()
            .map_err(|error| error.to_string())?;
        let mut area = (
            0_i32,
            0_i32,
            u32::from(geometry.width),
            u32::from(geometry.height),
        );
        if let Ok(cookie) = x11rb::protocol::randr::get_monitors(&self.connection, self.root, true)
            && let Ok(monitors) = cookie.reply()
            && let Some(monitor) = monitors.monitors.iter().find(|monitor| {
                i32::from(pointer.root_x) >= i32::from(monitor.x)
                    && i32::from(pointer.root_x) < i32::from(monitor.x) + i32::from(monitor.width)
                    && i32::from(pointer.root_y) >= i32::from(monitor.y)
                    && i32::from(pointer.root_y) < i32::from(monitor.y) + i32::from(monitor.height)
            })
        {
            area = (
                i32::from(monitor.x),
                i32::from(monitor.y),
                u32::from(monitor.width),
                u32::from(monitor.height),
            );
        }
        let current_desktop = property(&self.connection, self.root, b"_NET_CURRENT_DESKTOP")
            .first()
            .copied()
            .unwrap_or(0) as usize;
        let workareas = property(&self.connection, self.root, b"_NET_WORKAREA");
        if let Some(workarea) = current_desktop
            .checked_mul(4)
            .and_then(|start| workareas.get(start..start.saturating_add(4)))
        {
            let left = area.0.max(workarea[0].cast_signed());
            let top = area.1.max(workarea[1].cast_signed());
            let right = (i64::from(area.0) + i64::from(area.2))
                .min(i64::from(workarea[0].cast_signed()) + i64::from(workarea[2]));
            let bottom = (i64::from(area.1) + i64::from(area.3))
                .min(i64::from(workarea[1].cast_signed()) + i64::from(workarea[3]));
            if right > i64::from(left) && bottom > i64::from(top) {
                area = (
                    left,
                    top,
                    (right - i64::from(left)) as u32,
                    (bottom - i64::from(top)) as u32,
                );
            }
        }

        let width = ((f32::from(configuration.width) * scale) as u32)
            .min(area.2)
            .max(1);
        let height = ((f32::from(configuration.height) * scale) as u32)
            .min(area.3)
            .max(1);
        self.top = area.1;
        self.height = height.cast_signed();
        window.resize_instant((width as f32 / scale, height as f32 / scale));
        self.connection
            .configure_window(
                self.window,
                &xproto::ConfigureWindowAux::new()
                    .x(area.0 + ((area.2 - width) / 2).cast_signed())
                    .y(area.1)
                    .width(width)
                    .height(height),
            )
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "X11 window coordinates"
    )]
    pub(super) fn slide(&self, amount: f32) {
        let y = self.top - (amount * self.height as f32).round() as i32;
        let _ = self
            .connection
            .configure_window(self.window, &xproto::ConfigureWindowAux::new().y(y));
        let _ = self.connection.flush();
    }

    pub(super) fn is_active(&self, active: bool) -> bool {
        active || self.is_key()
    }

    fn is_key(&self) -> bool {
        self.connection
            .get_input_focus()
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|reply| reply.focus == self.window)
    }

    pub(super) fn show(&mut self, _duration: Duration) {
        if !self.visible {
            self.previous = property(&self.connection, self.root, b"_NET_ACTIVE_WINDOW")
                .first()
                .copied()
                .filter(|&id| id != 0 && id != self.window);
        }
        self.visible = true;
        self.focus_on_map.request(self.top - self.height);
        let _ = self.connection.map_window(self.window);
        let _ = self.connection.configure_window(
            self.window,
            &xproto::ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
        );
        let _ = self.connection.flush();
        if self.is_viewable() {
            focus_mapped(
                &self.connection,
                self.root,
                self.active_window,
                self.window,
                &self.focus_on_map.pending,
            );
        }
    }

    fn is_viewable(&self) -> bool {
        self.connection
            .get_window_attributes(self.window)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .is_some_and(|reply| reply.map_state == xproto::MapState::VIEWABLE)
    }

    pub(super) fn keep_above_on_every_desktop(&self) {
        const ADD: u32 = 1;
        const NORMAL_APPLICATION: u32 = 1;
        let (Ok(state), Ok(above), Ok(sticky)) = (
            atom(&self.connection, b"_NET_WM_STATE"),
            atom(&self.connection, b"_NET_WM_STATE_ABOVE"),
            atom(&self.connection, b"_NET_WM_STATE_STICKY"),
        ) else {
            return;
        };
        let message = xproto::ClientMessageEvent::new(
            32,
            self.window,
            state,
            [ADD, above, sticky, NORMAL_APPLICATION, 0],
        );
        let _ = self.connection.send_event(
            false,
            self.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            message,
        );
        if let Ok(desktop) = atom(&self.connection, b"_NET_WM_DESKTOP") {
            let message = xproto::ClientMessageEvent::new(
                32,
                self.window,
                desktop,
                [u32::MAX, NORMAL_APPLICATION, 0, 0, 0],
            );
            let _ = self.connection.send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                message,
            );
        }
        let _ = self.connection.flush();
    }

    pub(super) fn finish_hide(&mut self, restores_focus: bool) {
        let is_key = self.is_key();
        self.focus_on_map.cancel();
        let _ = self.connection.unmap_window(self.window);
        self.visible = false;
        if let Some(previous) = self.previous.take().filter(|_| restores_focus && is_key) {
            self.activate(previous);
        }
        let _ = self.connection.flush();
    }

    pub(super) fn forget_previous_focus(&mut self) {
        self.previous = None;
    }

    fn activate(&self, window: u32) {
        activate(&self.connection, self.root, self.active_window, window);
    }
}

impl Drop for PanelAdapter {
    fn drop(&mut self) {
        let _ = self.connection.unmap_window(self.window);
        let _ = self.connection.flush();
    }
}

#[derive(Debug)]
struct FocusOnMap {
    connection: Arc<RustConnection>,
    wake_window: u32,
    pending: Arc<AtomicI32>,
}

impl FocusOnMap {
    fn start(
        connection: Arc<RustConnection>,
        root: u32,
        window: u32,
        active_window: u32,
    ) -> Result<Self, String> {
        connection
            .change_window_attributes(
                window,
                &xproto::ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
            )
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| error.to_string())?;
        let wake_window = connection
            .generate_id()
            .map_err(|error| error.to_string())?;
        connection
            .create_window(
                0,
                wake_window,
                root,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_ONLY,
                0,
                &xproto::CreateWindowAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
            )
            .map_err(|error| error.to_string())?
            .check()
            .map_err(|error| error.to_string())?;
        let pending = Arc::new(AtomicI32::new(i32::MIN));
        let listener = connection.clone();
        let requested = pending.clone();
        std::thread::Builder::new()
            .name("muxy-quick-panel".into())
            .spawn(move || {
                while let Ok(event) = listener.wait_for_event() {
                    match event {
                        Event::MapNotify(map) if map.window == window => {
                            focus_mapped(&listener, root, active_window, window, &requested);
                        }
                        Event::DestroyNotify(destroy)
                            if destroy.window == wake_window || destroy.window == window =>
                        {
                            break;
                        }
                        _ => {}
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            connection,
            wake_window,
            pending,
        })
    }

    fn request(&self, y: i32) {
        self.pending.store(y, Ordering::Release);
    }

    fn cancel(&self) {
        self.pending.store(i32::MIN, Ordering::Release);
    }
}

fn focus_mapped(
    connection: &RustConnection,
    root: u32,
    active_window: u32,
    window: u32,
    pending: &AtomicI32,
) {
    let y = pending.swap(i32::MIN, Ordering::AcqRel);
    if y != i32::MIN {
        let _ = connection.configure_window(window, &xproto::ConfigureWindowAux::new().y(y));
        activate(connection, root, active_window, window);
    }
}

impl Drop for FocusOnMap {
    fn drop(&mut self) {
        let _ = self.connection.destroy_window(self.wake_window);
        let _ = self.connection.flush();
    }
}

fn activate(connection: &RustConnection, root: u32, active_window: u32, window: u32) {
    let message = xproto::ClientMessageEvent::new(
        32,
        window,
        active_window,
        [1, x11rb::CURRENT_TIME, 0, 0, 0],
    );
    let _ = connection.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        message,
    );
    let _ = connection.set_input_focus(InputFocus::POINTER_ROOT, window, x11rb::CURRENT_TIME);
    let _ = connection.flush();
}

fn atom(connection: &RustConnection, name: &[u8]) -> Result<u32, String> {
    connection
        .intern_atom(false, name)
        .map_err(|error| error.to_string())?
        .reply()
        .map(|reply| reply.atom)
        .map_err(|error| error.to_string())
}

fn property(connection: &RustConnection, window: u32, name: &[u8]) -> Vec<u32> {
    atom(connection, name)
        .ok()
        .and_then(|atom| {
            connection
                .get_property(false, window, atom, xproto::AtomEnum::ANY, 0, 4096)
                .ok()
        })
        .and_then(|cookie| cookie.reply().ok())
        .and_then(|reply| reply.value32().map(Iterator::collect))
        .unwrap_or_default()
}
