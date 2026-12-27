//! The screens, from cmf-look's components.

use crate::model::{Alarm, DAYS, MAX, State, clock, repeat};
use cmf_look::{self as look, Batch, Fill, GREY, Glyph, Lv, LvError, Obj, Switch, WHITE};
use cmf_wp2_app::HourFormat;
use cmf_wp2_app::lv::Align;

/// Sends what is in the batch: the app's `submit`, the tests' checker.
pub trait Send {
    fn send(&mut self, b: &mut Batch) -> Result<(), LvError>;
}

impl Send for &Lv {
    fn send(&mut self, b: &mut Batch) -> Result<(), LvError> {
        b.submit(self)
    }
}

pub struct List {
    pub root: Obj,
    /// The snoozed alarm: a tap ends it.
    pub snooze: Option<Obj>,
    pub alarms: [Option<Obj>; MAX],
    pub add: Option<Obj>,
}

impl List {
    pub fn new(b: &mut Batch, s: &mut impl Send, m: &State, now: u32, f: HourFormat, accent: i32) -> Result<List, LvError> {
        look::theme(b)?;
        let (root, _) = look::titled_list(b, "Alarms", accent)?;
        let mut l = List { root, snooze: None, alarms: [None; MAX], add: None };
        if m.snooze > now {
            let at = clock((m.snooze % 86_400 / 60) as u16, f, &mut [0; 8]).len();
            let mut text = *b"Rings at         ";
            clock((m.snooze % 86_400 / 60) as u16, f, (&mut text[9..]).try_into().map_err(|_| LvError::Code(-22))?);
            let row = look::value_row(b, root, "End the snooze", core::str::from_utf8(&text[..9 + at]).unwrap_or(""))?;
            l.snooze = Some(row.0);
            s.send(b)?;
        }
        for (row, a) in l.alarms.iter_mut().zip(m.alarms()) {
            let (card, name, _) = look::value_row(b, root, clock(a.minute, f, &mut [0; 8]), repeat(a, &mut [0; 32]))?;
            if !a.on {
                look::ink(b, name, GREY)?;
            }
            *row = Some(card);
            s.send(b)?;
        }
        if m.alarms().len() < MAX {
            l.add = Some(look::action_row(b, root, "Add alarm", accent)?.0);
        }
        Ok(l)
    }
}

pub struct Edit {
    pub root: Obj,
    pub on: Obj,
    pub switch: Switch,
    pub time: Obj,
    pub days: Obj,
    pub delete: Obj,
}

impl Edit {
    pub fn new(b: &mut Batch, s: &mut impl Send, a: &Alarm, f: HourFormat, accent: i32) -> Result<Edit, LvError> {
        look::theme(b)?;
        let (root, _) = look::titled_list(b, "Alarm", WHITE)?;
        let (on, _, switch) = look::switch_row(b, root, "On", a.on)?;
        let time = look::value_row(b, root, "Time", clock(a.minute, f, &mut [0; 8]))?.0;
        s.send(b)?;
        let days = look::value_row(b, root, "Repeat", repeat(&Alarm { on: true, ..*a }, &mut [0; 32]))?.0;
        let delete = look::delete_row(b, root, "Delete", "This alarm", accent)?;
        Ok(Edit { root, on, switch, time, days, delete })
    }
}

pub struct Days {
    pub root: Obj,
    pub rows: [(Obj, Switch); 7],
}

impl Days {
    pub fn new(b: &mut Batch, s: &mut impl Send, days: u8) -> Result<Days, LvError> {
        look::theme(b)?;
        let (root, _) = look::titled_list(b, "Repeat", WHITE)?;
        let mut rows = [(root, Switch { track: root, knob: root }); 7];
        for (i, row) in rows.iter_mut().enumerate() {
            let (card, _, switch) = look::switch_row(b, root, DAYS[i], days & 1 << i != 0)?;
            *row = (card, switch);
            s.send(b)?;
        }
        Ok(Days { root, rows })
    }
}

pub struct Pick {
    pub root: Obj,
    /// Hours, minutes.
    pub rollers: [Obj; 2],
    pub ok: Obj,
}

impl Pick {
    pub fn new(b: &mut Batch, minute: u16, f: HourFormat, accent: i32) -> Result<Pick, LvError> {
        look::theme(b)?;
        let root = look::layer(b)?;
        look::caption(b, root, "Time")?;
        let buf = &mut [0; 200];
        let hours = look::roller(b, root, 170, hours(f, buf), (minute / 60).into(), accent)?;
        b.align(hours, Align::Center, -85, -12)?;
        let minutes = look::roller(b, root, 120, minutes(buf), (minute % 60).into(), accent)?;
        b.align(minutes, Align::Center, 80, -12)?;
        let ok = look::pill(b, root, Fill::Accent(accent), Glyph::Confirm)?.obj;
        b.knob(hours)?;
        Ok(Pick { root, rollers: [hours, minutes], ok })
    }
}

/// "07" or "7 AM", a row each.
fn hours(f: HourFormat, buf: &mut [u8; 200]) -> &str {
    let mut n = 0;
    for h in 0..24 {
        let mut c = [0; 8];
        let t = clock(h * 60, f, &mut c);
        let (digits, half) = t.split_once(":00").unwrap_or((t, ""));
        for s in [digits, half, "\n"] {
            buf[n..n + s.len()].copy_from_slice(s.as_bytes());
            n += s.len();
        }
    }
    core::str::from_utf8(&buf[..n - 1]).unwrap_or("")
}

fn minutes(buf: &mut [u8; 200]) -> &str {
    for (i, c) in buf.chunks_exact_mut(3).take(60).enumerate() {
        c.copy_from_slice(&[b'0' + (i / 10) as u8, b'0' + (i % 10) as u8, b'\n']);
    }
    core::str::from_utf8(&buf[..3 * 60 - 1]).unwrap_or("")
}

pub struct Ring {
    pub root: Obj,
    pub stop: Obj,
    pub snooze: Obj,
}

impl Ring {
    pub fn new(b: &mut Batch, minute: u16, f: HourFormat, accent: i32) -> Result<Ring, LvError> {
        look::theme(b)?;
        let (root, _) = look::titled_list(b, clock(minute, f, &mut [0; 8]), WHITE)?;
        let stop = look::action_row(b, root, "Stop", accent)?.0;
        let snooze = look::button_row(b, root, "Snooze 9 min")?.0;
        Ok(Ring { root, stop, snooze })
    }
}

/// This watch has no alarms for apps: an older firmware or App Loader.
pub fn old(b: &mut Batch) -> Result<Obj, LvError> {
    look::theme(b)?;
    let root = look::layer(b)?;
    look::empty(b, root, Glyph::Alert, "Update the firmware and the App Loader")?;
    b.knob(root)?;
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::EVERY_DAY;
    use wp2_core::lvcmd::{self, Table};

    struct Checker(Table);

    impl Send for Checker {
        fn send(&mut self, b: &mut Batch) -> Result<(), LvError> {
            assert_eq!(lvcmd::validate(b.bytes(), &self.0, 0b1111), Ok(()));
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut self.0, &r.unwrap());
            }
            b.clear();
            Ok(())
        }
    }

    /// Every batch the app sends, in order, against the loader's own checker (all four of the kit's fonts open).
    #[test]
    fn every_batch_passes_the_loaders_checker() {
        for f in [HourFormat::Twelve, HourFormat::TwentyFour] {
            let mut b = Batch::with_buf(Box::leak(Box::new([0; 2048])));
            let mut s = Checker(Table::new());
            let b = &mut b;
            let mut m = State::default();
            let a = Alarm { minute: 1439, days: EVERY_DAY ^ 1, on: false };
            for _ in 0..MAX {
                m.put(None, a);
                m.snooze(0, 1439);
                let l = List::new(b, &mut s, &m, 0, f, look::ACCENT).unwrap();
                s.send(b).unwrap();
                b.del(l.root).unwrap();
            }
            let e = Edit::new(b, &mut s, &a, f, look::ACCENT).unwrap();
            look::set_switch(b, e.switch, true).unwrap();
            s.send(b).unwrap();
            let c = look::confirm(b, "Delete this alarm?", look::ACCENT).unwrap();
            s.send(b).unwrap();
            b.del(c.root).unwrap();
            b.knob(e.root).unwrap();
            b.del(e.root).unwrap();
            let d = Days::new(b, &mut s, 0x15).unwrap();
            s.send(b).unwrap();
            b.del(d.root).unwrap();
            let p = Pick::new(b, 1439, f, look::ACCENT).unwrap();
            s.send(b).unwrap();
            b.del(p.root).unwrap();
            let r = Ring::new(b, 1439, f, look::ACCENT).unwrap();
            s.send(b).unwrap();
            b.del(r.root).unwrap();
            old(b).unwrap();
            s.send(b).unwrap();
        }
    }

    #[test]
    fn rollers() {
        let rows = |f| hours(f, &mut [0; 200]).lines().map(str::to_string).collect::<Vec<_>>();
        assert_eq!((rows(HourFormat::TwentyFour).len(), &*rows(HourFormat::TwentyFour)[7]), (24, "07"));
        assert_eq!((rows(HourFormat::Twelve).len(), &*rows(HourFormat::Twelve)[12]), (24, "12 PM"));
        assert_eq!(minutes(&mut [0; 200]).lines().last(), Some("59"));
    }
}
