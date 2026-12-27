use super::{Control, Update};
use crate::store::err;
use parakeet_rs::{ParakeetTDT, Transcriber};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::copy,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const MODEL: &str = "dictation/models/parakeet-tdt-0.6b-v3-int8";
const REPO: &str = "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve";
const REVISIONS: [&str; 2] = [
    "676e7dfc730a954fba4463b3c03611ab513fa273",
    "96a516af41686ac16739edcdf3f3292d8cab5789",
];
const RUNTIME: &str = "https://github.com/microsoft/onnxruntime/releases/download/v1.28.3";
static NEEDS_REPAIR: AtomicBool = AtomicBool::new(false);
struct Asset {
    name: &'static str,
    size: u64,
    sha: &'static str,
}

const WEIGHTS: [Asset; 3] = [
    Asset {
        name: "encoder-model.int8.onnx",
        size: 652183999,
        sha: "6139d2fa7e1b086097b277c7149725edbab89cc7c7ae64b23c741be4055aff09",
    },
    Asset {
        name: "decoder_joint-model.int8.onnx",
        size: 18202004,
        sha: "eea7483ee3d1a30375daedc8ed83e3960c91b098812127a0d99d1c8977667a70",
    },
    Asset {
        name: "vocab.txt",
        size: 93939,
        sha: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
    },
];
const ARCHIVE: Asset = Asset {
    name: "onnxruntime-osx-arm64-1.28.3.tgz",
    size: 33057743,
    sha: "c436bd9f47dbce6f6311ccc21de97f829b3c862c09d24aa321958cb72f0a1d32",
};
const LIBRARY: Asset = Asset {
    name: "libonnxruntime.1.28.3.dylib",
    size: 39350024,
    sha: "0c8707e83b3389849d03a3264308e905169b94b546f84df6bf662649bd89c3bb",
};

impl Asset {
    fn matches_size(&self, dir: &Path) -> bool {
        dir.join(self.name)
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() == self.size)
    }

    fn verify(&self, dir: &Path) -> Result<(), String> {
        let mut file = File::open(dir.join(self.name)).map_err(err)?;
        let mut hash = Sha256::new();
        let size = copy(&mut file, &mut hash).map_err(err)?;
        if size != self.size || format!("{:x}", hash.finalize()) != self.sha {
            return Err(format!("Speech file {} failed verification.", self.name));
        }
        Ok(())
    }

    fn fetch(
        &self,
        urls: impl IntoIterator<Item = String>,
        dir: &Path,
        control: &Control,
        offset: u64,
        total: u64,
    ) -> Result<(), String> {
        let mut urls = urls.into_iter().peekable();
        while let Some(url) = urls.next() {
            if control.cancelled() {
                return Err("Download cancelled.".into());
            }
            let output = self.download(&url, &dir.join(self.name), control, offset, total)?;
            if output.status.success() {
                return self.verify(dir);
            }
            let code = String::from_utf8_lossy(&output.stdout);
            if matches!(code.as_ref(), "404" | "410") && urls.peek().is_some() {
                continue;
            }
            let reason = match output.status.code() {
                Some(22) => format!("the server returned HTTP {code}"),
                Some(6 | 7) => "could not connect to the server".into(),
                Some(18 | 28) => "the download was interrupted".into(),
                Some(23) => "could not write to disk".into(),
                Some(35 | 60) => "could not establish a secure connection".into(),
                Some(63) => "the file exceeds its expected size".into(),
                _ => format!("curl {}", output.status),
            };
            return Err(format!("Couldn't download {} because {reason}.", self.name));
        }
        Err("No download source available.".into())
    }

    fn download(
        &self,
        url: &str,
        path: &Path,
        control: &Control,
        offset: u64,
        total: u64,
    ) -> Result<std::process::Output, String> {
        let mut child = Command::new("/usr/bin/curl")
            .args([
                "--disable",
                "--fail",
                "--silent",
                "--location",
                "--retry",
                "2",
                "--retry-max-time",
                "45",
                "--proto",
                "=https",
                "--connect-timeout",
                "20",
                "--speed-time",
                "60",
                "--speed-limit",
                "1024",
                "--max-filesize",
                &self.size.to_string(),
                "--write-out",
                "%{response_code}",
                "--output",
            ])
            .arg(path)
            .arg(url)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(err)?;
        loop {
            if child.try_wait().map_err(err)?.is_some() {
                return child.wait_with_output().map_err(err);
            }
            let bytes = offset + path.metadata().map(|m| m.len()).unwrap_or_default();
            if control.cancelled()
                || control
                    .emit(Update::Downloading {
                        progress: bytes as f32 / total as f32,
                    })
                    .is_err()
            {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Download cancelled.".into());
            }
            thread::sleep(Duration::from_millis(150));
        }
    }
}

fn bundled_runtime() -> bool {
    option_env!("ROOST_BUNDLE_ONNX") == Some("1")
}

fn installed_files() -> impl Iterator<Item = &'static Asset> {
    WEIGHTS
        .iter()
        .chain((!bundled_runtime()).then_some(&LIBRARY))
}

pub fn available(root: &Path) -> Option<PathBuf> {
    if NEEDS_REPAIR.load(Ordering::Relaxed) {
        return None;
    }
    let dir = root.join(MODEL);
    let complete = installed_files().all(|file| file.matches_size(&dir));
    let conflicting = [
        "encoder.onnx",
        "encoder-model.onnx",
        "decoder_joint-model.onnx",
    ]
    .iter()
    .any(|name| dir.join(name).exists());
    (complete && !conflicting).then_some(dir)
}

pub fn install(root: &Path, control: &Control) -> Result<(), String> {
    let dir = root.join(MODEL);
    fs::create_dir_all(&dir).map_err(err)?;
    let staging = tempfile::tempdir_in(&dir).map_err(err)?;
    let stage = staging.path();
    let runtime_size = if bundled_runtime() { 0 } else { ARCHIVE.size };
    let total = runtime_size + WEIGHTS.iter().map(|f| f.size).sum::<u64>();
    let mut done = 0;
    for file in &WEIGHTS {
        if control.cancelled() {
            return Ok(());
        }
        if !file.matches_size(&dir) || file.verify(&dir).is_err() {
            let urls = REVISIONS.map(|revision| format!("{REPO}/{revision}/{}", file.name));
            file.fetch(urls, stage, control, done, total)?;
            fs::rename(stage.join(file.name), dir.join(file.name)).map_err(err)?;
        }
        done += file.size;
    }
    if bundled_runtime() || (LIBRARY.matches_size(&dir) && LIBRARY.verify(&dir).is_ok()) {
        NEEDS_REPAIR.store(false, Ordering::Relaxed);
        return Ok(());
    }
    ARCHIVE.fetch(
        [format!("{RUNTIME}/{}", ARCHIVE.name)],
        stage,
        control,
        done,
        total,
    )?;
    let status = Command::new("/usr/bin/tar")
        .arg("-xOzf")
        .arg(stage.join(ARCHIVE.name))
        .arg(format!("onnxruntime-osx-arm64-1.28.3/lib/{}", LIBRARY.name))
        .stdout(File::create(stage.join(LIBRARY.name)).map_err(err)?)
        .status()
        .map_err(err)?;
    if !status.success() {
        return Err("Could not unpack the speech runtime.".into());
    }
    LIBRARY.verify(stage)?;
    fs::rename(stage.join(LIBRARY.name), dir.join(LIBRARY.name)).map_err(err)?;
    NEEDS_REPAIR.store(false, Ordering::Relaxed);
    Ok(())
}

static CACHE: Mutex<Option<(Instant, ParakeetTDT)>> = Mutex::new(None);

pub(super) fn load(dir: &Path) -> Result<ParakeetTDT, String> {
    if let Some((_, model)) = CACHE.lock().map_err(err)?.take() {
        return Ok(model);
    }
    for file in installed_files() {
        file.verify(dir)
            .inspect_err(|_| NEEDS_REPAIR.store(true, Ordering::Relaxed))?;
    }
    let library = if bundled_runtime() {
        std::env::current_exe()
            .map_err(err)?
            .parent()
            .and_then(Path::parent)
            .ok_or("Could not locate Roost's app bundle.")?
            .join("Frameworks")
            .join(LIBRARY.name)
    } else {
        dir.join(LIBRARY.name)
    };
    ort::init_from(library).map_err(err)?.commit();
    ParakeetTDT::from_pretrained(dir, None).map_err(err)
}

pub(super) fn transcribe(mut model: ParakeetTDT, samples: Vec<f32>) -> Result<String, String> {
    let text = model
        .transcribe_samples(samples, 16000, 1, None)
        .map(|r| r.text.trim().to_owned())
        .map_err(err);
    *CACHE.lock().map_err(err)? = Some((Instant::now(), model));
    tauri::async_runtime::spawn(async {
        let idle = Duration::from_secs(30);
        tokio::time::sleep(idle).await;
        if let Ok(mut cache) = CACHE.try_lock()
            && cache
                .as_ref()
                .is_some_and(|(last, _)| last.elapsed() >= idle)
        {
            cache.take();
        }
    });
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "downloads and verifies the complete speech model and runtime"]
    fn install_from_network() {
        let temp = tempfile::tempdir().unwrap();
        let root = std::env::var_os("ROOST_TEST_INSTALL_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| temp.path().to_owned());
        let control = Control {
            action: std::sync::Arc::new(std::sync::atomic::AtomicU8::new(super::super::ACTIVE)),
            events: tauri::ipc::Channel::new(|_| Ok(())),
        };
        install(&root, &control).unwrap();
        let dir = available(&root).unwrap();
        for file in installed_files() {
            file.verify(&dir).unwrap();
        }
    }

    #[test]
    fn readiness_requires_a_complete_install_in_roosts_directory() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("org.dstrml.roost");
        let dir = root.join(MODEL);
        assert!(available(&root).is_none());
        fs::create_dir_all(&dir).unwrap();
        for file in installed_files() {
            assert!(available(&root).is_none());
            File::create(dir.join(file.name))
                .unwrap()
                .set_len(file.size)
                .unwrap();
        }
        assert_eq!(available(&root), Some(dir));
        assert!(available(&temp.path().join("another-app")).is_none());
    }
}
