use std::cell::Cell;
use std::time::Instant;

use gpui::{CursorStyle, Keystroke, Modifiers, MouseButton, Pixels, Point};
use serde_json::{Value, json};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MOUSE_EVENT_KIND, COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE,
    COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOUBLE_CLICK,
    COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN, COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP,
    COREWEBVIEW2_MOUSE_EVENT_KIND_MIDDLE_BUTTON_DOWN,
    COREWEBVIEW2_MOUSE_EVENT_KIND_MIDDLE_BUTTON_UP, COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE,
    COREWEBVIEW2_MOUSE_EVENT_KIND_RIGHT_BUTTON_DOWN, COREWEBVIEW2_MOUSE_EVENT_KIND_RIGHT_BUTTON_UP,
    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_CONTROL,
    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON,
    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_MIDDLE_BUTTON,
    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_RIGHT_BUTTON,
    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_SHIFT, ICoreWebView2, ICoreWebView2CompositionController,
};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetDoubleClickTime, GetKeyState, GetKeyboardState, MAPVK_VK_TO_CHAR, MapVirtualKeyW, ToUnicode,
    VIRTUAL_KEY, VK_APPS, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1,
    VK_F24, VK_HOME, VK_INSERT, VK_LEFT, VK_LWIN, VK_MENU, VK_NEXT, VK_OEM_1, VK_OEM_3, VK_OEM_4,
    VK_OEM_8, VK_OEM_102, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PRIOR,
    VK_RETURN, VK_RIGHT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_NO, IDC_SIZENESW, IDC_SIZENS,
    IDC_SIZENWSE, IDC_SIZEWE, SM_CXDOUBLECLK,
};
use windows::core::{HSTRING, PCWSTR};

use crate::webview::Pointer;

#[derive(Default)]
pub(super) struct Mouse {
    held: Cell<i32>,
    last_press: Cell<Option<(Instant, MouseButton, Point<Pixels>)>>,
}

impl Mouse {
    pub(super) fn send(
        &self,
        composition: &ICoreWebView2CompositionController,
        view: &ICoreWebView2,
        event: Pointer,
        scale: f32,
    ) -> windows::core::Result<()> {
        let (kind, position, modifiers) = match event {
            Pointer::Moved {
                position,
                modifiers,
                pressed,
            } => {
                if pressed.is_none() {
                    self.held.set(0);
                }
                (COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE, position, modifiers)
            }
            Pointer::Pressed {
                position,
                button,
                modifiers,
            } => {
                let Some(kind) = self.press(button, position, scale) else {
                    return Ok(());
                };
                self.held.set(self.held.get() | button_key(button).0);
                (kind, position, modifiers)
            }
            Pointer::Released {
                position,
                button,
                modifiers,
            } => {
                let kind = match button {
                    MouseButton::Left => COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP,
                    MouseButton::Right => COREWEBVIEW2_MOUSE_EVENT_KIND_RIGHT_BUTTON_UP,
                    MouseButton::Middle => COREWEBVIEW2_MOUSE_EVENT_KIND_MIDDLE_BUTTON_UP,
                    MouseButton::Navigate(_) => return Ok(()),
                };
                self.held.set(self.held.get() & !button_key(button).0);
                (kind, position, modifiers)
            }
            Pointer::Scrolled {
                position,
                delta,
                modifiers,
            } => return scroll(view, position, delta, modifiers),
            Pointer::Left => {
                return unsafe {
                    composition.SendMouseInput(
                        COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE,
                        COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
                        0,
                        POINT::default(),
                    )
                };
            }
        };
        let mut keys = self.held.get();
        if modifiers.shift {
            keys |= COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_SHIFT.0;
        }
        if modifiers.control {
            keys |= COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_CONTROL.0;
        }
        unsafe {
            composition.SendMouseInput(
                kind,
                COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS(keys),
                0,
                physical(position, scale),
            )
        }
    }

    fn press(
        &self,
        button: MouseButton,
        position: Point<Pixels>,
        scale: f32,
    ) -> Option<COREWEBVIEW2_MOUSE_EVENT_KIND> {
        match button {
            MouseButton::Left => {
                let limit = unsafe { GetSystemMetrics(SM_CXDOUBLECLK) };
                let time =
                    std::time::Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }));
                let at = physical(position, scale);
                let double = self.last_press.take().is_some_and(|(when, last, from)| {
                    let from = physical(from, scale);
                    last == button
                        && when.elapsed() <= time
                        && (from.x - at.x).abs() < limit
                        && (from.y - at.y).abs() < limit
                });
                if double {
                    return Some(COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOUBLE_CLICK);
                }
                self.last_press
                    .set(Some((Instant::now(), button, position)));
                Some(COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN)
            }
            MouseButton::Right => Some(COREWEBVIEW2_MOUSE_EVENT_KIND_RIGHT_BUTTON_DOWN),
            MouseButton::Middle => Some(COREWEBVIEW2_MOUSE_EVENT_KIND_MIDDLE_BUTTON_DOWN),
            MouseButton::Navigate(_) => None,
        }
    }
}

fn button_key(button: MouseButton) -> COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS {
    match button {
        MouseButton::Left => COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON,
        MouseButton::Right => COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_RIGHT_BUTTON,
        MouseButton::Middle => COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_MIDDLE_BUTTON,
        MouseButton::Navigate(_) => COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "Positions within a page fit in 32 bits"
)]
fn physical(position: Point<Pixels>, scale: f32) -> POINT {
    POINT {
        x: (f32::from(position.x) * scale).round() as i32,
        y: (f32::from(position.y) * scale).round() as i32,
    }
}

fn scroll(
    view: &ICoreWebView2,
    position: Point<Pixels>,
    delta: Point<Pixels>,
    modifiers: Modifiers,
) -> windows::core::Result<()> {
    let flags = [
        (modifiers.alt, 1),
        (modifiers.control, 2),
        (modifiers.platform, 4),
        (modifiers.shift, 8),
    ];
    let parameters: Value = json!({
        "type": "mouseWheel",
        "x": f32::from(position.x),
        "y": f32::from(position.y),
        "deltaX": -f32::from(delta.x),
        "deltaY": -f32::from(delta.y),
        "modifiers": flags.iter().filter(|(on, _)| *on).map(|(_, flag)| flag).sum::<i32>(),
    });
    unsafe {
        view.CallDevToolsProtocolMethod(
            &HSTRING::from("Input.dispatchMouseEvent"),
            &HSTRING::from(parameters.to_string()),
            None,
        )
    }
}

pub(super) fn cursor(id: u32) -> CursorStyle {
    let is = |cursor: PCWSTR| cursor.0 as usize == id as usize;
    if is(IDC_IBEAM) {
        CursorStyle::IBeam
    } else if is(IDC_HAND) {
        CursorStyle::PointingHand
    } else if is(IDC_CROSS) {
        CursorStyle::Crosshair
    } else if is(IDC_NO) {
        CursorStyle::OperationNotAllowed
    } else if is(IDC_SIZEWE) {
        CursorStyle::ResizeLeftRight
    } else if is(IDC_SIZENS) {
        CursorStyle::ResizeUpDown
    } else if is(IDC_SIZENWSE) {
        CursorStyle::ResizeUpLeftDownRight
    } else if is(IDC_SIZENESW) {
        CursorStyle::ResizeUpRightDownLeft
    } else {
        CursorStyle::Arrow
    }
}

pub(super) fn modifiers() -> Modifiers {
    let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(i32::from(key.0)) } < 0;
    Modifiers {
        control: down(VK_CONTROL),
        alt: down(VK_MENU),
        shift: down(VK_SHIFT),
        platform: down(VK_LWIN) || down(VK_RWIN),
        function: false,
    }
}

pub(super) fn keystroke(key: u32, scan_code: u32, mut modifiers: Modifiers) -> Option<Keystroke> {
    let virtual_key = VIRTUAL_KEY(u16::try_from(key).ok()?);
    if modifiers.control && modifiers.alt && types_a_character(key, scan_code) {
        return None;
    }
    let name = match virtual_key {
        VK_SPACE => "space",
        VK_BACK => "backspace",
        VK_RETURN => "enter",
        VK_TAB => "tab",
        VK_UP => "up",
        VK_DOWN => "down",
        VK_RIGHT => "right",
        VK_LEFT => "left",
        VK_HOME => "home",
        VK_END => "end",
        VK_PRIOR => "pageup",
        VK_NEXT => "pagedown",
        VK_ESCAPE => "escape",
        VK_INSERT => "insert",
        VK_DELETE => "delete",
        VK_APPS => "menu",
        _ => "",
    };
    let name = if !name.is_empty() {
        name.to_owned()
    } else if (VK_F1.0..=VK_F24.0).contains(&virtual_key.0) {
        format!("f{}", virtual_key.0 - VK_F1.0 + 1)
    } else if modifiers.shift && shifts_to_a_symbol(virtual_key) {
        modifiers.shift = false;
        shifted(key, scan_code)?
    } else {
        let code = unsafe { MapVirtualKeyW(key, MAPVK_VK_TO_CHAR) };
        char::from_u32(code & 0xFFFF)
            .filter(|_| code != 0)?
            .to_ascii_lowercase()
            .to_string()
    };
    Some(Keystroke {
        modifiers,
        key: name,
        key_char: None,
    })
}

fn types_a_character(key: u32, scan_code: u32) -> bool {
    let mut state = [0_u8; 256];
    if unsafe { GetKeyboardState(&mut state) }.is_err() {
        return false;
    }
    let mut buffer = [0_u16; 8];
    let length = unsafe { ToUnicode(key, scan_code, Some(&state), &mut buffer, 0x4) };
    length < 0
        || char::decode_utf16(buffer)
            .take(usize::from(length > 0))
            .any(|typed| typed.is_ok_and(|typed| !typed.is_control()))
}

fn shifts_to_a_symbol(key: VIRTUAL_KEY) -> bool {
    (u16::from(b'0')..=u16::from(b'9')).contains(&key.0)
        || (VK_OEM_1.0..=VK_OEM_3.0).contains(&key.0)
        || (VK_OEM_4.0..=VK_OEM_8.0).contains(&key.0)
        || [
            VK_OEM_PLUS,
            VK_OEM_COMMA,
            VK_OEM_MINUS,
            VK_OEM_PERIOD,
            VK_OEM_102,
        ]
        .contains(&key)
}

fn shifted(key: u32, scan_code: u32) -> Option<String> {
    let mut state = [0_u8; 256];
    state[usize::from(VK_SHIFT.0)] = 0x80;
    let mut buffer = [0_u16; 8];
    let length = unsafe { ToUnicode(key, scan_code, Some(&state), &mut buffer, 0x5) };
    let typed = buffer.get(..usize::try_from(length.unsigned_abs()).ok()?)?;
    String::from_utf16(typed)
        .ok()
        .filter(|typed| !typed.is_empty())
}
