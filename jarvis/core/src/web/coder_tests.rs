use super::*;
use crate::web::ha_bridge::tests::test_app;

fn event(name: &str, extra: Value) -> Value {
    let mut e = json!({"hook_event_name": name, "session_id": "s1", "cwd": "/Users/x/Work/tehdom"});
    for (k, v) in extra.as_object().unwrap() {
        e[k] = v.clone();
    }
    e
}

fn tool(name: &str, input: Value, response: &str) -> Value {
    event("PostToolUse", json!({
        "tool_name": format!("mcp__plugin_yacoder_yacoder__{name}"),
        "tool_input": input,
        "tool_response": [{"type": "text", "text": response}],
    }))
}

fn stop() -> Value {
    event("Stop", json!({"stop_hook_active": false}))
}

#[test]
fn silent_until_the_person_turns_voice_on() {
    let mut map = Map::new();
    for e in [stop(), event("Notification", json!({"notification_type": "permission_prompt"})), event("PermissionRequest", json!({})), event("UserPromptSubmit", json!({"prompt": "привет"}))] {
        let out = on_hook(&mut map, "claude", &e, 100);
        assert_eq!(out.response, json!({}), "{e}");
        assert!(out.say.is_none(), "{e}");
    }
    assert!(map.is_empty());
}

#[test]
fn talk_mode_asks_the_agent_to_report_once_and_then_lets_it_stop() {
    let mut map = Map::new();
    on_hook(&mut map, "claude", &tool("voice_mode", json!({"mode": "talk"}), "ok"), 100);

    let first = on_hook(&mut map, "claude", &stop(), 101);
    assert_eq!(first.response["decision"], "block");
    assert!(first.response["reason"].as_str().unwrap().starts_with(MARK));

    // спросил, человек ответил: после работы над ответом снова должен отчитаться
    on_hook(&mut map, "claude", &tool("ask", json!({"question": "?"}), "Ответ голосом: да"), 102);
    assert_eq!(on_hook(&mut map, "claude", &stop(), 103).response["decision"], "block");

    // спросил, никто не ответил: дальше не держим
    on_hook(&mut map, "claude", &tool("ask", json!({"question": "?"}), "Без ответа: никто не ответил."), 104);
    let last = on_hook(&mut map, "claude", &stop(), 105);
    assert_eq!(last.response, json!({}));
    assert!(last.say.is_none());
}

#[test]
fn a_deaf_agent_is_not_blocked_twice_the_speaker_just_says_it_finished() {
    let mut map = Map::new();
    on_hook(&mut map, "codex", &tool("voice_mode", json!({"mode": "talk"}), "ok"), 100);
    assert_eq!(on_hook(&mut map, "codex", &stop(), 101).response["decision"], "block");
    // Codex подаёт причину как новый запрос: это не сообщение человека и круг не начинает
    on_hook(&mut map, "codex", &event("UserPromptSubmit", json!({"prompt": "Yacoder: режим включён"})), 102);
    let out = on_hook(&mut map, "codex", &stop(), 130);
    assert_eq!(out.response, json!({}));
    assert_eq!(out.say.as_deref(), Some("Кодекс, проект tehdom: закончил."));
}

#[test]
fn background_work_is_not_the_end() {
    let mut map = Map::new();
    on_hook(&mut map, "claude", &tool("voice_mode", json!({"mode": "talk"}), "ok"), 100);
    let out = on_hook(&mut map, "claude", &event("Stop", json!({"background_tasks": [{"status": "running"}]})), 101);
    assert_eq!(out.response, json!({}));
    assert!(out.say.is_none());
}

#[test]
fn notify_mode_speaks_without_blocking_and_not_twice() {
    let mut map = Map::new();
    on_hook(&mut map, "claude", &tool("voice_mode", json!({"mode": "notify"}), "ok"), 100);
    let done = on_hook(&mut map, "claude", &stop(), 200);
    assert_eq!(done.response, json!({}));
    assert_eq!(done.say.as_deref(), Some("Клод, проект tehdom: закончил."));
    assert!(on_hook(&mut map, "claude", &stop(), 300).say.is_none());

    on_hook(&mut map, "claude", &event("UserPromptSubmit", json!({"prompt": "ещё"})), 400);
    on_hook(&mut map, "claude", &tool("say", json!({"text": "готово"}), "Сказано."), 401);
    assert!(on_hook(&mut map, "claude", &stop(), 402).say.is_none(), "агент уже сказал сам");
}

#[test]
fn permission_waits_are_announced_but_not_in_a_burst() {
    let mut map = Map::new();
    on_hook(&mut map, "claude", &tool("voice_mode", json!({"mode": "notify"}), "ok"), 100);
    let ask = event("Notification", json!({"notification_type": "permission_prompt"}));
    assert_eq!(on_hook(&mut map, "claude", &ask, 200).say.as_deref(), Some("Клод, проект tehdom: жду разрешения."));
    assert!(on_hook(&mut map, "claude", &ask, 205).say.is_none());
    assert!(on_hook(&mut map, "claude", &ask, 200 + NOTICE_GAP_S).say.is_some());
    let limit = event("StopFailure", json!({"error": "rate_limit"}));
    assert_eq!(on_hook(&mut map, "claude", &limit, 300).say.as_deref(), Some("Клод, проект tehdom: остановился, кончился лимит."));
}

#[test]
fn off_session_end_and_age_forget_the_session() {
    let mut map = Map::new();
    let on = tool("voice_mode", json!({"mode": "talk"}), "ok");
    on_hook(&mut map, "claude", &on, 100);
    on_hook(&mut map, "claude", &tool("voice_mode", json!({"mode": "off"}), "ok"), 101);
    assert!(map.is_empty());
    on_hook(&mut map, "claude", &on, 102);
    on_hook(&mut map, "claude", &event("SessionEnd", json!({})), 103);
    assert!(map.is_empty());
    on_hook(&mut map, "claude", &on, 104);
    assert_eq!(on_hook(&mut map, "claude", &stop(), 104 + SESSION_TTL_S).response, json!({}));
    assert!(map.is_empty());
}

#[test]
fn sessions_survive_a_restart() {
    let dir = std::env::temp_dir().join(format!("yacoder-{}", crate::settings::rand_hex(6)));
    std::fs::create_dir_all(&dir).unwrap();
    Sessions::load(&dir).update(|m| on_hook(m, "claude", &tool("voice_mode", json!({"mode": "talk"}), "ok"), 100));
    let blocked = Sessions::load(&dir).update(|m| on_hook(m, "claude", &stop(), 101));
    assert_eq!(blocked.response["decision"], "block");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ask_result_tells_the_agent_what_happened() {
    assert_eq!(ask_result(&json!({"ok": true, "answered": true, "answer": "да"})).0, "Ответ голосом: да");
    for v in [json!({"ok": true, "answered": false}), json!({"ok": true, "skipped": "night_mode"}), json!({"ok": false, "busy": true}), json!({"ok": false, "mic": false})] {
        let (text, is_error) = ask_result(&v);
        assert!(text.starts_with("Без ответа") && !text.contains(ANSWERED) && !is_error, "{v}: {text}");
    }
    assert!(ask_result(&json!({"error": "сбой"})).1);
}

#[test]
fn rules_come_from_the_skill_without_its_header() {
    let text = rules("talk");
    assert!(text.contains("Есть комментарии?") && !text.contains("description:"), "{text}");
    assert!(rules("off").contains("выключен"));
}

/// Всё вместе через настоящий маршрутизатор. В тестовом приложении ночной режим круглые сутки: звука нет.
#[tokio::test]
async fn coder_token_reaches_only_coder_routes() {
    use axum::{body::Body, extract::ConnectInfo, http::Request};
    use std::net::SocketAddr;
    use tower::ServiceExt;

    let (app, dir) = test_app();
    app.store.update(|s| -> std::io::Result<()> { s.coder_token = "coder-token-123456".into(); Ok(()) }).unwrap();
    let router = crate::web::router(app.clone());
    let call = |method: &str, path: &str, token: &str, body: Value| {
        let mut req = Request::builder().method(method).uri(path).header("host", "192.168.1.50:8080");
        if !token.is_empty() {
            req = req.header("authorization", format!("Bearer {token}"));
        }
        let mut req = req.body(Body::from(body.to_string())).unwrap();
        req.extensions_mut().insert(ConnectInfo("192.168.1.9:5000".parse::<SocketAddr>().unwrap()));
        let router = router.clone();
        async move {
            let resp = router.oneshot(req).await.unwrap();
            let status = resp.status().as_u16();
            let raw = axum::body::to_bytes(resp.into_body(), 1 << 20).await.unwrap();
            (status, String::from_utf8_lossy(&raw).into_owned())
        }
    };
    let rpc = |method: &str, params: Value| json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});

    let (status, text) = call("POST", "/api/coder/mcp", "coder-token-123456", rpc("initialize", json!({"protocolVersion": "2025-03-26"}))).await;
    assert_eq!(status, 200, "{text}");
    assert!(text.contains("2025-03-26") && text.contains("yacoder"), "{text}");
    let (_, text) = call("POST", "/api/coder/mcp", "coder-token-123456", rpc("tools/list", json!({}))).await;
    for name in ["voice_mode", "say", "ask"] {
        assert!(text.contains(&format!("\"{name}\"")), "{text}");
    }
    let (_, text) = call("POST", "/api/coder/mcp", "coder-token-123456", rpc("tools/call", json!({"name": "ask", "arguments": {"question": "Выкатить?"}}))).await;
    assert!(text.contains("ночной режим"), "{text}");
    let (status, _) = call("POST", "/api/coder/mcp", "coder-token-123456", json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).await;
    assert_eq!(status, 202);
    let (status, _) = call("GET", "/api/coder/mcp", "coder-token-123456", Value::Null).await;
    assert_eq!(status, 405);

    let (status, text) = call("POST", "/api/coder/hook?client=codex", "coder-token-123456", stop()).await;
    assert_eq!((status, text.as_str()), (200, "{}"));

    let (status, script) = call("GET", "/api/coder/install.py", "coder-token-123456", Value::Null).await;
    assert_eq!(status, 200);
    assert!(script.contains("BASE = \"http://192.168.1.50:8080\"") && script.contains("coder-token-123456") && !script.contains("__SKILL__"), "{script}");

    // токен кодера не открывает мост и панель, токен моста не открывает кодер
    for (path, token) in [("/api/ha/ask", "coder-token-123456"), ("/api/ha/action", "coder-token-123456"), ("/api/coder/mcp", "bridge-secret-token-1234"), ("/api/coder/mcp", "")] {
        let (status, text) = call("POST", path, token, rpc("tools/list", json!({}))).await;
        assert!(matches!(status, 401 | 403), "{path} {token}: {status} {text}");
    }
    let (status, _) = call("GET", "/api/coder", "coder-token-123456", Value::Null).await;
    assert!(matches!(status, 401 | 428), "{status}");
    let _ = std::fs::remove_dir_all(dir);
}
