//! Aplicación de escritorio en Rust + Iced para facturación electrónica SRI (Ecuador).

use iced::widget::{button, center, column, container, row, text};
use iced::{Alignment, Element, Length, Task, Theme};

use chrono::Local;
use facturador::domain::{
    Ambiente, DetalleFactura, FacturaBorrador, TarifaIva, TipoIdentificacion,
};
use facturador::sri::clave_acceso::{DatosClaveAcceso, generar_clave_acceso};
use facturador::sri::xml::generar_xml_factura;
use rust_decimal::Decimal;

pub fn main() -> iced::Result {
    iced::application(FacturadorApp::new, FacturadorApp::update, FacturadorApp::view)
        .title("Facturador SRI — Escritorio")
        .theme(Theme::Light)
        .window(iced::window::Settings {
            size: iced::Size::new(1024.0, 680.0),
            min_size: Some(iced::Size::new(800.0, 540.0)),
            ..Default::default()
        })
        .run()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Vista {
    Emitir,
    Historial,
    Catalogos,
    Configuracion,
}

struct FacturadorApp {
    vista_actual: Vista,
    xml_preview: Option<String>,
    estado: String,
}

#[derive(Debug, Clone)]
enum Message {
    CambiarVista(Vista),
    GenerarXmlDemo,
}

impl FacturadorApp {
    fn new() -> (Self, Task<Message>) {
        (
            Self {
                vista_actual: Vista::Emitir,
                xml_preview: None,
                estado: "Fase 0 lista: núcleo XML v2.1.0 + firma XAdES-BES verificados.".to_string(),
            },
            Task::none(),
        )
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::CambiarVista(vista) => {
                self.vista_actual = vista;
            }
            Message::GenerarXmlDemo => {
                let fecha = Local::now().date_naive();
                let clave_acceso = generar_clave_acceso(&DatosClaveAcceso {
                    fecha_emision: fecha,
                    codigo_documento: "01".to_string(),
                    ruc_emisor: "1790016919001".to_string(),
                    ambiente: Ambiente::Pruebas,
                    establecimiento: "001".to_string(),
                    punto_emision: "001".to_string(),
                    secuencial: 1,
                    codigo_numerico: "12345678".to_string(),
                })
                .unwrap_or_default();

                let demo = FacturaBorrador {
                    ambiente: Ambiente::Pruebas,
                    razon_social_emisor: "EMISOR DE PRUEBA S.A.".to_string(),
                    nombre_comercial_emisor: None,
                    ruc_emisor: "1790016919001".to_string(),
                    clave_acceso,
                    establecimiento: "001".to_string(),
                    punto_emision: "001".to_string(),
                    secuencial: "000000001".to_string(),
                    dir_matriz: "Quito, Ecuador".to_string(),
                    dir_establecimiento: "Quito, Ecuador".to_string(),
                    contribuyente_especial: None,
                    obligado_contabilidad: false,
                    contribuyente_rimpe: None,
                    agente_retencion: None,
                    fecha_emision: fecha,
                    tipo_identificacion_comprador: TipoIdentificacion::ConsumidorFinal,
                    razon_social_comprador: "CONSUMIDOR FINAL".to_string(),
                    identificacion_comprador: "9999999999999".to_string(),
                    direccion_comprador: None,
                    correo_comprador: None,
                    propina: Decimal::ZERO,
                    formas_pago: vec![],
                    detalles: vec![DetalleFactura {
                        codigo_principal: "ITEM-01".to_string(),
                        codigo_auxiliar: None,
                        descripcion: "Servicio de prueba".to_string(),
                        cantidad: Decimal::ONE,
                        precio_unitario: Decimal::from(10),
                        descuento: Decimal::ZERO,
                        tarifa_iva: TarifaIva::Quince,
                    }],
                    info_adicional: vec![],
                };
                match generar_xml_factura(&demo) {
                    Ok(xml) => {
                        self.xml_preview = Some(xml);
                        self.estado = "XML v2.1.0 de prueba generado correctamente.".to_string();
                    }
                    Err(e) => {
                        self.estado = format!("Error: {e}");
                    }
                }
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let nav = row![
            nav_button("Emitir Factura", Vista::Emitir, self.vista_actual),
            nav_button("Historial", Vista::Historial, self.vista_actual),
            nav_button("Catálogos", Vista::Catalogos, self.vista_actual),
            nav_button("Configuración", Vista::Configuracion, self.vista_actual),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let contenido: Element<'_, Message> = match self.vista_actual {
            Vista::Emitir => {
                let mut col = column![
                    text("Emitir Factura Electrónica (SRI v2.1.0)").size(24),
                    text(&self.estado).size(14),
                    button("Generar XML de prueba (PoC)").on_press(Message::GenerarXmlDemo),
                ]
                .spacing(16);

                if let Some(xml) = &self.xml_preview {
                    col = col.push(
                        container(text(xml).size(12))
                            .padding(12)
                            .width(Length::Fill),
                    );
                }

                col.into()
            }
            Vista::Historial => center(text("Historial de facturas — Próxima fase (Fase 2 / 4)")).into(),
            Vista::Catalogos => center(text("Catálogos de clientes y productos — Próxima fase (Fase 2 / 4)")).into(),
            Vista::Configuracion => center(text("Configuración de emisor, .p12 y ambiente SRI — Próxima fase (Fase 2 / 4)")).into(),
        };

        column![
            container(nav).padding(16).width(Length::Fill),
            container(contenido)
                .padding(24)
                .width(Length::Fill)
                .height(Length::Fill),
        ]
        .into()
    }
}

fn nav_button<'a>(label: &'a str, target: Vista, actual: Vista) -> Element<'a, Message> {
    let btn = button(text(label));
    if target == actual {
        btn.style(button::primary)
    } else {
        btn.style(button::secondary)
    }
    .on_press(Message::CambiarVista(target))
    .into()
}
