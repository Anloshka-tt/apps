//! An alarm clock. The watch keeps one alarm per app (`Api::alarm`) and opens the app when it is due; the app keeps the
//! list, sets the watch's alarm to the nearest one, rings and snoozes.
#![cfg_attr(target_os = "none", no_main, no_std)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod view;

#[cfg(not(target_os = "none"))]
fn main() {}

// one per different button glyph the app shows: the check, the confirm's X, the alert
cmf_look::glyph_slots!(3);

#[cfg(target_os = "none")]
mod device {
    use crate::model::{Alarm, BLOB, Due, State, clock, seconds};
    use crate::view::{self, Days, Edit, List, Pick, Ring};
    use cmf_look::{self as look, Batch, Confirm, Lv, LvError, Obj, Taps, changed};
    use cmf_wp2_app::{ALARM, Api, BUTTON, CROWN, Event, HourFormat, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    // the Watch 3 Pro has no alarms for apps, and its stock alarms are there
    cmf_wp2_app::app_features!(0, cmf_wp2_app::MODEL_WP2);

    const RING_MS: u32 = 120_000;
    const BUZZ_MS: u32 = 500;
    const BUZZ: (u16, u16) = (850, 150);
    /// An alarm that is overdue as the app opens comes as ALARM right away; without one the watch lost it.
    const OVERDUE_MS: u32 = 3000;

    enum Screen {
        List(List),
        /// The alarm's number.
        Edit(Edit, usize),
        Delete(Edit, usize, Confirm),
        Days(Days, usize),
        /// The alarm's number (`None`: a new one), the time picked.
        Pick(Pick, Option<usize>, u16),
        Ring(Ring, Buzz),
        Old(Obj),
    }

    struct Buzz {
        minute: u16,
        since: u32,
        next: u32,
        on: bool,
    }

    struct App {
        api: &'static Api,
        lv: Lv,
        b: Batch,
        m: State,
        format: HourFormat,
        accent: i32,
        screen: Option<Screen>,
        taps: Taps,
        /// `now()` when the app opened with an overdue alarm.
        overdue: Option<u32>,
    }

    fn main(api: &'static Api) -> i32 {
        let (Some(lv), Some(mut b)) = (api.lv(), Batch::new()) else { return -95 };
        if look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        api.own_back(true); // back goes a screen up, and the app ends by itself
        let mut blob = [0u8; BLOB];
        let n = api.load(&mut blob).clamp(0, BLOB as i32) as usize;
        let mut app = App {
            api,
            lv,
            b,
            m: State::load(&blob[..n]),
            format: api.hour_format().unwrap_or(HourFormat::TwentyFour),
            accent: look::accent(api),
            screen: None,
            taps: Taps::new(),
            overdue: None,
        };
        app.run().unwrap_or(2)
    }

    impl App {
        fn now(&self) -> u32 {
            self.api.time().map_or(0, |t| seconds(&t))
        }

        /// Another screen in place of the one shown.
        fn show(&mut self, new: impl FnOnce(&mut App) -> Result<Screen, LvError>) -> Result<(), LvError> {
            if let Some(old) = self.screen.take() {
                if let Screen::Delete(_, _, c) = &old {
                    self.b.del(c.root)?;
                }
                self.b.del(match old {
                    Screen::List(s) => s.root,
                    Screen::Edit(s, _) | Screen::Delete(s, ..) => s.root,
                    Screen::Days(s, _) => s.root,
                    Screen::Pick(s, ..) => s.root,
                    Screen::Ring(s, _) => s.root,
                    Screen::Old(o) => o,
                })?;
            }
            let s = new(self)?;
            self.b.submit(&self.lv)?;
            self.screen = Some(s);
            Ok(())
        }

        fn list(&mut self) -> Result<(), LvError> {
            let now = self.now();
            self.show(|a| Ok(Screen::List(List::new(&mut a.b, &mut &a.lv, &a.m, now, a.format, a.accent)?)))
        }

        fn edit(&mut self, i: usize) -> Result<(), LvError> {
            let Some(&al) = self.m.alarms().get(i) else { return self.list() };
            self.show(|a| Ok(Screen::Edit(Edit::new(&mut a.b, &mut &a.lv, &al, a.format, a.accent)?, i)))
        }

        fn pick(&mut self, i: Option<usize>) -> Result<(), LvError> {
            let minute = i.and_then(|i| self.m.alarms().get(i)).map_or(7 * 60, |a| a.minute);
            self.show(|a| Ok(Screen::Pick(Pick::new(&mut a.b, minute, a.format, a.accent)?, i, minute)))
        }

        /// Saves, and sets the watch's alarm to the first one after `from`. `false`: this watch has no alarms.
        fn arm(&mut self, from: u32) -> bool {
            let (now, ms) = self.api.time().map_or((0, 0), |t| (seconds(&t), u32::from(t.millis)));
            let next = self.m.next(from.max(now));
            self.m.armed = next.unwrap_or(0);
            self.api.save(&self.m.save());
            self.api.alarm(next.map_or(0, |at| ((at - now) * 1000).saturating_sub(ms).max(1))) == 0
        }

        /// The watch's alarm came, or was found lost. `told`: the user knows already.
        fn due(&mut self, told: bool) -> Result<(), LvError> {
            self.overdue = None;
            let (now, armed) = (self.now(), self.m.armed);
            let due = self.m.due(now);
            // the next one first: nothing that happens while this one rings may cost it
            self.arm(if due == Due::Nothing { now } else { armed });
            match due {
                Due::Ring(minute) if !told => {
                    self.api.keep_screen_on(true);
                    let ms = self.api.now();
                    let buzz = Buzz { minute, since: ms, next: ms, on: false };
                    return self.show(|a| Ok(Screen::Ring(Ring::new(&mut a.b, minute, a.format, a.accent)?, buzz)));
                }
                Due::Late(minute) if !told => {
                    self.api.notify("Missed alarm", clock(minute, self.format, &mut [0; 8]));
                }
                _ => {}
            }
            if matches!(self.screen, Some(Screen::Ring(..))) { Ok(()) } else { self.list() }
        }

        fn quiet(&mut self) {
            self.api.vibrate(0, BUZZ.1);
            self.api.keep_screen_on(false);
        }

        /// How long until something happens by itself; `None`: the app is done.
        fn tick(&mut self) -> Result<Option<u32>, LvError> {
            let (now, ms) = (self.now(), self.api.now());
            if let Some(since) = self.overdue {
                let waited = ms.wrapping_sub(since);
                if waited < OVERDUE_MS {
                    return Ok(Some(OVERDUE_MS - waited));
                }
                self.due(false)?;
            }
            let Some(Screen::Ring(_, z)) = &mut self.screen else { return Ok(Some(u32::MAX)) };
            if ms.wrapping_sub(z.since) >= RING_MS {
                let minute = z.minute;
                self.quiet();
                if !self.m.nobody(now, minute) {
                    self.api.notify("Missed alarm", clock(minute, self.format, &mut [0; 8]));
                }
                self.arm(now);
                return Ok(None);
            }
            let wait = z.next.wrapping_sub(ms) as i32;
            if wait > 0 {
                return Ok(Some(wait as u32));
            }
            z.on = !z.on;
            z.next = ms.wrapping_add(BUZZ_MS);
            // refused under a popup: tried again at the next turn
            self.api.vibrate(if z.on { BUZZ.0 } else { 0 }, BUZZ.1);
            Ok(Some(BUZZ_MS))
        }

        fn run(&mut self) -> Result<i32, LvError> {
            let now = self.now();
            if self.m.armed != 0 && self.m.armed <= now {
                self.overdue = Some(self.api.now());
            } else if !self.arm(now) {
                self.show(|a| Ok(Screen::Old(view::old(&mut a.b)?)))?;
            }
            if self.screen.is_none() {
                self.list()?;
            }
            while let Some(wait) = self.tick()? {
                let Some(e) = self.api.event(wait) else { continue };
                if self.event(&e)? {
                    break;
                }
            }
            Ok(0)
        }

        /// The alarm on the screen rings again in nine minutes, or not.
        fn end(&mut self, snooze: bool) {
            let now = self.now();
            if let Some(Screen::Ring(_, z)) = &self.screen {
                let minute = z.minute;
                self.m.stop();
                if snooze {
                    self.m.snooze(now, minute);
                }
            }
            self.quiet();
            self.arm(now);
        }

        /// `true`: the app ends.
        fn event(&mut self, e: &Event) -> Result<bool, LvError> {
            match e.kind {
                BUTTON => {
                    self.taps.cancel();
                    match self.screen {
                        Some(Screen::Edit(..) | Screen::Pick(_, None, _)) => self.list()?,
                        Some(Screen::Days(_, i) | Screen::Pick(_, Some(i), _) | Screen::Delete(_, i, _)) => self.edit(i)?,
                        Some(Screen::Ring(..)) => {
                            self.end(true);
                            return Ok(true);
                        }
                        _ => return Ok(true),
                    }
                }
                PAUSE => self.taps.cancel(),
                RESUME => {}
                ALARM => {
                    self.taps.cancel();
                    self.due(e.x == 1)?;
                }
                CROWN => {
                    // lists and rollers turn by themselves and send none: the loader took the crown as the app opened
                    let own = match &self.screen {
                        Some(Screen::List(s)) => s.root,
                        Some(Screen::Edit(s, _)) => s.root,
                        Some(Screen::Days(s, _)) => s.root,
                        Some(Screen::Pick(s, ..)) => s.rollers[0],
                        Some(Screen::Ring(s, _)) => s.root,
                        _ => return Ok(false),
                    };
                    self.b.knob(own)?;
                    self.b.submit(&self.lv)?;
                }
                _ => return self.touch(e),
            }
            Ok(false)
        }

        /// Changes alarm `i` and keeps it; its new number.
        fn change(&mut self, i: Option<usize>, a: Alarm) -> Option<usize> {
            let i = self.m.put(i, a);
            let now = self.now();
            // an overdue one is not forgotten: its ALARM sets the next
            if self.overdue.is_none() {
                self.arm(now);
            }
            i
        }

        fn touch(&mut self, e: &Event) -> Result<bool, LvError> {
            if let Some(Screen::Pick(p, _, minute)) = &mut self.screen {
                for (i, &r) in p.rollers.iter().enumerate() {
                    let Some(v) = changed(e, r) else { continue };
                    let v = v.clamp(0, if i == 0 { 23 } else { 59 }) as u16;
                    *minute = if i == 0 { v * 60 + *minute % 60 } else { *minute / 60 * 60 + v };
                    // the crown turns the one touched last
                    self.b.knob(r)?;
                    return self.b.submit(&self.lv).map(|_| false);
                }
            }
            let Some(o) = self.taps.event(e, self.api.now()) else { return Ok(false) };
            let alarm = |a: &App, i: usize| a.m.alarms().get(i).copied().unwrap_or_default();
            match &self.screen {
                Some(Screen::List(l)) => {
                    if l.add == Some(o) {
                        self.pick(None)?;
                    } else if l.snooze == Some(o) {
                        self.m.stop();
                        let now = self.now();
                        self.arm(now);
                        self.list()?;
                    } else if let Some(i) = l.alarms.iter().position(|&r| r == Some(o)) {
                        self.edit(i)?;
                    } else {
                        return Ok(false);
                    }
                }
                Some(Screen::Edit(s, i)) => {
                    let (i, a) = (*i, alarm(self, *i));
                    if o == s.on {
                        look::set_switch(&mut self.b, s.switch, !a.on)?;
                        self.b.submit(&self.lv)?;
                        let new = self.change(Some(i), Alarm { on: !a.on, ..a });
                        if let (Some(Screen::Edit(_, i)), Some(new)) = (&mut self.screen, new) {
                            *i = new;
                        }
                        return Ok(false);
                    } else if o == s.time {
                        self.pick(Some(i))?;
                    } else if o == s.days {
                        self.show(|x| Ok(Screen::Days(Days::new(&mut x.b, &mut &x.lv, a.days)?, i)))?;
                    } else if o == s.delete {
                        let c = look::confirm(&mut self.b, "Delete this alarm?", self.accent)?;
                        self.b.submit(&self.lv)?;
                        if let Some(Screen::Edit(s, i)) = self.screen.take() {
                            self.screen = Some(Screen::Delete(s, i, c));
                        }
                    }
                }
                Some(Screen::Delete(_, i, c)) => {
                    let i = *i;
                    if o == c.yes.obj {
                        self.m.remove(i);
                        let now = self.now();
                        self.arm(now);
                        self.list()?;
                    } else if o == c.no.obj {
                        self.edit(i)?;
                    } else {
                        return Ok(false);
                    }
                }
                Some(Screen::Days(d, i)) => {
                    let Some(day) = d.rows.iter().position(|r| r.0 == o) else { return Ok(false) };
                    let (i, a) = (*i, alarm(self, *i));
                    let days = a.days ^ 1 << day;
                    look::set_switch(&mut self.b, d.rows[day].1, days & 1 << day != 0)?;
                    self.b.submit(&self.lv)?;
                    let new = self.change(Some(i), Alarm { days, ..a });
                    if let (Some(Screen::Days(_, i)), Some(new)) = (&mut self.screen, new) {
                        *i = new;
                    }
                    return Ok(false);
                }
                Some(Screen::Pick(p, i, minute)) if o == p.ok => {
                    let (i, minute) = (*i, *minute);
                    let old = i.map_or(Alarm::default(), |i| alarm(self, i));
                    match self.change(i, Alarm { minute, on: true, ..old }) {
                        Some(i) => self.edit(i)?,
                        None => self.list()?,
                    }
                }
                Some(Screen::Ring(r, _)) if o == r.stop || o == r.snooze => {
                    let snooze = o == r.snooze;
                    self.end(snooze);
                    return Ok(true);
                }
                _ => return Ok(false),
            }
            self.taps.screen_changed(self.api.now());
            Ok(false)
        }
    }
}
