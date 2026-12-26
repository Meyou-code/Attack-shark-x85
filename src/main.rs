#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bench;
mod bluetooth;
mod device;
mod input;
mod keys;
mod knob;
mod listen;
mod model;
mod protocol;

use device::{Event, Link, Request};
use model::{Action, Color, Config, Lighting, Macro, Step};
use slint::winit_030::winit::keyboard::{Key as LogicalKey, NamedKey};
use slint::winit_030::{winit, EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};

slint::include_modules!();

const SWATCHES: [[u8; 3]; 8] = [
    [255, 255, 255], [255, 0, 0], [255, 110, 0], [255, 220, 0], [0, 255, 60], [0, 200, 255], [40, 60, 255], [200, 0, 255],
];

/// Ce qui a changé et doit partir vers le clavier.
#[derive(Clone, Copy, Default, PartialEq)]
struct Pending {
    light: bool,
    keys: bool,
    macros: bool,
    settings: bool,
}

struct State {
    cfg: Config,
    dir: PathBuf,
    tx: Sender<Request>,
    pending: Pending,
    tickets: HashMap<u64, Pending>,
    next_ticket: u64,
    hsv: (f32, f32, f32),
    fn_layer: bool,
    selected: Option<u8>,
    kind: i32,
    mods: u8,
    macro_mode: u8,
    macro_count: u8,
    capturing: bool,
    macro_id: Option<u32>,
    /// Instant du dernier événement pendant un enregistrement.
    recording: Option<Instant>,
    /// 0 gauche, 1 appui, 2 droite, quand la molette est choisie.
    knob_part: Option<usize>,
    detection: Option<Detection>,
    /// La molette démarre avec Windows.
    autostart: bool,
    undo: Vec<Config>,
    redo: Vec<Config>,
    last_edit: Option<Instant>,
    /// Présent quand l'onglet Test est ouvert.
    test: Option<Test>,
    /// Médianes de réaction de la session, avec le mode du clavier.
    reactions: Vec<(&'static str, Duration)>,
    latency: Latency,
    /// `None` tant que la première recherche n'a pas répondu.
    link: Option<Link>,
    /// Le clavier a déjà répondu : s'il se tait ensuite, il est sans doute en veille.
    link_seen: bool,
    ctrl: bool,
    focused: bool,
    keys: Rc<VecModel<KeyView>>,
}

#[derive(Default)]
struct Test {
    typing: bench::Typing,
    reaction: bench::Reaction,
    /// Sans écoute précise (hors Windows), la fenêtre donne les touches.
    listener: Option<listen::Listener>,
}

#[derive(Default)]
enum Latency {
    #[default]
    Never,
    Running,
    Done(Option<(Vec<Duration>, usize)>),
}

/// Modifications gardées pour « Annuler ».
const UNDO_MAX: usize = 100;

/// Recherche des emplacements de la molette. Les touches libres portent des codes de test.
struct Detection {
    ticket: u64,
    /// Les codes de test sont dans le clavier.
    armed: bool,
    step: usize,
    found: [Option<u8>; 3],
    /// Ctrl/Maj/Alt tenus par le code de test en cours.
    mods: u8,
    /// Dernière touche de volume vue : un cran de trop ne doit pas valider l'étape suivante.
    volume: Option<NamedKey>,
}

/// Pourcentage à partir duquel la batterie passe en alerte.
const BATTERY_LOW: u8 = 15;

/// Ordre des gestes demandés, en position dans `KNOB_PARTS`.
const KNOB_STEPS: [usize; 3] = [0, 2, 1];

struct Ctx {
    ui: slint::Weak<MainWindow>,
    st: RefCell<State>,
    /// Regroupe les envois automatiques et les sauvegardes quand un curseur bouge.
    send_timer: Timer,
    save_timer: Timer,
    reaction_timer: Timer,
    link_timer: Timer,
}

thread_local! {
    static CTX: RefCell<Option<Rc<Ctx>>> = const { RefCell::new(None) };
}

fn main() -> Result<(), slint::PlatformError> {
    let dir = Config::folder();
    if std::env::args().any(|a| a == "--molette") {
        knob::serve(&dir);
        return Ok(());
    }
    knob::repair_autostart();
    let ui = MainWindow::new()?;
    let (cfg, warning) = Config::load(&dir);

    let (tx, rx) = channel();
    let worker = std::thread::spawn(move || {
        device::run(rx, |e| {
            let _ = slint::invoke_from_event_loop(move || {
                CTX.with_borrow(|c| c.as_ref().map(Rc::clone)).inspect(|c| c.on_event(e));
            });
        })
    });

    let hsv = to_hsv(cfg.profile().lighting.color.0);
    let ctx = Rc::new(Ctx {
        ui: ui.as_weak(),
        st: RefCell::new(State {
            cfg, dir, tx, hsv,
            pending: Pending::default(), tickets: HashMap::new(), next_ticket: 0,
            fn_layer: false, selected: None, kind: 0, mods: 0, macro_mode: 0, macro_count: 2,
            capturing: false, macro_id: None, recording: None,
            knob_part: None, detection: None, autostart: knob::autostart(),
            undo: vec![], redo: vec![], last_edit: None, test: None, reactions: vec![],
            latency: Latency::Never, link: None, link_seen: false, ctrl: false, focused: true, keys: Rc::default(),
        }),
        send_timer: Timer::default(),
        save_timer: Timer::default(),
        reaction_timer: Timer::default(),
        link_timer: Timer::default(),
    });
    CTX.set(Some(ctx.clone()));

    let g = ui.global::<App>();
    g.set_keys(ctx.st.borrow().keys.clone().into());
    g.set_swatches(model(SWATCHES.iter().map(|c| slint_color(*c))));
    bind(&ui, &ctx);
    ctx.refresh();
    if let Some(w) = warning {
        ctx.say(&w, true);
    }

    let hook = ctx.clone();
    ui.window().on_winit_window_event(move |_, e| hook.on_window_event(e));

    // Le mode suit le clavier de près, mais seulement quand quelqu'un regarde la fenêtre.
    let c = ctx.clone();
    ctx.link_timer.start(TimerMode::Repeated, Duration::from_secs(5), move || {
        let st = c.st.borrow();
        if st.focused && st.detection.is_none() {
            let _ = st.tx.send(Request::Check);
        }
    });

    ui.run()?;
    ctx.stop_detection(false); // ne jamais laisser les codes de test dans le clavier
    ctx.save_now();
    // Laisse partir ce qui est déjà en route avant de quitter.
    let _ = ctx.st.borrow().tx.send(Request::Quit);
    let _ = worker.join();
    Ok(())
}

fn model<T: Clone + 'static>(it: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from_iter(it))
}

fn slint_color(c: [u8; 3]) -> slint::Color {
    slint::Color::from_rgb_u8(c[0], c[1], c[2])
}

fn to_hsv(c: [u8; 3]) -> (f32, f32, f32) {
    let h = slint_color(c).to_hsva();
    (h.hue, h.saturation, h.value)
}

fn from_hsv((h, s, v): (f32, f32, f32)) -> [u8; 3] {
    let c = slint::Color::from_hsva(h, s, v, 1.0).to_argb_u8();
    [c.red, c.green, c.blue]
}

/// Aperçu de la couleur d'une touche. Les effets animés sont montrés figés.
fn preview(l: &Lighting, k: &keys::Key) -> [u8; 3] {
    const OFF: [u8; 3] = [0x1A, 0x1C, 0x1F];
    let base = if l.per_key {
        l.keys.get(&k.id).map_or([0; 3], |c| c.0)
    } else {
        let caps = keys::effect_caps(l.effect);
        let colorful = caps != 0 && (caps & keys::COLOR == 0 || l.rainbow);
        match l.effect {
            0 => [0; 3],
            1 if colorful => from_hsv((90.0, 0.7, 1.0)),
            _ if colorful => from_hsv(((k.x + k.w / 2.0) / keys::BOARD_W * 340.0, 0.85, 1.0)),
            _ => l.color.0,
        }
    };
    let level = if l.brightness == 0 { 0.0 } else { 0.4 + 0.12 * l.brightness as f32 };
    let mut out = OFF;
    for i in 0..3 {
        out[i] = out[i].max((base[i] as f32 * level) as u8);
    }
    out
}

/// Faut-il ouvrir (`Some(true)`) ou fermer l'aide ? `None` : la laisser comme elle est.
fn help_for(changed: bool, link: Link, seen: bool) -> Option<bool> {
    match link {
        Link::Wireless | Link::Bluetooth | Link::Wired => Some(false),
        // Une mise en veille est normale : le texte en haut suffit.
        Link::Asleep if seen => None,
        Link::None | Link::Asleep => changed.then_some(true),
    }
}

fn help_text(link: Link) -> (&'static str, [&'static str; 4]) {
    match link {
        Link::Asleep => ("Le dongle est là, mais le clavier ne répond pas", [
            "Appuie sur une touche : il est peut-être en veille.",
            "Vérifie qu'il est allumé et en mode 2.4G.",
            "Branche le câble : la batterie est peut-être vide.",
            "Débranche puis rebranche le dongle, si possible sur un port du PC plutôt que sur un hub.",
        ]),
        _ => ("Clavier introuvable", [
            "En 2.4G : branche le dongle, allume le clavier et mets-le en mode 2.4G.",
            "En câble : essaie un autre câble ou un autre port. Certains câbles ne font que la charge.",
            "Ferme le logiciel officiel s'il est ouvert.",
            "Vérifie que c'est le bon X85 : Windows doit le voir sous l'identifiant 0C45. L'autre version n'est pas compatible.",
        ]),
    }
}

impl Ctx {
    fn app(&self, f: impl FnOnce(App)) {
        if let Some(ui) = self.ui.upgrade() {
            f(ui.global::<App>());
        }
    }

    fn say(&self, text: &str, warn: bool) {
        self.app(|g| {
            g.set_status(text.into());
            g.set_status_warn(warn);
        });
    }

    /// Modifie l'état, marque ce qui est à envoyer, puis redessine.
    fn edit(self: &Rc<Self>, f: impl FnOnce(&mut State)) {
        {
            let mut st = self.st.borrow_mut();
            let before = st.cfg.clone();
            f(&mut st);
            if st.cfg != before {
                // Un geste continu (curseur, pinceau) ne compte que pour une modification.
                let new_step = st.last_edit.map_or(true, |t| t.elapsed() > Duration::from_millis(700));
                if new_step || st.undo.is_empty() {
                    st.undo.push(before);
                    if st.undo.len() > UNDO_MAX {
                        st.undo.remove(0);
                    }
                }
                st.redo.clear();
                st.last_edit = Some(Instant::now());
            }
        }
        self.after_edit();
    }

    /// Revient en arrière (`back`) ou refait ce qui a été annulé.
    fn travel(self: &Rc<Self>, back: bool) {
        {
            let mut st = self.st.borrow_mut();
            if st.detection.is_some() || st.recording.is_some() {
                return;
            }
            let Some(target) = (if back { st.undo.pop() } else { st.redo.pop() }) else { return };
            let current = std::mem::replace(&mut st.cfg, target);
            let (a, b) = (current.profile(), st.cfg.profile());
            let changed = Pending {
                light: a.lighting != b.lighting,
                keys: a.base != b.base || a.fn_layer != b.fn_layer,
                macros: a.macros != b.macros,
                settings: current.settings_op() != st.cfg.settings_op(),
            };
            let p = &mut st.pending;
            p.light |= changed.light;
            p.keys |= changed.keys || changed.macros;
            p.macros |= changed.macros;
            p.settings |= changed.settings;
            if back { st.redo.push(current) } else { st.undo.push(current) }
            st.last_edit = None;
            st.hsv = to_hsv(st.cfg.profile().lighting.color.0);
            st.macro_id = st.macro_id.filter(|id| st.cfg.profile().macros.iter().any(|m| m.id == *id));
            match st.knob_part {
                Some(part) => select_knob(&mut st, part),
                None => load_selection(&mut st),
            }
        }
        self.after_edit();
        self.send_soon();
    }

    fn after_edit(self: &Rc<Self>) {
        self.refresh();
        let c = self.clone();
        self.save_timer.start(TimerMode::SingleShot, Duration::from_millis(600), move || c.save_now());
    }

    fn save_now(&self) {
        let st = self.st.borrow();
        if let Err(e) = st.cfg.save(&st.dir) {
            self.say(&format!("Sauvegarde impossible : {e}"), true);
        }
        // Celui qui tourne déjà relit la config tout seul.
        if st.cfg.profile().knob_actions().iter().any(|a| a.is_some()) && !knob::running() {
            if let Err(e) = knob::start() {
                self.say(&format!("La molette n'a pas pu démarrer : {e}"), true);
            }
        }
    }

    /// Effets et réglages : envoyés tout seuls, dès que la main s'arrête.
    fn send_soon(self: &Rc<Self>) {
        let c = self.clone();
        self.send_timer.start(TimerMode::SingleShot, Duration::from_millis(250), move || {
            let st = c.st.borrow();
            let auto = Pending {
                light: st.pending.light && !st.cfg.profile().lighting.per_key,
                settings: st.pending.settings,
                ..Default::default()
            };
            drop(st);
            c.send(auto);
        });
    }

    fn send(&self, what: Pending) {
        if what == Pending::default() {
            return;
        }
        let mut st = self.st.borrow_mut();
        let profile = st.cfg.profile();
        let mut ops = Vec::new();
        if what.keys || what.macros {
            ops.extend(profile.key_ops(what.macros));
        }
        if what.light {
            ops.push(profile.light_op());
        }
        if what.settings {
            ops.push(st.cfg.settings_op());
        }
        let p = &mut st.pending;
        p.light &= !what.light;
        p.keys &= !(what.keys || what.macros);
        p.macros &= !what.macros;
        p.settings &= !what.settings;
        st.next_ticket += 1;
        let ticket = st.next_ticket;
        st.tickets.insert(ticket, what);
        let alive = st.tx.send(Request::Send { ticket, ops }).is_ok();
        self.show_sending(&st);
        drop(st);
        if !alive {
            self.say("Le module USB s'est arrêté : relance le logiciel", true);
        }
    }

    fn send_all(&self) {
        let macros = {
            let st = self.st.borrow();
            st.pending.macros || !st.cfg.profile().macros.is_empty()
        };
        self.send(Pending { light: true, keys: true, macros, settings: false });
    }

    fn show_sending(&self, st: &State) {
        let p = st.pending;
        self.app(|g| {
            g.set_busy(!st.tickets.is_empty());
            g.set_pending(p != Pending::default());
        });
    }

    fn on_event(&self, e: Event) {
        match e {
            Event::Status { link, battery } => {
                let help = {
                    let mut st = self.st.borrow_mut();
                    let changed = st.link.replace(link) != Some(link);
                    let help = help_for(changed, link, st.link_seen);
                    st.link_seen |= !matches!(link, Link::None | Link::Asleep);
                    help
                };
                self.app(|g| {
                    if let Some(open) = help {
                        g.set_help_open(open);
                    }
                    let (title, tips) = help_text(link);
                    g.set_help_title(title.into());
                    g.set_help_tips(model(tips.iter().map(|t| SharedString::from(*t))));
                    g.set_link_mode(match link {
                        Link::None | Link::Asleep => 0,
                        Link::Wireless => 1,
                        Link::Bluetooth => 2,
                        Link::Wired => 3,
                    });
                    g.set_link(match link {
                        Link::None => "Clavier introuvable".into(),
                        Link::Asleep => "En veille".into(),
                        _ => "".into(),
                    });
                    g.set_battery_low(battery.is_some_and(|b| b <= BATTERY_LOW));
                    g.set_battery(battery.map_or(SharedString::new(), |b| {
                        slint::format!("{b} %{}", if b <= BATTERY_LOW { ", à charger" } else { "" })
                    }));
                });
            }
            Event::Latency(result) => {
                self.st.borrow_mut().latency = Latency::Done(result);
                self.refresh_test();
            }
            Event::Sent { ticket, result } => {
                let mut st = self.st.borrow_mut();
                let what = st.tickets.remove(&ticket).unwrap_or_default();
                if result.is_err() {
                    // Rien n'est perdu : ce qui n'est pas passé reste à envoyer.
                    st.pending.light |= what.light;
                    st.pending.keys |= what.keys;
                    st.pending.macros |= what.macros;
                    st.pending.settings |= what.settings;
                }
                self.show_sending(&st);
                let probing = st.detection.as_mut().filter(|d| d.ticket == ticket);
                if let Some(d) = probing {
                    d.armed = result.is_ok();
                    if result.is_err() {
                        st.detection = None;
                    }
                    drop(st);
                    self.refresh();
                    if let Err(e) = result {
                        self.say(&e, true);
                    }
                    return;
                }
                drop(st);
                match result {
                    Ok(()) => self.say("Enregistré dans le clavier", false),
                    Err(e) => self.say(&e, true),
                }
            }
            Event::Diagnosis(text) => {
                let path = self.st.borrow().dir.join("diagnostic.txt");
                let saved = std::fs::create_dir_all(path.parent().unwrap()).and_then(|_| std::fs::write(&path, text));
                match saved {
                    Ok(()) => {
                        self.say(&format!("Diagnostic écrit dans {}", path.display()), false);
                        input::open(&path);
                    }
                    Err(e) => self.say(&format!("Diagnostic impossible : {e}"), true),
                }
            }
        }
    }

    /// Capture d'une touche ou enregistrement d'une macro, fenêtre active uniquement.
    fn on_window_event(self: &Rc<Self>, e: &winit::event::WindowEvent) -> EventResult {
        use winit::event::WindowEvent;
        let (capturing, recording) = {
            let Ok(st) = self.st.try_borrow() else { return EventResult::Propagate };
            (st.capturing, st.recording)
        };
        let (detecting, testing) = {
            let Ok(mut st) = self.st.try_borrow_mut() else { return EventResult::Propagate };
            if let WindowEvent::Focused(f) = e {
                st.focused = *f;
                if *f {
                    let _ = st.tx.send(Request::Check);
                }
            }
            if let WindowEvent::ModifiersChanged(m) = e {
                st.ctrl = m.state().control_key() && !m.state().alt_key();
            }
            if let (WindowEvent::Focused(false), Some(t)) = (e, &mut st.test) {
                t.typing.forget_held();
            }
            (st.detection.is_some(), st.test.is_some())
        };
        if testing {
            if let WindowEvent::KeyboardInput { event, .. } = e {
                let precise = self.st.borrow().test.as_ref().is_some_and(|t| t.listener.is_some());
                if let (false, Some(usage)) = (precise, input::usage(event.physical_key)) {
                    self.on_test_key(usage, event.state.is_pressed(), Instant::now());
                }
                return EventResult::PreventDefault;
            }
            if matches!(e, WindowEvent::Focused(false)) {
                self.stop_reaction();
            }
        }
        match e {
            WindowEvent::KeyboardInput { event, .. } if detecting => {
                self.on_detection_key(event);
                EventResult::PreventDefault
            }
            WindowEvent::Focused(false) if recording.is_some() => {
                self.stop_recording();
                EventResult::Propagate
            }
            WindowEvent::KeyboardInput { event, .. } if capturing || recording.is_some() => {
                let Some(usage) = input::usage(event.physical_key) else { return EventResult::PreventDefault };
                if event.repeat {
                    return EventResult::PreventDefault;
                }
                let down = event.state.is_pressed();
                if let Some(last) = recording {
                    self.edit(|st| {
                        st.recording = Some(Instant::now());
                        st.pending.macros = true;
                        if let Some(m) = current_macro(st) {
                            // Relâcher une touche enfoncée avant l'enregistrement ne compte pas.
                            if !down && !m.steps.iter().any(|s| !s.mouse && s.code == usage) {
                                return;
                            }
                            if let Some(s) = m.steps.last_mut() {
                                s.wait = last.elapsed().as_millis().clamp(10, 60_000) as u16;
                            }
                            m.steps.push(Step { mouse: false, code: usage, down, wait: 20 });
                        }
                    });
                } else if down {
                    self.edit(|st| {
                        st.capturing = false;
                        assign(st, Some(Action::Key { mods: if usage >= 0xE0 { 0 } else { st.mods }, usage }));
                    });
                }
                EventResult::PreventDefault
            }
            WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() && self.st.borrow().ctrl => {
                let typing = self.ui.upgrade().is_some_and(|ui| ui.global::<Focus>().get_typing());
                match &event.logical_key {
                    LogicalKey::Character(c) if !typing && c.eq_ignore_ascii_case("z") => self.travel(true),
                    LogicalKey::Character(c) if !typing && c.eq_ignore_ascii_case("y") => self.travel(false),
                    _ => return EventResult::Propagate,
                }
                EventResult::PreventDefault
            }
            _ => EventResult::Propagate,
        }
    }

    // --- Onglet Test ---

    fn open_tab(self: &Rc<Self>, tab: i32) {
        self.reaction_timer.stop();
        let test = (tab == 4).then(|| Test { listener: listen::Listener::start(on_precise_key), ..Default::default() });
        let mut st = self.st.borrow_mut();
        st.capturing = false;
        st.test = test;
        drop(st);
        self.refresh();
    }

    fn on_test_key(self: &Rc<Self>, usage: u8, down: bool, at: Instant) {
        let again = {
            let mut guard = self.st.borrow_mut();
            let st = &mut *guard;
            let Some(t) = &mut st.test else { return };
            let running = t.reaction.phase != bench::Phase::Idle;
            let again = t.typing.key(usage, down, at) && t.reaction.press(at);
            if running && t.reaction.phase == bench::Phase::Idle {
                let mode = match st.link {
                    Some(Link::Wireless) => "2.4G",
                    Some(Link::Wired) => "filaire",
                    Some(Link::Bluetooth) => "Bluetooth",
                    _ => "autre",
                };
                st.reactions.extend(bench::median(&t.reaction.times).map(|m| (mode, m)));
            }
            again
        };
        if again {
            self.next_signal();
        }
        self.refresh_test();
    }

    fn start_reaction(self: &Rc<Self>) {
        if let Some(t) = &mut self.st.borrow_mut().test {
            t.reaction = bench::Reaction { phase: bench::Phase::Wait, ..Default::default() };
        }
        self.next_signal();
        self.refresh_test();
    }

    fn stop_reaction(self: &Rc<Self>) {
        self.reaction_timer.stop();
        if let Some(t) = &mut self.st.borrow_mut().test {
            if t.reaction.phase != bench::Phase::Idle {
                t.reaction = bench::Reaction::default();
            }
        }
        self.refresh_test();
    }

    /// Allume le signal après une attente au hasard.
    fn next_signal(self: &Rc<Self>) {
        let c = self.clone();
        self.reaction_timer.start(TimerMode::SingleShot, bench::random_wait(), move || {
            if let Some(t) = &mut c.st.borrow_mut().test {
                t.reaction.phase = bench::Phase::Go(Instant::now());
            }
            c.refresh_test();
        });
    }

    /// Redessine l'onglet Test seulement, pour rester rapide pendant la frappe.
    fn refresh_test(&self) {
        let st = self.st.borrow();
        let Some(t) = &st.test else { return };
        let (b, r) = (&t.typing, &t.reaction);
        let azerty = st.cfg.azerty.unwrap_or_else(input::windows_is_azerty);
        for (i, k) in keys::KEYS.iter().enumerate() {
            let Some(mut view) = st.keys.row_data(i) else { continue };
            let (held, seen) = (b.down.contains_key(&k.usage), b.seen.contains(&k.usage));
            if (view.held, view.seen) != (held, seen) {
                (view.held, view.seen) = (held, seen);
                st.keys.set_row_data(i, view);
            }
        }
        let stat = |name: &str, value: String| Stat { name: name.into(), value: value.into() };
        let time = |d: Option<Duration>| d.map_or("–".into(), bench::ms);
        // La touche Fn n'envoie rien à Windows.
        let found = keys::KEYS.iter().filter(|k| k.id != keys::FN_KEY && b.seen.contains(&k.usage)).count();
        let best = r.times.iter().min().copied();
        self.app(|g| {
            g.set_test_count(slint::format!("{found} / {} touches vues", keys::KEYS.len() - 1));
            g.set_test_stats(model([
                stat("Dernier appui", b.last.map_or("–".into(), |(u, d)| format!("{} · {}", keys::usage_name(u, azerty), bench::ms(d)))),
                stat("Appui le plus court", time(b.shortest)),
                stat("Plus petit écart entre deux signaux", time(b.closest)),
                stat("Record d'appuis en 1 seconde", b.peak.to_string()),
                stat("Touches tenues ensemble (max)", b.most_held.to_string()),
            ]));
            g.set_test_warning(match b.bounced {
                Some(u) => slint::format!(
                    "{} double frappe{} suspecte{} (dernière : {}). Si ça revient, monte le temps de réponse dans Réglages.",
                    b.bounces, if b.bounces > 1 { "s" } else { "" }, if b.bounces > 1 { "s" } else { "" }, keys::usage_name(u, azerty)
                ),
                None => "".into(),
            });
            let (phase, title, detail) = match r.phase {
                bench::Phase::Wait if r.early => (1, "Trop tôt !".into(), "Attends que le panneau s'allume.".into()),
                bench::Phase::Wait => (1, "Attends…".into(), "Appuie dès que le panneau s'allume.".into()),
                bench::Phase::Go(_) => (2, "Appuie !".into(), "N'importe quelle touche".into()),
                bench::Phase::Idle if r.times.is_empty() => (
                    0, "Temps de réaction".into(),
                    "5 essais : appuie sur une touche dès que ce panneau s'allume. Le temps compte ton réflexe, l'écran et le clavier.".into(),
                ),
                bench::Phase::Idle => (0, time(bench::median(&r.times)), format!("Médiane des 5 essais. Meilleur : {}.", time(best))),
            };
            g.set_reaction_phase(phase);
            g.set_reaction_title(title.into());
            g.set_reaction_detail(detail.into());
            g.set_reaction_times(model(r.times.iter().map(|d| SharedString::from(bench::ms(*d)))));
            let history: Vec<_> = st.reactions.iter().rev().take(4).map(|(m, d)| format!("{} ({m})", bench::ms(*d))).collect();
            g.set_reaction_history(if history.is_empty() { "".into() } else { slint::format!("Derniers résultats : {}", history.join(" · ")) });

            g.set_latency_busy(matches!(st.latency, Latency::Running));
            let done = match &st.latency {
                Latency::Done(Some((times, lost))) => Some((times, *lost)),
                _ => None,
            };
            g.set_latency_stats(model(done.iter().flat_map(|(times, lost)| [
                stat("Aller-retour médian", time(bench::median(times))),
                stat("Le plus rapide", time(times.iter().min().copied())),
                stat("Le plus lent", time(times.iter().max().copied())),
                stat("Sans réponse", format!("{lost} sur {}", times.len() + lost)),
            ])));
            g.set_latency_note(match &st.latency {
                Latency::Done(None) => "Mesure possible seulement en 2.4G, clavier allumé.",
                Latency::Done(_) => "Messages de réglage : un aller-retour n'est pas le délai d'une touche.",
                _ => "Envoie 50 petits messages au clavier et mesure le temps de réponse.",
            }.into());
        });
    }

    /// Envoie les codes de test, en gardant les remaps du profil.
    fn start_detection(self: &Rc<Self>) {
        let mut st = self.st.borrow_mut();
        if st.detection.is_some() {
            return;
        }
        let mut ops = st.cfg.profile().key_ops(false);
        let Some(protocol::Op::Keymap { slots, .. }) = ops.first_mut() else { return };
        slots.retain(|(id, _)| keys::key(*id).is_some());
        slots.extend(keys::knob_probe());
        ops.truncate(1);
        st.next_ticket += 1;
        let ticket = st.next_ticket;
        st.tickets.insert(ticket, Pending::default());
        st.detection =
            Some(Detection { ticket, armed: false, step: 0, found: [None; 3], mods: 0, volume: None });
        let _ = st.tx.send(Request::Send { ticket, ops });
        self.show_sending(&st);
        drop(st);
        self.refresh();
    }

    /// Remet les vraies touches. `keep` : garde ce qui a été trouvé.
    fn stop_detection(self: &Rc<Self>, keep: bool) {
        let Some(d) = self.st.borrow_mut().detection.take() else { return };
        self.edit(|st| {
            if keep {
                st.cfg.knob = Some(d.found);
                move_knob_actions(st);
                select_knob(st, st.knob_part.unwrap_or(0));
            }
        });
        self.send(Pending { keys: true, ..Default::default() });
    }

    /// Passe au geste suivant, ou termine.
    fn next_step(self: &Rc<Self>, slot: Option<u8>) {
        let done = {
            let mut st = self.st.borrow_mut();
            let Some(d) = st.detection.as_mut().filter(|d| d.armed) else { return };
            d.found[KNOB_STEPS[d.step]] = slot;
            d.step += 1;
            d.step == KNOB_STEPS.len()
        };
        if done {
            self.stop_detection(true);
        } else {
            self.refresh();
        }
    }

    fn on_detection_key(self: &Rc<Self>, e: &winit::event::KeyEvent) {
        let slot = {
            let mut st = self.st.borrow_mut();
            let Some(d) = st.detection.as_mut().filter(|d| d.armed) else { return };
            let down = e.state.is_pressed();
            if let LogicalKey::Named(
                k @ (NamedKey::AudioVolumeUp | NamedKey::AudioVolumeDown | NamedKey::AudioVolumeMute),
            ) = e.logical_key
            {
                // La molette fait encore le volume : ce geste ignore les codes de test.
                if !down || d.volume == Some(k) {
                    return;
                }
                d.volume = Some(k);
                None
            } else {
                match input::usage(e.physical_key) {
                    Some(u @ 0xE0..=0xE7) => {
                        let bit = 1 << (u & 3);
                        d.mods = if down { d.mods | bit } else { d.mods & !bit };
                        return;
                    }
                    Some(u @ 0x68..=0x73) if down => {
                        let hit = keys::knob_probe().into_iter().find(|(_, c)| c[1] == d.mods && c[2] == u);
                        match hit {
                            Some((id, _)) if !d.found.contains(&Some(id)) => Some(id),
                            _ => return,
                        }
                    }
                    _ => return,
                }
            }
        };
        self.next_step(slot);
    }

    fn stop_recording(self: &Rc<Self>) {
        self.edit(|st| {
            st.recording = None;
            // Relâche ce qui était encore enfoncé quand l'enregistrement s'est arrêté.
            if let Some(m) = current_macro(st) {
                let mut held: Vec<u8> = Vec::new();
                for s in m.steps.iter().filter(|s| !s.mouse) {
                    held.retain(|h| *h != s.code);
                    if s.down {
                        held.push(s.code);
                    }
                }
                m.steps.extend(held.into_iter().map(|code| Step { mouse: false, code, down: false, wait: 20 }));
            }
        });
    }

    fn refresh(&self) {
        let st = self.st.borrow();
        let cfg = &st.cfg;
        let (p, l) = (cfg.profile(), &cfg.profile().lighting);
        let azerty = cfg.azerty.unwrap_or_else(input::windows_is_azerty);
        let layer = p.layer(st.fn_layer);

        for (i, k) in keys::KEYS.iter().enumerate() {
            let view = KeyView {
                x: k.x, y: keys::row_y(k.row), w: k.w,
                legend: k.legend.into(),
                remap: layer.get(&k.id).map_or(SharedString::new(), |a| a.label(&p.macros, azerty).into()),
                color: slint_color(preview(l, k)),
                selected: st.selected == Some(k.id),
                held: false, seen: false,
            };
            if i >= st.keys.row_count() {
                st.keys.push(view);
            } else if st.keys.row_data(i).as_ref() != Some(&view) {
                st.keys.set_row_data(i, view);
            }
        }

        let choice = |id: i32, name: &str, active: bool| Choice { id, name: name.into(), active };
        let action = st.selected.and_then(|id| layer.get(&id));
        let choices: Vec<Choice> = match st.kind {
            1 => keys::assignable(azerty).iter()
                .map(|u| choice(*u as i32, &keys::usage_name(*u, azerty), matches!(action, Some(Action::Key { usage, .. }) if usage == u)))
                .collect(),
            2 => keys::MEDIA.iter().map(|m| choice(m.0 as i32, m.1, action == Some(&Action::Media(m.0)))).collect(),
            3 => keys::MOUSE.iter().enumerate()
                .map(|(i, m)| choice(i as i32, m.2, action == Some(&Action::Mouse { kind: m.0, value: m.1 })))
                .collect(),
            6 => keys::LIGHT.iter().map(|l| choice(l.0 as i32, l.1, action == Some(&Action::Light(l.0)))).collect(),
            4 => p.macros.iter()
                .map(|m| choice(m.id as i32, &m.name, matches!(action, Some(Action::Macro { id, .. }) if *id == m.id)))
                .collect(),
            _ => vec![],
        };
        let mac = st.macro_id.and_then(|id| p.macros.iter().find(|m| m.id == id));

        self.app(|g| {
            g.set_profiles(model(cfg.profiles.iter().map(|p| SharedString::from(&p.name))));
            g.set_profile(cfg.active as i32);
            g.set_pending(st.pending != Pending::default());
            g.set_can_undo(!st.undo.is_empty() && st.detection.is_none() && st.recording.is_none());
            g.set_can_redo(!st.redo.is_empty() && st.detection.is_none() && st.recording.is_none());

            g.set_per_key(l.per_key);
            g.set_effects(model(keys::EFFECTS.iter().map(|e| choice(e.0 as i32, e.1, e.0 == l.effect))));
            g.set_caps(keys::effect_caps(l.effect) as i32);
            g.set_hue(st.hsv.0);
            g.set_sat(st.hsv.1);
            g.set_val(st.hsv.2);
            g.set_current(slint_color(from_hsv(st.hsv)));
            g.set_hex(String::from(Color(from_hsv(st.hsv))).into());
            g.set_rainbow(l.rainbow);
            g.set_brightness(l.brightness as i32);
            g.set_speed(l.speed as i32);
            g.set_direction(l.direction as i32);

            g.set_fn_layer(st.fn_layer);
            g.set_selected_name(match st.knob_part {
                Some(part) => keys::KNOB_PARTS[part],
                None => st.selected.and_then(keys::key).map_or("", |k| k.legend),
            }.into());
            g.set_can_assign(st.selected.is_some());
            g.set_knob_part(st.knob_part.map_or(-1, |p| p as i32));
            let knob_action = |part: usize| {
                layer.contains_key(&cfg.knob.and_then(|k| k[part]).unwrap_or(keys::KNOB_PC + part as u8))
            };
            g.set_knob_remapped((0..3).any(knob_action));
            g.set_detecting(st.detection.is_some());
            g.set_knob_pc(st.selected.is_some_and(|id| id >= keys::KNOB_PC));
            g.set_autostart(st.autostart);
            g.set_knob_hint(match (&st.detection, cfg.knob) {
                (Some(d), _) if !d.armed => "Préparation du clavier…",
                (Some(d), _) => [
                    "1/3 : en mode son, tourne la molette vers la gauche, d'un cran.",
                    "2/3 : tourne la molette vers la droite, d'un cran.",
                    "3/3 : appuie sur la molette.",
                ][d.step],
                (None, _) => "",
            }.into());
            g.set_selected_action(match (st.selected, action) {
                (None, _) => "".into(),
                (_, None) => "Fonction d'origine".into(),
                (_, Some(a)) => slint::format!("→ {}", a.label(&p.macros, azerty)),
            });
            g.set_kind(st.kind);
            g.set_mods(st.mods as i32);
            g.set_choices(model(choices));
            g.set_capturing(st.capturing);
            g.set_macro_mode(st.macro_mode as i32);
            g.set_macro_count(st.macro_count as i32);

            g.set_macros(model(p.macros.iter().map(|m| choice(m.id as i32, &m.name, Some(m.id) == st.macro_id))));
            g.set_has_macro(mac.is_some());
            g.set_macro_name(mac.map_or("", |m| &m.name).into());
            g.set_recording(st.recording.is_some());
            g.set_macro_warning(match mac {
                Some(m) if st.recording.is_none() && !m.is_balanced() => {
                    "Une touche est appuyée mais jamais relâchée : elle resterait enfoncée."
                }
                _ => "",
            }.into());
            g.set_steps(model(mac.map_or(&[][..], |m| &m.steps).iter().map(|s| StepView {
                text: match (s.mouse, s.code) {
                    (false, u) => keys::usage_name(u, azerty),
                    (_, 1) => "Clic gauche".into(),
                    (_, 2) => "Clic droit".into(),
                    _ => "Clic molette".into(),
                }.into(),
                down: s.down,
                wait: slint::format!("{}", s.wait),
            })));

            g.set_azerty(azerty);
            g.set_no_win(cfg.no_win);
            g.set_no_alt_f4(cfg.no_alt_f4);
            g.set_no_alt_tab(cfg.no_alt_tab);
            g.set_sleep(cfg.sleep as i32);
            g.set_response(cfg.response as i32);
        });
        self.refresh_test();
    }
}

/// Appelé par le fil d'écoute : la fenêtre doit être au premier plan.
fn on_precise_key(usage: u8, down: bool, at: Instant) {
    let _ = slint::invoke_from_event_loop(move || {
        let ctx = CTX.with_borrow(|c| c.as_ref().map(Rc::clone));
        if let Some(c) = ctx.filter(|c| !down || c.st.borrow().focused) {
            c.on_test_key(usage, down, at);
        }
    });
}

fn current_macro(st: &mut State) -> Option<&mut Macro> {
    let id = st.macro_id?;
    st.cfg.profile_mut().macros.iter_mut().find(|m| m.id == id)
}

/// Donne une action à la touche choisie (`None` = fonction d'origine).
fn assign(st: &mut State, action: Option<Action>) {
    let Some(id) = st.selected else { return };
    let layer = st.cfg.profile_mut().layer_mut(st.fn_layer);
    let before = layer.get(&id).cloned();
    match action.clone() {
        Some(a) => layer.insert(id, a),
        None => layer.remove(&id),
    };
    if before != action {
        st.pending.keys |= id < keys::KNOB_PC;
        // La liste des macros doit être dans le clavier avant la touche qui l'appelle.
        st.pending.macros |= matches!(action, Some(Action::Macro { .. }));
    }
}

/// Un geste trouvé dans le clavier n'a plus besoin de Windows : son action y déménage.
fn move_knob_actions(st: &mut State) {
    let found = st.cfg.knob.unwrap_or_default();
    let base = &mut st.cfg.profile_mut().base;
    for (part, slot) in found.iter().enumerate() {
        let pc = keys::KNOB_PC + part as u8;
        if let Some(slot) = slot {
            // La lumière est la seule action que le clavier ne sait pas recevoir.
            if let Some(a) = base.remove(&pc).filter(|a| !matches!(a, Action::Light(_))) {
                base.insert(*slot, a);
            }
        }
    }
}

/// Choisit un geste de la molette : dans le clavier s'il y a été trouvé, sinon par Windows.
fn select_knob(st: &mut State, part: usize) {
    st.knob_part = Some(part);
    let slot = st.cfg.knob.and_then(|k| k[part]);
    // Windows ne voit pas la touche Fn.
    st.fn_layer &= slot.is_some();
    st.selected = Some(slot.unwrap_or(keys::KNOB_PC + part as u8));
    load_selection(st);
}

/// Recopie l'action de la touche choisie dans les contrôles.
fn load_selection(st: &mut State) {
    st.capturing = false;
    let action = st.selected.and_then(|id| st.cfg.profile().layer(st.fn_layer).get(&id).cloned());
    st.mods = 0;
    st.kind = match action {
        None => 0,
        Some(Action::Key { mods, .. }) => {
            st.mods = mods;
            1
        }
        Some(Action::Media(_)) => 2,
        Some(Action::Mouse { .. }) => 3,
        Some(Action::Macro { mode, count, .. }) => {
            st.macro_mode = mode;
            st.macro_count = count;
            4
        }
        Some(Action::Disabled) => 5,
        Some(Action::Light(_)) => 6,
    };
}

fn paint(st: &mut State, id: u8, color: Option<[u8; 3]>) {
    let keys = &mut st.cfg.profile_mut().lighting.keys;
    match color {
        Some(c) => keys.insert(id, Color(c)),
        None => keys.remove(&id),
    };
    st.pending.light = true;
}

fn zone(index: i32, k: &keys::Key) -> bool {
    match index {
        1 => (0x04..=0x1D).contains(&k.usage),
        2 => (0x1E..=0x27).contains(&k.usage),
        3 => (0x3A..=0x45).contains(&k.usage),
        4 => [0x1A, 0x04, 0x16, 0x07].contains(&k.usage),
        5 => (0x4F..=0x52).contains(&k.usage),
        _ => true,
    }
}

fn bind(ui: &MainWindow, ctx: &Rc<Ctx>) {
    let g = ui.global::<App>();

    /// Branche un signal de l'interface sur une modification de l'état.
    macro_rules! on {
        ($signal:ident, |$st:ident $(, $a:ident)*| $body:expr) => {{
            let c = ctx.clone();
            g.$signal(move |$($a),*| c.edit(|$st| { $body; }));
        }};
        ($signal:ident, soon, |$st:ident $(, $a:ident)*| $body:expr) => {{
            let c = ctx.clone();
            g.$signal(move |$($a),*| { c.edit(|$st| { $body; }); c.send_soon(); });
        }};
    }

    // --- Éclairage ---
    fn light(st: &mut State) -> &mut Lighting {
        st.pending.light = true;
        &mut st.cfg.profile_mut().lighting
    }
    fn set_color(st: &mut State, hsv: (f32, f32, f32)) {
        st.hsv = hsv;
        // En mode touche par touche, la couleur ne sert que de pinceau.
        if !st.cfg.profile().lighting.per_key {
            let l = light(st);
            l.color = Color(from_hsv(hsv));
            l.rainbow = false;
        }
    }
    on!(on_set_per_key, soon, |st, v| light(st).per_key = v);
    on!(on_set_effect, soon, |st, id| light(st).effect = id as u8);
    on!(on_set_hsv, soon, |st, h, s, v| set_color(st, (h, s, v)));
    on!(on_set_color, soon, |st, c| set_color(st, to_hsv([c.red(), c.green(), c.blue()])));
    on!(on_set_hex, soon, |st, t| if let Ok(c) = Color::try_from(t.to_string()) {
        if c.0 != from_hsv(st.hsv) {
            set_color(st, to_hsv(c.0));
        }
    });
    on!(on_set_rainbow, soon, |st, v| light(st).rainbow = v);
    on!(on_set_brightness, soon, |st, v| light(st).brightness = v as u8);
    on!(on_set_speed, soon, |st, v| light(st).speed = v as u8);
    on!(on_set_direction, soon, |st, v| light(st).direction = v as u8);
    on!(on_paint_zone, |st, z| {
        let brush = from_hsv(st.hsv);
        for k in keys::KEYS.iter().filter(|k| zone(z, k)) {
            paint(st, k.id, (z >= 0).then_some(brush));
        }
    });

    g.set_themes(model(keys::THEMES.iter().enumerate().map(|(i, n)| Choice { id: i as i32, name: (*n).into(), active: false })));
    on!(on_paint_theme, |st, i| {
        let (h, s, v) = st.hsv;
        let (from, to) = (from_hsv((h, s, v)), from_hsv(((h + 90.0) % 360.0, s.max(0.6), v.max(0.4))));
        for k in &keys::KEYS {
            paint(st, k.id, Some(keys::theme(i as usize, k, from, to)));
        }
    });

    // --- Clavier dessiné : pinceau dans Éclairage, sélection dans Touches ---
    let erase = Rc::new(std::cell::Cell::new(false));
    let paint_at = {
        let (c, erase) = (ctx.clone(), erase.clone());
        move |x: f32, y: f32| {
            let Some(k) = keys::hit(x, y) else { return };
            let (brush, now, per_key) = {
                let st = c.st.borrow();
                let l = &st.cfg.profile().lighting;
                ((!erase.get()).then(|| from_hsv(st.hsv)), l.keys.get(&k.id).map(|c| c.0), l.per_key)
            };
            if per_key && brush != now {
                c.edit(|st| paint(st, k.id, brush));
            }
        }
    };
    {
        let (c, paint_at) = (ctx.clone(), paint_at.clone());
        g.on_board_pressed(move |x, y, right| {
            let mut tab = 0;
            c.app(|g| tab = g.get_tab());
            if tab == 0 {
                erase.set(right);
                paint_at(x, y);
            } else if tab != 1 {
                // Dans Test, le clavier dessiné ne fait que montrer.
            } else if keys::on_knob(x, y) {
                c.edit(|st| select_knob(st, 0));
            } else if let Some(k) = keys::hit(x, y) {
                if k.id == keys::FN_KEY {
                    c.say("La touche Fn est gérée par le clavier lui-même, elle ne se remappe pas", true);
                } else {
                    c.edit(|st| {
                        st.knob_part = None;
                        st.selected = Some(k.id);
                        load_selection(st);
                    });
                }
            }
        });
    }
    {
        let c = ctx.clone();
        g.on_board_moved(move |x, y| {
            let mut tab = 0;
            c.app(|g| tab = g.get_tab());
            if tab == 0 {
                paint_at(x, y);
            }
        });
    }

    // --- Touches ---
    on!(on_set_layer, |st, v| {
        st.fn_layer = v;
        load_selection(st);
    });
    on!(on_select_knob, |st, part| select_knob(st, part as usize));
    {
        let c = ctx.clone();
        g.on_detect_knob(move || c.start_detection());
        let c = ctx.clone();
        g.on_skip_step(move || c.next_step(None));
        let c = ctx.clone();
        g.on_cancel_detection(move || c.stop_detection(false));
        let c = ctx.clone();
        g.on_set_autostart(move |on| {
            if !knob::set_autostart(on) {
                c.say("Windows a refusé de changer le démarrage automatique", true);
            }
            c.edit(|st| st.autostart = knob::autostart());
        });
    }
    on!(on_set_kind, |st, k| {
        st.kind = k;
        st.capturing = false;
        match k {
            0 => assign(st, None),
            5 => assign(st, Some(Action::Disabled)),
            _ => {} // l'action change quand on choisit dans la grille
        }
    });
    on!(on_toggle_mod, |st, bit| {
        st.mods ^= bit as u8;
        let mods = st.mods;
        let current = st.selected.and_then(|id| st.cfg.profile().layer(st.fn_layer).get(&id).cloned());
        if let Some(Action::Key { usage, .. }) = current {
            assign(st, Some(Action::Key { mods, usage }));
        }
    });
    on!(on_choose, |st, id| {
        let a = match st.kind {
            1 => Action::Key { mods: st.mods, usage: id as u8 },
            2 => Action::Media(id as u16),
            3 => {
                let m = keys::MOUSE[id as usize];
                Action::Mouse { kind: m.0, value: m.1 }
            }
            6 => Action::Light(id as i8),
            _ => Action::Macro { id: id as u32, mode: st.macro_mode, count: st.macro_count },
        };
        assign(st, Some(a));
    });
    on!(on_capture, |st| st.capturing = !st.capturing && st.selected.is_some());
    fn set_macro_play(st: &mut State, new_mode: u8, new_count: u8) {
        (st.macro_mode, st.macro_count) = (new_mode, new_count);
        let current = st.selected.and_then(|id| st.cfg.profile().layer(st.fn_layer).get(&id).cloned());
        if let Some(Action::Macro { id, .. }) = current {
            assign(st, Some(Action::Macro { id, mode: new_mode, count: new_count }));
        }
    }
    on!(on_set_macro_mode, |st, m| set_macro_play(st, m as u8, st.macro_count));
    on!(on_set_macro_count, |st, t| if let Ok(n) = t.trim().parse::<u8>() {
        set_macro_play(st, st.macro_mode, n.max(1));
    });

    // --- Macros ---
    on!(on_select_macro, |st, id| {
        st.recording = None;
        st.macro_id = Some(id as u32);
    });
    on!(on_add_macro, |st| {
        let macros = &mut st.cfg.profile_mut().macros;
        if macros.len() < protocol::MACRO_MAX {
            let id = macros.iter().map(|m| m.id).max().unwrap_or(0) + 1;
            macros.push(Macro { id, name: format!("Macro {id}"), steps: vec![] });
            st.macro_id = Some(id);
            st.recording = None;
        }
    });
    on!(on_delete_macro, |st| if let Some(id) = st.macro_id.take() {
        st.recording = None;
        st.cfg.profile_mut().remove_macro(id);
        load_selection(st);
        // Les numéros des macros suivantes ont changé.
        st.pending.macros = true;
        st.pending.keys = true;
    });
    on!(on_rename_macro, |st, t| if let Some(m) = current_macro(st) {
        if !t.trim().is_empty() {
            m.name = t.trim().into();
        }
    });
    {
        let c = ctx.clone();
        g.on_record(move || {
            if c.st.borrow().recording.is_some() {
                c.stop_recording();
            } else {
                c.edit(|st| st.recording = st.macro_id.map(|_| Instant::now()));
            }
        });
    }
    /// Modifie les étapes de la macro ouverte et la marque à envoyer.
    fn steps(st: &mut State, f: impl FnOnce(&mut Vec<Step>)) {
        if let Some(m) = current_macro(st) {
            f(&mut m.steps);
            st.pending.macros = true;
        }
    }
    on!(on_add_click, |st, button| steps(st, |s| {
        for down in [true, false] {
            s.push(Step { mouse: true, code: button as u8, down, wait: 20 });
        }
    }));
    on!(on_delete_step, |st, i| steps(st, |s| if (i as usize) < s.len() { s.remove(i as usize); }));
    on!(on_clear_steps, |st| steps(st, Vec::clear));
    on!(on_set_wait, |st, i, t| if let Ok(ms) = t.trim().parse::<u16>() {
        let same = current_macro(st).and_then(|m| m.steps.get(i as usize)).map_or(true, |s| s.wait == ms.max(10));
        if !same {
            steps(st, |s| s[i as usize].wait = ms.max(10));
        }
    });
    on!(on_set_all_waits, |st, t| if let Ok(ms) = t.trim().parse::<u16>() {
        steps(st, |s| s.iter_mut().for_each(|s| s.wait = ms.max(10)));
    });

    // --- Réglages ---
    on!(on_set_azerty, |st, v| st.cfg.azerty = Some(v));
    on!(on_set_lock, soon, |st, which, v| {
        match which {
            0 => st.cfg.no_win = v,
            1 => st.cfg.no_alt_f4 = v,
            _ => st.cfg.no_alt_tab = v,
        }
        st.pending.settings = true;
    });
    on!(on_set_sleep, soon, |st, v| {
        st.cfg.sleep = v as u8;
        st.pending.settings = true;
    });
    on!(on_set_response, soon, |st, v| {
        st.cfg.response = v as u8;
        st.pending.settings = true;
    });
    on!(on_reset_keys, |st| {
        let p = st.cfg.profile_mut();
        p.base.clear();
        p.fn_layer.clear();
        load_selection(st);
        st.pending.keys = true;
    });
    {
        let c = ctx.clone();
        g.on_open_folder(move || {
            c.save_now();
            input::open(&c.st.borrow().dir);
        });
    }
    {
        let c = ctx.clone();
        g.on_diagnose(move || {
            let _ = c.st.borrow().tx.send(Request::Diagnose);
        });
    }

    // --- Profils ---
    fn open_profile(st: &mut State, index: usize) {
        st.cfg.active = index.min(st.cfg.profiles.len() - 1);
        st.hsv = to_hsv(st.cfg.profile().lighting.color.0);
        st.macro_id = None;
        st.recording = None;
        load_selection(st);
    }
    {
        let c = ctx.clone();
        g.on_select_profile(move |i| {
            if c.st.borrow().cfg.active != i as usize {
                c.edit(|st| {
                    open_profile(st, i as usize);
                    // Vide aussi les macros du profil précédent.
                    st.pending.macros = true;
                });
                c.send_all();
            }
        });
    }
    on!(on_add_profile, |st| {
        let mut p = st.cfg.profile().clone();
        p.name = format!("Profil {}", st.cfg.profiles.len() + 1);
        st.cfg.profiles.push(p);
        open_profile(st, usize::MAX);
    });
    on!(on_rename_profile, |st, t| if !t.trim().is_empty() {
        st.cfg.profile_mut().name = t.trim().into();
    });
    {
        let c = ctx.clone();
        g.on_delete_profile(move || {
            if c.st.borrow().cfg.profiles.len() > 1 {
                c.edit(|st| {
                    let i = st.cfg.active;
                    st.cfg.profiles.remove(i);
                    open_profile(st, i);
                    st.pending = Pending { light: true, keys: true, macros: true, settings: st.pending.settings };
                });
            }
        });
    }

    // --- Test, annuler, rétablir ---
    macro_rules! call {
        ($signal:ident, |$c:ident $(, $a:ident)*| $body:expr) => {{
            let $c = ctx.clone();
            g.$signal(move |$($a),*| { $body; });
        }};
    }
    call!(on_undo, |c| c.travel(true));
    call!(on_redo, |c| c.travel(false));
    call!(on_tab_opened, |c, tab| c.open_tab(tab));
    call!(on_reset_test, |c| {
        if let Some(t) = &mut c.st.borrow_mut().test {
            t.typing = Default::default();
        }
        c.refresh_test()
    });
    call!(on_start_reaction, |c| c.start_reaction());
    call!(on_stop_reaction, |c| c.stop_reaction());
    call!(on_measure_latency, |c| {
        {
            let mut st = c.st.borrow_mut();
            st.latency = Latency::Running;
            let _ = st.tx.send(Request::Latency);
        }
        c.refresh_test()
    });

    // --- Envoi ---
    let c = ctx.clone();
    g.on_send(move || {
        let p = c.st.borrow().pending;
        if p == Pending::default() {
            c.send_all(); // rien de neuf : renvoie tout le profil
        } else {
            c.send(p);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_opens_only_when_useful() {
        assert_eq!(help_for(true, Link::None, false), Some(true)); // rien de branché au lancement
        assert_eq!(help_for(true, Link::Asleep, false), Some(true)); // dongle seul, clavier éteint
        assert_eq!(help_for(false, Link::None, false), None); // fermée à la main : elle le reste
        assert_eq!(help_for(true, Link::Asleep, true), None); // simple veille
        assert_eq!(help_for(true, Link::None, true), Some(true)); // débranché en cours de route
        assert_eq!(help_for(true, Link::Wireless, false), Some(false)); // retrouvé
    }
}
