//! Trames du clavier. Tout est vérifié contre le logiciel officiel (DeviceDriver.exe).
//!
//! - 2.4G (0C45:FEFE) : rapports de 32 octets, somme de contrôle dans le dernier,
//!   le clavier accuse réception en renvoyant les 3 premiers octets.
//! - Câble (0C45:8006) : « feature reports » de 64 octets, suivis de `04 02` puis `04 F0`.

pub const SLOTS: usize = 144;
pub const TABLE: usize = SLOTS * 4;
const CHUNK: usize = 28;
pub const MACRO_MAX: usize = 100;
const MACRO_BUFFER: usize = 0xE00;

pub type Report = [u8; 32];
pub type Page = [u8; 64];

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Effet intégré au clavier.
    Light { mode: u8, rgb: [u8; 3], rainbow: bool, brightness: u8, speed: u8, direction: u8 },
    /// Une couleur par touche : (index de LED, couleur).
    PerKey { colors: Vec<(u8, [u8; 3])>, brightness: u8 },
    /// Une couche complète : une touche absente garde sa fonction d'origine.
    Keymap { fn_layer: bool, slots: Vec<(u8, [u8; 4])> },
    /// Toute la bibliothèque de macros, dans l'ordre des numéros.
    Macros(Vec<Vec<MacroEvent>>),
    Settings { no_win: bool, no_alt_f4: bool, no_alt_tab: bool, sleep: u8, response: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MacroEvent {
    Key { usage: u8, down: bool },
    Mouse { button: u8, down: bool },
    Delay(u16),
}

fn seal(mut r: Report) -> Report {
    r[31] = r[..31].iter().fold(0u8, |s, b| s.wrapping_add(*b));
    r
}

/// Réveille le lien et demande la batterie. Réponse : `20 01 00 <pourcentage>`.
pub fn battery_query() -> Report {
    let mut r = [0; 32];
    r[0] = 0x20;
    r[1] = 0x01;
    seal(r)
}

/// Bloc de 12 octets commun au câble et au 2.4G.
fn light_body(op: &Op) -> [u8; 12] {
    let mut b = [0; 12];
    match *op {
        Op::Light { mode, rgb, rainbow, brightness, speed, direction } if mode != 0 => {
            b[0] = mode;
            b[1..4].copy_from_slice(&rgb);
            b[8] = rainbow as u8;
            b[9] = brightness.min(5);
            b[10] = speed.min(5);
            b[11] = direction.min(3);
        }
        Op::PerKey { brightness, .. } => {
            b[0] = 0x80;
            b[9] = brightness.min(5);
        }
        _ => {}
    }
    b
}

fn settings_body(op: &Op) -> [u8; 9] {
    let Op::Settings { no_win, no_alt_f4, no_alt_tab, sleep, response } = *op else { return [0; 9] };
    // L'octet 5 (bascule Fn) reste à 0, comme dans le logiciel officiel par défaut.
    [0, 1, no_win as u8, no_alt_f4 as u8, no_alt_tab as u8, 0, sleep.min(3), 0, response.clamp(1, 5)]
}

fn trailer(mut t: Vec<u8>) -> Vec<u8> {
    let n = t.len();
    t[n - 2] = 0xAA;
    t[n - 1] = 0x55;
    t
}

fn color_table(colors: &[(u8, [u8; 3])]) -> Vec<u8> {
    let mut t = vec![0; TABLE];
    for &(i, c) in colors.iter().filter(|(i, _)| (1..SLOTS as u8 - 1).contains(i)) {
        let o = i as usize * 4;
        t[o] = i;
        t[o + 1..o + 4].copy_from_slice(&c);
    }
    trailer(t)
}

fn key_table(slots: &[(u8, [u8; 4])]) -> Vec<u8> {
    let mut t = vec![0; TABLE];
    for (i, s) in slots.iter().filter(|(i, _)| (*i as usize) < SLOTS - 1) {
        t[*i as usize * 4..][..4].copy_from_slice(s);
    }
    trailer(t)
}

/// 100 adresses (u16) puis, pour chaque macro, un en-tête de 8 octets et 4 octets par événement.
pub fn macro_library(list: &[Vec<MacroEvent>]) -> Result<Vec<u8>, String> {
    if list.len() > MACRO_MAX {
        return Err("100 macros maximum".into());
    }
    let mut b = vec![0u8; MACRO_MAX * 4];
    for (i, events) in list.iter().enumerate() {
        if events.is_empty() {
            b[i * 4..i * 4 + 4].fill(0xFF);
            continue;
        }
        let at = b.len();
        b[i * 4..i * 4 + 2].copy_from_slice(&(at as u16).to_le_bytes());
        b.extend((events.len() as u16).to_le_bytes());
        b.extend([0; 6]);
        for e in events {
            b.extend(match *e {
                MacroEvent::Key { usage, down } => [0, 0, usage, if down { 0xB0 } else { 0x30 }],
                MacroEvent::Mouse { button, down } => [0, 0, button, if down { 0x90 } else { 0x10 }],
                MacroEvent::Delay(ms) => {
                    let d = ms.max(10).to_le_bytes();
                    [d[0], d[1], 0, 0x50]
                }
            });
        }
        // Le logiciel officiel complète toujours avec une page : on garde la même marge.
        if b.len() + 128 > MACRO_BUFFER {
            return Err("Les macros ne tiennent plus dans la mémoire du clavier".into());
        }
    }
    Ok(b)
}

fn chunks(cmd: u8, data: &[u8]) -> Vec<Report> {
    data.chunks(CHUNK).enumerate().map(|(i, c)| chunk(cmd, i, c, c.len())).collect()
}

fn chunk(cmd: u8, index: usize, data: &[u8], len: usize) -> Report {
    let mut r = [0; 32];
    r[0] = cmd;
    r[1] = len as u8;
    r[2] = index as u8;
    r[3..3 + data.len()].copy_from_slice(data);
    seal(r)
}

/// Rapports 2.4G, à envoyer un par un en attendant l'accusé de réception.
pub fn wireless(op: &Op) -> Result<Vec<Report>, String> {
    let single = |cmd: u8, body: &[u8]| {
        let mut r = [0; 32];
        r[0] = cmd;
        r[1] = 0x10;
        r[3..3 + body.len()].copy_from_slice(body);
        r[17] = 0xAA;
        r[18] = 0x55;
        seal(r)
    };
    Ok(match op {
        Op::Light { .. } => vec![single(0x05, &light_body(op))],
        Op::PerKey { colors, .. } => {
            let mut v = vec![single(0x05, &light_body(op))];
            v.extend(chunks(0x14, &color_table(colors)));
            v
        }
        Op::Keymap { fn_layer, slots } => chunks(if *fn_layer { 0x12 } else { 0x10 }, &key_table(slots)),
        Op::Settings { .. } => vec![single(0x07, &settings_body(op))],
        Op::Macros(list) => {
            let mut b = macro_library(list)?;
            let (whole, tail) = (b.len() / CHUNK, b.len() % CHUNK);
            let count = whole + if tail == 0 { 1 } else { 2 };
            b.resize(count * CHUNK, 0);
            let b = trailer(b);
            // Le dernier rapport annonce le reste d'origine, pas 28.
            b.chunks(CHUNK)
                .enumerate()
                .map(|(i, c)| chunk(0x09, i, c, if i == count - 1 { tail } else { CHUNK }))
                .collect()
        }
    })
}

/// Paquets câble : (contenu, le clavier répond-il ?).
pub fn wired(op: &Op) -> Result<Vec<(Page, bool)>, String> {
    let head = |cmd: u8, b2: u8, pages: usize| {
        let mut p = [0; 64];
        p[0] = 0x04;
        p[1] = cmd;
        p[2] = b2;
        p[8] = pages as u8;
        p
    };
    let framed = |begin: u8, cmd: u8, b2: u8, data: &[u8], save: bool| {
        let mut v = vec![(head(begin, 0, 0), true), (head(cmd, b2, data.len() / 64), true)];
        v.extend(data.chunks(64).map(|c| (c.try_into().unwrap(), false)));
        v.push((head(0x02, 0, 0), true));
        if save {
            v.push((head(0xF0, 0, 0), false));
        }
        v
    };
    let light = || {
        let mut d = [0; 64];
        d[..12].copy_from_slice(&light_body(op));
        d[14] = 0xAA;
        d[15] = 0x55;
        framed(0x18, 0x13, 0, &d, true)
    };
    Ok(match op {
        Op::Light { .. } => light(),
        Op::PerKey { colors, .. } => {
            let mut v = light();
            v.extend(framed(0x18, 0x23, 0, &color_table(colors), true));
            v
        }
        Op::Keymap { fn_layer, slots } => {
            framed(0x18, if *fn_layer { 0x27 } else { 0x11 }, 0, &key_table(slots), true)
        }
        Op::Settings { .. } => {
            let mut d = vec![0; 64];
            d[..9].copy_from_slice(&settings_body(op));
            framed(0x18, 0x17, 1, &trailer(d), false)
        }
        Op::Macros(list) => {
            let mut b = macro_library(list)?;
            let pages = b.len() / 64 + if b.len() % 64 == 0 { 1 } else { 2 };
            b.resize(pages * 64, 0);
            framed(0x19, 0x15, 0, &trailer(b), false)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(r: &Report) {
        assert_eq!(r[31], r[..31].iter().fold(0u8, |s, b| s.wrapping_add(*b)));
    }

    #[test]
    fn battery_frame() {
        let r = battery_query();
        assert_eq!((r[0], r[1], r[31]), (0x20, 0x01, 0x21));
    }

    #[test]
    fn wireless_light_matches_vendor_layout() {
        let op = Op::Light { mode: 1, rgb: [255, 0, 16], rainbow: true, brightness: 5, speed: 3, direction: 2 };
        let r = wireless(&op).unwrap()[0];
        assert_eq!(&r[..19], &[5, 0x10, 0, 1, 255, 0, 16, 0, 0, 0, 0, 1, 5, 3, 2, 0, 0, 0xAA, 0x55]);
        check(&r);
    }

    #[test]
    fn light_off_sends_only_zeroes() {
        let op = Op::Light { mode: 0, rgb: [9; 3], rainbow: true, brightness: 5, speed: 3, direction: 0 };
        assert!(wireless(&op).unwrap()[0][3..17].iter().all(|b| *b == 0));
    }

    #[test]
    fn wireless_per_key_is_mode_then_21_chunks() {
        let v = wireless(&Op::PerKey { colors: vec![(1, [1, 2, 3]), (121, [4, 5, 6])], brightness: 4 }).unwrap();
        assert_eq!(v.len(), 22);
        assert_eq!((v[0][3], v[0][12]), (0x80, 4));
        assert_eq!(&v[1][..11], &[0x14, 28, 0, 0, 0, 0, 0, 1, 1, 2, 3]);
        // LED 121 → octet 484 → bloc 17, position 8
        assert_eq!(&v[18][11..15], &[121, 4, 5, 6]);
        let last = v[21];
        assert_eq!((last[1], last[2], last[17], last[18]), (16, 20, 0xAA, 0x55));
        v.iter().for_each(check);
    }

    #[test]
    fn wireless_keymap_layers() {
        let slots = vec![(55, [2, 1, 0, 0])];
        let base = wireless(&Op::Keymap { fn_layer: false, slots: slots.clone() }).unwrap();
        let fnl = wireless(&Op::Keymap { fn_layer: true, slots }).unwrap();
        assert_eq!((base.len(), base[0][0], fnl[0][0]), (21, 0x10, 0x12));
        assert_eq!(&base[7][27..31], &[2, 1, 0, 0]); // octet 220 = bloc 7, position 24
    }

    #[test]
    fn wireless_settings() {
        let op = Op::Settings { no_win: true, no_alt_f4: false, no_alt_tab: true, sleep: 2, response: 1 };
        let r = wireless(&op).unwrap()[0];
        assert_eq!(&r[..19], &[7, 0x10, 0, 0, 1, 1, 0, 1, 0, 2, 0, 1, 0, 0, 0, 0, 0, 0xAA, 0x55]);
    }

    #[test]
    fn macro_library_layout() {
        let m = vec![
            vec![MacroEvent::Key { usage: 4, down: true }, MacroEvent::Delay(300), MacroEvent::Key { usage: 4, down: false }],
            vec![],
            vec![MacroEvent::Mouse { button: 1, down: true }, MacroEvent::Delay(1)],
        ];
        let b = macro_library(&m).unwrap();
        assert_eq!(&b[..12], &[0x90, 1, 0, 0, 255, 255, 255, 255, 0xA4, 1, 0, 0]);
        assert_eq!(&b[400..420], &[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0xB0, 0x2C, 1, 0, 0x50, 0, 0, 4, 0x30]);
        assert_eq!(&b[428..], &[0, 0, 1, 0x90, 10, 0, 0, 0x50]);
        let w = wireless(&Op::Macros(m)).unwrap(); // 436 octets = 15 blocs + reste 16
        assert_eq!(w.len(), 17);
        assert_eq!((w[16][0], w[16][1], w[16][29], w[16][30]), (9, 16, 0xAA, 0x55));
        w.iter().for_each(check);
    }

    #[test]
    fn macro_overflow_is_refused() {
        assert!(macro_library(&[vec![MacroEvent::Delay(10); 900]]).is_err());
        assert!(macro_library(&vec![vec![]; 101]).is_err());
    }

    #[test]
    fn wired_transactions() {
        let v = wired(&Op::Keymap { fn_layer: false, slots: vec![] }).unwrap();
        assert_eq!(v.len(), 2 + 9 + 2);
        assert_eq!((v[0].0[1], v[1].0[1], v[1].0[8], v[11].0[1], v[12].0[1]), (0x18, 0x11, 9, 0x02, 0xF0));
        assert_eq!(&v[10].0[62..], &[0xAA, 0x55]);
        let m = wired(&Op::Macros(vec![])).unwrap(); // 400 octets → 8 pages
        assert_eq!((m[0].0[1], m[1].0[1], m[1].0[8], m.len()), (0x19, 0x15, 8, 11));
        let l = wired(&Op::Light { mode: 7, rgb: [1, 2, 3], rainbow: false, brightness: 5, speed: 2, direction: 0 }).unwrap();
        assert_eq!(&l[2].0[..16], &[7, 1, 2, 3, 0, 0, 0, 0, 0, 5, 2, 0, 0, 0, 0xAA, 0x55]);
    }
}
