//! Onglet Test : mesures de frappe et temps de réaction. Rien n'est enregistré sur le disque.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::time::{Duration, Instant};

/// En dessous, personne ne relâche puis rappuie : le contact a rebondi.
const BOUNCE: Duration = Duration::from_millis(20);
/// Deux touches plus proches que ça étaient dans le même message USB.
const SAME_REPORT: Duration = Duration::from_micros(300);
/// Nombre d'essais du test de réaction.
pub const TRIES: usize = 5;

#[derive(Default)]
pub struct Typing {
    pub down: HashMap<u8, Instant>,
    pub seen: BTreeSet<u8>,
    released: HashMap<u8, Instant>,
    last_event: Option<Instant>,
    recent: VecDeque<Instant>,
    pub most_held: usize,
    /// Meilleur nombre d'appuis en une seconde.
    pub peak: usize,
    /// Dernière touche relâchée et durée de l'appui.
    pub last: Option<(u8, Duration)>,
    pub shortest: Option<Duration>,
    pub closest: Option<Duration>,
    pub bounces: usize,
    pub bounced: Option<u8>,
}

impl Typing {
    /// Renvoie vrai pour un nouvel appui, faux pour un relâchement ou une répétition de Windows.
    pub fn key(&mut self, usage: u8, down: bool, at: Instant) -> bool {
        if down == self.down.contains_key(&usage) {
            return false;
        }
        if let Some(gap) = self.last_event.map(|t| at.saturating_duration_since(t)).filter(|g| *g > SAME_REPORT) {
            self.closest = Some(self.closest.map_or(gap, |c| c.min(gap)));
        }
        self.last_event = Some(at);
        if !down {
            let held = at.saturating_duration_since(self.down.remove(&usage).unwrap_or(at));
            self.last = Some((usage, held));
            self.shortest = Some(self.shortest.map_or(held, |s| s.min(held)));
            self.released.insert(usage, at);
            return false;
        }
        if self.released.get(&usage).is_some_and(|t| at.saturating_duration_since(*t) < BOUNCE) {
            self.bounces += 1;
            self.bounced = Some(usage);
        }
        self.down.insert(usage, at);
        self.seen.insert(usage);
        self.most_held = self.most_held.max(self.down.len());
        self.recent.push_back(at);
        while self.recent.front().is_some_and(|t| at.saturating_duration_since(*t) >= Duration::from_secs(1)) {
            self.recent.pop_front();
        }
        self.peak = self.peak.max(self.recent.len());
        true
    }

    /// La fenêtre n'est plus active : les relâchements ne seront pas vus.
    pub fn forget_held(&mut self) {
        self.down.clear();
        self.last_event = None;
    }
}

#[derive(Default, Clone, Copy, PartialEq)]
pub enum Phase {
    #[default]
    Idle,
    Wait,
    Go(Instant),
}

#[derive(Default)]
pub struct Reaction {
    pub phase: Phase,
    pub early: bool,
    pub times: Vec<Duration>,
}

impl Reaction {
    /// Appui pendant le test. Renvoie vrai s'il faut préparer un nouvel essai.
    pub fn press(&mut self, at: Instant) -> bool {
        match self.phase {
            Phase::Idle => return false,
            Phase::Wait => self.early = true,
            Phase::Go(start) => {
                self.early = false;
                self.times.push(at.saturating_duration_since(start));
            }
        }
        self.phase = if self.times.len() < TRIES { Phase::Wait } else { Phase::Idle };
        self.phase == Phase::Wait
    }
}

pub fn median(list: &[Duration]) -> Option<Duration> {
    let mut v = list.to_vec();
    v.sort();
    v.get(v.len() / 2).copied()
}

/// « 12,3 ms » sous 100 ms, « 215 ms » au-dessus.
pub fn ms(d: Duration) -> String {
    let v = d.as_secs_f32() * 1000.0;
    if v < 100.0 { format!("{v:.1} ms").replace('.', ",") } else { format!("{v:.0} ms") }
}

/// Attente entre 1,5 et 4 s, impossible à deviner.
pub fn random_wait() -> Duration {
    use std::hash::{BuildHasher, Hasher};
    let r = std::collections::hash_map::RandomState::new().build_hasher().finish();
    Duration::from_millis(1500 + r % 2500)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    #[test]
    fn typing_numbers() {
        let (t, mut b) = (Instant::now(), Typing::default());
        assert!(b.key(4, true, at(t, 0)));
        assert!(!b.key(4, true, at(t, 30))); // répétition de Windows
        assert!(b.key(5, true, at(t, 40)));
        b.key(4, false, at(t, 60));
        b.key(5, false, at(t, 200));
        assert_eq!((b.most_held, b.seen.len(), b.peak, b.bounces), (2, 2, 2, 0));
        assert_eq!(b.last, Some((5, Duration::from_millis(160))));
        assert_eq!(b.shortest, Some(Duration::from_millis(60)));
        assert_eq!(b.closest, Some(Duration::from_millis(20)));
        assert!(b.key(5, true, at(t, 208))); // 8 ms après : rebond
        assert_eq!((b.bounces, b.bounced), (1, Some(5)));
        b.key(4, true, at(t, 1500));
        assert_eq!(b.peak, 3); // la fenêtre d'une seconde a glissé
    }

    #[test]
    fn reaction_rounds() {
        let (t, mut r) = (Instant::now(), Reaction { phase: Phase::Wait, ..Default::default() });
        assert!(r.press(t) && r.early && r.times.is_empty());
        for i in 1..=TRIES as u64 {
            r.phase = Phase::Go(t);
            assert_eq!(r.press(at(t, i * 100)), i < TRIES as u64);
        }
        assert!(r.phase == Phase::Idle && !r.early);
        assert_eq!(median(&r.times), Some(Duration::from_millis(300)));
        assert!(!r.press(t));
    }

    #[test]
    fn display() {
        assert_eq!(ms(Duration::from_micros(8340)), "8,3 ms");
        assert_eq!(ms(Duration::from_millis(215)), "215 ms");
        assert_eq!(median(&[]), None);
        assert!((1500..4000).contains(&random_wait().as_millis()));
    }
}
