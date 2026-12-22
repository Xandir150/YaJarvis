//! Tehdom говорит и спрашивает через колонку по подключению, которое Джарвис сам открыл к нему как к Home Assistant
//! (событие `tehdom_voice`, см. модуль `voice` плагина). Исполняют просьбы те же обработчики, что и запросы к мосту.

use super::{App, ha_bridge};
use axum::{Json, extract::State, http::StatusCode, response::Response};
use serde_json::{Value, json};
use std::time::Duration;

/// Дольше не ждём конца фразы: Tehdom достаточно знать, что она в очереди.
const SAY_WAIT: Duration = Duration::from_secs(12);
/// Сколько фраза ждёт конца разговора с Джарвисом.
const TALK_WAIT: Duration = Duration::from_secs(120);
/// Запас, чтобы ответ успел дойти, пока Tehdom его ждёт.
const REPLY_MARGIN: f64 = 1.0;

pub fn spawn(app: &App) {
    let weak = std::sync::Arc::downgrade(app);
    app.engine.rt.spawn(async move {
        loop {
            let Some(app) = weak.upgrade() else { return };
            let tools = app.engine.tools.clone();
            drop(app);
            let Ok(requests) = tools.ha_voice_wait().await else {
                // не подключён, перезапускается или плагин старше ядра
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            };
            if requests.is_empty() {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
            let Some(app) = weak.upgrade() else { return };
            for request in requests {
                let app = app.clone();
                tokio::spawn(async move {
                    let mut result = run(&app, &request).await;
                    log::info!("Tehdom: просьба «{}» — {}", action(&request), result["status"].as_str().unwrap_or(""));
                    result["request_id"] = request["request_id"].clone();
                    let answered = request["action"] == "ask" && result["status"] == "answered";
                    if let Err(e) = app.engine.tools.ha_voice_result(result).await {
                        log::info!("Tehdom: ответ на просьбу не отправлен: {e}");
                    } else if answered {
                        followup(&app, &request).await;
                    }
                });
            }
        }
    });
}

/// Сколько после отправленного ответа колонка ещё слушает продолжение, с.
const FOLLOWUP_S: f64 = 20.0;

/// Ответ уже ушёл в Tehdom; если человек доскажет мысль, слова уходят отдельным результатом `followup: true`
/// (Tehdom отдаёт их со следующим вопросом). Тихо: ничего не говорим и не играем.
async fn followup(app: &App, request: &Value) {
    use crate::station_stt::{Heard, ListenTiming};
    let secs = request["followup_seconds"].as_f64().filter(|s| s.is_finite()).unwrap_or(FOLLOWUP_S).clamp(0.0, 60.0);
    let Some(id) = request["request_id"].as_str().filter(|_| secs >= 1.0) else { return };
    let engine = app.engine.clone();
    let Ok(_turn) = app.ha_announce_lock.clone().try_lock_owned() else { return };
    if engine.mic.is_muted() || !engine.mic.online() || engine.talking() || engine.timers.is_ringing() {
        return;
    }
    let generation = engine.speech_generation();
    let timing = ListenTiming { max: Duration::from_secs_f64(secs), pause: Duration::from_secs(8) };
    if let Ok(Heard::Answer(text)) = engine.listen_answer("ru", timing, generation).await
        && !text.trim().is_empty()
    {
        log::info!("Tehdom: продолжение ответа получено");
        let result = json!({"request_id": id, "status": "answered", "answer": text, "followup": true});
        if let Err(e) = app.engine.tools.ha_voice_result(result).await {
            log::info!("Tehdom: продолжение не отправлено: {e}");
        }
    }
}

fn action(request: &Value) -> &'static str {
    match request["action"].as_str() {
        Some("say") => "сказать",
        Some("ask") => "спросить",
        _ => "неизвестная",
    }
}

async fn run(app: &App, request: &Value) -> Value {
    let limit = request["timeout_seconds"].as_f64().filter(|s| s.is_finite()).unwrap_or(20.0).clamp(2.0, 300.0);
    let limit = Duration::from_secs_f64(limit - REPLY_MARGIN);
    let mut args = json!({
        "text": request["text"].as_str().unwrap_or(""),
        "chime": request["chime"] == true,
        "respect_night": request["respect_night"] != false,
        "volume": request["volume"].as_i64(),
    });
    match request["action"].as_str() {
        Some("say") => {
            args["wait"] = true.into();
            let Ok(req) = serde_json::from_value(args) else { return failed("Неверная просьба") };
            // идёт разговор — фраза ждёт своей очереди, а не пропадает
            let app = app.clone();
            let job = tokio::spawn(async move {
                let until = tokio::time::Instant::now() + TALK_WAIT;
                while app.engine.actively_talking() && tokio::time::Instant::now() < until {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                say_result(read(ha_bridge::announce(State(app), Json(req)).await).await)
            });
            // не дождались: фраза в очереди и прозвучит сама
            match tokio::time::timeout(SAY_WAIT.min(limit), job).await {
                Ok(Ok(result)) => result,
                Ok(Err(_)) => failed("Колонка не справилась"),
                Err(_) => json!({"status": "spoken"}),
            }
        }
        Some("ask") => {
            // Tehdom присылает listen_seconds с карточки (раньше 20 с): ждать начала ответа не меньше 30 с,
            // человек может ответить не сразу. Явный start_timeout_s главнее.
            args["listen_seconds"] = request["listen_seconds"].as_f64().map(|s| s.max(30.0)).into();
            args["start_timeout_s"] = request["start_timeout_s"].as_f64().into();
            args["pause_seconds"] = request["pause_seconds"].as_f64().into();
            args["end_silence_s"] = request["end_silence_s"].as_f64().into();
            let Ok(req) = serde_json::from_value(args) else { return failed("Неверная просьба") };
            match tokio::time::timeout(limit, ha_bridge::listen(State(app.clone()), Json(req))).await {
                Ok(response) => ask_result(read(response).await),
                Err(_) => failed("Ответ не успел закончиться вовремя"),
            }
        }
        _ => failed("Колонка не знает такой просьбы"),
    }
}

async fn read(response: Response) -> (StatusCode, Value) {
    let code = response.status();
    let body = axum::body::to_bytes(response.into_body(), 64 << 10).await.unwrap_or_default();
    (code, serde_json::from_slice(&body).unwrap_or_default())
}

fn failed(why: &str) -> Value {
    json!({"status": "error", "error": why})
}

/// Общие исходы обоих обработчиков; `None` — просьба выполнена.
fn refused(code: StatusCode, body: &Value) -> Option<Value> {
    if body["skipped"] == "night_mode" {
        return Some(json!({"status": "night"}));
    }
    if body["busy"] == true {
        return Some(json!({"status": "busy"}));
    }
    if code != StatusCode::OK || body["ok"] != true {
        return Some(failed(body["error"].as_str().unwrap_or("Колонка не справилась")));
    }
    None
}

fn say_result((code, body): (StatusCode, Value)) -> Value {
    refused(code, &body).unwrap_or_else(|| json!({"status": "spoken"}))
}

fn ask_result((code, body): (StatusCode, Value)) -> Value {
    refused(code, &body).unwrap_or_else(|| {
        if body["answered"] == true {
            json!({"status": "answered", "answer": body["answer"]})
        } else {
            json!({"status": "silent"})
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handler_replies_become_statuses_of_the_contract() {
        let ok = StatusCode::OK;
        assert_eq!(say_result((ok, json!({"ok": true, "spoken_text": "х"}))), json!({"status": "spoken"}));
        assert_eq!(say_result((ok, json!({"ok": true, "skipped": "night_mode"}))), json!({"status": "night"}));
        assert_eq!(say_result((StatusCode::TOO_MANY_REQUESTS, json!({"ok": false, "busy": true}))), json!({"status": "busy"}));
        assert_eq!(say_result((StatusCode::BAD_REQUEST, json!({"error": "нет голоса"}))), json!({"status": "error", "error": "нет голоса"}));
        assert_eq!(ask_result((ok, json!({"ok": true, "answered": true, "answer": "Да."}))), json!({"status": "answered", "answer": "Да."}));
        assert_eq!(ask_result((ok, json!({"ok": true, "answered": false, "answer": ""}))), json!({"status": "silent"}));
        assert_eq!(ask_result((ok, json!({"ok": true, "answered": false, "skipped": "night_mode"}))), json!({"status": "night"}));
        let muted = json!({"ok": false, "mic": false, "error": "Микрофон колонки выключен"});
        assert_eq!(ask_result((ok, muted)), json!({"status": "error", "error": "Микрофон колонки выключен"}));
    }

    #[tokio::test]
    async fn requests_reach_the_bridge_handlers() {
        let (app, dir) = ha_bridge::tests::test_app(); // ночь круглые сутки, микрофона нет
        assert_eq!(run(&app, &json!({"action": "say", "text": "Готово"})).await["status"], "night");
        assert_eq!(run(&app, &json!({"action": "ask", "text": "Делаем?", "listen_seconds": 20})).await["status"], "night");
        // промолчанное объявление остаётся в «пропущенном», вопрос — нет
        let missed = app.engine.timers.missed_reply("что я пропустил", &app.store.with(|s| s.now())).unwrap();
        assert!(missed.contains("Готово") && !missed.contains("Делаем"), "{missed}");
        let loud = json!({"action": "ask", "text": "Делаем?", "respect_night": false, "timeout_seconds": 30});
        let v = run(&app, &loud).await;
        assert_eq!(v["status"], "error");
        assert!(v["error"].as_str().unwrap().contains("Микрофон"), "{v}");
        assert_eq!(run(&app, &json!({"action": "sing"})).await["status"], "error");
        let _ = std::fs::remove_dir_all(dir);
    }
}
