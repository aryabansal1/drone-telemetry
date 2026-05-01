mod config;
mod dashboard;
mod logger;
mod server;
mod simulator;
mod state;
mod telemetry;
mod worker;

use crate::state::{Alert, AlertKind, DashboardState};
use chrono::Local;
use clap::Parser;
use config::Config;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Parser, Debug)]
#[command(name = "drone-telemetry")]
#[command(about = "Real-time drone telemetry stream processor with anomaly detection")]
struct Args {
    /// Path to config file
    #[arg(short, long, default_value = "config.toml")]
    config: String,

    /// Override number of simulated drones
    #[arg(short = 'n', long)]
    num_drones: Option<usize>,

    /// Override number of worker threads
    #[arg(short = 'w', long)]
    num_workers: Option<usize>,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    let mut cfg = Config::load(std::path::Path::new(&args.config))
        .unwrap_or_else(|_| Config::default_config());

    if let Some(n) = args.num_drones {
        cfg.simulation.num_drones = n;
    }
    if let Some(w) = args.num_workers {
        cfg.simulation.num_workers = w;
    }

    let num_drones = cfg.simulation.num_drones;
    let num_workers = cfg.simulation.num_workers;

    // Shared state between async tasks, worker threads, and the UI.
    let shared_state: Arc<Mutex<DashboardState>> = Arc::new(Mutex::new(DashboardState::new()));

    // Optional file logger.
    let log_tx: Option<mpsc::SyncSender<String>> =
        if let Some(ref path) = cfg.logging.alert_log_file {
            let (tx, rx) = mpsc::sync_channel::<String>(512);
            let log_path = path.clone();
            std::thread::spawn(move || logger::run_logger(rx, &log_path));
            Some(tx)
        } else {
            None
        };

    // Partitioned worker channels — drone_id % num_workers selects the channel.
    let mut worker_senders: Vec<mpsc::SyncSender<telemetry::TelemetryPacket>> = Vec::new();
    let mut worker_receivers: Vec<mpsc::Receiver<telemetry::TelemetryPacket>> = Vec::new();
    for _ in 0..num_workers {
        let (tx, rx) = mpsc::sync_channel::<telemetry::TelemetryPacket>(2048);
        worker_senders.push(tx);
        worker_receivers.push(rx);
    }

    // Spawn worker threads.
    for (id, rx) in worker_receivers.into_iter().enumerate() {
        worker::spawn_worker(
            id,
            rx,
            Arc::clone(&shared_state),
            cfg.clone(),
            log_tx.clone(),
        );
    }

    // Tokio runtime for async TCP server and drone simulators.
    let rt = tokio::runtime::Runtime::new()?;

    // Start the server first.
    {
        let c = cfg.clone();
        let senders = worker_senders.clone();
        rt.spawn(async move { server::run_server(c, senders).await });
    }

    // Brief pause so the listener is bound before simulators connect.
    std::thread::sleep(Duration::from_millis(150));

    // Launch one simulator task per drone.
    for drone_id in 1..=(num_drones as u32) {
        let c = cfg.clone();
        rt.spawn(async move { simulator::run_drone(drone_id, c).await });
    }

    // Signal-lost watchdog — checks every second.
    {
        let state = Arc::clone(&shared_state);
        let c = cfg.clone();
        let tx = log_tx.clone();
        rt.spawn(async move { signal_lost_checker(state, c, tx).await });
    }

    // Run the ratatui dashboard on the main thread.
    dashboard::run_dashboard(Arc::clone(&shared_state))?;

    // Orderly shutdown — tell everything to stop.
    {
        let mut st = shared_state.lock().unwrap();
        st.is_running = false;
    }

    Ok(())
}

async fn signal_lost_checker(
    state: Arc<Mutex<DashboardState>>,
    config: Config,
    log_tx: Option<mpsc::SyncSender<String>>,
) {
    let threshold = Duration::from_secs(config.detection.signal_lost_seconds);

    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;

        let should_stop = {
            let st = state.lock().unwrap();
            !st.is_running
        };
        if should_stop {
            break;
        }

        // Collect drones whose status needs changing without holding the lock across the loop.
        let to_mark_lost: Vec<(u32, u64)> = {
            let st = state.lock().unwrap();
            let now = Instant::now();
            st.drones
                .values()
                .filter(|d| {
                    d.status == crate::state::DroneConnectionStatus::Online
                        && now.duration_since(d.last_seen) > threshold
                })
                .map(|d| {
                    (
                        d.drone_id,
                        now.duration_since(d.last_seen).as_secs(),
                    )
                })
                .collect()
        };

        if !to_mark_lost.is_empty() {
            let mut st = state.lock().unwrap();
            for (id, secs) in to_mark_lost {
                if let Some(drone) = st.drones.get_mut(&id) {
                    // Re-check inside the lock in case a packet arrived between the two locks.
                    let elapsed = Instant::now().duration_since(drone.last_seen);
                    if elapsed <= threshold {
                        continue;
                    }
                    drone.status = crate::state::DroneConnectionStatus::SignalLost;
                }
                let ts = Local::now().format("%H:%M:%S").to_string();
                let alert = Alert {
                    drone_id: id,
                    timestamp: ts.clone(),
                    kind: AlertKind::SignalLost,
                    message: format!("DRONE-{:03}: SIGNAL LOST  ({}s silent)", id, secs),
                };
                if let Some(ref tx) = log_tx {
                    let _ = tx.try_send(format!("[{}] {}", ts, alert.message));
                }
                st.add_alert(alert);
            }
        }
    }
}
