//! The alarms and when they ring, without the screen: tested on the computer.

use cmf_wp2_app::{HourFormat, Time};

pub const MAX: usize = 8;
const DAY: u32 = 86_400;
pub const SNOOZE: u32 = 9 * 60;
/// An alarm nobody stops snoozes by itself; after this many rings it gives up.
pub const RINGS: u8 = 3;
/// Rung later than this (the watch was off), it is only told about.
const LATE: u32 = 3600;
pub const BLOB: usize = 12 + 3 * MAX;
pub const EVERY_DAY: u8 = 0x7F;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Alarm {
    /// Minutes since midnight.
    pub minute: u16,
    /// Bit 0 = Monday; 0 = once, at the next such time.
    pub days: u8,
    pub on: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    alarms: [Alarm; MAX],
    n: usize,
    /// What the watch's one alarm (`Api::alarm`) is set to, local [`seconds`]; 0 = none.
    pub armed: u32,
    /// When a snoozed alarm rings again, 0 = none; its time of day; how often it rang with nobody there.
    pub snooze: u32,
    snoozed: u16,
    missed: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Due {
    /// The alarm of this time of day.
    Ring(u16),
    Late(u16),
    /// The clock was moved: not yet.
    Nothing,
}

/// Local seconds since 2000-01-01.
// ponytail: an alarm set before the clock moves (travel, summer time) rings by the old one until the app is opened;
// the stub would have to tell apps about a clock change
pub fn seconds(t: &Time) -> u32 {
    let (y, m) = (u32::from(t.year.clamp(2000, 2130)) - 2000, u32::from(t.month.clamp(1, 12)));
    // days before the month in a year that starts in March
    let (y, m) = if m > 2 { (y + 1, m - 3) } else { (y, m + 9) };
    let days = y * 365 + (y + 3) / 4 + (153 * m + 2) / 5 + u32::from(t.day.clamp(1, 31)) - 1 - 306;
    ((days * 24 + u32::from(t.hour)) * 60 + u32::from(t.minute)) * 60 + u32::from(t.second)
}

impl Alarm {
    /// The first time it rings after `now`, on or off.
    fn next(&self, now: u32) -> u32 {
        let today = now / DAY;
        (today..)
            // 2000-01-01 was a Saturday
            .filter(|d| self.days & EVERY_DAY == 0 || self.days & 1 << ((d + 5) % 7) != 0)
            .map(|d| d * DAY + u32::from(self.minute) * 60)
            .find(|&at| at > now)
            .unwrap_or(0)
    }
}

impl State {
    pub fn alarms(&self) -> &[Alarm] {
        &self.alarms[..self.n]
    }

    /// Puts `a` in place of number `i`, or adds it; they stay in order of time. Returns its new number.
    pub fn put(&mut self, i: Option<usize>, a: Alarm) -> Option<usize> {
        let i = i.or_else(|| (self.n < MAX).then(|| (self.n, self.n += 1).0))?;
        *self.alarms[..self.n].get_mut(i)? = a;
        self.alarms[..self.n].sort_unstable_by_key(|a| a.minute);
        self.alarms().iter().position(|x| *x == a)
    }

    pub fn remove(&mut self, i: usize) {
        if i < self.n {
            self.alarms.copy_within(i + 1.., i);
            self.n -= 1;
        }
    }

    /// When the watch has to wake up next after `now`.
    pub fn next(&self, now: u32) -> Option<u32> {
        let on = self.alarms().iter().filter(|a| a.on).map(|a| a.next(now));
        on.chain([self.snooze].into_iter().filter(|&s| s > now)).min()
    }

    /// The watch's alarm came: what rings. One without days is off from now on. Set the next one from
    /// `now.max(armed)`, which was read before.
    pub fn due(&mut self, now: u32) -> Due {
        let at = core::mem::take(&mut self.armed);
        // the watch's clocks may differ by a little
        if at == 0 || at > now + 90 {
            return Due::Nothing;
        }
        let mut minute = None;
        if self.snooze != 0 && self.snooze <= at {
            minute = Some(self.snoozed);
            self.snooze = 0;
        }
        for a in self.alarms[..self.n].iter_mut().filter(|a| a.on && a.next(at - 1) == at) {
            minute = Some(a.minute);
            a.on = a.days & EVERY_DAY != 0;
            self.missed = 0;
        }
        match minute {
            None => Due::Nothing,
            Some(m) if now > at + LATE => Due::Late(m),
            Some(m) => Due::Ring(m),
        }
    }

    pub fn snooze(&mut self, now: u32, minute: u16) {
        (self.snooze, self.snoozed) = (now + SNOOZE, minute);
    }

    /// Nobody stopped it: `true` = it rings again, `false` = it gave up.
    pub fn nobody(&mut self, now: u32, minute: u16) -> bool {
        self.missed += 1;
        let again = self.missed < RINGS;
        if again { self.snooze(now, minute) } else { self.missed = 0 }
        again
    }

    pub fn stop(&mut self) {
        (self.snooze, self.missed) = (0, 0);
    }

    pub fn save(&self) -> [u8; BLOB] {
        let mut b = [0; BLOB];
        b[..4].copy_from_slice(&self.armed.to_le_bytes());
        b[4..8].copy_from_slice(&self.snooze.to_le_bytes());
        b[8..10].copy_from_slice(&self.snoozed.to_le_bytes());
        (b[10], b[11]) = (self.missed, self.n as u8);
        for (c, a) in b[12..].chunks_exact_mut(3).zip(self.alarms()) {
            let [l, h] = a.minute.to_le_bytes();
            c.copy_from_slice(&[l, h, a.days | u8::from(a.on) << 7]);
        }
        b
    }

    /// The saved bytes, or no alarms when they are not this app's.
    pub fn load(b: &[u8]) -> State {
        let mut s = State::default();
        if b.len() != BLOB || usize::from(b[11]) > MAX {
            return s;
        }
        let u = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        s = State { n: b[11].into(), armed: u(0), snooze: u(4), snoozed: (u(8) as u16).min(1439), missed: b[10], ..s };
        for (c, a) in b[12..].chunks_exact(3).zip(&mut s.alarms[..s.n]) {
            *a = Alarm { minute: u16::from_le_bytes([c[0], c[1]]).min(1439), days: c[2] & EVERY_DAY, on: c[2] >> 7 == 1 };
        }
        s
    }
}

/// "07:30", "7:30 AM".
pub fn clock(minute: u16, format: HourFormat, buf: &mut [u8; 8]) -> &str {
    let (h, m) = ((minute / 60) as u8, (minute % 60) as u8);
    let twelve = format == HourFormat::Twelve;
    let shown = if twelve { (h + 11) % 12 + 1 } else { h };
    let half = if h < 12 { b'A' } else { b'P' };
    *buf = [b'0' + shown / 10, b'0' + shown % 10, b':', b'0' + m / 10, b'0' + m % 10, b' ', half, b'M'];
    let text = if twelve { &buf[usize::from(shown < 10)..] } else { &buf[..5] };
    core::str::from_utf8(text).unwrap_or("")
}

pub const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// "Once", "Every day", "Weekdays", "Weekends", "Mon Wed Fri", and "Off" before it.
pub fn repeat<'a>(a: &Alarm, buf: &'a mut [u8; 32]) -> &'a str {
    let mut n = 0;
    let mut push = |s: &str| {
        buf[n..n + s.len()].copy_from_slice(s.as_bytes());
        n += s.len();
    };
    if !a.on {
        push("Off, ");
    }
    match a.days & EVERY_DAY {
        0 => push("once"),
        EVERY_DAY => push("every day"),
        0x1F => push("weekdays"),
        0x60 => push("weekends"),
        days => {
            for (i, d) in DAYS.iter().enumerate().filter(|(i, _)| days & 1 << i != 0) {
                push(&d[..3]);
                if days >> (i + 1) != 0 {
                    push(" ");
                }
            }
        }
    }
    buf[0] = buf[0].to_ascii_uppercase();
    core::str::from_utf8(&buf[..n]).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: u8, hour: u8, minute: u8) -> u32 {
        seconds(&Time { year: 2026, month: 12, day, hour, minute, second: 0, weekday: 0, millis: 0, utc_offset_min: 0 })
    }

    fn alarm(hour: u16, minute: u16, days: u8) -> Alarm {
        Alarm { minute: hour * 60 + minute, days, on: true }
    }

    #[test]
    fn the_next_time() {
        // 2026-12-27 is a Sunday
        assert_eq!(at(27, 0, 0), 9857 * DAY);
        assert_eq!(alarm(7, 30, 0).next(at(27, 7, 29)), at(27, 7, 30));
        assert_eq!(alarm(7, 30, 0).next(at(27, 7, 30)), at(28, 7, 30), "not the one that rings now");
        assert_eq!(alarm(7, 30, 0x1F).next(at(25, 8, 0)), at(28, 7, 30), "Friday to Monday");
        assert_eq!(alarm(7, 30, 0x40).next(at(20, 8, 0)), at(27, 7, 30), "a week later");
        assert_eq!(alarm(0, 0, EVERY_DAY).next(at(27, 23, 59)), at(28, 0, 0));
        let mut s = State::default();
        assert_eq!(s.next(at(27, 0, 0)), None);
        s.put(None, alarm(9, 0, 0));
        s.put(None, Alarm { on: false, ..alarm(6, 0, 0) });
        s.put(None, alarm(8, 0, 0x01));
        assert_eq!(s.next(at(27, 0, 0)), Some(at(27, 9, 0)));
        assert_eq!(s.next(at(27, 9, 0)), Some(at(28, 8, 0)));
    }

    #[test]
    fn rings_snoozes_and_gives_up() {
        let mut s = State::default();
        s.put(None, alarm(7, 0, 0));
        s.put(None, alarm(7, 0, 0x1F));
        let now = at(28, 7, 0);
        s.armed = s.next(at(27, 12, 0)).unwrap();
        assert_eq!(s.armed, now, "Monday's; the one without days too");
        assert_eq!(s.due(now), Due::Ring(420));
        assert_eq!(s.alarms().iter().map(|a| a.on).collect::<Vec<_>>(), [false, true], "once is once");
        assert_eq!(s.next(now), Some(at(29, 7, 0)));
        assert_eq!(s.due(now), Due::Nothing, "it rings once");
        assert!(s.nobody(now, 420));
        s.armed = s.next(now).unwrap();
        assert_eq!(s.armed, now + SNOOZE);
        assert_eq!(s.due(now + SNOOZE - 1), Due::Ring(420), "a second early");
        assert!(s.nobody(now + SNOOZE, 420));
        s.armed = now + 2 * SNOOZE;
        assert_eq!(s.due(s.armed), Due::Ring(420));
        assert!(!s.nobody(now, 420));
        assert_eq!((s.snooze, s.missed), (0, 0));
        s.snooze(now, 420);
        s.stop();
        assert_eq!(s.next(now), Some(at(29, 7, 0)));
        // the watch was off for the night, and the clock went back
        s.armed = at(29, 7, 0);
        assert_eq!(s.due(at(29, 9, 0)), Due::Late(420));
        s.armed = at(30, 7, 0);
        assert_eq!(s.due(at(30, 6, 0)), Due::Nothing);
    }

    #[test]
    fn kept_in_order() {
        let mut s = State::default();
        for h in [9, 7, 8, 1, 2, 3, 4, 5] {
            assert!(s.put(None, alarm(h, 0, h as u8)).is_some());
        }
        assert_eq!(s.put(None, alarm(6, 0, 0)), None, "full");
        assert!(s.alarms().is_sorted_by_key(|a| a.minute));
        assert_eq!(s.put(Some(0), alarm(23, 59, 0)), Some(7));
        (s.armed, s.missed) = (at(27, 7, 0), 2);
        s.snooze(at(27, 7, 0), 1439);
        assert_eq!(State::load(&s.save()), s);
        s.remove(7);
        assert_eq!(s.alarms().last(), Some(&alarm(9, 0, 9)));
        assert_eq!(State::load(&[]), State::default());
        assert_eq!(State::load(&[0xFF; BLOB]), State::default());
    }

    #[test]
    fn words() {
        let c = |m, f| clock(m, f, &mut [0; 8]).to_string();
        let (t, d) = (HourFormat::Twelve, HourFormat::TwentyFour);
        assert_eq!([c(0, d), c(450, d), c(1439, d)], ["00:00", "07:30", "23:59"]);
        assert_eq!([c(0, t), c(450, t), c(720, t), c(1439, t)], ["12:00 AM", "7:30 AM", "12:00 PM", "11:59 PM"]);
        let r = |days, on| repeat(&Alarm { minute: 0, days, on }, &mut [0; 32]).to_string();
        assert_eq!([r(0, true), r(EVERY_DAY, false), r(0x1F, true)], ["Once", "Off, every day", "Weekdays"]);
        assert_eq!(r(0x15, true), "Mon Wed Fri");
        assert_eq!(r(0x7E, false), "Off, Tue Wed Thu Fri Sat Sun");
    }
}
