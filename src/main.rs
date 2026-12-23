//! Background app: sets volumes, remembers them, and keeps the mixer add-on loaded.
#![windows_subsystem = "windows"]

mod levels;
mod matching;
mod panel;
mod server;
mod sessions;

fn main() {
    let shared = server::Shared::new();
    // Claiming the pipe first also makes this the only running copy.
    let Some(pipe) = server::Pipe::claim() else { return };
    let watcher = shared.clone();
    std::thread::spawn(move || sessions::watch(watcher));
    std::thread::spawn(panel::keep_loaded);
    pipe.serve(shared);
}
