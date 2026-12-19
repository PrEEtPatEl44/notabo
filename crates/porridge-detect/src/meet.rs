//! Is there a Google Meet call open in this browser? Asked through
//! AppleScript (needs the user's Automation permission, once per browser).
//! Only a yes/no comes back: tab URLs never leave the script, and nothing
//! about the user's tabs is logged.

use crate::Browser;

/// The AppleScript for a browser, or `None` if it can't be scripted (Firefox).
pub fn script(browser: Browser) -> Option<String> {
    // A call URL looks like https://meet.google.com/abc-defg-hij; the landing
    // page and other Meet pages are shorter.
    let check = "if (u contains \"meet.google.com/\") and ((count of u) ≥ 36) then return \"yes\"";
    let body = match browser {
        Browser::Safari => format!(
            "repeat with w in windows\nrepeat with t in tabs of w\nset u to URL of t as text\n{check}\nend repeat\nend repeat"
        ),
        Browser::Firefox => return None,
        _ => format!(
            "repeat with w in windows\nrepeat with t in tabs of w\nset u to URL of t as text\n{check}\nend repeat\nend repeat"
        ),
    };
    Some(format!(
        "tell application \"{}\"\n{body}\nend tell\nreturn \"no\"",
        browser.name()
    ))
}

/// `Some(true)` if a Meet call is open, `Some(false)` if not, `None` if it
/// couldn't be checked (not scriptable, or Automation permission denied).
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
    fn scripts_return_only_yes_or_no() {
        let s = script(Browser::Chrome).unwrap();
        assert!(s.starts_with("tell application \"Google Chrome\""));
        assert!(s.contains("return \"yes\"") && s.ends_with("return \"no\""));
        assert!(!s.contains("log"), "never logs tabs");
        assert!(script(Browser::Firefox).is_none());
    }
}
