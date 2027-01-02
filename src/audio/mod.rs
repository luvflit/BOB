//! 音频播放与频谱分析。
//!
//! 设计：
//! - **独立音频线程**：持有 rodio 的输出设备与 `Player`，通过命令通道控制；
//!   主线程只读取 [`AudioSnapshot`] 快照。
//! - **采样抽头**：`TapSource` 包装解码器，把每个 PCM 样本推入无锁环形缓冲区
//!   （`rtrb`），不阻塞音频线程。
//! - **频谱线程**：消费环形缓冲区，做 2048 点 FFT → 32 个对数频段 →
//!   attack/release 平滑、能量与节拍检测，发布为 [`SpectrumData`]。

pub mod spectrum;

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::prelude::Resource;
use rodio::source::SeekError;
use rodio::{ChannelCount, DeviceSinkBuilder, Player, SampleRate, Source};

use crate::audio::spectrum::{FFT_SIZE, SpectrumAnalyzer, SpectrumData, SpectrumSmoother};

const TAP_RING_CAPACITY: usize = 32_768;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackStatus {
    Idle,
    Playing,
    Paused,
    Finished,
    Error,
}

#[derive(Clone, Debug)]
pub struct AudioSnapshot {
    pub song_id: Option<u64>,
    pub status: PlaybackStatus,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub sample_rate: u32,
    pub channels: u16,
    pub message: String,
}

impl Default for AudioSnapshot {
    fn default() -> Self {
        Self {
            song_id: None,
            status: PlaybackStatus::Idle,
            position_ms: 0,
            duration_ms: 0,
            sample_rate: 0,
            channels: 0,
            message: String::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum AudioCommand {
    PlayFile {
        song_id: u64,
        path: PathBuf,
        duration_ms: u64,
    },
    Pause,
    Resume,
    Seek {
        position_ms: u64,
    },
    SetVolume {
        volume: f32,
    },
}

#[derive(Clone, Debug)]
pub enum AudioEvent {
    Started { song_id: u64, duration_ms: u64 },
    Failed { song_id: u64, message: String },
    Finished { song_id: u64 },
}

#[derive(Resource)]
pub struct AudioService {
    command_tx: Sender<AudioCommand>,
    events: Mutex<Receiver<AudioEvent>>,
    snapshot: Arc<Mutex<AudioSnapshot>>,
    spectrum: Arc<Mutex<SpectrumData>>,
}

impl AudioService {
    /// 启动音频线程与频谱线程。即使没有音频设备也不会 panic，而是通过事件报告错误。
    pub fn start() -> Self {
        let (command_tx, command_rx) = std::sync::mpsc::channel::<AudioCommand>();
        let (event_tx, event_rx) = std::sync::mpsc::channel::<AudioEvent>();
        let snapshot = Arc::new(Mutex::new(AudioSnapshot::default()));
        let spectrum = Arc::new(Mutex::new(SpectrumData::default()));

        let thread_snapshot = snapshot.clone();
        let thread_spectrum = spectrum.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("bob-audio".to_string())
            .spawn(move || {
                audio_thread(command_rx, event_tx, thread_snapshot, thread_spectrum);
            })
        {
            eprintln!("无法启动音频线程: {error}");
        }

        Self {
            command_tx,
            events: Mutex::new(event_rx),
            snapshot,
            spectrum,
        }
    }

    pub fn send(&self, command: AudioCommand) {
        if let Err(error) = self.command_tx.send(command) {
            eprintln!("音频命令发送失败: {error}");
        }
    }

    pub fn drain_events(&self) -> Vec<AudioEvent> {
        let Ok(receiver) = self.events.lock() else {
            return Vec::new();
        };
        receiver.try_iter().collect()
    }

    pub fn snapshot(&self) -> AudioSnapshot {
        self.snapshot
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    pub fn spectrum(&self) -> SpectrumData {
        self.spectrum
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// 音频线程
// ---------------------------------------------------------------------------

struct SpectrumStart {
    consumer: rtrb::Consumer<f32>,
    channels: usize,
    sample_rate: u32,
}

struct LoadedSourceInfo {
    sample_rate: u32,
    channels: u16,
    duration_ms: u64,
}

type Mp3Decoder = rodio::Decoder<BufReader<File>>;
type LoadedTapSource = TapSource<Mp3Decoder>;

fn load_source(
    path: &Path,
    spectrum_tx: &Sender<SpectrumStart>,
) -> Result<(LoadedTapSource, LoadedSourceInfo), String> {
    let file = File::open(path).map_err(|error| format!("打开音频文件失败: {error}"))?;
    let decoder = rodio::Decoder::new(BufReader::new(file))
        .map_err(|error| format!("解码音频失败: {error}"))?;

    let sample_rate = decoder.sample_rate().get();
    let channels = decoder.channels().get();
    let duration_ms = decoder
        .total_duration()
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0);

    let (producer, consumer) = rtrb::RingBuffer::<f32>::new(TAP_RING_CAPACITY);
    let _ = spectrum_tx.send(SpectrumStart {
        consumer,
        channels: channels.max(1) as usize,
        sample_rate: sample_rate.max(8_000),
    });

    let source = TapSource {
        inner: decoder,
        producer,
    };
    Ok((
        source,
        LoadedSourceInfo {
            sample_rate,
            channels,
            duration_ms,
        },
    ))
}

fn audio_thread(
    command_rx: Receiver<AudioCommand>,
    event_tx: Sender<AudioEvent>,
    snapshot: Arc<Mutex<AudioSnapshot>>,
    spectrum: Arc<Mutex<SpectrumData>>,
) {
    // 频谱线程独立于音频设备：即使没有声卡也照常启动/衰减。
    let (spectrum_tx, spectrum_rx) = std::sync::mpsc::channel::<SpectrumStart>();
    let spectrum_for_thread = spectrum.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("bob-spectrum".to_string())
        .spawn(move || spectrum_thread(spectrum_rx, spectrum_for_thread))
    {
        eprintln!("无法启动频谱线程: {error}");
    }

    let mut device_sink = match DeviceSinkBuilder::open_default_sink() {
        Ok(sink) => sink,
        Err(error) => {
            let message = format!("无法打开音频输出设备: {error}");
            eprintln!("BOB_AUDIO_ERROR {message}");
            if let Ok(mut snap) = snapshot.lock() {
                snap.status = PlaybackStatus::Error;
                snap.message = message.clone();
            }
            // 继续消费命令，让每次播放请求都能得到明确的失败事件。
            while let Ok(command) = command_rx.recv() {
                if let AudioCommand::PlayFile {
                    song_id,
                    duration_ms,
                    ..
                } = command
                {
                    if let Ok(mut snap) = snapshot.lock() {
                        snap.song_id = Some(song_id);
                        snap.duration_ms = duration_ms;
                        snap.position_ms = 0;
                        snap.status = PlaybackStatus::Error;
                        snap.message = message.clone();
                    }
                    let _ = event_tx.send(AudioEvent::Failed {
                        song_id,
                        message: message.clone(),
                    });
                }
            }
            return;
        }
    };

    device_sink.log_on_drop(false);
    let player = Player::connect_new(device_sink.mixer());
    let mut volume: f32 = 0.85;
    player.set_volume(volume);

    let mut current_song: Option<u64> = None;
    let mut finished_reported = false;

    loop {
        match command_rx.recv_timeout(Duration::from_millis(20)) {
            Ok(command) => match command {
                AudioCommand::PlayFile {
                    song_id,
                    path,
                    duration_ms,
                } => match load_source(&path, &spectrum_tx) {
                    Ok((source, info)) => {
                        player.stop();
                        player.append(source);
                        player.set_volume(volume);
                        player.play();
                        current_song = Some(song_id);
                        finished_reported = false;
                        let effective_duration = if duration_ms > 0 {
                            duration_ms
                        } else {
                            info.duration_ms
                        };
                        if let Ok(mut snap) = snapshot.lock() {
                            snap.song_id = Some(song_id);
                            snap.status = PlaybackStatus::Playing;
                            snap.position_ms = 0;
                            snap.duration_ms = effective_duration;
                            snap.sample_rate = info.sample_rate;
                            snap.channels = info.channels;
                            snap.message.clear();
                        }
                        let _ = event_tx.send(AudioEvent::Started {
                            song_id,
                            duration_ms: effective_duration,
                        });
                    }
                    Err(message) => {
                        if let Ok(mut snap) = snapshot.lock() {
                            snap.song_id = Some(song_id);
                            snap.status = PlaybackStatus::Error;
                            snap.message = message.clone();
                        }
                        let _ = event_tx.send(AudioEvent::Failed { song_id, message });
                    }
                },
                AudioCommand::Pause => {
                    player.pause();
                    if let Ok(mut snap) = snapshot.lock()
                        && snap.song_id.is_some()
                    {
                        snap.status = PlaybackStatus::Paused;
                    }
                }
                AudioCommand::Resume => {
                    player.play();
                    if let Ok(mut snap) = snapshot.lock()
                        && snap.song_id.is_some()
                    {
                        snap.status = PlaybackStatus::Playing;
                    }
                }
                AudioCommand::Seek { position_ms } => {
                    if current_song.is_some() {
                        match player.try_seek(Duration::from_millis(position_ms)) {
                            Ok(()) => {
                                if let Ok(mut snap) = snapshot.lock() {
                                    snap.position_ms = position_ms;
                                    snap.status = PlaybackStatus::Playing;
                                }
                            }
                            Err(error) => {
                                eprintln!("BOB_AUDIO_SEEK_ERROR {error}");
                            }
                        }
                    }
                }
                AudioCommand::SetVolume { volume: new_volume } => {
                    volume = new_volume.clamp(0.0, 1.0);
                    player.set_volume(volume);
                }
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        // 每 ~20ms 同步播放进度与自然播放结束。
        if let Some(song_id) = current_song {
            let empty = player.empty();
            let position_ms = player.get_pos().as_millis() as u64;
            if let Ok(mut snap) = snapshot.lock()
                && snap.song_id == Some(song_id)
            {
                if !empty {
                    snap.position_ms = if snap.duration_ms > 0 {
                        position_ms.min(snap.duration_ms)
                    } else {
                        position_ms
                    };
                } else {
                    snap.position_ms = snap.duration_ms;
                    snap.status = PlaybackStatus::Finished;
                }
            }
            if empty && !finished_reported {
                finished_reported = true;
                let _ = event_tx.send(AudioEvent::Finished { song_id });
            }
        }
    }
}

// ---------------------------------------------------------------------------
// PCM 抽头 Source
// ---------------------------------------------------------------------------

pub struct TapSource<S> {
    inner: S,
    producer: rtrb::Producer<f32>,
}

impl<S> Iterator for TapSource<S>
where
    S: Source,
{
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.inner.next()?;
        // 缓冲区满时丢弃最旧数据由消费端负责；这里不阻塞音频线程。
        let _ = self.producer.push(sample);
        Some(sample)
    }
}

impl<S> Source for TapSource<S>
where
    S: Source,
{
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.inner.try_seek(pos)
    }
}

// ---------------------------------------------------------------------------
// 频谱线程
// ---------------------------------------------------------------------------

struct ActiveStream {
    consumer: rtrb::Consumer<f32>,
    channels: usize,
    sample_rate: u32,
    sum: f32,
    count: usize,
}

fn spectrum_thread(rx: Receiver<SpectrumStart>, shared: Arc<Mutex<SpectrumData>>) {
    let mut analyzer = SpectrumAnalyzer::new(FFT_SIZE);
    let mut smoother = SpectrumSmoother::default();
    let mut current: Option<ActiveStream> = None;
    let mut mono: std::collections::VecDeque<f32> =
        std::collections::VecDeque::with_capacity(FFT_SIZE * 4);
    let mut last_samples = Instant::now() - Duration::from_secs(2);

    loop {
        // 切歌时可能有多个 SpectrumStart，只保留最新一个。
        while let Ok(start) = rx.try_recv() {
            current = Some(ActiveStream {
                consumer: start.consumer,
                channels: start.channels.max(1),
                sample_rate: start.sample_rate.max(8_000),
                sum: 0.0,
                count: 0,
            });
            mono.clear();
            smoother.reset();
            last_samples = Instant::now() - Duration::from_secs(2);
        }

        let mut had_samples = false;
        if let Some(stream) = current.as_mut() {
            for _ in 0..16_384 {
                match stream.consumer.pop() {
                    Ok(sample) => {
                        had_samples = true;
                        stream.sum += sample;
                        stream.count += 1;
                        if stream.count >= stream.channels {
                            let mono_sample = stream.sum / stream.count as f32;
                            stream.sum = 0.0;
                            stream.count = 0;
                            if mono.len() >= FFT_SIZE * 4 {
                                mono.pop_front();
                            }
                            mono.push_back(mono_sample);
                        }
                    }
                    Err(_) => break,
                }
            }
        }

        if had_samples {
            last_samples = Instant::now();
        }

        let data = if let Some(stream) = current.as_ref() {
            let recently_active = last_samples.elapsed() < Duration::from_millis(220);
            if had_samples || recently_active {
                if mono.len() >= FFT_SIZE {
                    let window: Vec<f32> =
                        mono.iter().skip(mono.len() - FFT_SIZE).copied().collect();
                    let bands = analyzer.analyze(&window, stream.sample_rate);
                    smoother.update(&bands)
                } else {
                    smoother.decay()
                }
            } else {
                smoother.decay()
            }
        } else {
            smoother.decay()
        };

        if let Ok(mut guard) = shared.lock() {
            *guard = data;
        }

        std::thread::sleep(Duration::from_millis(16));
    }
}

// ---------------------------------------------------------------------------
// 测试
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_defaults_to_idle() {
        let snapshot = AudioSnapshot::default();
        assert_eq!(snapshot.status, PlaybackStatus::Idle);
        assert_eq!(snapshot.song_id, None);
        assert_eq!(snapshot.position_ms, 0);
    }

    #[test]
    fn tap_source_forwards_samples_and_fills_ring() {
        let (producer, mut consumer) = rtrb::RingBuffer::<f32>::new(16);
        let samples = rodio::buffer::SamplesBuffer::new(
            std::num::NonZeroU16::new(1).unwrap(),
            std::num::NonZeroU32::new(44_100).unwrap(),
            vec![0.1f32, 0.2, 0.3, 0.4],
        );
        let mut tap = TapSource {
            inner: samples,
            producer,
        };
        let collected: Vec<f32> = tap.by_ref().collect();
        assert_eq!(collected, vec![0.1, 0.2, 0.3, 0.4]);

        let mut popped = Vec::new();
        while let Ok(sample) = consumer.pop() {
            popped.push(sample);
        }
        assert_eq!(popped, vec![0.1, 0.2, 0.3, 0.4]);
    }

    #[test]
    fn tap_source_reports_channel_and_rate_metadata() {
        let (producer, _consumer) = rtrb::RingBuffer::<f32>::new(16);
        let samples = rodio::buffer::SamplesBuffer::new(
            std::num::NonZeroU16::new(2).unwrap(),
            std::num::NonZeroU32::new(48_000).unwrap(),
            vec![0.0f32; 8],
        );
        let tap = TapSource {
            inner: samples,
            producer,
        };
        assert_eq!(tap.channels().get(), 2);
        assert_eq!(tap.sample_rate().get(), 48_000);
    }

    #[test]
    #[ignore = "需要音频输出设备与网络，使用 cargo test -- --ignored 运行"]
    fn live_audio_and_spectrum_smoke() {
        let client =
            crate::source::netease::NeteaseClient::new(crate::source::netease::DEFAULT_BASE_URL)
                .unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let playable = runtime.block_on(client.playable_url(1330348068)).unwrap();
        let path = runtime
            .block_on(crate::source::cache::ensure_audio(
                client.http(),
                &playable.url,
                1330348068,
            ))
            .unwrap();

        let service = AudioService::start();
        service.send(AudioCommand::PlayFile {
            song_id: 1330348068,
            path,
            duration_ms: 325868,
        });

        std::thread::sleep(Duration::from_millis(2600));
        let snap = service.snapshot();
        let spec = service.spectrum();
        println!(
            "playing: snapshot={snap:?}\nenergy={} bass={} beat={} bands={:?}",
            spec.energy,
            spec.bass,
            spec.beat,
            &spec.bands[..12]
        );

        assert_eq!(snap.status, PlaybackStatus::Playing);
        assert!(
            snap.position_ms > 1000,
            "position should advance, got {}",
            snap.position_ms
        );
        assert!(
            spec.energy > 0.01,
            "spectrum should have energy, got {}",
            spec.energy
        );
        assert!(spec.bands.iter().any(|band| *band > 0.05));

        // 暂停：进度应停止推进
        service.send(AudioCommand::Pause);
        std::thread::sleep(Duration::from_millis(300));
        let paused = service.snapshot();
        assert_eq!(paused.status, PlaybackStatus::Paused);
        std::thread::sleep(Duration::from_millis(600));
        let paused_later = service.snapshot();
        println!(
            "paused: pos={} later={}",
            paused.position_ms, paused_later.position_ms
        );
        assert!(
            paused_later.position_ms.abs_diff(paused.position_ms) <= 80,
            "position should not advance while paused: {} -> {}",
            paused.position_ms,
            paused_later.position_ms
        );

        // 继续播放：进度重新推进
        service.send(AudioCommand::Resume);
        std::thread::sleep(Duration::from_millis(700));
        let resumed = service.snapshot();
        println!("resumed: {:?}", resumed);
        assert_eq!(resumed.status, PlaybackStatus::Playing);
        assert!(
            resumed.position_ms > paused_later.position_ms + 300,
            "position should advance after resume: {} -> {}",
            paused_later.position_ms,
            resumed.position_ms
        );

        // 跳转：应接近 60 秒
        service.send(AudioCommand::Seek {
            position_ms: 60_000,
        });
        std::thread::sleep(Duration::from_millis(500));
        let seeked = service.snapshot();
        println!("seeked: {:?}", seeked);
        assert_eq!(seeked.status, PlaybackStatus::Playing);
        assert!(
            seeked.position_ms >= 59_500 && seeked.position_ms <= 62_000,
            "seek should land near 60000ms, got {}",
            seeked.position_ms
        );

        // 音量：命令可发送且不破坏播放
        service.send(AudioCommand::SetVolume { volume: 0.3 });
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(service.snapshot().status, PlaybackStatus::Playing);
    }

    #[test]
    fn spectrum_data_default_is_silent() {
        let data = SpectrumData::default();
        assert_eq!(data.bands.len(), 32);
        assert_eq!(data.energy, 0.0);
        assert_eq!(data.beat, 0.0);
        assert_eq!(data.folded_16(), [0.0; 16]);
    }
}
