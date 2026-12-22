//! Mic users from CoreAudio's process objects (macOS 14+).

use std::path::Path;

use cidre::core_audio as ca;

use crate::MicUser;

pub fn mic_users() -> Result<Vec<MicUser>, String> {
    let processes =
        ca::System::processes().map_err(|e| format!("CoreAudio process list: {e:?}"))?;
    let mut users = Vec::new();
    for p in processes {
        if !p.is_running_input().unwrap_or(false) {
            continue;
        }
        let Ok(pid) = p.pid() else { continue };
        let bundle_id = p
            .bundle_id()
            .ok()
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());
        users.push(MicUser {
            pid,
            bundle_id,
            app_bundle: exe_path(pid).as_deref().and_then(outermost_app),
        });
    }
    Ok(users)
}

fn exe_path(pid: i32) -> Option<String> {
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: buf is valid for its length; proc_pidpath writes at most that many bytes.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

/// `…/Google Chrome.app/Contents/Frameworks/…/Google Chrome Helper.app/…` →
/// `Google Chrome.app`.
fn outermost_app(path: &str) -> Option<String> {
    Path::new(path)
        .ancestors()
        .filter_map(|p| p.file_name()?.to_str())
        .filter(|name| name.ends_with(".app"))
        .last()
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    #[test]
    fn outermost_app_skips_helpers() {
        assert_eq!(
            super::outermost_app(
                "/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Helpers/Google Chrome Helper.app/Contents/MacOS/Google Chrome Helper"
            )
            .as_deref(),
            Some("Google Chrome.app")
        );
        assert_eq!(super::outermost_app("/usr/libexec/coreaudiod"), None);
    }
}
