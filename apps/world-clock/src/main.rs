//! world-clock: the time in up to eight cities, picked on the phone (`settings.html`). The page there works out when
//! each city changes its clocks (`model.rs`), so the times need no phone afterwards. As a page it's one swipe from the
//! watch face.
#![cfg_attr(target_os = "none", no_main, no_std)]

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod phone;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod view;

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(target_os = "none")]
mod device {
    use crate::model::{BLOB_MAX, CITIES, Now, Texts};
    use crate::phone::Fetch;
    use crate::view::View;
    use cmf_look::{self as look, Batch};
    use cmf_wp2_app::{Api, BUTTON, CROWN, HourFormat, MSG_MAX, PAUSE, RESUME};

    cmf_wp2_app::entry!(main);
    cmf_wp2_app::app_icon!();
    cmf_wp2_app::app_features!(cmf_wp2_app::PAGE);

    // off the 8 KiB stack
    static mut TEXTS: Texts = Texts::EMPTY;
    static mut FETCH: Fetch = Fetch::new();
    static mut BLOB: [u8; BLOB_MAX] = [0; BLOB_MAX];

    /// The watch's clock, and ms to its next minute.
    fn clock(api: &Api) -> (Now, u32) {
        let twelve = api.hour_format() == Some(HourFormat::Twelve);
        let Some(t) = api.time() else { return (Now { local: 0, offset: None, twelve }, 1000) };
        let offset = (t.utc_offset_min.unsigned_abs() <= 14 * 60).then_some(t.utc_offset_min);
        let left = 60_000 - (u32::from(t.second.min(59)) * 1000 + u32::from(t.millis.min(999)));
        (Now { local: (t.ms() / 60_000) as u32, offset, twelve }, left)
    }

    fn main(api: &'static Api) -> i32 {
        let Some(lv) = api.lv() else { return -95 };
        let Some(mut b) = Batch::new() else { return -1 };
        if look::font(&mut b).and_then(|_| b.submit(&lv)).is_err() {
            return 1;
        }
        // SAFETY: `main` runs once per load of the image, on one thread; these are the only references
        let (texts, fetch, blob) = unsafe {
            (&mut *core::ptr::addr_of_mut!(TEXTS), &mut *core::ptr::addr_of_mut!(FETCH), &mut *core::ptr::addr_of_mut!(BLOB))
        };
        let n = api.load(blob).clamp(0, BLOB_MAX as i32) as usize;
        texts.load(&blob[..n]);
        let mut cities = [None; CITIES];
        texts.cities(&mut cities);

        let accent = look::accent(api);
        let mut submit = |b: &mut Batch| b.submit(&lv);
        if look::theme(&mut b).is_err() {
            return 2;
        }
        let Ok(mut view) = View::new(&mut b, &cities, accent, &mut submit) else { return 2 };
        fetch.start(api.now());
        let (mut paused, mut relist) = (false, false);
        let mut msg = [0u8; MSG_MAX];
        loop {
            let mut wait = u32::MAX;
            if !paused {
                if let Some(q) = fetch.due(api.now()) {
                    api.send(q.as_bytes()); // no phone, a full outbox: the retry timer asks again
                }
                if relist {
                    relist = false;
                    texts.cities(&mut cities);
                    match view.close(&mut b).and_then(|_| View::new(&mut b, &cities, accent, &mut submit)) {
                        Ok(v) => view = v,
                        Err(_) => return 3,
                    }
                }
                let (now, left) = clock(api);
                if view.update(&mut b, &cities, now).and_then(|_| submit(&mut b)).is_err() {
                    return 3; // the SDK's handles no longer match the loader's
                }
                wait = left.min(fetch.wait(api.now()));
            }
            let e = api.event(wait);
            // every turn: the inbox holds 4 messages, a text comes in up to 6
            while let Some(m) = api.recv(&mut msg) {
                let Some(new) = fetch.take(m, api.now()) else { continue };
                if new == texts {
                    continue;
                }
                texts.clone_from(new);
                let n = texts.save(blob);
                api.save(&blob[..n]);
                relist = true;
            }
            match e.map(|e| e.kind) {
                Some(BUTTON) => return 0,
                Some(PAUSE) => paused = true,
                Some(RESUME) => {
                    paused = false;
                    fetch.start(api.now());
                }
                // a list scrolls by itself: the loader had the crown as the app opened
                Some(CROWN) => {
                    if b.knob(view.list).and_then(|_| submit(&mut b)).is_err() {
                        return 3;
                    }
                }
                _ => {}
            }
        }
    }
}
