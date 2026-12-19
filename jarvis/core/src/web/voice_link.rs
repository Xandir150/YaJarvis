//! Tehdom говорит и спрашивает через колонку по подключению, которое Джарвис сам открыл к нему как к Home Assistant
//! (событие `tehdom_voice`, см. модуль `voice` плагина). Исполняют просьбы те же обработчики, что и запросы к мосту.

use super::{App, ha_bridge};
use axum::{Json, extract::State, http::StatusCode, response::Response};
use serde_json::{Value, json};
use std::time::Duration;

/// Дольше не ждём конца фразы: Tehdom достаточно знать, что она в очереди.
const SAY_WAIT: Duration = Duration::from_secs(12);
/// Как часто узнавать, готов ли Claude: вход в него выполняют и теряют в Tehdom.
const CLAUDE_CHECK: Duration = Duration::from_secs(120);
/// Сколько фраза ждёт конца разговора с Джарвисом.
const TALK_WAIT: Duration = Duration::from_secs(120);
/// Запас, чтобы ответ успел дойти, пока Tehdom его ждёт.
const REPLY_MARGIN: f64 = 1.0;

pub fn spawn(app: &App) {
    let weak = std::sync::Arc::downgrade(app);
    app.engine.rt.spawn(async move {
        let mut checked = None;
        loop {
            let Some(app) = weak.upgrade() else { return };
            let tools = app.engine.tools.clone();
            drop(app);
            if checked.is_none_or(|at: std::time::Instant| at.elapsed() > CLAUDE_CHECK) {
                checked = Some(std::time::Instant::now());
                // отдельно, чтобы проверка не задерживала просьбы «сказать» и «спросить»
                let tools = tools.clone();
                tokio::spawn(async move { tools.refresh_claude().await });
            }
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
                    if let Err(e) = app.engine.tools.ha_voice_result(result).await {
                        log::info!("Tehdom: ответ на просьбу не отправлен: {e}");
                    }
                });
            }
        }
    });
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
            // идёт разговор — фраза ждёт своей очереди: иначе ответ Claude, пришедший чуть раньше, пропал бы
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
            args["listen_seconds"] = request["listen_seconds"].as_f64().into();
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
    async fn claude_brain_needs_tehdom_and_its_tool_appears_only_when_ready() {
        let (app, dir) = ha_bridge::tests::test_app();
        let tools = &app.engine.tools;
        let has_tool = async || tools.definitions().await.iter().any(|d| d["name"] == "ask_claude");
        tools.refresh_claude().await;
        assert!(!has_tool().await, "без Tehdom инструмента нет");
        tools.claude_ready.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(has_tool().await);
        assert!(tools.call("ask_claude", r#"{"request":"выключи свет"}"#).await.contains("Tehdom"), "отказ словами, а не «принял»");

        let profile = crate::settings::Profile {
            mode: "classic".into(),
            engine: "classic".into(),
            llm_engine: "claude".into(),
            backend_model: "gpt-6-luna".into(),
            ..Default::default()
        };
        assert_eq!(profile.effective_llm_model(), "claude");
        let s = app.store.get();
        assert!(crate::engine::llm_missing(&app.engine.host, &s, &profile).contains("Tehdom"));
        assert!(crate::llm::ask(&app.engine.host, &s, &profile, "", "выключи свет", tools, vec![]).await.is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn requests_reach_the_bridge_handlers() {
        let (app, dir) = ha_bridge::tests::test_app(); // ночь круглые сутки, микрофона нет
        assert_eq!(run(&app, &json!({"action": "say", "text": "Готово"})).await["status"], "night");
        assert_eq!(run(&app, &json!({"action": "ask", "text": "Делаем?", "listen_seconds": 20})).await["status"], "night");
        let loud = json!({"action": "ask", "text": "Делаем?", "respect_night": false, "timeout_seconds": 30});
        let v = run(&app, &loud).await;
        assert_eq!(v["status"], "error");
        assert!(v["error"].as_str().unwrap().contains("Микрофон"), "{v}");
        assert_eq!(run(&app, &json!({"action": "sing"})).await["status"], "error");
        let _ = std::fs::remove_dir_all(dir);
    }
}
