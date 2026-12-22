//! Prints an app's Accessibility tree: role, title, description, value.
//! `cargo run -p porridge-ax --example ax_dump -- <pid> [max-depth] [window-title]`
//! With a window title, only windows containing it are printed (a browser's
//! other windows stay out of the output).
#[cfg(target_os = "macos")]
fn main() {
    use porridge_ax::{Node, macos::AxNode};
    let mut args = std::env::args().skip(1);
    let pid: i32 = args
        .next()
        .and_then(|a| a.parse().ok())
        .expect("usage: ax_dump <pid> [depth]");
    let depth: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(12);
    if !porridge_ax::macos::trusted() {
        eprintln!("this terminal isn't allowed to use Accessibility");
        std::process::exit(1);
    }
    fn walk(n: &AxNode, d: usize, max: usize) {
        let v = n.value();
        let v: String = v.chars().take(60).collect();
        println!(
            "{}{} t={:?} d={:?} v={:?}{}",
            "  ".repeat(d),
            n.role(),
            n.title(),
            n.description(),
            v,
            if n.enabled() { "" } else { " (disabled)" }
        );
        if d < max {
            for c in n.children() {
                walk(&c, d + 1, max);
            }
        }
    }
    let app = AxNode::app(pid, 2.0);
    let Some(title) = args.next() else {
        return walk(&app, 0, depth);
    };
    for w in app.children() {
        if w.role() == "AXWindow" && w.title().contains(&title) {
            walk(&w, 0, depth);
        }
    }
}
#[cfg(not(target_os = "macos"))]
fn main() {}
