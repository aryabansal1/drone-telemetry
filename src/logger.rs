use std::fs::OpenOptions;
use std::io::Write;
use std::sync::mpsc;

pub fn run_logger(rx: mpsc::Receiver<String>, log_path: &str) {
    let mut file = match OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
    {
        Ok(f) => f,
        Err(e) => {
            eprintln!("Logger: could not open {}: {}", log_path, e);
            return;
        }
    };

    while let Ok(msg) = rx.recv() {
        let _ = writeln!(file, "{}", msg);
        let _ = file.flush();
    }
}
