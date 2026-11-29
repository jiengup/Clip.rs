#[cfg(target_os = "ios")]
fn main() {
    clip_history_app::run();
}

#[cfg(not(target_os = "ios"))]
fn main() {
    eprintln!("Clip.rs runs on iOS.");
}
