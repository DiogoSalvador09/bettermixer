//! Makes sound with any number of channels louder without letting it clip.

const PART: usize = 48; // 1 ms at 48 kHz
const CEILING: f32 = 0.97;
/// How much of full gain comes back per millisecond after a loud moment.
const RECOVER: f32 = 0.01;

/// Looks 1 ms ahead, so gain is already down when a peak arrives.
pub struct Limiter {
    ch: usize,
    held: Vec<f32>,
    held_need: f32,
    gain: f32,
    waiting: Vec<f32>,
}

impl Limiter {
    pub fn new(ch: usize) -> Limiter {
        Limiter { ch, held: vec![0.0; PART * ch], held_need: 1.0, gain: 1.0, waiting: vec![] }
    }

    /// Amplifies `input`, moving from gain `from` to `to` across it.
    pub fn process(&mut self, input: &[f32], from: f32, to: f32, mut out: impl FnMut(f32)) {
        let part = PART * self.ch;
        let frames = (input.len() / self.ch).max(1) as f32;
        for (i, f) in input.chunks_exact(self.ch).enumerate() {
            let g = from + (to - from) * (i as f32 + 1.0) / frames;
            self.waiting.extend(f.iter().map(|s| s * g));
        }
        let mut done = 0;
        while self.waiting.len() - done >= part {
            let next = &self.waiting[done..done + part];
            let peak = next.iter().fold(0f32, |p, s| p.max(s.abs()));
            let need = if peak > CEILING { CEILING / peak } else { 1.0 };
            // Low enough for the part going out now and the one after it.
            let end = self.held_need.min(need).min(self.gain + RECOVER);
            for (i, f) in self.held.chunks_exact(self.ch).enumerate() {
                let g = self.gain + (end - self.gain) * i as f32 / PART as f32;
                f.iter().for_each(|s| out(s * g));
            }
            self.gain = end;
            self.held_need = need;
            self.held.copy_from_slice(next);
            done += part;
        }
        self.waiting.drain(..done);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(input: &[f32], gain: f32) -> Vec<f32> {
        let (mut l, mut out) = (Limiter::new(2), vec![]);
        for b in input.chunks(960) {
            l.process(b, gain, gain, |s| out.push(s));
        }
        out
    }
    #[test]
    fn never_clips() {
        // Sudden full-scale bursts after near silence, at the highest gain used.
        let input: Vec<f32> = (0..96000)
            .map(|i| if (i / 2) % 7001 < 900 { ((i / 2) as f32 * 0.3).sin() * 0.01 } else { 0.00001 })
            .collect();
        let out = run(&input, 300.0);
        assert!(out.iter().all(|s| s.abs() <= CEILING + 1e-4));
        assert!(out.iter().any(|s| s.abs() > 0.9));
    }
    #[test]
    fn channels_stay_apart() {
        // 7.1 with a different level on each channel.
        let input: Vec<f32> = (0..9600).map(|i| (i % 8) as f32 * 0.001).collect();
        let (mut l, mut out) = (Limiter::new(8), vec![]);
        l.process(&input, 3.0, 3.0, |s| out.push(s));
        for (i, o) in out.iter().enumerate().skip(PART * 8) {
            assert!((o - (i % 8) as f32 * 0.003).abs() < 1e-6);
        }
    }
    #[test]
    fn quiet_sound_is_only_scaled() {
        let input: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.05).sin() * 0.001).collect();
        let out = run(&input, 200.0);
        for (i, o) in out.iter().enumerate().skip(PART * 2) {
            assert!((o - input[i - PART * 2] * 200.0).abs() < 1e-4);
        }
    }
}
