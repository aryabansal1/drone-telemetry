use anyhow::Result;
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize, Clone, Debug)]
pub struct Config {
    pub server: ServerConfig,
    pub simulation: SimulationConfig,
    pub detection: DetectionConfig,
    pub logging: LoggingConfig,
}

#[derive(Deserialize, Clone, Debug)]
pub struct ServerConfig {
    pub address: String,
    pub port: u16,
}

#[derive(Deserialize, Clone, Debug)]
pub struct SimulationConfig {
    pub num_drones: usize,
    pub num_workers: usize,
    pub send_interval_ms: u64,
}

#[derive(Deserialize, Clone, Debug)]
pub struct DetectionConfig {
    pub altitude_drop_threshold: f64,
    pub speed_spike_threshold: f64,
    pub battery_warning_threshold: f64,
    pub battery_critical_threshold: f64,
    pub signal_lost_seconds: u64,
    pub rolling_window: usize,
}

#[derive(Deserialize, Clone, Debug)]
pub struct LoggingConfig {
    pub alert_log_file: Option<String>,
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)?;
        let config: Config = toml::from_str(&content)?;
        Ok(config)
    }

    pub fn default_config() -> Self {
        Config {
            server: ServerConfig {
                address: "127.0.0.1".to_string(),
                port: 7878,
            },
            simulation: SimulationConfig {
                num_drones: 5,
                num_workers: 3,
                send_interval_ms: 500,
            },
            detection: DetectionConfig {
                altitude_drop_threshold: 30.0,
                speed_spike_threshold: 15.0,
                battery_warning_threshold: 20.0,
                battery_critical_threshold: 10.0,
                signal_lost_seconds: 5,
                rolling_window: 10,
            },
            logging: LoggingConfig {
                alert_log_file: Some("alerts.log".to_string()),
            },
        }
    }

    pub fn server_addr(&self) -> String {
        format!("{}:{}", self.server.address, self.server.port)
    }
}
