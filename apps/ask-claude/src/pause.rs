//! When the person has stopped talking: a question started with a tap sends itself. From the mic's raw level only
//! (0-32767, the loudest of each frame), against the room and the voice as heard so far, since a quiet wrist mic and
//! a loud one differ tenfold. A room too loud to tell never ends it: a tap still does.
//! ponytail: a loudness threshold, not a speech detector; tune PAUSE_MS and the ratios if it cuts people off.

/// Silence this long after speech ends the question.
pub const PAUSE_MS: u32 = 1500;
/// This many loud frames (of about 80 ms) are speech and not a knock.
const SPOKEN: u8 = 4;
/// Below this nothing is speech (a real watch's mic peaks near 3500 for it).
const FAINT: i32 = 250;

pub struct Ear {
    /// The quietest lately, rising slowly.
    floor: i32,
    /// The loudest lately, falling slowly.
    peak: i32,
    loud: u8,
    last: u32,
}

impl Ear {
    pub const fn new() -> Ear {
        Ear { floor: i32::MAX, peak: 0, loud: 0, last: 0 }
    }

    /// Someone has spoken.
    pub fn heard(&self) -> bool {
        self.loud >= SPOKEN
    }

    /// One frame's level; `true` once the question is over.
    pub fn hear(&mut self, level: i32, now: u32) -> bool {
        self.floor = if level < self.floor { level } else { self.floor + self.floor / 64 + 1 };
        self.peak = level.max(self.peak - self.peak / 32);
        if level > FAINT.max(self.floor * 3).max(self.peak / 4) {
            self.loud = self.loud.saturating_add(1);
            self.last = now;
        }
        self.heard() && now.wrapping_sub(self.last) >= PAUSE_MS
    }
}
