pub mod audio;
mod model;

use crate::store::err;
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering},
    },
};
use tauri::{AppHandle, Manager, ipc::Channel};

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Update {
    Started,
    Listening { level: f32, seconds: u64 },
    Transcribing,
    Downloading { progress: f32 },
}

const ACTIVE: u8 = 0;
const STOP: u8 = 1;
const CANCEL: u8 = 2;

struct Control {
    action: Arc<AtomicU8>,
    events: Channel<Update>,
}

impl Control {
    fn finished(&self) -> bool {
        self.action.load(Ordering::Acquire) != ACTIVE
    }
    fn cancelled(&self) -> bool {
        self.action.load(Ordering::Acquire) == CANCEL
    }
    fn emit(&self, event: Update) -> Result<(), String> {
        self.events.send(event).map_err(err)
    }
}

struct Session {
    id: String,
    action: Arc<AtomicU8>,
}

static CURRENT: Mutex<Option<Session>> = Mutex::new(None);

pub fn active() -> bool {
    CURRENT.lock().map_or(true, |session| session.is_some())
}

pub fn cancel() {
    if let Ok(active) = CURRENT.lock()
        && let Some(session) = active.as_ref()
    {
        session.action.store(CANCEL, Ordering::Release);
    }
}

#[tauri::command]
pub fn dictation_stop(id: String, cancel: bool) -> Result<(), String> {
    let active = CURRENT.lock().map_err(err)?;
    if let Some(session) = active.as_ref().filter(|s| s.id == id) {
        session
            .action
            .fetch_max(if cancel { CANCEL } else { STOP }, Ordering::AcqRel);
    }
    Ok(())
}

#[tauri::command]
pub fn dictation_ready(app: AppHandle) -> Result<bool, String> {
    Ok(model::available(&app.path().app_local_data_dir().map_err(err)?).is_some())
}

fn run(
    root: PathBuf,
    device: Option<String>,
    setup: bool,
    control: Control,
) -> Result<String, String> {
    control.emit(Update::Started)?;
    if control.finished() {
        return Ok(String::new());
    }
    if setup {
        model::install(&root, &control)?;
        return Ok(String::new());
    }
    let dir =
        model::available(&root).ok_or("The speech model is missing. Try again to download it.")?;
    audio::permission(&control)?;
    if control.finished() {
        return Ok(String::new());
    }
    let (model, samples) = std::thread::scope(|scope| {
        let loading = scope.spawn(|| {
            let result = model::load(&dir);
            if result.is_err() {
                control.action.fetch_max(STOP, Ordering::AcqRel);
            }
            result
        });
        let samples = audio::record(device, &control);
        (loading.join(), samples)
    });
    let model = model.map_err(|_| "The speech model could not start.")??;
    let samples = samples?;
    if control.cancelled() || samples.is_empty() {
        return Ok(String::new());
    }
    let text = model::transcribe(model, samples)?;
    if text.is_empty() {
        return Err("No speech detected. Please try again.".into());
    }
    Ok(text)
}

#[tauri::command]
pub async fn dictate(
    app: AppHandle,
    id: String,
    device: Option<String>,
    setup: bool,
    events: Channel<Update>,
) -> Result<String, String> {
    let root = app.path().app_local_data_dir().map_err(err)?;
    let action = Arc::new(AtomicU8::new(ACTIVE));
    {
        let mut active = CURRENT.lock().map_err(err)?;
        if active.is_some() {
            return Err("Dictation is still finishing. Try again in a moment.".into());
        }
        *active = Some(Session {
            id,
            action: action.clone(),
        });
    }
    let control = Control {
        action: action.clone(),
        events,
    };
    let result =
        tauri::async_runtime::spawn_blocking(move || run(root, device, setup, control)).await;
    *CURRENT.lock().map_err(err)? = None;
    if action.load(Ordering::Acquire) == CANCEL {
        return Ok(String::new());
    }
    result.map_err(err)?
}
