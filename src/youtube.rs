//! Finds and downloads the sound of a YouTube video, without any other program.
//!
//! YouTube's own apps ask `youtubei/v1/player` where a video's streams are. The
//! website gets addresses that only its JavaScript can unlock, but some apps get
//! plain ones. We ask as one of those apps. YouTube changes this now and then, so
//! the list of apps can be replaced without a new version of Synesthesia: see
//! `clients` below.

use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};
use ureq::{
    http::Response,
    tls::{RootCerts, TlsConfig, TlsProvider},
    Agent, Body,
};

const CLIENTS: &str = include_str!("clients.json");
/// YouTube slows down requests for more than about 10 MB at a time.
const CHUNK: u64 = 4 << 20;

/// One of YouTube's apps, as `clients.json` describes it.
#[derive(Deserialize, Clone)]
struct Client {
    /// The number YouTube uses for this app in the `X-YouTube-Client-Name` header.
    number: u32,
    user_agent: String,
    context: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub id: String,
    /// From `?t=1m5s`: where the person who shared the link wants it to start.
    pub start: f64,
}

pub struct Video {
    pub title: String,
    pub author: String,
    pub seconds: f64,
    streams: Vec<Stream>,
}

struct Stream {
    url: String,
    user_agent: String,
    bytes: Option<u64>,
}

pub struct YouTube {
    agent: Agent,
    clients: Vec<Client>,
    visitor: Mutex<Option<(String, Instant)>>,
}

/// Understands every usual form of YouTube link, and nothing else.
pub fn parse_link(text: &str) -> Option<Link> {
    let text = text.trim();
    let rest = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")).unwrap_or(text);
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let host = ["www.", "m.", "music."].iter().find_map(|p| host.strip_prefix(p)).unwrap_or(&host).to_owned();
    let path = path.split('#').next()?;
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let param = |name: &str| query.split('&').find_map(|p| p.strip_prefix(name)?.strip_prefix('='));

    let id = match host.as_str() {
        "youtu.be" => path.split('/').next()?,
        "youtube.com" | "youtube-nocookie.com" => match path.trim_end_matches('/') {
            "watch" => param("v")?,
            p => {
                let (kind, id) = p.split_once('/')?;
                if !["shorts", "live", "embed", "v"].contains(&kind) {
                    return None;
                }
                id.split('/').next()?
            }
        },
        _ => return None,
    };
    let ok = id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let start = param("t").or_else(|| param("start")).and_then(parse_time).unwrap_or(0.0);
    ok.then(|| Link { id: id.to_owned(), start })
}

/// `90`, `90s` and `1h2m3s` are all used in links.
fn parse_time(t: &str) -> Option<f64> {
    if let Ok(n) = t.parse::<u32>() {
        return Some(n as f64);
    }
    let (mut total, mut digits) = (0u64, String::new());
    for c in t.chars() {
        let unit = match c {
            '0'..='9' if digits.len() < 6 => {
                digits.push(c);
                continue;
            }
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        total += digits.parse::<u64>().ok()? * unit;
        digits.clear();
    }
    digits.is_empty().then_some(total as f64)
}

impl YouTube {
    /// `custom` may hold a newer `clients.json`. A broken one is ignored.
    pub fn new(custom: &Path) -> Self {
        let clients = fs::read_to_string(custom)
            .ok()
            .and_then(|t| serde_json::from_str::<Vec<Client>>(&t).ok())
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| serde_json::from_str(CLIENTS).expect("clients.json is valid"));
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        let agent = Agent::config_builder()
            .tls_config(tls)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_recv_body(Some(Duration::from_secs(120)))
            .http_status_as_error(false)
            .build()
            .into();
        Self { agent, clients, visitor: Mutex::new(None) }
    }

    /// An anonymous visitor number. Without one, YouTube takes us for a bot.
    fn visitor(&self, id: &str) -> Result<String, String> {
        let mut known = self.visitor.lock().unwrap();
        if let Some((v, at)) = &*known {
            if at.elapsed() < Duration::from_secs(1800) {
                return Ok(v.clone());
            }
        }
        let url = format!("https://www.youtube.com/watch?v={id}&hl=en");
        let agent = self.clients[0].user_agent.as_str();
        // The cookie says that optional cookies are declined, so Europe gets no consent page.
        let mut r = self.agent.get(&url).header("User-Agent", agent).header("Cookie", "SOCS=CAI").call().map_err(offline)?;
        let page = r.body_mut().with_config().limit(16 << 20).read_to_string().map_err(offline)?;
        let v = page
            .split_once("\"visitorData\":\"")
            .and_then(|(_, r)| r.split_once('"'))
            .map(|(v, _)| v.replace("\\u003d", "=").replace("\\u0026", "&"))
            .filter(|v| !v.is_empty())
            .ok_or("YouTube didn't answer as expected. Try again in a moment.")?;
        *known = Some((v.clone(), Instant::now()));
        Ok(v)
    }

    /// Looks the video up. Asks as one app after another until one gets streams.
    pub fn find(&self, id: &str) -> Result<Video, String> {
        let visitor = self.visitor(id)?;
        let mut found: Option<Video> = None;
        let mut problem = None;
        for c in &self.clients {
            match self.ask(c, id, &visitor) {
                Ok(v) => match &mut found {
                    // More than one app's streams are kept: if one is refused, the next may work.
                    Some(f) => f.streams.extend(v.streams),
                    None => found = Some(v),
                },
                Err(e) => drop(problem.get_or_insert(e)),
            }
            if found.as_ref().is_some_and(|f| f.streams.len() >= 2) {
                break;
            }
        }
        found.ok_or_else(|| {
            *self.visitor.lock().unwrap() = None; // the next try starts afresh
            problem.unwrap_or_else(|| "This video has no sound that can be downloaded.".into())
        })
    }

    fn ask(&self, c: &Client, id: &str, visitor: &str) -> Result<Video, String> {
        let mut client = c.context.clone();
        client["userAgent"] = json!(c.user_agent);
        client["visitorData"] = json!(visitor);
        client["hl"] = json!("en");
        let body = json!({
            "context": { "client": client },
            "videoId": id,
            "contentCheckOk": true,
            "racyCheckOk": true,
            "playbackContext": { "contentPlaybackContext": { "html5Preference": "HTML5_PREF_WANTS" } },
        });
        let mut r = self
            .agent
            .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header("User-Agent", &c.user_agent)
            .header("Content-Type", "application/json")
            .header("Origin", "https://www.youtube.com")
            .header("X-YouTube-Client-Name", c.number.to_string())
            .header("X-YouTube-Client-Version", c.context["clientVersion"].as_str().unwrap_or_default())
            .header("X-Goog-Visitor-Id", visitor)
            .send(body.to_string())
            .map_err(offline)?;
        let text = r.body_mut().with_config().limit(16 << 20).read_to_string().map_err(offline)?;
        let answer: Value = serde_json::from_str(&text).map_err(|_| format!("YouTube answered with error {}.", r.status().as_u16()))?;
        read_answer(&answer, &c.user_agent)
    }

    fn get(&self, url: &str, user_agent: &str) -> Result<Response<Body>, String> {
        let r = self.agent.get(url).header("User-Agent", user_agent).call().map_err(offline)?;
        match r.status().as_u16() {
            200 | 206 => Ok(r),
            code => Err(format!("YouTube refused the download (error {code}). Try again in a moment.")),
        }
    }

    /// Saves the sound to `file`. `progress` gets 0 to 1, and stops it by returning false.
    pub fn download(&self, video: &Video, file: &Path, mut progress: impl FnMut(f64) -> bool) -> Result<(), String> {
        let mut problem = String::new();
        for s in &video.streams {
            match self.fetch(s, file, &mut progress) {
                Ok(()) => return Ok(()),
                Err(e) if e == CANCELLED => return Err(e),
                Err(e) => problem = e,
            }
        }
        *self.visitor.lock().unwrap() = None;
        Err(problem)
    }

    fn fetch(&self, s: &Stream, file: &Path, progress: &mut impl FnMut(f64) -> bool) -> Result<(), String> {
        let mut out = fs::File::create(file).map_err(|e| format!("The sound can't be saved: {e}"))?;
        let mut done = 0u64;
        let mut buf = vec![0; 64 << 10];
        loop {
            let end = s.bytes.map_or(done + CHUNK, |n| n.min(done + CHUNK));
            let part = self.part(s, done, end - 1, &mut buf, |more| progress(s.bytes.map_or(0.5, |n| (done + more) as f64 / n as f64)))?;
            out.write_all(&part).map_err(|e| format!("The sound can't be saved: {e}"))?;
            let got = part.len() as u64;
            done += got;
            match s.bytes {
                Some(n) if done >= n => return Ok(()),
                Some(_) if got == 0 => return Err("The download stopped halfway. Try again.".into()),
                None if got < CHUNK => return Ok(()),
                _ => {}
            }
        }
    }

    /// Gets one part of the file. A dropped connection gets two more chances.
    fn part(&self, s: &Stream, from: u64, to: u64, buf: &mut [u8], mut progress: impl FnMut(u64) -> bool) -> Result<Vec<u8>, String> {
        let url = format!("{}&range={from}-{to}", s.url);
        let mut tries = 0;
        loop {
            tries += 1;
            let mut part = Vec::new();
            let result = self.get(&url, &s.user_agent).and_then(|r| {
                let mut body = r.into_body().into_reader();
                loop {
                    let n = body.read(buf).map_err(|_| "The connection was lost during the download. Try again.".to_owned())?;
                    if n == 0 {
                        return Ok(());
                    }
                    part.extend_from_slice(&buf[..n]);
                    if part.len() as u64 > to - from + 1 {
                        return Err("YouTube sent something unexpected. Try again.".into());
                    }
                    if !progress(part.len() as u64) {
                        return Err(CANCELLED.into());
                    }
                }
            });
            match result {
                Ok(()) => return Ok(part),
                Err(e) if tries >= 3 || e == CANCELLED || e.contains("refused") => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(600 * tries)),
            }
        }
    }

    /// The video's picture as a JPEG. Nice to have, so there is no error if it's missing.
    pub fn picture(&self, id: &str) -> Option<Vec<u8>> {
        let url = format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg");
        let mut r = self.get(&url, "Mozilla/5.0").ok()?;
        let data = r.body_mut().with_config().limit(2 << 20).read_to_vec().ok()?;
        data.starts_with(&[0xff, 0xd8]).then_some(data)
    }
}

pub const CANCELLED: &str = "Cancelled";

fn offline(e: ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "YouTube took too long to answer. Try again.".into(),
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed | ureq::Error::Io(_) => "YouTube can't be reached. Check your internet connection.".into(),
        e => format!("YouTube can't be reached: {e}"),
    }
}

fn read_answer(a: &Value, user_agent: &str) -> Result<Video, String> {
    let status = &a["playabilityStatus"];
    let reason = status["reason"].as_str().unwrap_or_default();
    match status["status"].as_str() {
        Some("OK") => {}
        Some("LOGIN_REQUIRED") if reason.contains("bot") => return Err("YouTube is asking visitors to prove they aren't bots right now. Try again later.".into()),
        Some("LOGIN_REQUIRED" | "AGE_VERIFICATION_REQUIRED") if reason.contains("age") => return Err("This video has an age limit, so it can't be downloaded without an account.".into()),
        Some("LOGIN_REQUIRED") => return Err("This video is private.".into()),
        _ if reason.is_empty() => return Err("This video isn't available.".into()),
        _ => return Err(format!("YouTube says: {reason}")),
    }
    let d = &a["videoDetails"];
    if d["isLive"].as_bool() == Some(true) {
        return Err("This video is still live. Try again when it has ended.".into());
    }
    let all = |list: &str| a["streamingData"][list].as_array().cloned().unwrap_or_default();
    let number = |v: &Value| v.as_str().and_then(|s| s.parse::<u64>().ok());

    // Plain stereo AAC (140). Dubbed tracks and ones with evened out loudness come last.
    let mut sound: Vec<Value> = all("adaptiveFormats").into_iter().filter(|f| f["itag"] == 140 && f["url"].is_string()).collect();
    sound.sort_by_key(|f| (f["audioTrack"]["audioIsDefault"].as_bool() == Some(false), f["isDrc"].as_bool() == Some(true)));
    // Small video with sound (18), for the rare video that has nothing else.
    let with_picture = all("formats").into_iter().filter(|f| f["itag"] == 18 && f["url"].is_string());
    let streams: Vec<_> = sound
        .into_iter()
        .take(1)
        .chain(with_picture)
        .take(1)
        .map(|f| Stream { url: f["url"].as_str().unwrap().to_owned(), user_agent: user_agent.to_owned(), bytes: number(&f["contentLength"]) })
        .filter(|s| is_google(&s.url))
        .collect();
    if streams.is_empty() {
        return Err("This video has no sound that can be downloaded.".into());
    }
    Ok(Video {
        title: d["title"].as_str().unwrap_or("YouTube sound").to_owned(),
        author: d["author"].as_str().unwrap_or_default().to_owned(),
        seconds: number(&d["lengthSeconds"]).unwrap_or(0) as f64,
        streams,
    })
}

/// Streams only ever come from Google's own video servers.
fn is_google(url: &str) -> bool {
    url.strip_prefix("https://").and_then(|u| u.split('/').next()).is_some_and(|host| host.ends_with(".googlevideo.com"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> Option<String> {
        parse_link(s).map(|l| l.id)
    }

    #[test]
    fn every_kind_of_link() {
        for s in [
            "https://www.youtube.com/watch?v=jNQXAC9IVRw",
            "  youtube.com/watch?v=jNQXAC9IVRw&list=PL123&index=4 ",
            "http://m.youtube.com/watch?app=desktop&v=jNQXAC9IVRw",
            "https://music.youtube.com/watch?v=jNQXAC9IVRw&si=abc",
            "https://youtu.be/jNQXAC9IVRw?si=xyz",
            "https://WWW.YouTube.com/shorts/jNQXAC9IVRw?feature=share",
            "https://www.youtube.com/live/jNQXAC9IVRw",
            "https://www.youtube-nocookie.com/embed/jNQXAC9IVRw#x",
        ] {
            assert_eq!(id(s).as_deref(), Some("jNQXAC9IVRw"), "{s}");
        }
    }

    #[test]
    fn other_things_are_refused() {
        for s in [
            "", "hello", "jNQXAC9IVRw", "https://youtube.com/", "https://www.youtube.com/@someone", "https://www.youtube.com/playlist?list=PL1",
            "https://vimeo.com/123", "https://youtube.com.evil.com/watch?v=jNQXAC9IVRw", "https://www.youtube.com/watch?v=short",
            "https://www.youtube.com/watch?v=jNQXAC9IVR\"", "https://youtu.be/../../etc/pas",
        ] {
            assert_eq!(id(s), None, "{s}");
        }
    }

    #[test]
    fn start_times() {
        let t = |s: &str| parse_link(&format!("https://youtu.be/jNQXAC9IVRw?{s}")).unwrap().start;
        assert_eq!((t("t=90"), t("t=90s"), t("si=a&t=1h2m3s"), t("start=7"), t("t=oops"), t("")), (90.0, 90.0, 3723.0, 7.0, 0.0, 0.0));
    }

    #[test]
    fn answers() {
        let no = |status: &str, reason: &str| read_answer(&json!({"playabilityStatus": {"status": status, "reason": reason}}), "").err().unwrap();
        assert!(no("LOGIN_REQUIRED", "Sign in to confirm your age").contains("age limit"));
        assert!(no("LOGIN_REQUIRED", "Sign in to confirm you’re not a bot").contains("bots"));
        assert!(no("ERROR", "Video unavailable").contains("Video unavailable"));
        let a = json!({
            "playabilityStatus": {"status": "OK"},
            "videoDetails": {"title": "T", "author": "A", "lengthSeconds": "19"},
            "streamingData": {"adaptiveFormats": [
                {"itag": 140, "url": "https://a.googlevideo.com/drc", "isDrc": true, "contentLength": "5"},
                {"itag": 140, "url": "https://a.googlevideo.com/dub", "audioTrack": {"audioIsDefault": false}},
                {"itag": 140, "url": "https://a.googlevideo.com/good", "audioTrack": {"audioIsDefault": true}, "contentLength": "7"},
                {"itag": 251, "url": "https://a.googlevideo.com/opus"}]}
        });
        let v = read_answer(&a, "x").ok().unwrap();
        assert_eq!((v.seconds, v.streams[0].url.as_str(), v.streams[0].bytes), (19.0, "https://a.googlevideo.com/good", Some(7)));
        assert!(!is_google("https://googlevideo.com.evil.com/x") && !is_google("http://a.googlevideo.com/x"));
    }

    /// Talks to the real YouTube: `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn real_download() {
        let y = YouTube::new(Path::new(""));
        let v = y.find("jNQXAC9IVRw").unwrap();
        assert_eq!(v.title, "Me at the zoo");
        let f = std::env::temp_dir().join("synesthesia-test.m4a");
        y.download(&v, &f, |_| true).unwrap();
        let s = crate::audio::measure(&f).unwrap();
        let wav = f.with_extension("wav");
        let gain = crate::audio::even_out(&f, 2.0, 5.5).unwrap();
        let seconds = crate::audio::cut(&f, &wav, 2.0, 5.5, gain).unwrap();
        let again = crate::audio::gain_of_wav(&wav);
        let plain = fs::metadata(&wav).unwrap().len();
        for (fry, nuke, low, pops) in [(true, false, false, false), (false, true, false, false), (false, false, true, false), (false, false, false, true), (false, true, true, true)] {
            for normalize in [false, true] {
                crate::audio::make(&f, &wav, 2.0, 5.5, crate::audio::Finish { normalize, fry, nuke, low, pops, ..Default::default() }).unwrap();
                println!("fry {fry} nuke {nuke} low {low} pops {pops} normalize {normalize}: {:.2} to go", crate::audio::gain_of_wav(&wav));
                assert_eq!(fs::metadata(&wav).unwrap().len(), plain, "effects keep the length");
            }
        }
        // Pops that are put into a real recording are found, and hardly anything else is.
        let clean = crate::audio::samples(&f, 0.0, s.seconds);
        let (mut own, mut popped) = (clean.clone(), clean.clone());
        let at = std::time::Instant::now();
        let already = crate::effects::remove_pops(&mut own, 2, 44_100);
        println!("{already} pops in {:.1} s of the real thing, looked for in {:?}", s.seconds, at.elapsed());
        for n in 0..30 {
            (0..12).for_each(|j| popped[(n * 27_011 + 9_000 + j) * 2 + n % 2] += if j % 2 == 0 { 0.5 } else { -0.4 });
        }
        let wrong = |x: &[f32]| x.iter().zip(&clean).map(|(a, b)| (a - b).powi(2) as f64).sum::<f64>().sqrt();
        let before = wrong(&popped);
        println!("{} found with 30 more, {:.3} of the damage is left", crate::effects::remove_pops(&mut popped, 2, 44_100), wrong(&popped) / before);
        assert!(already < 10 && wrong(&popped) < before / 5.0);
        println!("without silence: {:?} of {:.2}", crate::audio::without_silence(&f, 0.0, s.seconds), s.seconds);
        let fine = crate::audio::waveform(&f).unwrap();
        assert!((fine.len() as f64 / s.seconds - 500.0).abs() < 5.0 && fine.iter().max() == s.peaks.iter().max());
        println!("made {gain:.2} times as loud");
        let size = fs::metadata(&wav).unwrap().len();
        fs::remove_file(&f).unwrap();
        fs::remove_file(&wav).unwrap();
        assert!((seconds - 3.5).abs() < 0.001, "{seconds}");
        assert_eq!((size - 44) % 4, 0);
        assert!((again - 1.0).abs() < 0.02, "evening it out twice changes nothing, but got {again}");
        assert!((s.seconds - 19.0).abs() < 1.0, "{}", s.seconds);
        assert!(s.peaks.iter().any(|p| *p > 20));
    }
}
