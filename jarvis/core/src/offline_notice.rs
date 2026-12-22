//! Понятный сигнал «нет интернета». Облачный голос в этот момент молчит, поэтому колонка играет
//! свой двойной тон и фразу, синтезированную заранее, пока связь была.

use std::{
    net::{TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Разные сети: один закрытый адрес не значит, что интернета нет.
const TARGETS: [&str; 4] = ["uniproxy.alice.yandex.net:443", "77.88.8.8:53", "1.1.1.1:443", "8.8.8.8:53"];
const PROBE_FOR: Duration = Duration::from_millis(2000);
const PHRASE: &str = "Нет интернета.";
pub const TONE_RATE: usize = 48000;

pub fn offline() -> bool {
    unreachable(&TARGETS, PROBE_FOR)
}

/// Ни к одному адресу не удалось подключиться. Адреса пробуются разом; разбор имени без сети
/// может висеть долго, поэтому общий срок отсчитывается здесь.
fn unreachable(targets: &[&str], limit: Duration) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    for target in targets {
        let (tx, target) = (tx.clone(), target.to_string());
        let _ = std::thread::Builder::new().name("net-probe".into()).stack_size(256 * 1024).spawn(move || {
            let ok = target.to_socket_addrs().ok()
                .is_some_and(|mut addrs| addrs.any(|a| TcpStream::connect_timeout(&a, limit).is_ok()));
            let _ = tx.send(ok);
        });
    }
    drop(tx);
    let deadline = Instant::now() + limit;
    while let Ok(ok) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        if ok {
            return false;
        }
    }
    true
}

/// Два нисходящих тона — не спутать ни с обычной ошибкой, ни с таймером.
pub fn tones() -> Vec<i16> {
    let mut pcm = Vec::new();
    for (hz, secs) in [(660.0f64, 0.18f64), (440.0, 0.32)] {
        let n = (TONE_RATE as f64 * secs) as usize;
        let fade = TONE_RATE as f64 * 0.012;
        pcm.extend((0..n).map(|i| {
            let envelope = (i.min(n - 1 - i) as f64 / fade).min(1.0);
            let phase = std::f64::consts::TAU * hz * i as f64 / TONE_RATE as f64;
            (phase.sin() * envelope * 7000.0) as i16
        }));
        pcm.extend(std::iter::repeat_n(0i16, TONE_RATE / 12));
    }
    pcm
}

fn phrase_path(data: &Path) -> PathBuf {
    data.join("offline-notice.pcm")
}

/// Заранее озвученная фраза (PCM s16le, частота синтеза станции), если она уже есть.
pub fn phrase(data: &Path) -> Option<Vec<i16>> {
    let bytes = std::fs::read(phrase_path(data)).ok()?;
    let pcm: Vec<i16> = bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    (!pcm.is_empty()).then_some(pcm)
}

/// Озвучить фразу, пока есть связь. Повторяет раз в час, пока не получится.
pub async fn prepare(data: PathBuf) {
    tokio::time::sleep(Duration::from_secs(60)).await;
    while phrase(&data).is_none() {
        match crate::station_tts::synthesize(PHRASE, "shitova.us", "ru", 1.0, "").await {
            Ok(bytes) if !bytes.is_empty() => {
                if let Err(e) = crate::settings::write_atomic(&phrase_path(&data), &bytes, 0o600) {
                    log::warn!("нет интернета: не сохранил фразу: {e}");
                }
            }
            Ok(_) => log::info!("нет интернета: синтез вернул пустой звук"),
            Err(e) => log::info!("нет интернета: фразу пока не озвучить: {e}"),
        }
        if phrase(&data).is_none() {
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_only_when_nothing_answers() {
        let open = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let open_addr = open.local_addr().unwrap().to_string();
        let closed_addr = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().to_string()
        };
        let limit = Duration::from_millis(800);
        assert!(!unreachable(&[closed_addr.as_str(), open_addr.as_str()], limit));
        assert!(unreachable(&[closed_addr.as_str()], limit));
        assert!(unreachable(&["name.invalid:443"], limit));
    }

    #[test]
    fn tones_are_short_and_start_and_end_silently() {
        let pcm = tones();
        assert!(pcm.len() < TONE_RATE, "короче секунды");
        assert_eq!(pcm[0], 0);
        assert!(pcm.iter().any(|&v| v.unsigned_abs() > 5000));
    }

    #[test]
    fn phrase_is_read_only_when_prepared() {
        let dir = std::env::temp_dir().join(format!("offline-{}", crate::settings::rand_hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(phrase(&dir).is_none());
        std::fs::write(phrase_path(&dir), [1u8, 0, 2, 0]).unwrap();
        assert_eq!(phrase(&dir), Some(vec![1, 2]));
        let _ = std::fs::remove_dir_all(dir);
    }
}
