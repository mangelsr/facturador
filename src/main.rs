//! Aplicación de escritorio en Rust + Iced para facturación electrónica SRI (Ecuador).

use facturador::ui::FacturadorApp;
use tracing_subscriber::EnvFilter;

pub fn main() -> iced::Result {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("facturador=info,warn"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();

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
