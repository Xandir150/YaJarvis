//! Процесс официального плагина: ядро говорит с ним по двустороннему JSON-RPC через stdin/stdout.
//! Что внутри, выбирает Cargo feature (по одному на файл, чтобы он был маленьким).
//! Повторяет точку входа из репозиториев newfpv/yajarvis-plugin-<id>.
use jarvis_plugin_sdk::process::rpc::{PROTOCOL, Peer, Result};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::OnceCell;

enum Provider {
    #[cfg(feature = "homeassistant")]
    HomeAssistant(jarvis_homeassistant::HomeAssistant),
    #[cfg(feature = "vpn")]
    Vpn(jarvis_vpn::Vpn),
}

impl Provider {
    fn start(id: &str) -> std::result::Result<Self, String> {
        match id {
            #[cfg(feature = "homeassistant")]
            "homeassistant" => Ok(Self::HomeAssistant(jarvis_homeassistant::HomeAssistant::with_rules_dir(
                std::env::current_dir().map_err(|e| e.to_string())?,
            )?)),
            #[cfg(feature = "vpn")]
            "vpn" => Ok(Self::Vpn(jarvis_vpn::Vpn::new())),
            _ => Err(format!("Этот исполняемый файл не содержит плагин {id}")),
        }
    }

    async fn request(&self, method: &str, params: Value) -> Result {
        let _ = &params;
        #[allow(unreachable_patterns)]
        match (self, method) {
            #[cfg(feature = "homeassistant")]
            (Self::HomeAssistant(plugin), "homeassistant") => plugin.request(params).await,
            #[cfg(feature = "vpn")]
            (Self::Vpn(plugin), "vpn") => plugin.request(params).await,
            #[cfg(feature = "vpn")]
            (Self::Vpn(_), "vpn.validate") => jarvis_vpn::Vpn::validate(params),
            #[cfg(feature = "vpn")]
            (Self::Vpn(_), "vpn.probe") => jarvis_vpn::Vpn::probe(params).await,
            _ => Err(format!("Плагин не поддерживает метод {method}")),
        }
    }

    async fn stop(&self) {
        #[allow(unreachable_patterns)]
        match self {
            #[cfg(feature = "homeassistant")]
            Self::HomeAssistant(plugin) => plugin.stop(),
            #[cfg(feature = "vpn")]
            Self::Vpn(plugin) => plugin.stop().await,
            _ => {}
        }
    }
}

struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }
    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!("{}", record.args());
        }
    }
    fn flush(&self) {}
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    static LOGGER: StderrLogger = StderrLogger;
    let _ = log::set_logger(&LOGGER).map(|()| log::set_max_level(log::LevelFilter::Info));
    let plugin = Arc::new(OnceCell::<Provider>::new());
    let endpoint = Peer::open(
        tokio::io::stdin(),
        tokio::io::stdout(),
        Box::new(move |_, method, params| {
            let plugin = plugin.clone();
            Box::pin(async move {
                if method == "init" {
                    if params["api"] != PROTOCOL {
                        return Err("Несовместимый API ядра".into());
                    }
                    let id = params["id"].as_str().ok_or("Нет идентификатора плагина")?;
                    plugin.get_or_try_init(|| async { Provider::start(id) }).await?;
                    return Ok(json!({"api": PROTOCOL}));
                }
                let plugin = plugin.get().ok_or("Плагин ещё не запущен")?;
                if method == "shutdown" {
                    plugin.stop().await;
                    return Ok(Value::Null);
                }
                plugin.request(&method, params).await
            })
        }),
    );
    endpoint.closed().await;
}
