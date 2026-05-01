use crate::config::Config;
use crate::state::{Alert, AlertKind, DashboardState};
use crate::telemetry::TelemetryPacket;
use chrono::Local;
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};

struct DroneHistory {
    altitude_window: Vec<f64>,
    speed_window: Vec<f64>,
    in_battery_warning: bool,
    in_battery_critical: bool,
}

impl DroneHistory {
    fn new() -> Self {
        DroneHistory {
            altitude_window: Vec::new(),
            speed_window: Vec::new(),
            in_battery_warning: false,
            in_battery_critical: false,
        }
    }

    fn avg_altitude(&self) -> Option<f64> {
        if self.altitude_window.is_empty() {
            return None;
        }
        Some(self.altitude_window.iter().sum::<f64>() / self.altitude_window.len() as f64)
    }

    fn avg_speed(&self) -> Option<f64> {
        if self.speed_window.is_empty() {
            return None;
        }
        Some(self.speed_window.iter().sum::<f64>() / self.speed_window.len() as f64)
    }

    fn push_altitude(&mut self, alt: f64, window: usize) {
        self.altitude_window.push(alt);
        if self.altitude_window.len() > window {
            self.altitude_window.remove(0);
        }
    }

    fn push_speed(&mut self, speed: f64, window: usize) {
        self.speed_window.push(speed);
        if self.speed_window.len() > window {
            self.speed_window.remove(0);
        }
    }
}

pub fn spawn_worker(
    worker_id: usize,
    rx: mpsc::Receiver<TelemetryPacket>,
    state: Arc<Mutex<DashboardState>>,
    config: Config,
    log_tx: Option<mpsc::SyncSender<String>>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut histories: HashMap<u32, DroneHistory> = HashMap::new();
        let window = config.detection.rolling_window;
        let _ = worker_id;

        while let Ok(packet) = rx.recv() {
            let history = histories
                .entry(packet.drone_id)
                .or_insert_with(DroneHistory::new);

            let was_lost = {
                let mut st = state.lock().unwrap();
                st.update_drone(&packet, window)
            };

            let mut new_alerts: Vec<Alert> = Vec::new();

            if was_lost {
                new_alerts.push(Alert {
                    drone_id: packet.drone_id,
                    timestamp: Local::now().format("%H:%M:%S").to_string(),
                    kind: AlertKind::SignalRestored,
                    message: format!("DRONE-{:03}: SIGNAL RESTORED", packet.drone_id),
                });
            }

            // Altitude drop — requires at least 3 readings in the window.
            if history.altitude_window.len() >= 3 {
                if let Some(avg) = history.avg_altitude() {
                    let drop = avg - packet.altitude;
                    if drop > config.detection.altitude_drop_threshold {
                        new_alerts.push(Alert {
                            drone_id: packet.drone_id,
                            timestamp: Local::now().format("%H:%M:%S").to_string(),
                            kind: AlertKind::AltitudeDrop,
                            message: format!(
                                "DRONE-{:03}: ALTITUDE DROP  avg={:.1}m  now={:.1}m  (-{:.1}m)",
                                packet.drone_id, avg, packet.altitude, drop
                            ),
                        });
                    }
                }
            }
            history.push_altitude(packet.altitude, window);

            // Speed spike — requires at least 3 readings in the window.
            if history.speed_window.len() >= 3 {
                if let Some(avg) = history.avg_speed() {
                    let spike = packet.speed - avg;
                    if spike > config.detection.speed_spike_threshold {
                        new_alerts.push(Alert {
                            drone_id: packet.drone_id,
                            timestamp: Local::now().format("%H:%M:%S").to_string(),
                            kind: AlertKind::SpeedSpike,
                            message: format!(
                                "DRONE-{:03}: SPEED SPIKE  avg={:.1}m/s  now={:.1}m/s  (+{:.1}m/s)",
                                packet.drone_id, avg, packet.speed, spike
                            ),
                        });
                    }
                }
            }
            history.push_speed(packet.speed, window);

            // Battery critical (one alert per crossing).
            if packet.battery <= config.detection.battery_critical_threshold {
                if !history.in_battery_critical {
                    history.in_battery_critical = true;
                    new_alerts.push(Alert {
                        drone_id: packet.drone_id,
                        timestamp: Local::now().format("%H:%M:%S").to_string(),
                        kind: AlertKind::BatteryCritical,
                        message: format!(
                            "DRONE-{:03}: BATTERY CRITICAL  {:.0}%",
                            packet.drone_id, packet.battery
                        ),
                    });
                }
            } else {
                history.in_battery_critical = false;
            }

            // Battery warning (one alert per crossing, above critical level).
            if packet.battery <= config.detection.battery_warning_threshold
                && packet.battery > config.detection.battery_critical_threshold
            {
                if !history.in_battery_warning {
                    history.in_battery_warning = true;
                    new_alerts.push(Alert {
                        drone_id: packet.drone_id,
                        timestamp: Local::now().format("%H:%M:%S").to_string(),
                        kind: AlertKind::BatteryWarning,
                        message: format!(
                            "DRONE-{:03}: BATTERY LOW  {:.0}%",
                            packet.drone_id, packet.battery
                        ),
                    });
                }
            } else if packet.battery > config.detection.battery_warning_threshold {
                history.in_battery_warning = false;
            }

            if !new_alerts.is_empty() {
                let mut st = state.lock().unwrap();
                for alert in &new_alerts {
                    if let Some(ref tx) = log_tx {
                        let _ = tx.try_send(format!("[{}] {}", alert.timestamp, alert.message));
                    }
                    st.add_alert(alert.clone());
                }
            }
        }
    })
}
