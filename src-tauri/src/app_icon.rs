//! The logo of the app a call is in, for the overlay's cards and Home. None are kept
//! in Notabo: an app's comes from the app on this Mac, Google Meet's (which
//! has no app) from Google the first time, then from the cache.

use base64::Engine;
use notabo_detect::{Browser, Source};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime};

use crate::google_sign_in as google;

const MEET_ICON: &str = "https://meet.google.com/favicon.ico";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// Far more than an icon needs.
const MAX_BYTES: usize = 200_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallApp {
    Zoom,
    GoogleMeet,
    Teams,
    Slack,
    Chrome,
    Arc,
    Edge,
    Brave,
    Safari,
    Firefox,
}

impl CallApp {
    /// `meet`: the browser is known to be in a Google Meet call.
    pub fn of(source: Source, meet: bool) -> Self {
        match source {
            Source::Zoom => Self::Zoom,
            Source::Browser(_) if meet => Self::GoogleMeet,
            Source::Browser(b) => match b {
                Browser::Chrome => Self::Chrome,
                Browser::Arc => Self::Arc,
                Browser::Edge => Self::Edge,
                Browser::Brave => Self::Brave,
                Browser::Safari => Self::Safari,
                Browser::Firefox => Self::Firefox,
            },
        }
    }

    /// The app a calendar event's link opens. Others keep Notabo's own logo.
    pub fn of_link(link: &str) -> Option<Self> {
        let url = reqwest::Url::parse(link).ok()?;
        let host = url.host_str()?;
        if host == "meet.google.com" {
            Some(Self::GoogleMeet)
        } else if host == "zoom.us" || host.ends_with(".zoom.us") {
            Some(Self::Zoom)
        } else {
            None
        }
    }

    fn bundle_id(self) -> Option<&'static str> {
        Some(match self {
            Self::GoogleMeet => return None,
            Self::Zoom => "us.zoom.xos",
            Self::Teams => "com.microsoft.teams2",
            Self::Slack => "com.tinyspeck.slackmacgap",
            Self::Chrome => "com.google.Chrome",
            Self::Arc => "company.thebrowser.Browser",
            Self::Edge => "com.microsoft.edgemac",
            Self::Brave => "com.brave.Browser",
            Self::Safari => "com.apple.Safari",
            Self::Firefox => "org.mozilla.firefox",
        })
    }
}

/// The logo as a `data:` address, or nothing if it can't be had.
#[tauri::command]
pub async fn app_icon<R: Runtime>(app: AppHandle<R>, of: CallApp) -> Option<String> {
    let png = match of.bundle_id() {
        Some(id) => crate::panel::installed_icon(&app, id)?,
        None => meet_icon(&app).await?,
    };
    let data = base64::engine::general_purpose::STANDARD.encode(png);
    Some(format!("data:image/png;base64,{data}"))
}

async fn meet_icon<R: Runtime>(app: &AppHandle<R>) -> Option<Vec<u8>> {
    let file = app.path().app_cache_dir().ok()?.join("google-meet.png");
    if let Ok(png) = std::fs::read(&file) {
        return Some(png);
    }
    let resp = google::http().ok()?.get(MEET_ICON).send().await.ok()?;
    let png = resp.error_for_status().ok()?.bytes().await.ok()?;
    if !png.starts_with(PNG) || png.len() > MAX_BYTES {
        return None;
    }
    // Without the cache it's only fetched again.
    let _ = file.parent().map(std::fs::create_dir_all);
    let _ = std::fs::write(&file, &png);
    Some(png.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_app_from_the_call_or_its_link() {
        let brave = Source::Browser(Browser::Brave);
        assert_eq!(CallApp::of(Source::Zoom, false), CallApp::Zoom);
        assert_eq!(CallApp::of(brave, true), CallApp::GoogleMeet);
        assert_eq!(CallApp::of(brave, false), CallApp::Brave);
        let link = CallApp::of_link;
        assert_eq!(link("https://acme.zoom.us/j/1"), Some(CallApp::Zoom));
        assert_eq!(
            link("https://meet.google.com/abc"),
            Some(CallApp::GoogleMeet)
        );
        assert_eq!(link("https://notzoom.us/j/1"), None);
        assert_eq!(link("https://acme.webex.com/x"), None);
    }
}
