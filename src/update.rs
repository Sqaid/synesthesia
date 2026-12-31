//! Looks for a newer Synesthesia among the releases of the project on GitHub, and
//! downloads it. The address is `repository` in Cargo.toml. Nothing about the
//! person or their PC is sent along.

use serde::Serialize;
use serde_json::Value;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};
use ureq::{
    http::Response,
    tls::{RootCerts, TlsConfig, TlsProvider},
    Agent, Body,
};
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};

/// What the program is called among the files of a release.
const FILE: &str = "Synesthesia.exe";
/// Far more than it will ever be. Stops a download that never ends.
const LARGEST: u64 = 100 << 20;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    /// What is new in it, as Markdown.
    pub notes: String,
    #[serde(skip)]
    file: String,
    #[serde(skip)]
    bytes: u64,
    /// SHA-256, as GitHub worked it out when the file was uploaded.
    #[serde(skip)]
    hash: String,
}

/// Where releases are.
pub struct Source {
    /// Answers with the newest release.
    latest: String,
    /// Everything that is opened or downloaded has to start with this.
    home: String,
}

/// The page for a new bug report, which already says which version it is about.
pub fn report(repository: &str, edition: &str) -> String {
    let text = format!("What went wrong:\n\n\nWhat you did just before:\n\n\nSynesthesia {} ({edition})", env!("CARGO_PKG_VERSION"));
    format!("{repository}/issues/new?body={}", text.replace('\n', "%0A").replace(' ', "%20"))
}

impl Source {
    /// Nothing if this copy was built without an address.
    pub fn new() -> Option<Self> {
        // For trying it out with a server on this PC. The real program doesn't have this.
        #[cfg(debug_assertions)]
        if let Ok(home) = std::env::var("SYNESTHESIA_RELEASES") {
            return Some(Self { latest: format!("{home}latest"), home });
        }
        Self::of(env!("CARGO_PKG_REPOSITORY"))
    }

    fn of(repository: &str) -> Option<Self> {
        let name = repository.trim_end_matches('/').trim_end_matches(".git").strip_prefix("https://github.com/")?;
        let fine = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
        name.split_once('/').filter(|(owner, project)| fine(owner) && fine(project))?;
        Some(Self { latest: format!("https://api.github.com/repos/{name}/releases/latest"), home: format!("https://github.com/{name}/releases/") })
    }

    /// The newest release, if it is newer than this program.
    pub fn check(&self) -> Result<Option<Update>, String> {
        let mut r = get(&self.latest)?;
        match r.status().as_u16() {
            200 => {}
            404 => return Ok(None), // nothing has been released yet
            403 | 429 => return Err("GitHub is busy. Try again in an hour.".into()),
            n => return Err(format!("GitHub can't say which version is the newest (error {n}). Try again later.")),
        }
        let answer = r.body_mut().read_to_string().map_err(|e| offline(&e))?;
        self.read(&serde_json::from_str(&answer).map_err(|_| "GitHub gave an answer Synesthesia doesn't understand.")?, env!("CARGO_PKG_VERSION"))
    }

    fn read(&self, release: &Value, current: &str) -> Result<Option<Update>, String> {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let version = text(&release["tag_name"]).trim_start_matches(['v', 'V']).to_owned();
        let there = number(&version).ok_or("The newest release has no version number.")?;
        if Some(there) <= number(current) {
            return Ok(None);
        }
        let broken = |what: &str| format!("Synesthesia {version} is out, but {what}. Try again later.");
        let asset = release["assets"].as_array().into_iter().flatten().find(|a| a["name"] == FILE).ok_or_else(|| broken("its program file isn't there yet"))?;
        let hash = text(&asset["digest"]).strip_prefix("sha256:").filter(|h| h.len() == 64).ok_or_else(|| broken("its file can't be checked"))?.to_ascii_lowercase();
        let file = text(&asset["browser_download_url"]);
        if !file.starts_with(&self.home) {
            return Err(broken("it is somewhere unexpected"));
        }
        Ok(Some(Update { file, notes: notes(release["body"].as_str().unwrap_or_default()), hash, bytes: asset["size"].as_u64().unwrap_or(0), version }))
    }
}

/// The part of a release's text that is about what changed. How to download it comes after that,
/// and that is of no use to somebody who has the program.
fn notes(text: &str) -> String {
    let lines: Vec<&str> = text.lines().take_while(|l| !l.trim_start_matches('#').trim().eq_ignore_ascii_case("get it")).take(300).collect();
    lines.join("\n").trim().chars().take(20_000).collect()
}

/// `2.10.1` as numbers, because as text it would come before `2.9`.
fn number(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|p| p.parse().ok());
    let n = [parts.next()??, parts.next().unwrap_or(Some(0))?, parts.next().unwrap_or(Some(0))?];
    parts.next().is_none().then_some(n)
}

/// Downloads the new program into `folder`. It only gets there if it is exactly the released file.
pub fn download(update: &Update, folder: &Path, mut progress: impl FnMut(f64)) -> Result<PathBuf, String> {
    let r = get(&update.file)?;
    if r.status().as_u16() != 200 {
        return Err("The new version can't be downloaded. Try again later.".into());
    }
    let mut body = r.into_body().into_reader();
    let (mut data, mut buf) = (Vec::new(), vec![0; 64 << 10]);
    loop {
        let n = body.read(&mut buf).map_err(|_| "The connection was lost during the download. Try again.")?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        if data.len() as u64 > LARGEST {
            return Err("The new version is far too large, so it wasn't used.".into());
        }
        progress((data.len() as f64 / update.bytes.max(1) as f64).min(1.0));
    }
    if sha256(&data) != update.hash {
        return Err("The download is damaged, so it wasn't used. Try again.".into());
    }
    let failed = |e: std::io::Error| format!("The new version can't be saved: {e}");
    fs::create_dir_all(folder).map_err(failed)?;
    let file = folder.join(FILE);
    fs::write(&file, data).map_err(failed)?;
    Ok(file)
}

fn sha256(data: &[u8]) -> String {
    let mut hash = [0; 32];
    // An error leaves zeros, which match nothing.
    let _ = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) };
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

fn get(url: &str) -> Result<Response<Body>, String> {
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    let agent: Agent = Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(300)))
        .http_status_as_error(false)
        .build()
        .into();
    // GitHub wants every program to say its name.
    agent.get(url).header("User-Agent", "Synesthesia").call().map_err(|e| offline(&e))
}

fn offline(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "GitHub took too long to answer. Try again.".into(),
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed | ureq::Error::Io(_) => "GitHub can't be reached. Check your internet connection.".into(),
        e => format!("GitHub can't be reached: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_has_the_version() {
        let page = report("https://github.com/a/b", "Lite");
        assert!(page.starts_with("https://github.com/a/b/issues/new?body=What%20went%20wrong:%0A"), "{page}");
        assert!(page.ends_with(&format!("Synesthesia%20{}%20(Lite)", env!("CARGO_PKG_VERSION"))) && !page.contains([' ', '\n']));
    }
    use serde_json::json;
    use std::{io::Write, net::TcpListener};

    fn source() -> Source {
        Source::of("https://github.com/someone/synesthesia/").unwrap()
    }

    fn release(version: &str) -> Value {
        let home = "https://github.com/someone/synesthesia/releases/";
        json!({ "tag_name": version, "body": "### New\r\n\r\n- **Packs.** For friends.\r\n\r\n### Get it\r\n\r\nDownload it below.", "assets": [
            { "name": "source.zip" },
            { "name": FILE, "size": 3, "digest": format!("sha256:{}", sha256(b"abc")), "browser_download_url": format!("{home}download/{version}/{FILE}") },
        ] })
    }

    #[test]
    fn addresses() {
        assert_eq!(source().latest, "https://api.github.com/repos/someone/synesthesia/releases/latest");
        assert!(Source::of("https://github.com/a/b.git").unwrap().home.ends_with("/a/b/releases/"));
        for bad in ["", "https://github.com/", "https://github.com/a", "https://example.com/a/b", "http://github.com/a/b", "https://github.com/a/b/c"] {
            assert!(Source::of(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn only_newer_versions() {
        let newer = |there: &str, here: &str| source().read(&release(there), here).unwrap().is_some();
        assert!(newer("v2.10.0", "2.9.3") && newer("3", "2.9.3") && newer("2.1.1", "2.1.0"));
        assert!(!newer("v2.1.0", "2.1.0") && !newer("2.0.9", "2.1.0"));
        assert!(source().read(&release("nightly"), "2.1.0").is_err());
    }

    #[test]
    fn patch_notes() {
        let new = |r: &Value| source().read(r, "2.1.0").unwrap().unwrap().notes;
        let mut r = release("3.0.0");
        assert_eq!(new(&r), "### New\n\n- **Packs.** For friends.");
        r["body"] = Value::Null;
        assert_eq!(new(&r), "");
    }

    #[test]
    fn a_strange_release_is_refused() {
        let with = |key: &str, value: Value| {
            let mut r = release("9.0.0");
            r["assets"][1][key] = value;
            source().read(&r, "2.1.0").unwrap_err()
        };
        assert!(with("name", json!("other.exe")).contains("isn't there"));
        assert!(with("digest", Value::Null).contains("checked"));
        assert!(with("browser_download_url", json!("https://example.com/Synesthesia.exe")).contains("unexpected"));
    }

    /// Answers one request after another, like GitHub would.
    fn server(answers: Vec<(u16, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let home = format!("http://{}/", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for (status, body) in answers {
                let (mut s, _) = listener.accept().unwrap();
                let _ = s.read(&mut [0; 4096]);
                let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(&body);
            }
        });
        home
    }

    #[test]
    fn checks_and_downloads() {
        let mut r = release("99.0.0");
        let home = server(vec![(404, vec![]), (403, vec![]), (200, b"abc".to_vec()), (200, b"abd".to_vec()), (500, vec![])]);
        let source = Source { latest: format!("{home}latest"), home: home.clone() };
        assert_eq!(source.check(), Ok(None), "no release yet");
        assert!(source.check().unwrap_err().contains("busy"));

        r["assets"][1]["browser_download_url"] = json!(format!("{home}file"));
        let update = source.read(&r, "2.1.0").unwrap().unwrap();
        let folder = std::env::temp_dir().join(format!("synesthesia-update-{}", std::process::id()));
        let mut part = 0.0;
        let file = download(&update, &folder, |p| part = p).unwrap();
        assert_eq!((fs::read(&file).unwrap(), part), (b"abc".to_vec(), 1.0));
        fs::remove_dir_all(&folder).unwrap();
        assert!(download(&update, &folder, |_| {}).unwrap_err().contains("damaged"));
        assert!(download(&update, &folder, |_| {}).is_err());
        assert!(!folder.exists(), "nothing is left of a download that isn't right");
    }

    #[test]
    fn hashes() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
