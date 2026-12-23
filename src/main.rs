//! Background app: sets volumes, remembers them, and keeps the mixer add-on loaded.
#![windows_subsystem = "windows"]

mod engine;
mod levels;
mod limiter;
mod matching;
mod panel;
mod server;
mod sessions;
mod setup;
mod volume;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let [_, flag, pid] = &args[..]
        && flag == "--guard"
    {
        return pid.parse().map(volume::guard).unwrap_or_default();
    }
    // Claiming the pipe first also makes this the only running copy.
    let Some(pipe) = server::Pipe::claim() else { return setup::offer_to_stop() };
    if !setup::check() {
        return;
    }
    std::thread::spawn(setup::welcome);
    let (wake, woken) = std::sync::mpsc::channel();
    let shared = server::Shared::new(wake.clone());
    let watcher = shared.clone();
    std::thread::spawn(move || sessions::watch(watcher, wake, woken));
    std::thread::spawn(panel::keep_loaded);
    pipe.serve(shared);
}
