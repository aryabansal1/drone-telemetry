use crate::config::Config;
use crate::telemetry::TelemetryPacket;
use std::sync::mpsc;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpListener;

pub async fn run_server(config: Config, worker_senders: Vec<mpsc::SyncSender<TelemetryPacket>>) {
    let addr = config.server_addr();
    let listener = TcpListener::bind(&addr)
        .await
        .expect("Failed to bind TCP listener");

    loop {
        let (socket, _peer) = match listener.accept().await {
            Ok(v) => v,
            Err(_) => continue,
        };

        let senders = worker_senders.clone();
        let num_workers = senders.len();

        tokio::spawn(async move {
            let reader = BufReader::new(socket);
            let mut lines = reader.lines();

            while let Ok(Some(line)) = lines.next_line().await {
                if line.is_empty() {
                    continue;
                }
                match serde_json::from_str::<TelemetryPacket>(&line) {
                    Ok(packet) => {
                        let idx = (packet.drone_id as usize) % num_workers;
                        // Non-blocking send; drop the packet if the worker is full rather than
                        // stalling the async task.
                        let _ = senders[idx].try_send(packet);
                    }
                    Err(_) => {}
                }
            }
        });
    }
}
