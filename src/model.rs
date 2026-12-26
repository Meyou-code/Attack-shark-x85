//! Profils, enregistrés dans un seul fichier JSON lisible.

use crate::keys;
use crate::protocol::{MacroEvent, Op};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lighting {
    /// Vrai : couleurs touche par touche. Faux : effet du clavier.
    pub per_key: bool,
    pub effect: u8,
    pub color: Color,
    pub rainbow: bool,
    pub brightness: u8,
    pub speed: u8,
    pub direction: u8,
    pub keys: BTreeMap<u8, Color>,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            per_key: false, effect: 11, color: Color([0xC8, 0xF5, 0x60]), rainbow: true,
            brightness: 5, speed: 3, direction: 0, keys: BTreeMap::new(),
        }
    }
}

/// Écrit « #RRGGBB » dans le fichier.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Color(pub [u8; 3]);

impl From<Color> for String {
    fn from(c: Color) -> String {
        format!("#{:02X}{:02X}{:02X}", c.0[0], c.0[1], c.0[2])
    }
}

impl TryFrom<String> for Color {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let h = s.trim().trim_start_matches('#');
        match u32::from_str_radix(h, 16) {
            Ok(v) if h.len() == 6 && h.is_ascii() => Ok(Color([(v >> 16) as u8, (v >> 8) as u8, v as u8])),
            _ => Err(format!("couleur invalide : {s}")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// `mods` : 1 Ctrl, 2 Maj, 4 Alt, 8 Win.
    Key { mods: u8, usage: u8 },
    Media(u16),
    Mouse { kind: u8, value: u8 },
    Macro { id: u32, mode: u8, count: u8 },
    /// Rétroéclairage, pour la molette lue par Windows : +1, -1, ou 0 pour allumer / éteindre.
    Light(i8),
    Disabled,
}

impl Action {
    fn encode(&self, macros: &[Macro]) -> Option<[u8; 4]> {
        Some(match *self {
            Action::Key { mods: 0, usage } if usage >= 0xE0 => [2, 1 << (usage & 7), 0, 0],
            Action::Key { mods, usage } => [2, mods, usage, 0],
            Action::Media(u) => [3, u as u8, (u >> 8) as u8, 0],
            Action::Mouse { kind, value } => [1, kind, value, 0],
            Action::Macro { id, mode, count } => {
                let index = macros.iter().position(|m| m.id == id)?;
                [6, index as u8, mode, if mode == 1 { count.max(1) } else { 0 }]
            }
            Action::Disabled => [5, 3, 0, 0],
            Action::Light(_) => return None,
        })
    }

    pub fn label(&self, macros: &[Macro], azerty: bool) -> String {
        match self {
            Action::Key { mods, usage } => {
                let mut s = String::new();
                for (bit, name) in [(1, "Ctrl+"), (2, "Maj+"), (4, "Alt+"), (8, "Win+")] {
                    if mods & bit != 0 {
                        s += name;
                    }
                }
                s + &keys::usage_name(*usage, azerty)
            }
            Action::Media(u) => keys::MEDIA.iter().find(|m| m.0 == *u).map_or("Média", |m| m.1).into(),
            Action::Mouse { kind, value } => {
                keys::MOUSE.iter().find(|m| (m.0, m.1) == (*kind, *value)).map_or("Souris", |m| m.2).into()
            }
            Action::Macro { id, .. } => macros.iter().find(|m| m.id == *id).map_or("Macro ?".into(), |m| m.name.clone()),
            Action::Disabled => "Désactivée".into(),
            Action::Light(s) => keys::LIGHT.iter().find(|l| l.0 == *s).map_or("Lumière", |l| l.1).into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    #[serde(default)]
    pub mouse: bool,
    /// Code HID de la touche, ou bouton de souris.
    pub code: u8,
    pub down: bool,
    /// Attente après l'événement, en millisecondes.
    pub wait: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Macro {
    pub id: u32,
    pub name: String,
    pub steps: Vec<Step>,
}

impl Macro {
    fn events(&self) -> Vec<MacroEvent> {
        let mut v = Vec::with_capacity(self.steps.len() * 2);
        for s in &self.steps {
            v.push(if s.mouse {
                MacroEvent::Mouse { button: s.code, down: s.down }
            } else {
                MacroEvent::Key { usage: s.code, down: s.down }
            });
            v.push(MacroEvent::Delay(s.wait));
        }
        v
    }

    /// Une touche jamais relâchée resterait enfoncée après la macro.
    pub fn is_balanced(&self) -> bool {
        let mut held = Vec::new();
        for s in &self.steps {
            let k = (s.mouse, s.code);
            if s.down {
                held.push(k);
            } else {
                held.retain(|h| *h != k);
            }
        }
        held.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub lighting: Lighting,
    pub base: BTreeMap<u8, Action>,
    pub fn_layer: BTreeMap<u8, Action>,
    pub macros: Vec<Macro>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: "Principal".into(), lighting: Lighting::default(),
            base: BTreeMap::new(), fn_layer: BTreeMap::new(), macros: Vec::new(),
        }
    }
}

impl Profile {
    pub fn light_op(&self) -> Op {
        let l = &self.lighting;
        if l.per_key {
            // Toutes les LED sont envoyées : celles sans couleur doivent s'éteindre.
            let colors = keys::KEYS.iter().map(|k| (k.id, l.keys.get(&k.id).map_or([0; 3], |c| c.0))).collect();
            Op::PerKey { colors, brightness: l.brightness }
        } else {
            Op::Light {
                mode: l.effect, rgb: l.color.0, rainbow: l.rainbow && keys::effect_caps(l.effect) & keys::COLOR != 0,
                brightness: l.brightness, speed: l.speed, direction: l.direction,
            }
        }
    }

    /// Les macros partent avant les touches qui s'en servent.
    pub fn key_ops(&self, with_macros: bool) -> Vec<Op> {
        let slots = |layer: &BTreeMap<u8, Action>| {
            layer.iter().filter(|(id, _)| **id < keys::KNOB_PC).filter_map(|(id, a)| Some((*id, a.encode(&self.macros)?))).collect()
        };
        let mut v = Vec::new();
        if with_macros {
            v.push(Op::Macros(self.macros.iter().map(Macro::events).collect()));
        }
        v.push(Op::Keymap { fn_layer: false, slots: slots(&self.base) });
        v.push(Op::Keymap { fn_layer: true, slots: slots(&self.fn_layer) });
        v
    }

    /// Actions jouées par Windows pour la molette : gauche, appui, droite.
    pub fn knob_actions(&self) -> [Option<&Action>; 3] {
        [0, 1, 2].map(|part| self.base.get(&(keys::KNOB_PC + part)))
    }

    pub fn layer(&self, fn_layer: bool) -> &BTreeMap<u8, Action> {
        if fn_layer { &self.fn_layer } else { &self.base }
    }

    pub fn layer_mut(&mut self, fn_layer: bool) -> &mut BTreeMap<u8, Action> {
        if fn_layer { &mut self.fn_layer } else { &mut self.base }
    }

    pub fn remove_macro(&mut self, id: u32) {
        self.macros.retain(|m| m.id != id);
        for layer in [&mut self.base, &mut self.fn_layer] {
            layer.retain(|_, a| !matches!(a, Action::Macro { id: i, .. } if *i == id));
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub active: usize,
    /// Disposition Windows, pour nommer les touches. Vide = détection automatique.
    pub azerty: Option<bool>,
    pub no_win: bool,
    pub no_alt_f4: bool,
    pub no_alt_tab: bool,
    /// 0 jamais, 1 = 1 min, 2 = 5 min, 3 = 30 min.
    pub sleep: u8,
    /// 1 le plus rapide, 5 le plus stable.
    pub response: u8,
    /// Emplacements internes de la molette (gauche, appui, droite), une fois détectés.
    /// `null` : ce geste passe par Windows (voir `knob.rs`).
    pub knob: Option<[Option<u8>; 3]>,
    pub profiles: Vec<Profile>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            active: 0, azerty: None, no_win: false, no_alt_f4: false, no_alt_tab: false,
            sleep: 2, response: 1, knob: None, profiles: vec![Profile::default()],
        }
    }
}

impl Config {
    pub fn folder() -> PathBuf {
        let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME"));
        base.map_or_else(|| PathBuf::from("."), PathBuf::from).join("x85")
    }

    /// Simple lecture, pour le programme de la molette. Ne touche jamais au fichier.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn read(dir: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(dir.join("config.json")).ok()?;
        serde_json::from_str::<Self>(&text).ok().filter(|c| c.active < c.profiles.len())
    }

    /// Un fichier illisible est mis de côté, jamais écrasé.
    pub fn load(dir: &Path) -> (Self, Option<String>) {
        let path = dir.join("config.json");
        let Ok(text) = std::fs::read_to_string(&path) else { return (Self::default(), None) };
        match serde_json::from_str::<Self>(&text) {
            Ok(mut c) => {
                if c.profiles.is_empty() {
                    c.profiles.push(Profile::default());
                }
                c.active = c.active.min(c.profiles.len() - 1);
                (c, None)
            }
            Err(e) => {
                let _ = std::fs::rename(&path, dir.join("config.illisible.json"));
                (Self::default(), Some(format!("config.json illisible, mis de côté : {e}")))
            }
        }
    }

    /// Écrit à côté puis remplace, pour ne jamais laisser un fichier à moitié écrit.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join("config.json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(tmp, dir.join("config.json"))
    }

    pub fn profile(&self) -> &Profile {
        &self.profiles[self.active]
    }

    pub fn profile_mut(&mut self) -> &mut Profile {
        &mut self.profiles[self.active]
    }

    pub fn settings_op(&self) -> Op {
        Op::Settings {
            no_win: self.no_win, no_alt_f4: self.no_alt_f4, no_alt_tab: self.no_alt_tab,
            sleep: self.sleep, response: self.response,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Config {
        let mut c = Config::default();
        let p = c.profile_mut();
        p.lighting.keys.insert(39, Color([1, 2, 255]));
        p.macros.push(Macro { id: 7, name: "GG".into(), steps: vec![Step { mouse: false, code: 10, down: true, wait: 20 }] });
        p.base.insert(55, Action::Key { mods: 0, usage: 0xE0 });
        p.base.insert(1, Action::Key { mods: 5, usage: 0x4C });
        p.base.insert(2, Action::Macro { id: 7, mode: 1, count: 3 });
        p.fn_layer.insert(3, Action::Media(0x192));
        p.fn_layer.insert(4, Action::Disabled);
        c
    }

    #[test]
    fn json_round_trip() {
        let dir = std::env::temp_dir().join(format!("x85-test-{}", std::process::id()));
        let c = sample();
        c.save(&dir).unwrap();
        assert!(std::fs::read_to_string(dir.join("config.json")).unwrap().contains("#0102FF"));
        assert_eq!(Config::load(&dir).0, c);
        std::fs::write(dir.join("config.json"), "{ cassé").unwrap();
        let (fallback, warning) = Config::load(&dir);
        assert_eq!(fallback, Config::default());
        assert!(warning.is_some() && dir.join("config.illisible.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn actions_encode_like_the_vendor() {
        let ops = sample().profile().key_ops(true);
        assert!(matches!(&ops[0], Op::Macros(m) if m[0].len() == 2));
        assert_eq!(ops[1], Op::Keymap { fn_layer: false, slots: vec![(1, [2, 5, 0x4C, 0]), (2, [6, 0, 1, 3]), (55, [2, 1, 0, 0])] });
        assert_eq!(ops[2], Op::Keymap { fn_layer: true, slots: vec![(3, [3, 0x92, 1, 0]), (4, [5, 3, 0, 0])] });
    }

    #[test]
    fn knob_actions_stay_on_the_pc() {
        let mut c = sample();
        let before = c.profile().key_ops(false);
        let p = c.profile_mut();
        p.base.insert(keys::KNOB_PC, Action::Light(-1));
        p.base.insert(keys::KNOB_PC + 2, Action::Media(0xCD));
        assert_eq!(p.key_ops(false), before);
        assert_eq!(p.knob_actions(), [Some(&Action::Light(-1)), None, Some(&Action::Media(0xCD))]);
        let text = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&text).unwrap(), c);
    }

    #[test]
    fn removing_a_macro_frees_its_keys() {
        let mut c = sample();
        assert!(!c.profile().macros[0].is_balanced());
        c.profile_mut().remove_macro(7);
        assert!(!c.profile().base.contains_key(&2) && c.profile().base.len() == 2);
    }

    #[test]
    fn per_key_sends_every_led() {
        let mut p = sample().profile().clone();
        p.lighting.per_key = true;
        assert!(matches!(p.light_op(), Op::PerKey { colors, .. } if colors.len() == 81 && colors.contains(&(39, [1, 2, 255]))));
    }
}
