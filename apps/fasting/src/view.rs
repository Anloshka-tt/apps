//! The screen, from cmf-look's components: three rows whose words change with the fast.

use crate::model::{Fast, Now};
use cmf_look::{self as look, Batch, Confirm, LvError, Obj};

pub struct View {
    pub list: Obj,
    /// the length between fasts, the time left during one
    pub top: Obj,
    pub button: Obj,
    /// the last fast, or when this one began
    pub start: Obj,
    text: [Obj; 5],
}

impl View {
    pub fn new(b: &mut Batch, accent: i32) -> Result<View, LvError> {
        look::theme(b)?;
        let (list, _bar) = look::titled_list(b, "Fasting", accent)?;
        let (top, a, under) = look::value_row(b, list, "", "")?;
        let (button, word) = look::action_row(b, list, "", accent)?;
        let (start, name, value) = look::value_row(b, list, "", "")?;
        Ok(View { list, top, button, start, text: [a, under, word, name, value] })
    }

    pub fn update(&self, b: &mut Batch, f: &Fast, now: Now) -> Result<(), LvError> {
        for (o, l) in self.text.iter().zip(f.lines(now)) {
            b.text(*o, l.as_str())?;
        }
        Ok(())
    }

    /// Takes the question away and gives the crown back to the list.
    pub fn close(&self, b: &mut Batch, c: Confirm) -> Result<(), LvError> {
        b.del(c.root)?;
        b.knob(self.list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wp2_core::lvcmd::{self, Table};

    /// Every batch the app sends, in order, against the loader's own checker (all four of the kit's fonts open).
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
        };
        let now = Now { utc: 852_000_000, offset: 0, twelve: true };
        let mut f = Fast::load(&[]);
        let v = View::new(&mut b, look::ACCENT).unwrap();
        v.update(&mut b, &f, now).unwrap();
        submit(&mut b);
        f.begin(now);
        v.update(&mut b, &f, now).unwrap();
        submit(&mut b);
        let c = look::confirm(&mut b, "End this fast?", look::ACCENT).unwrap();
        submit(&mut b);
        v.close(&mut b, c).unwrap();
        submit(&mut b);
    }
}
