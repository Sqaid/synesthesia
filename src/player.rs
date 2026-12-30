//! Plays a sound itself, for keyboard shortcuts and MIDI pads. (A Stream Deck and
//! a GoXLR play their own.) Uses the oldest sound interface of Windows, which
//! takes a WAV as it is and converts it to whatever the output wants.

use crate::audio;
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use windows::Win32::Media::Audio::{
    waveOutClose, waveOutGetNumDevs, waveOutMessage, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite, CALLBACK_NULL, HWAVEOUT, WAVEFORMATEX,
    WAVEHDR, WAVE_MAPPER, WHDR_BEGINLOOP, WHDR_DONE, WHDR_ENDLOOP,
};

#[derive(Default)]
pub struct Player {
    /// What is playing, by sound. Setting the flag stops it.
    playing: Arc<Mutex<HashMap<String, Vec<Arc<AtomicBool>>>>>,
}

impl Player {
    /// Does what a key press means in Stream Deck's terms: 0 plays on top,
    /// 1 starts and stops, 2 starts over, 3 repeats until the next press.
    pub fn press(&self, id: &str, file: &Path, volume: u8, press: u8, output: &str) -> Result<(), String> {
        let was_playing = press != 0 && self.stop(id);
        if was_playing && press != 2 {
            return Ok(());
        }
        let wav = audio::read_wav(file, volume)?;
        let device = find(output);
        let stop = Arc::new(AtomicBool::new(false));
        self.lock().entry(id.to_owned()).or_default().push(stop.clone());
        let (playing, id) = (self.playing.clone(), id.to_owned());
        thread::spawn(move || {
            play(wav, device, press == 3, &stop);
            let mut playing = playing.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(all) = playing.get_mut(&id) {
                all.retain(|s| !Arc::ptr_eq(s, &stop));
                if all.is_empty() {
                    playing.remove(&id);
                }
            }
        });
        Ok(())
    }

    /// True if it was playing.
    pub fn stop(&self, id: &str) -> bool {
        self.lock().remove(id).is_some_and(|all| {
            all.iter().for_each(|s| s.store(true, Ordering::Relaxed));
            !all.is_empty()
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Vec<Arc<AtomicBool>>>> {
        self.playing.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// This interface numbers its outputs. The number for an id like the ones in `win::outputs`,
/// or the default output if it isn't plugged in.
fn find(output: &str) -> u32 {
    const ID: u32 = 0x811; // DRV_QUERYFUNCTIONINSTANCEID
    const ID_SIZE: u32 = 0x812;
    if output.is_empty() {
        return WAVE_MAPPER;
    }
    let id = |n: u32| unsafe {
        let device = Some(HWAVEOUT(n as usize as _));
        let mut bytes = 0usize;
        waveOutMessage(device, ID_SIZE, &mut bytes as *mut usize as usize, 0);
        let mut text = vec![0u16; bytes / 2];
        waveOutMessage(device, ID, text.as_mut_ptr() as usize, bytes);
        String::from_utf16_lossy(&text).trim_end_matches('\0').to_owned()
    };
    (0..unsafe { waveOutGetNumDevs() }).find(|n| id(*n).eq_ignore_ascii_case(output)).unwrap_or(WAVE_MAPPER)
}

fn play(mut wav: audio::Wav, device: u32, repeat: bool, stop: &AtomicBool) {
    let block = wav.channels * 2;
    let format = WAVEFORMATEX {
        wFormatTag: 1, // plain samples
        nChannels: wav.channels,
        nSamplesPerSec: wav.rate,
        nAvgBytesPerSec: wav.rate * block as u32,
        nBlockAlign: block,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    const SIZE: u32 = size_of::<WAVEHDR>() as u32;
    unsafe {
        let mut out = HWAVEOUT::default();
        if waveOutOpen(Some(&mut out), device, &format, None, None, CALLBACK_NULL) != 0 {
            return;
        }
        let mut header = WAVEHDR { lpData: windows::core::PSTR(wav.samples.as_mut_ptr() as _), dwBufferLength: (wav.samples.len() * 2) as u32, ..Default::default() };

        if waveOutPrepareHeader(out, &mut header, SIZE) == 0 {
            // Windows wants to be asked for a loop only once the header is prepared.
            if repeat {
                header.dwFlags |= WHDR_BEGINLOOP | WHDR_ENDLOOP;
                header.dwLoops = u32::MAX;
            }
            if waveOutWrite(out, &mut header, SIZE) == 0 {
                // Windows writes to the header while it plays.
                while !stop.load(Ordering::Relaxed) && std::ptr::read_volatile(&raw const header.dwFlags) & WHDR_DONE == 0 {
                    thread::sleep(Duration::from_millis(5));
                }
            }
            waveOutReset(out);
            waveOutUnprepareHeader(out, &mut header, SIZE);
        }
        waveOutClose(out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Silent: the volume is zero.
    #[test]
    fn presses() {
        let file = std::env::temp_dir().join(format!("synesthesia-player-{}.wav", std::process::id()));
        std::fs::write(&file, audio::test_wav(44_100 * 2)).unwrap();
        let p = Player::default();
        let count = || p.lock().get("a").map_or(0, Vec::len);
        let press = |how| p.press("a", &file, 0, how, "").unwrap();
        press(1);
        assert_eq!(count(), 1);
        press(1);
        assert_eq!(count(), 0, "the second press stops it");
        press(2);
        press(2);
        assert_eq!(count(), 1, "starts over");
        press(0);
        press(0);
        assert_eq!(count(), 3, "on top of itself");
        assert!(p.stop("a") && !p.stop("a"));
        press(3);
        press(3);
        assert_eq!(count(), 0);
        assert!(p.press("a", Path::new("nope.wav"), 50, 1, "").is_err());
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn an_output_that_is_gone() {
        assert_eq!(find("{0.0.0.00000000}.{nope}"), WAVE_MAPPER);
        for o in crate::win::outputs() {
            assert_ne!(find(&o.id), WAVE_MAPPER, "{}", o.name);
        }
    }
}
