//! Synesthesia puts the sound of a YouTube link on a key of your Stream Deck, GoXLR, keyboard or MIDI pad.
//!
//! `app.rs` does the work, `ui/` is what you see, and this file joins the two.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod audio;
mod browser;
mod deck;
mod effects;
mod encode;
mod goxlr;
mod library;
mod pack;
mod pads;
mod picture;
mod player;
mod setup;
mod software;
mod update;
mod win;
mod youtube;

use app::{App, LINK_SWITCH};
use serde_json::{json, Value};
use std::{borrow::Cow, env, fs, path::PathBuf, sync::Arc};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::IconExtWindows,
    window::{Icon, Theme, WindowBuilder},
};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};
use wry::{
    http::{header, Method, Request, Response, StatusCode},
    NewWindowResponse, WebContext, WebViewBuilder,
};

/// For things that only matter on this PC: the browser part's cache and loader.
fn data_folder() -> PathBuf {
    let dir = env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(env::temp_dir).join("Synesthesia");
    let _ = fs::create_dir_all(&dir);
    dir
}

enum Ask {
    /// JavaScript to run in the window.
    Script(String),
    Show,
    Quit,
}

fn main() {
    let first = win::only_one();
    match env::args().nth(1).as_deref() {
        // A program that is running can't be replaced or deleted.
        Some("--install" | "--uninstall" | "--update") if !first && !win::end_first() => return win::complain("Close Synesthesia first, and try again."),
        Some("--install") => return setup::install().unwrap_or_else(|e| win::complain(&e)),
        Some("--update") => return setup::update(),
        Some("--uninstall") => return setup::uninstall(),
        Some("--background") if !first => return,
        Some(LINK_SWITCH) if !first => return win::ask_first("link"),
        _ if !first => return win::ask_first("show"),
        _ => {}
    }
    if let Err(e) = run(env::args().nth(1).as_deref() == Some("--background")) {
        win::complain(&format!("Synesthesia can't open its window.\n\n{e}"));
    }
}

fn run(hidden: bool) -> Result<(), Box<dyn std::error::Error>> {
    let events = EventLoopBuilder::<Ask>::with_user_event().build();
    let to_window = events.create_proxy();
    let emit = {
        let to_window = to_window.clone();
        move |name: &str, data: Value| {
            // Somebody pressed a key somewhere else to get this.
            if name == "link" {
                let _ = to_window.send_event(Ask::Show);
            }
            let _ = to_window.send_event(Ask::Script(format!("synesthesia.event({},{data})", json!(name))));
        }
    };
    let app = App::new(Box::new(emit));
    if env::args().nth(1).as_deref() == Some(LINK_SWITCH) {
        app.link_first();
    }
    let theirs = app.clone();
    win::on_ask("link", move || theirs.show_link());
    for (what, ask) in [("show", (|| Ask::Show) as fn() -> Ask), ("quit", || Ask::Quit)] {
        let to_window = events.create_proxy();
        win::on_ask(what, move || drop(to_window.send_event(ask())));
    }

    let window = WindowBuilder::new()
        .with_title("Synesthesia")
        .with_inner_size(LogicalSize::new(1080, 800))
        .with_min_inner_size(LogicalSize::new(720, 560))
        .with_theme(Some(Theme::Dark))
        .with_background_color((19, 20, 23, 255))
        .with_visible(!hidden)
        .with_window_icon(Icon::from_resource(1, None).ok())
        .build(&events)?;

    let mut context = WebContext::new(Some(data_folder().join("WebView")));
    let (files, state) = (app.clone(), app.clone());
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_background_color((19, 20, 23, 255))
        .with_custom_protocol("app".into(), move |_, request| serve(&files, &request))
        .with_url("app://localhost/")
        // The window shows Synesthesia's own pages and nothing else.
        .with_navigation_handler(|url| url.starts_with("http://app.localhost/") || url.starts_with("app://localhost"))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_devtools(cfg!(debug_assertions))
        .with_ipc_handler(move |message| {
            let Ok(mut m) = serde_json::from_str::<Value>(message.body()) else { return };
            let (app, to_window) = (app.clone(), to_window.clone());
            // Downloads take a while, so nothing runs on the window's own thread.
            std::thread::spawn(move || {
                let args = m["args"].take();
                let result = app.handle(m["cmd"].as_str().unwrap_or_default(), args);
                let (ok, data) = match result {
                    Ok(v) => (true, v),
                    Err(e) => (false, json!(e)),
                };
                let _ = to_window.send_event(Ask::Script(format!("synesthesia.answer({},{ok},{data})", m["id"])));
            });
        })
        .build(&window)?;

    if !hidden {
        state.opened();
    }
    let to_window = events.create_proxy();
    let mut in_tray = if hidden { tray(&to_window) } else { None };
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let _ = &context; // lives as long as the window does
        match event {
            Event::UserEvent(Ask::Script(js)) => drop(view.evaluate_script(&js)),
            Event::UserEvent(Ask::Show) => {
                if !window.is_visible() {
                    state.opened();
                }
                window.set_visible(true);
                window.set_minimized(false);
                window.set_focus();
                drop(in_tray.take());
            }
            Event::UserEvent(Ask::Quit) => *flow = ControlFlow::Exit,
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                // Shortcuts and pads only work while this runs. Without a way back it had better end.
                in_tray = if state.stays() { tray(&to_window) } else { None };
                if in_tray.is_none() {
                    *flow = ControlFlow::Exit;
                    return;
                }
                let _ = view.evaluate_script("stopSound()");
                window.set_visible(false);
            }
            _ => {}
        }
    })
}

/// The icon next to the clock, for as long as the window is closed.
fn tray(to_window: &EventLoopProxy<Ask>) -> Option<TrayIcon> {
    let menu = Menu::new();
    let (open, quit) = (MenuItem::new("Open Synesthesia", true, None), MenuItem::new("Quit", true, None));
    menu.append_items(&[&open, &quit]).ok()?;
    let (on_menu, on_icon, open) = (to_window.clone(), to_window.clone(), open.id().clone());
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| drop(on_menu.send_event(if e.id == open { Ask::Show } else { Ask::Quit })))));
    TrayIconEvent::set_event_handler(Some(move |e| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            let _ = on_icon.send_event(Ask::Show);
        }
    }));
    let icon = tray_icon::Icon::from_resource(1, None).ok()?;
    TrayIconBuilder::new().with_tooltip("Synesthesia").with_icon(icon).with_menu(Box::new(menu)).with_menu_on_left_click(false).build().ok()
}

/// Hands the window its page, and the pictures and sounds of the library.
fn serve(app: &App, request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let page = |kind: &str, body: &'static str| {
        Response::builder()
            .header(header::CONTENT_TYPE, kind)
            .header("Content-Security-Policy", "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self'; media-src 'self'; connect-src 'self'")
            .body(Cow::Borrowed(body.as_bytes()))
            .unwrap()
    };
    let missing = || Response::builder().status(StatusCode::NOT_FOUND).body(Cow::Borrowed(&[][..])).unwrap();
    // A file that was dropped on the window comes in pieces.
    if let (&Method::POST, Some(id)) = (request.method(), request.uri().path().strip_prefix("/upload/")) {
        let status = if app.take_in(id, request.body()).is_ok() { StatusCode::OK } else { StatusCode::INSUFFICIENT_STORAGE };
        return Response::builder().status(status).body(Cow::Borrowed(&[][..])).unwrap();
    }
    match request.uri().path() {
        "/" => page("text/html; charset=utf-8", include_str!("../ui/index.html")),
        "/app.css" => page("text/css; charset=utf-8", include_str!("../ui/app.css")),
        "/app.js" => page("text/javascript; charset=utf-8", include_str!("../ui/app.js")),
        "/boom.png" => Response::builder().header(header::CONTENT_TYPE, "image/png").body(Cow::Borrowed(&include_bytes!("../ui/boom.png")[..])).unwrap(),
        path => {
            let Some((id, kind)) = path.strip_prefix("/media/").and_then(|p| p.rsplit_once('.')) else { return missing() };
            let mime = match kind {
                "jpg" => "image/jpeg",
                "preview" => "audio/wav",
                "made" | "original" => "",
                "waveform" => "application/octet-stream",
                _ => return missing(),
            };
            // Only files of known sounds: the id is looked up, never used as a path.
            let Some(data) = app.media(id, kind) else { return missing() };
            let mime = if mime.is_empty() { audio::mime(&data) } else { mime };
            let range = request.headers().get(header::RANGE).and_then(|r| part(r.to_str().ok()?, data.len()));
            let reply = Response::builder().header(header::CONTENT_TYPE, mime).header(header::ACCEPT_RANGES, "bytes");
            match range {
                Some((a, b)) => reply
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header(header::CONTENT_RANGE, format!("bytes {a}-{b}/{}", data.len()))
                    .body(Cow::Owned(data[a..=b].to_vec()))
                    .unwrap(),
                None => reply.body(Cow::Owned(data)).unwrap(),
            }
        }
    }
}

/// Reads `bytes=100-` or `bytes=100-199`, so the player can skip around in a sound.
fn part(range: &str, size: usize) -> Option<(usize, usize)> {
    let (a, b) = range.strip_prefix("bytes=")?.split_once('-')?;
    let a: usize = a.parse().ok()?;
    let b = if b.is_empty() { size.checked_sub(1)? } else { b.parse::<usize>().ok()?.min(size.checked_sub(1)?) };
    (a <= b).then_some((a, b))
}

#[cfg(test)]
mod tests {
    use super::part;

    #[test]
    fn ranges() {
        assert_eq!(part("bytes=0-", 10), Some((0, 9)));
        assert_eq!(part("bytes=2-99", 10), Some((2, 9)));
        assert_eq!(part("bytes=10-", 10), None);
        assert_eq!(part("bytes=0-", 0), None);
        assert_eq!(part("items=1-2", 10), None);
    }
}
