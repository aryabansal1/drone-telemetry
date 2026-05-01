use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TelemetryPacket {
    pub drone_id: u32,
    pub timestamp_ms: i64,
    pub altitude: f64,
    pub speed: f64,
    pub lat: f64,
    pub lon: f64,
    pub battery: f64,
}
