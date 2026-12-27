use super::{Control, Update};
use crate::store::err;
use block2::RcBlock;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use objc2::runtime::Bool;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use rubato::{FftFixedInOut, Resampler};
use serde::Serialize;
use std::{
    mem,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(60);

#[derive(Serialize)]
pub struct Microphone {
    id: String,
    name: String,
}

#[tauri::command]
pub async fn microphones() -> Result<Vec<Microphone>, String> {
    tokio::task::spawn_blocking(|| {
        let inputs = cpal::default_host().input_devices().map_err(err)?;
        Ok(inputs
            .filter_map(|mic| {
                Some(Microphone {
                    id: mic.id().ok()?.to_string(),
                    name: mic.description().ok()?.name().into(),
                })
            })
            .collect())
    })
    .await
    .map_err(err)?
}

pub(super) fn permission(control: &Control) -> Result<(), String> {
    let media = unsafe { AVMediaTypeAudio }.ok_or("Audio input is unavailable.")?;
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) };
    if status == AVAuthorizationStatus::Authorized {
        return Ok(());
    }
    if status == AVAuthorizationStatus::NotDetermined {
        let (tx, rx) = mpsc::channel();
        let callback = RcBlock::new(move |allowed: Bool| {
            let _ = tx.send(allowed.as_bool());
        });
        unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &callback) };
        while !control.finished() {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(true) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                _ => break,
            }
        }
    }
    Err("Allow microphone access in System Settings › Privacy & Security › Microphone.".into())
}

fn resample(samples: Vec<f32>, rate: u32) -> Result<Vec<f32>, String> {
    if rate == 16000 || samples.is_empty() {
        return Ok(samples);
    }
    let mut converter = FftFixedInOut::<f32>::new(rate as usize, 16000, 1024, 1).map_err(err)?;
    let delay = converter.output_delay();
    let end = delay + samples.len() * 16000 / rate as usize;
    let mut result = Vec::with_capacity(end + converter.output_frames_max());
    let mut input = vec![vec![0.0; converter.input_frames_next()]];
    let mut output = converter.output_buffer_allocate(true);
    let mut chunks = samples.chunks(converter.input_frames_next());
    while result.len() < end {
        let chunk = chunks.next().unwrap_or_default();
        input[0][..chunk.len()].copy_from_slice(chunk);
        input[0][chunk.len()..].fill(0.);
        let (_, count) = converter
            .process_into_buffer(&input, &mut output, None)
            .map_err(err)?;
        result.extend_from_slice(&output[0][..count]);
    }
    result.truncate(end);
    result.drain(..delay);
    Ok(result)
}

fn append(buffer: &mut Vec<f32>, data: &[f32], channels: usize, limit: usize) -> f32 {
    let start = buffer.len();
    let mut power = 0.;
    for frame in data
        .chunks_exact(channels)
        .take(limit.saturating_sub(start))
    {
        let sample = frame.iter().sum::<f32>() / channels as f32;
        power += sample * sample;
        buffer.push(sample);
    }
    (power / (buffer.len() - start).max(1) as f32).sqrt()
}

pub(super) fn record(device: Option<String>, control: &Control) -> Result<Vec<f32>, String> {
    if control.finished() {
        return Ok(vec![]);
    }
    let host = cpal::default_host();
    let mic = device
        .and_then(|id| host.device_by_id(&id.parse().ok()?))
        .or_else(|| host.default_input_device())
        .ok_or("No microphone available.")?;
    let config = mic.default_input_config().map_err(err)?;
    let rate = config.sample_rate();
    let channels = config.channels() as usize;
    if !(8000..=192000).contains(&rate)
        || channels == 0
        || config.sample_format() != cpal::SampleFormat::F32
    {
        return Err("Unsupported microphone format. Choose another microphone.".into());
    }
    let limit = rate as usize * LIMIT.as_secs() as usize;
    let buffer = Arc::new(Mutex::new(Vec::with_capacity(limit)));
    let peak = Arc::new(AtomicU32::new(0));
    let failed = Arc::new(AtomicBool::new(false));
    let stream = mic
        .build_input_stream(
            &config.into(),
            {
                let buffer = buffer.clone();
                let peak = peak.clone();
                move |data: &[f32], _| {
                    if let Ok(mut samples) = buffer.try_lock() {
                        let level = append(&mut samples, data, channels, limit);
                        peak.fetch_max(level.to_bits(), Ordering::Relaxed);
                    }
                }
            },
            {
                let failed = failed.clone();
                move |_| failed.store(true, Ordering::Release)
            },
            None,
        )
        .map_err(err)?;
    if control.finished() {
        return Ok(vec![]);
    }
    stream.play().map_err(err)?;
    let start = Instant::now();
    while !control.finished() && start.elapsed() < LIMIT {
        if failed.load(Ordering::Acquire) {
            return Err("Microphone disconnected.".into());
        }
        let rms = f32::from_bits(peak.swap(0, Ordering::Relaxed));
        let level = ((rms.log10() * 20.0 + 50.0) / 35.0).clamp(0., 1.);
        control.emit(Update::Listening {
            level,
            seconds: start.elapsed().as_secs(),
        })?;
        thread::sleep(Duration::from_millis(60));
    }
    drop(stream);
    if control.cancelled() {
        return Ok(vec![]);
    }
    let samples = mem::take(&mut *buffer.lock().map_err(err)?);
    if samples.len() < rate as usize / 5 || !samples.iter().any(|s| s.abs() > 0.0001) {
        return Err("No speech detected. Try again or select another microphone.".into());
    }
    control.emit(Update::Transcribing)?;
    resample(samples, rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_input_is_bounded_and_downmixed() {
        let mut buffer = Vec::new();
        let level = append(&mut buffer, &[1., -1., 0.25, 0.75, 1., 1.], 2, 2);
        assert_eq!(buffer, [0., 0.5]);
        assert!((level - 0.125f32.sqrt()).abs() < 0.0001);
        assert_eq!(append(&mut buffer, &[1., 1.], 2, 2), 0.);
    }

    #[test]
    fn resampling_keeps_the_length_and_signal() {
        for rate in [8000, 16000, 44100, 48000, 96000] {
            let samples = (0..rate)
                .map(|n| (n as f32 * std::f32::consts::TAU * 440. / rate as f32).sin())
                .collect();
            let audio = resample(samples, rate).unwrap();
            assert_eq!(audio.len(), 16000);
            assert!(audio.iter().any(|s| s.abs() > 0.9));
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires a local Parakeet model and ROOST_TEST_WAV with mono 16-bit speech"]
fn transcribe_local_speech() {
    let root = std::path::PathBuf::from(std::env::var_os("HOME").unwrap())
        .join("Library/Application Support/org.dstrml.roost");
    let dir = super::model::available(&root).unwrap();
    let mut file = hound::WavReader::open(std::env::var_os("ROOST_TEST_WAV").unwrap()).unwrap();
    assert_eq!(file.spec().channels, 1);
    let rate = file.spec().sample_rate;
    let audio = file
        .samples::<i16>()
        .map(|s| s.unwrap() as f32 / 32768.)
        .collect();
    let model = super::model::load(&dir).unwrap();
    let text = super::model::transcribe(model, resample(audio, rate).unwrap()).unwrap();
    println!("{text}");
    assert!(!text.is_empty());
}
