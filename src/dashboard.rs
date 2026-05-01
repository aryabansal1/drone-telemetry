use crate::state::{AlertKind, DashboardState, DroneConnectionStatus};
use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyModifiers},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Paragraph, Row, Table, Wrap},
    Terminal,
};
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub fn run_dashboard(state: Arc<Mutex<DashboardState>>) -> anyhow::Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let tick = Duration::from_millis(150);
    let mut last_tick = Instant::now();

    loop {
        terminal.draw(|f| {
            let st = state.lock().unwrap();
            draw_ui(f, &st);
        })?;

        let timeout = tick.saturating_sub(last_tick.elapsed());
        if event::poll(timeout)? {
            if let Event::Key(key) = event::read()? {
                match (key.code, key.modifiers) {
                    (KeyCode::Char('q'), _)
                    | (KeyCode::Char('Q'), _)
                    | (KeyCode::Esc, _)
                    | (KeyCode::Char('c'), KeyModifiers::CONTROL) => {
                        let mut st = state.lock().unwrap();
                        st.is_running = false;
                        break;
                    }
                    _ => {}
                }
            }
        }

        if last_tick.elapsed() >= tick {
            last_tick = Instant::now();
        }
    }

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    Ok(())
}

fn draw_ui(f: &mut ratatui::Frame, state: &DashboardState) {
    let area = f.area();

    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),  // header bar
            Constraint::Min(8),     // fleet table
            Constraint::Length(11), // alerts
            Constraint::Length(4),  // altitude sparklines
        ])
        .split(area);

    // ── Header ────────────────────────────────────────────────────────────────
    let up = state.start_time.elapsed().as_secs();
    let header_text = format!(
        " DRONE TELEMETRY MONITOR  │  Uptime: {:02}:{:02}:{:02}  │  Packets: {}  │  Drones: {}  │  Press Q to quit ",
        up / 3600,
        (up % 3600) / 60,
        up % 60,
        state.total_packets,
        state.drones.len(),
    );
    let header = Paragraph::new(header_text).style(
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    ).block(Block::default().borders(Borders::ALL));
    f.render_widget(header, vertical[0]);

    // ── Fleet Status Table ────────────────────────────────────────────────────
    let col_hdrs = ["ID", "STATUS", "ALT (m)", "SPD (m/s)", "BAT %", "LAT", "LON", "PKTS", "ALERTS"]
        .iter()
        .map(|h| {
            Cell::from(*h).style(
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )
        });
    let table_header = Row::new(col_hdrs).height(1).bottom_margin(1);

    let mut drone_ids: Vec<u32> = state.drones.keys().copied().collect();
    drone_ids.sort_unstable();

    let rows: Vec<Row> = if drone_ids.is_empty() {
        vec![Row::new(vec![Cell::from("  Waiting for drone connections…")])]
    } else {
        drone_ids
            .iter()
            .map(|id| {
                let drone = &state.drones[id];

                let (status_str, status_style) = match drone.status {
                    DroneConnectionStatus::Online => (
                        "● ONLINE",
                        Style::default().fg(Color::Green),
                    ),
                    DroneConnectionStatus::SignalLost => (
                        "✖ LOST  ",
                        Style::default()
                            .fg(Color::Red)
                            .add_modifier(Modifier::BOLD),
                    ),
                };

                let (alt, spd, bat_str, lat, lon) = match &drone.last_packet {
                    Some(p) => (
                        format!("{:.1}", p.altitude),
                        format!("{:.1}", p.speed),
                        format!("{:.0}", p.battery),
                        format!("{:.4}", p.lat),
                        format!("{:.4}", p.lon),
                    ),
                    None => (
                        "---".into(),
                        "---".into(),
                        "---".into(),
                        "---".into(),
                        "---".into(),
                    ),
                };

                let bat_style = match &drone.last_packet {
                    Some(p) if p.battery <= 10.0 => {
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)
                    }
                    Some(p) if p.battery <= 20.0 => Style::default().fg(Color::Yellow),
                    Some(_) => Style::default().fg(Color::Green),
                    None => Style::default(),
                };

                let alert_style = if drone.alert_count > 0 {
                    Style::default().fg(Color::Red)
                } else {
                    Style::default().fg(Color::DarkGray)
                };

                Row::new(vec![
                    Cell::from(format!("{:03}", id)),
                    Cell::from(status_str).style(status_style),
                    Cell::from(alt),
                    Cell::from(spd),
                    Cell::from(bat_str).style(bat_style),
                    Cell::from(lat),
                    Cell::from(lon),
                    Cell::from(drone.packet_count.to_string()),
                    Cell::from(drone.alert_count.to_string()).style(alert_style),
                ])
            })
            .collect()
    };

    let widths = [
        Constraint::Length(5),
        Constraint::Length(10),
        Constraint::Length(10),
        Constraint::Length(12),
        Constraint::Length(8),
        Constraint::Length(10),
        Constraint::Length(10),
        Constraint::Length(8),
        Constraint::Length(8),
    ];

    let table = Table::new(rows, widths)
        .header(table_header)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Fleet Status "),
        );
    f.render_widget(table, vertical[1]);

    // ── Alert Feed ────────────────────────────────────────────────────────────
    let alert_lines: Vec<Line> = state
        .alerts
        .iter()
        .rev()
        .take(9)
        .map(|a| {
            let color = match a.kind {
                AlertKind::AltitudeDrop => Color::Yellow,
                AlertKind::SpeedSpike => Color::Cyan,
                AlertKind::BatteryWarning => Color::LightYellow,
                AlertKind::BatteryCritical => Color::Red,
                AlertKind::SignalLost => Color::Magenta,
                AlertKind::SignalRestored => Color::Green,
            };
            Line::from(Span::styled(
                format!("[{}] {}", a.timestamp, a.message),
                Style::default().fg(color),
            ))
        })
        .collect();

    let alerts_widget = Paragraph::new(alert_lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" Alerts  (total: {}) ", state.alerts.len())),
        )
        .wrap(Wrap { trim: true });
    f.render_widget(alerts_widget, vertical[2]);

    // ── Altitude Sparklines ───────────────────────────────────────────────────
    // One mini bar-chart per drone across the bottom strip.
    let spark_area = vertical[3];

    if drone_ids.is_empty() {
        let waiting = Paragraph::new("  Waiting for data…")
            .block(Block::default().borders(Borders::ALL).title(" Altitude History "))
            .style(Style::default().fg(Color::DarkGray));
        f.render_widget(waiting, spark_area);
        return;
    }

    // Split the bottom strip evenly across drones (up to 8 shown).
    let shown: Vec<u32> = drone_ids.iter().copied().take(8).collect();
    let constraints: Vec<Constraint> = shown
        .iter()
        .map(|_| Constraint::Ratio(1, shown.len() as u32))
        .collect();

    let spark_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(constraints)
        .split(spark_area);

    let bars = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

    for (i, id) in shown.iter().enumerate() {
        let drone = &state.drones[id];
        let history = &drone.altitude_history;

        let bar_str: String = history
            .iter()
            .map(|&alt| {
                let clamped = alt.clamp(0.0, 400.0);
                let idx = ((clamped / 400.0) * 7.0).round() as usize;
                bars[idx.min(7)]
            })
            .collect();

        let color = match drone.status {
            DroneConnectionStatus::Online => Color::Green,
            DroneConnectionStatus::SignalLost => Color::Red,
        };

        let panel = Paragraph::new(bar_str)
            .style(Style::default().fg(color))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!(" D-{:03} ALT ", id)),
            );
        f.render_widget(panel, spark_cols[i]);
    }
}
