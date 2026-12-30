//! Finds the YouTube video that is open in a browser, by reading the address bar the
//! way a screen reader does. It needs no browser extension, only looks when it is
//! asked to, and only at browser windows with "YouTube" in their title.

use crate::youtube::{parse_link, Link};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use windows::{
    core::{Interface, Result, BOOL, BSTR},
    Win32::{
        Foundation::{HWND, LPARAM},
        System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED},
        UI::{
            Accessibility::{
                CUIAutomation8, IUIAutomation, IUIAutomation2, TreeScope_Children, UIA_ControlTypePropertyId, UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_ValueValuePropertyId,
            },
            WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowTextW, IsIconic, IsWindowVisible},
        },
    },
};

/// Chrome, Edge, Brave, Opera and Vivaldi all have the first kind of window, Firefox and its relatives the second.
const BROWSERS: [&str; 2] = ["Chrome_WidgetWin_1", "MozillaWindowClass"];
const PATIENCE: Duration = Duration::from_secs(4);

/// The link of the video in the tab that is showing. With several browser windows, the one in front counts.
pub fn youtube() -> std::result::Result<String, String> {
    let until = Instant::now() + PATIENCE;
    let mut windows = windows();
    windows.sort_by_key(|w| unsafe { IsIconic(*w) }.as_bool()); // what is minimized comes last
    let found = windows.into_iter().find_map(|w| address(w, until).ok().flatten());
    found.map(|l| tidy(&l)).ok_or("No YouTube video is open in your browser. It has to be in the tab that is showing.".into())
}

/// Without the playlist and everything else that may be in the address.
fn tidy(link: &Link) -> String {
    let start = if link.start > 0.0 { format!("&t={}s", link.start) } else { String::new() };
    format!("https://www.youtube.com/watch?v={}{start}", link.id)
}

/// Browser windows that may show a video, the one in front first.
fn windows() -> Vec<HWND> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        let read = |get: unsafe fn(HWND, &mut [u16]) -> i32| {
            let mut text = [0u16; 512];
            let long = get(window, &mut text).max(0) as usize;
            String::from_utf16_lossy(&text[..long])
        };
        if IsWindowVisible(window).as_bool() && BROWSERS.contains(&read(GetClassNameW).as_str()) && read(GetWindowTextW).contains("YouTube") {
            (*(found.0 as *mut Vec<HWND>)).push(window);
        }
        true.into()
    }
    let mut found = Vec::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut found as *mut Vec<HWND> as isize)) };
    found
}

/// Looks through the browser's own buttons and fields, and never into the page itself.
/// In full screen there is no address bar, and then the page says its address too.
fn address(window: HWND, until: Instant) -> Result<Option<Link>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        if let Ok(ui) = ui.cast::<IUIAutomation2>() {
            // A browser that hangs mustn't take this along.
            let _ = ui.SetConnectionTimeout(2000);
            let _ = ui.SetTransactionTimeout(2000);
        }
        let ask = ui.CreateCacheRequest()?;
        ask.AddProperty(UIA_ControlTypePropertyId)?;
        ask.AddProperty(UIA_ValueValuePropertyId)?;
        let all = ui.ControlViewCondition()?;
        let mut page = None;
        let mut waiting = VecDeque::from([ui.ElementFromHandle(window)?]);
        while let Some(element) = waiting.pop_front() {
            if Instant::now() > until {
                break;
            }
            // Something may close while this looks around.
            let Ok(inside) = element.FindAllBuildCache(TreeScope_Children, &all, &ask) else { continue };
            for i in 0..inside.Length()? {
                let one = inside.GetElement(i)?;
                let kind = one.CachedControlType().unwrap_or_default();
                let link = || one.GetCachedPropertyValue(UIA_ValueValuePropertyId).ok().and_then(|v| parse_link(&BSTR::try_from(&v).ok()?.to_string()));
                if kind == UIA_EditControlTypeId {
                    if let Some(link) = link() {
                        return Ok(Some(link));
                    }
                }
                if kind == UIA_DocumentControlTypeId {
                    page = page.or_else(link);
                } else {
                    waiting.push_back(one);
                }
            }
        }
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_tidied() {
        let t = |s: &str| parse_link(s).map(|l| tidy(&l));
        assert_eq!(t("youtube.com/watch?v=jNQXAC9IVRw&list=PL1&index=2").as_deref(), Some("https://www.youtube.com/watch?v=jNQXAC9IVRw"));
        assert_eq!(t("https://www.youtube.com/shorts/jNQXAC9IVRw").as_deref(), Some("https://www.youtube.com/watch?v=jNQXAC9IVRw"));
        assert_eq!(t("www.youtube.com/watch?v=jNQXAC9IVRw&t=1m5s").as_deref(), Some("https://www.youtube.com/watch?v=jNQXAC9IVRw&t=65s"));
        assert_eq!(t("youtube.com/feed/subscriptions"), None);
    }

    /// Reads the browser that is open now: `cargo test -- --ignored --nocapture real_browser`
    #[test]
    #[ignore]
    fn real_browser() {
        for window in windows() {
            let started = Instant::now();
            let found = address(window, started + PATIENCE);
            println!("window {:?}: {:?} in {:?}", window.0, found.map(|l| l.map(|l| l.id)), started.elapsed());
        }
        println!("in front: {:?}", youtube());
    }
}
