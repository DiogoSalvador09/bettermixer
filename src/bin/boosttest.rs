//! Boost feasibility test. Plays quiet 19 kHz bursts from a child process at a
//! low app volume, boosts them, and measures the result on the output device.
//!   boosttest             full measurement
//!   boosttest listen PID  peak level captured from a running app, nothing stored
use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::*;

const HZ: f32 = 19000.0;
const LOW: f32 = 0.1; // the app's own volume while boosted
const WANT: f32 = 2.0; // 200%
const TONE: f32 = 0.01;

fn com() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}
fn device() -> Result<IMMDevice> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        en.GetDefaultAudioEndpoint(eRender, eMultimedia)
    }
}
fn event() -> HANDLE {
    unsafe { CreateEventW(None, false, false, None) }.unwrap()
}

/// The app being boosted: a 6 ms burst every half second.
fn tone() -> Result<()> {
    com();
    unsafe {
        let c: IAudioClient = device()?.Activate(CLSCTX_ALL, None)?;
        let f = c.GetMixFormat()?;
        let (rate, ch) = ((*f).nSamplesPerSec as usize, (*f).nChannels as usize);
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, f, None)?;
        let v: ISimpleAudioVolume = c.GetService()?;
        v.SetMasterVolume(LOW, std::ptr::null())?;
        let size = c.GetBufferSize()?;
        let r: IAudioRenderClient = c.GetService()?;
        c.Start()?;
        let mut n = 0usize;
        loop {
            let free = size - c.GetCurrentPadding()?;
            if free > 0 {
                let out = std::slice::from_raw_parts_mut(r.GetBuffer(free)? as *mut f32, free as usize * ch);
                for fr in out.chunks_mut(ch) {
                    let (i, len) = (n % (rate / 2), rate * 6 / 1000);
                    let s = if i < len {
                        let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / len as f32).cos();
                        TONE * w * (std::f32::consts::TAU * HZ * i as f32 / rate as f32).sin()
                    } else {
                        0.0
                    };
                    fr.fill(0.0);
                    fr[..ch.min(2)].fill(s);
                    n += 1;
                }
                r.ReleaseBuffer(free, 0)?;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(Sender<()>);
impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// Captures one program and its children, and nothing else.
fn process_capture(pid: u32, rate: u32, ready: HANDLE) -> Result<(IAudioClient, IAudioCaptureClient)> {
    unsafe {
        let mut p = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            ..Default::default()
        };
        p.Anonymous.ProcessLoopbackParams = AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
            TargetProcessId: pid,
            ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
        };
        // Points at `p`, so it must not be freed as if COM had allocated it.
        let mut v = ManuallyDrop::new(PROPVARIANT::default());
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB { cbSize: size_of_val(&p) as u32, pBlobData: &mut p as *mut _ as *mut u8 };
        let (tx, rx) = channel();
        let done: IActivateAudioInterfaceCompletionHandler = Done(tx).into();
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*v), &done)?;
        rx.recv_timeout(Duration::from_secs(3)).map_err(|_| Error::from(E_FAIL))?;
        let (mut hr, mut unk) = (S_OK, None);
        op.GetActivateResult(&mut hr, &mut unk)?;
        hr.ok()?;
        let c: IAudioClient = unk.ok_or(Error::from(E_FAIL))?.cast()?;
        let f = WAVEFORMATEX {
            wFormatTag: 3, // float
            nChannels: 2,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * 8,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM;
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 200_000, 0, &f, None)?;
        c.SetEventHandle(ready)?;
        let g = c.GetService()?;
        Ok((c, g))
    }
}

/// Hands each captured block (interleaved, `ch` channels) to `f`.
unsafe fn drain(g: &IAudioCaptureClient, ch: usize, mut f: impl FnMut(&[f32])) -> Result<()> {
    unsafe {
        while g.GetNextPacketSize()? > 0 {
            let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
            g.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                f(&vec![0.0; n as usize * ch]);
            } else {
                f(std::slice::from_raw_parts(p as *const f32, n as usize * ch));
            }
            g.ReleaseBuffer(n)?;
        }
    }
    Ok(())
}

#[derive(Default)]
struct Stats {
    on: AtomicBool,
    stop: AtomicBool,
    gaps: AtomicU32,
    period: AtomicU32,
    block: AtomicU32,
}

fn boost(pid: u32, st: &Stats) -> Result<()> {
    com();
    unsafe {
        let mut task = 0;
        let _ = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task);
        let out: IAudioClient3 = device()?.Activate(CLSCTX_ALL, None)?;
        let f = out.GetMixFormat()?;
        let (rate, ch) = ((*f).nSamplesPerSec, (*f).nChannels as usize);
        let (mut def, mut unit, mut min, mut max) = (0, 0, 0, 0);
        out.GetSharedModeEnginePeriod(f, &mut def, &mut unit, &mut min, &mut max)?;
        out.InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, min, f, None)?;
        st.period.store(min, Relaxed);
        let (eo, ei) = (event(), event());
        out.SetEventHandle(eo)?;
        let r: IAudioRenderClient = out.GetService()?;
        let size = out.GetBufferSize()?;
        let (cap, g) = process_capture(pid, rate, ei)?;
        let mut q: VecDeque<f32> = VecDeque::new();
        cap.Start()?;
        let mut started = false;
        while !st.stop.load(Relaxed) {
            WaitForMultipleObjects(&[ei, eo], false, 200);
            drain(&g, 2, |b| {
                st.block.fetch_max(b.len() as u32 / 2, Relaxed);
                q.extend(b.iter().map(|s| (s * WANT / LOW).clamp(-0.98, 0.98)))
            })?;
            let queued = out.GetCurrentPadding()?;
            if started && queued == 0 && q.is_empty() {
                st.gaps.fetch_add(1, Relaxed);
            }
            let n = (q.len() as u32 / 2).min(size - queued);
            if n > 0 {
                let b = std::slice::from_raw_parts_mut(r.GetBuffer(n)? as *mut f32, n as usize * ch);
                for fr in b.chunks_mut(ch) {
                    let (l, rr) = (q.pop_front().unwrap(), q.pop_front().unwrap());
                    fr.fill(0.0);
                    fr[0] = l;
                    if ch > 1 {
                        fr[1] = rr;
                    }
                }
                r.ReleaseBuffer(n, 0)?;
                if !started {
                    out.Start()?;
                    started = true;
                    st.on.store(true, Relaxed);
                }
            }
        }
        cap.Stop()?;
        out.Stop()
    }
}

/// Loudness of the 19 kHz tone in every millisecond of what the device plays.
fn monitor(time: Duration) -> Result<Vec<f32>> {
    unsafe {
        let c: IAudioClient = device()?.Activate(CLSCTX_ALL, None)?;
        let f = c.GetMixFormat()?;
        let (rate, ch) = ((*f).nSamplesPerSec as usize, (*f).nChannels as usize);
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 5_000_000, 0, f, None)?;
        let g: IAudioCaptureClient = c.GetService()?;
        let mut s: Vec<f32> = vec![];
        c.Start()?;
        let end = Instant::now() + time;
        while Instant::now() < end {
            drain(&g, ch, |b| s.extend(b.chunks(ch).map(|x| x[0])))?;
            std::thread::sleep(Duration::from_millis(10));
        }
        let (hop, win) = (rate / 1000, rate * 3 / 1000);
        Ok((0..(s.len().saturating_sub(win)) / hop)
            .map(|i| {
                let (mut re, mut im) = (0.0, 0.0);
                for (k, x) in s[i * hop..i * hop + win].iter().enumerate() {
                    let w = 0.5 - 0.5 * (std::f32::consts::TAU * k as f32 / win as f32).cos();
                    let a = std::f32::consts::TAU * HZ * k as f32 / rate as f32;
                    re += x * w * a.cos();
                    im += x * w * a.sin();
                }
                (re * re + im * im).sqrt() * 4.0 / win as f32
            })
            .collect())
    }
}

/// Local peaks above `least`, at least 8 ms apart: (millisecond, level).
fn peaks(v: &[f32], least: f32) -> Vec<(usize, f32)> {
    (8..v.len().saturating_sub(8))
        .filter(|&i| v[i] > least && v[i - 8..i].iter().all(|x| *x < v[i]) && v[i + 1..=i + 8].iter().all(|x| *x <= v[i]))
        .map(|i| (i, v[i]))
        .collect()
}

fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(f32::NAN)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("tone") => return tone(),
        Some("listen") => {
            com();
            let e = event();
            let (c, g) = process_capture(args[2].parse().unwrap(), 48000, e)?;
            let mut peak = 0f32;
            unsafe { c.Start()? };
            let end = Instant::now() + Duration::from_secs(2);
            while Instant::now() < end {
                unsafe {
                    WaitForSingleObject(e, 100);
                    drain(&g, 2, |b| peak = b.iter().fold(peak, |p, s| p.max(s.abs())))?;
                }
            }
            println!("peak {:.1} dB", 20.0 * peak.max(1e-9).log10());
            return Ok(());
        }
        _ => {}
    }
    com();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap()).arg("tone").spawn().unwrap();
    std::thread::sleep(Duration::from_millis(600));
    let run = || -> Result<()> {
        let quiet = monitor(Duration::from_secs(3))?;
        let expect = TONE * LOW;
        let orig = median(peaks(&quiet, expect * 0.4).iter().map(|p| p.1).collect());
        println!("turned-down app alone: {:.1} dB (expected about {:.1})", 20.0 * orig.log10(), 20.0 * expect.log10());
        let st = Arc::new(Stats::default());
        let err = Arc::new(Mutex::new(None));
        let (s2, e2, pid) = (st.clone(), err.clone(), child.id());
        let t = std::thread::spawn(move || *e2.lock().unwrap() = boost(pid, &s2).err());
        std::thread::sleep(Duration::from_millis(800));
        if !st.on.load(Relaxed) {
            println!("boost did not start: {:?}", err.lock().unwrap());
            return Ok(());
        }
        let v = monitor(Duration::from_secs(20))?;
        st.stop.store(true, Relaxed);
        let _ = t.join();
        let all = peaks(&v, orig * 0.5);
        let loud: Vec<_> = all.iter().filter(|p| p.1 > orig * 5.0).copied().collect();
        let mut delays: Vec<f32> = loud
            .iter()
            .filter_map(|l| {
                all.iter().filter(|p| p.0 < l.0 && l.0 - p.0 < 200 && p.1 < orig * 2.0).map(|p| (l.0 - p.0) as f32).next()
            })
            .collect();
        delays.sort_by(f32::total_cmp);
        let gain = median(loud.iter().map(|p| p.1).collect()) / orig;
        println!("boosted bursts: {} of about 40, {:.2}x the turned-down level (wanted {:.2}x)", loud.len(), gain, WANT / LOW);
        println!("added delay: median {} ms, range {:?} to {:?} ms", median(delays.clone()), delays.first(), delays.last());
        println!("gaps {}, output period {} frames, capture block {} frames", st.gaps.load(Relaxed), st.period.load(Relaxed), st.block.load(Relaxed));
        println!("error: {:?}", err.lock().unwrap());
        Ok(())
    };
    let r = run();
    let _ = child.kill();
    r
}
