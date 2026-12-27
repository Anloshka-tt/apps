//! The screens, from cmf-look's components: the list of devices, a light's brightness, and a word when there is nothing
//! to control.

use crate::home::{DEVICES, Device, Kind, Want};
use crate::link::{Status, number};
use cmf_look::{self as look, Batch, Button, Fill, Glyph, Live, LvError, Obj, Switch, dots};
use cmf_wp2_app::lv::{Ev, Flag};

/// Rows that go out in one batch.
const PER_BATCH: usize = 3;
const DIGITS_W: i32 = look::pick_w(3, dots::PITCH);
/// The brightness in dots, for one [`Brightness`] at a time.
pub type Digits = dots::Pixels<{ look::pick_px(3, dots::PITCH) }>;

#[derive(Clone, Copy)]
enum Part {
    Switch { name: Obj, switch: Switch },
    /// The second line: a reading, or what a tap does.
    Line(Obj),
}

#[derive(Clone, Copy)]
struct Row {
    card: Option<Obj>,
    part: Part,
    shown: Look,
}

/// What of a device is on the screen.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    available: bool,
    on: bool,
    running: bool,
    /// A hash of the reading: ten texts are too much for the stack.
    reading: u32,
}

impl Look {
    fn of(d: &Device) -> Look {
        // FNV-1a
        let reading = d.reading.as_str().bytes().fold(0x811c_9dc5u32, |h, c| (h ^ u32::from(c)).wrapping_mul(0x0100_0193));
        Look { available: d.available, on: d.shown_on(), running: d.want == Some(Want::Run), reading }
    }
}

/// The second line of a card that has no switch.
fn line(d: &Device, known: bool) -> &str {
    match d.kind {
        _ if !known => "...",
        _ if !d.available => "Unavailable",
        Kind::Run if d.want == Some(Want::Run) => "Running...",
        Kind::Run => "Tap to run",
        _ => d.reading.as_str(),
    }
}

/// The list. `known`: the states have come at least once since it was built.
pub struct View {
    list: Obj,
    rows: [Option<Row>; DEVICES],
    known: bool,
}

impl View {
    pub fn new(
        b: &mut Batch,
        devices: &[Device],
        accent: i32,
        submit: &mut dyn FnMut(&mut Batch) -> Result<(), LvError>,
    ) -> Result<View, LvError> {
        let (list, _) = look::titled_list(b, "Home Assistant", accent)?;
        let mut rows = [None; DEVICES];
        for (i, (d, row)) in devices.iter().zip(&mut rows).enumerate() {
            let (name, shown) = (d.name.as_str(), Look::of(d));
            let line = line(d, false);
            let (card, part) = match d.kind {
                Kind::Sensor => (None, Part::Line(look::fact(b, list, name, line)?)),
                Kind::Run => {
                    let (card, _, value) = look::value_row(b, list, name, line)?;
                    (Some(card), Part::Line(value))
                }
                _ => {
                    let (card, name, switch) = look::switch_row(b, list, name, shown.on)?;
                    look::ink(b, name, ink(&shown))?;
                    if d.kind == Kind::Dimmer {
                        b.events(card, &[Ev::Pressed, Ev::Clicked, Ev::LongPressed])?;
                    }
                    (Some(card), Part::Switch { name, switch })
                }
            };
            *row = Some(Row { card, part, shown });
            if i % PER_BATCH == PER_BATCH - 1 {
                submit(b)?;
            }
        }
        submit(b)?;
        Ok(View { list, rows, known: false })
    }

    pub fn close(self, b: &mut Batch) -> Result<(), LvError> {
        b.del(self.list)
    }

    /// Gives the crown back to the list after another screen had it.
    pub fn front(&self, b: &mut Batch) -> Result<(), LvError> {
        b.knob(self.list)
    }

    /// The device whose card `o` is.
    pub fn device(&self, o: Obj) -> Option<usize> {
        self.rows.iter().position(|r| r.is_some_and(|r| r.card == Some(o)))
    }

    /// Draws what changed since the last time.
    pub fn update(&mut self, b: &mut Batch, devices: &[Device], known: bool) -> Result<(), LvError> {
        let first = known && !self.known;
        self.known |= known;
        for (d, row) in devices.iter().zip(self.rows.iter_mut().flatten()) {
            let (old, new) = (row.shown, Look::of(d));
            if old == new && !first {
                continue;
            }
            match row.part {
                Part::Line(o) => b.text(o, line(d, self.known))?,
                Part::Switch { name, switch } => {
                    if old.available != new.available {
                        look::ink(b, name, ink(&new))?;
                    }
                    if old.on != new.on {
                        look::set_switch(b, switch, new.on)?;
                    }
                }
            }
            row.shown = new;
        }
        Ok(())
    }
}

/// A device without a state has its name in grey.
fn ink(l: &Look) -> i32 {
    if l.available { look::WHITE } else { look::GREY }
}

/// Covers the list with `status`. Returns the layer.
pub fn message(b: &mut Batch, status: Status) -> Result<Obj, LvError> {
    let layer = look::layer(b)?;
    // takes the taps, so nothing under it gets them
    b.flags(layer, &[Flag::Clickable], &[])?;
    if status == Status::Connecting {
        look::big_text(b, layer, status.text(), look::ASK_W)?;
    } else {
        look::empty(b, layer, Glyph::Alert, status.text())?;
    }
    Ok(layer)
}

/// A light's brightness, turned with the crown.
pub struct Brightness {
    pub device: usize,
    pub level: u8,
    pub done: Button,
    live: Live,
}

impl Brightness {
    /// Percent a detent of the crown is worth.
    const STEP: i16 = 5;

    pub fn new(b: &mut Batch, device: usize, d: &Device, accent: i32, px: &'static mut Digits) -> Result<Brightness, LvError> {
        let mut live = Live::new(b, d.name.as_str(), &mut px.0, DIGITS_W)?;
        b.flags(live.layer, &[Flag::Clickable], &[])?;
        let done = look::pill(b, live.layer, Fill::Accent(accent), Glyph::Confirm)?;
        live.show(b, number(d.level, &mut [0; 3]), look::WHITE)?;
        b.knob(live.layer)?;
        Ok(Brightness { device, level: d.level, done, live })
    }

    /// One detent: to the next multiple of [`Brightness::STEP`]. Zero is off.
    pub fn turn(&mut self, b: &mut Batch, delta: i16) -> Result<(), LvError> {
        let (at, step) = (i16::from(self.level), Self::STEP);
        let to = if delta > 0 { (at / step + 1) * step } else { (at - 1).div_euclid(step) * step };
        self.level = to.clamp(0, 100) as u8;
        self.live.show(b, number(self.level, &mut [0; 3]), look::WHITE)
    }

    pub fn want(&self) -> Want {
        if self.level == 0 { Want::Off } else { Want::Level(self.level) }
    }

    pub fn close(self, b: &mut Batch) -> Result<(), LvError> {
        b.del(self.live.layer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::{read_states, tests::config};
    use wp2_core::lvcmd::{self, Table};

    #[test]
    fn every_batch_passes_the_loaders_checker() {
        let mut b = Batch::with_buf(Box::leak(Box::new([0; 2048])));
        let mut t = Table::new();
        let mut submit = |b: &mut Batch| {
            assert_eq!(lvcmd::validate(b.bytes(), &t, 0b1111), Ok(()));
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut t, &r.unwrap());
            }
            b.clear();
            Ok(())
        };
        look::theme(&mut b).unwrap();
        let name = "W".repeat(24);
        // the rows that take the most, in every batch
        let list = ["d|light.a|", "d|light.b|", "t|switch.c|", "s|sensor.d|", "r|scene.e|"].map(|l| format!("{l}{name}")).join("\n");
        let mut d = [Device::NONE; DEVICES];
        let c = config(b"https://ha.example", list.as_bytes(), list.as_bytes());
        assert_eq!(c.devices(&mut d), DEVICES);
        let mut v = View::new(&mut b, &d, look::ACCENT, &mut submit).unwrap();
        let reading = "9".repeat(40);
        let states = format!("50|on\n0|unavailable\n0|on\n0|{reading}\n0|unknown\n").repeat(2);
        assert!(read_states(&mut d, states.trim_end().as_bytes()));
        v.update(&mut b, &d, true).unwrap();
        assert!(b.bytes().len() > 100);
        submit(&mut b).unwrap();
        v.update(&mut b, &d, true).unwrap();
        assert!(b.bytes().is_empty(), "nothing changed");

        let m = message(&mut b, Status::Connecting).unwrap();
        submit(&mut b).unwrap();
        b.del(m).unwrap();
        message(&mut b, Status::Offline).unwrap();
        submit(&mut b).unwrap();

        let px = Box::leak(Box::new(Digits::new()));
        let mut s = Brightness::new(&mut b, 0, &d[0], look::ACCENT, px).unwrap();
        submit(&mut b).unwrap();
        s.turn(&mut b, 1).unwrap();
        submit(&mut b).unwrap();
        s.close(&mut b).unwrap();
        v.front(&mut b).unwrap();
        submit(&mut b).unwrap();
        v.close(&mut b).unwrap();
        submit(&mut b).unwrap();
    }

    #[test]
    fn the_crown_stops_at_round_numbers() {
        let mut b = Batch::with_buf(Box::leak(Box::new([0; 2048])));
        look::theme(&mut b).unwrap();
        let px = Box::leak(Box::new(Digits::new()));
        let mut s = Brightness::new(&mut b, 0, &Device { level: 43, ..Device::NONE }, look::ACCENT, px).unwrap();
        let mut to = |from, delta| {
            b.clear();
            s.level = from;
            s.turn(&mut b, delta).unwrap();
            (s.level, s.want())
        };
        assert_eq!(to(43, 1).0, 45);
        assert_eq!(to(45, 1).0, 50);
        assert_eq!(to(43, -1).0, 40);
        assert_eq!(to(40, -1).0, 35);
        assert_eq!(to(98, 1), (100, Want::Level(100)));
        assert_eq!(to(100, 1).0, 100);
        assert_eq!(to(3, -1), (0, Want::Off));
        assert_eq!(to(0, -1).0, 0);
    }
}
