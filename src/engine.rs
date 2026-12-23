//! Plays one program louder than Windows allows. The program is turned down to
//! LOW, captured, amplified and played on the same output.
use crate::limiter::Limiter;
use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::*;

/// The program's own volume while boosted. Quiet enough that the original,
/// which plays about 50 ms ahead of the boosted copy, isn't heard.
pub const LOW: f32 = 0.01;

/// A session's volume and level meter. The audio objects may be used from any
/// of our threads, because all of them share one COM apartment.
#[derive(Clone)]
pub struct Watched(pub ISimpleAudioVolume, pub Option<IAudioMeterInformation>);
unsafe impl Send for Watched {}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum End {
    /// The program changed its own volume, so its choice wins.
    Overridden,
    /// It plays, but Windows hands us silence, as with protected audio.
    Silent,
    /// The program closed, or its output went away.
    Gone,
}

#[derive(Default)]
struct State {
    percent: AtomicU32,
    stop: AtomicBool,
    sessions: Mutex<Vec<Watched>>,
    end: Mutex<Option<End>>,
}

pub struct Engine {
    pub device: String,
    state: Arc<State>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    /// `on_end` runs if the engine stops by itself.
    pub fn start(pid: u32, device: String, percent: f64, on_end: impl FnOnce() + Send + 'static) -> Engine {
        let state = Arc::new(State::default());
        state.percent.store((percent as f32).to_bits(), Relaxed);
        let (s, d) = (state.clone(), device.clone());
        let thread = std::thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let end = run(pid, &d, &s).unwrap_or(Some(End::Gone));
            if let Some(end) = end {
                *s.end.lock().unwrap() = Some(end);
                on_end();
            }
        });
        Engine { device, state, thread: Some(thread) }
    }
    pub fn set_percent(&self, p: f64) {
        self.state.percent.store((p as f32).to_bits(), Relaxed);
    }
    pub fn watch(&self, sessions: Vec<Watched>) {
        *self.state.sessions.lock().unwrap() = sessions;
    }
    pub fn ended(&self) -> Option<End> {
        *self.state.end.lock().unwrap()
    }
}

impl Drop for Engine {
    /// Returns once nothing more will be played.
    fn drop(&mut self) {
        self.state.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
fn event() -> Result<Handle> {
    unsafe { CreateEventW(None, false, false, None) }.map(Handle)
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
fn capture(pid: u32, rate: u32, ready: &Handle) -> Result<(IAudioClient, IAudioCaptureClient)> {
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
            wFormatTag: 3, // 32-bit float
            nChannels: 2,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * 8,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let flags =
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM;
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 200_000, 0, &f, None)?;
        c.SetEventHandle(ready.0)?;
        let g = c.GetService()?;
        Ok((c, g))
    }
}

fn run(pid: u32, device: &str, st: &State) -> Result<Option<End>> {
    unsafe {
        let process = Handle(OpenProcess(PROCESS_SYNCHRONIZE, false, pid)?);
        let mut task = 0;
        let _ = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task);
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let out: IAudioClient = en.GetDevice(&HSTRING::from(device))?.Activate(CLSCTX_ALL, None)?;
        let f = out.GetMixFormat()?;
        let (rate, ch) = ((*f).nSamplesPerSec, (*f).nChannels as usize);
        // Our own stream stays out of the mixer.
        let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_NOPERSIST | AUDCLNT_SESSIONFLAGS_DISPLAY_HIDE;
        let made = out.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, f, None);
        CoTaskMemFree(Some(f as _));
        made?;
        let (eo, ei) = (event()?, event()?);
        out.SetEventHandle(eo.0)?;
        let render: IAudioRenderClient = out.GetService()?;
        let size = out.GetBufferSize()?;
        // The program was just turned down. Skip what it played before that, or
        // the first moment would be amplified from full volume.
        std::thread::sleep(Duration::from_millis(60));
        let (cap, grab) = capture(pid, rate, &ei)?;
        cap.Start()?;
        let most = rate as usize / 50 * 2; // 20 ms of stereo waiting at most
        let mut limiter = Limiter::new();
        let mut q: VecDeque<f32> = VecDeque::new();
        let mut gain = 0.0;
        let mut silent = 0;
        let mut playing = false;
        let mut result = None;
        loop {
            WaitForMultipleObjects(&[ei.0, eo.0], false, 100);
            let stopping = st.stop.load(Relaxed);
            let watched = st.sessions.lock().unwrap().clone();
            // Checked before amplifying. Captured sound is older than this
            // reading, so gain drops before a louder program can come through.
            if watched.iter().any(|w| w.0.GetMasterVolume().is_ok_and(|v| (v - LOW).abs() > LOW * 0.1)) {
                result = Some(End::Overridden);
            } else if WaitForSingleObject(process.0, 0) == WAIT_OBJECT_0 {
                result = Some(End::Gone);
            }
            let last = stopping || result.is_some();
            let want = f32::from_bits(st.percent.load(Relaxed)) / 100.0 / LOW;
            while grab.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut fl) = (std::ptr::null_mut(), 0, 0);
                grab.GetBuffer(&mut p, &mut n, &mut fl, None, None)?;
                let to = if last { 0.0 } else { want };
                // An overridden program may already be at full volume: cut at once.
                let from = if result == Some(End::Overridden) { 0.0 } else { gain };
                let zeros;
                let block = if fl & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    zeros = vec![0f32; n as usize * 2];
                    &zeros[..]
                } else {
                    std::slice::from_raw_parts(p as *const f32, n as usize * 2)
                };
                let heard = block.iter().any(|s| *s != 0.0);
                limiter.process(block, from, to, |l, r| q.extend([l, r]));
                gain = to;
                grab.ReleaseBuffer(n)?;
                let plays = watched.iter().any(|w| w.1.as_ref().is_some_and(|m| m.GetPeakValue().is_ok_and(|p| p > 1e-6)));
                silent = if heard || !plays { 0 } else { silent + 1 };
            }
            if silent > 200 {
                result = Some(End::Silent);
            }
            let queued = out.GetCurrentPadding()?;
            if q.len() > most {
                q.drain(..(q.len() - most) & !1);
            }
            let n = (q.len() as u32 / 2).min(size - queued);
            if n > 0 {
                let b = std::slice::from_raw_parts_mut(render.GetBuffer(n)? as *mut f32, n as usize * ch);
                for fr in b.chunks_mut(ch) {
                    let (l, r) = (q.pop_front().unwrap_or(0.0), q.pop_front().unwrap_or(0.0));
                    fr.fill(0.0);
                    if ch > 1 {
                        fr[0] = l;
                        fr[1] = r;
                    } else {
                        fr[0] = (l + r) / 2.0;
                    }
                }
                render.ReleaseBuffer(n, 0)?;
                if !playing {
                    out.Start()?;
                    playing = true;
                }
            }
            if last || result.is_some() {
                break;
            }
        }
        let _ = cap.Stop();
        if playing && result != Some(End::Overridden) {
            std::thread::sleep(Duration::from_millis(15)); // let the fade play out
        }
        let _ = out.Stop();
        Ok(result)
    }
}
