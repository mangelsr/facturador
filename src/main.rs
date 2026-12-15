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

fn parsear_puerto_cli(args: &[String]) -> Option<u16> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if let Some(val) = arg.strip_prefix("--port=") {
            return val.parse::<u16>().ok();
        }
        if arg == "--port" || arg == "-p" {
            return iter.next().and_then(|v| v.parse::<u16>().ok());
        }
    }
    None
}

pub fn main() -> iced::Result {
    configurar_logging();

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Facturador SRI — Escritorio\n\n\
             Uso:\n\
             \tfacturador              Inicia la aplicación gráfica de escritorio\n\
             \tfacturador --mcp        Inicia el servidor MCP por stdio (solo pre-carga)\n\
             \t  --port <PUERTO>       Puerto HTTP local del escritorio a sincronizar (defecto: 8787)"
        );
        return Ok(());
    }

    if args.iter().any(|a| a == "--mcp" || a == "mcp") {
        let puerto_override = parsear_puerto_cli(&args);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("no se pudo iniciar runtime tokio para MCP");
        if let Err(err) = rt.block_on(facturador::mcp::ejecutar_mcp_stdio_sistema(puerto_override)) {
            eprintln!("Error en servidor MCP stdio: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }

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
