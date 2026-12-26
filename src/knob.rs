//! La molette, lue par Windows quand le clavier ne la laisse pas remapper.
//!
//! En mode son, elle envoie Volume −, Muet et Volume +. `x85.exe --molette` tourne sans fenêtre,
//! intercepte ces trois touches et joue l'action choisie à la place. Il s'arrête tout seul dès
//! que le profil actif n'a plus d'action pour elle.

use crate::keys;

#[cfg_attr(not(windows), allow(dead_code))]
/// Nouvelle luminosité et niveau à retrouver en rallumant. `step` 0 = allumer / éteindre.
fn next_level(level: u8, memory: u8, step: i8) -> (u8, u8) {
    let new = match step {
        0 if level > 0 => 0,
        0 => memory.max(1),
        s => level.saturating_add_signed(s).min(keys::BRIGHTNESS_MAX),
    };
    (new, if new > 0 { new } else if level > 0 { level } else { memory })
}

/// Touche virtuelle Windows d'une fonction média.
#[cfg_attr(not(windows), allow(dead_code))]
fn media_vk(usage: u16) -> Option<u16> {
    Some(match usage {
        0xCD => 0xB3, 0xB6 => 0xB1, 0xB5 => 0xB0, 0xB7 => 0xB2,
        0xE9 => 0xAF, 0xEA => 0xAE, 0xE2 => 0xAD,
        0x192 => 0xB7, 0x18A => 0xB4, 0x223 => 0xAC, 0x221 => 0xAA,
        0x224 => 0xA6, 0x225 => 0xA7, 0x227 => 0xA8,
        _ => return None,
    })
}

/// Touches à enfoncer dans l'ordre, puis à relâcher dans l'autre sens.
#[cfg_attr(not(windows), allow(dead_code))]
fn chord(mods: u8, usage: u8) -> Vec<u8> {
    (0..4).filter(|bit| mods & (1 << bit) != 0).map(|bit| 0xE0 + bit).chain([usage]).collect()
}

#[cfg(windows)]
pub use win::{autostart, repair_autostart, running, serve, set_autostart, start};

#[cfg(windows)]
mod win {
    use super::*;
    use crate::device::{self, Event, Request};
    use crate::input;
    use crate::model::{Action, Config};
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, LPARAM, LRESULT, WPARAM,
    };
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
    };
    use windows_sys::Win32::System::Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    /// Marque nos propres touches, pour ne pas les intercepter à leur tour.
    const TAG: usize = 0x5838_3521;
    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const RUN_NAME: &str = "X85 molette";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// Gestes à intercepter : bit 0 gauche, 1 appui, 2 droite. Les autres passent normalement.
    static CAUGHT: AtomicU8 = AtomicU8::new(0);
    static TURNS: OnceLock<Sender<usize>> = OnceLock::new();

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    pub fn running() -> bool {
        // SAFETY : ouvre puis referme un mutex nommé.
        unsafe {
            let h = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, wide("x85-molette").as_ptr());
            !h.is_null() && CloseHandle(h) != 0
        }
    }

    pub fn start() -> std::io::Result<()> {
        std::process::Command::new(std::env::current_exe()?)
            .arg("--molette")
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map(|_| ())
    }

    /// Commande enregistrée dans le démarrage de Windows.
    fn autostart_command() -> Option<String> {
        let mut buf = [0u16; 1024];
        let mut bytes = size_of_val(&buf) as u32;
        // SAFETY : `bytes` donne la taille du tampon, Windows n'écrit pas au-delà.
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), wide(RUN_NAME).as_ptr(), RRF_RT_REG_SZ,
                std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut bytes,
            )
        };
        let text = &buf[..(bytes as usize / 2).saturating_sub(1).min(buf.len())];
        (code == 0).then(|| String::from_utf16_lossy(text))
    }

    fn own_command() -> Option<String> {
        Some(format!("\"{}\" --molette", std::env::current_exe().ok()?.display()))
    }

    pub fn autostart() -> bool {
        autostart_command().is_some()
    }

    /// Le programme a été déplacé ou renommé : le démarrage de Windows doit suivre.
    pub fn repair_autostart() {
        if autostart_command().is_some_and(|c| Some(c) != own_command()) {
            set_autostart(true);
        }
    }

    pub fn set_autostart(on: bool) -> bool {
        let (key, name) = (wide(RUN_KEY), wide(RUN_NAME));
        if !on {
            // SAFETY : chaînes terminées par zéro, vivantes pendant l'appel.
            return unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } == 0;
        }
        let Some(value) = own_command().map(|c| wide(&c)) else { return false };
        // SAFETY : la taille donnée est celle du tampon, en octets.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ,
                value.as_ptr().cast(), (value.len() * 2) as u32,
            ) == 0
        }
    }

    /// Boucle du programme sans fenêtre. Un seul tourne à la fois.
    pub fn serve(dir: &Path) {
        // SAFETY : le mutex reste ouvert jusqu'à la fin du programme.
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, wide("x85-molette").as_ptr());
            if h.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
                return;
            }
        }
        let (tx, rx) = channel();
        let _ = TURNS.set(tx);
        let dir = dir.to_path_buf();
        std::thread::spawn(move || {
            play_loop(&dir, rx);
            std::process::exit(0);
        });
        // SAFETY : le crochet vit sur ce fil, qui traite ses messages jusqu'au bout.
        unsafe {
            if SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), std::ptr::null_mut(), 0).is_null() {
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
        }
    }

    /// Doit rendre la main tout de suite : le travail se fait dans `play_loop`.
    unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        static MUTE_HELD: AtomicU8 = AtomicU8::new(0);
        if code == HC_ACTION as i32 {
            // SAFETY : Windows garantit ce type pour WH_KEYBOARD_LL.
            let k = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
            let part = match k.vkCode as u16 {
                VK_VOLUME_DOWN => Some(0),
                VK_VOLUME_MUTE => Some(1),
                VK_VOLUME_UP => Some(2),
                _ => None,
            };
            if let Some(part) = part.filter(|p| k.dwExtraInfo != TAG && CAUGHT.load(Ordering::Relaxed) & (1 << p) != 0) {
                let down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                // Un appui long ne compte qu'une fois.
                let repeat = part == 1 && MUTE_HELD.swap(down as u8, Ordering::Relaxed) == 1;
                if let Some(tx) = TURNS.get().filter(|_| down && !repeat) {
                    let _ = tx.send(part);
                }
                return 1;
            }
        }
        // SAFETY : transmet l'événement tel quel.
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }

    /// Joue les actions et relit la config quand elle change. Rend la main s'il n'y a plus rien à faire.
    fn play_loop(dir: &Path, rx: Receiver<usize>) {
        let path = dir.join("config.json");
        let stamp = || std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let Some(mut cfg) = Config::read(dir) else { return };
        let (mut seen, mut checked) = (stamp(), Instant::now());
        let mut light = Light::new(&cfg);
        loop {
            let actions = cfg.profile().knob_actions();
            let mask = (0..3).filter(|i| actions[*i].is_some()).fold(0, |m, i| m | 1 << i);
            CAUGHT.store(mask, Ordering::Relaxed);
            if mask == 0 {
                return;
            }
            match rx.recv_timeout(Duration::from_millis(if light.dirty { 120 } else { 1000 })) {
                Ok(part) => match actions[part] {
                    Some(Action::Light(step)) => light.turn(*step),
                    Some(a) => play(a),
                    None => {}
                },
                Err(RecvTimeoutError::Timeout) => light.flush(&cfg),
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if checked.elapsed() >= Duration::from_secs(1) {
                checked = Instant::now();
                let now = stamp();
                if now.is_some() && now != seen {
                    if let Some(new) = Config::read(dir) {
                        if new.profile().lighting != cfg.profile().lighting {
                            light.reset(&new);
                        }
                        (cfg, seen) = (new, now);
                    }
                }
            }
        }
    }

    /// Luminosité réglée à la molette. La connexion USB ne s'ouvre qu'au premier cran.
    struct Light {
        level: u8,
        memory: u8,
        dirty: bool,
        usb: Option<(Sender<Request>, Receiver<()>)>,
        busy: bool,
    }

    impl Light {
        fn new(cfg: &Config) -> Self {
            let level = cfg.profile().lighting.brightness;
            Self { level, memory: level, dirty: false, usb: None, busy: false }
        }

        fn reset(&mut self, cfg: &Config) {
            self.level = cfg.profile().lighting.brightness;
            self.memory = self.level;
            self.dirty = false;
        }

        fn turn(&mut self, step: i8) {
            (self.level, self.memory) = next_level(self.level, self.memory, step);
            self.dirty = true;
        }

        /// Un seul envoi à la fois : les crans donnés entre-temps partent ensemble au suivant.
        fn flush(&mut self, cfg: &Config) {
            if !self.dirty {
                return;
            }
            let (tx, done) = self.usb.get_or_insert_with(|| {
                let (tx, rx) = channel();
                let (sent, done) = channel();
                std::thread::spawn(move || {
                    device::run(rx, |e| {
                        if matches!(e, Event::Sent { .. }) {
                            let _ = sent.send(());
                        }
                    })
                });
                (tx, done)
            });
            if self.busy && done.try_recv().is_err() {
                return;
            }
            let mut profile = cfg.profile().clone();
            profile.lighting.brightness = self.level;
            self.busy = tx.send(Request::Send { ticket: 0, ops: vec![profile.light_op()] }).is_ok();
            self.dirty = false;
        }
    }

    fn key(vk: u16, scan: u16, flags: u32) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: TAG } },
        }
    }

    fn mouse(data: i32, flags: u32) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: data as _, dwFlags: flags, time: 0, dwExtraInfo: TAG },
            },
        }
    }

    fn play(action: &Action) {
        let mut list = Vec::new();
        match *action {
            Action::Key { mods, usage } => {
                let keys: Vec<INPUT> = chord(mods, usage)
                    .into_iter()
                    .filter_map(input::scancode)
                    .map(|s| key(0, s as u16 & 0xFF, KEYEVENTF_SCANCODE | if s > 0xFF { KEYEVENTF_EXTENDEDKEY } else { 0 }))
                    .collect();
                list.extend(keys.iter().copied());
                list.extend(keys.into_iter().rev().map(|mut k| {
                    // SAFETY : `key` a rempli la variante clavier.
                    unsafe { k.Anonymous.ki.dwFlags |= KEYEVENTF_KEYUP };
                    k
                }));
            }
            Action::Media(usage) => {
                if let Some(vk) = media_vk(usage) {
                    list.extend([key(vk, 0, KEYEVENTF_EXTENDEDKEY), key(vk, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP)]);
                }
            }
            Action::Mouse { kind: 3, value } => list.push(mouse(value as i8 as i32 * 120, MOUSEEVENTF_WHEEL)),
            Action::Mouse { value, .. } => {
                let (down, up, data) = match value {
                    1 => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
                    2 => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
                    4 => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
                    8 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 1),
                    _ => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 2),
                };
                list.extend([mouse(data, down), mouse(data, up)]);
            }
            // Désactivée : la touche est avalée, c'est tout. Les macros vivent dans le clavier.
            Action::Disabled | Action::Macro { .. } | Action::Light(_) => {}
        }
        if !list.is_empty() {
            // SAFETY : la longueur et la taille d'élément sont celles du tableau.
            unsafe { SendInput(list.len() as u32, list.as_ptr(), size_of::<INPUT>() as i32) };
        }
    }
}

/// Hors Windows, l'appli ne sert qu'à travailler sur l'interface.
#[cfg(not(windows))]
mod other {
    pub fn running() -> bool {
        true
    }
    pub fn start() -> std::io::Result<()> {
        Ok(())
    }
    pub fn autostart() -> bool {
        false
    }
    pub fn repair_autostart() {}
    pub fn set_autostart(_: bool) -> bool {
        false
    }
    pub fn serve(_: &std::path::Path) {}
}
#[cfg(not(windows))]
pub use other::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_steps_and_toggle() {
        assert_eq!(next_level(3, 3, 1), (4, 4));
        assert_eq!(next_level(5, 5, 1), (5, 5));
        assert_eq!(next_level(1, 1, -1), (0, 1)); // descendre jusqu'à éteindre
        assert_eq!(next_level(0, 1, -1), (0, 1));
        assert_eq!(next_level(4, 4, 0), (0, 4));
        assert_eq!(next_level(0, 4, 0), (4, 4));
        assert_eq!(next_level(0, 0, 0), (1, 1)); // éteint dans le profil : rallume au minimum
    }

    #[test]
    fn every_media_choice_exists_in_windows() {
        let mut vks: Vec<_> = keys::MEDIA.iter().map(|m| media_vk(m.0).unwrap()).collect();
        vks.sort();
        vks.dedup();
        assert_eq!(vks.len(), keys::MEDIA.len());
    }

    #[test]
    fn modifiers_come_first() {
        assert_eq!(chord(0b0101, 0x04), [0xE0, 0xE2, 0x04]);
        assert_eq!(chord(0, 0x04), [0x04]);
    }
}
