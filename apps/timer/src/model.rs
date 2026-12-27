//! What the timer knows, without the screen: tested on the computer.

use cmf_wp2_app::Time;

/// Minutes of the ready-made timers.
pub const PRESETS: [u16; 7] = [1, 3, 5, 10, 15, 30, 60];
pub const MAX_MIN: u16 = 23 * 60 + 59;
pub const BLOB: usize = 10;

/// A timer that counts: when it ends (local [`seconds`]) and how long it was set for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub end: u32,
    pub total: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Model {
    /// The last custom length, in minutes.
    pub custom: u16,
    /// The watch itself keeps the alarm (`Api::alarm`); this is for the countdown, and to set the alarm again on a stub
    /// before 45, which loses it at a reboot.
    pub run: Option<Run>,
}

/// Local seconds since 2000-01-01.
// ponytail: a timer that runs while the clock moves to another zone rings on time, its countdown is wrong or gone;
// UTC (Time::utc_offset_min) would be right if the watch gave the offset before its first sync
pub fn seconds(t: &Time) -> u32 {
    let (y, m) = (u32::from(t.year.clamp(2000, 2130)) - 2000, u32::from(t.month.clamp(1, 12)));
    // days before the month in a year that starts in March
    let (y, m) = if m > 2 { (y + 1, m - 3) } else { (y, m + 9) };
    let days = y * 365 + (y + 3) / 4 + (153 * m + 2) / 5 + u32::from(t.day.clamp(1, 31)) - 1 - 306;
    ((days * 24 + u32::from(t.hour)) * 60 + u32::from(t.minute)) * 60 + u32::from(t.second)
}

impl Run {
    pub fn new(now: u32, minutes: u16) -> Run {
        let total = u32::from(minutes.clamp(1, MAX_MIN)) * 60;
        Run { end: now + total, total }
    }

    /// Seconds to go; 0 = it is over. `None`: the clock was moved, so nothing is known.
    pub fn left(&self, now: u32) -> Option<u32> {
        let left = self.end.saturating_sub(now);
        (left <= self.total).then_some(left)
    }

    /// A minute more, up to [`MAX_MIN`] to go.
    pub fn more(self, now: u32) -> Run {
        let left = (self.left(now).unwrap_or(0) + 60).min(u32::from(MAX_MIN) * 60);
        Run { end: now + left, total: self.total.max(left) }
    }

    pub fn percent(&self, now: u32) -> i32 {
        self.left(now).map_or(0, |l| (l * 100).div_ceil(self.total) as i32)
    }
}

impl Model {
    pub fn save(&self) -> [u8; BLOB] {
        let r = self.run.unwrap_or(Run { end: 0, total: 0 });
        let mut b = [0; BLOB];
        b[..2].copy_from_slice(&self.custom.to_le_bytes());
        b[2..6].copy_from_slice(&r.end.to_le_bytes());
        b[6..].copy_from_slice(&r.total.to_le_bytes());
        b
    }

    /// The saved bytes, or a fresh start when they are not this app's.
    pub fn load(b: &[u8]) -> Model {
        let &[a, z, e0, e1, e2, e3, t0, t1, t2, t3] = b else { return Model { custom: 20, run: None } };
        let run = Run { end: u32::from_le_bytes([e0, e1, e2, e3]), total: u32::from_le_bytes([t0, t1, t2, t3]) };
        Model {
            custom: u16::from_le_bytes([a, z]).clamp(1, MAX_MIN),
            run: (1..=u32::from(MAX_MIN) * 60).contains(&run.total).then_some(run),
        }
    }
}

fn two(buf: &mut [u8], n: u32) {
    buf[0] = b'0' + (n / 10 % 10) as u8;
    buf[1] = b'0' + (n % 10) as u8;
}

fn cut(buf: &[u8]) -> &str {
    core::str::from_utf8(&buf[usize::from(buf[0] == b'0')..]).unwrap_or("")
}

/// "4:05", "1:04:05".
pub fn clock(s: u32, buf: &mut [u8; 8]) -> &str {
    *buf = *b"00:00:00";
    two(&mut buf[..], s / 3600);
    two(&mut buf[3..], s / 60 % 60);
    two(&mut buf[6..], s % 60);
    cut(if s < 3600 { &buf[3..] } else { &buf[..] })
}

/// "45 min", "1 h", "1 h 30 min".
pub fn length(minutes: u32, buf: &mut [u8; 11]) -> &str {
    *buf = *b"00 h 00 min";
    two(&mut buf[..], minutes / 60);
    two(&mut buf[5..], minutes % 60);
    match (minutes / 60, minutes % 60) {
        (0, _) => cut(&buf[5..]),
        (_, 0) => cut(&buf[..4]),
        (_, 1..10) => {
            buf.copy_within(6..11, 5);
            cut(&buf[..10])
        }
        _ => cut(buf),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: u16, month: u8, day: u8, hour: u8) -> u32 {
        seconds(&Time { year, month, day, hour, minute: 0, second: 0, weekday: 0, millis: 0, utc_offset_min: 0 })
    }

    #[test]
    fn seconds_go_on_over_every_day() {
        assert_eq!(at(2000, 1, 1, 0), 0);
        assert_eq!(at(2026, 12, 27, 0), 9857 * 86_400);
        let days = |y: u16, m: u8| match m {
            2 if y % 4 == 0 => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        let mut want = at(2024, 1, 1, 0);
        for y in 2024..2030 {
            for m in 1..=12 {
                for d in 1..=days(y, m) {
                    assert_eq!(at(y, m, d, 0), want, "{y}-{m}-{d}");
                    want += 86_400;
                }
            }
        }
    }

    #[test]
    fn a_timer_counts_down_and_takes_more() {
        let now = at(2026, 12, 31, 23) + 3500;
        let r = Run::new(now, 5);
        assert_eq!((r.left(now), r.percent(now)), (Some(300), 100));
        assert_eq!((r.left(now + 299), r.percent(now + 299)), (Some(1), 1), "over midnight");
        assert_eq!((r.left(now + 300), r.left(now + 9999)), (Some(0), Some(0)));
        assert_eq!(r.left(now - 3600), None, "the clock went back");
        assert_eq!(r.more(now + 100), Run { end: now + 360, total: 300 });
        assert_eq!(r.more(now + 10).total, 350);
        assert_eq!(Run::new(now, MAX_MIN).more(now).left(now), Some(u32::from(MAX_MIN) * 60));
    }

    #[test]
    fn saved() {
        for run in [None, Some(Run::new(1000, 7))] {
            let m = Model { custom: 90, run };
            assert_eq!(Model::load(&m.save()), m);
        }
        assert_eq!(Model::load(&[]), Model { custom: 20, run: None });
        assert_eq!(Model::load(&[0xFF; BLOB]), Model { custom: MAX_MIN, run: None });
    }

    #[test]
    fn words() {
        let c = |s| clock(s, &mut [0; 8]).to_string();
        assert_eq!([c(0), c(65), c(754), c(3600), c(86_340)], ["0:00", "1:05", "12:34", "1:00:00", "23:59:00"]);
        let l = |m| length(m, &mut [0; 11]).to_string();
        assert_eq!([l(1), l(45), l(60), l(65), l(90), l(725)], ["1 min", "45 min", "1 h", "1 h 5 min", "1 h 30 min", "12 h 5 min"]);
    }
}
