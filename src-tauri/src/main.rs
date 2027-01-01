#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod dictation;
mod images;
mod store;
mod terminal;
mod updater;

use agents::{AGENTS, Answer, Event, Output, Request};
use std::{collections::HashMap, sync::Mutex};
use store::{Library, Store, Turn, err};
use tauri::{AppHandle, Manager, State, ipc::Channel};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::{mpsc, oneshot};

struct Control {
    agent: agents::Agent,
    project: Option<String>,
    started: i64,
    stop: Option<oneshot::Sender<()>>,
    answers: mpsc::Sender<Answer>,
}

#[derive(Default)]
struct Runs(Mutex<HashMap<String, Control>>);

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[tauri::command]
async fn weekly_usage(
    app: AppHandle,
    agent: agents::Agent,
) -> Result<Option<agents::usage::Weekly>, String> {
    let cwd = app.path().app_cache_dir().map_err(err)?.join("catalog");
    agents::usage::read(agent, cwd).await
}

#[tauri::command]
async fn models(
    app: AppHandle,
    agent: agents::Agent,
) -> Result<Vec<agents::models::Model>, String> {
    let cwd = app.path().app_cache_dir().map_err(err)?.join("catalog");
    agents::models::list(agent, cwd).await
}

#[tauri::command]
async fn completions(
    app: AppHandle,
    store: State<'_, Store>,
    agent: agents::Agent,
    project: Option<String>,
    chat: Option<String>,
    skills_only: bool,
) -> Result<Vec<agents::completions::Entry>, String> {
    let cwd = if project.is_some() || chat.is_some() {
        store.directory(project.as_deref(), chat.as_deref().unwrap_or_default())?
    } else {
        let dir = app.path().app_cache_dir().map_err(err)?.join("catalog");
        std::fs::create_dir_all(&dir).map_err(err)?;
        dir
    };
    agents::completions::list(agent, cwd, skills_only).await
}

#[tauri::command]
fn copy_text(app: AppHandle, text: String) -> Result<(), String> {
    app.clipboard().write_text(text).map_err(err)
}

#[tauri::command]
fn installed() -> HashMap<&'static str, Option<std::path::PathBuf>> {
    AGENTS
        .into_iter()
        .map(|agent| (agent.key(), agent.path()))
        .collect()
}

#[tauri::command]
async fn library(store: State<'_, Store>, query: String) -> Result<Library, String> {
    store.library(query.trim())
}

#[tauri::command]
async fn discover_sessions(
    store: State<'_, Store>,
    runs: State<'_, Runs>,
    project: String,
    agent: agents::Agent,
) -> Result<(), String> {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
    let _slot = SLOTS.acquire().await.map_err(err)?;
    let cwd = store.directory(Some(&project), "")?;
    let mut sessions = agents::history::list(agent, cwd).await?;
    let first_active = runs
        .0
        .lock()
        .map_err(err)?
        .values()
        .filter(|r| r.agent == agent && r.project.as_ref() == Some(&project))
        .map(|r| r.started)
        .min();
    if let Some(started) = first_active {
        sessions.retain(|session| session.updated < started);
    }
    store.index_sessions(&project, agent, sessions)
}

async fn import_session(store: &Store, chat: &str) -> Result<(), String> {
    if let Some(saved) = store.pending(chat)? {
        let cwd = store.directory(Some(&saved.project), chat)?;
        let turns = agents::history::load(saved.agent, cwd, saved.remote_id).await?;
        store.import(chat, &turns)?;
    }
    Ok(())
}

#[tauri::command]
async fn fork_chat(
    store: State<'_, Store>,
    runs: State<'_, Runs>,
    chat: String,
) -> Result<store::Chat, String> {
    import_session(&store, &chat).await?;
    let source = {
        let active = runs.0.lock().map_err(err)?;
        if active.contains_key(&chat) {
            return Err("Wait for this turn to finish before forking.".into());
        }
        store.fork_source(&chat)?
    };
    let remote = if let Some(id) = &source.remote_id {
        let cwd = store.directory(source.project.as_deref(), &chat)?;
        agents::history::fork(source.agent, cwd, id).await?
    } else {
        None
    };
    store.fork_chat(&chat, source, remote)
}

#[tauri::command]
async fn history(store: State<'_, Store>, chat: String) -> Result<Vec<Turn>, String> {
    import_session(&store, &chat).await?;
    let turns = store.history(&chat)?;
    if turns.is_empty() {
        return Err("This chat is no longer available.".into());
    }
    Ok(turns)
}

#[derive(serde::Serialize)]
struct PickedProject {
    path: String,
    added: bool,
}

#[tauri::command]
async fn pick_project(
    app: AppHandle,
    store: State<'_, Store>,
) -> Result<Option<PickedProject>, String> {
    let Some(folder) = app
        .dialog()
        .file()
        .set_title("Choose a trusted project folder")
        .blocking_pick_folder()
    else {
        return Ok(None);
    };
    let path = dunce::canonicalize(folder.into_path().map_err(err)?)
        .map_err(err)?
        .to_string_lossy()
        .into_owned();
    let added = store.add_project(&path)?;
    Ok(Some(PickedProject { path, added }))
}

#[tauri::command]
fn remove_project(store: State<'_, Store>, path: String) -> Result<(), String> {
    store.remove_project(&path)
}

#[tauri::command]
async fn pick_files(app: AppHandle) -> Result<Vec<String>, String> {
    app.dialog()
        .file()
        .set_title("Reference local files")
        .blocking_pick_files()
        .unwrap_or_default()
        .into_iter()
        .map(|f| {
            f.into_path()
                .map(|p| p.to_string_lossy().into_owned())
                .map_err(err)
        })
        .collect()
}

#[tauri::command]
async fn open_folder(
    app: AppHandle,
    store: State<'_, Store>,
    project: Option<String>,
    chat: String,
) -> Result<(), String> {
    let directory = store.directory(project.as_deref(), &chat)?;
    app.opener()
        .open_path(directory.to_string_lossy(), None::<&str>)
        .map_err(err)
}

#[tauri::command]
async fn open_terminal(
    store: State<'_, Store>,
    project: Option<String>,
    chat: String,
) -> Result<(), String> {
    let directory = store.directory(project.as_deref(), &chat)?;
    terminal::open(&directory).map_err(|e| format!("Could not open a terminal. {e}"))
}

#[tauri::command]
async fn reveal_chat_file(
    app: AppHandle,
    store: State<'_, Store>,
    turn: String,
    path: String,
) -> Result<(), String> {
    let file = store.turn_path(&turn, &path)?;
    app.opener().reveal_item_in_dir(file).map_err(err)
}

#[tauri::command]
async fn open_link(app: AppHandle, url: String) -> Result<(), String> {
    let url = tauri::Url::parse(&url).map_err(err)?;
    if !matches!(url.scheme(), "https" | "http") {
        return Err("Only web links are supported.".into());
    }
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(err)
}

#[tauri::command]
async fn branch(store: State<'_, Store>, project: String) -> Result<Option<String>, String> {
    let directory = store.directory(Some(&project), "")?;
    let mut git = tokio::process::Command::new("git");
    #[cfg(windows)]
    git.creation_flags(CREATE_NO_WINDOW);
    let output = git
        .current_dir(directory)
        .args(["symbolic-ref", "--short", "HEAD"])
        .output()
        .await
        .map_err(err)?;
    Ok(output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string()))
}

#[tauri::command]
fn edit_chat(
    store: State<'_, Store>,
    runs: State<'_, Runs>,
    chat: String,
    action: String,
    title: String,
) -> Result<(), String> {
    if action == "delete" && runs.0.lock().map_err(err)?.contains_key(&chat) {
        return Err("Stop the agent before deleting this chat.".into());
    }
    store.edit(&chat, &action, &title)
}

#[tauri::command]
async fn send(
    store: State<'_, Store>,
    runs: State<'_, Runs>,
    request: Request,
    events: Channel<Event>,
) -> Result<Turn, String> {
    if request.prompt.trim().is_empty() {
        return Err("Enter a message.".into());
    }
    let (stop, stopped) = oneshot::channel();
    let (answers, replies) = mpsc::channel(4);
    {
        let mut active = runs.0.lock().map_err(err)?;
        if active.contains_key(&request.chat) {
            return Err("This chat is already running.".into());
        }
        active.insert(
            request.chat.clone(),
            Control {
                project: request.project.clone(),
                agent: request.agent,
                started: time::OffsetDateTime::now_utc().unix_timestamp(),
                stop: Some(stop),
                answers,
            },
        );
    }
    let chat_id = request.chat.clone();
    let result = async {
        let mut session = store.begin(&request)?;
        events.send(Event::Ready).map_err(err)?;
        let mut output = Output {
            blocks: vec![],
            channel: events,
        };
        let result = agents::run(&request, &mut session, &mut output, replies, stopped).await;
        let stopped = matches!(result, Ok(true));
        let error = result.err().or_else(|| {
            (!stopped && output.blocks.is_empty())
                .then(|| "The agent returned no response.".to_owned())
        });
        let turn = Turn {
            id: request.turn,
            replaces: request.replaces,
            prompt: request.prompt,
            badges: request.badges,
            files: request.files,
            blocks: output.blocks,
            error,
            stopped,
        };
        store.finish(&request.chat, &session, &turn)?;
        Ok(turn)
    }
    .await;
    runs.0.lock().map_err(err)?.remove(&chat_id);
    result
}

#[tauri::command]
fn stop(runs: State<'_, Runs>, chat: String) -> Result<(), String> {
    let mut active = runs.0.lock().map_err(err)?;
    let control = active.get_mut(&chat).ok_or("The agent is not running.")?;
    if let Some(stop) = control.stop.take() {
        let _ = stop.send(());
    }
    Ok(())
}

#[tauri::command]
fn answer(runs: State<'_, Runs>, chat: String, answer: Answer) -> Result<(), String> {
    let active = runs.0.lock().map_err(err)?;
    let control = active.get(&chat).ok_or("This chat has stopped.")?;
    control.answers.try_send(answer).map_err(err)
}

fn main() {
    tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol("chat-image", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(images::response(&app.state::<Store>(), request.uri()));
            });
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Runs::default())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            if let Some(menu) = app.menu() {
                for item in menu.items()? {
                    if let Some(edit) = item.as_submenu()
                        && edit.text()? == "Edit"
                    {
                        for action in edit.items()? {
                            if let Some(entry) = action.as_predefined_menuitem()
                                && matches!(entry.text()?.as_str(), "Select All" | "Select &All")
                            {
                                edit.remove(entry)?;
                                break;
                            }
                        }
                    }
                }
            }
            let store =
                Store::open(app.path().app_local_data_dir()?).map_err(std::io::Error::other)?;
            app.manage(store);
            Ok(())
        })
        .on_window_event(|window, event| {
            if matches!(event, tauri::WindowEvent::Destroyed) {
                #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                dictation::cancel();
                if let Ok(mut runs) = window.state::<Runs>().0.lock() {
                    runs.clear();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            dictation::audio::microphones,
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            dictation::dictation_ready,
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            dictation::dictate,
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            dictation::dictation_stop,
            updater::check_for_updates,
            updater::restart_after_update,
            installed,
            weekly_usage,
            models,
            completions,
            copy_text,
            library,
            discover_sessions,
            history,
            fork_chat,
            pick_project,
            remove_project,
            pick_files,
            open_folder,
            open_terminal,
            reveal_chat_file,
            open_link,
            branch,
            edit_chat,
            send,
            stop,
            answer
        ])
        .run(tauri::generate_context!())
        .expect("Unable to launch Hive");
}
