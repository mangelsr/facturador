//! Aplicación de escritorio en Rust + Iced para facturación electrónica SRI (Ecuador).

use facturador::ui::FacturadorApp;
use iced::Theme;

pub fn main() -> iced::Result {
    iced::application(FacturadorApp::new, FacturadorApp::update, FacturadorApp::view)
        .title("Facturador SRI — Escritorio")
        .subscription(FacturadorApp::subscription)
        .theme(Theme::Light)
        .window(iced::window::Settings {
            size: iced::Size::new(1180.0, 760.0),
            min_size: Some(iced::Size::new(920.0, 620.0)),
            ..Default::default()
        })
        .run()
}
