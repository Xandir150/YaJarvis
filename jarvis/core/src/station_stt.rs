//! «Распознавание станции»: речь в текст тем же облачным распознаванием Яндекса (ASR на uniproxy), которым пользуется
//! штатная Алиса. Без ключей и подключений: колонка и так ходит на `uniproxy.alice.yandex.net`.
//!
//! Обмен (JSON по WebSocket, бинарные кадры — звук):
//!   → `{"event":{"header":{"namespace":"ASR","name":"Recognize","messageId":ID,"streamId":1},"payload":{"lang","topic",
//!     "format":"audio/x-pcm;bit=16;rate=16000","punctuation":true,"advancedASROptions":{"partial_results":true}}}}`
//!   → бинарные кадры: 4 байта номера потока (big-endian, 1) + PCM s16le 16 кГц моно
//!   → `{"streamcontrol":{"messageId","streamId":1,"action":0,"reason":0}}` — звук закончился
//!   ← `{"directive":{"header":{"namespace":"ASR","name":"Result"},"payload":{"recognition":[{"normalized":"…"}],"endOfUtt":true,
//!     "responseCode":"OK"}}}`; промежуточные результаты идут с `endOfUtt:false`.
//! Ошибка (например, неизвестная модель) приходит как `System.EventException`.
//!
//! Модель `quasar-general` — та, что указана в конфиге станции (`shortRecognizerModel`); она лучше `general` на коротких командах
//! (у `general` в начале фразы появляется «алиса»). Целая реплика уходит быстрее реального времени: 20 секунд речи
//! распознаются примерно за 3 секунды.

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

pub const ID: &str = "station";
pub const RATE: usize = 16000;

const TOPIC: &str = "quasar-general";
const FORMAT: &str = "audio/x-pcm;bit=16;rate=16000";
const STREAM_ID: u32 = 1;
/// Кадр звука: 100 мс.
const FRAME_BYTES: usize = RATE / 10 * 2;
/// Дольше одной реплики Алиса не слушает; защита от случайно огромного звука.
const MAX_SECONDS: usize = 120;
/// Сколько ждать итог после конца звука.
const RESULT_TIMEOUT: Duration = Duration::from_secs(20);

fn lang_tag(language: &str) -> &'static str {
    match language.trim().to_ascii_lowercase().split(['-', '_']).next().unwrap_or("") {
        "en" => "en-US",
        "tr" => "tr-TR",
        "uk" => "uk-UA",
        "kk" => "kk-KZ",
        _ => "ru-RU",
    }
}

fn recognize_event(message_id: &str, lang: &str) -> String {
    json!({"event": {
        "header": {"namespace": "ASR", "name": "Recognize", "messageId": message_id, "streamId": STREAM_ID},
        "payload": {
            "lang": lang,
            "topic": TOPIC,
            "format": FORMAT,
            "punctuation": true,
            // без промежуточных результатов сервер на длинных репликах возвращает пустой итог
            "advancedASROptions": {"partial_results": true},
        },
    }})
    .to_string()
}

fn end_event() -> String {
    json!({"streamcontrol": {"messageId": crate::station_tts::message_id(), "streamId": STREAM_ID, "action": 0, "reason": 0}}).to_string()
}

/// Что сервер сообщил текстовым кадром.
#[derive(Debug, PartialEq)]
enum Note {
    /// Итог распознавания (`endOfUtt`): лучшая гипотеза (может быть пустой — тишина).
    Final(String),
    /// Промежуточный результат: что расслышано к этому моменту (меняется, пока человек говорит).
    Partial(String),
    /// Не относящееся к делу.
    Other,
    Error(String),
}

fn parse_note(text: &str) -> Note {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Note::Other };
    let Some(d) = v.get("directive") else { return Note::Other };
    match d["header"]["name"].as_str() {
        Some("Result") => {
            let p = &d["payload"];
            match p["responseCode"].as_str() {
                Some("OK") | None => {}
                Some(code) => return Note::Error(format!("код {code}")),
            }
            let best = p["recognition"][0]["normalized"].as_str().unwrap_or("").trim().to_string();
            if p["endOfUtt"].as_bool() == Some(true) { Note::Final(best) } else { Note::Partial(best) }
        }
        Some("EventException") | Some("Error") => {
            Note::Error(d["payload"]["error"]["message"].as_str().unwrap_or("ошибка распознавания").to_string())
        }
        _ => Note::Other,
    }
}

fn friendly_error(raw: &str) -> String {
    if raw.contains("Unknown asr backend") {
        return "Яндекс не знает такую модель распознавания".to_string();
    }
    let clipped: String = raw.chars().take(200).collect();
    format!("Распознавание Яндекса отклонило запрос: {clipped}")
}

/// Реплика (PCM s16le 16 кГц моно) → текст на настоящем сервере; нужна живой проверке.
#[cfg(test)]
async fn transcribe(pcm: &[i16], language: &str) -> Result<String, String> {
    transcribe_at(crate::station_tts::URL, pcm, language, RESULT_TIMEOUT).await
}

async fn transcribe_at(url: &str, pcm: &[i16], language: &str, result_timeout: Duration) -> Result<String, String> {
    if pcm.is_empty() {
        return Ok(String::new());
    }
    if pcm.len() > RATE * MAX_SECONDS {
        return Err("Реплика слишком длинная для распознавания".into());
    }
    let fix = |e: String| e.replace("синтезом", "распознаванием");
    let (ws, pooled) = crate::station_tts::connect_pooled(url).await.map_err(fix)?;
    let first = transcribe_on(ws, pcm, language, result_timeout).await;
    match first {
        // прогретое соединение могло закрыться на стороне сервера: один раз повторяем на новом
        Err(_) if pooled => {
            let ws = crate::station_tts::connect(url).await.map_err(fix)?;
            transcribe_on(ws, pcm, language, result_timeout).await
        }
        other => other,
    }
}

async fn transcribe_on(
    mut ws: tokio_tungstenite::WebSocketStream<reqwest::Upgraded>,
    pcm: &[i16],
    language: &str,
    result_timeout: Duration,
) -> Result<String, String> {
    let closed = || "Распознавание Яндекса закрыло соединение".to_string();
    ws.send(Message::text(recognize_event(&crate::station_tts::message_id(), lang_tag(language))))
        .await
        .map_err(|_| closed())?;
    let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
    for chunk in bytes.chunks(FRAME_BYTES) {
        let mut frame = STREAM_ID.to_be_bytes().to_vec();
        frame.extend_from_slice(chunk);
        ws.send(Message::binary(frame)).await.map_err(|_| closed())?;
    }
    ws.send(Message::text(end_event())).await.map_err(|_| closed())?;
    crate::lat::mark("STT: аудио отправлено");
    loop {
        let next = tokio::time::timeout(result_timeout, ws.next())
            .await
            .map_err(|_| "Распознавание Яндекса не ответило вовремя".to_string())?;
        match next {
            Some(Ok(Message::Text(t))) => match parse_note(t.as_str()) {
                Note::Final(text) => {
                    let _ = ws.close(None).await;
                    return Ok(text);
                }
                Note::Error(raw) => return Err(friendly_error(&raw)),
                Note::Partial(_) | Note::Other => {}
            },
            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return Err(closed()),
            Some(Ok(_)) => {}
        }
    }
}

/// Паузы, по которым быстрая фраза считается сказанной или несбывшейся.
#[derive(Clone, Copy)]
pub(crate) struct SpotTiming {
    /// Расслышанное равно фразе и не меняется столько времени — фраза сказана.
    pub hold: Duration,
    /// То же, когда есть фраза длиннее с тем же началом («включи свет» и «включи свет на кухне»).
    pub hold_longer: Duration,
    /// Расслышанное уже не станет ни одной фразой и держится столько времени — отказ, не дожидаясь конца речи.
    pub doomed: Duration,
}

impl Default for SpotTiming {
    fn default() -> Self {
        Self { hold: Duration::from_millis(450), hold_longer: Duration::from_millis(800), doomed: Duration::from_millis(400) }
    }
}

/// Кадр звука для потокового распознавания: 50 мс (задержка не больше кадра).
const SPOT_FRAME_BYTES: usize = RATE / 20 * 2;

/// Быстрые фразы через распознавание Яндекса: звук с микрофона идёт на сервер по мере поступления, промежуточные
/// результаты сверяются со списком фраз. `Ok(Some(фраза))` — сказана фраза из списка; `Ok(None)` — сказано другое,
/// тишина или вышло время. Канал закрыт (разговор ушёл к ИИ) — сеанс тихо заканчивается.
pub(crate) async fn spot_phrase(
    rx: tokio::sync::mpsc::Receiver<Vec<i16>>,
    phrases: &[String],
    language: &str,
    window: Duration,
) -> Result<Option<String>, String> {
    spot_phrase_at(crate::station_tts::URL, rx, phrases, language, window, SpotTiming::default()).await
}

async fn sleep_until_opt(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

async fn spot_phrase_at(
    url: &str,
    mut rx: tokio::sync::mpsc::Receiver<Vec<i16>>,
    phrases: &[String],
    language: &str,
    window: Duration,
    timing: SpotTiming,
) -> Result<Option<String>, String> {
    use crate::phrasespot::{Verdict, has_longer, judge};
    let deadline = tokio::time::Instant::now() + window;
    let mut ws = crate::station_tts::connect(url).await.map_err(|e| e.replace("синтезом", "распознаванием"))?;
    let closed = || "Распознавание Яндекса закрыло соединение".to_string();
    ws.send(Message::text(recognize_event(&crate::station_tts::message_id(), lang_tag(language))))
        .await
        .map_err(|_| closed())?;
    let mut pending: Vec<u8> = Vec::with_capacity(SPOT_FRAME_BYTES * 2);
    // (фраза из списка, расслышанный текст, с какого момента он не меняется)
    let mut candidate: Option<(String, String, tokio::time::Instant)> = None;
    let mut doomed: Option<(String, tokio::time::Instant)> = None;
    loop {
        let hit_at = candidate.as_ref().map(|(phrase, _, since)| {
            *since + if has_longer(phrase, phrases) { timing.hold_longer } else { timing.hold }
        });
        let doomed_at = doomed.as_ref().map(|(_, since)| *since + timing.doomed);
        tokio::select! {
            pcm = rx.recv() => {
                let Some(pcm) = pcm else {
                    let _ = ws.close(None).await;
                    return Ok(None);
                };
                pending.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
                while pending.len() >= SPOT_FRAME_BYTES {
                    let mut frame = STREAM_ID.to_be_bytes().to_vec();
                    frame.extend(pending.drain(..SPOT_FRAME_BYTES));
                    ws.send(Message::binary(frame)).await.map_err(|_| closed())?;
                }
            }
            _ = tokio::time::sleep_until(deadline) => {
                let _ = ws.close(None).await;
                return Ok(None);
            }
            _ = sleep_until_opt(hit_at) => {
                let _ = ws.close(None).await;
                return Ok(candidate.map(|(phrase, _, _)| phrase));
            }
            _ = sleep_until_opt(doomed_at) => {
                let _ = ws.close(None).await;
                let heard = doomed.map(|(text, _)| text).unwrap_or_default();
                log::info!("быстрые фразы: «{heard}» не начало ни одной фразы");
                return Ok(None);
            }
            msg = ws.next() => match msg {
                Some(Ok(Message::Text(t))) => match parse_note(t.as_str()) {
                    Note::Partial(text) => match judge(&text, phrases) {
                        Verdict::Hit(phrase) => {
                            doomed = None;
                            if candidate.as_ref().is_none_or(|(_, prev, _)| *prev != text) {
                                candidate = Some((phrase, text, tokio::time::Instant::now()));
                            }
                        }
                        Verdict::Maybe => {
                            candidate = None;
                            doomed = None;
                        }
                        Verdict::No => {
                            candidate = None;
                            if doomed.as_ref().is_none_or(|(prev, _)| *prev != text) {
                                doomed = Some((text, tokio::time::Instant::now()));
                            }
                        }
                    },
                    Note::Final(text) => {
                        let _ = ws.close(None).await;
                        return Ok(match judge(&text, phrases) {
                            Verdict::Hit(phrase) => Some(phrase),
                            _ => {
                                if !text.is_empty() {
                                    crate::lat::mark("быстрые фразы: итог потокового ASR");
                                    log::info!("быстрые фразы: «{text}» не фраза из сценариев");
                                }
                                None
                            }
                        });
                    }
                    Note::Error(raw) => return Err(friendly_error(&raw)),
                    Note::Other => {}
                },
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return Err(closed()),
                Some(Ok(_)) => {}
            }
        }
    }
}

/// Сколько слушать ответ на вопрос.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ListenTiming {
    /// Сколько ждать, пока человек начнёт отвечать. Начатый ответ не обрывается (не дольше [`ANSWER_LIMIT`] сверх этого).
    pub max: Duration,
    /// Человек начал отвечать и замолчал на столько — ответ закончен.
    pub pause: Duration,
}

/// Чем кончилось прослушивание.
#[derive(Debug, PartialEq)]
pub(crate) enum Heard {
    Answer(String),
    Silence,
    /// Звук перестал поступать: прослушивание остановили.
    Cancelled,
}

/// Предел самого ответа.
const ANSWER_LIMIT: Duration = Duration::from_secs(60);
/// Сколько ждать итог (со знаками препинания) после того, как ответ закончен.
const ANSWER_RESULT_TIMEOUT: Duration = Duration::from_secs(3);
/// Сколько обрывов связи подряд терпим, пока человек не ответил.
const LISTEN_RETRIES: u32 = 2;

/// Свободный ответ человека → текст. Звук идёт на сервер по мере поступления. Сервер сам делит речь на реплики по
/// коротким паузам, поэтому после его итога слушаем дальше, пока тишина не продлится `pause`, и склеиваем сказанное.
pub(crate) async fn listen(
    rx: tokio::sync::mpsc::Receiver<Vec<i16>>,
    language: &str,
    timing: ListenTiming,
) -> Result<Heard, String> {
    listen_at(crate::station_tts::URL, rx, language, timing).await
}

async fn listen_at(
    url: &str,
    mut rx: tokio::sync::mpsc::Receiver<Vec<i16>>,
    language: &str,
    timing: ListenTiming,
) -> Result<Heard, String> {
    let deadline = tokio::time::Instant::now() + timing.max;
    let mut said: Vec<String> = Vec::new();
    // когда последний раз менялось расслышанное; None — человек ещё не говорил
    let mut changed: Option<tokio::time::Instant> = None;
    let mut failures = 0;
    loop {
        let end = answer_end(changed, deadline, timing.pause);
        if tokio::time::Instant::now() >= end {
            return Ok(heard(said));
        }
        let mut partial = String::new();
        let turn = tokio::select! {
            turn = listen_turn(url, &mut rx, language, timing.pause, deadline, &mut changed, &mut partial) => turn,
            // сервер не отвечает: прослушивание всё равно заканчивается вовремя
            _ = tokio::time::sleep_until(deadline + ANSWER_LIMIT + ANSWER_RESULT_TIMEOUT) => Ok(Turn::Finished(None)),
        };
        match turn {
            Ok(Turn::Cancelled) => return Ok(Heard::Cancelled),
            Ok(Turn::Utterance(text)) => {
                failures = 0;
                if text.is_empty() {
                    // тишина: сервер закрыл реплику, открываем следующую без спешки
                    tokio::time::sleep(Duration::from_millis(100)).await;
                } else {
                    said.push(text);
                }
            }
            Ok(Turn::Finished(text)) => {
                said.push(text.filter(|t| !t.is_empty()).unwrap_or(partial));
                return Ok(heard(said));
            }
            Err(e) => {
                // расслышанное до обрыва не теряем
                if !partial.is_empty() {
                    said.push(partial);
                }
                failures += 1;
                if failures > LISTEN_RETRIES {
                    return if said.is_empty() { Err(e) } else { Ok(heard(said)) };
                }
                log::info!("ответ на вопрос: {e}, переподключаюсь");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }
    }
}

/// Когда перестать слушать: молчит — в срок, заговорил — после паузы.
fn answer_end(changed: Option<tokio::time::Instant>, deadline: tokio::time::Instant, pause: Duration) -> tokio::time::Instant {
    changed.map_or(deadline, |at| (at + pause).min(deadline + ANSWER_LIMIT))
}

fn heard(said: Vec<String>) -> Heard {
    let text = said.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    if text.is_empty() { Heard::Silence } else { Heard::Answer(text) }
}

enum Turn {
    /// Сервер закончил реплику; человек может продолжить.
    Utterance(String),
    /// Ответ закончен (пауза или вышло время); итог сервера, если он успел.
    Finished(Option<String>),
    Cancelled,
}

/// Одна реплика на сервере.
async fn listen_turn(
    url: &str,
    rx: &mut tokio::sync::mpsc::Receiver<Vec<i16>>,
    language: &str,
    pause: Duration,
    deadline: tokio::time::Instant,
    changed: &mut Option<tokio::time::Instant>,
    partial: &mut String,
) -> Result<Turn, String> {
    let mut ws = crate::station_tts::connect(url).await.map_err(|e| e.replace("синтезом", "распознаванием").replace("Синтез", "Распознавание"))?;
    let closed = || "Распознавание Яндекса закрыло соединение".to_string();
    ws.send(Message::text(recognize_event(&crate::station_tts::message_id(), lang_tag(language))))
        .await
        .map_err(|_| closed())?;
    let mut pending: Vec<u8> = Vec::with_capacity(SPOT_FRAME_BYTES * 2);
    let mut finishing: Option<tokio::time::Instant> = None;
    loop {
        let until = match finishing {
            Some(at) => at,
            None => answer_end(*changed, deadline, pause),
        };
        tokio::select! {
            pcm = rx.recv() => {
                let Some(pcm) = pcm else {
                    let _ = ws.close(None).await;
                    return Ok(Turn::Cancelled);
                };
                if finishing.is_some() {
                    continue;
                }
                pending.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
                while pending.len() >= SPOT_FRAME_BYTES {
                    let mut frame = STREAM_ID.to_be_bytes().to_vec();
                    frame.extend(pending.drain(..SPOT_FRAME_BYTES));
                    ws.send(Message::binary(frame)).await.map_err(|_| closed())?;
                }
            }
            _ = tokio::time::sleep_until(until) => {
                if finishing.is_some() || partial.is_empty() {
                    let _ = ws.close(None).await;
                    return Ok(Turn::Finished(None));
                }
                ws.send(Message::text(end_event())).await.map_err(|_| closed())?;
                finishing = Some(tokio::time::Instant::now() + ANSWER_RESULT_TIMEOUT);
            }
            msg = ws.next() => match msg {
                Some(Ok(Message::Text(t))) => match parse_note(t.as_str()) {
                    Note::Partial(text) => {
                        if !text.is_empty() && text != *partial {
                            *partial = text;
                            *changed = Some(tokio::time::Instant::now());
                        }
                    }
                    Note::Final(text) => {
                        let _ = ws.close(None).await;
                        if finishing.is_some() {
                            return Ok(Turn::Finished(Some(text)));
                        }
                        let shown = std::mem::take(partial);
                        if shown.is_empty() && !text.is_empty() {
                            *changed = Some(tokio::time::Instant::now());
                        }
                        // пустой итог после расслышанных слов: берём расслышанное
                        let text = if text.is_empty() { shown } else { text };
                        return Ok(Turn::Utterance(text));
                    }
                    Note::Error(raw) => return Err(friendly_error(&raw)),
                    Note::Other => {}
                },
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return Err(closed()),
                Some(Ok(_)) => {}
            }
        }
    }
}

/// Звук из WAV: 16 бит, моно или стерео; частота приводится к 16 кГц.
pub fn pcm_from_wav(wav: &[u8]) -> Result<Vec<i16>, String> {
    const BAD: &str = "Нужен WAV 16 бит";
    if wav.len() < 44 || &wav[..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err(BAD.into());
    }
    let (mut channels, mut rate, mut bits, mut format) = (0u16, 0u32, 0u16, 0u16);
    let mut pos = 12;
    while pos + 8 <= wav.len() {
        let id = &wav[pos..pos + 4];
        let size = u32::from_le_bytes(wav[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body = pos + 8;
        if id == b"fmt " && body + 16 <= wav.len() {
            format = u16::from_le_bytes([wav[body], wav[body + 1]]);
            channels = u16::from_le_bytes([wav[body + 2], wav[body + 3]]);
            rate = u32::from_le_bytes(wav[body + 4..body + 8].try_into().unwrap());
            bits = u16::from_le_bytes([wav[body + 14], wav[body + 15]]);
        } else if id == b"data" {
            if format != 1 || bits != 16 || !(1..=2).contains(&channels) || rate == 0 {
                return Err(BAD.into());
            }
            // длина в заголовке потокового WAV может быть нулевой или завышенной
            let end = if size == 0 || body + size > wav.len() { wav.len() } else { body + size };
            let samples: Vec<i16> = wav[body..end].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            let mono: Vec<i16> = if channels == 2 {
                samples.chunks_exact(2).map(|c| ((c[0] as i32 + c[1] as i32) / 2) as i16).collect()
            } else {
                samples
            };
            return Ok(resample(&mono, rate as usize));
        }
        pos = body + size + (size & 1);
    }
    Err(BAD.into())
}

fn resample(pcm: &[i16], from: usize) -> Vec<i16> {
    if from == RATE || pcm.is_empty() {
        return pcm.to_vec();
    }
    let out_len = pcm.len() * RATE / from;
    let last = pcm.len() - 1;
    (0..out_len)
        .map(|i| {
            let pos = i as f64 * from as f64 / RATE as f64;
            let idx = (pos as usize).min(last);
            let next = (idx + 1).min(last);
            let frac = pos - idx as f64;
            (pcm[idx] as f64 * (1.0 - frac) + pcm[next] as f64 * frac).round() as i16
        })
        .collect()
}

/// Короткая фраза из PCM 16 кГц — без упаковки в WAV.
pub async fn phrase(pcm: &[i16], language: &str, limit: Duration) -> Result<String, String> {
    transcribe_at(crate::station_tts::URL, pcm, language, limit).await
}

/// Запрос в формате распознающих плагинов (`audio_b64` — WAV, `language`) → `{"text"}`.
pub async fn recognize(request: &Value) -> Result<Value, String> {
    recognize_at(crate::station_tts::URL, request).await
}

async fn recognize_at(url: &str, request: &Value) -> Result<Value, String> {
    use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
    let wav = B64
        .decode(request["audio_b64"].as_str().unwrap_or(""))
        .map_err(|_| "Неверный звук для распознавания".to_string())?;
    let pcm = pcm_from_wav(&wav)?;
    let text = transcribe_at(url, &pcm, request["language"].as_str().unwrap_or("ru"), RESULT_TIMEOUT).await?;
    Ok(json!({"text": text}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    fn wav_of(pcm: &[i16], rate: u32, channels: u16) -> Vec<u8> {
        let size = (pcm.len() * 2) as u32;
        let mut w = b"RIFF".to_vec();
        w.extend((size + 36).to_le_bytes());
        w.extend(b"WAVEfmt ");
        w.extend(16u32.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend(channels.to_le_bytes());
        w.extend(rate.to_le_bytes());
        w.extend((rate * 2 * channels as u32).to_le_bytes());
        w.extend((2 * channels).to_le_bytes());
        w.extend(16u16.to_le_bytes());
        w.extend(b"data");
        w.extend(size.to_le_bytes());
        w.extend(pcm.iter().flat_map(|s| s.to_le_bytes()));
        w
    }

    #[test]
    fn languages_map_to_tags() {
        assert_eq!(lang_tag("ru"), "ru-RU");
        assert_eq!(lang_tag("en"), "en-US");
        assert_eq!(lang_tag("EN_us"), "en-US");
        assert_eq!(lang_tag(""), "ru-RU");
    }

    #[test]
    fn recognize_event_has_the_documented_fields() {
        let v: Value = serde_json::from_str(&recognize_event("id1", "ru-RU")).unwrap();
        let h = &v["event"]["header"];
        assert_eq!((h["namespace"].as_str(), h["name"].as_str(), h["streamId"].as_u64()), (Some("ASR"), Some("Recognize"), Some(1)));
        let p = &v["event"]["payload"];
        assert_eq!(p["topic"], "quasar-general");
        assert_eq!(p["format"], "audio/x-pcm;bit=16;rate=16000");
        assert_eq!(p["lang"], "ru-RU");
        assert_eq!(p["advancedASROptions"]["partial_results"], true, "иначе длинные реплики приходят пустыми");
        let end: Value = serde_json::from_str(&end_event()).unwrap();
        assert_eq!((end["streamcontrol"]["streamId"].as_u64(), end["streamcontrol"]["action"].as_u64()), (Some(1), Some(0)));
    }

    #[test]
    fn parses_partial_final_and_errors() {
        let partial = r#"{"directive":{"payload":{"recognition":[{"normalized":"приве"}],"endOfUtt":false,"responseCode":"OK"},"header":{"name":"Result","namespace":"ASR"}}}"#;
        assert_eq!(parse_note(partial), Note::Partial("приве".into()));
        let fin = r#"{"directive":{"payload":{"recognition":[{"normalized":"  Привет, Джарвис  "},{"normalized":"другое"}],"endOfUtt":true,"responseCode":"OK"},"header":{"name":"Result","namespace":"ASR"}}}"#;
        assert_eq!(parse_note(fin), Note::Final("Привет, Джарвис".into()));
        let silence = r#"{"directive":{"payload":{"recognition":[{"normalized":""}],"endOfUtt":true,"responseCode":"OK"},"header":{"name":"Result"}}}"#;
        assert_eq!(parse_note(silence), Note::Final(String::new()));
        let bad = r#"{"directive":{"payload":{"recognition":[],"endOfUtt":true,"responseCode":"BadAudio"},"header":{"name":"Result"}}}"#;
        assert!(matches!(parse_note(bad), Note::Error(m) if m.contains("BadAudio")));
        let exc = r#"{"directive":{"payload":{"error":{"message":"x Unknown asr backend: asr_ru-ru_foo"}},"header":{"name":"EventException"}}}"#;
        assert!(matches!(parse_note(exc), Note::Error(m) if m.contains("Unknown asr backend")));
        assert_eq!(parse_note("не json"), Note::Other);
        assert_eq!(friendly_error("Unknown asr backend: x"), "Яндекс не знает такую модель распознавания");
    }

    #[test]
    fn wav_is_decoded_downmixed_and_resampled() {
        let mono16 = wav_of(&[1, 2, 3, 4], 16000, 1);
        assert_eq!(pcm_from_wav(&mono16).unwrap(), [1, 2, 3, 4]);
        let stereo = wav_of(&[10, 30, 20, 40], 16000, 2);
        assert_eq!(pcm_from_wav(&stereo).unwrap(), [20, 30]);
        let up = pcm_from_wav(&wav_of(&vec![100; 480], 48000, 1)).unwrap();
        assert_eq!(up.len(), 160);
        // потоковый WAV с нулевой длиной данных
        let mut streamed = wav_of(&[5, 6, 7], 16000, 1);
        streamed[40..44].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(pcm_from_wav(&streamed).unwrap(), [5, 6, 7]);
        assert!(pcm_from_wav(b"not a wav at all, not a wav at all, not a wav at all!").is_err());
        let mut eight_bit = wav_of(&[1, 2], 16000, 1);
        eight_bit[34..36].copy_from_slice(&8u16.to_le_bytes());
        assert!(pcm_from_wav(&eight_bit).is_err());
    }

    /// Поддельный uniproxy: принимает Recognize и звук, после streamcontrol отвечает промежуточным и итоговым результатом.
    async fn fake_asr(listener: TcpListener, script: &'static str) {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        let (mut frames, mut bytes, mut lang) = (0usize, 0usize, String::new());
        while let Some(Ok(msg)) = ws.next().await {
            match msg {
                Message::Text(t) => {
                    let v: Value = serde_json::from_str(t.as_str()).unwrap();
                    if v["event"]["header"]["name"] == "Recognize" {
                        lang = v["event"]["payload"]["lang"].as_str().unwrap().to_string();
                    } else if v.get("streamcontrol").is_some() {
                        match script {
                            "ok" => {
                                let partial = json!({"directive":{"payload":{"recognition":[{"normalized":"прив"}],"endOfUtt":false,"responseCode":"OK"},"header":{"name":"Result"}}});
                                ws.send(Message::text(partial.to_string())).await.unwrap();
                                let text = format!("кадров {frames}, байт {bytes}, язык {lang}");
                                let fin = json!({"directive":{"payload":{"recognition":[{"normalized":text}],"endOfUtt":true,"responseCode":"OK"},"header":{"name":"Result"}}});
                                ws.send(Message::text(fin.to_string())).await.unwrap();
                            }
                            "error" => {
                                let e = json!({"directive":{"payload":{"error":{"message":"scope=ASR_ROUTER Unknown asr backend: asr_ru-ru_x"}},"header":{"name":"EventException"}}});
                                ws.send(Message::text(e.to_string())).await.unwrap();
                            }
                            _ => {} // молчим: проверка таймаута
                        }
                    }
                }
                Message::Binary(b) => {
                    assert_eq!(&b[..4], &1u32.to_be_bytes(), "номер потока в начале кадра");
                    frames += 1;
                    bytes += b.len() - 4;
                }
                _ => {}
            }
        }
    }

    async fn serve(script: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/uni.ws", listener.local_addr().unwrap());
        tokio::spawn(fake_asr(listener, script));
        url
    }

    #[tokio::test]
    async fn sends_audio_in_frames_and_returns_the_final_text() {
        let url = serve("ok").await;
        // 0,35 с звука: 3 полных кадра по 100 мс и неполный
        let pcm = vec![1000i16; 5600];
        let text = transcribe_at(&url, &pcm, "ru", Duration::from_secs(5)).await.unwrap();
        assert_eq!(text, "кадров 4, байт 11200, язык ru-RU");
        let url = serve("ok").await;
        let text = transcribe_at(&url, &vec![5i16; 1600], "en", Duration::from_secs(5)).await.unwrap();
        assert!(text.ends_with("язык en-US"), "{text}");
    }

    #[tokio::test]
    async fn server_error_becomes_readable_message() {
        let url = serve("error").await;
        let err = transcribe_at(&url, &vec![5i16; 1600], "ru", Duration::from_secs(5)).await.unwrap_err();
        assert_eq!(err, "Яндекс не знает такую модель распознавания");
    }

    #[tokio::test]
    async fn silent_server_times_out() {
        let url = serve("silent").await;
        let err = transcribe_at(&url, &vec![5i16; 1600], "ru", Duration::from_millis(300)).await.unwrap_err();
        assert_eq!(err, "Распознавание Яндекса не ответило вовремя");
    }

    #[tokio::test]
    async fn unreachable_server_and_empty_audio() {
        let err = transcribe_at("http://127.0.0.1:9/uni.ws", &vec![5i16; 1600], "ru", Duration::from_secs(1)).await.unwrap_err();
        assert!(err.starts_with("Нет связи с распознаванием Яндекса"), "{err}");
        assert_eq!(transcribe_at("http://127.0.0.1:9/uni.ws", &[], "ru", Duration::from_secs(1)).await.unwrap(), "");
        let long = vec![0i16; RATE * MAX_SECONDS + 1];
        assert!(transcribe_at("http://127.0.0.1:9/uni.ws", &long, "ru", Duration::from_secs(1)).await.is_err());
    }

    #[tokio::test]
    async fn recognize_takes_a_wav_request_like_a_plugin() {
        use base64::Engine as _;
        let url = serve("ok").await;
        let wav = wav_of(&vec![7i16; 3200], 16000, 1);
        let request = json!({"audio_b64": base64::engine::general_purpose::STANDARD.encode(wav), "language": "en"});
        let got = recognize_at(&url, &request).await.unwrap();
        assert_eq!(got["text"], "кадров 2, байт 6400, язык en-US");
        assert!(recognize_at(&url, &json!({"audio_b64": "###"})).await.is_err());
        let not_wav = base64::engine::general_purpose::STANDARD.encode(b"hello hello hello hello hello hello hello hello");
        assert_eq!(recognize_at(&url, &json!({"audio_b64": not_wav})).await.unwrap_err(), "Нужен WAV 16 бит");
    }

    /// Поддельный uniproxy для свободного ответа: на каждое соединение свой сценарий (номер кадра, текст, итоговый ли он);
    /// на «звук закончился» отвечает итогом с точкой. Сценарии кончились — соединения принимаются, но молчат.
    async fn fake_listen(listener: TcpListener, sessions: Vec<Vec<(usize, &'static str, bool)>>) {
        let mut sessions = sessions.into_iter();
        while let Ok((tcp, _)) = listener.accept().await {
            let steps = sessions.next().unwrap_or_default();
            let Ok(mut ws) = tokio_tungstenite::accept_async(tcp).await else { continue };
            let (mut frames, mut next, mut last) = (0usize, 0usize, "");
            let note = |text: &str, fin: bool| {
                Message::text(json!({"directive":{"payload":{"recognition":[{"normalized":text}],"endOfUtt":fin,"responseCode":"OK"},"header":{"name":"Result"}}}).to_string())
            };
            while let Some(Ok(msg)) = ws.next().await {
                match msg {
                    Message::Binary(_) => {
                        frames += 1;
                        while next < steps.len() && steps[next].0 <= frames {
                            let (_, text, fin) = steps[next];
                            last = text;
                            let _ = ws.send(note(text, fin)).await;
                            next += 1;
                        }
                    }
                    Message::Text(t) if t.as_str().contains("streamcontrol") => {
                        let _ = ws.send(note(&format!("{last}."), true)).await;
                    }
                    _ => {}
                }
            }
        }
    }

    /// Микрофон шлёт кадры 50 мс каждые 10 мс, пока его слушают (или `frames` штук, потом канал закрывается).
    async fn listen_run(
        sessions: Vec<Vec<(usize, &'static str, bool)>>,
        frames: usize,
        max_ms: u64,
        pause_ms: u64,
    ) -> (Result<Heard, String>, Duration) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/uni.ws", listener.local_addr().unwrap());
        let server = tokio::spawn(fake_listen(listener, sessions));
        let (tx, rx) = tokio::sync::mpsc::channel::<Vec<i16>>(1500);
        tokio::spawn(async move {
            for _ in 0..frames {
                if tx.send(vec![100i16; SPOT_FRAME_BYTES / 2]).await.is_err() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        let started = std::time::Instant::now();
        let timing = ListenTiming { max: Duration::from_millis(max_ms), pause: Duration::from_millis(pause_ms) };
        let got = listen_at(&url, rx, "ru", timing).await;
        server.abort();
        (got, started.elapsed())
    }

    const ENDLESS: usize = 100_000;

    #[tokio::test]
    async fn listen_returns_the_answer_after_a_pause() {
        let (got, took) = listen_run(vec![vec![(2, "да", false), (5, "да давай", false)]], ENDLESS, 5000, 300).await;
        assert_eq!(got.unwrap(), Heard::Answer("да давай.".into()));
        assert!(took < Duration::from_secs(3), "ответ не ждёт конца окна: {took:?}");
    }

    #[tokio::test]
    async fn listen_joins_utterances_split_by_the_server() {
        let sessions = vec![vec![(2, "делай", false), (4, "Делай первый.", true)], vec![(3, "второй потом", false)]];
        let (got, _) = listen_run(sessions, ENDLESS, 5000, 600).await;
        assert_eq!(got.unwrap(), Heard::Answer("Делай первый. второй потом.".into()));
    }

    #[tokio::test]
    async fn listen_waits_the_whole_window_in_silence() {
        // сервер закрывает пустые реплики раньше срока: это ещё не «нет ответа»
        let (got, took) = listen_run(vec![vec![(2, "", true)], vec![(2, "", true)]], ENDLESS, 700, 200).await;
        assert_eq!(got.unwrap(), Heard::Silence);
        assert!(took >= Duration::from_millis(700), "{took:?}");
    }

    #[tokio::test]
    async fn listen_does_not_cut_an_answer_begun_before_the_deadline() {
        let steps = vec![(20, "я думаю", false), (45, "я думаю надо", false), (65, "я думаю надо подождать", false)];
        let (got, took) = listen_run(vec![steps], ENDLESS, 400, 500).await;
        assert_eq!(got.unwrap(), Heard::Answer("я думаю надо подождать.".into()));
        assert!(took > Duration::from_millis(400), "{took:?}");
    }

    #[tokio::test]
    async fn listen_is_cancelled_with_the_microphone_and_reports_no_connection() {
        let (got, _) = listen_run(vec![vec![]], 5, 5000, 300).await;
        assert_eq!(got.unwrap(), Heard::Cancelled);
        let (tx, rx) = tokio::sync::mpsc::channel::<Vec<i16>>(10);
        let timing = ListenTiming { max: Duration::from_secs(5), pause: Duration::from_millis(300) };
        let err = listen_at("http://127.0.0.1:9/uni.ws", rx, "ru", timing).await.unwrap_err();
        assert!(err.starts_with("Нет связи с распознаванием Яндекса"), "{err}");
        drop(tx);
    }

    /// Поддельный uniproxy для быстрых фраз: после N-го кадра звука присылает очередной результат из сценария
    /// (текст, итоговый ли он).
    async fn fake_spot(listener: TcpListener, steps: Vec<(usize, &'static str, bool)>) {
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        let (mut frames, mut next) = (0usize, 0usize);
        while let Some(Ok(msg)) = ws.next().await {
            if let Message::Binary(b) = msg {
                assert_eq!(&b[..4], &1u32.to_be_bytes(), "номер потока в начале кадра");
                assert_eq!(b.len() - 4, SPOT_FRAME_BYTES, "звук идёт кадрами по 50 мс");
                frames += 1;
                while next < steps.len() && steps[next].0 <= frames {
                    let (_, text, fin) = steps[next];
                    let note = json!({"directive":{"payload":{"recognition":[{"normalized":text}],"endOfUtt":fin,"responseCode":"OK"},"header":{"name":"Result"}}});
                    if ws.send(Message::text(note.to_string())).await.is_err() {
                        return;
                    }
                    next += 1;
                }
            }
        }
    }

    /// Прогон быстрых фраз на поддельном сервере: `frames` кадров по 50 мс с шагом 10 мс, затем микрофон молчит,
    /// но канал открыт (как в ядре), пока не придёт вердикт. Возвращает вердикт и время до него.
    async fn spot_run(
        steps: Vec<(usize, &'static str, bool)>,
        frames: usize,
        window: Duration,
        timing: SpotTiming,
    ) -> (Result<Option<String>, String>, Duration) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/uni.ws", listener.local_addr().unwrap());
        tokio::spawn(fake_spot(listener, steps));
        let (tx, rx) = tokio::sync::mpsc::channel::<Vec<i16>>(600);
        let feeder = tokio::spawn(async move {
            for _ in 0..frames {
                // кадры микрофона мельче сетевых: 2 × 25 мс = один кадр 50 мс
                for _ in 0..2 {
                    if tx.send(vec![100i16; SPOT_FRAME_BYTES / 4]).await.is_err() {
                        return;
                    }
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            tx.closed().await;
        });
        let phrases: Vec<String> =
            ["включи пылесос", "включи свет", "включи свет на кухне"].iter().map(|s| s.to_string()).collect();
        let started = std::time::Instant::now();
        let got = spot_phrase_at(&url, rx, &phrases, "ru", window, timing).await;
        feeder.abort();
        (got, started.elapsed())
    }

    const FAST: SpotTiming =
        SpotTiming { hold: Duration::from_millis(120), hold_longer: Duration::from_millis(400), doomed: Duration::from_millis(120) };
    const LONG: Duration = Duration::from_secs(5);

    #[tokio::test]
    async fn spot_hits_when_the_heard_phrase_stops_changing() {
        let (got, took) = spot_run(vec![(2, "включи", false), (4, "включи пылесос", false)], 6, LONG, FAST).await;
        assert_eq!(got.unwrap().as_deref(), Some("включи пылесос"));
        assert!(took < Duration::from_secs(2), "итог сервера не ждём: {took:?}");
    }

    #[tokio::test]
    async fn spot_waits_longer_when_a_longer_phrase_may_follow() {
        // «включи свет» может продолжиться до «включи свет на кухне»: короткой паузы мало, срабатывает длинная фраза
        let steps = vec![(2, "включи свет", false), (20, "включи свет на", false), (24, "включи свет на кухне", false)];
        let (got, _) = spot_run(steps, 30, LONG, FAST).await;
        assert_eq!(got.unwrap().as_deref(), Some("включи свет на кухне"));
    }

    #[tokio::test]
    async fn spot_does_not_fire_when_speech_goes_on_past_the_phrase() {
        let steps = vec![
            (2, "включи пылесос", false),
            (4, "включи пылесос в", false),
            (6, "Включи пылесос в гостиной.", true),
        ];
        let (got, _) = spot_run(steps, 10, LONG, FAST).await;
        assert_eq!(got.unwrap(), None, "«включи пылесос в гостиной» не запускает «включи пылесос»");
    }

    #[tokio::test]
    async fn spot_gives_up_early_on_foreign_speech_and_takes_final_results() {
        let (got, took) = spot_run(vec![(2, "какая погода", false)], 40, LONG, FAST).await;
        assert_eq!(got.unwrap(), None);
        assert!(took < Duration::from_secs(2), "отказ не ждёт конца окна: {took:?}");
        // итог сервера с хвостом слова активации и знаками
        let (got, _) = spot_run(vec![(3, "Джарвис, включи свет.", true)], 5, LONG, FAST).await;
        assert_eq!(got.unwrap().as_deref(), Some("включи свет"));
        // тишина: пустой итог
        let (got, _) = spot_run(vec![(3, "", true)], 5, LONG, FAST).await;
        assert_eq!(got.unwrap(), None);
    }

    #[tokio::test]
    async fn spot_ends_with_the_window_or_when_the_microphone_feed_is_dropped() {
        let (got, took) = spot_run(vec![], 3, Duration::from_millis(300), FAST).await;
        assert_eq!(got.unwrap(), None);
        assert!(took >= Duration::from_millis(250) && took < Duration::from_secs(2), "{took:?}");
        // ядро отдало разговор ИИ и бросило канал: сеанс заканчивается сразу
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/uni.ws", listener.local_addr().unwrap());
        tokio::spawn(fake_spot(listener, vec![]));
        let (tx, rx) = tokio::sync::mpsc::channel::<Vec<i16>>(8);
        drop(tx);
        let started = std::time::Instant::now();
        assert_eq!(spot_phrase_at(&url, rx, &[], "ru", LONG, FAST).await.unwrap(), None);
        assert!(started.elapsed() < Duration::from_secs(2));
        let (_tx, rx) = tokio::sync::mpsc::channel::<Vec<i16>>(8);
        let err = spot_phrase_at("http://127.0.0.1:9/uni.ws", rx, &[], "ru", LONG, FAST).await.unwrap_err();
        assert!(err.starts_with("Нет связи с распознаванием Яндекса"), "{err}");
    }

    /// Речь для живой проверки: синтез станции (24 кГц) → 16 кГц.
    async fn spoken(text: &str, speed: f64) -> Vec<i16> {
        let pcm = crate::station_tts::synthesize(text, "zahar", "ru", speed, "").await.unwrap();
        let samples: Vec<i16> = pcm.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        resample(&samples, crate::station_tts::RATE as usize)
    }

    /// Живой прогон быстрых фраз: речь подаётся в темпе микрофона (кадры по 20 мс), потом идёт тишина.
    /// Возвращает вердикт и сколько прошло от конца речи до него.
    async fn live_spot(text: &str, speed: f64) -> (Option<String>, f64) {
        let speech = spoken(text, speed).await;
        let speech_secs = speech.len() as f64 / RATE as f64;
        let (tx, rx) = tokio::sync::mpsc::channel::<Vec<i16>>(600);
        let feeder = tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(20));
            let silence = vec![0i16; RATE / 4];
            for chunk in silence.chunks(RATE / 50).chain(speech.chunks(RATE / 50)) {
                tick.tick().await;
                if tx.send(chunk.to_vec()).await.is_err() {
                    return;
                }
            }
            loop {
                tick.tick().await;
                if tx.send(vec![0i16; RATE / 50]).await.is_err() {
                    return;
                }
            }
        });
        let phrases: Vec<String> =
            ["включи пылесос", "включи свет", "включи свет на кухне", "начни уборку"].iter().map(|s| s.to_string()).collect();
        let started = std::time::Instant::now();
        let got = spot_phrase(rx, &phrases, "ru", Duration::from_secs(10)).await.unwrap();
        let after_speech = started.elapsed().as_secs_f64() - 0.25 - speech_secs;
        feeder.abort();
        eprintln!("«{text}» (темп {speed}): {got:?}, через {after_speech:.2} с после конца речи ({speech_secs:.2} с речи)");
        (got, after_speech)
    }

    /// Живая проверка быстрых фраз на настоящем сервере Яндекса: `cargo test -- --ignored station_stt_live --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn station_stt_live_spots_phrases_and_ignores_longer_speech() {
        for speed in [1.0, 0.8] {
            let (got, after) = live_spot("включи пылесос", speed).await;
            assert_eq!(got.as_deref(), Some("включи пылесос"));
            assert!(after < 2.5, "слишком поздно: {after:.2} с");
            let (got, _) = live_spot("Джарвис, включи свет", speed).await;
            assert_eq!(got.as_deref(), Some("включи свет"));
            let (got, _) = live_spot("включи свет на кухне", speed).await;
            assert_eq!(got.as_deref(), Some("включи свет на кухне"));
            let (got, _) = live_spot("включи пылесос в гостиной", speed).await;
            assert_eq!(got, None, "лишние слова: сценарий не запускается");
            let (got, _) = live_spot("какая сегодня погода в Москве", speed).await;
            assert_eq!(got, None);
        }
    }

    /// Живая проверка на настоящем сервере Яндекса: `cargo test -- --ignored station_stt_live`.
    #[tokio::test]
    #[ignore]
    async fn station_stt_live_silence_does_not_crash() {
        let text = transcribe(&vec![0i16; 16000], "ru").await.unwrap();
        assert!(text.chars().count() < 30);
    }
}
