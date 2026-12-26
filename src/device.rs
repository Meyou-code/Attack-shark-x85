//! Accès USB, dans un fil séparé pour que l'interface ne bloque jamais.

use crate::bluetooth;
use crate::protocol::{battery_query, wired, wireless, Op, Report};
use hidapi::{HidApi, HidDevice};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

const VID: u16 = 0x0C45;
const PID_WIRED: u16 = 0x8006;
const PID_DONGLE: u16 = 0xFEFE;
const PAGE_WIRED: u16 = 0xFF13;
const PAGE_DONGLE: u16 = 0xFF60;

const BATTERY_EVERY: Duration = Duration::from_secs(60);
const LATENCY_TRIES: usize = 50;
const RETRY_EVERY: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Link {
    #[default]
    None,
    /// Dongle branché, mais le clavier ne répond pas (éteint, en veille ou sur un autre mode).
    Asleep,
    Wireless,
    /// Relié au PC, mais pas configurable.
    Bluetooth,
    Wired,
}

pub enum Request {
    Send { ticket: u64, ops: Vec<Op> },
    /// Revérifie tout de suite le mode du clavier.
    Check,
    Diagnose,
    /// Mesure des allers-retours avec le clavier.
    Latency,
    Quit,
}

pub enum Event {
    Status { link: Link, battery: Option<u8> },
    Sent { ticket: u64, result: Result<(), String> },
    Diagnosis(String),
    /// `None` si le clavier n'est pas en 2.4G. Sinon les temps, et le nombre de messages sans réponse.
    Latency(Option<(Vec<Duration>, usize)>),
}

enum Handle {
    Dongle(HidDevice),
    Cable(HidDevice),
}

pub fn run(rx: Receiver<Request>, emit: impl Fn(Event)) {
    let mut w = Worker { api: HidApi::new().ok(), handle: None, link: Link::None, battery: None };
    let mut last_check: Option<Instant> = None;
    loop {
        let period = if w.is_ready() { BATTERY_EVERY } else { RETRY_EVERY };
        if last_check.map_or(true, |t| t.elapsed() >= period) || !w.alive() {
            let before = (w.link, w.battery);
            w.check();
            if last_check.is_none() || before != (w.link, w.battery) {
                emit(w.status());
            }
            last_check = Some(Instant::now());
        }
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(Request::Send { ticket, ops }) => {
                let result = ops.iter().try_for_each(|op| w.send(op));
                emit(Event::Sent { ticket, result });
                emit(w.status());
            }
            Ok(Request::Check) => {
                w.check();
                emit(w.status());
                last_check = Some(Instant::now());
            }
            Ok(Request::Diagnose) => emit(Event::Diagnosis(w.diagnose())),
            Ok(Request::Latency) => emit(Event::Latency(w.latency())),
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Request::Quit) | Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

struct Worker {
    api: Option<HidApi>,
    handle: Option<Handle>,
    link: Link,
    battery: Option<u8>,
}

impl Worker {
    fn is_ready(&self) -> bool {
        matches!(self.link, Link::Wireless | Link::Wired)
    }

    fn status(&self) -> Event {
        Event::Status { link: self.link, battery: self.battery }
    }

    /// Une lecture qui échoue veut dire que l'appareil a été débranché.
    fn alive(&mut self) -> bool {
        let ok = match &self.handle {
            None => true,
            Some(Handle::Dongle(d) | Handle::Cable(d)) => d.read_timeout(&mut [0; 65], 0).is_ok(),
        };
        if !ok {
            self.drop_link();
        }
        ok
    }

    fn drop_link(&mut self) {
        self.handle = None;
        self.link = Link::None;
        self.battery = None;
    }

    fn check(&mut self) {
        if let Some(Handle::Dongle(d)) = &self.handle {
            if let Some(level) = ping(d) {
                self.link = Link::Wireless;
                self.battery = level.or(self.battery);
                return;
            }
        } else if self.link == Link::Wired {
            return;
        }
        self.connect();
    }

    fn open(&self, pid: u16, page: u16) -> Option<HidDevice> {
        let api = self.api.as_ref()?;
        let info = api
            .device_list()
            .find(|d| d.vendor_id() == VID && d.product_id() == pid && d.usage_page() == page)?;
        info.open_device(api).ok()
    }

    /// Le 2.4G d'abord ; le câble seulement si le clavier ne répond pas par le dongle.
    fn connect(&mut self) {
        self.drop_link();
        match &mut self.api {
            Some(api) => {
                let _ = api.refresh_devices();
            }
            none => *none = HidApi::new().ok(),
        }
        let dongle = self.open(PID_DONGLE, PAGE_DONGLE);
        if let Some(level) = dongle.as_ref().and_then(ping) {
            self.handle = dongle.map(Handle::Dongle);
            self.link = Link::Wireless;
            self.battery = level;
        } else if let Some(d) = self.open(PID_WIRED, PAGE_WIRED) {
            self.handle = Some(Handle::Cable(d));
            self.link = Link::Wired;
        } else if let Some(d) = dongle {
            self.handle = Some(Handle::Dongle(d));
            self.link = Link::Asleep;
        }
        // Le dongle peut rester branché pendant que le clavier est en Bluetooth.
        if !self.is_ready() && self.api.as_ref().is_some_and(bluetooth::connected) {
            self.link = Link::Bluetooth;
        }
    }

    fn send(&mut self, op: &Op) -> Result<(), String> {
        if !self.is_ready() {
            self.connect();
        }
        if self.link == Link::Bluetooth {
            return Err("Le clavier est en Bluetooth : passe en 2.4G ou branche le câble pour le régler".into());
        }
        let result = match &self.handle {
            Some(Handle::Dongle(d)) => send_wireless(d, &wireless(op)?),
            Some(Handle::Cable(d)) => send_wired(d, op),
            None => return Err("Clavier introuvable : vérifie que le dongle est branché".into()),
        };
        if result.is_err() {
            self.drop_link();
            self.connect();
        } else if self.link == Link::Asleep {
            self.link = Link::Wireless;
        }
        result
    }

    fn latency(&self) -> Option<(Vec<Duration>, usize)> {
        let (Some(Handle::Dongle(d)), true) = (&self.handle, self.is_ready()) else { return None };
        ping(d); // réveille la radio
        let q = battery_query();
        let (mut times, mut lost) = (Vec::new(), 0);
        for _ in 0..LATENCY_TRIES {
            drain(d);
            let start = Instant::now();
            if write(d, &q).is_ok() && wait_ack(d, &q[..3], Duration::from_millis(100)).is_some() {
                times.push(start.elapsed());
            } else {
                lost += 1;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Some((times, lost))
    }

    fn diagnose(&mut self) -> String {
        let mut s = format!("X85 {} — lien : {:?}, batterie : {:?}\n\n", env!("CARGO_PKG_VERSION"), self.link, self.battery);
        let Some(api) = &mut self.api else { return s + "Accès USB impossible" };
        let _ = api.refresh_devices();
        for d in api.device_list().filter(|d| d.vendor_id() == VID) {
            s += &format!(
                "{:04X}:{:04X} interface {} page {:04X}:{:04X} « {} »\n",
                d.vendor_id(), d.product_id(), d.interface_number(), d.usage_page(), d.usage(),
                d.product_string().unwrap_or("?")
            );
        }
        for d in bluetooth::keyboards(api) {
            s += &format!(
                "Bluetooth {:04X}:{:04X} « {} », connecté : {}\n",
                d.vendor_id(), d.product_id(), d.product_string().unwrap_or("?"),
                bluetooth::is_connected(&d.path().to_string_lossy())
            );
        }
        s
    }
}

fn drain(d: &HidDevice) {
    while matches!(d.read_timeout(&mut [0; 65], 0), Ok(n) if n > 0) {}
}

fn write(d: &HidDevice, r: &Report) -> Result<(), String> {
    let mut buf = [0; 33]; // numéro de rapport 0 devant
    buf[1..].copy_from_slice(r);
    d.write(&buf).map(|_| ()).map_err(|e| format!("Envoi USB refusé : {e}"))
}

/// Attend un rapport qui commence par les 3 mêmes octets.
fn wait_ack(d: &HidDevice, head: &[u8], limit: Duration) -> Option<[u8; 65]> {
    let end = Instant::now() + limit;
    loop {
        let left = end.checked_duration_since(Instant::now())?;
        let mut buf = [0; 65];
        let n = d.read_timeout(&mut buf, left.as_millis().max(1) as i32).ok()?;
        if n >= 4 && buf[..3] == *head {
            return Some(buf);
        }
    }
}

/// `None` = pas de réponse. Sinon, la batterie si le clavier donne une valeur plausible.
fn ping(d: &HidDevice) -> Option<Option<u8>> {
    let q = battery_query();
    for _ in 0..3 {
        drain(d);
        write(d, &q).ok()?;
        if let Some(r) = wait_ack(d, &q[..3], Duration::from_millis(250)) {
            return Some((1..=100).contains(&r[3]).then_some(r[3]));
        }
    }
    None
}

fn send_wireless(d: &HidDevice, reports: &[Report]) -> Result<(), String> {
    ping(d); // la première trame peut se perdre pendant le réveil de la radio
    for r in reports {
        let mut ok = false;
        for _ in 0..4 {
            drain(d);
            write(d, r)?;
            if wait_ack(d, &r[..3], Duration::from_millis(300)).is_some() {
                ok = true;
                break;
            }
        }
        if !ok {
            return Err("Le clavier ne répond pas : appuie sur une touche puis renvoie".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

fn send_wired(d: &HidDevice, op: &Op) -> Result<(), String> {
    const GAP: Duration = Duration::from_millis(35);
    for (page, reply) in wired(op)? {
        let mut buf = [0; 65];
        buf[1..].copy_from_slice(&page);
        let mut tries = 0;
        loop {
            std::thread::sleep(GAP);
            let sent = d.send_feature_report(&buf);
            let busy = sent.is_ok() && reply && {
                std::thread::sleep(GAP);
                let mut r = [0; 65];
                matches!(d.get_feature_report(&mut r), Ok(_) if r[4] == 0xFF)
            };
            if sent.is_ok() && !busy {
                break;
            }
            tries += 1;
            if tries == 10 {
                return Err("Le clavier refuse le réglage en câble".into());
            }
        }
    }
    Ok(())
}
