//! notification-log: the watch's notifications beyond the stock's last ten, and a vibration of its own for each app.
//! The firmware (stub 36) keeps up to 512 in this app's file `nlog` and reads the switch and the vibrations from its
//! `ncfg` (`model.rs`); it does both while the app is closed. Nothing leaves the watch, and deleting the app deletes
//! them. The SDK's example `inbox`, on cmf-look's components.
#![cfg_attr(target_os = "none", no_main, no_std)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod view;

#[cfg(not(target_os = "none"))]
fn main() {}

// the confirm's X and check, which is the picker's too
cmf_look::glyph_slots!(2);

#[cfg(target_os = "none")]
mod device {
    use crate::model::{self, APPS, CFG, CFG_LEN, Config, LOG, Message, PATTERNS, REC, RECS};
    use crate::view::{self, Act, Apps, Home, Picker};
    use cmf_look::{self as look, Batch, Confirm, Glyph, LvError, Obj, Taps};
    use cmf_wp2_app::{Api, BUTTON, CROWN, Event, HourFormat, LV, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    // the Watch 3 Pro has neither files nor the archive
    cmf_wp2_app::app_features!(0, cmf_wp2_app::MODEL_WP2);

    fn read(api: &Api, at: usize) -> Option<Message> {
        let mut m = Message([0; REC]);
        (api.file_read(LOG, at, &mut m.0) == REC as i32).then_some(m)
    }

    /// The loader keeps the last file read open, and a message that comes then is not seen: leaves another one open.
    fn close_log(api: &Api) {
        api.file_read(CFG, 0, &mut [0; 1]);
    }

    /// The first start turns the archive on: that is what the app is for. `None` on a loader without files.
    fn load(api: &Api) -> Option<Config> {
        let mut b = [0; CFG_LEN];
        let n = api.file_read(CFG, 0, &mut b).max(0) as usize;
        Config::read(&b[..n]).or_else(|| {
            let c = Config { archive: true, choice: [0; APPS.len()] };
            save(api, &c).then_some(c)
        })
    }

    fn save(api: &Api, c: &Config) -> bool {
        let mut b = [0; CFG_LEN];
        let n = c.write(&mut b);
        api.file_write(CFG, &b[..n], false) >= 0
    }

    /// Plays pattern `p` as a notification would sound; the user's next move ends it and is returned.
    fn play(api: &Api, p: usize) -> Option<Event> {
        let from = api.now();
        let wait = |until: u16| loop {
            let left = from.wrapping_add(until.into()).wrapping_sub(api.now()) as i32;
            if left <= 0 {
                return None;
            }
            match api.event(left as u32) {
                Some(e) if matches!(e.kind, LV | BUTTON | PAUSE) => return Some(e),
                _ => {}
            }
        };
        let mut next = None;
        for (at, on) in (0..).map_while(|i| model::pulse(&PATTERNS[p].ms, i)) {
            next = wait(at);
            if next.is_none() {
                api.vibrate(1000, 150);
                next = wait(at + on);
                api.vibrate(0, 150);
            }
            if next.is_some() {
                break;
            }
        }
        next
    }

    fn home(api: &Api, b: &mut Batch, skip: u32, archive: bool, accent: i32, submit: view::Submit) -> Result<Home, LvError> {
        let last = model::newest(|i| {
            let mut b = [0; 4];
            if api.file_read(LOG, i as usize * REC, &mut b) == 4 { u32::from_le_bytes(b) } else { 0 }
        });
        let h = Home::new(b, (skip, last.min(RECS), archive), accent, |i| read(api, model::offset(last - i)), submit);
        close_log(api);
        h
    }

    /// What covers the first screen.
    enum Over {
        Nothing,
        Message(Obj),
        Apps(Apps),
        Pick(Apps, Picker),
        Clear(Confirm),
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(mut b) = Batch::new() else { return -1 };
        if look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        match run(api, &mut b, &mut |b| b.submit(&lv)) {
            Ok(()) => 0,
            Err(LvError::Code(c)) => c,
            Err(_) => 2,
        }
    }

    fn run(api: &Api, b: &mut Batch, submit: view::Submit) -> Result<(), LvError> {
        let accent = look::accent(api);
        let Some(mut cfg) = load(api) else {
            look::theme(b)?;
            let root = look::layer(b)?;
            look::empty(b, root, Glyph::Alert, "Needs a newer App Loader")?;
            submit(b)?;
            while !api.event(u32::MAX).is_some_and(|e| e.kind == BUTTON) {}
            return Ok(());
        };
        api.own_back(true); // the right swipe closes what is on top
        let mut skip = 0;
        let mut first = home(api, b, skip, cfg.archive, accent, submit)?;
        let mut over = Over::Nothing;
        let mut taps = Taps::new();
        let mut pending = None;
        // a popup covered the app: its message is in the archive by now
        let mut stale = false;
        loop {
            submit(b)?;
            let Some(e) = pending.take().or_else(|| api.event(u32::MAX)) else { continue };
            // the page to build the first screen for, again or anew
            let mut go = None;
            match e.kind {
                PAUSE => {
                    taps.cancel();
                    stale = true;
                }
                RESUME if stale && skip == 0 && matches!(over, Over::Nothing) => go = Some(0),
                BUTTON => {
                    taps.cancel();
                    match core::mem::replace(&mut over, Over::Nothing) {
                        Over::Nothing if skip == 0 => return Ok(()),
                        Over::Nothing => go = Some(0),
                        Over::Message(o) | Over::Apps(Apps { list: o, .. }) => {
                            b.del(o)?;
                            look::show(b, first.list, true)?;
                            go = (stale && skip == 0).then_some(0);
                        }
                        Over::Pick(a, p) => {
                            b.del(p.root)?;
                            b.knob(a.list)?;
                            over = Over::Apps(a);
                        }
                        Over::Clear(c) => {
                            b.del(c.root)?;
                            b.knob(first.list.0)?;
                        }
                    }
                }
                // a list scrolls by itself: the loader had the crown as the app opened
                CROWN if matches!(over, Over::Nothing) => b.knob(first.list.0)?,
                _ => {
                    let now = api.now();
                    if let Over::Pick(_, p) = &mut over
                        && let Some(v) = look::changed(&e, p.roller)
                    {
                        p.choice = v.clamp(0, PATTERNS.len() as i32) as u8;
                        if let Some(i) = p.choice.checked_sub(1) {
                            pending = play(api, i.into());
                        }
                        continue;
                    }
                    let Some(o) = taps.event(&e, now) else { continue };
                    over = match (core::mem::replace(&mut over, Over::Nothing), first.act(o)) {
                        (Over::Nothing, Some(Act::Message(seq))) => match read(api, model::offset(seq)).filter(|m| m.seq() == seq) {
                            Some(m) => {
                                close_log(api);
                                look::show(b, first.list, false)?;
                                taps.screen_changed(now);
                                Over::Message(view::message(b, &m, api.hour_format() == Some(HourFormat::Twelve))?)
                            }
                            None => Over::Nothing, // overwritten meanwhile
                        },
                        (Over::Nothing, Some(Act::Older(n))) => {
                            taps.screen_changed(now);
                            go = Some(n);
                            Over::Nothing
                        }
                        (Over::Nothing, Some(Act::Vibration)) => {
                            look::show(b, first.list, false)?;
                            taps.screen_changed(now);
                            Over::Apps(Apps::new(b, &cfg, submit)?)
                        }
                        (Over::Nothing, Some(Act::Archive)) => {
                            cfg.archive = !cfg.archive;
                            save(api, &cfg);
                            first.set_archive(b, cfg.archive)?;
                            Over::Nothing
                        }
                        (Over::Nothing, Some(Act::Clear)) => {
                            taps.screen_changed(now);
                            Over::Clear(view::clear(b, accent)?)
                        }
                        (Over::Clear(c), _) if o == c.yes.obj || o == c.no.obj => {
                            taps.screen_changed(now);
                            b.del(c.root)?;
                            b.knob(first.list.0)?;
                            if o == c.yes.obj {
                                api.file_delete(LOG);
                                go = Some(0);
                            }
                            Over::Nothing
                        }
                        (Over::Apps(a), _) => match a.app(o) {
                            Some(i) => {
                                taps.screen_changed(now);
                                let p = Picker::new(b, i, cfg.choice[i], accent)?;
                                Over::Pick(a, p)
                            }
                            None => Over::Apps(a),
                        },
                        (Over::Pick(a, p), _) if o == p.done.obj => {
                            taps.screen_changed(now);
                            cfg.choice[p.app] = p.choice;
                            save(api, &cfg);
                            a.update(b, p.app, &cfg)?;
                            b.del(p.root)?;
                            b.knob(a.list)?;
                            Over::Apps(a)
                        }
                        (same, _) => same,
                    };
                }
            }
            if let Some(n) = go {
                skip = n;
                stale = false;
                b.del(first.list.0)?;
                first = home(api, b, skip, cfg.archive, accent, submit)?;
            }
        }
    }
}
