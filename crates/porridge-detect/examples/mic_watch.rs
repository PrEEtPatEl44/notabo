//! Live check without a call: opens the default mic for a few seconds and
//! prints what the detector sees (PIDs and app bundles only).
//!
//!     cargo run -p porridge-detect --example mic_watch
//!
//! `-- --list` only lists what's using the mic now (run it during a browser
//! call to see what CoreAudio reports for that browser).
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// `--wait zoom|browser [--gone]`: waits up to 120 s until that kind of call
/// is (or, with `--gone`, is no longer) using the mic. Exit 0 if it happened.
fn wait(kind: &str, gone: bool) -> ! {
    let matches = |s: &porridge_detect::Source| match kind {
        "zoom" => *s == porridge_detect::Source::Zoom,
        _ => matches!(s, porridge_detect::Source::Browser(_)),
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while std::time::Instant::now() < deadline {
        let users = porridge_detect::mic_users().unwrap_or_default();
        let on = users
            .iter()
            .filter_map(porridge_detect::classify)
            .any(|s| matches(&s));
        if on != gone {
            for u in users
                .iter()
                .filter(|u| porridge_detect::classify(u).is_some_and(|s| matches(&s)))
            {
                println!("  seen: bundle {:?} app {:?}", u.bundle_id, u.app_bundle);
            }
            std::process::exit(0);
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    std::process::exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--wait") {
        let kind = args.get(i + 1).map(String::as_str).unwrap_or("zoom");
        wait(kind, args.iter().any(|a| a == "--gone"));
    }
    if std::env::args().any(|a| a == "--list") {
        let users = porridge_detect::mic_users().expect("mic users");
        for u in &users {
            println!(
                "pid {} bundle {:?} app {:?} -> {:?}",
                u.pid,
                u.bundle_id,
                u.app_bundle,
                porridge_detect::classify(u)
            );
        }
        if users.is_empty() {
            println!("nothing is using the mic");
        }
        return;
    }
    let me = std::process::id() as i32;
    println!("this process: pid {me}");
    println!("before: {:?}", porridge_detect::mic_users());
    let device = cpal::default_host()
        .default_input_device()
        .expect("no input device");
    let config = device.default_input_config().expect("input config");
    let stream = device
        .build_input_stream(
            config.into(),
            |_: &[f32], _: &_| {},
            |e| eprintln!("{e}"),
            None,
        )
        .expect("open mic");
    stream.play().expect("start mic");
    std::thread::sleep(std::time::Duration::from_secs(3));
    let users = porridge_detect::mic_users().expect("mic users");
    for u in &users {
        println!(
            "using mic: pid {} bundle {:?} app {:?}{}",
            u.pid,
            u.bundle_id,
            u.app_bundle,
            if u.pid == me { "  <- this process" } else { "" }
        );
    }
    assert!(
        users.iter().any(|u| u.pid == me),
        "the detector should see this process"
    );
    println!(
        "meeting sources (ignoring this process): {:?}",
        porridge_detect::sources(&users, me)
    );
    drop(stream);
    std::thread::sleep(std::time::Duration::from_millis(500));
    println!(
        "after: {:?}",
        porridge_detect::mic_users().map(|u| u.iter().any(|x| x.pid == me))
    );
}
