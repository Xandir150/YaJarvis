//! Бинарник говорит с ядром тем же протоколом, каким ядро запускает официальные плагины.
use jarvis_plugin_sdk::process::rpc::{PROTOCOL, Peer};
use serde_json::{Value, json};
use std::{process::Stdio, time::Duration};

async fn launch() -> (tokio::process::Child, Peer) {
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_jarvis-station-plugin"))
        .current_dir(std::env::temp_dir())
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let peer = Peer::open(output, input, Box::new(|_, _, _| Box::pin(async { Ok(Value::Null) })));
    (child, peer)
}

async fn init(peer: &Peer, id: &str) -> Result<Value, String> {
    peer.call("init", json!({"api": PROTOCOL, "id": id}), Duration::from_secs(20)).await
}

#[tokio::test]
async fn built_plugins_answer_the_core_handshake() {
    let ids: &[&str] = &[
        #[cfg(feature = "homeassistant")]
        "homeassistant",
        #[cfg(feature = "vpn")]
        "vpn",
    ];
    for id in ids {
        let (_child, peer) = launch().await;
        assert_eq!(init(&peer, id).await.unwrap()["api"], PROTOCOL, "{id}");
        let error = peer.call("no-such-method", Value::Null, Duration::from_secs(5)).await.unwrap_err();
        assert!(error.contains("не поддерживает"), "{error}");
        peer.call("shutdown", Value::Null, Duration::from_secs(5)).await.unwrap();
    }
    let (_child, peer) = launch().await;
    assert!(init(&peer, "unknown").await.unwrap_err().contains("не содержит"));
}
