use crate::telemetry::TelemetryPacket;
use std::collections::{HashMap, VecDeque};
use std::time::Instant;

#[derive(Clone, Debug, PartialEq)]
pub enum DroneConnectionStatus {
    Online,
    SignalLost,
}

#[derive(Clone, Debug)]
pub struct DroneStatus {
    pub drone_id: u32,
    pub last_packet: Option<TelemetryPacket>,
    pub last_seen: Instant,
    pub alert_count: u32,
    pub status: DroneConnectionStatus,
    pub altitude_history: VecDeque<f64>,
    pub packet_count: u64,
}

impl DroneStatus {
    pub fn new(drone_id: u32) -> Self {
        DroneStatus {
            drone_id,
            last_packet: None,
            last_seen: Instant::now(),
            alert_count: 0,
            status: DroneConnectionStatus::Online,
            altitude_history: VecDeque::with_capacity(24),
            packet_count: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub enum AlertKind {
    AltitudeDrop,
    SpeedSpike,
    BatteryWarning,
    BatteryCritical,
    SignalLost,
    SignalRestored,
}

#[derive(Clone, Debug)]
pub struct Alert {
    pub drone_id: u32,
    pub timestamp: String,
    pub kind: AlertKind,
    pub message: String,
}

pub struct DashboardState {
    pub drones: HashMap<u32, DroneStatus>,
    pub alerts: VecDeque<Alert>,
    pub total_packets: u64,
    pub start_time: Instant,
    pub is_running: bool,
}

impl DashboardState {
    pub fn new() -> Self {
        DashboardState {
            drones: HashMap::new(),
            alerts: VecDeque::new(),
            total_packets: 0,
            start_time: Instant::now(),
            is_running: true,
        }
    }

    pub fn add_alert(&mut self, alert: Alert) {
        if let Some(drone) = self.drones.get_mut(&alert.drone_id) {
            drone.alert_count += 1;
        }
        if self.alerts.len() >= 200 {
            self.alerts.pop_front();
        }
        self.alerts.push_back(alert);
    }

    /// Returns true if the drone was previously SignalLost (i.e., signal was restored).
    pub fn update_drone(&mut self, packet: &TelemetryPacket, window_size: usize) -> bool {
        let entry = self
            .drones
            .entry(packet.drone_id)
            .or_insert_with(|| DroneStatus::new(packet.drone_id));

        let was_lost = entry.status == DroneConnectionStatus::SignalLost;

        entry.last_packet = Some(packet.clone());
        entry.last_seen = Instant::now();
        entry.status = DroneConnectionStatus::Online;
        entry.packet_count += 1;

        entry.altitude_history.push_back(packet.altitude);
        if entry.altitude_history.len() > window_size.max(24) {
            entry.altitude_history.pop_front();
        }

        self.total_packets += 1;
        was_lost
    }
}
