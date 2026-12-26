use crate::hid::{interfaces, Access, Device, Gauge, Shape, Watch};
use crate::{bluetooth, Post};
use smooth_core::charge::family::{ask, Family, Level, Port, Way};
use smooth_core::charge::list::{address, after_rise, kind_of_usage, name, once, Address, Found, Source, IN_BACKGROUND, ON_SCREEN, REMEMBERED};
use smooth_core::charge::{pads, table, Charge, Kind};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::Foundation::EventHandler;
use windows::Gaming::Input::RawGameController;
use windows::System::Power::BatteryStatus;

const ANSWER: Duration = Duration::from_millis(300);
const SETTLE: Duration = Duration::from_millis(1500);
const BETWEEN_CHANGES: Duration = Duration::from_secs(10);
const STANDARD_REST: Duration = Duration::from_secs(60);
const POWER_DEVICE: u16 = 0x84;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Nothing,
    Warnings,
    OnScreen,
}
impl Need {
    fn every(self) -> Option<Duration> {
        match self {
            Need::Nothing => None,
            Need::Warnings => Some(IN_BACKGROUND),
            Need::OnScreen => Some(ON_SCREEN),
        }
    }
}

pub enum Cmd {
    Need(Need),
    Changed,
}

enum How {
    Family(&'static Family),
    Standard(Vec<Gauge>),
    Unknown,
}
struct Seen {
    path: String,
    at: Address,
    shape: Shape,
    how: How,
    name: String,
    asked: Option<Instant>,
    level: Option<(Level, Instant)>,
}
impl Seen {
    fn look(path: String) -> Option<Self> {
        let at = address(&path);
        let ignored = |path, at| Some(Self { path, at, shape: Shape::default(), how: How::Unknown, name: String::new(), asked: None, level: None });
        if table::left_alone(at.vendor, at.product) {
            return ignored(path, at);
        }
        let device = Device::open(&path, Access::Look)?;
        let (shape, gauges) = device.shape()?;
        let port = Port { vendor: at.vendor, product: at.product, page: shape.page, usage: shape.usage, interface: at.interface };
        let how = match table::family(&port) {
            Some(f) => How::Family(f),
            None if gauges.is_empty() || shape.page == POWER_DEVICE || table::known(at.vendor, at.product) => How::Unknown,
            None => How::Standard(gauges),
        };
        let name = match &how {
            How::Family(f) => name(&device.product(), f.name),
            How::Standard(_) => name(&device.product(), ""),
            How::Unknown => String::new(),
        };
        Some(Self { path, at, shape, how, name, asked: None, level: None })
    }
    fn is_pad(&self) -> bool {
        kind_of_usage(self.shape.page, self.shape.usage) == Kind::Gamepad
    }
    fn rest(&self) -> Duration {
        match self.how {
            How::Family(f) => f.rest,
            _ => STANDARD_REST,
        }
    }
    fn question(&self) -> Option<Level> {
        match &self.how {
            How::Unknown => None,
            How::Family(f) => match f.way {
                Way::Ask(all) => {
                    let device = Device::open(&self.path, Access::Talk)?;
                    ask(all, |q| device.ask(&self.shape, ANSWER, q))
                }
                Way::Listen(read) => {
                    let r = Device::open(&self.path, Access::Listen)?.listen(&self.shape, ANSWER, read)?;
                    r.percent.map(|percent| Level { percent, charging: r.charging })
                }
            },
            How::Standard(gauges) => {
                let listen = self.is_pad();
                let device = Device::open(&self.path, if listen { Access::Listen } else { Access::Look })?;
                let percent = gauges.iter().find_map(|g| device.gauge(&self.shape, g, ANSWER, listen))?;
                Some(Level { percent, charging: false })
            }
        }
    }
    fn refresh(&mut self, now: Instant) {
        if matches!(self.how, How::Unknown) || self.asked.is_some_and(|a| now.duration_since(a) < self.rest()) {
            return;
        }
        self.asked = Some(now);
        if let Some(level) = self.question() {
            self.level = Some((level, now));
        }
        self.level.take_if(|(_, since)| now.duration_since(*since) > REMEMBERED);
    }
}

#[derive(Default)]
struct Controllers {
    added: Option<i64>,
}
impl Controllers {
    fn list(&mut self, own: &Sender<Cmd>) -> windows::core::Result<Vec<Found>> {
        if self.added.is_none() {
            let own = own.clone();
            self.added = Some(RawGameController::RawGameControllerAdded(&EventHandler::new(move |_, _| {
                let _ = own.send(Cmd::Changed);
                Ok(())
            }))?);
        }
        Ok(RawGameController::RawGameControllers()?.into_iter().filter_map(|c| Self::read(&c).ok().flatten()).collect())
    }
    fn read(c: &RawGameController) -> windows::core::Result<Option<Found>> {
        let (vendor, product) = (c.HardwareVendorId()?, c.HardwareProductId()?);
        if table::known(vendor, product) || table::left_alone(vendor, product) {
            return Ok(None);
        }
        let report = c.TryGetBatteryReport()?;
        let status = report.Status()?;
        if status == BatteryStatus::NotPresent {
            return Ok(None);
        }
        let (left, full) = (report.RemainingCapacityInMilliwattHours()?.Value()?, report.FullChargeCapacityInMilliwattHours()?.Value()?);
        let reading = pads::reported(vendor, product, left, full, status == BatteryStatus::Charging);
        let Some((percent, charging)) = reading.and_then(|r| Some((r.percent?, r.charging))) else { return Ok(None) };
        let charge = Charge { id: format!("{vendor:04x}:{product:04x}:{}", c.NonRoamableId()?), name: name(&c.DisplayName()?.to_string(), ""), kind: Kind::Gamepad, percent, charging };
        Ok(Some(Found { charge, vendor, product, source: Source::Controller, bluetooth: false }))
    }
}
impl Drop for Controllers {
    fn drop(&mut self) {
        if let Some(token) = self.added {
            let _ = RawGameController::RemoveRawGameControllerAdded(token);
        }
    }
}

#[derive(Default)]
struct Devices {
    seen: Vec<Seen>,
    controllers: Controllers,
}
impl Devices {
    fn scan(&mut self) {
        let paths = interfaces();
        self.seen.retain(|s| paths.contains(&s.path));
        for path in paths {
            if !self.seen.iter().any(|s| s.path == path) {
                self.seen.extend(Seen::look(path));
            }
        }
    }
    fn kind(&self, s: &Seen) -> Kind {
        if let How::Family(f) = s.how {
            return f.kind;
        }
        let known = |o: &&Seen| (o.at.vendor, o.at.product) == (s.at.vendor, s.at.product) && kind_of_usage(o.shape.page, o.shape.usage) != Kind::Other;
        self.seen.iter().filter(known).min_by_key(|o| o.at.interface).map_or(Kind::Other, |o| kind_of_usage(o.shape.page, o.shape.usage))
    }
    fn found(&self, s: &Seen) -> Option<Found> {
        let (Level { percent, charging }, _) = s.level?;
        let Address { vendor, product, ref instance, bluetooth, .. } = s.at;
        let charge = Charge { id: format!("{vendor:04x}:{product:04x}:{instance}"), name: s.name.clone(), kind: self.kind(s), percent, charging };
        let source = if matches!(s.how, How::Family(_)) { Source::Family } else { Source::Standard };
        Some(Found { charge, vendor, product, source, bluetooth })
    }
    fn round(&mut self, now: Instant, own: &Sender<Cmd>) -> Vec<Charge> {
        self.scan();
        for s in &mut self.seen {
            s.refresh(now);
        }
        let mut all: Vec<Found> = self.seen.iter().filter_map(|s| self.found(s)).collect();
        all.extend(bluetooth::paired().into_iter().filter(|d| d.connected).filter_map(|d| {
            let charge = Charge { id: d.id, name: name(&d.name, &d.name), kind: d.kind, percent: d.battery?, charging: false };
            Some(Found { charge, vendor: d.vendor, product: d.product, source: Source::Windows, bluetooth: true })
        }));
        if self.seen.iter().any(|s| s.is_pad() && !table::known(s.at.vendor, s.at.product)) {
            all.extend(self.controllers.list(own).unwrap_or_default());
        }
        once(all)
    }
}

fn next(rx: &Receiver<Cmd>, due: Option<Instant>) -> Result<Cmd, RecvTimeoutError> {
    match due {
        Some(due) => rx.recv_timeout(due.saturating_duration_since(Instant::now())),
        None => rx.recv().map_err(RecvTimeoutError::from),
    }
}

fn run(rx: &Receiver<Cmd>, own: &Sender<Cmd>, post: &Post<Vec<Charge>>) {
    let mut need = Need::Nothing;
    let mut watch = None;
    let mut devices = Devices::default();
    let mut told = vec![];
    let mut last: Option<Instant> = None;
    let mut due: Option<Instant> = None;
    loop {
        match next(rx, due) {
            Ok(Cmd::Need(new)) if new == need => {}
            Ok(Cmd::Need(new)) => {
                let now = Instant::now();
                due = new.every().map(|every| match last {
                    Some(last) if new == Need::Warnings && need == Need::OnScreen => last + every,
                    _ => now + after_rise(last.map(|l| now.duration_since(l)), every),
                });
                need = new;
                if need == Need::Nothing {
                    watch = None;
                } else if watch.is_none() {
                    let own = own.clone();
                    watch = Watch::start(move || {
                        let _ = own.send(Cmd::Changed);
                    });
                }
            }
            Ok(Cmd::Changed) => {
                let now = Instant::now();
                let soon = last.map_or(now, |l| l + BETWEEN_CHANGES).max(now + SETTLE);
                due = due.map(|d| d.min(soon));
            }
            Err(RecvTimeoutError::Timeout) => {
                let now = Instant::now();
                let list = devices.round(now, own);
                last = Some(now);
                due = need.every().map(|every| now + every);
                if list != told {
                    told.clone_from(&list);
                    post(list);
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

pub fn start(post: Post<Vec<Charge>>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("charge", move || run(&rx, &own, &post));
    tx
}
