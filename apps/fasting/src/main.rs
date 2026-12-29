//! fasting: an intermittent fast on the watch. It goes on with the app closed: a chip on the watch face shows how much
//! is left, and the watch's alarm opens the app at the goal.
#![cfg_attr(target_os = "none", no_main, no_std)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod view;

#[cfg(not(target_os = "none"))]
fn main() {}

// the confirm's X and check
cmf_look::glyph_slots!(2);

#[cfg(target_os = "none")]
mod device {
    use crate::model::{BLOB, Fast, Now};
    use crate::view::View;
    use cmf_look::{self as look, Batch, Confirm, Taps};
    use cmf_wp2_app::{ALARM, Api, BUTTON, CROWN, HourFormat, Ongoing, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();

    /// `None` until the watch has got the time.
    fn clock(api: &Api) -> Option<Now> {
        let t = api.time().filter(|t| t.year >= 2024)?;
        // ponytail: without a known zone the watch's time counts as UTC; a fast is off by the zone if it comes later
        let offset = if t.utc_offset_min.unsigned_abs() <= 14 * 60 { i32::from(t.utc_offset_min) } else { 0 };
        let utc = (t.ms() / 1000) as i64 - i64::from(offset) * 60;
        Some(Now { utc: utc as u32, offset, twelve: api.hour_format() == Some(HourFormat::Twelve) })
    }

    /// What goes on without the app. The Watch 3 Pro and older firmware have neither: the app still shows the fast.
    fn hand_over(api: &Api, f: &Fast, now: Now) {
        let run = f.run_ms(now);
        api.alarm(run.map_or(0, |(_, left)| left));
        api.ongoing(run.map(|(total_ms, left_ms)| Ongoing::Countdown { total_ms, left_ms }));
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(mut b) = Batch::new() else { return -1 };
        if look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        let mut blob = [0u8; BLOB];
        let n = api.load(&mut blob).clamp(0, BLOB as i32) as usize;
        let mut fast = Fast::load(&blob[..n]);
        let accent = look::accent(api);
        let Ok(view) = View::new(&mut b, accent) else { return 2 };
        if b.submit(&lv).is_err() {
            return 3;
        }
        if let Some(now) = clock(api).filter(|_| fast.on()) {
            hand_over(api, &fast, now); // a restart of the watch loses the chip
        }
        let mut taps = Taps::new();
        let mut asking: Option<Confirm> = None;
        let mut paused = false;
        loop {
            let now = clock(api);
            if !paused {
                // a refused batch leaves the screen as it was; the next minute draws it again
                let shown = now.unwrap_or(Now { utc: 0, offset: 0, twelve: false });
                if view.update(&mut b, &fast, shown).is_err() || b.submit(&lv).is_err() {
                    b.clear();
                }
            }
            let wait = if paused { u32::MAX } else { now.map_or(1000, |now| fast.wait(now)) };
            let Some(e) = api.event(wait) else { continue };
            match e.kind {
                BUTTON => return 0,
                PAUSE => {
                    taps.cancel();
                    paused = true;
                }
                RESUME => paused = false,
                ALARM => {
                    let Some(now) = clock(api) else { continue };
                    if !fast.reached(now) {
                        hand_over(api, &fast, now); // the watch's clock was set meanwhile
                    } else if e.x != 1 {
                        // 1: the watch has told already, over another app
                        api.notify("Fasting", "You reached your goal.");
                    }
                }
                CROWN => {
                    // the loader took the crown as the app opened: give it back to the list
                    if asking.is_none() && b.knob(view.list).and_then(|_| b.submit(&lv)).is_err() {
                        b.clear();
                    }
                }
                _ => {
                    let (Some(o), Some(now)) = (taps.event(&e, api.now()), clock(api)) else { continue };
                    if let Some(c) = asking {
                        if o != c.yes.obj && o != c.no.obj {
                            continue;
                        }
                        if o == c.yes.obj {
                            fast.end(now);
                        }
                        let _ = view.close(&mut b, c);
                        asking = None;
                        taps.screen_changed(api.now());
                    } else if o == view.button && fast.run_ms(now).is_some() {
                        asking = look::confirm(&mut b, "End this fast?", accent).ok();
                        taps.screen_changed(api.now());
                        continue;
                    } else if o == view.button && fast.on() {
                        fast.end(now);
                    } else if o == view.button {
                        fast.begin(now);
                    } else if o == view.top && !fast.on() {
                        fast.next_goal();
                    } else if o == view.start && fast.on() {
                        fast.earlier(now);
                    } else {
                        continue;
                    }
                    hand_over(api, &fast, now);
                    api.save(&fast.save());
                }
            }
        }
    }
}
