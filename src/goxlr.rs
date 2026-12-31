//! The sample buttons of a GoXLR, through the open source GoXLR Utility
//! (github.com/GoXLR-on-Linux/goxlr-utility). Its three banks of four buttons
//! are treated like pages with keys.

use crate::{
    audio,
    deck::{plan, Found, Key, Page, Plan, Play, Put, Spot},
    encode::Format,
    library,
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const API: &str = "http://localhost:14564/api";
const BANKS: [&str; 3] = ["A", "B", "C"];
const BUTTONS: [(&str, u32, u32); 4] = [("TopLeft", 0, 0), ("TopRight", 1, 0), ("BottomLeft", 0, 1), ("BottomRight", 1, 1)];
/// Our samples get a folder of their own among those of the GoXLR Utility.
const FOLDER: &str = "Synesthesia";

pub struct Goxlr {
    http: ureq::Agent,
}

/// `goxlr|serial|bank|button|sample`. With the sample in it, a key counts as gone
/// when somebody puts something else on the button.
fn key_id(serial: &str, bank: &str, button: &str, sample: &str) -> String {
    ["goxlr", serial, bank, button, sample].join("|")
}

pub fn is_key(id: &str) -> bool {
    id.starts_with("goxlr|")
}

fn parts(key: &str) -> Option<[&str; 4]> {
    let mut p = key.splitn(5, '|').skip(1);
    Some([p.next()?, p.next()?, p.next()?, p.next()?])
}

/// The banks as pages. The smaller GoXLR Mini has no sample buttons.
fn read(status: &Value) -> Vec<Page> {
    let mut pages = Vec::new();
    for (serial, mixer) in status["mixers"].as_object().into_iter().flatten() {
        let banks = &mixer["sampler"]["banks"];
        if !banks.is_object() || mixer["hardware"]["device_type"] == "Mini" {
            continue;
        }
        for (index, bank) in BANKS.iter().enumerate() {
            let keys = BUTTONS.iter().filter_map(|&(button, col, row)| {
                let sample = banks[bank][button]["samples"].as_array()?.first()?["name"].as_str()?;
                let label = Path::new(sample).file_stem()?.to_string_lossy().into_owned();
                Some(Key { id: key_id(serial, bank, button, sample), col, row, label, sound: true, action: String::new() })
            });
            pages.push(Page {
                id: format!("goxlr|{serial}|{bank}"),
                device: format!("goxlr|{serial}"),
                device_name: "GoXLR".into(),
                profile: format!("goxlr|{serial}"),
                profile_name: "GoXLR".into(),
                name: format!("Bank {bank}"),
                index: index as u32,
                visible: mixer["sampler"]["active_bank"] == *bank,
                folder: false,
                cols: 2,
                rows: 2,
                keys: keys.collect(),
                fixed: true,
                pinned: vec![],
            });
        }
    }
    pages
}

impl Goxlr {
    pub fn new() -> Self {
        let http = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).build().into();
        Self { http }
    }

    /// Looks for the program itself first, because waiting for an answer that never comes is slow.
    fn running() -> bool {
        fs::read_dir(r"\\.\pipe\").is_ok_and(|pipes| pipes.flatten().any(|p| p.file_name().to_string_lossy().contains("goxlr.socket")))
    }

    fn status(&self) -> Result<Value, String> {
        let silent = |e: ureq::Error| format!("The GoXLR Utility doesn't answer: {e}");
        let text = self.http.get(format!("{API}/get-devices")).call().map_err(silent)?.body_mut().read_to_string().map_err(silent)?;
        serde_json::from_str(&text).map_err(|_| "The GoXLR Utility gave an answer Synesthesia doesn't understand.".into())
    }

    fn command(&self, serial: &str, command: Value) -> Result<(), String> {
        let failed = |e: &dyn std::fmt::Display| format!("The GoXLR Utility refused: {e}");
        let body = json!({ "Command": [serial, command] }).to_string();
        let mut answer = self.http.post(format!("{API}/command")).content_type("application/json").send(body).map_err(|e| failed(&e))?;
        let text = answer.body_mut().read_to_string().map_err(|e| failed(&e))?;
        match serde_json::from_str::<Value>(&text) {
            Ok(v) if v.get("Error").is_some() => Err(failed(&v["Error"].as_str().unwrap_or("unknown error"))),
            _ => Ok(()),
        }
    }

    /// Empty if there is no GoXLR.
    pub fn pages(&self) -> Vec<Page> {
        if !Self::running() {
            return vec![];
        }
        self.status().map(|s| read(&s)).unwrap_or_default()
    }

    /// What a button plays now. A button has no volume of its own.
    pub fn sound_on(&self, key: &str) -> Result<Found, String> {
        const GONE: &str = "That sound isn't on the GoXLR any more.";
        let [serial, bank, button, sample] = parts(key).ok_or(GONE)?;
        let status = self.status()?;
        let now = &status["mixers"][serial]["sampler"]["banks"][bank][button];
        index_of(now, sample).ok_or(GONE)?;
        let folder = samples(&status)?;
        let file = [folder.join(sample), folder.join(FOLDER).join(sample)].into_iter().find(|f| f.is_file()).ok_or("The file of this sound can't be found.")?;
        let press = match now["function"].as_str() {
            Some("PlayStop") => 1,
            Some("Loop") => 3,
            _ => 2,
        };
        Ok(Found { file, title: String::new(), volume: 100, press, was: Value::Null })
    }

    pub fn put(&self, device: &str, wish: Option<&Spot>, play: &Play) -> Result<Put, String> {
        let status = self.status()?;
        let pages = read(&status);
        let Plan::Here { page, key: (col, row) } = plan(&pages, device, wish)? else { return Err("The GoXLR has no room for this.".into()) };
        let page = &pages[page];
        let button = BUTTONS.iter().find(|b| (b.1, b.2) == (col, row)).ok_or("The GoXLR has no such button.")?.0;
        let (_, bank) = page.id.rsplit_once('|').unwrap_or_default();
        let serial = page.device.trim_start_matches("goxlr|");
        Ok(Put { key: self.place(&status, serial, bank, button, play)?, ..Default::default() })
    }

    fn place(&self, status: &Value, serial: &str, bank: &str, button: &str, play: &Play) -> Result<String, String> {
        let folder = samples(status)?.join(FOLDER);
        fs::create_dir_all(&folder).map_err(|e| format!("The GoXLR's samples folder can't be used: {e}"))?;
        // A button has no volume of its own, so it goes into the copy.
        let file = library::free_file(&folder, &play.file.file_stem().unwrap_or_default().to_string_lossy(), Format::Wav);
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let key = key_id(serial, bank, button, &name);
        let how = match play.press {
            1 => "PlayStop",
            3 => "Loop",
            _ => "PlayNext",
        };
        let work = || {
            audio::with_volume(play.file, &file, play.volume)?;
            self.command(serial, json!({ "AddSample": [bank, button, format!("{FOLDER}/{name}")] }))?;
            self.wait_for(serial, bank, button, &name)?;
            self.command(serial, json!({ "SetSamplerFunction": [bank, button, how] }))
        };
        work().map(|_| key.clone()).inspect_err(|_| {
            let _ = self.remove(&key);
            let _ = fs::remove_file(&file);
        })
    }

    /// It measures how loud a sample is before the sample shows up, which takes longer for a long one.
    fn wait_for(&self, serial: &str, bank: &str, button: &str, name: &str) -> Result<(), String> {
        const REFUSED: &str = "The GoXLR Utility didn't take the sound.";
        for tries in 0..600 {
            let now = self.status()?;
            let sampler = &now["mixers"][serial]["sampler"];
            if index_of(&sampler["banks"][bank][button], name).is_some() {
                return Ok(());
            }
            let state = &sampler["processing_state"];
            if let Some(e) = state["last_error"].as_str() {
                return Err(format!("{REFUSED} It says: {e}"));
            }
            if tries > 50 && state["progress"].is_null() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(REFUSED.into())
    }

    /// Puts the changed sound in the place of the old one. Nothing if that is gone.
    pub fn change(&self, key: &str, play: &Play) -> Result<Option<String>, String> {
        let status = self.status()?;
        let Some([serial, bank, button, _]) = parts(key).filter(|_| read(&status).iter().any(|p| p.keys.iter().any(|k| k.id == key))) else { return Ok(None) };
        self.remove(key)?;
        self.place(&status, serial, bank, button, play).map(Some)
    }

    pub fn remove(&self, key: &str) -> Result<(), String> {
        let Some([serial, bank, button, sample]) = parts(key) else { return Ok(()) };
        let status = self.status()?;
        if let Some(i) = index_of(&status["mixers"][serial]["sampler"]["banks"][bank][button], sample) {
            self.command(serial, json!({ "RemoveSampleByIndex": [bank, button, i] }))?;
        }
        // Only ever a copy that was made here: it is in our folder, and the name can't lead out of it.
        if let (Some(name), Ok(folder)) = (Path::new(sample).file_name(), samples(&status)) {
            let _ = fs::remove_file(folder.join(FOLDER).join(name));
        }
        Ok(())
    }
}

fn samples(status: &Value) -> Result<PathBuf, String> {
    status["paths"]["samples_directory"].as_str().map(PathBuf::from).ok_or("The GoXLR Utility didn't say where its samples are.".into())
}

/// Which of a button's samples this is. The GoXLR Utility gives their names without the folder.
fn index_of(button: &Value, name: &str) -> Option<usize> {
    button["samples"].as_array()?.iter().position(|s| s["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banks_are_pages() {
        let sample = |name: &str| json!({ "function": "PlayNext", "samples": [{ "name": name }] });
        let status = json!({ "mixers": {
            "S1": { "hardware": { "device_type": "Full" }, "sampler": { "active_bank": "B", "banks": { "A": { "TopRight": sample("oh no.wav"), "TopLeft": { "samples": [] } }, "B": {}, "C": {} } } },
            "S2": { "hardware": { "device_type": "Mini" }, "sampler": null },
        } });
        let pages = read(&status);
        assert_eq!(pages.iter().map(|p| (p.name.as_str(), p.keys.len(), p.visible)).collect::<Vec<_>>(), [("Bank A", 1, false), ("Bank B", 0, true), ("Bank C", 0, false)]);
        let key = &pages[0].keys[0];
        assert_eq!((key.col, key.row, key.label.as_str()), (1, 0, "oh no"));
        assert!(is_key(&key.id));
        assert_eq!(parts(&key.id), Some(["S1", "A", "TopRight", "oh no.wav"]));
        assert_eq!(plan(&pages, "goxlr|S1", None), Ok(Plan::Here { page: 0, key: (0, 0) }));
        assert!(read(&json!({})).is_empty());
    }

    #[test]
    fn finds_a_sample_on_a_button() {
        let button = json!({ "samples": [{ "name": "a.wav" }, { "name": "B.wav" }] });
        assert_eq!((index_of(&button, "b.wav"), index_of(&button, "c.wav"), index_of(&json!({}), "a.wav")), (Some(1), None, None));
    }
}
