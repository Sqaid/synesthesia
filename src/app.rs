//! What happens when something is pressed in the window.

use crate::{
    audio::{self, Finish},
    browser,
    deck::{key_title, new_page, plan, usual_output, Deck, Page, Picture, Plan, Play, Put, Spot, NOT_RUNNING},
    encode::Format,
    goxlr::{self, Goxlr},
    library::{self, Config, Sound},
    pads::{self, Hit, Pads, Trigger},
    picture,
    player::Player,
    setup,
    software::{self, Program},
    update::{self, Source, Update},
    win,
    youtube::{self, YouTube},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    env, fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, OnceLock,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Longer videos are opened for trimming instead of being put on a key whole.
const WHOLE: f64 = 600.0;
const LONGEST: f64 = 3.0 * 3600.0;
/// The device that is no device: Synesthesia plays these sounds itself.
const OWN: &str = "own";
/// Virtual soundboards are devices too. This comes before the id of the program.
const BOARD: &str = "app|";
/// What the YouTube hotkey is called among the shortcuts, where the others have the id of their sound.
const LINK: &str = "link";
/// The switch that makes Synesthesia do the same as that hotkey.
pub const LINK_SWITCH: &str = "--link";

pub struct App {
    emit: Box<dyn Fn(&str, Value) + Send + Sync>,
    settings: PathBuf,
    config: Mutex<Config>,
    sounds: Mutex<Vec<Sound>>,
    youtube: YouTube,
    deck: Deck,
    goxlr: Goxlr,
    player: Player,
    pads: OnceLock<Pads>,
    /// Downloads the person has stopped.
    stopped: Mutex<HashSet<String>>,
    /// It was started to fill in a link, which has to wait until the window is ready.
    link_first: AtomicBool,
    /// A newer Synesthesia that was found.
    update: Mutex<Option<Update>>,
    /// For the sound that is being edited, with its id: the detailed waveform, and how it sounds with effects.
    waveform: Mutex<(String, Vec<u8>)>,
    preview: Mutex<(String, Vec<u8>)>,
}

/// Where a sound goes: a device and maybe a key on it, or a shortcut.
#[derive(Deserialize)]
struct Goal {
    device: String,
    spot: Option<Spot>,
    /// The window has said that a sound will move to a new page to make room for the arrow.
    may_move: bool,
    trigger: Option<Trigger>,
}

#[derive(Deserialize)]
struct Add {
    /// Made up by the window, to tell downloads apart.
    job: String,
    link: String,
    /// Only download; the person wants to trim it before it goes on a key.
    trim: bool,
    goal: Goal,
}

/// What came of putting a sound on a key.
struct Placed {
    sound: Sound,
    /// Another key went to the new page with it.
    moved: bool,
    warning: Option<String>,
}

#[derive(Deserialize)]
struct Edit {
    id: String,
    name: String,
    start: f64,
    end: f64,
    volume: u8,
    press: u8,
    thumbnail: bool,
    finish: Finish,
    format: Format,
    trigger: Option<Trigger>,
}

/// The GitHub page of the developer, if this copy was built with one.
fn contact() -> Option<&'static str> {
    Some(env!("CARGO_PKG_HOMEPAGE")).filter(|page| page.starts_with("https://github.com/"))
}

fn update_folder() -> PathBuf {
    crate::data_folder().join("Update")
}

fn args<T: for<'a> Deserialize<'a>>(v: Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| format!("Something went wrong in Synesthesia: {e}"))
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A plan for the window, or why there is none.
fn say(plan: Result<Plan, String>) -> Value {
    plan.map_or_else(|why| json!({ "kind": "full", "why": why }), |p| json!(p))
}

impl App {
    pub fn new(emit: Box<dyn Fn(&str, Value) + Send + Sync>) -> Arc<Self> {
        let settings = env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(env::temp_dir).join("Synesthesia");
        let _ = fs::create_dir_all(&settings);
        let mut config: Config = library::load(&settings.join("config.json"));
        if config.folder.as_os_str().is_empty() {
            config.folder = win::music_folder().unwrap_or_else(|| settings.clone()).join("Synesthesia");
        }
        let app = Arc::new(Self {
            emit,
            sounds: Mutex::new(library::load(&settings.join("library.json"))),
            youtube: YouTube::new(&settings.join("clients.json")),
            config: Mutex::new(config),
            settings,
            deck: Deck::default(),
            goxlr: Goxlr::new(),
            player: Player::default(),
            pads: OnceLock::new(),
            stopped: Mutex::default(),
            link_first: AtomicBool::new(false),
            update: Mutex::default(),
            waveform: Mutex::default(),
            preview: Mutex::default(),
        });
        let theirs = Arc::downgrade(&app);
        let pads = Pads::new(move |hit| {
            let Some(app) = theirs.upgrade() else { return };
            match hit {
                Hit::Heard(trigger) => (app.emit)("heard", json!(trigger)),
                // Pads listen on this thread, and looking into a browser can take a moment.
                Hit::Sound(id) if id == LINK => drop(std::thread::spawn(move || app.show_link())),
                Hit::Sound(id) => {
                    if let Err(e) = app.press(&id) {
                        (app.emit)("problem", json!(e));
                    }
                }
            }
        });
        let _ = app.pads.set(pads);
        app.use_triggers(false);
        let theirs = Arc::downgrade(&app);
        std::thread::spawn(move || {
            let _ = fs::remove_dir_all(update_folder()); // what the last update left behind
            while let Some(app) = theirs.upgrade() {
                // Nobody asked for this, so nobody has to know when it doesn't work.
                let mut minutes = 24 * 60;
                if lock(&app.config).check_updates && Source::new().is_some() {
                    match app.look_for_update() {
                        Ok(()) => (app.emit)("update", json!(*lock(&app.update))),
                        Err(_) => minutes = 15, // the internet may not be there yet right after Windows starts
                    }
                }
                drop(app);
                std::thread::sleep(Duration::from_secs(minutes * 60));
            }
        });
        app
    }

    // ---- updates ----

    fn look_for_update(&self) -> Result<(), String> {
        let found = Source::new().ok_or("This copy of Synesthesia doesn't know yet where new versions are published.")?.check()?;
        *lock(&self.update) = found;
        Ok(())
    }

    /// Downloads the new program and starts it. It closes this one, takes its place and opens again.
    fn start_update(&self) -> Result<(), String> {
        let update = lock(&self.update).clone().ok_or("There is no newer version.")?;
        let program = update::download(&update, &update_folder(), |part| (self.emit)("updating", json!(part)))?;
        std::process::Command::new(program).arg("--update").spawn().map_err(|e| format!("The new version can't be started: {e}"))?;
        Ok(())
    }

    /// Whether to stay in the background when the window closes, so that shortcuts keep working.
    pub fn stays(&self) -> bool {
        let c = lock(&self.config);
        c.background && (c.link_key.is_some() || c.lite != Some(true) && lock(&self.sounds).iter().any(|s| s.trigger.is_some()))
    }

    // ---- Full or Lite ----

    fn lite(&self) -> bool {
        lock(&self.config).lite == Some(true)
    }

    /// Shortcuts and pads of sounds stop in Lite, and work again in Full.
    fn set_lite(&self, lite: Option<bool>) -> Result<Value, String> {
        let lite = lite.ok_or("Choose Full or Lite first.")?;
        let config = self.set_config(json!({ "lite": lite }))?;
        if lite {
            for s in lock(&self.sounds).iter() {
                self.player.stop(&s.id);
            }
        }
        self.use_triggers(false);
        Ok(config)
    }

    // ---- the video in the browser ----

    fn link(&self) -> Value {
        browser::youtube().map_or_else(|why| json!({ "problem": why }), |link| json!({ "link": link }))
    }

    /// Opens the window with the link of the video that is open in the browser.
    pub fn show_link(&self) {
        (self.emit)("link", self.link());
    }

    /// The same, for when the window is only just being made.
    pub fn link_first(&self) {
        self.link_first.store(true, Ordering::Relaxed);
    }

    fn set_link_key(&self, trigger: Option<Trigger>) -> Result<Value, String> {
        if let Some(t) = &trigger {
            self.usable(LINK, t)?;
        }
        let old = lock(&self.config).link_key.clone();
        let config = self.set_config(json!({ "link_key": trigger }))?;
        if self.use_triggers(false).iter().any(|taken| taken == LINK) {
            self.set_config(json!({ "link_key": old }))?;
            self.use_triggers(false);
            return Err("Another program already uses that shortcut. Choose another one.".into());
        }
        Ok(config)
    }

    /// The hotkey as a Stream Deck key. It starts Synesthesia, so it also works when that is closed.
    fn put_link_key(&self, goal: Goal) -> Result<Value, String> {
        let program = setup::to_start().ok_or("Synesthesia doesn't know where it is on this PC. Install it first.")?;
        let picture = self.settings.join("key.png");
        fs::write(&picture, include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"))).map_err(|e| format!("The picture for the key can't be saved: {e}"))?;
        self.take_link_key_off()?; // there is never more than one
        let wish = goal.spot.or_else(|| lock(&self.config).page.clone());
        let put = self.deck.put_program(&goal.device, wish.as_ref(), goal.may_move, "Get link", &program, LINK_SWITCH, picture)?;
        self.follow(&put, None)?;
        let config = self.set_config(json!({ "link_deck": put.key }))?;
        Ok(json!({ "config": config, "moved": put.moved.is_some(), "warning": put.warning }))
    }

    fn take_link_key_off(&self) -> Result<Value, String> {
        let key = lock(&self.config).link_deck.clone();
        if let Some(key) = key {
            self.deck.remove(&key)?;
        }
        self.set_config(json!({ "link_deck": null }))
    }

    pub fn handle(&self, cmd: &str, a: Value) -> Result<Value, String> {
        let id = || a["id"].as_str().map(str::to_owned).ok_or("Something went wrong in Synesthesia: no id".to_owned());
        let done = |r: Result<(), String>| r.map(|_| Value::Null);
        let installed = |r: Result<(), String>| r.map(|_| json!(setup::status()));
        match cmd {
            "state" => Ok(self.state()),
            "look" => Ok(self.look()),
            "install" => installed(setup::install().and_then(|_| self.set_lite(a["lite"].as_bool()).map(drop))),
            "edition" => self.set_lite(a["lite"].as_bool()),
            "desktop" => installed(setup::set_desktop(a["on"] == true)),
            "autostart" => installed(setup::set_autostart(a["on"] == true)),
            "open_deck" => done(Deck::open()),
            "open_program" => done(self.program(&id()?, false).and_then(|p| p.open())),
            // Which program the button at the top opens, or which soundboard to use.
            "pick_program" => {
                let dialog = rfd::FileDialog::new().add_filter("Programs", &["exe", "lnk", "url", "bat", "cmd"]);
                Ok(match dialog.pick_file() {
                    Some(file) if a["soundboard"] == true => self.set_config(json!({ "soundboard_file": file, "device": format!("{BOARD}{}", software::OTHER) }))?,
                    Some(file) => self.set_config(json!({ "software_file": file, "software": software::OTHER }))?,
                    None => Value::Null,
                })
            }
            "new_page" => {
                let put = self.deck.new_page(&id()?, a["may_move"] == true)?;
                self.follow(&put, None)?;
                Ok(json!({ "page": put.page, "moved": put.moved.is_some(), "warning": put.warning }))
            }
            // While a shortcut is being chosen, pressing one mustn't play anything.
            "listen" => {
                self.use_triggers(a["on"] == true);
                Ok(Value::Null)
            }
            "link_key" => self.set_link_key(args(a["trigger"].clone())?),
            "link_on_deck" => self.put_link_key(args(a["goal"].clone())?),
            "link_off_deck" => self.take_link_key_off(),
            "link_first" => Ok(if self.link_first.swap(false, Ordering::Relaxed) { self.link() } else { Value::Null }),
            "usable" => done(self.usable(a["id"].as_str().unwrap_or_default(), &args(a["trigger"].clone())?)),
            "add" => self.add(args(a)?),
            "stop" => {
                lock(&self.stopped).insert(id()?);
                Ok(Value::Null)
            }
            "edit" => self.edit(args(a)?),
            // For listening to a part before it is saved.
            "gain" => {
                let (from, to) = (a["start"].as_f64().unwrap_or(0.0), a["end"].as_f64().unwrap_or(0.0));
                audio::even_out(&self.sound(&id()?)?.extra("m4a"), from, to).map(|g| json!(g))
            }
            // These two are fetched with `media` once they are ready.
            "preview" => {
                let id = id()?;
                let (from, to) = (a["start"].as_f64().unwrap_or(0.0), a["end"].as_f64().unwrap_or(0.0));
                let (data, pops) = audio::with_effects(&self.sound(&id)?.extra("m4a"), from, to, args(a["finish"].clone())?)?;
                *lock(&self.preview) = (id, data);
                Ok(json!({ "pops": pops }))
            }
            "silence" => {
                let (from, to) = (a["start"].as_f64().unwrap_or(0.0), a["end"].as_f64().unwrap_or(0.0));
                audio::without_silence(&self.sound(&id()?)?.extra("m4a"), from, to).map(|part| json!(part))
            }
            "booms" => audio::booms(&self.sound(&id()?)?.extra("m4a")).map(|times| json!(times)),
            "forget" => {
                for kept in [&self.preview, &self.waveform] {
                    *lock(kept) = Default::default();
                }
                Ok(Value::Null)
            }
            "waveform" => {
                let id = id()?;
                if lock(&self.waveform).0 != id {
                    let data = audio::waveform(&self.sound(&id)?.extra("m4a"))?;
                    *lock(&self.waveform) = (id, data);
                }
                Ok(Value::Null)
            }
            "check_update" => {
                self.look_for_update()?;
                Ok(json!(*lock(&self.update)))
            }
            "update" => done(self.start_update()),
            "whats_new" => {
                if let Some(u) = &*lock(&self.update) {
                    win::open(&u.page);
                }
                Ok(Value::Null)
            }
            "report" => {
                win::open(update::report(env!("CARGO_PKG_REPOSITORY"), if self.lite() { "Lite" } else { "Full" }));
                Ok(Value::Null)
            }
            "contact" => {
                if let Some(page) = contact() {
                    win::open(page);
                }
                Ok(Value::Null)
            }
            "put" => {
                let p = self.put(&id()?, args(a["goal"].clone())?)?;
                Ok(json!({ "sound": p.sound, "moved": p.moved, "warning": p.warning }))
            }
            "take_off" => self.take_off(&id()?).map(|s| json!(s)),
            "delete" => self.delete(&id()?),
            "config" => self.set_config(a),
            "pick_folder" => Ok(match rfd::FileDialog::new().set_directory(&lock(&self.config).folder.clone()).pick_folder() {
                Some(folder) => self.set_config(json!({ "folder": folder }))?,
                None => Value::Null,
            }),
            "open_folder" => {
                let folder = lock(&self.config).folder.clone();
                fs::create_dir_all(&folder).map_err(|e| format!("The folder can't be opened: {e}"))?;
                win::open(folder);
                Ok(Value::Null)
            }
            "open_video" => {
                let s = self.sound(&id()?)?;
                win::open(format!("https://www.youtube.com/watch?v={}", s.video));
                Ok(Value::Null)
            }
            _ => Err(format!("Something went wrong in Synesthesia: unknown command {cmd}")),
        }
    }

    pub fn media(&self, id: &str, kind: &str) -> Option<Vec<u8>> {
        let ready = |m: &Mutex<(String, Vec<u8>)>| Some(lock(m)).filter(|m| m.0 == id).map(|m| m.1.clone());
        match kind {
            "waveform" => ready(&self.waveform),
            "preview" => ready(&self.preview),
            "made" => fs::read(self.sound(id).ok()?.file).ok(),
            _ => fs::read(self.sound(id).ok()?.extra(kind)).ok(),
        }
    }

    fn state(&self) -> Value {
        json!({
            "config": *lock(&self.config),
            "sounds": *lock(&self.sounds),
            "outputs": win::outputs(),
            "usual": usual_output(),
            "version": env!("CARGO_PKG_VERSION"),
            "not_running": NOT_RUNNING,
            "setup": setup::status(),
            "update": *lock(&self.update),
            "can_update": Source::new().is_some(),
            "can_contact": contact().is_some(),
        })
    }

    /// A program by its id. The one that was chosen by hand is another one for soundboards.
    fn program(&self, id: &str, soundboard: bool) -> Result<Program, String> {
        let chosen = || {
            let c = lock(&self.config);
            if soundboard { c.soundboard_file.clone() } else { c.software_file.clone() }
        };
        let found = if id == software::OTHER { chosen().map(|f| Program::chosen(&f)) } else { software::installed().into_iter().find(|p| p.id == id) };
        found.ok_or("That program isn't on this PC. Choose another one.".into())
    }

    /// Every device there is, its pages, and what adding a sound would do on each.
    fn look(&self) -> Value {
        if self.lite() {
            return json!({ "boards": [], "pages": [], "plans": [], "grows": [], "programs": [], "connected": false });
        }
        let mut boards: Vec<Value> = Vec::new();
        let mut pages: Vec<Page> = Vec::new();
        let mut problem = None;
        match self.deck.pages() {
            Ok(found) => pages = found,
            Err(e) if Deck::installed() => problem = Some(e),
            Err(_) => {}
        }
        // Real grids of keys come before the few macro keys of a keyboard.
        pages.sort_by_key(|p| !(p.cols > 1 && p.rows > 1));
        pages.extend(self.goxlr.pages());
        // The app also counts what isn't plugged in with a cable, like a phone. Keys of a keyboard are no Stream Deck.
        let plugged = win::stream_deck();
        let connected = Deck::installed() && (plugged || pages.iter().any(|p| !p.fixed && p.cols > 1 && p.rows > 1));
        let silent = problem.map(|e| json!({ "id": "streamdeck", "name": "Stream Deck", "kind": "streamdeck", "problem": e }));
        if plugged {
            boards.extend(silent.clone());
        }
        for p in &pages {
            if boards.iter().any(|b| b["id"] == p.device) {
                continue;
            }
            // Two of the same kind get a number.
            let twins = boards.iter().filter(|b| b["name"].as_str().is_some_and(|n| n == p.device_name || n.starts_with(&format!("{} (", p.device_name)))).count();
            let name = if twins > 0 { format!("{} ({})", p.device_name, twins + 1) } else { p.device_name.clone() };
            boards.push(json!({ "id": p.device, "name": name, "kind": if p.fixed { "goxlr" } else { "streamdeck" } }));
        }
        boards.push(json!({ "id": OWN, "name": "Keyboard or MIDI", "kind": OWN, "midi": pads::midi_devices() }));
        let mut programs = software::installed();
        for p in programs.iter().filter(|p| p.is_soundboard()) {
            boards.push(json!({ "id": format!("{BOARD}{}", p.id), "name": p.name, "kind": "app", "direct": p.is_direct() }));
        }
        let (software, soundboard) = {
            let c = lock(&self.config);
            (c.software_file.clone(), c.soundboard_file.clone())
        };
        let name = soundboard.as_ref().map(|f| Program::chosen(f).name);
        boards.push(json!({ "id": format!("{BOARD}{}", software::OTHER), "name": name.as_deref().unwrap_or("Another soundboard"), "kind": "app", "direct": false, "missing": name.is_none() }));
        programs.extend(software.map(|f| Program::chosen(&f)));
        if !plugged {
            boards.extend(silent); // for people without one, it isn't the first choice
        }

        for b in &mut boards {
            b["plan"] = say(plan(&pages, b["id"].as_str().unwrap_or_default(), None));
        }
        let plans: Vec<Value> = pages.iter().map(|p| say(plan(&pages, &p.device, Some(&Spot { page: p.id.clone(), key: None })))).collect();
        let grows: Vec<Value> = (0..pages.len()).map(|i| say(new_page(&pages, i))).collect();
        json!({ "boards": boards, "pages": pages, "plans": plans, "grows": grows, "programs": programs, "connected": connected })
    }

    fn set_config(&self, patch: Value) -> Result<Value, String> {
        let mut config = lock(&self.config);
        let mut merged = json!(*config);
        for (k, v) in patch.as_object().into_iter().flatten() {
            merged[k] = v.clone();
        }
        let next: Config = args(merged)?;
        library::save(&self.settings.join("config.json"), &next)?;
        *config = next;
        Ok(json!(*config))
    }

    fn sound(&self, id: &str) -> Result<Sound, String> {
        lock(&self.sounds).iter().find(|s| s.id == id).cloned().ok_or("That sound isn't in Synesthesia any more.".into())
    }

    /// Changes the list and saves it in one go.
    fn with_sounds<T>(&self, change: impl FnOnce(&mut Vec<Sound>) -> T) -> Result<T, String> {
        let mut sounds = lock(&self.sounds);
        let result = change(&mut sounds);
        library::save(&self.settings.join("library.json"), &*sounds)?;
        Ok(result)
    }

    fn replace(&self, sound: &Sound) -> Result<(), String> {
        self.with_sounds(|all| {
            if let Some(s) = all.iter_mut().find(|s| s.id == sound.id) {
                *s = sound.clone();
            }
        })
    }

    fn output(&self) -> String {
        match lock(&self.config).output.clone() {
            o if o == "same" => usual_output().unwrap_or_default(),
            o => o,
        }
    }

    fn play<'a>(&self, s: &'a Sound) -> Play<'a> {
        Play { file: &s.file, title: key_title(&s.name), volume: s.volume.min(100), press: s.press.min(3), output: self.output(), picture: Picture::Keep }
    }

    /// The thumbnail in the shape of a key.
    fn key_picture(&self, s: &Sound) -> Result<Picture, String> {
        let (thumbnail, key) = (s.extra("jpg"), s.extra("png"));
        if !thumbnail.is_file() {
            let data = self.youtube.picture(&s.video).ok_or("The thumbnail can't be downloaded.")?;
            fs::write(&thumbnail, data).map_err(|e| format!("The thumbnail can't be saved: {e}"))?;
        }
        picture::for_key(&thumbnail, &key)?;
        Ok(Picture::Set(key))
    }

    // ---- shortcuts and pads ----

    fn use_triggers(&self, listening: bool) -> Vec<String> {
        let mut all: Vec<_> = lock(&self.sounds).iter().filter_map(|s| Some((s.id.clone(), s.trigger.clone()?))).collect();
        if self.lite() {
            all.clear();
        }
        all.extend(lock(&self.config).link_key.clone().map(|t| (LINK.to_owned(), t)));
        self.pads.get().map(|p| p.set(all, listening)).unwrap_or_default()
    }

    fn press(&self, id: &str) -> Result<(), String> {
        let s = self.sound(id)?;
        self.player.press(id, &s.file, s.volume.min(100), s.press.min(3), &self.output())
    }

    fn usable(&self, id: &str, t: &Trigger) -> Result<(), String> {
        t.check()?;
        if id != LINK && lock(&self.config).link_key.as_ref().is_some_and(|x| x.same(t)) {
            return Err("That is your hotkey for YouTube links. Choose another one.".into());
        }
        match lock(&self.sounds).iter().find(|s| s.id != id && s.trigger.as_ref().is_some_and(|x| x.same(t))) {
            Some(other) => Err(format!("“{}” already uses that. Choose another one.", other.name)),
            None => Ok(()),
        }
    }

    /// Gives a sound a shortcut or pad, or takes it away.
    fn assign(&self, id: &str, trigger: Option<Trigger>) -> Result<(), String> {
        if let Some(t) = &trigger {
            self.usable(id, t)?;
        }
        let set = |t: Option<Trigger>| {
            self.with_sounds(|all| all.iter_mut().find(|s| s.id == id).map(|s| std::mem::replace(&mut s.trigger, t)))
        };
        let old = set(trigger)?.flatten();
        if self.use_triggers(false).iter().any(|taken| taken == id) {
            set(old)?;
            self.use_triggers(false);
            return Err("Another program already uses that shortcut. Choose another one.".into());
        }
        Ok(())
    }

    // ---- adding ----

    fn add(&self, a: Add) -> Result<Value, String> {
        let link = youtube::parse_link(&a.link).ok_or("That isn't a link to a YouTube video.")?;
        let result = self.download(&a, &link);
        lock(&self.stopped).remove(&a.job);
        let (mut sound, trim) = result?;
        // The sound is safe by now. If the device can't take it, it can be put on a key later.
        let (mut problem, mut moved, mut warning) = (None, false, None);
        if !trim {
            match self.put(&sound.id, a.goal) {
                Ok(p) => (sound, moved, warning) = (p.sound, p.moved, p.warning),
                Err(e) => problem = Some(e),
            }
        }
        Ok(json!({ "sound": sound, "trim": trim, "problem": problem, "moved": moved, "warning": warning }))
    }

    fn download(&self, a: &Add, link: &youtube::Link) -> Result<(Sound, bool), String> {
        let tell = |step: &str, title: &str, part: f64| (self.emit)("progress", json!({ "job": a.job, "step": step, "title": title, "part": part }));
        let stopped = || lock(&self.stopped).contains(&a.job);
        tell("find", "", 0.0);
        let video = self.youtube.find(&link.id)?;
        if stopped() {
            return Err(youtube::CANCELLED.into());
        }
        if video.seconds > LONGEST {
            return Err("This video is longer than 3 hours. Choose a shorter one.".into());
        }
        let (folder, volume, press, thumbnail, normalize, format) = {
            let c = lock(&self.config);
            (c.folder.clone(), c.volume, c.press, c.thumbnail, c.normalize, c.format)
        };
        let extras = library::extras(&folder);
        fs::create_dir_all(&extras).map_err(|e| format!("The sounds folder can't be used: {e}"))?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let id = format!("{:x}", now.as_nanos());
        let original = extras.join(format!("{id}.m4a"));

        let work = || {
            let mut last = Instant::now();
            self.youtube.download(&video, &original, |part| {
                if last.elapsed().as_millis() > 80 {
                    last = Instant::now();
                    tell("download", &video.title, part);
                }
                !stopped()
            })?;
            tell("save", &video.title, 1.0);
            let measured = audio::measure(&original)?;
            let start = if link.start < measured.seconds - 0.1 { link.start } else { 0.0 };
            let trim = a.trim || measured.seconds - start > WHOLE;
            let name = library::short_name(&video.title);
            if let Some(picture) = self.youtube.picture(&link.id) {
                let _ = fs::write(extras.join(format!("{id}.jpg")), picture);
            }
            if stopped() {
                return Err(youtube::CANCELLED.into());
            }
            // A long video is only cut once the person has chosen a part.
            let end = if trim && measured.seconds > WHOLE { (start + 30.0).min(measured.seconds) } else { measured.seconds };
            // Names are taken one at a time, or two downloads could pick the same one.
            self.with_sounds(|all| {
                let file = library::free_file(&folder, &name, format);
                let gain = audio::make(&original, &file, start, end, Finish { normalize, ..Default::default() })?;
                let sound = Sound {
                    id: id.clone(),
                    video: link.id.clone(),
                    name,
                    video_title: video.title.clone(),
                    author: video.author.clone(),
                    seconds: measured.seconds,
                    start,
                    end,
                    volume,
                    press,
                    peaks: measured.peaks,
                    file,
                    created: now.as_secs(),
                    thumbnail,
                    normalize,
                    gain,
                    fry: false,
                    nuke: false,
                    low: false,
                    pops: false,
                    key: None,
                    given: None,
                    trigger: None,
                };
                all.insert(0, sound.clone());
                Ok((sound, trim))
            })?
        };
        let result = work();
        if result.is_err() {
            let _ = fs::remove_file(&original);
            let _ = fs::remove_file(original.with_extension("jpg"));
        }
        result
    }

    // ---- changing ----

    fn edit(&self, e: Edit) -> Result<Value, String> {
        let old = self.sound(&e.id)?;
        let mut s = old.clone();
        let name = e.name.trim();
        if !name.is_empty() {
            s.name = name.chars().take(60).collect();
        }
        s.start = e.start.clamp(0.0, s.seconds);
        s.end = e.end.clamp(0.0, s.seconds);
        if s.end - s.start < 0.05 {
            return Err("Choose a longer part.".into());
        }
        (s.volume, s.press) = (e.volume.min(100), e.press.min(3));
        (s.normalize, s.fry, s.nuke) = (e.finish.normalize, e.finish.fry, e.finish.nuke);
        (s.low, s.pops) = (e.finish.low, e.finish.pops);
        let converted = e.format != Format::of(&old.file);
        if converted {
            self.player.stop(&s.id);
            let _names = lock(&self.sounds); // nothing else picks a name meanwhile
            let name = old.file.file_stem().unwrap_or_default().to_string_lossy();
            s.file = library::free_file(old.file.parent().unwrap_or(&self.settings), &name, e.format);
            s.gain = audio::make(&s.extra("m4a"), &s.file, s.start, s.end, s.finish())?;
        } else if (s.start, s.end, s.finish()) != (old.start, old.end, old.finish()) || !s.file.is_file() {
            self.player.stop(&s.id);
            s.gain = audio::make(&s.extra("m4a"), &s.file, s.start, s.end, s.finish())?;
        }
        s.thumbnail = e.thumbnail;
        let lite = self.lite();
        // In Lite the files are what it is all about, so they get the new name too. A key would lose its file.
        if lite && s.name != old.name && s.key.is_none() {
            let _names = lock(&self.sounds); // nothing else picks a name meanwhile
            let file = library::free_file(s.file.parent().unwrap_or(&self.settings), &s.name, e.format);
            if fs::rename(&s.file, &file).is_ok() {
                s.file = file;
            }
        }
        self.replace(&s)?;
        let mut problem = None;
        if let Some(key) = s.key.clone().filter(|_| !lite) {
            match self.change_key(&key, &s, old.thumbnail) {
                Ok(now) => s.key = now,
                // The box says what the key looks like, so it can be tried again.
                Err(e) => {
                    (problem, s.thumbnail) = (Some(e), old.thumbnail);
                    // The key still plays the old file, so the sound stays that file, with the changes in it.
                    if converted && audio::make(&s.extra("m4a"), &old.file, s.start, s.end, s.finish()).is_ok() {
                        let _ = fs::remove_file(std::mem::replace(&mut s.file, old.file.clone()));
                    }
                }
            }
            self.replace(&s)?;
        }
        // A soundboard, or a key that Lite leaves alone, may still play the file in the old format.
        if converted && s.file != old.file && s.given.is_none() && !(lite && s.key.is_some()) {
            let _ = fs::remove_file(&old.file);
        }
        let differs = match (&old.trigger, &e.trigger) {
            (Some(a), Some(b)) => !a.same(b),
            (a, b) => a.is_some() || b.is_some(),
        };
        if differs {
            if let Err(e) = self.assign(&s.id, e.trigger) {
                problem = Some(e);
            }
        }
        Ok(json!({ "sound": self.sound(&s.id)?, "problem": problem }))
    }

    fn change_key(&self, key: &str, s: &Sound, had_thumbnail: bool) -> Result<Option<String>, String> {
        if goxlr::is_key(key) {
            return self.goxlr.change(key, &self.play(s));
        }
        let picture = match (had_thumbnail, s.thumbnail) {
            (false, true) => self.key_picture(s)?,
            (true, false) => Picture::Clear,
            _ => Picture::Keep,
        };
        self.deck.change(key, &Play { picture, ..self.play(s) })
    }

    fn remove_key(&self, key: &str) -> Result<(), String> {
        if goxlr::is_key(key) {
            self.goxlr.remove(key)
        } else {
            self.deck.remove(key)
        }
    }

    /// Remembers which keys changed. Returns the key that the sound `id` had before.
    fn follow(&self, put: &Put, id: Option<&str>) -> Result<Option<String>, String> {
        self.with_sounds(|all| {
            // The key that made room for an arrow may well be one of ours.
            if let Some((from, to)) = &put.moved {
                all.iter_mut().filter(|x| x.key.as_ref() == Some(from)).for_each(|x| x.key = Some(to.clone()));
            }
            let s = all.iter_mut().find(|x| id == Some(x.id.as_str()))?;
            s.key.replace(put.key.clone())
        })
    }

    fn put(&self, id: &str, goal: Goal) -> Result<Placed, String> {
        let s = self.sound(id)?;
        if self.lite() {
            return Ok(Placed { sound: s, moved: false, warning: None });
        }
        if goal.device == OWN {
            if goal.trigger.is_some() {
                self.assign(id, goal.trigger)?;
            }
            return Ok(Placed { sound: self.sound(id)?, moved: false, warning: None });
        }
        if let Some(program) = goal.device.strip_prefix(BOARD) {
            // It can be there and on a key as well.
            let program = self.program(program, true)?;
            program.give(&s.file)?;
            self.with_sounds(|all| all.iter_mut().filter(|x| x.id == id).for_each(|x| x.given = Some(program.name.clone())))?;
            return Ok(Placed { sound: self.sound(id)?, moved: false, warning: None });
        }
        let wish = goal.spot.or_else(|| lock(&self.config).page.clone());
        let mut no_picture = None;
        let put = if goal.device.starts_with("goxlr|") {
            self.goxlr.put(&goal.device, wish.as_ref(), &self.play(&s))?
        } else {
            let picture = match s.thumbnail.then(|| self.key_picture(&s)) {
                Some(Ok(p)) => p,
                Some(Err(e)) => {
                    no_picture = Some(e);
                    Picture::Keep
                }
                None => Picture::Keep,
            };
            self.deck.put(&goal.device, wish.as_ref(), goal.may_move, &Play { picture, ..self.play(&s) })?
        };
        if let Some(key) = self.follow(&put, Some(id))? {
            self.remove_key(&key)?; // one sound never has two keys
        }
        Ok(Placed { sound: self.sound(id)?, moved: put.moved.is_some(), warning: put.warning.or(no_picture) })
    }

    fn take_off(&self, id: &str) -> Result<Sound, String> {
        let mut s = self.sound(id)?;
        if let Some(key) = s.key.take() {
            self.remove_key(&key)?;
            self.replace(&s)?;
        }
        Ok(s)
    }

    /// The sound goes to the Recycle Bin and its key off the device.
    fn delete(&self, id: &str) -> Result<Value, String> {
        let s = self.take_off(id)?;
        self.player.stop(id);
        if s.file.is_file() {
            trash::delete(&s.file).map_err(|_| "The sound is in use. Stop it and try again.")?;
        }
        for kind in ["m4a", "jpg", "png"] {
            let _ = fs::remove_file(s.extra(kind));
        }
        self.with_sounds(|all| all.retain(|x| x.id != id))?;
        self.use_triggers(false);
        Ok(Value::Null)
    }
}
