//! Prints what changes in the Meet call's page, to learn how it shows who's
//! talking. Reads only the call's page, never other tabs.
//! `cargo run -p porridge-ax --example meet_watch -- <browser pid> [seconds]`
#[cfg(target_os = "macos")]
fn main() {
    use porridge_ax::{
        Node,
        macos::{AxNode, WholePages},
        meet,
    };
    use std::collections::BTreeMap;
    use std::time::{Duration, Instant};
    let mut args = std::env::args().skip(1);
    let pid: i32 = args
        .next()
        .and_then(|a| a.parse().ok())
        .expect("usage: meet_watch <pid> [seconds]");
    let secs: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(60);
    fn walk(n: &AxNode, path: String, out: &mut BTreeMap<String, String>) {
        let v: String = n.value().chars().take(60).collect();
        out.insert(
            path.clone(),
            format!(
                "{} {:?} v={v:?} {}",
                n.role(),
                n.label(),
                n.classes().join(".")
            ),
        );
        for (i, c) in n.children().iter().enumerate() {
            walk(c, format!("{path}/{i:02}"), out);
        }
    }
    let browser = AxNode::app(pid, 2.0);
    let _whole = WholePages::of(&browser);
    let start = Instant::now();
    let markers = meet::Markers::default();
    let mut me = None;
    let mut before = BTreeMap::new();
    while start.elapsed() < Duration::from_secs(secs) {
        let t = start.elapsed().as_millis();
        let mut now = BTreeMap::new();
        if let Some(page) = meet::calls(&browser).first() {
            walk(page, String::new(), &mut now);
        }
        for (k, v) in &before {
            if now.get(k) != Some(v) {
                println!("{t:>7} - {k} {v}");
            }
        }
        for (k, v) in &now {
            if before.get(k) != Some(v) {
                println!("{t:>7} + {k} {v}");
            }
        }
        println!(
            "{t:>7} = {} nodes in {} ms",
            now.len(),
            start.elapsed().as_millis() - t
        );
        let t = start.elapsed().as_millis();
        let tiles = meet::others(&browser, &markers, &mut me);
        let ms = start.elapsed().as_millis() - t;
        let who: Option<Vec<_>> = tiles.map(|t| {
            t.iter()
                .map(|t| (t.name.clone(), t.talking(&markers)))
                .collect()
        });
        println!("{t:>7} talking: {who:?} ({ms} ms)");
        before = now;
        std::thread::sleep(Duration::from_millis(200));
    }
}
#[cfg(not(target_os = "macos"))]
fn main() {}
