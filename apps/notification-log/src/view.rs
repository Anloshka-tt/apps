//! The screens, from cmf-look's components.

use crate::model::{self, APPS, Config, Message, PATTERNS};
use cmf_look::{self as look, Batch, Button, Confirm, Fill, Glyph, LvError, Obj, Switch, WHITE};

/// A batch holds 2048 bytes: the app sends it and starts the next one.
pub type Submit<'a> = &'a mut dyn FnMut(&mut Batch) -> Result<(), LvError>;

/// Messages on one page: the loader keeps 192 LVGL objects per app.
pub const PAGE: u32 = 10;

/// What a card of the first screen opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Message(u32),
    /// The page after the messages with this many newer ones.
    Older(u32),
    Vibration,
    Archive,
    Clear,
}

pub struct Home {
    pub list: (Obj, Obj),
    rows: [Option<(Obj, Act)>; PAGE as usize + 4],
    switch: Option<Switch>,
}

impl Home {
    /// `count` messages, `read(i)` gives the i-th newest; the page starts after `skip` of them.
    pub fn new(
        b: &mut Batch,
        (skip, count, archive): (u32, u32, bool),
        accent: i32,
        mut read: impl FnMut(u32) -> Option<Message>,
        submit: Submit,
    ) -> Result<Home, LvError> {
        look::theme(b)?;
        let list = look::titled_list(b, "Notifications", accent)?;
        let mut h = Home { list, rows: [None; PAGE as usize + 4], switch: None };
        let mut n = 0;
        let mut add = |o, act| {
            h.rows[n] = Some((o, act));
            n += 1;
        };
        submit(b)?;
        for m in (skip..count.min(skip + PAGE)).filter_map(&mut read) {
            let title = if m.title().is_empty() { model::app(m.kind()) } else { m.title() };
            let (o, ..) = look::value_row(b, list.0, title, model::split(m.text(), 80).0)?;
            add(o, Act::Message(m.seq()));
            submit(b)?;
        }
        if count == 0 {
            look::note(b, list.0, if archive { "New notifications will be kept here." } else { "New notifications aren't kept." })?;
        }
        if skip + PAGE < count {
            add(look::button_row(b, list.0, "Older")?.0, Act::Older(skip + PAGE));
        }
        if skip == 0 {
            add(look::value_row(b, list.0, "Vibration", "For each app")?.0, Act::Vibration);
            let (o, _, s) = look::switch_row(b, list.0, "Keep new ones", archive)?;
            add(o, Act::Archive);
            submit(b)?;
            if count > 0 {
                add(look::delete_row(b, list.0, "Clear", "All notifications", accent)?, Act::Clear);
            }
            h.switch = Some(s);
        }
        submit(b)?;
        Ok(h)
    }

    pub fn act(&self, o: Obj) -> Option<Act> {
        self.rows.iter().flatten().find(|r| r.0 == o).map(|r| r.1)
    }

    pub fn set_archive(&self, b: &mut Batch, on: bool) -> Result<(), LvError> {
        self.switch.map_or(Ok(()), |s| look::set_switch(b, s, on))
    }
}

/// One message in full. Returns the list; `b.del` takes it away.
pub fn message(b: &mut Batch, m: &Message, twelve: bool) -> Result<Obj, LvError> {
    let app = model::app(m.kind());
    let (list, _) = look::titled_list(b, if m.title().is_empty() { app } else { m.title() }, WHITE)?;
    // a label takes 128 bytes of the message's 180
    let (first, rest) = model::split(m.text(), 128);
    for part in [first, rest] {
        if !part.is_empty() {
            let l = look::note(b, list, part)?;
            look::ink(b, l, WHITE)?;
        }
    }
    look::fact(b, list, app, model::when(m.time(), twelve, &mut [0; model::WHEN]))?;
    Ok(list)
}

/// The apps with their patterns.
pub struct Apps {
    pub list: Obj,
    rows: [(Obj, Obj); APPS.len()],
}

impl Apps {
    pub fn new(b: &mut Batch, c: &Config, submit: Submit) -> Result<Apps, LvError> {
        let (list, _) = look::titled_list(b, "Vibration", WHITE)?;
        let mut a = Apps { list, rows: [(list, list); APPS.len()] };
        for (i, (_, name)) in APPS.iter().enumerate() {
            let (o, _, value) = look::value_row(b, list, name, c.pattern(i))?;
            a.rows[i] = (o, value);
            submit(b)?;
        }
        Ok(a)
    }

    pub fn app(&self, o: Obj) -> Option<usize> {
        self.rows.iter().position(|r| r.0 == o)
    }

    pub fn update(&self, b: &mut Batch, app: usize, c: &Config) -> Result<(), LvError> {
        b.text(self.rows[app].1, c.pattern(app))
    }
}

/// Picks the pattern of one app.
#[derive(Clone, Copy)]
pub struct Picker {
    pub root: Obj,
    pub roller: Obj,
    pub done: Button,
    pub app: usize,
    pub choice: u8,
}

impl Picker {
    pub fn new(b: &mut Batch, app: usize, choice: u8, accent: i32) -> Result<Picker, LvError> {
        let root = look::layer(b)?;
        look::caption(b, root, APPS[app].1)?;
        let mut options = [0u8; 80];
        let mut n = 0;
        for name in core::iter::once("Default").chain(PATTERNS.iter().map(|p| p.name)) {
            if n > 0 {
                options[n] = b'\n';
                n += 1;
            }
            options[n..n + name.len()].copy_from_slice(name.as_bytes());
            n += name.len();
        }
        let options = core::str::from_utf8(&options[..n]).unwrap_or("");
        let roller = look::roller(b, root, 300, options, choice.into(), accent)?;
        b.align(roller, look::Align::TopMid, 0, 96)?;
        let done = look::pill(b, root, Fill::Accent(accent), Glyph::Confirm)?;
        Ok(Picker { root, roller, done, app, choice })
    }
}

pub fn clear(b: &mut Batch, accent: i32) -> Result<Confirm, LvError> {
    look::confirm(b, "Clear all notifications?", accent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wp2_core::lvcmd::{self, Table};

    /// Every screen, in the order a user can open them, against the loader's own checker.
    #[test]
    fn every_batch_passes_the_loaders_checker() {
        let mut b = Batch::with_buf(Box::leak(Box::new([0; 2048])));
        let mut t = Table::new();
        let mut peak = 0;
        let mut submit = |b: &mut Batch| {
            assert_eq!(lvcmd::validate(b.bytes(), &t, 0b1111), Ok(()));
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut t, &r.unwrap());
            }
            peak = (1..=192).filter(|&i| t.class(i).is_some()).count().max(peak);
            b.clear();
            Ok(())
        };
        // the longest message there is
        let mut raw = [b'x'; model::REC];
        (raw[71], raw[255]) = (0, 0);
        let m = Message(raw);
        let mut cfg = Config { archive: true, choice: [0; APPS.len()] };

        let none = Home::new(&mut b, (0, 0, false), look::ACCENT, |_| None, &mut submit).unwrap();
        assert_eq!(none.rows.iter().flatten().count(), 2);
        b.del(none.list.0).unwrap();
        let last = Home::new(&mut b, (510, 512, true), look::ACCENT, |_| Some(m), &mut submit).unwrap();
        assert_eq!(last.rows.iter().flatten().count(), 2);
        b.del(last.list.0).unwrap();
        let home = Home::new(&mut b, (0, 512, true), look::ACCENT, |_| Some(m), &mut submit).unwrap();
        let acts: Vec<Act> = home.rows.iter().flatten().map(|r| home.act(r.0).unwrap()).collect();
        assert_eq!(acts[9..], [Act::Message(m.seq()), Act::Older(10), Act::Vibration, Act::Archive, Act::Clear]);
        home.set_archive(&mut b, false).unwrap();

        look::show(&mut b, home.list, false).unwrap();
        let page = message(&mut b, &m, true).unwrap();
        submit(&mut b).unwrap();
        b.del(page).unwrap();
        let apps = Apps::new(&mut b, &cfg, &mut submit).unwrap();
        let p = Picker::new(&mut b, 2, 7, look::ACCENT).unwrap();
        submit(&mut b).unwrap();
        b.del(p.root).unwrap();
        b.knob(apps.list).unwrap();
        cfg.choice[2] = 5;
        assert_eq!(apps.app(apps.rows[2].0), Some(2));
        apps.update(&mut b, 2, &cfg).unwrap();
        b.del(apps.list).unwrap();
        look::show(&mut b, home.list, true).unwrap();
        clear(&mut b, look::ACCENT).unwrap();
        submit(&mut b).unwrap();
        println!("{peak} objects");
    }
}
