//! Écoute précise du clavier pour l'onglet Test.
//!
//! L'heure est prise dès que Windows reçoit la touche, sur un fil à part : le dessin de la
//! fenêtre ne fausse pas la mesure. L'écoute n'existe que tant que l'onglet est ouvert.

use std::time::Instant;

pub type Sink = fn(u8, bool, Instant);

#[cfg(windows)]
pub use win::Listener;

#[cfg(windows)]
mod win {
    use super::*;
    use crate::input;
    use std::cell::Cell;
    use std::sync::mpsc::channel;
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    thread_local! {
        static SINK: Cell<Option<Sink>> = const { Cell::new(None) };
    }

    pub struct Listener(u32);

    impl Listener {
        pub fn start(sink: Sink) -> Option<Self> {
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                SINK.set(Some(sink));
                // SAFETY : le crochet est posé, servi et retiré par ce même fil.
                unsafe {
                    let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), std::ptr::null_mut(), 0);
                    let mut msg: MSG = std::mem::zeroed();
                    // Crée la file de messages avant de donner l'adresse du fil.
                    PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                    let _ = tx.send((!hook.is_null()).then(|| GetCurrentThreadId()));
                    if hook.is_null() {
                        return;
                    }
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
                    UnhookWindowsHookEx(hook);
                }
            });
            rx.recv().ok().flatten().map(Self)
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            // SAFETY : le fil existe jusqu'à ce qu'il reçoive ce message.
            unsafe { PostThreadMessageW(self.0, WM_QUIT, 0, 0) };
        }
    }

    unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let now = Instant::now();
        if code == HC_ACTION as i32 {
            // SAFETY : Windows garantit ce type pour WH_KEYBOARD_LL.
            let k = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
            // Windows marque Maj droite comme étendue, alors que son code ne l'est pas.
            let extended = k.flags & LLKHF_EXTENDED != 0 && k.scanCode != 0x36;
            let usage = input::usage_of_scancode(k.scanCode | if extended { 0xE000 } else { 0 });
            if let (Some(usage), Some(sink), 0) = (usage, SINK.get(), k.flags & LLKHF_INJECTED) {
                sink(usage, matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN), now);
            }
        }
        // SAFETY : la touche continue son chemin normalement.
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }
}

/// Hors Windows, `main.rs` se sert des touches reçues par la fenêtre.
#[cfg(not(windows))]
pub struct Listener;

#[cfg(not(windows))]
impl Listener {
    pub fn start(_: Sink) -> Option<Self> {
        None
    }
}
