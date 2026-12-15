use std::io::Write;

use rune::raw_window_handle::RawWindowHandle;
use x11rb::{
    connection::Connection,
    protocol::xproto::{AtomEnum, ConnectionExt, PropMode},
    wrapper::ConnectionExt as _,
};

pub(super) fn configure(handle: &rune::WindowHandle) -> Result<(), Box<dyn std::error::Error>> {
    let window = handle
        .with_raw_handle(|raw| match raw.as_raw() {
            RawWindowHandle::Xcb(h) => Some(h.window.get()),
            RawWindowHandle::Xlib(h) => u32::try_from(h.window).ok(),
            _ => None,
        })?
        .ok_or("Quick Terminal requires X11")?;
    let (conn, _) = x11rb::connect(None)?;
    let atom = |name: &[u8]| -> Result<u32, Box<dyn std::error::Error>> {
        Ok(conn.intern_atom(false, name)?.reply()?.atom)
    };
    let attributes = conn.get_window_attributes(window)?.reply()?;
    writeln!(
        std::io::stdout(),
        "xid={window:#x} map={:?}",
        attributes.map_state
    )?;
    for (name, kind, data) in [
        (
            b"_NET_WM_WINDOW_TYPE".as_slice(),
            AtomEnum::ATOM,
            vec![atom(b"_NET_WM_WINDOW_TYPE_UTILITY")?],
        ),
        (
            b"_NET_WM_STATE",
            AtomEnum::ATOM,
            vec![
                atom(b"_NET_WM_STATE_ABOVE")?,
                atom(b"_NET_WM_STATE_SKIP_TASKBAR")?,
                atom(b"_NET_WM_STATE_SKIP_PAGER")?,
                atom(b"_NET_WM_STATE_STICKY")?,
            ],
        ),
        (b"_NET_WM_DESKTOP", AtomEnum::CARDINAL, vec![u32::MAX]),
    ] {
        conn.change_property32(PropMode::REPLACE, window, atom(name)?, kind, &data)?
            .check()?;
    }
    conn.flush()?;
    Ok(())
}
