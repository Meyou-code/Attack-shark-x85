//! Disposition du X85 et noms des touches.

pub struct Key {
    pub legend: &'static str,
    pub usage: u8,
    /// Numéro interne du clavier, commun aux LED et aux touches.
    pub id: u8,
    pub row: u8,
    /// Position et largeur, en unités de touche.
    pub x: f32,
    pub w: f32,
}

const fn k(legend: &'static str, usage: u8, id: u8, row: u8, x: f32, w: f32) -> Key {
    Key { legend, usage, id, row, x, w }
}

pub const BOARD_W: f32 = 16.0;
pub const FN_KEY: u8 = 96;

/// La molette, à droite de Suppr : tourner à gauche, appuyer, tourner à droite.
pub const KNOB_PARTS: [&str; 3] = ["Molette ⟲", "Molette (appui)", "Molette ⟳"];

/// Gestes de la molette lus par Windows : des numéros que le clavier n'utilise pas.
pub const KNOB_PC: u8 = 200;

pub const LIGHT: [(i8, &str); 3] = [(1, "Luminosité +"), (-1, "Luminosité −"), (0, "Allumer / éteindre")];
#[cfg_attr(not(windows), allow(dead_code))]
pub const BRIGHTNESS_MAX: u8 = 5;

pub fn on_knob(x: f32, y: f32) -> bool {
    (15.0..16.0).contains(&x) && (0.0..1.0).contains(&y)
}

/// La rangée F est un peu détachée du reste.
pub fn row_y(row: u8) -> f32 {
    row as f32 + if row > 0 { 0.24 } else { 0.0 }
}

#[rustfmt::skip]
pub const KEYS: [Key; 81] = [
    k("Esc", 0x29, 1, 0, 0.00, 1.00),
    k("F1", 0x3A, 2, 0, 1.26, 1.00),
    k("F2", 0x3B, 3, 0, 2.26, 1.00),
    k("F3", 0x3C, 4, 0, 3.26, 1.00),
    k("F4", 0x3D, 5, 0, 4.26, 1.00),
    k("F5", 0x3E, 6, 0, 5.50, 1.00),
    k("F6", 0x3F, 7, 0, 6.50, 1.00),
    k("F7", 0x40, 8, 0, 7.50, 1.00),
    k("F8", 0x41, 9, 0, 8.50, 1.00),
    k("F9", 0x42, 10, 0, 9.74, 1.00),
    k("F10", 0x43, 11, 0, 10.74, 1.00),
    k("F11", 0x44, 12, 0, 11.74, 1.00),
    k("F12", 0x45, 13, 0, 12.74, 1.00),
    k("Del", 0x4C, 119, 0, 14.00, 1.00),
    k("`", 0x35, 19, 1, 0.00, 1.00),
    k("1", 0x1E, 20, 1, 1.00, 1.00),
    k("2", 0x1F, 21, 1, 2.00, 1.00),
    k("3", 0x20, 22, 1, 3.00, 1.00),
    k("4", 0x21, 23, 1, 4.00, 1.00),
    k("5", 0x22, 24, 1, 5.00, 1.00),
    k("6", 0x23, 25, 1, 6.00, 1.00),
    k("7", 0x24, 26, 1, 7.00, 1.00),
    k("8", 0x25, 27, 1, 8.00, 1.00),
    k("9", 0x26, 28, 1, 9.00, 1.00),
    k("0", 0x27, 29, 1, 10.00, 1.00),
    k("-", 0x2D, 30, 1, 11.00, 1.00),
    k("=", 0x2E, 31, 1, 12.00, 1.00),
    k("Bksp", 0x2A, 103, 1, 13.00, 2.00),
    k("Home", 0x4A, 117, 1, 15.00, 1.00),
    k("Tab", 0x2B, 37, 2, 0.00, 1.50),
    k("Q", 0x14, 38, 2, 1.50, 1.00),
    k("W", 0x1A, 39, 2, 2.50, 1.00),
    k("E", 0x08, 40, 2, 3.50, 1.00),
    k("R", 0x15, 41, 2, 4.50, 1.00),
    k("T", 0x17, 42, 2, 5.50, 1.00),
    k("Y", 0x1C, 43, 2, 6.50, 1.00),
    k("U", 0x18, 44, 2, 7.50, 1.00),
    k("I", 0x0C, 45, 2, 8.50, 1.00),
    k("O", 0x12, 46, 2, 9.50, 1.00),
    k("P", 0x13, 47, 2, 10.50, 1.00),
    k("[", 0x2F, 48, 2, 11.50, 1.00),
    k("]", 0x30, 49, 2, 12.50, 1.00),
    k("\\", 0x31, 67, 2, 13.50, 1.50),
    k("End", 0x4D, 120, 2, 15.00, 1.00),
    k("Caps", 0x39, 55, 3, 0.00, 1.74),
    k("A", 0x04, 56, 3, 1.74, 1.00),
    k("S", 0x16, 57, 3, 2.74, 1.00),
    k("D", 0x07, 58, 3, 3.74, 1.00),
    k("F", 0x09, 59, 3, 4.74, 1.00),
    k("G", 0x0A, 60, 3, 5.74, 1.00),
    k("H", 0x0B, 61, 3, 6.74, 1.00),
    k("J", 0x0D, 62, 3, 7.74, 1.00),
    k("K", 0x0E, 63, 3, 8.74, 1.00),
    k("L", 0x0F, 64, 3, 9.74, 1.00),
    k(";", 0x33, 65, 3, 10.74, 1.00),
    k("'", 0x34, 66, 3, 11.74, 1.00),
    k("Enter", 0x28, 85, 3, 12.74, 2.26),
    k("PgUp", 0x4B, 118, 3, 15.00, 1.00),
    k("Shift", 0xE1, 73, 4, 0.00, 2.26),
    k("Z", 0x1D, 74, 4, 2.26, 1.00),
    k("X", 0x1B, 75, 4, 3.26, 1.00),
    k("C", 0x06, 76, 4, 4.26, 1.00),
    k("V", 0x19, 77, 4, 5.26, 1.00),
    k("B", 0x05, 78, 4, 6.26, 1.00),
    k("N", 0x11, 79, 4, 7.26, 1.00),
    k("M", 0x10, 80, 4, 8.26, 1.00),
    k(",", 0x36, 81, 4, 9.26, 1.00),
    k(".", 0x37, 82, 4, 10.26, 1.00),
    k("/", 0x38, 83, 4, 11.26, 1.00),
    k("Shift", 0xE5, 84, 4, 12.26, 1.74),
    k("↑", 0x52, 101, 4, 14.00, 1.00),
    k("PgDn", 0x4E, 121, 4, 15.00, 1.00),
    k("Ctrl", 0xE0, 91, 5, 0.00, 1.26),
    k("Win", 0xE3, 92, 5, 1.26, 1.26),
    k("Alt", 0xE2, 93, 5, 2.50, 1.26),
    k("Space", 0x2C, 94, 5, 3.74, 6.26),
    k("Fn", 0x00, 96, 5, 10.00, 1.26),
    k("Ctrl", 0xE4, 98, 5, 11.26, 1.26),
    k("←", 0x50, 99, 5, 13.00, 1.00),
    k("↓", 0x51, 100, 5, 14.00, 1.00),
    k("→", 0x4F, 102, 5, 15.00, 1.00),];

pub fn key(id: u8) -> Option<&'static Key> {
    KEYS.iter().find(|k| k.id == id)
}

/// Touche sous le point (x, y), en unités de touche.
pub fn hit(x: f32, y: f32) -> Option<&'static Key> {
    KEYS.iter().find(|k| x >= k.x && x < k.x + k.w && y >= row_y(k.row) && y < row_y(k.row) + 1.0)
}

/// Pour trouver la molette, chaque emplacement libre reçoit une combinaison unique
/// (F13 à F24, avec ou sans Ctrl/Maj/Alt). Celle qui arrive désigne l'emplacement.
pub fn knob_probe() -> Vec<(u8, [u8; 4])> {
    (1..143u8)
        .filter(|id| key(*id).is_none())
        .enumerate()
        .map(|(n, id)| (id, [2, (n / 12) as u8, 0x68 + (n % 12) as u8, 0]))
        .collect()
}

/// Touches proposées pour un remap : les lettres de A à Z d'abord, puis le reste.
pub fn assignable(azerty: bool) -> Vec<u8> {
    let mut v: Vec<u8> =
        (0x04..=0x31).chain(0x33..=0x52).chain([0x64, 0x65]).chain(0x68..=0x73).chain(0xE0..=0xE7).collect();
    v.sort_by_key(|u| {
        let name = usage_name(*u, azerty);
        let letter = name.len() == 1 && name.as_bytes()[0].is_ascii_uppercase();
        if letter { name.as_bytes()[0] } else { u8::MAX }
    });
    v
}

/// Nom de ce que la touche écrit sous Windows, selon la disposition choisie dans Windows.
pub fn usage_name(u: u8, azerty: bool) -> String {
    if azerty {
        let fr = match u {
            0x04 => "Q", 0x14 => "A", 0x1A => "Z", 0x1D => "W", 0x10 => ",", 0x33 => "M",
            0x36 => ";", 0x37 => ":", 0x38 => "!", 0x34 => "ù", 0x2F => "^", 0x30 => "$",
            0x31 => "*", 0x35 => "²", 0x2D => ")", 0x2E => "=",
            0x1E => "1 &", 0x1F => "2 é", 0x20 => "3 \"", 0x21 => "4 '", 0x22 => "5 (",
            0x23 => "6 -", 0x24 => "7 è", 0x25 => "8 _", 0x26 => "9 ç", 0x27 => "0 à",
            _ => "",
        };
        if !fr.is_empty() {
            return fr.into();
        }
    }
    match u {
        0x04..=0x1D => ((b'A' + u - 0x04) as char).to_string(),
        0x1E..=0x26 => (u - 0x1D).to_string(),
        0x3A..=0x45 => format!("F{}", u - 0x39),
        0x68..=0x73 => format!("F{}", u - 0x68 + 13),
        _ => match u {
            0x27 => "0", 0x28 => "Entrée", 0x29 => "Échap", 0x2A => "Retour", 0x2B => "Tab",
            0x2C => "Espace", 0x2D => "-", 0x2E => "=", 0x2F => "[", 0x30 => "]", 0x31 => "\\",
            0x33 => ";", 0x34 => "'", 0x35 => "`", 0x36 => ",", 0x37 => ".", 0x38 => "/",
            0x39 => "Verr Maj", 0x46 => "Impr écr", 0x47 => "Défil", 0x48 => "Pause",
            0x49 => "Inser", 0x4A => "Début", 0x4B => "Page haut", 0x4C => "Suppr", 0x4D => "Fin",
            0x4E => "Page bas", 0x4F => "→", 0x50 => "←", 0x51 => "↓", 0x52 => "↑",
            0x64 => "<", 0x65 => "Menu", 0xE0 => "Ctrl G", 0xE1 => "Maj G", 0xE2 => "Alt",
            0xE3 => "Win G", 0xE4 => "Ctrl D", 0xE5 => "Maj D", 0xE6 => "Alt Gr", 0xE7 => "Win D",
            _ => "?",
        }
        .into(),
    }
}

pub const MEDIA: [(u16, &str); 14] = [
    (0xCD, "Lecture / Pause"), (0xB6, "Piste préc."), (0xB5, "Piste suiv."), (0xB7, "Stop"),
    (0xE9, "Volume +"), (0xEA, "Volume −"), (0xE2, "Muet"),
    (0x192, "Calculatrice"), (0x18A, "E-mail"), (0x223, "Navigateur"), (0x221, "Recherche web"),
    (0x224, "Page préc."), (0x225, "Page suiv."), (0x227, "Actualiser"),
];

/// (type, valeur) : 1 = bouton, 3 = molette.
pub const MOUSE: [(u8, u8, &str); 7] = [
    (1, 0x01, "Clic gauche"), (1, 0x02, "Clic droit"), (1, 0x04, "Clic molette"),
    (1, 0x08, "Précédent"), (1, 0x10, "Suivant"), (3, 0x01, "Molette ↑"), (3, 0xFF, "Molette ↓"),
];

/// Thèmes prêts à peindre. Le premier part de la couleur du pinceau.
pub const THEMES: [&str; 8] = ["Dégradé perso", "Néon", "Feu", "Océan", "Coucher de soleil", "Forêt", "Noël", "FPS"];

/// Couleur d'une touche dans un thème.
pub fn theme(index: usize, k: &Key, brush: [u8; 3], brush_end: [u8; 3]) -> [u8; 3] {
    let stops: &[[u8; 3]] = match index {
        0 => &[brush, brush_end],
        1 => &[[255, 0, 170], [120, 0, 255], [0, 220, 255]],
        2 => &[[255, 0, 0], [255, 90, 0], [255, 200, 0]],
        3 => &[[0, 20, 160], [0, 110, 255], [0, 255, 220]],
        4 => &[[90, 0, 200], [255, 0, 110], [255, 120, 0]],
        5 => &[[0, 90, 20], [40, 220, 40], [190, 255, 0]],
        // Guirlande : rouge, vert, blanc en diagonale.
        6 => return [[255, 0, 0], [0, 200, 30], [255, 230, 190]][((k.x + 0.5) as usize + k.row as usize) % 3],
        // Déplacements, armes et actions bien visibles, le reste en veilleuse.
        _ => {
            return match k.usage {
                0x1A | 0x04 | 0x16 | 0x07 => [255, 30, 40],
                0x1E..=0x22 | 0x15 | 0x0A | 0x08 | 0x14 | 0x06 => [255, 190, 60],
                0xE0 | 0xE1 | 0x2C => [255, 255, 255],
                _ => [28, 6, 10],
            }
        }
    };
    let t = ((k.x + k.w / 2.0) / BOARD_W).clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let i = (t as usize).min(stops.len() - 2);
    std::array::from_fn(|c| {
        let (a, b) = (stops[i][c] as f32, stops[i + 1][c] as f32);
        (a + (b - a) * (t - i as f32)).round() as u8
    })
}

/// Bits de réglages d'un effet : 1 luminosité, 2 vitesse, 4 gauche/droite, 8 haut/bas, 16 couleur.
pub const COLOR: u8 = 16;

/// Effets du clavier et réglages que chacun accepte (table du logiciel officiel).
#[rustfmt::skip]
pub const EFFECTS: [(u8, &str, u8); 20] = [
    (1, "Fixe", 0x11), (7, "Respiration", 0x13), (8, "Spectre", 0x03), (6, "Coloré", 0x03),
    (11, "Vague", 0x17), (10, "Défilement", 0x1B), (12, "Rotation", 0x17), (16, "Flux", 0x17),
    (18, "Diagonale", 0x17), (9, "Vers l'extérieur", 0x13), (17, "Pulsation", 0x13), (19, "Navette", 0x13),
    (4, "Scintillement", 0x13), (5, "Pluie", 0x13), (2, "Touche allumée", 0x13), (3, "Touche éteinte", 0x13),
    (13, "Explosion", 0x13), (14, "Tir", 0x13), (15, "Ondulation", 0x13), (0, "Éteint", 0x00),
];

pub fn effect_caps(mode: u8) -> u8 {
    EFFECTS.iter().find(|e| e.0 == mode).map_or(0, |e| e.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_consistent() {
        let mut ids: Vec<_> = KEYS.iter().map(|k| k.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 81);
        for k in &KEYS {
            assert!(k.x + k.w <= BOARD_W + 0.01, "{}", k.legend);
            let found = hit(k.x + k.w / 2.0, row_y(k.row) + 0.5).unwrap();
            assert_eq!(found.id, k.id, "{} recouvre {}", found.legend, k.legend);
        }
    }

    #[test]
    fn themes_cover_the_board() {
        for i in 0..THEMES.len() {
            let mut colors: Vec<_> = KEYS.iter().map(|k| theme(i, k, [255, 0, 0], [0, 0, 255])).collect();
            assert!(colors.iter().all(|c| *c != [0; 3]), "{} éteint une touche", THEMES[i]);
            colors.sort();
            colors.dedup();
            assert!(colors.len() >= 3, "{}", THEMES[i]);
        }
    }

    #[test]
    fn probe_codes_are_unique() {
        let probe = knob_probe();
        assert_eq!(probe.len(), 142 - 81);
        let mut codes: Vec<_> = probe.iter().map(|p| p.1).collect();
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), probe.len());
        assert!(probe.iter().all(|(_, c)| c[1] < 8 && (0x68..=0x73).contains(&c[2])));
    }

    #[test]
    fn azerty_names_follow_windows() {
        assert_eq!(usage_name(0x14, true), "A");
        assert_eq!(usage_name(0x14, false), "Q");
        let names: Vec<_> = assignable(true).iter().map(|u| usage_name(*u, true)).collect();
        assert_eq!(names[..26].concat(), "ABCDEFGHIJKLMNOPQRSTUVWXYZ");
        assert!(!names.contains(&"?".to_string()));
    }
}
