//! Голосовые просьбы Tehdom по тому же WebSocket: «сказать» и «спросить». Событие `tehdom_voice` ждёт здесь, пока его
//! заберёт ядро ([`Voice::wait`]), результат уходит командой `tehdom/voice_result`. Обратный адрес и токен не нужны.
//! Обычный Home Assistant таких событий не шлёт, и подписка на них ничего не меняет.

use super::*;
use std::collections::VecDeque;
use tokio::sync::{Notify, mpsc};

pub(crate) const EVENT: &str = "tehdom_voice";
const RESULT: &str = "tehdom/voice_result";
/// Сколько держать запрос ядра, пока просьб нет (меньше общего предела запроса к плагину — 25 с).
const HOLD: Duration = Duration::from_secs(20);
/// Больше одновременно не ждём: остальным сразу отвечаем «занято».
const QUEUE: usize = 4;
const STATUSES: [&str; 6] = ["spoken", "answered", "silent", "night", "busy", "error"];

pub(crate) struct Voice {
    queue: Mutex<VecDeque<(Instant, Value)>>,
    arrived: Notify,
    out: mpsc::Sender<Value>,
}

impl Voice {
    pub fn new() -> (Arc<Self>, mpsc::Receiver<Value>) {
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
        if args["followup"] == true {
            // слова после ответа: Tehdom отдаёт их со следующим вопросом
            msg["followup"] = true.into();
        }
        self.out.try_send(msg).map_err(|_| "Нет связи с сервером".to_string())?;
        Ok(true.into())
    }
}
