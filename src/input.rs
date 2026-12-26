//! Petits accès à Windows : touches physiques, disposition, ouverture de fichiers.

use slint::winit_030::winit::keyboard::{KeyCode, PhysicalKey};
use std::path::Path;

/// Touches rangées par code HID, chaque ligne à partir du code indiqué.
#[rustfmt::skip]
const ORDER: [(u8, &[KeyCode]); 5] = {
    use KeyCode::*;
    [
        (0x04, &[KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP,
                 KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
                 Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
                 Enter, Escape, Backspace, Tab, Space, Minus, Equal, BracketLeft, BracketRight, Backslash]),
        (0x33, &[Semicolon, Quote, Backquote, Comma, Period, Slash, CapsLock,
                 F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
                 PrintScreen, ScrollLock, Pause, Insert, Home, PageUp, Delete, End, PageDown,
                 ArrowRight, ArrowLeft, ArrowDown, ArrowUp]),
        (0x64, &[IntlBackslash, ContextMenu]),
        (0x68, &[F13, F14, F15, F16, F17, F18, F19, F20, F21, F22, F23, F24]),
        (0xE0, &[ControlLeft, ShiftLeft, AltLeft, SuperLeft, ControlRight, ShiftRight, AltRight, SuperRight]),
    ]
};

/// Code HID d'une touche physique, indépendant de la disposition Windows.
pub fn usage(key: PhysicalKey) -> Option<u8> {
    let PhysicalKey::Code(c) = key else { return None };
    ORDER.iter().find_map(|(first, list)| list.iter().position(|k| *k == c).map(|i| first + i as u8))
}

/// Code matériel Windows d'une touche, avec 0xE0 devant pour les touches étendues.
#[cfg(windows)]
pub fn scancode(usage: u8) -> Option<u32> {
    use slint::winit_030::winit::platform::scancode::PhysicalKeyExtScancode;
    let key = ORDER.iter().find_map(|(first, list)| list.get(usage.checked_sub(*first)? as usize))?;
    PhysicalKey::Code(*key).to_scancode()
}

/// L'inverse de `scancode`.
#[cfg(windows)]
pub fn usage_of_scancode(scan: u32) -> Option<u8> {
    use slint::winit_030::winit::platform::scancode::PhysicalKeyExtScancode;
    usage(PhysicalKey::from_scancode(scan))
}

#[cfg(windows)]
pub fn windows_is_azerty() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
    // SAFETY : simple lecture de la disposition du fil courant.
    let layout = unsafe { GetKeyboardLayout(0) } as usize & 0xFFFF;
    layout == 0x040C || layout == 0x080C // France, Belgique
}

#[cfg(not(windows))]
pub fn windows_is_azerty() -> bool {
    true
}

pub fn open(path: &Path) {
    let program = if cfg!(windows) { "explorer" } else { "xdg-open" };
    let _ = std::process::Command::new(program).arg(path).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_keys_map_to_hid() {
        for (k, u) in [
            (KeyCode::KeyA, 0x04), (KeyCode::KeyZ, 0x1D), (KeyCode::Digit0, 0x27), (KeyCode::Backslash, 0x31),
            (KeyCode::Semicolon, 0x33), (KeyCode::CapsLock, 0x39), (KeyCode::F12, 0x45), (KeyCode::ArrowUp, 0x52),
            (KeyCode::IntlBackslash, 0x64), (KeyCode::F24, 0x73), (KeyCode::SuperRight, 0xE7),
        ] {
            assert_eq!(usage(PhysicalKey::Code(k)), Some(u), "{k:?}");
        }
    }
}
