//! Test helper: an app in the mixer that prints its own volume when it changes.
//! Usage: testtone [seconds] [silent|bursts|steady] [loud-after-seconds]
//! The tones are 19 kHz and faint, so people don't hear them.
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

fn main() -> windows::core::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let secs: f32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(30.0);
    let kind = args.get(2).cloned().unwrap_or_default();
    let mut loud_after: Option<f32> = args.get(3).and_then(|s| s.parse().ok());
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let client: IAudioClient = en.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
        let format = client.GetMixFormat()?;
        let (rate, ch) = ((*format).nSamplesPerSec as usize, (*format).nChannels as usize);
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, format, None)?;
        let size = client.GetBufferSize()?;
        let render: IAudioRenderClient = client.GetService()?;
        let volume: ISimpleAudioVolume = client.GetService()?;
        let (mut last, mut n) = (-1.0, 0usize);
        client.Start()?;
        let start = std::time::Instant::now();
        while start.elapsed().as_secs_f32() < secs {
            if loud_after.is_some_and(|t| start.elapsed().as_secs_f32() > t) {
                volume.SetMasterVolume(1.0, std::ptr::null())?;
                loud_after = None;
            }
            let now = volume.GetMasterVolume()?;
            if now != last {
                println!("{:.4}%", now * 100.0);
                last = now;
            }
            let free = size - client.GetCurrentPadding()?;
            if free > 0 {
                let out = std::slice::from_raw_parts_mut(render.GetBuffer(free)? as *mut f32, free as usize * ch);
                for frame in out.chunks_mut(ch) {
                    let (i, len) = (n % (rate / 2), rate * 6 / 1000);
                    let wave = 0.01 * (std::f32::consts::TAU * 19000.0 * (n % rate) as f32 / rate as f32).sin();
                    let s = match kind.as_str() {
                        "steady" => wave,
                        "bursts" if i < len => wave * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / len as f32).cos()),
                        _ => 0.0,
                    };
                    frame.fill(0.0);
                    frame[..ch.min(2)].fill(s);
                    n += 1;
                }
                render.ReleaseBuffer(free, 0)?;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    Ok(())
}
