//! Reads the settings texts from the app's storage in FMC Companion, one after the other.

use crate::model::{KEYS, TEXT_MAX, Texts};
use companion_rpc::{Call, Got, Msg, OK, RECORD_MAX, storage_get, storage_length};

/// The longest wait between two tries while the phone doesn't answer.
const LONGEST_MS: u32 = 60_000;
/// After an answer that was an error, or fell apart.
const AGAIN_MS: u32 = 10_000;
/// The phone's word that the settings changed.
const CHANGED: &[u8] = b"R1C";

pub struct Fetch {
    call: Call,
    ids: u8,
    key: usize,
    texts: Texts,
    buf: [u8; TEXT_MAX],
    want: usize,
    end: usize,
    bad: bool,
}

impl Fetch {
    pub const fn new() -> Fetch {
        Fetch { call: Call::new(LONGEST_MS), ids: 0, key: 0, texts: Texts::EMPTY, buf: [0; TEXT_MAX], want: 0, end: 0, bad: false }
    }

    /// From the first text: at the start, on `RESUME`, when they changed.
    pub fn start(&mut self, now: u32) {
        self.key = 0;
        self.call.now(now);
    }

    /// The request to send now, if one is due.
    pub fn due(&mut self, now: u32) -> Option<Msg> {
        let id = self.call.due(now, &mut self.ids)?;
        (self.want, self.end, self.bad) = (0, 0, false);
        storage_get(id, KEYS[self.key])
    }

    /// Ms until [`Fetch::due`] has something to send.
    pub fn wait(&self, now: u32) -> u32 {
        self.call.wait(now)
    }

    /// A message from the phone. The texts once all are here; an error keeps the old ones.
    pub fn take(&mut self, m: &[u8], now: u32) -> Option<&Texts> {
        if m == CHANGED {
            self.start(now);
            return None;
        }
        match self.call.take(m) {
            Got::Nothing => return None,
            // no records: nothing stored
            Got::Status(OK) => self.end = 0,
            Got::Status(_) => self.bad = true,
            Got::Record { index: 0, record, last, .. } => {
                match storage_length(record) {
                    Some(n) => self.want = usize::from(n),
                    None => self.bad = true,
                }
                if !last {
                    return None;
                }
            }
            Got::Record { index, record, last, .. } => {
                let at = (usize::from(index) - 1) * RECORD_MAX;
                match self.buf.get_mut(at..at + record.len()) {
                    Some(b) => b.copy_from_slice(record),
                    None => self.bad = true,
                }
                self.end = self.end.max(at + record.len());
                if !last {
                    return None;
                }
            }
        }
        if self.bad || self.end != self.want {
            self.call.after(now, AGAIN_MS);
            return None;
        }
        self.texts.set(self.key, &self.buf[..self.end]);
        self.key += 1;
        if self.key < KEYS.len() {
            self.call.now(now);
            return None;
        }
        self.key = 0;
        Some(&self.texts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CITIES, City};
    use companion_rpc::UNAVAILABLE;

    /// Answers the open request with `text`, its records last to first.
    fn answer(f: &mut Fetch, now: u32, text: &[u8]) -> Option<Vec<String>> {
        let q = f.due(now).unwrap();
        let id = q.as_bytes()[3];
        let mut records = vec![(text.len() as u16).to_le_bytes().to_vec()];
        records.extend(text.chunks(RECORD_MAX).map(<[u8]>::to_vec));
        if text.is_empty() {
            records.clear();
        }
        let total = records.len() as u8;
        let mut done = None;
        for (i, r) in records.iter().enumerate().rev() {
            let m = [&[b'R', b'1', b'A', id, OK, i as u8, total][..], r].concat();
            done = f.take(&m, now).map(names).or(done);
        }
        if total == 0 {
            done = f.take(&[b'R', b'1', b'A', id, OK, 0, 0], now).map(names);
        }
        done
    }

    fn names(t: &Texts) -> Vec<String> {
        let mut out = [None; CITIES];
        t.cities(&mut out);
        out.iter().flatten().map(|c: &City| c.name().to_string()).collect()
    }

    #[test]
    fn reads_both_texts() {
        let mut f = Fetch::new();
        f.start(0);
        let line = |i: usize| format!("America/New_York|City {i}|-20 8im3o-16 8pyi0-20 8tujo-16 916y0-20 952zo-16 9cfe0-20 9gbfo-16");
        let first = (0..4).map(line).collect::<Vec<_>>().join("\n");
        assert!(first.len() > 2 * RECORD_MAX);
        assert_eq!(answer(&mut f, 0, first.as_bytes()), None);
        assert_eq!(answer(&mut f, 1, b"x|Last|+0").unwrap(), ["City 0", "City 1", "City 2", "City 3", "Last"]);
        assert_eq!(f.wait(1), u32::MAX);
        // the page changed them: everything again, and nothing stored means the built-in ones
        assert!(f.take(CHANGED, 2).is_none());
        assert_eq!(answer(&mut f, 2, b""), None);
        assert_eq!(answer(&mut f, 3, b"").unwrap()[0], "New York");
    }

    #[test]
    fn an_error_is_asked_again_and_changes_nothing() {
        let mut f = Fetch::new();
        f.start(0);
        let id = f.due(0).unwrap().as_bytes()[3];
        assert!(f.take(&[b'R', b'1', b'A', id, UNAVAILABLE, 0, 0], 0).is_none());
        assert_eq!(f.wait(0), AGAIN_MS);
        // longer than any text the phone keeps
        assert_eq!(answer(&mut f, AGAIN_MS, &[b'x'; TEXT_MAX + 1]), None);
        assert_eq!(f.wait(AGAIN_MS), AGAIN_MS);
    }
}
