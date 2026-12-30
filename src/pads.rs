//! Keyboard shortcuts and MIDI pads. With these any device can play sounds: a
//! keyboard, a macro pad, a mouse whose software sends a shortcut, or a pad controller.
//!
//! Windows sends both as messages to one thread, which does nothing else.

use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{
        mpsc::{channel, Sender},
        Arc, Mutex,
    },
    time::Duration,
};
use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    Media::{
        Audio::{midiInClose, midiInGetDevCapsW, midiInGetNumDevs, midiInOpen, midiInReset, midiInStart, CALLBACK_THREAD, HMIDIIN, MIDIINCAPSW},
        MM_MIM_DATA,
    },
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT},
        WindowsAndMessaging::{GetMessageW, PeekMessageW, PostThreadMessageW, SetTimer, MSG, PM_NOREMOVE, WM_APP, WM_HOTKEY, WM_TIMER},
    },
};

/// What plays a sound. The label is how the window writes it.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Trigger {
    /// `mods` as Windows counts them: 1 Alt, 2 Ctrl, 4 Shift, 8 Windows. `code` is a virtual key.
    Keys { mods: u32, code: u32, label: String },
    Midi { device: String, status: u8, number: u8, label: String },
}

impl Trigger {
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Keys { mods: a, code: b, .. }, Self::Keys { mods: c, code: d, .. }) => (a, b) == (c, d),
            (Self::Midi { device: a, status: b, number: c, .. }, Self::Midi { device: d, status: e, number: f, .. }) => (a, b, c) == (d, e, f),
            _ => false,
        }
    }

    /// A shortcut is taken away from every other program, so it can't be a key people type with.
    pub fn check(&self) -> Result<(), String> {
        match self {
            Self::Keys { mods, code, .. } => {
                let special = matches!(code, 0x60..=0x6F | 0x70..=0x87 | 0xA6..=0xB7); // number pad, F1 to F24, media keys
                let modifier = matches!(code, 0x10..=0x12 | 0x5B..=0x5C | 0xA0..=0xA5);
                if *code == 0 || *code > 0xFE || modifier || mods & !15 != 0 || (mods & !4 == 0 && !special) {
                    return Err("Hold Ctrl or Alt with it, or use a key you don't type with, like F13 or one on the number pad.".into());
                }
                Ok(())
            }
            Self::Midi { .. } => Ok(()),
        }
    }
}

pub enum Hit {
    /// The sound with this id has to play.
    Sound(String),
    /// Something was pressed while listening for a new trigger.
    Heard(Trigger),
}

#[derive(Default)]
struct Wanted {
    triggers: Vec<(String, Trigger)>,
    listening: bool,
    reply: Option<Sender<Vec<String>>>,
}

pub struct Pads {
    thread: u32,
    wanted: Arc<Mutex<Wanted>>,
}

const RELOAD: u32 = WM_APP + 1;

impl Pads {
    pub fn new(hit: impl Fn(Hit) + Send + 'static) -> Self {
        let wanted = Arc::new(Mutex::new(Wanted::default()));
        let (tx, rx) = channel();
        let theirs = wanted.clone();
        std::thread::spawn(move || {
            unsafe {
                // Asking for a message makes the queue that others can post to.
                let _ = PeekMessageW(&mut MSG::default(), None, WM_APP, WM_APP, PM_NOREMOVE);
                let _ = tx.send(GetCurrentThreadId());
            }
            Listener { wanted: theirs, hit, keys: HashMap::new(), midi: vec![], triggers: vec![], listening: false }.run();
        });
        Self { thread: rx.recv().unwrap_or(0), wanted }
    }

    /// Starts to use these triggers. Returns the sounds whose shortcut another program has.
    /// While `listening`, nothing plays and MIDI pads are reported instead.
    pub fn set(&self, triggers: Vec<(String, Trigger)>, listening: bool) -> Vec<String> {
        let (tx, rx) = channel();
        *self.wanted.lock().unwrap_or_else(|e| e.into_inner()) = Wanted { triggers, listening, reply: Some(tx) };
        let _ = unsafe { PostThreadMessageW(self.thread, RELOAD, WPARAM(0), LPARAM(0)) };
        rx.recv_timeout(Duration::from_secs(3)).unwrap_or_default()
    }
}

/// The MIDI devices that are plugged in. Asking doesn't open them.
pub fn midi_devices() -> Vec<String> {
    let name = |i| unsafe {
        let mut caps = MIDIINCAPSW::default();
        let ok = midiInGetDevCapsW(i, &mut caps, size_of::<MIDIINCAPSW>() as u32) == 0;
        let letters = caps.szPname; // the struct is packed, so this is a copy
        ok.then(|| String::from_utf16_lossy(&letters).trim_end_matches('\0').to_owned())
    };
    (0..unsafe { midiInGetNumDevs() }).map(|i| name(i as usize).unwrap_or_default()).collect()
}

/// Pads and buttons, not the notes' ends and not the knobs. Status and number tell them apart.
fn pad(message: usize) -> Option<(u8, u8)> {
    let [status, number, value, _] = (message as u32).to_le_bytes();
    match status & 0xF0 {
        0x90 if value > 0 => Some((status, number)),
        0xB0 if value == 127 => Some((status, number)),
        _ => None,
    }
}

struct Listener<F: Fn(Hit)> {
    wanted: Arc<Mutex<Wanted>>,
    hit: F,
    keys: HashMap<usize, String>,
    midi: Vec<(HMIDIIN, String)>,
    triggers: Vec<(String, Trigger)>,
    listening: bool,
}

impl<F: Fn(Hit)> Listener<F> {
    fn run(mut self) {
        let mut plugged = midi_devices();
        unsafe {
            SetTimer(None, 0, 2000, None);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                match m.message {
                    RELOAD => self.reload(),
                    WM_HOTKEY => {
                        if let Some(id) = self.keys.get(&m.wParam.0) {
                            (self.hit)(Hit::Sound(id.clone()));
                        }
                    }
                    MM_MIM_DATA => self.midi_message(HMIDIIN(m.wParam.0 as _), m.lParam.0 as usize),
                    WM_TIMER if self.uses_midi() => {
                        let now = midi_devices();
                        if now != plugged {
                            plugged = now;
                            self.open_midi();
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Some MIDI devices serve one program at a time, so they are left alone until they are needed.
    fn uses_midi(&self) -> bool {
        self.listening || self.triggers.iter().any(|(_, t)| matches!(t, Trigger::Midi { .. }))
    }

    fn reload(&mut self) {
        let reply = {
            let mut w = self.wanted.lock().unwrap_or_else(|e| e.into_inner());
            (self.triggers, self.listening) = (w.triggers.clone(), w.listening);
            w.reply.take()
        };
        for (n, _) in self.keys.drain() {
            let _ = unsafe { UnregisterHotKey(None, n as i32) };
        }
        let mut taken = Vec::new();
        if !self.listening {
            for (n, (id, trigger)) in self.triggers.iter().enumerate() {
                let Trigger::Keys { mods, code, .. } = trigger else { continue };
                match unsafe { RegisterHotKey(None, n as i32 + 1, HOT_KEY_MODIFIERS(*mods) | MOD_NOREPEAT, *code) } {
                    Ok(()) => drop(self.keys.insert(n + 1, id.clone())),
                    Err(_) => taken.push(id.clone()),
                }
            }
        }
        self.open_midi();
        if let Some(reply) = reply {
            let _ = reply.send(taken);
        }
    }

    fn open_midi(&mut self) {
        for (h, _) in self.midi.drain(..) {
            unsafe {
                midiInReset(h);
                midiInClose(h);
            }
        }
        if !self.uses_midi() {
            return;
        }
        for (i, name) in midi_devices().into_iter().enumerate() {
            let mut h = HMIDIIN::default();
            unsafe {
                if midiInOpen(&mut h, i as u32, Some(GetCurrentThreadId() as usize), None, CALLBACK_THREAD) == 0 {
                    midiInStart(h);
                    self.midi.push((h, name));
                }
            }
        }
    }

    fn midi_message(&self, from: HMIDIIN, message: usize) {
        let Some((status, number)) = pad(message) else { return };
        let Some((_, device)) = self.midi.iter().find(|(h, _)| *h == from) else { return };
        let heard = Trigger::Midi { device: device.clone(), status, number, label: format!("{device}, pad {number}") };
        if self.listening {
            (self.hit)(Hit::Heard(heard));
        } else if let Some((id, _)) = self.triggers.iter().find(|(_, t)| t.same(&heard)) {
            (self.hit)(Hit::Sound(id.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(mods: u32, code: u32) -> Trigger {
        Trigger::Keys { mods, code, label: "x".into() }
    }

    #[test]
    fn keys_people_type_with_are_refused() {
        for bad in [keys(0, 0x41), keys(4, 0x41), keys(0, 0x20), keys(2, 0x11), keys(0, 0), keys(2, 999)] {
            assert!(bad.check().is_err(), "{bad:?}");
        }
        for good in [keys(2, 0x41), keys(3, 0x31), keys(0, 0x7C), keys(0, 0x61), keys(4, 0x70), keys(0, 0xB3)] {
            assert!(good.check().is_ok(), "{good:?}");
        }
    }

    #[test]
    fn midi_messages() {
        assert_eq!(pad(0x64_3C_90), Some((0x90, 0x3C)));
        assert_eq!(pad(0x00_3C_90), None, "a note that ends");
        assert_eq!(pad(0x40_3C_80), None);
        assert_eq!(pad(0x7F_10_B2), Some((0xB2, 0x10)));
        assert_eq!(pad(0x40_10_B2), None, "a knob on its way");
    }

    #[test]
    fn labels_do_not_make_a_difference() {
        assert!(keys(2, 5).same(&Trigger::Keys { mods: 2, code: 5, label: "y".into() }));
        assert!(!keys(2, 5).same(&keys(3, 5)));
    }

    /// F24 with every modifier, which nobody uses. Asks Windows for real, but presses nothing.
    #[test]
    fn a_shortcut_is_used_once() {
        let trigger = || vec![("a".to_owned(), keys(15, 0x87))];
        let first = Pads::new(|_| {});
        assert!(first.set(trigger(), false).is_empty());
        let second = Pads::new(|_| {});
        assert_eq!(second.set(trigger(), false), ["a"], "taken");
        first.set(trigger(), true);
        assert!(second.set(trigger(), false).is_empty(), "free while the first one listens");
        second.set(vec![], false);
    }
}
