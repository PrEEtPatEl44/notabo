//! Live check: posts a message in the Google Meet call open in a browser, but
//! only if you're alone in it. Open Meet's People panel first; that's where
//! the headcount is read from.
//! `cargo run -p porridge-ax --example meet_post -- "Brave Browser" "<message>" [open]`
//! `open` opens the chat first, to check that it's left open.
#[cfg(target_os = "macos")]
fn main() {
    use porridge_ax::{Node, Patience, find, macos::AxNode, meet};
    let mut args = std::env::args().skip(1);
    let browser = args.next().unwrap_or_else(|| "Google Chrome".into());
    let msg = args
        .next()
        .unwrap_or_else(|| "Porridge live check (test message).".into());
    if !porridge_ax::macos::trusted() {
        eprintln!("FAIL this terminal isn't allowed to use Accessibility");
        std::process::exit(1);
    }
    let pid = std::process::Command::new("pgrep")
        .args(["-x", &browser])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.lines().next().and_then(|l| l.trim().parse::<i32>().ok()));
    let Some(pid) = pid else {
        eprintln!("FAIL {browser} isn't running");
        std::process::exit(1);
    };
    let app = AxNode::app(pid, 2.0);
    match meet::participants(&app) {
        Some(1) => {}
        n => {
            eprintln!(
                "STOP only runs when you're alone in the call, with the People panel open \
                 (participants: {n:?})"
            );
            std::process::exit(2);
        }
    }
    if args.next().as_deref() == Some("open") {
        let page = meet::calls(&app).remove(0);
        let chat = find(&page, 6000, |n| n.label().trim() == "Chat with everyone");
        assert!(chat.is_some_and(|b| b.press()), "no chat button");
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    let t = std::time::Instant::now();
    match meet::post(&app, &msg, Patience::default()) {
        Ok(()) => println!("PASS posted in {:?}", t.elapsed()),
        Err(e) => {
            eprintln!("FAIL at {:?}: {e}", e.stage);
            std::process::exit(1);
        }
    }
}
#[cfg(not(target_os = "macos"))]
fn main() {}
