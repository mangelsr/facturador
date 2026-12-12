//! Aplicación de escritorio en Rust + Iced para facturación electrónica SRI (Ecuador).

use facturador::ui::FacturadorApp;
use facturador::ui::theme::app_theme;

pub fn main() -> iced::Result {
    iced::application(FacturadorApp::new, FacturadorApp::update, FacturadorApp::view)
        .title("Facturador SRI — Escritorio")
        .subscription(FacturadorApp::subscription)
        .theme(app_theme())
        .window(iced::window::Settings {
            size: iced::Size::new(1240.0, 800.0),
            min_size: Some(iced::Size::new(980.0, 650.0)),
            ..Default::default()
        })
        .run()
}
