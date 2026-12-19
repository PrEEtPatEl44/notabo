//! Is there a Google Meet call open in this browser? Asked through
//! AppleScript (needs the user's Automation permission, once per browser).
//! Only a yes/no comes back: tab URLs never leave the script, and nothing
//! about the user's tabs is logged. A browser that isn't running is never
//! launched (`tell application` would launch it).

use crate::Browser;

/// The AppleScript for a browser, or `None` if it can't be scripted (Firefox).
pub fn script(browser: Browser) -> Option<String> {
    if browser == Browser::Firefox {
        return None;
    }
    let name = browser.name();
    // A call URL is meet.google.com/abc-defg-hij; the landing page and other
    // Meet pages don't have that shape.
    Some(format!(
        r#"if application "{name}" is running then
tell application "{name}"
repeat with w in windows
repeat with t in tabs of w
set u to (URL of t) as text
set i to offset of "meet.google.com/" in u
if i > 0 and (count of u) ≥ (i + 27) then
set c to text (i + 16) thru -1 of u
if character 4 of c is "-" and character 9 of c is "-" then return "yes"
end if
end repeat
end repeat
end tell
end if
return "no""#
    ))
}

/// `Some(true)` if a Meet call is open, `Some(false)` if not (or the browser
/// isn't running), `None` if it couldn't be checked (Firefox, or Automation
/// permission refused).
pub fn has_meet_call(browser: Browser) -> Option<bool> {
    let script = script(browser)?;
    let out = std::process::Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(script)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    match String::from_utf8_lossy(&out.stdout).trim() {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_never_launch_a_browser_and_return_only_yes_or_no() {
        let s = script(Browser::Chrome).unwrap();
        assert!(s.starts_with(
            "if application \"Google Chrome\" is running then\ntell application \"Google Chrome\""
        ));
        assert!(s.contains("return \"yes\"") && s.ends_with("return \"no\""));
        assert!(!s.contains("log"), "never logs tabs");
        assert!(
            script(Browser::Safari)
                .unwrap()
                .contains("application \"Safari\" is running")
        );
        assert!(script(Browser::Firefox).is_none());
    }

    /// The URL test inside the script, run on sample URLs.
    #[cfg(target_os = "macos")]
    #[test]
    fn only_call_urls_count() {
        let full = script(Browser::Chrome).unwrap();
        let start = full.find("set i to").unwrap();
        let end = full.find("end if\nend repeat").unwrap() + "end if".len();
        let check = &full[start..end];
        let run = |url: &str| {
            let s = format!("set u to \"{url}\"\n{check}\nreturn \"no\"");
            let out = std::process::Command::new("/usr/bin/osascript")
                .arg("-e")
                .arg(s)
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        assert_eq!(run("https://meet.google.com/abc-defg-hij"), "yes");
        assert_eq!(
            run("https://meet.google.com/abc-defg-hij?authuser=1"),
            "yes"
        );
        assert_eq!(run("https://meet.google.com/landing?authuser=0"), "no");
        assert_eq!(run("https://meet.google.com/"), "no");
        assert_eq!(run("https://example.com/"), "no");
    }

    /// Runs the real script against a browser that isn't installed: it must
    /// answer "no" without trying to launch anything.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_browser_that_isnt_running_is_a_no() {
        let s = script(Browser::Chrome)
            .unwrap()
            .replace("Google Chrome", "Porridge No Such Browser");
        let out = std::process::Command::new("/usr/bin/osascript")
            .arg("-e")
            .arg(s)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "no",
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
