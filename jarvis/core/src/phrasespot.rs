//! Быстрые фразы-активаторы. После «Джарвис» 10 секунд звук параллельно с ИИ идёт распознавателю вместе со списком
//! фраз из сценариев Home Assistant; когда фраза узнана, ядро запускает сценарий без ожидания облака.
//! Распознавателей два ([`Backend`]): плагин «Быстрые фразы» (Vosk в домашней сети) и распознавание Яндекса,
//! которым пользуется штатная Алиса (без сервера дома и без ключей, но звук этих секунд уходит в облако).

use base64::Engine as _;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

/// Сколько слушать после слова активации.
pub const WINDOW: Duration = Duration::from_secs(10);
/// Звук уходит в плагин пачками: меньше вызовов, задержка не больше пачки.
const BATCH: Duration = Duration::from_millis(35);
const CALL: Duration = Duration::from_secs(3);

pub type OnHit = Box<dyn FnOnce(String) + Send>;

/// Фраза в том виде, в каком её ожидает Vosk: строчные, без знаков препинания, с сохранением «ё».
pub fn clean(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Фраза в том виде, в каком её возвращает Vosk после нормализации: строчные, «ё» → «е», без знаков.
pub fn norm(s: &str) -> String {
    clean(s).replace('ё', "е")
}

/// Звук начинается с имени («Джарвис, включи свет»), поэтому каждая фраза есть в списке и сама по себе,
/// и с именем впереди: иначе распознаватель подгоняет имя под другие слова.
pub fn with_name(phrases: &[String], name: &str) -> Vec<String> {
    let name = clean(name);
    let mut list = phrases.to_vec();
    if !name.is_empty() {
        list.extend(phrases.iter().map(|p| format!("{name} {}", clean(p))));
    }
    list
}

/// Узнанная фраза без имени впереди. Фраза, которая есть в сценариях целиком, остаётся как есть.
pub fn without_name(hit: &str, name: &str, phrases: &[String]) -> String {
    if phrases.iter().any(|p| norm(p) == norm(hit)) {
        return hit.to_owned();
    }
    let text = clean(hit);
    text.strip_prefix(&clean(name)).and_then(|t| t.strip_prefix(' ')).unwrap_or(&text).to_owned()
}

/// Что ещё просят включить и выключить. Vosk выбирает только из переданного списка, поэтому без этих слов
/// «включи блютуз» превращается в «включи пылесос», а «выключи планшет» в «выключи свет».
const OTHER_THINGS: &[&str] = &[
    "телевизор", "телек", "планшет", "телефон", "компьютер", "ноутбук", "музыку", "песню", "радио", "звук",
    "микрофон", "колонку", "будильник", "таймер", "кондиционер", "вентилятор", "обогреватель", "увлажнитель",
    "чайник", "кофеварку", "розетку", "люстру", "торшер", "ночник", "подсветку", "ленту", "гирлянду", "лампу",
    "пылесос", "ютуб", "уют", "фильм", "мультик", "плиту", "духовку", "стиралку", "роутер", "интернет",
    "проектор", "приставку", "камеру", "сигнализацию", "отопление", "вытяжку", "режим", "блютуз",
];

/// Весь список для распознавателя: свои фразы, они же с именем и в конце частые чужие команды.
/// Чужие только в конце: плагин берёт начало длинного списка.
pub fn heard_list(phrases: &[String], name: &str) -> Vec<String> {
    let mut list = with_name(phrases, name);
    for verb in ["включи", "выключи"] {
        let others = OTHER_THINGS.iter().map(|thing| format!("{verb} {thing}"));
        list.extend(others.filter(|p| !is_ours(p, phrases)));
    }
    list
}

/// Наша ли это фраза. Чужую разбирает ассистент.
pub fn is_ours(hit: &str, phrases: &[String]) -> bool {
    phrases.iter().any(|p| norm(p) == norm(hit))
}

/// Один сеанс прослушивания после слова активации.
pub struct Spot {
    tx: mpsc::Sender<Vec<i16>>,
    until: Instant,
    done: Arc<AtomicBool>,
}

impl Spot {
    pub fn pending(&self) -> bool {
        !self.done.load(Ordering::Acquire) && Instant::now() < self.until
    }

    /// Кадр микрофона. false — сеанс закончился (время вышло, совпадение или нет связи).
    pub fn feed(&self, pcm: &[i16]) -> bool {
        if self.done.load(Ordering::Relaxed) || Instant::now() >= self.until {
            return false;
        }
        // не успевает — кадр пропускаем, микрофонный поток не ждёт плагин
        !matches!(self.tx.try_send(pcm.to_vec()), Err(mpsc::error::TrySendError::Closed(_)))
    }
}

/// Плагин «Быстрые фразы»: запрос `vosk` с полем op.
pub struct Plugin {
    pub runtime: crate::plugins::Runtime,
    pub settings: Value,
    pub hints: Vec<String>,
}

impl Plugin {
    pub async fn call(&self, op: &str, mut params: Value) -> Result<Value, String> {
        params["op"] = op.into();
        params["settings"] = self.settings.clone();
        params["hints"] = json!(self.hints);
        self.runtime.request("vosk", params, CALL).await
    }
}

fn pcm_b64(pcm: &[i16]) -> String {
    let mut bytes = Vec::with_capacity(pcm.len() * 2);
    for s in pcm {
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// Чем слушать фразы.
pub enum Backend {
    /// Плагин «Быстрые фразы»: Vosk в домашней сети.
    Plugin(Plugin),
    /// Распознавание Яндекса (то же, что у штатной Алисы): без сервера дома.
    Station { language: String },
}

/// Значение настройки `ha_phrase_engine`, выбирающее распознавание Яндекса; пустое — плагин Vosk.
pub const ENGINE_STATION: &str = "station";

/// Что значит расслышанный текст для списка фраз.
#[derive(Debug, PartialEq)]
pub(crate) enum Verdict {
    /// Сказана фраза из списка (в том виде, в каком она в списке).
    Hit(String),
    /// Пока не фраза, но может ею стать: начало одной из фраз, тишина или только слово активации.
    Maybe,
    /// Уже не станет ни одной фразой.
    No,
}

/// Слова активации: их хвост попадает в начало записи («вис включи свет») и к фразе не относится.
const WAKE_WORDS: &[&str] = &["джарвис", "алиса", "яндекс"];

fn is_wake_tail(word: &str) -> bool {
    word.chars().count() >= 2 && WAKE_WORDS.iter().any(|w| w.ends_with(word))
}

/// Сверка расслышанного текста (свободное распознавание, не грамматика Vosk) со списком фраз.
/// Нужно точное совпадение целой фразы: «включи пылесос в гостиной» не запускает «включи пылесос».
pub(crate) fn judge(heard: &str, phrases: &[String]) -> Verdict {
    let full = norm(heard);
    let mut variants = vec![full.as_str()];
    match full.split_once(' ') {
        Some((first, rest)) if is_wake_tail(first) => variants.push(rest),
        None if is_wake_tail(&full) => return Verdict::Maybe,
        _ => {}
    }
    if full.is_empty() {
        return Verdict::Maybe;
    }
    for text in &variants {
        if let Some(phrase) = phrases.iter().find(|p| norm(p) == *text) {
            return Verdict::Hit(phrase.clone());
        }
    }
    // слово может быть расслышано не до конца («включи пыле»), поэтому сравниваем началом строки
    if variants.iter().any(|text| phrases.iter().any(|p| norm(p).starts_with(text))) {
        Verdict::Maybe
    } else {
        Verdict::No
    }
}

/// Есть ли в списке фраза длиннее с тем же началом: тогда после совпадения ждём дольше.
pub(crate) fn has_longer(phrase: &str, phrases: &[String]) -> bool {
    let start = format!("{} ", norm(phrase));
    phrases.iter().any(|p| norm(p).starts_with(&start))
}

/// Запустить прослушивание. phrases — уже нормализованные (см. [`norm`]).
pub fn start(rt: &tokio::runtime::Handle, backend: Backend, phrases: Arc<Vec<String>>, rate: usize, on_hit: OnHit) -> Spot {
    let (tx, rx) = mpsc::channel::<Vec<i16>>(600);
    let done = Arc::new(AtomicBool::new(false));
    let spot = Spot { tx, until: Instant::now() + WINDOW, done: done.clone() };
    rt.spawn(async move {
        let started = Instant::now();
        let hit = match &backend {
            Backend::Plugin(plugin) => run(plugin, &phrases, rate, rx).await,
            Backend::Station { .. } if rate != crate::station_stt::RATE => {
                Err(format!("распознавание Яндекса ждёт звук {} Гц, а не {rate}", crate::station_stt::RATE))
            }
            Backend::Station { language } => crate::station_stt::spot_phrase(rx, &phrases, language, WINDOW).await,
        };
        match hit {
            Ok(Some(p)) => {
                log::info!("быстрые фразы: «{p}» за {:.2} с после слова", started.elapsed().as_secs_f64());
                on_hit(p);
            }
            Ok(None) => {}
            Err(e) => log::info!("быстрые фразы: {e}"),
        }
        done.store(true, Ordering::Release);
    });
    spot
}

async fn run(plugin: &Plugin, phrases: &[String], rate: usize, mut rx: mpsc::Receiver<Vec<i16>>) -> Result<Option<String>, String> {
    let started = plugin.call("start", json!({"phrases": phrases, "rate": rate})).await?;
    let session = started["session"].as_u64().ok_or("плагин не открыл сеанс")?;
    let deadline = tokio::time::Instant::now() + WINDOW;
    let mut batch: Vec<i16> = Vec::with_capacity(rate / 5);
    loop {
        let first = tokio::select! {
            pcm = rx.recv() => pcm,
            _ = tokio::time::sleep_until(deadline) => None,
        };
        let Some(first) = first else { break };
        batch.extend_from_slice(&first);
        let until = tokio::time::Instant::now() + BATCH;
        while batch.len() < rate / 25 {
            match tokio::time::timeout_at(until.min(deadline), rx.recv()).await {
                Ok(Some(pcm)) => batch.extend_from_slice(&pcm),
                _ => break,
            }
        }
        let reply = plugin.call("audio", json!({"session": session, "pcm": pcm_b64(&batch)})).await?;
        batch.clear();
        if let Some(hit) = reply["hit"].as_str() {
            return Ok(Some(hit.to_string()));
        }
        if reply["done"].as_bool() == Some(true) {
            if let Some(dbg) = reply["debug"].as_str().filter(|s| !s.is_empty()) {
                log::info!("быстрые фразы: Vosk отклонил ({dbg})");
            }
            return Ok(None);
        }
    }
    let reply = plugin.call("finish", json!({"session": session})).await?;
    let hit = reply["hit"].as_str().map(str::to_string);
    if hit.is_none()
        && let Some(dbg) = reply["debug"].as_str().filter(|s| !s.is_empty())
    {
        log::info!("быстрые фразы: Vosk отклонил ({dbg})");
    }
    Ok(hit)
}

/// Список фраз из сценариев: кешируется в ядре и обновляется в фоне.
#[derive(Default)]
pub struct Phrases {
    pub list: Mutex<Arc<Vec<String>>>,
    pub fetched: Mutex<Option<Instant>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heard_text_is_judged_against_the_phrase_list() {
        let list: Vec<String> = ["включи пылесос", "включи свет", "включи свет на кухне", "ёлка зажгись"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let hit = |s: &str| Verdict::Hit(s.to_string());
        assert_eq!(judge("Включи пылесос.", &list), hit("включи пылесос"));
        assert_eq!(judge("елка, зажгись!", &list), hit("ёлка зажгись"));
        // хвост слова активации в начале записи к фразе не относится
        assert_eq!(judge("Джарвис, включи свет", &list), hit("включи свет"));
        assert_eq!(judge("вис включи свет", &list), hit("включи свет"));
        assert_eq!(judge("Алиса включи свет", &list), hit("включи свет"));
        // ещё не фраза, но может ею стать
        assert_eq!(judge("", &list), Verdict::Maybe);
        assert_eq!(judge("джарвис", &list), Verdict::Maybe);
        assert_eq!(judge("вис", &list), Verdict::Maybe);
        assert_eq!(judge("включи", &list), Verdict::Maybe);
        assert_eq!(judge("включи пыле", &list), Verdict::Maybe);
        assert_eq!(judge("джарвис включи", &list), Verdict::Maybe);
        // лишние слова: не фраза, сценарий не запускается
        assert_eq!(judge("включи пылесос в гостиной", &list), Verdict::No);
        assert_eq!(judge("не включи пылесос", &list), Verdict::No);
        assert_eq!(judge("какая погода", &list), Verdict::No);
        assert!(has_longer("включи свет", &list));
        assert!(!has_longer("включи пылесос", &list));
        assert!(!has_longer("включи свет на кухне", &list));
    }

    #[test]
    fn phrases_are_normalized_like_vosk() {
        assert_eq!(norm("Включи пылесос!"), "включи пылесос");
        assert_eq!(norm("Ёлка,  зажгись"), "елка зажгись");
        assert_eq!(pcm_b64(&[1, -1]), "AQD//w==");
    }

    #[test]
    fn phrases_are_known_with_the_name_in_front() {
        let own = vec!["включи свет".to_string(), "джарвис кино".to_string()];
        let list = with_name(&own, "Джарвис");
        assert_eq!(list, ["включи свет", "джарвис кино", "джарвис включи свет", "джарвис джарвис кино"]);
        assert_eq!(without_name("джарвис включи свет", "Джарвис", &own), "включи свет");
        assert_eq!(without_name("включи свет", "Джарвис", &own), "включи свет");
        assert_eq!(without_name("джарвис кино", "Джарвис", &own), "джарвис кино", "фраза сценария сама начинается с имени");
        assert_eq!(without_name("окей пятница включи свет", "Окей, Пятница!", &own), "включи свет");
        assert_eq!(with_name(&own, " "), own, "имени нет");
    }

    /// Слова, которых нет в сценариях, распознаватель тоже знает: иначе берёт ближайшую чужую фразу.
    #[test]
    fn common_things_are_known_but_never_ours() {
        let own = vec!["включи свет".to_string(), "Включи телевизор!".to_string()];
        let list = heard_list(&own, "Джарвис");
        assert_eq!(list[..4], with_name(&own, "Джарвис"), "свои фразы первыми: плагин берёт только начало длинного списка");
        for other in ["выключи планшет", "включи музыку", "выключи будильник", "выключи телевизор"] {
            assert!(list.iter().any(|p| p == other), "{other}");
            assert!(!is_ours(other, &own), "{other}");
        }
        assert_eq!(list.iter().filter(|p| norm(p) == "включи телевизор").count(), 1, "свою фразу не повторяем");
        assert!(is_ours("включи телевизор", &own));
        assert!(is_ours("включи свет", &own));
        assert!(list.len() < 150, "{}", list.len());
    }
}
