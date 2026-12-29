//! The fast, without the screen: when it began, how long it should last and what the list says about it.

use core::fmt::Write;

/// The lengths a tap goes through, in hours. ponytail: no longer ones, those are a doctor's business
const GOALS: [u8; 5] = [12, 14, 16, 18, 20];
const EARLIER: u32 = 15 * 60;
/// Under a minute the list says "1 min": an alarm that comes this early is still the goal's.
const EARLY: u32 = 60;
const MAGIC: [u8; 3] = *b"FA\x01";
pub const BLOB: usize = 12;

/// The watch's clock: seconds since 2000 in UTC, so that a journey or summer time doesn't change the fast.
#[derive(Clone, Copy, Debug)]
pub struct Now {
    pub utc: u32,
    /// minutes from UTC to the time shown
    pub offset: i32,
    pub twelve: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fast {
    goal: u8,
    /// `Now::utc` as it began; `None` between fasts
    start: Option<u32>,
    /// minutes of the last one, 0 = none yet
    last: u32,
}

impl Fast {
    /// The saved bytes, or a fresh start when they are not this app's.
    pub fn load(b: &[u8]) -> Fast {
        let word = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        if b.len() == BLOB && b[..3] == MAGIC && GOALS.contains(&b[3]) {
            return Fast { goal: b[3], start: Some(word(4)).filter(|&s| s != 0), last: word(8) };
        }
        Fast { goal: 16, start: None, last: 0 }
    }

    pub fn save(&self) -> [u8; BLOB] {
        let mut b = [0; BLOB];
        b[..3].copy_from_slice(&MAGIC);
        b[3] = self.goal;
        b[4..8].copy_from_slice(&self.start.unwrap_or(0).to_le_bytes());
        b[8..].copy_from_slice(&self.last.to_le_bytes());
        b
    }

    pub fn on(&self) -> bool {
        self.start.is_some()
    }

    fn total(&self) -> u32 {
        u32::from(self.goal) * 3600
    }

    fn gone(&self, now: Now) -> u32 {
        self.start.map_or(0, |s| now.utc.saturating_sub(s))
    }

    /// Seconds to the goal: 0 once it is reached, `None` between fasts.
    fn left(&self, now: Now) -> Option<u32> {
        self.start.map(|_| self.total().saturating_sub(self.gone(now)))
    }

    /// (total, left) in ms for the watch's alarm and the chip, while there is something to wait for.
    pub fn run_ms(&self, now: Now) -> Option<(u32, u32)> {
        self.left(now).filter(|&l| l > 0).map(|l| (self.total() * 1000, l * 1000))
    }

    pub fn reached(&self, now: Now) -> bool {
        self.left(now).is_some_and(|l| l < EARLY)
    }

    pub fn next_goal(&mut self) {
        let at = GOALS.iter().position(|&g| g == self.goal).unwrap_or(0);
        self.goal = GOALS[(at + 1) % GOALS.len()];
    }

    pub fn begin(&mut self, now: Now) {
        self.start = Some(now.utc.max(1));
    }

    /// It began a quarter of an hour before that. Not further back than a fast that is just over.
    pub fn earlier(&mut self, now: Now) {
        if let (Some(s), Some(left)) = (self.start, self.left(now)) {
            if left > EARLIER {
                self.start = Some(s.saturating_sub(EARLIER).max(1));
            }
        }
    }

    pub fn end(&mut self, now: Now) {
        if self.on() {
            self.last = self.gone(now) / 60;
            self.start = None;
        }
    }

    /// ms until one of the lines says something else.
    pub fn wait(&self, now: Now) -> u32 {
        if self.on() { (60 - self.gone(now) % 60) * 1000 } else { u32::MAX }
    }

    /// Name and value of the first row, the word of the button, name and value of the last row.
    pub fn lines(&self, now: Now) -> [Line; 5] {
        let mut l = [const { Line::new() }; 5];
        let [top, under, button, name, value] = &mut l;
        let (Some(start), Some(left)) = (self.start, self.left(now)) else {
            let _ = write!(top, "{} h", self.goal);
            let _ = write!(under, "Tap to change");
            let _ = write!(button, "Start");
            let _ = write!(name, "Last fast");
            match self.last {
                0 => drop(write!(value, "None yet")),
                m => span(value, m),
            }
            return l;
        };
        if left > 0 {
            span(top, left.div_ceil(60));
            let _ = write!(top, " left");
            let _ = write!(under, "Until ");
            time(under, start.wrapping_add(self.total()), now);
        } else {
            let _ = write!(top, "{} h done", self.goal);
            span(under, self.gone(now) / 60);
            let _ = write!(under, " so far");
        }
        let _ = write!(button, "End");
        let _ = write!(name, "Started ");
        time(name, start, now);
        if left > EARLIER {
            let _ = write!(value, "Tap: 15 min earlier");
        } else {
            let _ = write!(value, "{} h fast", self.goal);
        }
        l
    }
}

fn span(l: &mut Line, min: u32) {
    let _ = match (min / 60, min % 60) {
        (0, m) => write!(l, "{m} min"),
        (h, 0) => write!(l, "{h} h"),
        (h, m) => write!(l, "{h} h {m} min"),
    };
}

fn time(l: &mut Line, utc: u32, now: Now) {
    let min = (i64::from(utc / 60) + i64::from(now.offset)).rem_euclid(24 * 60);
    let (h, m) = (min / 60, min % 60);
    let _ = if now.twelve {
        write!(l, "{}:{m:02} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" })
    } else {
        write!(l, "{h:02}:{m:02}")
    };
}

/// Text put together in place, ASCII only; what doesn't fit is dropped.
#[derive(Clone, Copy)]
pub struct Line {
    buf: [u8; 32],
    len: usize,
}

impl Line {
    const fn new() -> Line {
        Line { buf: [0; 32], len: 0 }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl core::fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let n = s.len().min(self.buf.len() - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Now = Now { utc: 852_000_000 / 86_400 * 86_400 + 18 * 3600 + 30 * 60, offset: 120, twelve: false };

    fn at(min: u32) -> Now {
        Now { utc: T.utc + min * 60, ..T }
    }

    fn says(f: &Fast, now: Now) -> [String; 5] {
        f.lines(now).map(|l| l.as_str().to_string())
    }

    #[test]
    fn a_fast_from_start_to_end() {
        let mut f = Fast::load(&[]);
        assert_eq!(says(&f, T), ["16 h", "Tap to change", "Start", "Last fast", "None yet"]);
        assert_eq!((f.run_ms(T), f.wait(T), f.reached(T)), (None, u32::MAX, false));
        f.begin(T);
        assert_eq!(says(&f, T), ["16 h left", "Until 12:30", "End", "Started 20:30", "Tap: 15 min earlier"]);
        assert_eq!(f.run_ms(T), Some((57_600_000, 57_600_000)));
        assert_eq!(says(&f, at(1))[0], "15 h 59 min left");
        f.earlier(T);
        assert_eq!(says(&f, T)[0], "15 h 45 min left");
        assert_eq!(says(&f, T)[3], "Started 20:15");
        assert!(!f.reached(at(944)) && f.reached(at(945)));
        assert_eq!(f.run_ms(at(945)), None);
        assert_eq!(says(&f, at(970)), ["16 h done", "16 h 25 min so far", "End", "Started 20:15", "16 h fast"]);
        f.end(at(970));
        assert_eq!(says(&f, at(970))[2..], ["Start", "Last fast", "16 h 25 min"]);
    }

    #[test]
    fn the_start_never_moves_past_the_goal() {
        let mut f = Fast::load(&[]);
        f.begin(T);
        for _ in 0..100 {
            f.earlier(T);
        }
        assert_eq!(f.run_ms(T), Some((57_600_000, 900_000)));
        assert_eq!(says(&f, T)[4], "16 h fast");
    }

    #[test]
    fn the_watch_time_zone_and_format_change_only_the_text() {
        let mut f = Fast::load(&[]);
        f.begin(T);
        let there = Now { offset: -300, twelve: true, ..at(60) };
        assert_eq!(says(&f, there), ["15 h left", "Until 5:30 AM", "End", "Started 1:30 PM", "Tap: 15 min earlier"]);
        // a clock that went back: nothing gone yet
        assert_eq!(f.run_ms(Now { utc: 5, ..T }), Some((57_600_000, 57_600_000)));
    }

    #[test]
    fn it_is_kept() {
        let mut f = Fast::load(&[]);
        f.next_goal();
        assert_eq!(f.goal, 18);
        f.begin(T);
        assert_eq!(Fast::load(&f.save()), f);
        f.end(at(100));
        assert_eq!(Fast::load(&f.save()), f);
        let mut bad = f.save();
        bad[3] = 99;
        assert_eq!(Fast::load(&bad), Fast::load(&[]));
        f.next_goal();
        f.next_goal();
        assert_eq!(f.goal, 12);
    }
}
