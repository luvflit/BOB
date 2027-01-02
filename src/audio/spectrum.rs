//! 真实音频频谱分析：PCM → Hann 窗 → FFT → 32 个对数频段 → 平滑/能量/节拍。

use std::f32::consts::PI;
use std::sync::Arc;

use rustfft::{Fft, FftPlanner, num_complex::Complex32};

pub const FFT_SIZE: usize = 2048;
pub const BAND_COUNT: usize = 32;
pub const DISPLAY_BANDS: usize = 16;
pub const MIN_FREQ: f32 = 40.0;
pub const MAX_FREQ: f32 = 16_000.0;

/// 音频分析结果，由 Bevy 每帧读取。
#[derive(Clone, Debug)]
pub struct SpectrumData {
    pub bands: [f32; BAND_COUNT],
    pub energy: f32,
    pub bass: f32,
    pub beat: f32,
}

impl Default for SpectrumData {
    fn default() -> Self {
        Self {
            bands: [0.0; BAND_COUNT],
            energy: 0.0,
            bass: 0.0,
            beat: 0.0,
        }
    }
}

impl SpectrumData {
    /// 把 32 个频段合并为 16 个显示频段（每两个取最大值），供 `spectrum_ring.wesl` 使用。
    pub fn folded_16(&self) -> [f32; DISPLAY_BANDS] {
        fold_to_16(&self.bands)
    }
}

pub fn fold_to_16(bands: &[f32; BAND_COUNT]) -> [f32; DISPLAY_BANDS] {
    let mut out = [0.0f32; DISPLAY_BANDS];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = bands[i * 2].max(bands[i * 2 + 1]);
    }
    out
}

/// 无状态的 FFT 分析器。
///
/// - 输入：最近 2048 个单声道 PCM 样本（不足时在前面补零）
/// - 输出：32 个对数频段，范围 40Hz–16kHz，数值 0..1
pub struct SpectrumAnalyzer {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    buffer: Vec<Complex32>,
}

impl SpectrumAnalyzer {
    pub fn new(size: usize) -> Self {
        assert!(
            size.is_power_of_two() && size >= 64,
            "FFT size must be a power of two"
        );
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(size);
        let window = (0..size)
            .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / (size as f32 - 1.0)).cos())
            .collect();
        Self {
            fft,
            window,
            buffer: vec![Complex32::new(0.0, 0.0); size],
        }
    }

    pub fn size(&self) -> usize {
        self.buffer.len()
    }

    /// 对一段单声道 PCM 做频谱分析。
    pub fn analyze(&mut self, samples: &[f32], sample_rate: u32) -> [f32; BAND_COUNT] {
        let size = self.size();
        let sample_rate = sample_rate.max(8_000) as f32;

        // 取最近的 size 个样本；不足时左补零。
        let take = samples.len().min(size);
        let offset = size - take;
        for (i, slot) in self.buffer.iter_mut().enumerate() {
            let value = if i >= offset {
                samples[i - offset]
            } else {
                0.0
            };
            *slot = Complex32::new(value * self.window[i], 0.0);
        }

        self.fft.process(&mut self.buffer);

        let mut out = [0.0f32; BAND_COUNT];
        let max_bin = size / 2;
        let ratio = (MAX_FREQ / MIN_FREQ).powf(1.0 / BAND_COUNT as f32);
        // Hann 窗 + 单边谱下，满幅正弦的峰值约为 N/4。
        let norm = 1.0 / (size as f32 * 0.25);

        for (band, slot) in out.iter_mut().enumerate() {
            let f0 = MIN_FREQ * ratio.powi(band as i32);
            let f1 = MIN_FREQ * ratio.powi(band as i32 + 1);
            let bin0 = ((f0 * size as f32 / sample_rate).floor() as usize)
                .clamp(1, max_bin.saturating_sub(1));
            let bin1 = ((f1 * size as f32 / sample_rate).ceil() as usize).clamp(bin0 + 1, max_bin);

            let mut peak = 0.0f32;
            for c in self.buffer.iter().take(bin1).skip(bin0) {
                peak = peak.max(c.re.hypot(c.im));
            }

            let amplitude = peak * norm;
            let db = 20.0 * (amplitude + 1e-5).log10();
            let normalized = ((db + 58.0) / 58.0).clamp(0.0, 1.0);
            *slot = normalized.powf(0.85);
        }
        out
    }
}

/// 带 attack / release 平滑、能量与节拍检测的频谱跟踪器。
pub struct SpectrumSmoother {
    bands: [f32; BAND_COUNT],
    energy: f32,
    bass: f32,
    bass_avg: f32,
    beat: f32,
}

impl Default for SpectrumSmoother {
    fn default() -> Self {
        Self {
            bands: [0.0; BAND_COUNT],
            energy: 0.0,
            bass: 0.0,
            bass_avg: 0.0,
            beat: 0.0,
        }
    }
}

impl SpectrumSmoother {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn update(&mut self, target: &[f32; BAND_COUNT]) -> SpectrumData {
        let mut sum = 0.0;
        for i in 0..BAND_COUNT {
            let coefficient = if target[i] > self.bands[i] {
                0.62
            } else {
                0.16
            };
            self.bands[i] += (target[i] - self.bands[i]) * coefficient;
            sum += self.bands[i];
        }
        self.energy = sum / BAND_COUNT as f32;
        self.bass = self.bands[..6].iter().sum::<f32>() / 6.0;

        // 低频能量相对慢速均值突然抬升视为一次节拍。
        self.bass_avg += (self.bass - self.bass_avg) * 0.04;
        self.beat *= 0.86;
        if self.bass > self.bass_avg * 1.28 + 0.035 {
            self.beat = 1.0;
        }

        SpectrumData {
            bands: self.bands,
            energy: self.energy,
            bass: self.bass,
            beat: self.beat,
        }
    }

    pub fn decay(&mut self) -> SpectrumData {
        for band in &mut self.bands {
            *band *= 0.88;
            if *band < 0.0005 {
                *band = 0.0;
            }
        }
        self.energy = self.bands.iter().sum::<f32>() / BAND_COUNT as f32;
        self.bass = self.bands[..6].iter().sum::<f32>() / 6.0;
        self.beat *= 0.85;
        if self.energy < 0.0005 {
            self.beat = 0.0;
        }
        SpectrumData {
            bands: self.bands,
            energy: self.energy,
            bass: self.bass,
            beat: self.beat,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, sample_rate: u32, len: usize, amp: f32) -> Vec<f32> {
        (0..len)
            .map(|i| amp * (2.0 * PI * freq * i as f32 / sample_rate as f32).sin())
            .collect()
    }

    #[test]
    fn sine_wave_peaks_in_expected_band() {
        let mut analyzer = SpectrumAnalyzer::new(FFT_SIZE);
        let samples = sine(440.0, 44_100, FFT_SIZE, 0.8);
        let bands = analyzer.analyze(&samples, 44_100);

        let ratio = (MAX_FREQ / MIN_FREQ).powf(1.0 / BAND_COUNT as f32);
        let expected = ((440.0 / MIN_FREQ).log(ratio)).floor() as usize;
        assert!(
            bands[expected] > 0.55,
            "expected band {expected} to be loud, got {:?}",
            bands
        );
        assert!(bands[0] < 0.15, "low band should be quiet: {}", bands[0]);
        assert!(
            bands[BAND_COUNT - 1] < 0.15,
            "high band should be quiet: {}",
            bands[BAND_COUNT - 1]
        );
    }

    #[test]
    fn silence_is_zero_and_in_range() {
        let mut analyzer = SpectrumAnalyzer::new(FFT_SIZE);
        let silence = vec![0.0f32; FFT_SIZE];
        let bands = analyzer.analyze(&silence, 44_100);
        for band in bands {
            assert_eq!(band, 0.0);
        }

        let mut analyzer = SpectrumAnalyzer::new(FFT_SIZE);
        let noise: Vec<f32> = (0..FFT_SIZE)
            .map(|i| ((i * 37 + 11) % 200) as f32 / 100.0 - 1.0)
            .collect();
        for band in analyzer.analyze(&noise, 44_100) {
            assert!((0.0..=1.0).contains(&band));
        }
    }

    #[test]
    fn short_input_is_zero_padded() {
        let mut analyzer = SpectrumAnalyzer::new(FFT_SIZE);
        let samples = sine(1000.0, 48_000, 512, 0.8);
        let bands = analyzer.analyze(&samples, 48_000);
        assert!(bands.iter().any(|band| *band > 0.3));
    }

    #[test]
    fn fold_to_16_takes_max_of_pairs() {
        let mut bands = [0.0f32; BAND_COUNT];
        bands[0] = 0.2;
        bands[1] = 0.7;
        bands[2] = 0.4;
        bands[3] = 0.1;
        bands[31] = 0.9;
        let folded = fold_to_16(&bands);
        assert_eq!(folded[0], 0.7);
        assert_eq!(folded[1], 0.4);
        assert_eq!(folded[15], 0.9);
    }

    #[test]
    fn smoother_attacks_faster_than_it_releases() {
        let mut smoother = SpectrumSmoother::default();
        let loud = [1.0f32; BAND_COUNT];
        let first = smoother.update(&loud);
        assert!((first.bands[0] - 0.62).abs() < 1e-5);

        let silent = [0.0f32; BAND_COUNT];
        let second = smoother.update(&silent);
        assert!((second.bands[0] - 0.62 * 0.84).abs() < 1e-5);
    }

    #[test]
    fn beat_triggers_on_bass_jump() {
        let mut smoother = SpectrumSmoother::default();
        let quiet = [0.02f32; BAND_COUNT];
        for _ in 0..20 {
            smoother.update(&quiet);
        }
        let mut loud_bass = [0.02f32; BAND_COUNT];
        for band in &mut loud_bass[..6] {
            *band = 0.95;
        }
        let beat = smoother.update(&loud_bass);
        assert!(beat.beat > 0.9, "beat should trigger, got {}", beat.beat);
    }

    #[test]
    fn decay_fades_to_zero() {
        let mut smoother = SpectrumSmoother::default();
        smoother.update(&[1.0f32; BAND_COUNT]);
        let mut data = SpectrumData::default();
        for _ in 0..200 {
            data = smoother.decay();
        }
        assert!(data.energy < 0.001);
        assert_eq!(data.beat, 0.0);
        assert!(data.bands.iter().all(|band| *band == 0.0));
    }
}
