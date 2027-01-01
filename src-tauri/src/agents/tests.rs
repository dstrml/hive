use super::*;
use crate::store::{Badge, BadgeKind, Store, Turn};
use uuid::Uuid;

#[cfg(windows)]
#[test]
fn windows_prefers_native_binaries_and_skips_unix_shims() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    std::fs::write(dir.join("codex"), "").unwrap();
    assert!(find_binary(dir, "codex").is_none());
    std::fs::write(dir.join("codex.cmd"), "").unwrap();
    assert_eq!(find_binary(dir, "codex"), Some(dir.join("codex.cmd")));
    std::fs::write(dir.join("codex.exe"), "").unwrap();
    assert_eq!(find_binary(dir, "codex"), Some(dir.join("codex.exe")));
}

fn request(agent: Agent) -> Request {
    Request {
        replaces: None,
        chat: Uuid::new_v4().to_string(),
        turn: Uuid::new_v4().to_string(),
        agent,
        project: None,
        prompt: "hello".into(),
        system_prompt: None,
        badges: vec![],
        files: vec!["/tmp/a b".into()],
        model: "".into(),
        effort: "".into(),
        permission: Permission::Default,
    }
}

#[test]
fn claude_appends_a_temporary_prompt_without_changing_the_message() {
    let mut req = request(Agent::Claude);
    let session = Session {
        cwd: env::temp_dir(),
        remote_id: Some("saved".into()),
        context: String::new(),
    };
    let prompt = "Keep it short.\nUse plain language.";
    req.system_prompt = Some(prompt.into());
    let mut cmd = Command::new("claude");
    let file = claude::configure(&mut cmd, &req, &session)
        .unwrap()
        .unwrap();
    let mut args = cmd.as_std().get_args();
    assert!(args.any(|arg| arg == "--system-prompt-snapshot=off"));
    assert!(args.any(|arg| arg == "--append-system-prompt-file"));
    assert_eq!(args.next().unwrap(), file.path());
    assert_eq!(std::fs::read_to_string(file.path()).unwrap(), prompt);
    assert!(!req.text(&session).contains(prompt));
    let path = file.path().to_owned();
    drop(file);
    assert!(!path.exists());
}

#[test]
fn claude_passes_the_selected_permission_mode_on_start_and_resume() {
    for mode in [
        "default",
        "plan",
        "acceptEdits",
        "auto",
        "dontAsk",
        "bypassPermissions",
    ] {
        let mut req = request(Agent::Claude);
        req.permission = serde_json::from_value(json!(mode)).unwrap();
        for remote_id in [None, Some("saved".to_owned())] {
            let session = Session {
                cwd: env::temp_dir(),
                remote_id,
                context: String::new(),
            };
            let mut cmd = Command::new("claude");
            assert!(
                claude::configure(&mut cmd, &req, &session)
                    .unwrap()
                    .is_none()
            );
            let mut args = cmd.as_std().get_args();
            assert!(args.any(|arg| arg == "--permission-mode"));
            assert_eq!(args.next().unwrap(), mode);
        }
    }
}

async fn exchange(req: Request, script: &str, resume: Option<&str>, allow: bool) {
    let mut cmd = Command::new("sh");
    cmd.arg("-ec").arg(script);
    let mut session = Session {
        cwd: env::temp_dir(),
        remote_id: resume.map(str::to_owned),
        context: String::new(),
    };
    let (_stop, stopped) = oneshot::channel();
    let (replies, answers) = mpsc::channel(2);
    let channel = Channel::new(move |body| {
        let event = body.deserialize::<Value>().unwrap();
        if event["kind"] == "approval" {
            replies
                .try_send(Answer {
                    id: string(&event["id"]).into(),
                    allow,
                    text: "next".into(),
                })
                .unwrap();
        }
        Ok(())
    });
    let mut out = Output {
        blocks: vec![],
        channel,
    };
    let result = timeout(
        Duration::from_secs(4),
        run_process(cmd, &req, &mut session, &mut out, answers, stopped),
    )
    .await
    .unwrap();
    assert_eq!(result, Ok(false));
    assert_eq!(session.remote_id.as_deref(), Some("saved"));
    assert!(
        matches!(&out.blocks[..],[Block::Text{text}] if text.trim()=="Hello world"),
        "{:?}",
        out.blocks
    );
}

#[tokio::test]
async fn codex_sends_custom_instructions_separately_on_start_and_resume() {
    for resume in [None, Some("saved")] {
        let mut req = request(Agent::Codex);
        req.system_prompt = Some("Keep it short.".into());
        exchange(req, r#"
            read -r init
            echo '{"id":1,"result":{}}'
            read -r ready
            read -r thread
            case "$thread" in *'"developerInstructions":"Keep it short."'*) ;; *) exit 1;; esac
            echo '{"id":2,"result":{"thread":{"id":"saved"}}}'
            read -r turn
            case "$turn" in *'Keep it short.'*) exit 1;; *hive.questions*) ;; *) exit 1;; esac
            echo '{"method":"item/completed","params":{"item":{"type":"agentMessage","text":"Hello world"}}}'
            echo '{"method":"turn/completed","params":{"turn":{"status":"completed"}}}'
        "#, resume, false).await;
    }
}

#[tokio::test]
async fn acp_appends_system_instructions_when_supported() {
    let mut req = request(Agent::Opencode);
    req.system_prompt = Some("Keep it short.".into());
    exchange(req, r#"
        read -r init
        echo '{"id":1,"result":{"agentCapabilities":{"sessionCapabilities":{"systemPrompt":{}}}}}'
        read -r session
        case "$session" in *'"systemPrompt":'*'Keep it short.'*'"mode":"append"'*) ;; *) exit 1;; esac
        echo '{"id":2,"result":{"sessionId":"saved"}}'
        read -r prompt
        case "$prompt" in *'Keep it short.'*) exit 1;; esac
        echo '{"method":"session/update","params":{"sessionId":"saved","update":{"sessionUpdate":"agent_message_chunk","content":{"text":"Hello world"}}}}'
        echo '{"id":4,"result":{"stopReason":"end_turn"}}'
    "#, None, false).await;
}

#[tokio::test]
async fn acp_fallback_keeps_slash_commands_first() {
    let mut req = request(Agent::Antigravity);
    req.prompt = "/review".into();
    req.system_prompt = Some("Keep it short.".into());
    exchange(req, r#"
        read -r init
        echo '{"id":1,"result":{"agentCapabilities":{"sessionCapabilities":{"resume":{}}}}}'
        read -r session
        case "$session" in *systemPrompt*) exit 1;; esac
        echo '{"id":2,"result":{}}'
        read -r prompt
        case "$prompt" in *'"text":"/review'*'Keep it short.'*) ;; *) exit 1;; esac
        echo '{"method":"session/update","params":{"sessionId":"saved","update":{"sessionUpdate":"agent_message_chunk","content":{"text":"Hello world"}}}}'
        echo '{"id":4,"result":{"stopReason":"end_turn"}}'
    "#, Some("saved"), false).await;
}

#[tokio::test]
async fn codex_applies_permissions_to_new_and_resumed_threads_and_their_turns() {
    let workspace = ("workspace-write", "workspaceWrite");
    for (mode, (sandbox, policy_type), approval, reviewer) in [
        ("default", workspace, "on-request", "user"),
        ("plan", ("read-only", "readOnly"), "on-request", "user"),
        ("auto", workspace, "on-request", "auto_review"),
        ("dontAsk", workspace, "never", "user"),
        (
            "bypassPermissions",
            ("danger-full-access", "dangerFullAccess"),
            "never",
            "user",
        ),
    ] {
        for (resume, method) in [(None, "thread/start"), (Some("saved"), "thread/resume")] {
            let mut req = request(Agent::Codex);
            req.permission = serde_json::from_value(json!(mode)).unwrap();
            let script = format!(
                r#"
                read -r init
                echo '{{"id":1,"result":{{}}}}'
                read -r ready
                read -r thread
                case "$thread" in *'"method":"{method}"'*) ;; *) exit 1;; esac
                case "$thread" in *'"sandbox":"{sandbox}"'*) ;; *) exit 1;; esac
                echo '{{"id":2,"result":{{"thread":{{"id":"saved"}}}}}}'
                read -r turn
                case "$turn" in *'"sandboxPolicy":{{"type":"{policy_type}"}}'*) ;; *) exit 1;; esac
                for request in "$thread" "$turn"; do
                    case "$request" in *'"approvalPolicy":"{approval}"'*) ;; *) exit 1;; esac
                    case "$request" in *'"approvalsReviewer":"{reviewer}"'*) ;; *) exit 1;; esac
                done
                echo '{{"method":"item/completed","params":{{"item":{{"type":"agentMessage","text":"Hello world"}}}}}}'
                echo '{{"method":"turn/completed","params":{{"turn":{{"status":"completed"}}}}}}'
            "#
            );
            exchange(req, &script, resume, false).await;
        }
    }
}

#[tokio::test]
async fn codex_handles_early_delta_and_permission_denial() {
    exchange(request(Agent::Codex),r#"
        read -r init
        echo '{"id":1,"result":{}}'
        read -r ready
        read -r thread
        case "$thread" in *thread/start*) ;; *) exit 1;; esac
        echo '{"id":2,"result":{"thread":{"id":"saved"}}}'
        read -r prompt
        case "$prompt" in *'/tmp/a b'*) ;; *) exit 1;; esac
        echo '{"method":"item/agentMessage/delta","params":{"threadId":"saved","itemId":"x","delta":"Hello "}}'
        echo '{"id":3,"result":{"turn":{"id":"t"}}}'
        echo '{"method":"item/commandExecution/requestApproval","id":29,"params":{"command":"pwd"}}'
        read -r decision
        case "$decision" in *decline*) ;; *) exit 1;; esac
        echo '{"method":"turn/completed","params":{"threadId":"child","turn":{"status":"completed"}}}'
        echo '{"method":"item/agentMessage/delta","params":{"threadId":"saved","itemId":"x","delta":"world"}}'
        echo '{"method":"item/completed","params":{"item":{"type":"agentMessage","id":"x","text":"Hello world"}}}'
        echo '{"method":"turn/completed","params":{"threadId":"saved","turn":{"status":"completed"}}}'
    "#,None,false).await;
}

#[tokio::test]
async fn codex_enables_blocking_questions_in_default_mode() {
    exchange(request(Agent::Codex), r#"
        read -r init
        echo '{"id":1,"result":{}}'
        read -r ready
        read -r thread
        case "$thread" in *'"features.default_mode_request_user_input":true'*) ;; *) exit 1;; esac
        echo '{"id":2,"result":{"thread":{"id":"saved"}}}'
        read -r prompt
        echo '{"id":3,"result":{"turn":{"id":"one"}}}'
        echo '{"method":"item/tool/requestUserInput","id":17,"params":{"questions":[{"id":"layout","question":"Which layout?","options":[{"label":"next"}]}]}}'
        read -r answer
        case "$answer" in *'"layout":{"answers":["next"]}'*) ;; *) exit 1;; esac
        echo '{"method":"item/completed","params":{"item":{"type":"agentMessage","text":"Hello world"}}}'
        echo '{"method":"turn/completed","params":{"turn":{"status":"completed"}}}'
    "#,None,true).await;
}

#[tokio::test]
async fn codex_async_questions_pause_and_continue_with_the_picked_and_typed_answers() {
    let mut cmd = Command::new("sh");
    cmd.arg("-ec").arg(r#"
        read -r init
        echo '{"id":1,"result":{}}'
        read -r ready
        read -r thread
        case "$thread" in *thread/resume*'"features.default_mode_request_user_input":true'*) ;; *) exit 1;; esac
        echo '{"id":2,"result":{"thread":{"id":"saved"}}}'
        read -r prompt
        echo '{"id":3,"result":{"turn":{"id":"one"}}}'
        echo '{"method":"item/completed","params":{"threadId":"saved","item":{"type":"agentMessage","delivery":"async","text":"Checking files","questions":null}}}'
        for event in started completed; do
            printf '%s\n' '{"method":"item/'"$event"'","params":{"threadId":"saved","turnId":"one","item":{"id":"ask","type":"agentMessage","delivery":"async","text":"Which layout?\n- Compact\n- Full","questions":[{"title":"Which layout?","options":["Compact","Full"]},{"title":"What name?","options":null}]}}}'
        done
        read -r interrupt
        case "$interrupt" in *turn/interrupt*'"threadId":"saved"'*'"turnId":"one"'*) ;; *) exit 1;; esac
        echo '{"id":4,"result":{}}'
        echo '{"method":"turn/completed","params":{"threadId":"saved","turn":{"id":"one","status":"interrupted"}}}'
        read -r reply
        case "$reply" in *turn/start*Compact*Example*'"threadId":"saved"'*) ;; *) exit 1;; esac
        case "$reply" in *'/tmp/a b'*) exit 1;; esac
        echo '{"id":3,"result":{"turn":{"id":"two"}}}'
        echo '{"method":"item/completed","params":{"item":{"type":"agentMessage","text":"Done"}}}'
        echo '{"method":"turn/completed","params":{"turn":{"id":"two","status":"completed"}}}'
    "#);
    let mut session = Session {
        cwd: env::temp_dir(),
        remote_id: Some("saved".into()),
        context: String::new(),
    };
    let (replies, answers) = mpsc::channel(2);
    let (events, mut received) = mpsc::unbounded_channel();
    let mut out = Output {
        blocks: vec![],
        channel: Channel::new(move |body| {
            events.send(body.deserialize::<Value>().unwrap()).unwrap();
            Ok(())
        }),
    };
    let (_stop, stopped) = oneshot::channel();
    let req = request(Agent::Codex);
    let respond = async {
        for (title, options, answer) in [
            ("Which layout?", json!(["Compact", "Full"]), "Compact"),
            ("What name?", json!([]), "Example"),
        ] {
            let mut event = received.recv().await.unwrap();
            while event["kind"] != "approval" {
                event = received.recv().await.unwrap();
            }
            assert_eq!(event["question"], true);
            assert_eq!(event["title"], title);
            assert_eq!(event["options"], options);
            replies
                .send(Answer {
                    id: string(&event["id"]).to_owned(),
                    allow: true,
                    text: answer.into(),
                })
                .await
                .unwrap();
        }
    };
    timeout(Duration::from_secs(4), async {
        let (result, ()) = tokio::join!(
            run_process(cmd, &req, &mut session, &mut out, answers, stopped),
            respond
        );
        assert_eq!(result, Ok(false));
    })
    .await
    .unwrap();
    assert!(
        matches!(&out.blocks[..], [Block::Text { text }, Block::Tool { .. }, Block::Tool { .. }, Block::Text { text: end }] if text.trim() == "Checking files" && end.trim() == "Done")
    );
}

#[tokio::test]
async fn codex_search_updates_match_the_original_rows_in_the_stream_and_history() {
    let mut cmd = Command::new("sh");
    cmd.arg("-ec").arg(r#"
        read -r init
        echo '{"id":1,"result":{}}'
        read -r ready
        read -r thread
        echo '{"id":2,"result":{"thread":{"id":"saved"}}}'
        read -r prompt
        echo '{"id":3,"result":{"turn":{"id":"test"}}}'
        echo '{"method":"item/started","params":{"item":{"id":"a","type":"webSearch","query":""}}}'
        echo '{"method":"item/agentMessage/delta","params":{"itemId":"x","delta":"Reading"}}'
        echo '{"method":"item/started","params":{"item":{"id":"b","type":"webSearch","query":""}}}'
        echo '{"method":"item/completed","params":{"item":{"id":"b","type":"webSearch","action":{"type":"openPage","url":"https://example.com"}}}}'
        echo '{"method":"item/completed","params":{"item":{"id":"a","type":"webSearch","action":{"type":"search","queries":["one","two"]}}}}'
        echo '{"method":"item/started","params":{"item":{"id":"c","type":"webSearch","query":"keep this"}}}'
        echo '{"method":"item/completed","params":{"item":{"id":"c","type":"webSearch","query":""}}}'
        echo '{"method":"item/completed","params":{"item":{"id":"d","type":"webSearch","query":"completed only"}}}'
        echo '{"method":"item/started","params":{"item":{"id":"e","type":"webSearch","query":""}}}'
        echo '{"method":"turn/completed","params":{"turn":{"status":"completed","items":[{"id":"a","type":"webSearch","query":"one"},{"id":"e","type":"webSearch","query":"final only"}]}}}'
    "#);
    let mut session = Session {
        cwd: env::temp_dir(),
        remote_id: None,
        context: String::new(),
    };
    let (_stop, stopped) = oneshot::channel();
    let (_tx, answers) = mpsc::channel(1);
    let (events, mut received) = mpsc::unbounded_channel();
    let channel = Channel::new(move |body| {
        let event = body.deserialize::<Value>().unwrap();
        if event["kind"] == "toolUpdate" {
            events.send(event).unwrap();
        }
        Ok(())
    });
    let mut output = Output {
        blocks: vec![],
        channel,
    };
    let req = request(Agent::Codex);
    let outcome = timeout(
        Duration::from_secs(4),
        run_process(cmd, &req, &mut session, &mut output, answers, stopped),
    )
    .await
    .unwrap();
    assert_eq!(outcome, Ok(false));
    assert_eq!(output.blocks.len(), 6);
    for (index, detail) in [
        (2, "https://example.com"),
        (0, "one\ntwo"),
        (5, "final only"),
    ] {
        assert_eq!(
            received.try_recv().unwrap(),
            json!({"kind":"toolUpdate", "index":index, "detail":detail})
        );
        assert!(
            matches!(&output.blocks[index], Block::Tool { detail: saved, .. } if saved == detail)
        );
    }
    assert!(received.try_recv().is_err());
    assert!(matches!(&output.blocks[1], Block::Text { text } if text == "Reading"));
    assert!(matches!(&output.blocks[3], Block::Tool { detail, .. } if detail == "keep this"));
    assert!(matches!(&output.blocks[4], Block::Tool { detail, .. } if detail == "completed only"));
}

#[tokio::test]
async fn claude_deduplicates_final_message_and_answers_control_request() {
    exchange(request(Agent::Claude),r#"
        read -r init
        read -r message
        echo '{"type":"system","subtype":"init","session_id":"saved"}'
        echo '{"type":"control_request","request_id":"one","request":{"subtype":"can_use_tool","tool_name":"Read","input":{"file_path":"test"}}}'
        read -r decision
        case "$decision" in *updatedInput*) ;; *) exit 1;; esac
        echo '{"type":"stream_event","event":{"delta":{"type":"text_delta","text":"Hello world"}}}'
        echo '{"type":"assistant","message":{"content":[{"type":"text","text":"Hello world"}]}}'
        echo '{"type":"result","is_error":false,"result":"Hello world"}'
    "#,None,true).await;
}

#[tokio::test]
async fn acp_resumes_without_replaying_history_and_approves_once() {
    exchange(request(Agent::Antigravity),r#"
        read -r init
        echo '{"id":1,"result":{"agentCapabilities":{"sessionCapabilities":{"resume":{}}}}}'
        read -r session
        case "$session" in *session/resume*saved*) ;; *) exit 1;; esac
        echo '{"method":"session/update","params":{"sessionId":"saved","update":{"sessionUpdate":"agent_message_chunk","content":{"text":"old reply"}}}}'
        echo '{"id":2,"result":{}}'
        read -r prompt
        echo '{"method":"session/request_permission","id":17,"params":{"options":[{"kind":"allow_always","optionId":"all"},{"kind":"allow_once","optionId":"single"}],"toolCall":{"title":"read"}}}'
        read -r decision
        case "$decision" in *single*) ;; *) exit 1;; esac
        echo '{"method":"session/update","params":{"sessionId":"saved","update":{"sessionUpdate":"agent_message_chunk","content":{"text":"Hello world"}}}}'
        echo '{"id":4,"result":{"stopReason":"end_turn"}}'
    "#,Some("saved"),true).await;
}

#[tokio::test]
async fn stop_cancels_a_waiting_turn() {
    let mut cmd = Command::new("sh");
    cmd.arg("-ec").arg(r#"
        read -r init
        echo '{"id":1,"result":{}}'
        read -r session
        echo '{"id":2,"result":{"sessionId":"saved"}}'
        read -r prompt
        echo '{"method":"session/update","params":{"sessionId":"saved","update":{"sessionUpdate":"agent_message_chunk","content":{"text":"partial"}}}}'
        read -r cancel
    "#);
    let mut session = Session {
        cwd: env::temp_dir(),
        remote_id: None,
        context: String::new(),
    };
    let (stop, stopped) = oneshot::channel();
    let stop = std::sync::Mutex::new(Some(stop));
    let channel = Channel::new(move |_| {
        stop.lock().unwrap().take().unwrap().send(()).unwrap();
        Ok(())
    });
    let mut out = Output {
        blocks: vec![],
        channel,
    };
    let (_tx, answers) = mpsc::channel(1);
    let req = request(Agent::Opencode);
    let result = timeout(
        Duration::from_secs(3),
        run_process(cmd, &req, &mut session, &mut out, answers, stopped),
    )
    .await
    .unwrap();
    assert_eq!(result, Ok(true));
    assert_eq!(session.remote_id.as_deref(), Some("saved"));
}

#[test]
fn edited_requests_keep_command_syntax_and_mark_corrections_only_on_resume() {
    let mut req = request(Agent::Codex);
    let mut session = Session {
        cwd: env::temp_dir(),
        remote_id: None,
        context: String::new(),
    };
    req.replaces = Some("original".into());
    let original = req.text(&session);
    assert!(original.starts_with("hello"));
    session.remote_id = Some("saved".into());
    let revised = req.text(&session);
    assert!(revised.contains("revision"));
    assert!(revised.ends_with(&original));
    req.files.clear();
    req.prompt = "/review inspect tests".into();
    assert_eq!(req.text(&session), req.prompt);
    req.agent = Agent::Claude;
    req.prompt = "$project-skill x.rs".into();
    assert_eq!(req.text(&session), req.prompt);
}

#[test]
fn file_links_resolve_inside_the_originating_chat() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open(temp.path().join("Application Support")).unwrap();
    let req = request(Agent::Codex);
    let session = store.begin(&req).unwrap();
    let output = session.cwd.join("output");
    std::fs::create_dir(&output).unwrap();
    let file = output.join("sample.zip");
    std::fs::write(&file, b"sample").unwrap();
    let expected = file.canonicalize().unwrap();
    for path in ["./output/sample.zip", file.to_str().unwrap()] {
        assert_eq!(store.turn_path(&req.turn, path).unwrap(), expected);
    }
    let other = request(Agent::Codex);
    store.begin(&other).unwrap();
    assert!(
        store
            .turn_path(&other.turn, file.to_str().unwrap())
            .is_err()
    );
    assert!(store.turn_path(&req.turn, "./missing.zip").is_err());
}

#[test]
fn forks_copy_versions_and_continue_in_independent_sessions() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open(temp.path().into()).unwrap();
    let mut req = request(Agent::Codex);
    let original = req.chat.clone();
    let mut session = store.begin(&req).unwrap();
    let stale = store.fork_source(&original).unwrap();
    req.replaces = Some(req.turn.clone());
    req.turn = Uuid::new_v4().to_string();
    req.prompt = "$docs updated".into();
    req.badges.push(Badge {
        from: 0,
        to: 5,
        kind: BadgeKind::Skill,
    });
    store.begin(&req).unwrap();
    session.remote_id = Some("source".into());
    let mut reply = store.history(&original).unwrap().pop().unwrap();
    reply.blocks = vec![Block::Text {
        text: "latest reply".into(),
    }];
    reply.stopped = false;
    store.finish(&original, &session, &reply).unwrap();
    assert!(store.fork_chat(&original, stale, None).is_err());
    let fork = |remote| store.fork_chat(&original, store.fork_source(&original).unwrap(), remote);
    assert!(fork(Some("source".into())).is_err());
    let native = fork(Some("branch".into())).unwrap();
    let local = fork(None).unwrap();
    assert_eq!(store.library("").unwrap().chats.len(), 3);
    let copy = store.history(&native.id).unwrap();
    assert_eq!(copy.len(), 2);
    assert_ne!(copy[0].id, req.replaces.unwrap());
    assert_ne!(copy[1].id, req.turn);
    assert_eq!(copy[1].replaces.as_ref(), Some(&copy[0].id));
    assert_eq!(copy[1].files, req.files);
    assert_eq!(copy[1].badges, req.badges);
    assert_eq!(copy[1].blocks.len(), 1);
    let mut follow_up = request(Agent::Codex);
    follow_up.chat = native.id;
    let resumed = store.begin(&follow_up).unwrap();
    assert_eq!(resumed.remote_id.as_deref(), Some("branch"));
    assert!(resumed.context.is_empty());
    assert_eq!(store.history(&original).unwrap().len(), 2);
    assert_eq!(
        store.fork_source(&original).unwrap().remote_id,
        session.remote_id
    );
    store.edit(&original, "delete", "").unwrap();
    drop(store);

    let store = Store::open(temp.path().into()).unwrap();
    let mut follow_up = request(Agent::Codex);
    follow_up.chat = local.id;
    let mut fresh = store.begin(&follow_up).unwrap();
    assert_eq!(fresh.cwd, session.cwd);
    assert!(fresh.remote_id.is_none());
    assert!(fresh.context.contains("$docs updated"));
    assert!(fresh.context.contains("latest reply"));
    assert!(!fresh.context.contains("hello"));
    assert!(follow_up.text(&fresh).contains(&fresh.context));
    let latest = store.history(&follow_up.chat).unwrap().pop().unwrap();
    assert_eq!(latest.prompt, "hello");
    fresh.remote_id = Some("fresh".into());
    store.finish(&follow_up.chat, &fresh, &latest).unwrap();
    follow_up.turn = Uuid::new_v4().to_string();
    let resumed = store.begin(&follow_up).unwrap();
    assert!(resumed.context.is_empty());
    assert_eq!(resumed.remote_id.as_deref(), Some("fresh"));
}

#[test]
fn store_reopens_history_and_keeps_sessions_separate() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_path_buf();
    let mut req = request(Agent::Codex);
    req.prompt = "$docs hello".into();
    req.badges = vec![Badge {
        from: 0,
        to: 5,
        kind: BadgeKind::Skill,
    }];
    let store = Store::open(root.clone()).unwrap();
    let mut session = store.begin(&req).unwrap();
    assert!(store.history(&req.chat).unwrap()[0].stopped);
    session.remote_id = Some("saved".into());
    store
        .finish(
            &req.chat,
            &session,
            &Turn {
                id: req.turn.clone(),
                replaces: None,
                prompt: req.prompt.clone(),
                badges: req.badges.clone(),
                files: req.files.clone(),
                blocks: vec![Block::Text {
                    text: "answer".into(),
                }],
                error: None,
                stopped: false,
            },
        )
        .unwrap();
    drop(store);
    let store = Store::open(root).unwrap();
    let reopened = store.history(&req.chat).unwrap();
    assert!(!reopened[0].stopped);
    assert_eq!(reopened[0].files, req.files);
    assert_eq!(reopened[0].badges, req.badges);
    assert_eq!(reopened[0].prompt, "$docs hello");
    assert_eq!(store.library("ANSWER").unwrap().chats.len(), 1);
    req.turn = Uuid::new_v4().to_string();
    req.agent = Agent::Claude;
    assert!(store.begin(&req).is_err());
    req.agent = Agent::Codex;
    let resumed = store.begin(&req).unwrap();
    assert_eq!(resumed.cwd, session.cwd);
    assert_eq!(resumed.remote_id, session.remote_id);
    store.edit(&req.chat, "delete", "").unwrap();
    assert!(store.history(&req.chat).unwrap().is_empty());
    assert!(resumed.cwd.exists());
}

#[tokio::test]
async fn codex_sends_a_structured_skill_with_its_discovered_path() {
    let mut req = request(Agent::Codex);
    req.prompt = "Use $test-skill in this project".into();
    exchange(req,r#"
        read -r init
        echo '{"id":1,"result":{}}'
        read -r ready
        read -r lookup
        case "$lookup" in *skills/list*) ;; *) exit 1;; esac
        echo '{"id":5,"result":{"data":[{"skills":[{"name":"test-skill","path":"/demo/SKILL.md"}]}]}}'
        read -r thread
        echo '{"id":2,"result":{"thread":{"id":"saved"}}}'
        read -r turn
        case "$turn" in *'"/demo/SKILL.md"'*) ;; *) exit 1;; esac
        case "$turn" in *'"type":"skill"'*) ;; *) exit 1;; esac
        echo '{"id":3,"result":{"turn":{"id":"test"}}}'
        echo '{"method":"item/completed","params":{"item":{"type":"agentMessage","text":"Hello world"}}}'
        echo '{"method":"turn/completed","params":{"turn":{"status":"completed"}}}'
    "#,None,false).await;
}

#[tokio::test]
async fn codex_review_returns_the_report_as_the_reply() {
    let mut req = request(Agent::Codex);
    req.prompt = "/review inspect tests".into();
    req.files.clear();
    exchange(req,r#"
        read -r init
        echo '{"id":1,"result":{}}'
        read -r ready
        read -r thread
        echo '{"id":2,"result":{"thread":{"id":"saved"}}}'
        read -r review
        case "$review" in *review/start*'inspect tests'*) ;; *) exit 1;; esac
        echo '{"id":3,"result":{"turn":{"id":"test"}}}'
        echo '{"method":"item/completed","params":{"item":{"type":"exitedReviewMode","review":"Hello world"}}}'
        echo '{"method":"item/completed","params":{"item":{"type":"agentMessage","text":"Hello world"}}}'
        echo '{"method":"turn/completed","params":{"turn":{"status":"completed"}}}'
    "#,None,false).await;
}

#[tokio::test]
async fn claude_invokes_a_leading_skill_as_a_slash_command() {
    let mut req = request(Agent::Claude);
    req.prompt = "$project-skill x.rs".into();
    req.files.clear();
    exchange(req,r#"
        read -r init
        echo '{"type":"control_response","response":{"request_id":"init","subtype":"success","response":{"commands":[{"name":"project-skill","source":"project"}]}}}'
        read -r message
        case "$message" in *'"/project-skill x.rs"'*) ;; *) exit 1;; esac
        echo '{"type":"result","session_id":"saved","is_error":false,"result":"Hello world"}'
    "#,None,false).await;
}
