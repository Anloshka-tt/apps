//! The cities and their times, without the screen.
//!
//! The settings page on the phone knows the time zones, the watch doesn't: it gets each city's offset now and the
//! next times it changes. One line a city, `zone|name|offsets`, such as
//!
//! ```text
//! America/New_York|New York|-20 8im3o-16 8pyi0-20
//! ```
//!
//! Offsets are in quarters of an hour, always signed. A change is five base-36 digits, the UTC minutes since 2000,
//! and the offset from then on. `zone` is the page's own.
// ponytail: seven changes a city, 3.5 years; the page writes new ones whenever it's opened. Rules like POSIX's TZ
// would never run out, but don't fit every zone.

/// Lines per settings text, and texts: a text on the phone holds 512 bytes.
pub const PER_KEY: usize = 4;
pub const KEYS: [&str; 2] = ["cities1", "cities2"];
pub const CITIES: usize = PER_KEY * KEYS.len();
pub const TEXT_MAX: usize = 512;
pub const NAME_MAX: usize = 24;
const CHANGES: usize = 7;

/// Until cities are picked on the phone. The page has the same ones.
pub const DEFAULTS: &str = "America/New_York|New York|-20 8im3o-16 8pyi0-20 8tujo-16 916y0-20 952zo-16 9cfe0-20 9gbfo-16
Europe/London|London|+0 8j1do+4 8pqho+0 8u9to+4 90yxo+0 95i9o+4 9c7do+0 9gyho+4
Asia/Dubai|Dubai|+16
Asia/Tokyo|Tokyo|+36";

const DAY: i32 = 1440;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct City {
    name: [u8; NAME_MAX],
    len: u8,
    /// Minutes from UTC.
    base: i16,
    /// UTC minutes since 2000, and the offset from then on.
    changes: [(u32, i16); CHANGES],
    count: u8,
}

/// "+4", "-20": quarters of an hour in minutes, within a day.
fn quarters(b: &[u8]) -> Option<i16> {
    let (sign, digits) = match b {
        [b'+', d @ ..] => (1, d),
        [b'-', d @ ..] => (-1, d),
        _ => return None,
    };
    if !matches!(digits.len(), 1 | 2) || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let n = digits.iter().fold(0, |n, d| n * 10 + i16::from(d - b'0'));
    (n < 96).then_some(sign * n * 15)
}

impl City {
    pub fn parse(line: &str) -> Option<City> {
        let mut parts = line.splitn(3, '|');
        let (_, name, offsets) = (parts.next()?, parts.next()?.trim(), parts.next()?);
        if name.is_empty() {
            return None;
        }
        let name = companion_rpc::utf8_cut(name.as_bytes(), NAME_MAX).as_bytes();
        let mut offsets = offsets.split_ascii_whitespace();
        let mut c =
            City { name: [0; NAME_MAX], len: name.len() as u8, base: 0, changes: [(0, 0); CHANGES], count: 0 };
        c.name[..name.len()].copy_from_slice(name);
        c.base = quarters(offsets.next()?.as_bytes())?;
        for (word, slot) in offsets.zip(&mut c.changes) {
            let (at, to) = word.as_bytes().split_at_checked(5)?;
            let at = core::str::from_utf8(at).ok()?;
            *slot = (u32::from_str_radix(at, 36).ok()?, quarters(to)?);
            c.count += 1;
        }
        Some(c)
    }

    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.len as usize]).unwrap_or("")
    }

    /// Minutes from UTC at `utc`, minutes since 2000.
    pub fn offset(&self, utc: u32) -> i16 {
        let past = self.changes[..self.count as usize].iter().rev().find(|c| c.0 <= utc);
        past.map_or(self.base, |c| c.1)
    }
}

/// The watch's clock: local minutes since 2000 and its offset, `None` until the phone has set the zone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Now {
    pub local: u32,
    pub offset: Option<i16>,
    pub twelve: bool,
}

/// Text put together in place; what doesn't fit is dropped.
pub struct Line {
    buf: [u8; 64],
    len: usize,
}

impl Line {
    fn new() -> Line {
        Line { buf: [0; 64], len: 0 }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl core::fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let s = companion_rpc::utf8_cut(s.as_bytes(), self.buf.len() - self.len);
        self.buf[self.len..self.len + s.len()].copy_from_slice(s.as_bytes());
        self.len += s.len();
        Ok(())
    }
}

/// The two lines of a city's card: "09:41  New York" and "Yesterday, -8 h".
pub fn lines(c: &City, now: Now) -> (Line, Line) {
    use core::fmt::Write;
    let (mut top, mut under) = (Line::new(), Line::new());
    let Some(own) = now.offset else {
        let _ = write!(top, "{}", c.name());
        let _ = write!(under, "Sync with your phone");
        return (top, under);
    };
    let utc = now.local as i32 - i32::from(own);
    let there = utc + i32::from(c.offset(utc.max(0) as u32));
    let (h, m) = (there.rem_euclid(DAY) / 60, there.rem_euclid(60));
    let _ = if now.twelve {
        write!(top, "{}:{m:02} {}  {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" }, c.name())
    } else {
        write!(top, "{h:02}:{m:02}  {}", c.name())
    };
    let day = match there.div_euclid(DAY) - now.local as i32 / DAY {
        ..=-1 => "Yesterday",
        0 => "Today",
        _ => "Tomorrow",
    };
    let ahead = there - now.local as i32;
    let (sign, h, m) = (if ahead < 0 { '-' } else { '+' }, ahead.abs() / 60, ahead.abs() % 60);
    let _ = match (h, m) {
        (0, 0) => write!(under, "Same time as here"),
        (0, m) => write!(under, "{day}, {sign}{m} min"),
        (h, 0) => write!(under, "{day}, {sign}{h} h"),
        (h, m) => write!(under, "{day}, {sign}{h} h {m} min"),
    };
    (top, under)
}

/// The settings texts as the phone has them, and as they are saved: magic, version, both lengths, both texts.
#[derive(Clone, PartialEq)]
pub struct Texts {
    text: [[u8; TEXT_MAX]; KEYS.len()],
    len: [u16; KEYS.len()],
}

const MAGIC: [u8; 3] = *b"WC\x01";
const HEAD: usize = 3 + 2 * KEYS.len();
pub const BLOB_MAX: usize = HEAD + TEXT_MAX * KEYS.len();

impl Texts {
    pub const EMPTY: Texts = Texts { text: [[0; TEXT_MAX]; KEYS.len()], len: [0; KEYS.len()] };

    pub fn set(&mut self, i: usize, text: &[u8]) {
        let n = text.len().min(TEXT_MAX);
        self.text[i] = [0; TEXT_MAX];
        self.text[i][..n].copy_from_slice(&text[..n]);
        self.len[i] = n as u16;
    }

    fn get(&self, i: usize) -> &str {
        core::str::from_utf8(&self.text[i][..self.len[i] as usize]).unwrap_or("")
    }

    /// The cities in order, the built-in ones when there are none. Lines that can't be read are left out.
    pub fn cities(&self, out: &mut [Option<City>; CITIES]) {
        *out = [None; CITIES];
        let picked = (0..KEYS.len()).flat_map(|i| self.get(i).lines()).filter_map(City::parse);
        let mut any = false;
        for (slot, c) in out.iter_mut().zip(picked) {
            *slot = Some(c);
            any = true;
        }
        if !any {
            for (slot, line) in out.iter_mut().zip(DEFAULTS.lines()) {
                *slot = City::parse(line);
            }
        }
    }

    pub fn save(&self, out: &mut [u8; BLOB_MAX]) -> usize {
        out[..3].copy_from_slice(&MAGIC);
        let mut at = HEAD;
        for i in 0..KEYS.len() {
            let text = &self.text[i][..self.len[i] as usize];
            out[3 + 2 * i..5 + 2 * i].copy_from_slice(&self.len[i].to_le_bytes());
            out[at..at + text.len()].copy_from_slice(text);
            at += text.len();
        }
        at
    }

    /// Nothing changes when the bytes aren't this app's.
    pub fn load(&mut self, blob: &[u8]) {
        if blob.len() < HEAD || blob[..3] != MAGIC {
            return;
        }
        let mut rest = &blob[HEAD..];
        for i in 0..KEYS.len() {
            let n = usize::from(u16::from_le_bytes([blob[3 + 2 * i], blob[4 + 2 * i]]));
            let Some((text, after)) = rest.split_at_checked(n) else { return *self = Texts::EMPTY };
            self.set(i, text);
            rest = after;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UTC minutes since 2000.
    fn utc(y: u32, mo: u8, d: u8, h: u8, mi: u8) -> u32 {
        let t = cmf_wp2_app::Time {
            year: y as u16, month: mo, day: d, hour: h, minute: mi, second: 0, weekday: 0, millis: 0, utc_offset_min: 0,
        };
        (t.ms() / 60_000) as u32
    }

    fn city(i: usize) -> City {
        City::parse(DEFAULTS.lines().nth(i).unwrap()).unwrap()
    }

    fn both(c: &City, utc: u32, own: i16, twelve: bool) -> (String, String) {
        let now = Now { local: (utc as i32 + i32::from(own)) as u32, offset: Some(own), twelve };
        let (a, b) = lines(c, now);
        (a.as_str().into(), b.as_str().into())
    }

    #[test]
    fn the_built_in_cities_change_their_clocks_when_they_should() {
        // the US on 14 March 2027 at 2:00 (7:00 UTC), back on 7 November at 2:00 (6:00 UTC)
        let ny = city(0);
        assert_eq!(ny.offset(utc(2027, 3, 14, 6, 59)), -300);
        assert_eq!(ny.offset(utc(2027, 3, 14, 7, 0)), -240);
        assert_eq!(ny.offset(utc(2027, 11, 7, 5, 59)), -240);
        assert_eq!(ny.offset(utc(2027, 11, 7, 6, 0)), -300);
        // the UK on 28 March 2027 and 26 March 2028, at 1:00 UTC
        let london = city(1);
        assert_eq!(london.offset(utc(2027, 3, 28, 0, 59)), 0);
        assert_eq!(london.offset(utc(2027, 3, 28, 1, 0)), 60);
        assert_eq!(london.offset(utc(2028, 3, 26, 0, 59)), 0);
        assert_eq!(london.offset(utc(2028, 3, 26, 1, 0)), 60);
        assert_eq!((city(2).offset(0), city(3).offset(u32::MAX)), (240, 540));
    }

    #[test]
    fn says_the_time_the_day_and_how_far() {
        let t = utc(2026, 12, 31, 22, 5);
        let s = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(both(&city(0), t, 120, false), s("17:05  New York", "Yesterday, -7 h"));
        assert_eq!(both(&city(3), t, 120, true), s("7:05 AM  Tokyo", "Today, +7 h"));
        assert_eq!(both(&city(3), t, 0, false), s("07:05  Tokyo", "Tomorrow, +9 h"));
        assert_eq!(both(&city(1), t, 0, true), s("10:05 PM  London", "Same time as here"));
        let kathmandu = City::parse("Asia/Kathmandu|Kathmandu|+23").unwrap();
        assert_eq!(both(&kathmandu, t, 330, false).1, "Today, +15 min");
        assert_eq!(both(&kathmandu, utc(2027, 1, 1, 6, 15), 0, true), s("12:00 PM  Kathmandu", "Today, +5 h 45 min"));
        let unset = lines(&city(0), Now { local: t, offset: None, twelve: false });
        assert_eq!(unset.0.as_str(), "New York");
    }

    #[test]
    fn a_bad_line_is_left_out() {
        for bad in ["", "x", "a|b", "a||+4", "a|b|", "a|b|4", "a|b|+99", "a|b|+4 8im", "a|b|+4 8im3o", "a|b|+4 !!!!!+4", "a|b|+4 \u{416}\u{416}\u{416}+4"] {
            assert_eq!(City::parse(bad), None, "{bad:?}");
        }
        let many = "a|b|+0 00001+1 00002+2 00003+3 00004+4 00005+5 00006+6 00007+7 00008+8";
        assert_eq!(City::parse(many).unwrap().offset(100), 7 * 15);
        // a name is cut between letters
        let long = City::parse(&format!("a|x{}|+0", "Ж".repeat(20))).unwrap();
        assert_eq!(long.name().chars().count(), 12);
    }

    #[test]
    fn keeps_the_texts() {
        let mut t = Texts::EMPTY;
        let mut out = [None; CITIES];
        t.cities(&mut out);
        assert_eq!(out.iter().flatten().map(City::name).collect::<Vec<_>>(), ["New York", "London", "Dubai", "Tokyo"]);
        t.set(0, "x|One|+0\nbroken\nx|Два|-1".as_bytes());
        t.set(1, &[b'x'; 600]);
        let mut blob = [0; BLOB_MAX];
        let n = t.save(&mut blob);
        let mut back = Texts::EMPTY;
        back.load(&blob[..n]);
        assert!(back == t);
        back.cities(&mut out);
        assert_eq!(out.iter().flatten().map(City::name).collect::<Vec<_>>(), ["One", "Два"]);
        back.load(&blob[..n - 1]);
        assert!(back == Texts::EMPTY);
        back.load(b"other");
        assert!(back == Texts::EMPTY);
    }
}
