use crate::config::Config;
use crate::telemetry::TelemetryPacket;
use chrono::Utc;
use rand::{Rng, SeedableRng, rngs::SmallRng};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::time::sleep;

pub async fn run_drone(drone_id: u32, config: Config) {
    let addr = config.server_addr();

    // Retry until the server is up.
    let mut stream = loop {
        match TcpStream::connect(&addr).await {
            Ok(s) => break s,
            Err(_) => sleep(Duration::from_millis(200)).await,
        }
    };

    // SmallRng is Send, unlike ThreadRng, so it's safe to hold across await points.
    let mut rng = SmallRng::from_entropy();

    let mut altitude = 80.0 + rng.gen_range(0.0..120.0_f64);
    let mut speed = 5.0 + rng.gen_range(0.0..10.0_f64);
    let mut lat: f64 = 37.3 + rng.gen_range(0.0..0.4_f64);
    let mut lon: f64 = -122.1 + rng.gen_range(0.0..0.4_f64);
    let mut battery: f64 = 75.0 + rng.gen_range(0.0..25.0_f64);

    let interval = Duration::from_millis(config.simulation.send_interval_ms);

    loop {
        // Normal drift.
        altitude += rng.gen_range(-2.0..2.0_f64);
        altitude = altitude.clamp(0.0, 400.0);

        speed += rng.gen_range(-0.8..0.8_f64);
        speed = speed.clamp(0.0, 40.0);

        lat += rng.gen_range(-0.00008..0.00008_f64);
        lon += rng.gen_range(-0.00008..0.00008_f64);

        // Battery drains slowly over time.
        battery -= rng.gen_range(0.02..0.12_f64);
        battery = battery.max(0.0);

        // Inject anomalies with low probability so they're interesting but not constant.
        if rng.gen_bool(0.025) {
            altitude -= rng.gen_range(30.0..70.0_f64);
            altitude = altitude.max(0.0);
        }
        if rng.gen_bool(0.025) {
            speed += rng.gen_range(15.0..28.0_f64);
            speed = speed.min(40.0);
        }

        let packet = TelemetryPacket {
            drone_id,
            timestamp_ms: Utc::now().timestamp_millis(),
            altitude,
            speed,
            lat,
            lon,
            battery,
        };

        let mut json = match serde_json::to_string(&packet) {
            Ok(j) => j,
            Err(_) => continue,
        };
        json.push('\n');

        if stream.write_all(json.as_bytes()).await.is_err() {
            // Try to reconnect.
            loop {
                sleep(Duration::from_millis(500)).await;
                match TcpStream::connect(&addr).await {
                    Ok(s) => {
                        stream = s;
                        break;
                    }
                    Err(_) => {}
                }
            }
        }

        sleep(interval).await;
    }
}
