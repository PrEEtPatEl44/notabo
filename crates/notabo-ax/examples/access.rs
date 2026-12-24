//! Says which of the apps with these bundle IDs this terminal (and Notabo, when
//! started from it) may read and use. Never asks for access.
//! `cargo run -p notabo-ax --example access -- com.brave.Browser us.zoom.xos`
#[cfg(target_os = "macos")]
fn main() {
    use notabo_ax::macos;
    println!("app by app on this Mac: {}", macos::per_app());
    for id in std::env::args().skip(1) {
        println!("{id}: {}", macos::trusted_for(&id));
    }
}
#[cfg(not(target_os = "macos"))]
fn main() {}
