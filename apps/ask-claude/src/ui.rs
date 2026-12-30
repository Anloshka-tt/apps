//! The screens, built from the native components (`cmf-look`, docs/components.md). Home stays built under everything
//! else, so the microphone that is held while it listens keeps its press; Listening, Thinking, Answer and Error
//! cover it (a black layer, and a list on it), built when the stage changes and deleted with it.

use crate::history::History;
use crate::session::{Fault, Retry, Session, Stage};
use crate::text::{self, Buf};
use cmf_look::{self as look, Glyph};
use cmf_wp2_app::lv::*;

/// What a tap does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    None,
    /// The microphone (a tap: listen until a pause or another tap; a hold is handled by the loop).
    Ask,
    /// A history entry.
    Open(usize),
    Send,
    /// A ready question: an example, or (`true`) one about the answer on screen.
    Say(&'static str, bool),
    FollowUp,
    Done,
    Retry,
    Back,
}

/// Which overlay is up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shown {
    Home,
    Listening,
    Thinking,
    Answer,
    Error,
}

pub fn shown(s: &Session) -> Shown {
    match s.stage {
        Stage::Idle => Shown::Home,
        Stage::Listening => Shown::Listening,
        Stage::Transcribing | Stage::Asking => Shown::Thinking,
        Stage::Answer => Shown::Answer,
        Stage::Error => Shown::Error,
    }
}

const BINDS: usize = 16;
/// The text under the microphone: two lines that stay inside the round glass.
const LINE_W: i32 = 320;
const LINE_Y: i16 = 332;
/// To ask with a tap: on Home while there is no history, and under an answer.
const EXAMPLES: [&str; 3] = ["Why is the sky blue?", "How to boil an egg?", "Tell me a fun fact"];
const MORE: [&str; 2] = ["Tell me more", "Say it simpler"];
/// What a note or a paragraph takes (docs/components.md).
const NOTE_MAX: usize = 128;

/// A screen: its black layer (the clock is on it) and, on most, the list over it.
#[derive(Clone, Copy)]
struct Screen {
    layer: Obj,
    list: Option<Obj>,
}

impl Screen {
    fn del(self, b: &mut Batch) -> Result<(), LvError> {
        if let Some(l) = self.list {
            b.del(l)?;
        }
        b.del(self.layer)
    }
}

pub struct Ui {
    home: Option<Screen>,
    overlay: Option<Screen>,
    pub ask: Obj,
    binds: [(Obj, Action); BINDS],
    n: usize,
    ring: Option<Obj>,
    /// The text under the microphone.
    line: Option<Obj>,
    cue: Cue,
    level: i32,
    /// What the overlay shows now, so a change rebuilds it.
    pub on: Shown,
}

/// The words on an error screen.
pub fn fault_text(f: Fault) -> &'static str {
    match f {
        Fault::None => "",
        Fault::Mic => "The mic didn't start.",
        Fault::MicOld => "Update the App Loader in FMC Companion to use the mic.",
        Fault::TooShort => "That was too short to hear.",
        Fault::NoSpeech => "Didn't catch that.",
        Fault::NoPhone => "Can't reach your phone. Open FMC Companion.",
        Fault::AllowVoice => "Allow Speech transcription for Ask Claude in FMC Companion on your phone.",
        Fault::VoiceOff => "Turn on Speech transcription for Ask Claude in FMC Companion on your phone.",
        Fault::UpdateCompanion => "Update FMC Companion to ask by voice.",
        Fault::Transcribe | Fault::TranscribeLate => "Couldn't turn your voice into text.",
        Fault::AllowWeb => "Allow api.anthropic.com for Ask Claude in FMC Companion on your phone.",
        Fault::WebOff => "Turn on api.anthropic.com for Ask Claude in FMC Companion.",
        Fault::Key => "Add your API key in Ask Claude's settings in FMC Companion.",
        Fault::Credit => "No API credit left. Add some at console.anthropic.com.",
        Fault::Busy => "Too many questions right now. Try again in a moment.",
        Fault::Network => "No answer. Check your phone's connection.",
        Fault::Refused => "No answer for that one.",
        Fault::Failed => "Something went wrong with the answer.",
    }
}

/// [`fault_text`], or what the API itself said (`said`) or its HTTP status when we have nothing better.
pub fn fault_words(f: Fault, code: u16, said: &str) -> Buf<NOTE_MAX> {
    let mut out = Buf::new();
    if f == Fault::Failed && code != 0 && code != 200 {
        if said.is_empty() {
            let _ = core::fmt::Write::write_fmt(&mut out, format_args!("Claude answered with error {code}."));
        } else {
            let mut line = Buf::<NOTE_MAX>::new();
            text::short(said, NOTE_MAX - 11, &mut line);
            let _ = core::fmt::Write::write_fmt(&mut out, format_args!("Error {code}: {}", line.as_str()));
        }
    } else {
        out.push(fault_text(f));
    }
    out
}

/// What to do while the microphone is on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cue {
    /// The mic is starting: what is said now is lost.
    Wait,
    Speak,
    /// Started with a tap: a pause sends it.
    Pause,
    /// Held: letting go sends it.
    Release,
}

impl Cue {
    pub fn text(self) -> &'static str {
        match self {
            Cue::Wait => "One moment",
            Cue::Speak => "Speak now",
            Cue::Pause => "Pause to send",
            Cue::Release => "Release to send",
        }
    }
}

impl Ui {
    pub const fn new() -> Ui {
        Ui {
            home: None,
            overlay: None,
            ask: ROOT,
            binds: [(ROOT, Action::None); BINDS],
            n: 0,
            ring: None,
            line: None,
            cue: Cue::Wait,
            level: 0,
            on: Shown::Home,
        }
    }

    fn bind(&mut self, o: Obj, a: Action) {
        if self.n < BINDS {
            self.binds[self.n] = (o, a);
            self.n += 1;
        }
    }

    /// What a tap on `o` does.
    pub fn action(&self, o: Obj) -> Action {
        if o == self.ask {
            return Action::Ask;
        }
        self.binds[..self.n].iter().find(|(h, _)| *h == o).map_or(Action::None, |(_, a)| *a)
    }

    fn drop_overlay(&mut self, b: &mut Batch) -> Result<(), LvError> {
        if let Some(o) = self.overlay.take() {
            o.del(b)?;
        }
        self.n = 0;
        self.ring = None;
        self.line = None;
        Ok(())
    }

    /// A black layer over Home with the clock on it; it takes the taps its controls miss.
    fn cover(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock) -> Result<Obj, LvError> {
        self.drop_overlay(b)?;
        b.submit(lv)?;
        let layer = look::layer(b)?;
        b.flags(layer, &[Flag::Clickable], &[])?;
        clock.add(b, layer)?;
        self.overlay = Some(Screen { layer, list: None });
        Ok(layer)
    }

    /// [`Ui::cover`] with a list on it, `title` above its cards when there is one.
    fn cover_list(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock, title: Option<&str>) -> Result<Obj, LvError> {
        let layer = self.cover(b, lv, clock)?;
        let (list, _) = match title {
            Some(t) => look::titled_list(b, t, look::WHITE)?,
            None => look::list(b)?,
        };
        self.overlay = Some(Screen { layer, list: Some(list) });
        Ok(list)
    }

    /// Home: the microphone, then the history, or examples to tap while there is none. Built again from scratch (the overlay goes too).
    #[inline(never)]
    pub fn home(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock, h: &History, accent: i32) -> Result<(), LvError> {
        self.drop_overlay(b)?;
        if let Some(o) = self.home.take() {
            o.del(b)?;
        }
        b.submit(lv)?;
        let layer = look::layer(b)?;
        clock.add(b, layer)?;
        let (list, _) = look::list(b)?;
        self.home = Some(Screen { layer, list: Some(list) });
        let mic = look::mic_action(b, list, if h.len == 0 { "Tap or hold to ask" } else { "" }, accent)?;
        // a hold talks while it lasts
        b.events(mic, &[Ev::LongPressed, Ev::Released])?;
        self.ask = mic;
        b.submit(lv)?;
        if h.len > 0 {
            look::note(b, list, "History")?;
        }
        b.submit(lv)?;
        self.n = 0;
        if h.len == 0 {
            for q in EXAMPLES {
                let (c, _) = look::button_row(b, list, q)?;
                self.bind(c, Action::Say(q, false));
            }
        }
        for i in 0..h.len {
            let e = h.get(i).unwrap();
            let (c, _, _) = look::value_row(b, list, e.q.as_str(), text::first_sentence(e.a.as_str()))?;
            self.bind(c, Action::Open(i));
            b.submit(lv)?;
        }
        self.on = Shown::Home;
        Ok(())
    }

    /// The microphone stays where it was on Home, in its ring, a line of text under it.
    #[inline(never)]
    fn mic(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock, accent: i32) -> Result<Obj, LvError> {
        let layer = self.cover(b, lv, clock)?;
        let (mic, ring) = look::mic_ring(b, layer, accent)?;
        self.bind(mic, Action::Send);
        self.ring = Some(ring);
        b.submit(lv)?;
        Ok(layer)
    }

    #[inline(never)]
    pub fn listening(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock, accent: i32) -> Result<(), LvError> {
        let layer = self.mic(b, lv, clock, accent)?;
        let l = look::lines(b, layer, Cue::Wait.text(), LINE_W, 2)?;
        b.align(l, Align::TopMid, 0, LINE_Y)?;
        self.line = Some(l);
        self.cue = Cue::Wait;
        self.level = 0;
        self.on = Shown::Listening;
        b.submit(lv)
    }

    /// The ring follows the voice (`level` 0-100: up at once, down slowly), the line says what to do.
    #[inline(never)]
    pub fn listening_update(&mut self, b: &mut Batch, cue: Cue, level: i32) -> Result<(), LvError> {
        self.level = level.clamp(0, 100).max(self.level * 3 / 4);
        if let Some(r) = self.ring {
            look::level(b, r, self.level)?;
        }
        if let Some(l) = self.line
            && cue != self.cue
        {
            self.cue = cue;
            b.text(l, cue.text())?;
        }
        Ok(())
    }

    /// Listening goes on into this in place: only the ring and the line change.
    #[inline(never)]
    pub fn thinking(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock, accent: i32) -> Result<(), LvError> {
        if self.on != Shown::Listening {
            self.listening(b, lv, clock, accent)?;
        }
        // the microphone has nothing to send any more
        self.n = 0;
        if let Some(l) = self.line {
            b.text(l, "Thinking")?;
        }
        self.on = Shown::Thinking;
        b.submit(lv)
    }

    /// The ring turns while the phone works; the question, once it is heard.
    #[inline(never)]
    pub fn thinking_update(&mut self, b: &mut Batch, question: &str, step: u32) -> Result<(), LvError> {
        if !question.is_empty() {
            // once: the label goes with it
            if let Some(l) = self.line.take() {
                let mut q = Buf::<NOTE_MAX>::new();
                text::short(question, NOTE_MAX, &mut q);
                b.text(l, q.as_str())?;
            }
        }
        if let Some(r) = self.ring {
            look::turn(b, r, step)?;
        }
        Ok(())
    }

    #[inline(never)]
    pub fn answer(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock, s: &Session, accent: i32) -> Result<(), LvError> {
        let list = self.cover_list(b, lv, clock, None)?;
        let mut q = Buf::<{ NOTE_MAX }>::new();
        text::short(s.question.as_str(), NOTE_MAX, &mut q);
        look::note(b, list, q.as_str())?;
        b.submit(lv)?;
        let mut err = Ok(());
        text::labels(s.answer.as_str(), |piece| {
            if err.is_ok() {
                err = look::paragraph(b, list, piece).and_then(|_| b.submit(lv));
            }
        });
        err?;
        if s.cut {
            look::paragraph(b, list, "...")?;
        }
        if s.can_follow_up() {
            b.submit(lv)?;
            let c = look::mic_action(b, list, "Follow up", accent)?;
            self.bind(c, Action::FollowUp);
            for q in MORE {
                let (c, _) = look::button_row(b, list, q)?;
                self.bind(c, Action::Say(q, true));
            }
            b.submit(lv)?;
        }
        let (d, _) = look::button_row(b, list, "Done")?;
        self.bind(d, Action::Done);
        self.on = Shown::Answer;
        b.submit(lv)
    }

    #[inline(never)]
    pub fn error(&mut self, b: &mut Batch, lv: &Lv, clock: &mut look::Clock, (f, code, said): (Fault, u16, &str), accent: i32) -> Result<(), LvError> {
        let list = self.cover_list(b, lv, clock, None)?;
        look::message(b, list, Glyph::Alert, fault_words(f, code, said).as_str())?;
        b.submit(lv)?;
        if f.retry() != Retry::None {
            let (c, _) = look::action_row(b, list, "Try again", accent)?;
            self.bind(c, Action::Retry);
        }
        let (c, _) = look::button_row(b, list, "Back")?;
        self.bind(c, Action::Back);
        self.on = Shown::Error;
        b.submit(lv)
    }
}
