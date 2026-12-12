//! Aplicación de escritorio en Rust + Iced para facturación electrónica SRI (Ecuador).

use std::fs::OpenOptions;
use std::sync::Mutex;

use facturador::storage::files::RutasApp;
use facturador::ui::FacturadorApp;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::writer::{BoxMakeWriter, MakeWriterExt};

fn configurar_logging() {
    const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("facturador=info,warn"));
    let writer = match RutasApp::sistema()
        .and_then(|r| r.rotar_log_si_excede(MAX_LOG_BYTES))
        .and_then(|p| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
                .map_err(|e| facturador::storage::StorageError::Io(e.to_string()))
        }) {
        Ok(file) => BoxMakeWriter::new(std::io::stderr.and(Mutex::new(file))),
        Err(_) => BoxMakeWriter::new(std::io::stderr),
    };
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .try_init();
}

pub fn main() -> iced::Result {
    configurar_logging();

    iced::application(FacturadorApp::new, FacturadorApp::update, FacturadorApp::view)
        .title("Facturador SRI — Escritorio")
        .subscription(FacturadorApp::subscription)
        .theme(FacturadorApp::theme)
        .window(iced::window::Settings {
            size: iced::Size::new(1240.0, 800.0),
            min_size: Some(iced::Size::new(980.0, 650.0)),
            ..Default::default()
        })
        .run()
}
