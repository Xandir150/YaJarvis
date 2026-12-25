//! Yacoder: голосовая связь с кодерами (Claude Code, Codex).
//!
//! Колонка сама служит MCP-сервером (Streamable HTTP, `/api/coder/mcp`) с инструментами `voice_mode`, `say`, `ask`,
//! принимает хуки кодера (`/api/coder/hook`) и отдаёт установщик плагинов (`/api/coder/install.py`). Доступ только
//! по отдельному токену: он позволяет сказать и спросить, но не управлять колонкой и домом.
//!
//! Голосовой режим включает человек словами («общаемся через Джарвиса»). Пока он выключен, хуки ничего не делают.

use super::{App, bad, ha_bridge, reply};
use axum::{
    Json,
    body::Bytes,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf, sync::Mutex, time::Duration};

/// Начало текста, которым хук Stop просит агента спросить голосом. По нему же отличаем это продолжение от
/// сообщения человека (Codex подаёт причину как новый запрос).
const MARK: &str = "Yacoder:";
/// Начало ответа `ask`, когда человек ответил: по нему PostToolUse понимает, что разговор продолжается.
const ANSWERED: &str = "Ответ голосом:";
/// Как часто одной сессии можно напоминать о себе.
const NOTICE_GAP_S: i64 = 20;
/// Забытая сессия (кодер закрыли без SessionEnd) перестаёт помниться.
const SESSION_TTL_S: i64 = 48 * 3600;
const PROTOCOL: &str = "2025-06-18";

const INSTALLER: &str = include_str!("coder/install.py");
const SKILL: &str = include_str!("coder/SKILL.md");

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    /// Общение: вопросы, ответы, комментарии.
    Talk,
    /// Только уведомления: ответа не ждём.
    Notify,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Session {
    mode: Mode,
    /// Агент ещё должен отчитаться голосом (новый запрос или полученный ответ).
    owes: bool,
    /// Уже просили спросить, и агент с тех пор не говорил.
    nagged: bool,
    /// Говорил голосом после последнего запроса человека.
    spoke: bool,
    last_notice: i64,
    seen: i64,
}

type Map = BTreeMap<String, Session>;

/// Сессии с включённым голосовым режимом. Переживают перезапуск ядра.
pub struct Sessions {
    path: PathBuf,
    map: Mutex<Map>,
}

impl Sessions {
    pub fn load(data_dir: &std::path::Path) -> Sessions {
        let path = data_dir.join("yacoder.json");
        let map = std::fs::read(&path).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default();
        Sessions { path, map: Mutex::new(map) }
    }

    fn update<R>(&self, f: impl FnOnce(&mut Map) -> R) -> R {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        let before = serde_json::to_vec(&*map).unwrap_or_default();
        let out = f(&mut map);
        let after = serde_json::to_vec(&*map).unwrap_or_default();
        if before != after
            && let Err(e) = std::fs::write(&self.path, &after)
        {
            log::warn!("yacoder: не записал сессии: {e}");
        }
        out
    }

    fn clear(&self) {
        self.update(|m| m.clear());
    }
}

#[derive(Default, Debug)]
struct Outcome {
    /// Что вернуть хуку.
    response: Value,
    /// Что сказать на колонке.
    say: Option<String>,
}

fn client_name(client: &str) -> &'static str {
    if client == "codex" { "Кодекс" } else { "Клод" }
}

fn project(event: &Value) -> String {
    event["cwd"]
        .as_str()
        .and_then(|p| p.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next())
        .unwrap_or("")
        .chars()
        .take(60)
        .collect()
}

fn phrase(client: &str, event: &Value, what: &str) -> String {
    let project = project(event);
    if project.is_empty() {
        format!("{}: {what}.", client_name(client))
    } else {
        format!("{}, проект {project}: {what}.", client_name(client))
    }
}

fn context(event: &str, text: &str) -> Value {
    json!({"hookSpecificOutput": {"hookEventName": event, "additionalContext": text}})
}

/// Что делать по событию хука. Без звука и сети, чтобы проверять тестами.
fn on_hook(map: &mut Map, client: &str, event: &Value, now: i64) -> Outcome {
    let mut out = Outcome { response: json!({}), say: None };
    let name = event["hook_event_name"].as_str().unwrap_or("");
    let Some(id) = event["session_id"].as_str().filter(|s| !s.is_empty()) else { return out };
    let key = format!("{client}:{id}");
    map.retain(|_, s| now - s.seen < SESSION_TTL_S);

    if name == "PostToolUse" {
        let tool = event["tool_name"].as_str().unwrap_or("");
        if !tool.contains("yacoder") {
            return out;
        }
        match tool.rsplit("__").next().unwrap_or("") {
            "voice_mode" => {
                let mode = match event["tool_input"]["mode"].as_str() {
                    Some("talk") => Mode::Talk,
                    Some("notify") => Mode::Notify,
                    Some("off") => {
                        map.remove(&key);
                        return out;
                    }
                    _ => return out,
                };
                map.insert(key, Session { mode, owes: true, nagged: false, spoke: false, last_notice: 0, seen: now });
            }
            tool @ ("say" | "ask") => {
                if let Some(s) = map.get_mut(&key) {
                    s.seen = now;
                    s.spoke = true;
                    s.nagged = false;
                    if tool == "ask" {
                        s.owes = event["tool_response"].to_string().contains(ANSWERED);
                    }
                }
            }
            _ => {}
        }
        return out;
    }
    if name == "SessionEnd" {
        map.remove(&key);
        return out;
    }
    let Some(s) = map.get_mut(&key) else { return out };
    s.seen = now;
    let mut notice = |s: &mut Session, what: &str| {
        if now - s.last_notice >= NOTICE_GAP_S {
            s.last_notice = now;
            out.say = Some(phrase(client, event, what));
        }
    };
    match name {
        "UserPromptSubmit" => {
            if !event["prompt"].as_str().unwrap_or("").starts_with(MARK) {
                s.owes = true;
                s.nagged = false;
                s.spoke = false;
            }
            let text = match s.mode {
                Mode::Talk => "Yacoder: включён режим общения через Джарвиса. Вопросы и итог говори через ask; «хватит Джарвиса» выключает (voice_mode off).",
                Mode::Notify => "Yacoder: включены уведомления через Джарвиса. Когда закончишь или понадобится человек, скажи через say; «хватит Джарвиса» выключает (voice_mode off).",
            };
            out.response = context("UserPromptSubmit", text);
        }
        "Stop" => {
            // Ждёт свои фоновые задачи и ещё вернётся: человека не дёргаем.
            let waiting = event["background_tasks"].as_array().is_some_and(|t| t.iter().any(|t| t["status"] == "running"));
            if waiting {
                return out;
            }
            match s.mode {
                Mode::Talk if s.owes && !s.nagged => {
                    s.nagged = true;
                    out.response = json!({"decision": "block", "reason": format!(
                        "{MARK} режим общения через Джарвиса включён, а ты заканчиваешь молча. Вызови ask: одним предложением итог или то, что нужно от человека, и в конце «Есть комментарии?»."
                    )});
                }
                Mode::Talk if s.owes => {
                    s.owes = false;
                    notice(s, "закончил");
                }
                Mode::Notify if !s.spoke => {
                    s.spoke = true;
                    notice(s, "закончил");
                }
                _ => {}
            }
        }
        "Notification" => match event["notification_type"].as_str().unwrap_or("") {
            "permission_prompt" => notice(s, "жду разрешения"),
            "elicitation_dialog" | "agent_needs_input" => notice(s, "жду ответа"),
            _ => {}
        },
        "PermissionRequest" => notice(s, "жду разрешения"),
        "StopFailure" => {
            let why = event["error"].as_str().or_else(|| event["error_type"].as_str()).unwrap_or("");
            let what = if why.contains("rate_limit") || why.contains("billing") {
                "остановился, кончился лимит"
            } else {
                "остановился из-за ошибки"
            };
            notice(s, what);
        }
        _ => {}
    }
    out
}

/// Токен Yacoder из заголовка.
pub fn valid_token(app: &App, headers: &HeaderMap) -> bool {
    let Some(raw) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) else { return false };
    let Some(tok) = raw.strip_prefix("Bearer ").or_else(|| raw.strip_prefix("bearer ")) else { return false };
    let tok = tok.trim();
    let want = app.store.with(|s| s.coder_token.clone());
    !want.is_empty() && want.len() == tok.len() && want.bytes().zip(tok.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0
}

pub async fn require_token(State(app): State<App>, req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    if valid_token(&app, req.headers()) {
        return next.run(req).await;
    }
    reply(StatusCode::UNAUTHORIZED, json!({"error": "Нужен токен Yacoder"}))
}

async fn body(resp: Response) -> Value {
    let status = resp.status();
    let raw = axum::body::to_bytes(resp.into_body(), 64 << 10).await.unwrap_or_default();
    let mut v: Value = serde_json::from_slice(&raw).unwrap_or_else(|_| json!({}));
    if !status.is_success() && v.get("error").is_none() {
        v = json!({"error": format!("HTTP {status}")});
    }
    v
}

/// Произнести через обычное объявление: оно само соблюдает ночной режим, «не беспокоить» и помнит пропущенное.
async fn announce(app: &App, text: &str) -> Value {
    let Ok(req) = serde_json::from_value::<ha_bridge::AnnounceReq>(json!({"text": text, "wait": true})) else {
        return json!({"error": "не собрал запрос"});
    };
    body(ha_bridge::announce(State(app.clone()), Json(req)).await).await
}

async fn listen(app: &App, question: &str, seconds: f64) -> Value {
    let Ok(req) = serde_json::from_value::<ha_bridge::ListenReq>(json!({"text": question, "listen_seconds": seconds})) else {
        return json!({"error": "не собрал запрос"});
    };
    body(ha_bridge::listen(State(app.clone()), Json(req)).await).await
}

/// Повторить, пока колонка занята разговором или чужим объявлением.
async fn when_free<F, Fut>(tries: u32, f: F) -> Value
where
    F: Fn() -> Fut,
    Fut: Future<Output = Value>,
{
    let mut last = f().await;
    for _ in 1..tries {
        if last["busy"] != true {
            break;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
        last = f().await;
    }
    last
}

fn say_result(v: &Value) -> (String, bool) {
    match v["skipped"].as_str() {
        Some("night_mode") => return ("Не сказано: на колонке ночной режим. Напиши в чат.".into(), false),
        Some("do_not_disturb") => return ("Не сказано: на колонке «не беспокоить». Напиши в чат.".into(), false),
        _ => {}
    }
    if v["busy"] == true {
        return ("Не сказано: колонка занята. Напиши в чат.".into(), false);
    }
    match v["error"].as_str() {
        Some(e) => (format!("Не сказано: {e}"), true),
        None => ("Сказано.".into(), false),
    }
}

fn ask_result(v: &Value) -> (String, bool) {
    let silent = |why: &str| (format!("Без ответа: {why}. Напиши вопрос в чат и делай то, что можно без ответа."), false);
    match v["skipped"].as_str() {
        Some("night_mode") => return silent("на колонке ночной режим"),
        Some("do_not_disturb") => return silent("на колонке «не беспокоить»"),
        _ => {}
    }
    if v["answered"] == true {
        return (format!("{ANSWERED} {}", v["answer"].as_str().unwrap_or("")), false);
    }
    if v["busy"] == true {
        return silent("колонка занята");
    }
    if v["interrupted"] == true {
        return silent("вопрос прервали на колонке");
    }
    if v["mic"] == false {
        return silent("микрофон колонки выключен или не на связи");
    }
    match v["error"].as_str() {
        Some(e) => (format!("Без ответа: {e}. Напиши вопрос в чат."), true),
        None => silent("никто не ответил"),
    }
}

/// Правила поведения для агента: те же, что в скилле, без заголовка файла.
fn rules(mode: &str) -> String {
    if mode == "off" {
        return "Голосовой режим выключен. Больше не вызывай say и ask.".into();
    }
    let text = SKILL.splitn(3, "---").nth(2).unwrap_or(SKILL).trim();
    let which = if mode == "notify" { "уведомлений" } else { "общения" };
    format!("Включён режим {which}. Правила:\n\n{text}")
}

fn tools() -> Value {
    json!([
        {
            "name": "voice_mode",
            "description": "Голосовая связь с человеком через колонку Джарвис в этой сессии. Вызывай, только когда человек сам попросил: «общаемся через Джарвиса» — talk, «уведомляй меня через Джарвиса» — notify, «хватит Джарвиса» — off.",
            "inputSchema": {"type": "object", "properties": {"mode": {"type": "string", "enum": ["talk", "notify", "off"]}}, "required": ["mode"]}
        },
        {
            "name": "say",
            "description": "Сказать человеку короткую фразу на колонке, не дожидаясь ответа. Только в голосовом режиме.",
            "inputSchema": {"type": "object", "properties": {"text": {"type": "string", "description": "Короткая фраза по-русски, без кода, адресов и токенов"}}, "required": ["text"]}
        },
        {
            "name": "ask",
            "description": "Спросить человека через колонку и дождаться ответа голосом. Возвращает ответ текстом. Только в голосовом режиме.",
            "inputSchema": {"type": "object", "properties": {
                "question": {"type": "string", "description": "Один короткий вопрос по-русски, варианты словами"},
                "seconds": {"type": "number", "description": "Сколько ждать начала ответа, 10–120 (по умолчанию 30)"}
            }, "required": ["question"]}
        }
    ])
}

async fn call_tool(app: &App, name: &str, args: &Value) -> Result<(String, bool), String> {
    let text = |key: &str| {
        args[key].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| format!("Нужно поле {key}"))
    };
    match name {
        "voice_mode" => match text("mode")? {
            mode @ ("talk" | "notify" | "off") => Ok((rules(mode), false)),
            other => Err(format!("Неизвестный режим «{other}»")),
        },
        "say" => {
            let phrase = text("text")?;
            Ok(say_result(&when_free(12, || announce(app, phrase)).await))
        }
        "ask" => {
            let question = text("question")?;
            let seconds = args["seconds"].as_f64().unwrap_or(30.0).clamp(10.0, 120.0);
            Ok(ask_result(&when_free(12, || listen(app, question, seconds)).await))
        }
        other => Err(format!("Неизвестный инструмент «{other}»")),
    }
}

/// MCP поверх HTTP без потоков: каждый запрос получает один JSON-ответ.
pub async fn mcp(State(app): State<App>, raw: Bytes) -> Response {
    let Ok(req) = serde_json::from_slice::<Value>(&raw) else {
        return reply(StatusCode::BAD_REQUEST, json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}}));
    };
    // Уведомления и ответы клиента без id или без method ответа не требуют.
    let (Some(id), Some(method)) = (req.get("id"), req["method"].as_str()) else {
        return StatusCode::ACCEPTED.into_response();
    };
    let result = match method {
        "initialize" => json!({
            "protocolVersion": req["params"]["protocolVersion"].as_str().unwrap_or(PROTOCOL),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "yacoder", "version": crate::version()},
            "instructions": "Голосовая связь через Джарвиса. Пользуйся только после просьбы человека; начни с voice_mode."
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools()}),
        "tools/call" => {
            let name = req["params"]["name"].as_str().unwrap_or("");
            let (text, is_error) = match call_tool(&app, name, &req["params"]["arguments"]).await {
                Ok(v) => v,
                Err(e) => (e, true),
            };
            json!({"content": [{"type": "text", "text": text}], "isError": is_error})
        }
        _ => {
            return reply(StatusCode::OK, json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Method not found"}}));
        }
    };
    reply(StatusCode::OK, json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct HookQuery {
    client: String,
}

/// Хук отвечает сразу, а фраза звучит в фоне: кодер не должен ждать колонку.
pub async fn hook(State(app): State<App>, Query(q): Query<HookQuery>, raw: Bytes) -> Response {
    let Ok(event) = serde_json::from_slice::<Value>(&raw) else { return bad("Нужен JSON события") };
    let client = if q.client == "codex" { "codex" } else { "claude" };
    let now = app.store.with(|s| s.now()).timestamp().as_second();
    let out = app.coder.update(|map| on_hook(map, client, &event, now));
    if let Some(text) = out.say {
        let app = app.clone();
        tokio::spawn(async move {
            let v = when_free(6, || announce(&app, &text)).await;
            if let Some(e) = v["error"].as_str() {
                log::warn!("yacoder: не сказал: {e}");
            }
        });
    }
    reply(StatusCode::OK, out.response)
}

/// Адрес, по которому человек открыл панель: он же годится установщику. Только безопасные для команды знаки.
fn base_url(headers: &HeaderMap) -> Option<String> {
    let host = headers.get(header::HOST)?.to_str().ok()?;
    let ok = !host.is_empty() && host.len() <= 255 && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c));
    ok.then(|| format!("http://{host}"))
}

pub async fn installer(State(app): State<App>, headers: HeaderMap) -> Response {
    let Some(base) = base_url(&headers) else { return bad("Неверный адрес колонки") };
    let token = app.store.with(|s| s.coder_token.clone());
    let script = INSTALLER
        .replace("__BASE__", &json!(base).to_string())
        .replace("__TOKEN__", &json!(token).to_string())
        .replace("__VERSION__", &json!(crate::version()).to_string())
        .replace("__SKILL__", &json!(SKILL).to_string());
    ([(header::CONTENT_TYPE, "text/x-python; charset=utf-8")], script).into_response()
}

pub async fn info(State(app): State<App>) -> Json<Value> {
    let token = app.store.with(|s| s.coder_token.clone());
    Json(json!({"connected": !token.is_empty(), "tail": super::state::mask(&token)}))
}

/// Кнопка «Подключить»: заводит токен (если ещё нет) и отдаёт одну команду установки.
pub async fn connect(State(app): State<App>, headers: HeaderMap) -> Response {
    let Some(base) = base_url(&headers) else { return bad("Неверный адрес колонки") };
    let mut token = String::new();
    if let Err(e) = app.store.update(|s| -> std::io::Result<()> {
        if s.coder_token.is_empty() {
            s.coder_token = crate::settings::rand_hex(32);
        }
        token = s.coder_token.clone();
        Ok(())
    }) {
        return bad(e.to_string());
    }
    let command = format!("curl -fsS -H 'Authorization: Bearer {token}' {base}/api/coder/install.py | python3 -");
    reply(StatusCode::OK, json!({"ok": true, "command": command, "tail": super::state::mask(&token)}))
}

/// Отключить все кодеры: токен перестаёт действовать, режимы забываются.
pub async fn disconnect(State(app): State<App>) -> Response {
    if let Err(e) = app.store.update(|s| -> std::io::Result<()> {
        s.coder_token.clear();
        Ok(())
    }) {
        return bad(e.to_string());
    }
    app.coder.clear();
    super::ok()
}

#[cfg(test)]
#[path = "coder_tests.rs"]
mod tests;
