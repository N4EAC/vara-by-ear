//! Input-only audio capture and decoder process supervision.
use crate::{model::RxSettings, protocol::Wire};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender, SyncSender},
        Arc, Mutex,
    },
    thread,
};

pub enum Message {
    Wire(Box<Wire>),
    Status(String),
    Error(String),
    Level(f32),
    Devices(Vec<String>),
}
pub struct Session {
    pub running: Arc<AtomicBool>,
    children: Arc<Mutex<Vec<Child>>>,
}
impl Session {
    pub fn stop(&self) {
        self.running.store(false, Ordering::Relaxed);
        if let Ok(mut children) = self.children.lock() {
            for child in children.iter_mut() {
                let _ = child.kill();
            }
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}
pub fn resources() -> PathBuf {
    if let Some(exe) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.join("../Resources")))
    {
        if exe.join("integrations/desktop/worker.py").exists() {
            return exe;
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}
pub fn devices() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|d| d.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}
pub fn request_devices(sender: Sender<Message>) {
    thread::spawn(move || {
        let _ = sender.send(Message::Devices(devices()));
    });
}
fn python(settings: &RxSettings) -> PathBuf {
    if !settings.python.trim().is_empty() {
        return settings.python.trim().into();
    }
    let root = resources();
    let bundled = root.join("python/bin/python3.11");
    if bundled.exists() {
        return bundled;
    }
    if let Ok(path) = std::fs::read_to_string(root.join("python-path.txt")) {
        return path.trim().into();
    }
    let local = root.join(".venv/bin/python");
    if local.exists() {
        local
    } else {
        "python3".into()
    }
}

pub fn start(settings: RxSettings, tx: Sender<Message>) -> Session {
    let running = Arc::new(AtomicBool::new(true));
    let children = Arc::new(Mutex::new(Vec::new()));
    let session = Session {
        running: running.clone(),
        children: children.clone(),
    };
    thread::spawn(move || {
        let result = run(settings, tx.clone(), running.clone(), children.clone());
        if let Err(e) = result {
            let _ = tx.send(Message::Error(e));
        }
        running.store(false, Ordering::Relaxed);
        if let Ok(mut children) = children.lock() {
            for child in children.iter_mut() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        let _ = tx.send(Message::Status("Stopped".into()));
    });
    session
}

fn run(
    settings: RxSettings,
    tx: Sender<Message>,
    running: Arc<AtomicBool>,
    children: Arc<Mutex<Vec<Child>>>,
) -> Result<(), String> {
    let host = cpal::default_host();
    let input = if settings.mode == "Input device" {
        let device = if settings.device.is_empty() {
            host.default_input_device()
        } else {
            host.input_devices()
                .map_err(|e| e.to_string())?
                .find(|d| d.name().ok().as_deref() == Some(settings.device.as_str()))
        }
        .ok_or("Selected audio input is unavailable")?;
        let config = device.default_input_config().map_err(|e| e.to_string())?;
        if settings.channel >= config.channels() as usize {
            return Err(format!(
                "Input has {} channels; choose a valid channel",
                config.channels()
            ));
        }
        Some((device, config))
    } else {
        None
    };
    let (tap_tx, tap_rx) = mpsc::sync_channel::<(u64, Vec<f32>)>(256);
    let mut process_tap = if matches!(settings.mode.as_str(), "Browser / app" | "System audio") {
        Some(crate::process_audio::Tap::open(
            if settings.mode == "Browser / app" {
                settings.browser_bundle.trim()
            } else {
                ""
            },
            tap_tx,
        )?)
    } else {
        None
    };
    if let Some(tap) = process_tap.as_mut() {
        let _ = tx.send(Message::Status(
            "Waiting for macOS audio-only capture authorization…".into(),
        ));
        tap.start()?;
    }
    let rate = process_tap
        .as_ref()
        .map(|tap| tap.rate)
        .or_else(|| input.as_ref().map(|(_, c)| c.sample_rate().0))
        .unwrap_or(48000);
    let mut command = Command::new(python(&settings));
    command
        .arg("-B")
        .arg("-u")
        .arg(resources().join("integrations/desktop/worker.py"))
        .args([
            "--rate",
            &rate.to_string(),
            "--bw",
            &settings.bandwidth,
            "--window",
            &settings.window.to_string(),
        ])
        .arg("--cache")
        .arg(crate::store::data_dir().join("decoder-cache"))
        .env(
            "NUMBA_CACHE_DIR",
            crate::store::data_dir().join("numba-cache"),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if !settings.seeds.trim().is_empty() {
        command.args(["--seeds", settings.seeds.trim()]);
    }
    if settings.relearn_seeds {
        command.arg("--relearn-seeds");
    }
    if settings.mode == "Recording" {
        if settings.file.is_empty() {
            return Err("Choose an audio recording in Audio RX setup".into());
        }
        command.arg("--file").arg(&settings.file);
        if settings.realtime_file {
            command.arg("--realtime");
        }
    }
    let mut child=command.spawn().map_err(|e|format!("Cannot start decoder: {e}. Run scripts/setup.sh or choose a Python interpreter in Audio RX setup."))?;
    let mut stdin = child.stdin.take().ok_or("Decoder audio pipe unavailable")?;
    let stdout = child.stdout.take().ok_or("Decoder output unavailable")?;
    let stderr = child
        .stderr
        .take()
        .ok_or("Decoder diagnostics unavailable")?;
    children.lock().unwrap().push(child);
    let run_id = chrono::Utc::now().timestamp_micros().to_string();
    let source = match settings.mode.as_str() {
        "Input device" => {
            if settings.device.is_empty() {
                "Default input".into()
            } else {
                settings.device.clone()
            }
        }
        "Browser / app" => settings.browser_bundle.clone(),
        "Recording" => settings.file.clone(),
        _ => "System audio".into(),
    };
    let output_tx = tx.clone();
    let output = thread::spawn(move || {
        for (seq, line) in BufReader::new(stdout).lines().enumerate() {
            let Ok(line) = line else {
                break;
            };
            match serde_json::from_str::<Wire>(&line) {
                Ok(mut w) => {
                    w.id = format!("{run_id}:{seq}");
                    w.source = source.clone();
                    if !w.stream_id.is_empty() {
                        w.stream_id = format!("{run_id}:{}", w.stream_id);
                    }
                    let _ = output_tx.send(Message::Wire(Box::new(w)));
                }
                Err(e) => {
                    let _ = output_tx.send(Message::Error(format!("Invalid decoder event: {e}")));
                }
            }
        }
    });
    let stderr_tx = tx.clone();
    thread::spawn(move || {
        let mut tail = String::new();
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if line.contains("Error") || line.contains("Permission") || line.contains("not found") {
                tail = line;
            }
        }
        if !tail.is_empty() {
            let _ = stderr_tx.send(Message::Error(tail));
        }
    });
    let _ = tx.send(Message::Status(format!(
        "Receiving · {rate} Hz · {}",
        settings.mode
    )));
    if let Some((device, config)) = input {
        let (audio_tx, audio_rx) = mpsc::sync_channel::<(u64, Vec<f32>)>(256);
        let channel = settings.channel;
        let channels = config.channels() as usize;
        let errors = tx.clone();
        let stream_config: cpal::StreamConfig = config.clone().into();
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => {
                build_stream::<f32>(&device, &stream_config, channels, channel, audio_tx, errors)
            }
            cpal::SampleFormat::I16 => {
                build_stream::<i16>(&device, &stream_config, channels, channel, audio_tx, errors)
            }
            cpal::SampleFormat::U16 => {
                build_stream::<u16>(&device, &stream_config, channels, channel, audio_tx, errors)
            }
            other => return Err(format!("Unsupported input format: {other:?}")),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        while running.load(Ordering::Relaxed) {
            match audio_rx.recv_timeout(std::time::Duration::from_millis(100)) {
                Ok((offset, samples)) => {
                    if write_packet(&mut stdin, offset, &samples).is_err() {
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            }
        }
        drop(stream);
    } else if process_tap.is_some() {
        let _ = tx.send(Message::Status(
            "Audio-only capture started in this app; no screen recording".into(),
        ));
        let mut meter = PeakReporter::new(rate);
        while running.load(Ordering::Relaxed) {
            match tap_rx.recv_timeout(std::time::Duration::from_millis(100)) {
                Ok((offset, samples)) => {
                    if let Some(peak) = meter.observe(&samples) {
                        let _ = tx.send(Message::Level(peak));
                    }
                    if write_packet(&mut stdin, offset, &samples).is_err() {
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            }
        }
    }
    drop(stdin);
    // Decoder may flush held frames and incomplete VarAC messages on EOF.
    let _ = output.join();
    Ok(())
}

fn write_packet(out: &mut impl Write, offset: u64, samples: &[f32]) -> std::io::Result<()> {
    out.write_all(&offset.to_le_bytes())?;
    out.write_all(&((samples.len() * 4) as u32).to_le_bytes())?;
    let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    out.write_all(&bytes)
}
fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    channel: usize,
    tx: SyncSender<(u64, Vec<f32>)>,
    events: Sender<Message>,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let mut offset = 0u64;
    let mut meter = PeakReporter::new(config.sample_rate.0);
    let errors = events.clone();
    device.build_input_stream(
        config,
        move |data: &[T], _| {
            use cpal::Sample;
            let samples: Vec<f32> = data
                .chunks_exact(channels)
                .map(|frame| f32::from_sample(frame[channel]))
                .collect();
            let count = samples.len() as u64;
            if let Some(peak) = meter.observe(&samples) {
                let _ = events.send(Message::Level(peak));
            }
            let _ = tx.try_send((offset, samples));
            offset += count;
        },
        move |e| {
            let _ = errors.send(Message::Error(format!("Audio input error: {e}")));
        },
        None,
    )
}

/// Preserve brief peaks while bounding UI messages independently of callback size.
struct PeakReporter {
    samples: usize,
    interval: usize,
    peak: f32,
}
impl PeakReporter {
    fn new(rate: u32) -> Self {
        Self {
            samples: 0,
            interval: (rate as usize / 30).max(1),
            peak: 0.0,
        }
    }
    fn observe(&mut self, samples: &[f32]) -> Option<f32> {
        self.samples += samples.len();
        self.peak = samples
            .iter()
            .fold(self.peak, |peak, sample| peak.max(sample.abs()));
        if self.samples >= self.interval {
            self.samples = 0;
            Some(std::mem::take(&mut self.peak))
        } else {
            None
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn meter_preserves_short_peaks_without_flooding_ui() {
        for rate in [8000, 48000, 96000] {
            let mut meter = PeakReporter::new(rate);
            assert_eq!(meter.observe(&[0.9]), None);
            let zeros = vec![0.0; rate as usize / 30];
            assert_eq!(meter.observe(&zeros), Some(0.9));
            assert_eq!(meter.observe(&zeros), Some(0.0));
        }
    }
}
