//! Live check: posts a message in the current Zoom meeting's chat, but only
//! if you're alone in the meeting.
//! `cargo run -p porridge-ax --example zoom_post -- "<message>"`
#[cfg(target_os = "macos")]
fn main() {
    use porridge_ax::{Patience, macos::AxNode, zoom};
    let msg = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "Porridge live check (test message).".into());
    if !porridge_ax::macos::trusted() {
        eprintln!("FAIL this terminal isn't allowed to use Accessibility");
        std::process::exit(1);
    }
    let pid = std::process::Command::new("pgrep")
        .args(["-x", "zoom.us"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.lines().next().and_then(|l| l.trim().parse::<i32>().ok()));
    let Some(pid) = pid else {
        eprintln!("FAIL Zoom isn't running");
        std::process::exit(1);
    };
    let app = AxNode::app(pid, 2.0);
    match zoom::participants(&app) {
        Some(1) => {}
        n => {
            eprintln!("STOP only runs when you're alone in the meeting (participants: {n:?})");
            std::process::exit(2);
        }
    }
    let t = std::time::Instant::now();
    match zoom::post(&app, &msg, Patience::default()) {
        Ok(()) => println!("PASS posted in {:?}", t.elapsed()),
        Err(e) => {
            eprintln!("FAIL at {:?}: {e}", e.stage);
            std::process::exit(1);
        }
    }
}
#[cfg(not(target_os = "macos"))]
fn main() {}
