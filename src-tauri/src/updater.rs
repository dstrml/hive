use crate::{Runs, store::err};
use std::{fs, path::Path, time::Duration};
use tauri::{AppHandle, Manager, ipc::Channel};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogResult};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::{Mutex, oneshot};

struct ReadyUpdate {
    version: String,
    #[cfg(windows)]
    installer: (Update, Vec<u8>),
}

static READY: Mutex<Option<ReadyUpdate>> = Mutex::const_new(None);
const UPDATE: &str = "Update";
const SKIP: &str = "Skip This Version";

fn skipped(path: &Path, version: &str, manual: bool) -> bool {
    !manual && fs::read_to_string(path).is_ok_and(|saved| saved.trim() == version)
}

async fn offer(app: &AppHandle, update: &Update) -> MessageDialogResult {
    let mut dialog = app.dialog().message(format!(
        "Hive {} is available. You have {}.\n\nHive will download the update in the background and restart if you have no unfinished work.",
        update.version, update.current_version
    ))
    .title("Update available")
    .buttons(MessageDialogButtons::YesNoCancelCustom(
        UPDATE.into(), SKIP.into(), "Later".into(),
    ));
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.parent(&window);
    }
    let (send, receive) = oneshot::channel();
    dialog.show_with_result(move |result| {
        let _ = send.send(result);
    });
    receive.await.unwrap_or(MessageDialogResult::Cancel)
}

#[tauri::command]
pub async fn check_for_updates(
    app: AppHandle,
    manual: bool,
    progress: Channel<String>,
) -> Result<Option<String>, String> {
    let can_install = !cfg!(debug_assertions)
        && app.config().plugins.0["updater"]["pubkey"]
            .as_str()
            .is_some_and(|key| !key.is_empty());
    if !can_install && !manual {
        return Ok(None);
    }
    let mut ready = READY
        .try_lock()
        .map_err(|_| "Already checking for updates.")?;
    if let Some(pending) = ready.as_ref() {
        return Ok(Some(pending.version.clone()));
    }
    let updater = app
        .updater_builder()
        .configure_client(|client| {
            client
                .connect_timeout(Duration::from_secs(10))
                .read_timeout(Duration::from_secs(45))
        })
        .build()
        .map_err(err)?;
    let update = match updater.check().await {
        Ok(Some(update)) => update,
        Ok(None) => {
            if manual {
                let _ = progress.send("Hive is up to date.".into());
            }
            return Ok(None);
        }
        Err(e) if manual => return Err(format!("Could not check for updates. {e}")),
        Err(_) => return Ok(None),
    };
    if !can_install {
        let _ = progress.send(format!(
            "Hive {} is available. Install a release build to enable updates.",
            update.version
        ));
        return Ok(None);
    }
    let skip_file = app
        .path()
        .app_local_data_dir()
        .map_err(err)?
        .join("skipped-update");
    if skipped(&skip_file, &update.version, manual) {
        return Ok(None);
    }
    let choice = match offer(&app, &update).await {
        MessageDialogResult::Custom(choice) => choice,
        MessageDialogResult::Yes => UPDATE.into(),
        MessageDialogResult::No => SKIP.into(),
        _ => return Ok(None),
    };
    if choice == SKIP {
        fs::write(skip_file, update.version).map_err(err)?;
        return Ok(None);
    }
    if choice != UPDATE {
        return Ok(None);
    }
    let _ = progress.send("Downloading update…".into());
    let mut downloaded = 0;
    let mut last = 0;
    let on_chunk = |chunk: usize, total: Option<u64>| {
        downloaded += chunk as u64;
        if let Some(size) = total.filter(|size| *size > 0) {
            let percent = downloaded * 100 / size;
            if percent != last {
                last = percent;
                let _ = progress.send(format!("Downloading update… {percent}%"));
            }
        }
    };
    let version = update.version.clone();
    #[cfg(windows)]
    let bytes = update.download(on_chunk, || {}).await.map_err(err)?;
    #[cfg(not(windows))]
    update
        .download_and_install(on_chunk, || {
            let _ = progress.send("Installing update…".into());
        })
        .await
        .map_err(|e| format!("Could not install the update. {e}"))?;
    *ready = Some(ReadyUpdate {
        version: version.clone(),
        #[cfg(windows)]
        installer: (update, bytes),
    });
    Ok(Some(version))
}

#[tauri::command]
pub async fn restart_after_update(app: AppHandle) -> Result<(), String> {
    let ready = READY.lock().await;
    let _pending = ready.as_ref().ok_or("No update is ready.")?;
    if !app.state::<Runs>().0.lock().map_err(err)?.is_empty() {
        return Err("Wait for all agents to finish before restarting.".into());
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    if crate::dictation::active() {
        return Err("Finish dictation before restarting.".into());
    }
    #[cfg(windows)]
    {
        // Starting the Windows installer exits Hive immediately.
        let (update, bytes) = &_pending.installer;
        update.install(bytes).map_err(err)?;
    }
    #[cfg(not(windows))]
    app.request_restart();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skipping_only_suppresses_automatic_checks_for_that_version() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("skipped-update");
        assert!(!skipped(&path, "1.0.1", false));
        fs::write(&path, "1.0.1").unwrap();
        assert!(skipped(&path, "1.0.1", false));
        assert!(!skipped(&path, "1.0.1", true));
        assert!(!skipped(&path, "1.0.2", false));
    }
}
