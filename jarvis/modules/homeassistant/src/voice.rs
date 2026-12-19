//! Голосовые просьбы Tehdom по тому же WebSocket: «сказать» и «спросить». Событие `tehdom_voice` ждёт здесь, пока его
//! заберёт ядро ([`Voice::wait`]), результат уходит командой `tehdom/voice_result`. Обратный адрес и токен не нужны.
//! Обычный Home Assistant таких событий не шлёт, и подписка на них ничего не меняет.

use super::*;
use std::collections::VecDeque;
use tokio::sync::{Notify, mpsc, oneshot};

pub(crate) const EVENT: &str = "tehdom_voice";
const RESULT: &str = "tehdom/voice_result";
/// Просьба Claude Code владельца, который работает рядом с Tehdom.
const CLAUDE_ASK: &str = "tehdom/claude_ask";
const CLAUDE_STATUS: &str = "tehdom/claude_status";
/// Предел Tehdom на одну просьбу, знаков.
const CLAUDE_TEXT: usize = 600;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
/// Сколько держать запрос ядра, пока просьб нет (меньше общего предела запроса к плагину — 25 с).
const HOLD: Duration = Duration::from_secs(20);
/// Больше одновременно не ждём: остальным сразу отвечаем «занято».
const QUEUE: usize = 4;
const STATUSES: [&str; 6] = ["spoken", "answered", "silent", "night", "busy", "error"];

/// Команда серверу; `reply` — кому отдать её `result`.
pub(crate) struct Command {
    pub msg: Value,
    pub reply: Option<oneshot::Sender<Value>>,
}

/// Что Tehdom ответил на команду Claude.
fn claude_error(reply: &Value) -> Option<String> {
    if reply["success"] == true {
        return None;
    }
    Some(match reply["error"]["code"].as_str().unwrap_or("") {
        "not_supported" => "Клод в Tehdom ещё не настроен.".into(),
        "busy" => "Клод ещё занят прошлой просьбой.".into(),
        "unauthorized" => "Клод не вошёл в аккаунт, или этой колонке нельзя его просить. Проверь страницу «Ассистенты» в Tehdom.".into(),
        "unknown_command" => "Этот сервер не умеет передавать просьбы Клоду.".into(),
        "invalid_format" => "Tehdom не принял такую просьбу.".into(),
        _ => "Не получилось получить ответ Клода.".into(),
    })
}

pub(crate) struct Voice {
    queue: Mutex<VecDeque<(Instant, Value)>>,
    arrived: Notify,
    out: mpsc::Sender<Command>,
}

impl Voice {
    pub fn new() -> (Arc<Self>, mpsc::Receiver<Command>) {
        let (out, rx) = mpsc::channel(16);
        (Arc::new(Self { queue: Mutex::default(), arrived: Notify::new(), out }), rx)
    }

    /// Просьба с сервера. `Some` — сразу отправить этот ответ: очередь полна.
    pub fn push(&self, data: Value) -> Option<Value> {
        let id = data["request_id"].as_str().filter(|id| !id.is_empty() && id.len() <= 64)?;
        let mut queue = self.queue.lock().unwrap();
        if queue.len() >= QUEUE {
            return Some(json!({"type": RESULT, "request_id": id, "status": "busy"}));
        }
        queue.push_back((Instant::now(), data));
        self.arrived.notify_one();
        None
    }

    /// Связь прервалась: ответить на старые просьбы уже некому.
    pub fn reset(&self) {
        self.queue.lock().unwrap().clear();
    }

    /// Отпустить ждущее ядро: подключение сменилось.
    pub fn close(&self) {
        self.reset();
        self.arrived.notify_one();
    }

    fn take(&self) -> Vec<Value> {
        self.queue
            .lock()
            .unwrap()
            .drain(..)
            .filter(|(at, data)| at.elapsed().as_secs_f64() < data["timeout_seconds"].as_f64().unwrap_or(20.0))
            .map(|(_, data)| data)
            .collect()
    }

    /// Просьбы, которые ядро ещё не видело; пока их нет, ждёт не дольше [`HOLD`].
    pub async fn wait(&self) -> Value {
        let arrived = self.arrived.notified();
        let ready = self.take();
        if !ready.is_empty() {
            return ready.into();
        }
        let _ = tokio::time::timeout(HOLD, arrived).await;
        self.take().into()
    }

    /// Результат просьбы от ядра.
    pub fn answer(&self, args: &Value) -> Result<Value, String> {
        let (Some(id), Some(status)) = (args["request_id"].as_str(), args["status"].as_str()) else {
            return Err("Неверный ответ на голосовую просьбу".into());
        };
        if !STATUSES.contains(&status) {
            return Err("Неверный ответ на голосовую просьбу".into());
        }
        let mut msg = json!({"type": RESULT, "request_id": id, "status": status});
        for key in ["answer", "error"] {
            if let Some(text) = args[key].as_str().filter(|t| !t.is_empty()) {
                msg[key] = text.into();
            }
        }
        self.out.try_send(Command { msg, reply: None }).map_err(|_| "Нет связи с сервером".to_string())?;
        Ok(true.into())
    }

    /// Можно ли сейчас просить Claude: контейнер есть, вход выполнен, дом подключён. Обычный Home Assistant ответит отказом.
    pub async fn claude_ready(&self) -> bool {
        let status = self.command(json!({"type": CLAUDE_STATUS}), COMMAND_TIMEOUT).await;
        status.is_ok_and(|v| v["result"]["available"] == true)
    }

    /// Просьба Claude. `background` — Tehdom примет её сразу, а ответ скажет сам; иначе ждём текст ответа.
    pub async fn claude_ask(&self, args: &Value) -> Result<Value, String> {
        let text: String = args["text"].as_str().unwrap_or("").trim().chars().take(CLAUDE_TEXT).collect();
        if text.is_empty() {
            return Err("Пустая просьба".into());
        }
        let mut msg = json!({"type": CLAUDE_ASK, "text": text, "session": session_key(args["session"].as_str().unwrap_or(""))});
        let timeout = if args["background"] == true {
            msg["reply"] = "speak".into();
            COMMAND_TIMEOUT
        } else {
            let seconds = args["timeout_seconds"].as_u64().unwrap_or(60).clamp(5, 115);
            msg["reply"] = "result".into();
            msg["timeout_seconds"] = seconds.into();
            Duration::from_secs(seconds + 3)
        };
        let reply = self.command(msg, timeout).await?;
        match claude_error(&reply) {
            None => Ok(reply["result"]["text"].as_str().unwrap_or("").trim().into()),
            Some(why) => Err(why),
        }
    }

    async fn command(&self, msg: Value, timeout: Duration) -> Result<Value, String> {
        let (reply, answer) = oneshot::channel();
        self.out.try_send(Command { msg, reply: Some(reply) }).map_err(|_| "Нет связи с Tehdom.".to_string())?;
        tokio::time::timeout(timeout, answer)
            .await
            .map_err(|_| "Клод не ответил вовремя.".to_string())?
            .map_err(|_| "Связь с Tehdom прервалась.".to_string())
    }
}

/// Ключ разговора для Tehdom: до 32 знаков `a-z 0-9 - _`.
fn session_key(raw: &str) -> String {
    raw.to_ascii_lowercase().chars().filter(|c| matches!(c, 'a'..='z' | '0'..='9' | '-' | '_')).take(32).collect()
}
