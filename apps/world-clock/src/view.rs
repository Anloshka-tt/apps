//! The list of cities, from cmf-look's components.

use crate::model::{CITIES, City, Now, lines};
use cmf_look::{self as look, Batch, LvError, Obj};

/// Rows that go out in one batch.
const PER_BATCH: usize = 3;

pub struct View {
    pub list: Obj,
    rows: [Option<(Obj, Obj)>; CITIES],
    shown: Option<Now>,
}

impl View {
    pub fn new(
        b: &mut Batch,
        cities: &[Option<City>; CITIES],
        accent: i32,
        submit: &mut dyn FnMut(&mut Batch) -> Result<(), LvError>,
    ) -> Result<View, LvError> {
        let (list, _) = look::titled_list(b, "World Clock", accent)?;
        let mut rows = [None; CITIES];
        for (i, (row, c)) in rows.iter_mut().zip(cities.iter().flatten()).enumerate() {
            let (_, name, value) = look::value_row(b, list, c.name(), "")?;
            *row = Some((name, value));
            if i % PER_BATCH == PER_BATCH - 1 {
                submit(b)?;
            }
        }
        submit(b)?;
        Ok(View { list, rows, shown: None })
    }

    /// Writes the times when the minute, the zone or the hour format changed.
    pub fn update(&mut self, b: &mut Batch, cities: &[Option<City>; CITIES], now: Now) -> Result<(), LvError> {
        if self.shown == Some(now) {
            return Ok(());
        }
        for ((name, value), c) in self.rows.iter().flatten().zip(cities.iter().flatten()) {
            let (top, under) = lines(c, now);
            b.text(*name, top.as_str())?;
            b.text(*value, under.as_str())?;
        }
        self.shown = Some(now);
        Ok(())
    }

    pub fn close(self, b: &mut Batch) -> Result<(), LvError> {
        b.del(self.list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wp2_core::lvcmd::{self, Table};

    /// Every batch the app sends, with as many cities and as long names as it takes, against the loader's checker.
    #[test]
    fn every_batch_passes_the_loaders_checker() {
        let mut b = Batch::with_buf(Box::leak(Box::new([0; 2048])));
        let mut t = Table::new();
        let mut submit = |b: &mut Batch| {
            assert_eq!(lvcmd::validate(b.bytes(), &t, 0b1111), Ok(()));
            for r in lvcmd::records(b.bytes()) {
                lvcmd::apply(&mut t, &r.unwrap());
            }
            b.clear();
            Ok(())
        };
        look::theme(&mut b).unwrap();
        let cities = [City::parse(&format!("x|{}|-41", "W".repeat(24))); CITIES];
        let mut now = Now { local: 14_000_000, offset: Some(720), twelve: true };
        let mut v = View::new(&mut b, &cities, look::ACCENT, &mut submit).unwrap();
        v.update(&mut b, &cities, now).unwrap();
        submit(&mut b).unwrap();
        v.update(&mut b, &cities, now).unwrap();
        assert!(b.bytes().is_empty(), "the same minute is not drawn again");
        now.offset = None;
        v.update(&mut b, &cities, now).unwrap();
        submit(&mut b).unwrap();
        v.close(&mut b).unwrap();
        let mut v = View::new(&mut b, &cities, look::ACCENT, &mut submit).unwrap();
        v.update(&mut b, &cities, now).unwrap();
        submit(&mut b).unwrap();
    }
}
