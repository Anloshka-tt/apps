//! A kitchen timer that runs while the app is closed and the watch sleeps: the watch itself keeps the alarm
//! (`Api::alarm`) and opens the app when it is due.
#![cfg_attr(target_os = "none", no_main, no_std)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod view;

#[cfg(not(target_os = "none"))]
fn main() {}

// one per different button glyph the app shows: the picker's check, the countdown's X and plus, the alert
cmf_look::glyph_slots!(4);

#[cfg(target_os = "none")]
mod device {
    use crate::model::{BLOB, Model, PRESETS, Run, seconds};
    use crate::view::{self, Count, List, PX, Pick, Ring};
    use cmf_look::{self as look, Batch, Lv, LvError, Obj, Taps, changed, dots};
    use cmf_wp2_app::{ALARM, Api, BUTTON, CROWN, Event, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    // the Watch 3 Pro has no alarms for apps, and its stock timer is there
    cmf_wp2_app::app_features!(0, cmf_wp2_app::MODEL_WP2);

    /// It buzzes this long, then leaves a notification.
    const RING_MS: u32 = 120_000;
    const BUZZ_MS: u32 = 500;
    const BUZZ: (u16, u16) = (850, 150);

    static mut DIGITS: dots::Pixels<PX> = dots::Pixels::new();

    enum Screen {
        List(List),
        Pick(Pick, u16),
        Count(Count, Run),
        /// Since when, when the motor turns next, whether it is on.
        Ring(Ring, u32, u32, bool),
        Old(Obj),
    }

    struct App {
        api: &'static Api,
        lv: Lv,
        b: Batch,
        m: Model,
        accent: i32,
        screen: Option<Screen>,
        taps: Taps,
        paused: bool,
    }

    fn main(api: &'static Api) -> i32 {
        let (Some(lv), Some(mut b)) = (api.lv(), Batch::new()) else { return -95 };
        if look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        api.own_back(true); // back goes a screen up, and the app ends by itself
        let mut blob = [0u8; BLOB];
        let n = api.load(&mut blob).clamp(0, BLOB as i32) as usize;
        let (m, accent) = (Model::load(&blob[..n]), look::accent(api));
        let mut app = App { api, lv, b, m, accent, screen: None, taps: Taps::new(), paused: false };
        app.run().unwrap_or(2)
    }

    impl App {
        fn now(&self) -> u32 {
            self.api.time().map_or(0, |t| seconds(&t))
        }

        /// Another screen in place of the one shown.
        fn show(&mut self, new: impl FnOnce(&mut App) -> Result<Screen, LvError>) -> Result<(), LvError> {
            if let Some(old) = self.screen.take() {
                self.b.del(match old {
                    Screen::List(s) => s.root,
                    Screen::Pick(s, _) => s.root,
                    Screen::Count(s, _) => s.root,
                    Screen::Ring(s, ..) => s.root,
                    Screen::Old(o) => o,
                })?;
            }
            let s = new(self)?;
            self.b.submit(&self.lv)?;
            self.screen = Some(s);
            Ok(())
        }

        fn list(&mut self) -> Result<(), LvError> {
            self.show(|a| Ok(Screen::List(List::new(&mut a.b, &mut &a.lv, &a.m, a.accent)?)))
        }

        /// Counts `r` down: the watch's alarm first, then the screen.
        fn start(&mut self, r: Run) -> Result<(), LvError> {
            let now = self.now();
            if self.api.alarm(r.left(now).unwrap_or(0).max(1) * 1000) != 0 {
                self.keep(None);
                return self.show(|a| Ok(Screen::Old(view::old(&mut a.b)?)));
            }
            self.keep(Some(r));
            self.show(|a| {
                // SAFETY: one Count at a time is on the screen, and the old one's image went in this batch or before
                let px = unsafe { &mut (*core::ptr::addr_of_mut!(DIGITS)).0 };
                Ok(Screen::Count(Count::new(&mut a.b, px, &r, now, a.accent)?, r))
            })
        }

        fn keep(&mut self, run: Option<Run>) {
            self.m.run = run;
            self.api.save(&self.m.save());
        }

        fn stop(&mut self) {
            self.api.alarm(0);
            self.keep(None);
        }

        fn quiet(&mut self) {
            self.api.vibrate(0, BUZZ.1);
            self.api.keep_screen_on(false);
        }

        /// What the screen does by itself; how long until it does it again. `Err(Some)`: the app is done.
        fn tick(&mut self) -> Result<u32, Option<LvError>> {
            let (now, ms) = (self.now(), self.api.now());
            match &mut self.screen {
                Some(Screen::Count(c, r)) if !self.paused => {
                    c.update(&mut self.b, r, now).and_then(|_| self.b.submit(&self.lv)).map_err(Some)?;
                    Ok(1000 - self.api.time().map_or(0, |t| u32::from(t.millis.min(990))))
                }
                Some(Screen::Ring(_, since, next, on)) => {
                    if ms.wrapping_sub(*since) >= RING_MS {
                        self.quiet();
                        self.api.notify("Timer", "Time is up");
                        return Err(None);
                    }
                    let wait = next.wrapping_sub(ms) as i32;
                    if wait > 0 {
                        return Ok(wait as u32);
                    }
                    *on = !*on;
                    // refused under a popup: tried again at the next turn
                    self.api.vibrate(if *on { BUZZ.0 } else { 0 }, BUZZ.1);
                    *next = ms.wrapping_add(BUZZ_MS);
                    Ok(BUZZ_MS)
                }
                _ => Ok(u32::MAX),
            }
        }

        fn run(&mut self) -> Result<i32, LvError> {
            let now = self.now();
            match self.m.run {
                // over, or the clock was moved: if it is only just due, its ALARM is on the way
                Some(r) if r.left(now).is_some_and(|l| l > 0) => self.start(r)?,
                _ => self.list()?,
            }
            loop {
                let wait = match self.tick() {
                    Ok(ms) => ms,
                    Err(None) => return Ok(0),
                    Err(Some(e)) => return Err(e),
                };
                let Some(e) = self.api.event(wait) else { continue };
                if self.event(&e)? {
                    return Ok(0);
                }
            }
        }

        /// `true`: the app ends.
        fn event(&mut self, e: &Event) -> Result<bool, LvError> {
            match e.kind {
                BUTTON => {
                    self.taps.cancel();
                    match self.screen {
                        Some(Screen::Pick(..)) => self.list()?,
                        Some(Screen::Ring(..)) => {
                            self.quiet();
                            return Ok(true);
                        }
                        _ => return Ok(true),
                    }
                }
                PAUSE => {
                    self.taps.cancel();
                    self.paused = true;
                }
                RESUME => self.paused = false,
                ALARM => {
                    self.taps.cancel();
                    self.stop();
                    if e.x == 1 {
                        // the watch rang over another app already
                        self.list()?;
                    } else {
                        self.api.keep_screen_on(true);
                        let ms = self.api.now();
                        self.show(|a| Ok(Screen::Ring(Ring::new(&mut a.b, a.accent)?, ms, ms, false)))?;
                    }
                }
                CROWN => {
                    // lists and rollers turn by themselves and send none: the loader took the crown as the app opened
                    let own = match &self.screen {
                        Some(Screen::List(l)) => l.root,
                        Some(Screen::Pick(p, _)) => p.rollers[1],
                        Some(Screen::Ring(r, ..)) => r.root,
                        _ => return Ok(false),
                    };
                    self.b.knob(own)?;
                    self.b.submit(&self.lv)?;
                }
                _ => return self.touch(e),
            }
            Ok(false)
        }

        fn touch(&mut self, e: &Event) -> Result<bool, LvError> {
            if let Some(Screen::Pick(p, minutes)) = &mut self.screen {
                for (i, &r) in p.rollers.iter().enumerate() {
                    let Some(v) = changed(e, r) else { continue };
                    let v = v.clamp(0, 59) as u16;
                    *minutes = if i == 0 { v * 60 + *minutes % 60 } else { *minutes / 60 * 60 + v };
                    // the crown turns the one touched last
                    self.b.knob(r)?;
                    return self.b.submit(&self.lv).map(|_| false);
                }
            }
            let Some(o) = self.taps.event(e, self.api.now()) else { return Ok(false) };
            let now = self.now();
            match &self.screen {
                Some(Screen::List(l)) => {
                    if o == l.custom {
                        let m = self.m.custom;
                        self.show(|a| Ok(Screen::Pick(Pick::new(&mut a.b, m, a.accent)?, m)))?;
                    } else if let Some(i) = l.presets.iter().position(|&p| p == o) {
                        self.start(Run::new(now, PRESETS[i]))?;
                    }
                }
                Some(Screen::Pick(p, minutes)) if o == p.ok => {
                    self.m.custom = (*minutes).max(1);
                    self.start(Run::new(now, self.m.custom))?;
                }
                Some(Screen::Count(c, r)) => {
                    if o == c.cancel {
                        self.stop();
                        self.list()?;
                    } else if o == c.more {
                        self.start(r.more(now))?;
                    }
                }
                Some(Screen::Ring(r, ..)) => {
                    if o == r.stop {
                        self.quiet();
                        return Ok(true);
                    }
                    if o == r.more {
                        self.quiet();
                        self.start(Run::new(now, 1))?;
                    }
                }
                _ => return Ok(false),
            }
            self.taps.screen_changed(self.api.now());
            Ok(false)
        }
    }
}
