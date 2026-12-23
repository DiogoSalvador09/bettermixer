//! Checks boosting end to end with a faint 19 kHz tone nobody hears. Uses its own
//! settings folder. Close BetterMixer first, then run: boosttest
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

const LABEL: &str = "testtone (Mute app)";

fn wait(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}
fn near(name: &str) -> PathBuf {
    std::env::current_exe().unwrap().with_file_name(name)
}
fn home() -> PathBuf {
    std::env::temp_dir().join("bettermixer-test")
}
fn app() -> Child {
    let c = Command::new(near("bettermixer.exe")).env("LOCALAPPDATA", home()).env("BETTERMIXER_TEST", "1").spawn().unwrap();
    wait(500);
    c
}
fn tone(args: &[&str]) -> Child {
    let c = Command::new(near("testtone.exe")).args(args).stdout(Stdio::piped()).spawn().unwrap();
    wait(500);
    c
}
/// Ends a tone and returns every volume it saw.
fn seen(mut c: Child) -> Vec<String> {
    let _ = c.kill();
    BufReader::new(c.stdout.take().unwrap()).lines().map_while(Result::ok).collect()
}
fn ask(line: &str) -> String {
    let mut f = File::options().read(true).write(true).open(r"\\.\pipe\bettermixer").expect("BetterMixer isn't running");
    f.write_all(format!("{line}\t{LABEL}\n").as_bytes()).unwrap();
    let mut s = String::new();
    BufReader::new(f).read_line(&mut s).unwrap();
    s.trim().replace('\t', " ")
}

/// Level of the tone in each millisecond of what the output plays.
fn listen(ms: u64) -> Vec<f32> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
        let c: IAudioClient =
            en.GetDefaultAudioEndpoint(eRender, eMultimedia).unwrap().Activate(CLSCTX_ALL, None).unwrap();
        let f = c.GetMixFormat().unwrap();
        let (rate, ch) = ((*f).nSamplesPerSec as usize, (*f).nChannels as usize);
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 5_000_000, 0, f, None).unwrap();
        let g: IAudioCaptureClient = c.GetService().unwrap();
        let mut s: Vec<f32> = vec![];
        c.Start().unwrap();
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            while g.GetNextPacketSize().unwrap() > 0 {
                let (mut p, mut n, mut fl) = (std::ptr::null_mut(), 0, 0);
                g.GetBuffer(&mut p, &mut n, &mut fl, None, None).unwrap();
                if fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    s.resize(s.len() + n as usize, 0.0);
                } else {
                    s.extend(std::slice::from_raw_parts(p as *const f32, n as usize * ch).chunks(ch).map(|x| x[0]));
                }
                g.ReleaseBuffer(n).unwrap();
            }
            wait(10);
        }
        let (hop, win) = (rate / 1000, rate * 3 / 1000);
        (0..s.len().saturating_sub(win) / hop)
            .map(|i| {
                let (mut re, mut im) = (0.0, 0.0);
                for (k, x) in s[i * hop..i * hop + win].iter().enumerate() {
                    let w = 0.5 - 0.5 * (std::f32::consts::TAU * k as f32 / win as f32).cos();
                    let a = std::f32::consts::TAU * 19000.0 * k as f32 / rate as f32;
                    re += x * w * a.cos();
                    im += x * w * a.sin();
                }
                (re * re + im * im).sqrt() * 4.0 / win as f32
            })
            .collect()
    }
}
fn median(v: &[f32]) -> f32 {
    let mut v = v.to_vec();
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(f32::NAN)
}

struct Report(u32);
impl Report {
    fn check(&mut self, ok: bool, what: String) {
        println!("{} {what}", if ok { "ok  " } else { "FAIL" });
        self.0 += !ok as u32;
    }
}

/// Added delay in ms, from the faint original to the boosted copy.
fn delays(full: f32) -> Vec<f32> {
    let mut delays = vec![];
    let v = listen(2600);
    let orig = full * 0.01;
    let mut i = 200;
    while i + 5 < v.len() {
        if v[i] > full * 1.2 {
            let p = (i..i + 5).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap();
            let from = p - 90;
            let first = (from..p - 14).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap();
            // The loudest spot must be a peak, not the edge of where we look.
            let peak = first > from && first < p - 15;
            // Other sound on the PC can drown out the faint original.
            let quiet = median(&v[p - 180..p - 100]) < orig * 0.3;
            if peak && quiet && v[first] > orig * 0.4 && v[first] < orig * 3.0 {
                delays.push((p - first) as f32);
            }
            i = p + 100;
        }
        i += 1;
    }
    delays
}

/// Whether bursts, which leave the app every 500 ms, still arrive on time when
/// BetterMixer starts and sets a volume of 100% or below.
fn check_untouched(r: &mut Report) {
    let t = tone(&["30", "bursts"]);
    let later = std::thread::spawn(|| {
        wait(2500);
        let c = app();
        for p in [80, 60, 100] {
            ask(&format!("SET\t{p}"));
            wait(1000);
        }
        c
    });
    let v = listen(6500);
    let top = v.iter().copied().fold(0.0, f32::max);
    let mut at: Vec<usize> = vec![];
    let mut i = 0;
    while i + 8 < v.len() {
        if v[i] > top * 0.3 {
            at.push((i..i + 8).max_by(|a, b| v[*a].total_cmp(&v[*b])).unwrap());
            i += 100;
        }
        i += 1;
    }
    let first = at[0];
    let off = at.iter().enumerate().map(|(k, a)| (*a as i64 - first as i64 - 500 * k as i64).abs()).max().unwrap();
    r.check(at.len() > 10 && off <= 1, format!("100% and below: {} bursts, moved by at most {off} ms", at.len()));
    let _ = later.join().unwrap().kill();
    seen(t);
}

fn main() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let _ = std::fs::remove_dir_all(home());
    let mut r = Report(0);
    let marks = home().join("BetterMixer").join("boosted.json");
    let marked = || std::fs::read_to_string(&marks).is_ok_and(|s| s.contains("testtone"));

    check_untouched(&mut r);

    // How loud 100% is, then each boosted level against it.
    let mut main = app();
    let t = tone(&["60", "steady"]);
    ask("SET\t100");
    wait(200);
    let full = median(&listen(700));
    for p in [150.0, 200.0, 300.0] {
        let reply = ask(&format!("SET\t{p}"));
        wait(500);
        let v = listen(if p == 200.0 { 12000 } else { 700 });
        let m = median(&v);
        r.check((m / full - p / 100.0).abs() < p / 100.0 * 0.08, format!("{p}% plays {:.2}x as loud ({reply})", m / full));
        if p == 200.0 {
            let v = &v[50..];
            let bad = v.iter().filter(|x| **x < m * 0.7 || **x > m * 1.4).count();
            r.check(bad == 0, format!("steady for 12 s, broken for {bad} ms"));
        }
    }
    r.check(marked(), "the way back is on disk while boosting".into());
    ask("SET\t50");
    wait(300);
    let m = median(&listen(500)) / full;
    r.check((m - 0.5).abs() < 0.05 && !marked(), format!("back to 50% plays {m:.2}x, mark removed"));

    // Killed while boosting: the guard must give the volume back.
    ask("SET\t80");
    ask("SET\t200");
    wait(400);
    main.kill().unwrap();
    let _ = main.wait();
    let start = Instant::now();
    wait(1000);
    let m = median(&listen(400)) / full;
    r.check((m - 0.8).abs() < 0.08, format!("killed while boosting: back at {m:.2}x (was 0.80x) within {} ms", start.elapsed().as_millis()));
    // Started again: the chosen boost returns.
    let mut main = app();
    wait(500);
    let m = median(&listen(400)) / full;
    r.check((m - 2.0).abs() < 0.2, format!("started again: boost is back at {m:.2}x"));
    println!("     volumes the app saw: {}", seen(t).join(" "));

    // The app closes and opens again.
    wait(500);
    let t = tone(&["30", "steady"]);
    wait(600);
    let m = median(&listen(400)) / full;
    r.check((m - 2.0).abs() < 0.2, format!("app reopened: boosted again at {m:.2}x"));
    seen(t);

    // The app turns itself up to full while boosted: must never blast.
    wait(300);
    let t = tone(&["30", "steady", "2.5"]);
    wait(600);
    let v = listen(3500);
    let top = v.iter().copied().fold(0.0, f32::max) / full;
    let end = median(&v[v.len() - 300..]) / full;
    r.check(top < 3.2, format!("app turns itself up: loudest moment {top:.2}x, boost would allow 200x"));
    r.check((end - 1.0).abs() < 0.1, format!("and its own choice wins: {end:.2}x ({})", ask("GET")));
    seen(t);

    // Added delay, from the faint original to the boosted copy.
    let mut delays = vec![];
    for _ in 0..6 {
        let t = tone(&["30", "bursts"]);
        ask("SET\t200");
        wait(500);
        // The delay is fixed for as long as a boost runs, so take the middle one.
        let d = self::delays(full);
        if d.len() > 1 {
            delays.push(median(&d));
        }
        ask("SET\t100");
        seen(t);
    }
    let most = delays.iter().copied().fold(0.0, f32::max);
    if delays.len() < 3 {
        r.check(false, format!("added delay: too much other sound to measure ({} of 6 boosts)", delays.len()));
    } else {
        r.check(most <= 60.0, format!("added delay in ms, one per boost: {delays:?}"));
    }

    let _ = main.kill();
    let _ = std::fs::remove_dir_all(home());
    println!("{}", if r.0 == 0 { "boost: all passed" } else { "boost: FAILED" });
    std::process::exit(r.0 as i32);
}
