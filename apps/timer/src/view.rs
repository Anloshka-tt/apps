//! The screens, from cmf-look's components.

use crate::model::{Model, PRESETS, Run, clock, length};
use cmf_look::{self as look, Batch, Fill, Glyph, Lv, LvError, Obj, PICK_Y, ROUND_LEFT, ROUND_RIGHT, Readout, WHITE, dots};
use cmf_wp2_app::lv::Align;

/// The countdown: "59:59" in the big dots, "23:59:59" in the small ones.
pub const W: i32 = 240;
pub const PX: usize = dots::room((W * dots::height(dots::PITCH)) as usize);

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
    pub custom: Obj,
    pub presets: [Obj; PRESETS.len()],
}

impl List {
    pub fn new(b: &mut Batch, s: &mut impl Send, m: &Model, accent: i32) -> Result<List, LvError> {
        look::theme(b)?;
        let (root, _) = look::titled_list(b, "Timer", accent)?;
        let (custom, _, _) = look::value_row(b, root, "Custom", length(m.custom.into(), &mut [0; 11]))?;
        s.send(b)?;
        let mut presets = [root; PRESETS.len()];
        for (row, min) in presets.iter_mut().zip(PRESETS) {
            *row = look::row(b, root, length(min.into(), &mut [0; 11]))?.0;
            s.send(b)?;
        }
        Ok(List { root, custom, presets })
    }
}

pub struct Pick {
    pub root: Obj,
    /// Hours, minutes.
    pub rollers: [Obj; 2],
    pub ok: Obj,
}

impl Pick {
    pub fn new(b: &mut Batch, minutes: u16, accent: i32) -> Result<Pick, LvError> {
        look::theme(b)?;
        let root = look::layer(b)?;
        look::caption(b, root, "Hours and minutes")?;
        let mut rollers = [root; 2];
        for (i, (n, at, x)) in [(24, minutes / 60, -75), (60, minutes % 60, 75)].into_iter().enumerate() {
            rollers[i] = look::roller(b, root, 120, numbers(n, &mut [0; 180]), at.into(), accent)?;
            b.align(rollers[i], Align::Center, x, -12)?;
        }
        let ok = look::pill(b, root, Fill::Accent(accent), Glyph::Confirm)?.obj;
        b.knob(rollers[1])?;
        Ok(Pick { root, rollers, ok })
    }
}

/// "00\n01\n02", `n` rows.
fn numbers(n: usize, buf: &mut [u8; 180]) -> &str {
    for (i, c) in buf.chunks_exact_mut(3).enumerate() {
        c.copy_from_slice(&[b'0' + (i / 10) as u8, b'0' + (i % 10) as u8, b'\n']);
    }
    core::str::from_utf8(&buf[..3 * n - 1]).unwrap_or("")
}

pub struct Count {
    pub root: Obj,
    digits: Readout,
    bar: Obj,
    pub cancel: Obj,
    pub more: Obj,
}

impl Count {
    pub fn new(b: &mut Batch, px: &'static mut [u16], r: &Run, now: u32, accent: i32) -> Result<Count, LvError> {
        look::theme(b)?;
        let root = look::layer(b)?;
        look::caption(b, root, "Timer")?;
        let digits = Readout::new(b, root, px, W)?;
        let bar = look::progress(b, root, W, r.percent(now), accent)?;
        b.align(bar, Align::TopMid, 0, PICK_Y + 80)?;
        let cancel = look::round(b, root, ROUND_LEFT, Fill::Grey, Glyph::Cancel)?.obj;
        let more = look::round(b, root, ROUND_RIGHT, Fill::Grey, Glyph::Plus)?.obj;
        b.knob(root)?;
        let mut c = Count { root, digits, bar, cancel, more };
        c.update(b, r, now)?;
        Ok(c)
    }

    pub fn update(&mut self, b: &mut Batch, r: &Run, now: u32) -> Result<(), LvError> {
        let left = r.left(now).unwrap_or(0);
        let pitch = if left < 3600 { dots::PITCH } else { dots::SMALL };
        self.digits.show(b, clock(left, &mut [0; 8]), pitch, WHITE, None)?;
        b.align(self.digits.img, Align::TopMid, 0, PICK_Y + ((dots::height(dots::PITCH) - dots::height(pitch)) / 2) as i16)?;
        b.value(self.bar, r.percent(now), false)
    }
}

pub struct Ring {
    pub root: Obj,
    pub stop: Obj,
    pub more: Obj,
}

impl Ring {
    pub fn new(b: &mut Batch, accent: i32) -> Result<Ring, LvError> {
        look::theme(b)?;
        let (root, _) = look::titled_list(b, "Time is up", WHITE)?;
        let stop = look::action_row(b, root, "Stop", accent)?.0;
        let more = look::button_row(b, root, "1 min more")?.0;
        Ok(Ring { root, stop, more })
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
    use crate::model::MAX_MIN;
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
        let mut b = Batch::with_buf(Box::leak(Box::new([0; 2048])));
        let mut s = Checker(Table::new());
        let b = &mut b;
        let l = List::new(b, &mut s, &Model { custom: MAX_MIN, run: None }, look::ACCENT).unwrap();
        b.del(l.root).unwrap();
        let p = Pick::new(b, MAX_MIN, look::ACCENT).unwrap();
        s.send(b).unwrap();
        b.del(p.root).unwrap();
        let r = Run::new(0, MAX_MIN);
        let mut c = Count::new(b, Box::leak(Box::new([0; PX])), &r, 0, look::ACCENT).unwrap();
        s.send(b).unwrap();
        for left in [36_000, 3600, 3599, 1, 0] {
            c.update(b, &r, r.end - left).unwrap();
            s.send(b).unwrap();
        }
        b.del(c.root).unwrap();
        let r = Ring::new(b, look::ACCENT).unwrap();
        s.send(b).unwrap();
        b.del(r.root).unwrap();
        old(b).unwrap();
        s.send(b).unwrap();
    }

    #[test]
    fn it_fits() {
        assert!(dots::width("59:59", dots::PITCH) <= W && dots::width("23:59:59", dots::SMALL) <= W);
        assert_eq!(numbers(24, &mut [0; 180]).lines().last(), Some("23"));
        assert_eq!(numbers(60, &mut [0; 180]).lines().last(), Some("59"));
    }
}
