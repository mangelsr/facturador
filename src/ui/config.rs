//! Vista de configuración del Emisor, Punto de Emisión, Certificado .p12 y SMTP.

use iced::widget::{
    button, checkbox, column, container, pick_list, row, rule, scrollable, space, text,
    text_input,
};
use iced::{Alignment, Element, Length};

use crate::app_service::InfoCertificado;
use crate::domain::Ambiente;
use crate::domain::identificacion::validar_ruc;
use crate::storage::models::{ConfigEmisor, ConfigSmtp};
use crate::ui::theme::{
    OpcionAmbiente, banner_ambiente_style, card_style, color_error, color_exito, soft_panel_style,
};

#[derive(Debug, Clone)]
pub enum ConfigMessage {
    RucChanged(String),
    RazonSocialChanged(String),
    NombreComercialChanged(String),
    DirMatrizChanged(String),
    DirEstabChanged(String),
    ObligadoToggled(bool),
    ContribEspecialChanged(String),
    RimpeChanged(String),
    AgenteRetChanged(String),
    AmbienteChanged(OpcionAmbiente),
    EstablecimientoChanged(String),
    PuntoEmisionChanged(String),
    SiguienteSecChanged(String),
    SeleccionarLogo,
    LogoElegido(Option<String>),
    SeleccionarP12,
    P12Elegido(Option<String>),
    P12PasswordChanged(String),
    VerificarYGuardarP12,
    GuardarEmisor,
    SmtpHabilitadoToggled(bool),
    SmtpHostChanged(String),
    SmtpPortChanged(String),
    SmtpUsuarioChanged(String),
    SmtpPassChanged(String),
    SmtpRemitenteNombreChanged(String),
    SmtpRemitenteCorreoChanged(String),
    SmtpTlsToggled(bool),
    GuardarSmtp,
    ProbarSmtp,
}

pub struct ConfigState {
    pub ruc: String,
    pub razon_social: String,
    pub nombre_comercial: String,
    pub dir_matriz: String,
    pub dir_establecimiento: String,
    pub obligado_contabilidad: bool,
    pub contribuyente_especial: String,
    pub contribuyente_rimpe: String,
    pub agente_retencion: String,
    pub ambiente: Ambiente,
    pub logo_path: String,
    pub p12_path: String,
    pub p12_password: String,
    pub info_certificado: Option<InfoCertificado>,
    pub establecimiento: String,
    pub punto_emision: String,
    pub siguiente_secuencial: String,
    pub smtp_habilitado: bool,
    pub smtp_host: String,
    pub smtp_port: String,
    pub smtp_usuario: String,
    pub smtp_password: String,
    pub smtp_remitente_nombre: String,
    pub smtp_remitente_correo: String,
    pub smtp_usar_tls: bool,
    pub probando_smtp: bool,
    pub mensaje_ok: Option<String>,
    pub mensaje_error: Option<String>,
}

impl Default for ConfigState {
    fn default() -> Self {
        Self {
            ruc: String::new(),
            razon_social: String::new(),
            nombre_comercial: String::new(),
            dir_matriz: String::new(),
            dir_establecimiento: String::new(),
            obligado_contabilidad: false,
            contribuyente_especial: String::new(),
            contribuyente_rimpe: String::new(),
            agente_retencion: String::new(),
            ambiente: Ambiente::Pruebas,
            logo_path: String::new(),
            p12_path: String::new(),
            p12_password: String::new(),
            info_certificado: None,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            siguiente_secuencial: "1".to_string(),
            smtp_habilitado: false,
            smtp_host: "smtp.gmail.com".to_string(),
            smtp_port: "587".to_string(),
            smtp_usuario: String::new(),
            smtp_password: String::new(),
            smtp_remitente_nombre: String::new(),
            smtp_remitente_correo: String::new(),
            smtp_usar_tls: true,
            probando_smtp: false,
            mensaje_ok: None,
            mensaje_error: None,
        }
    }
}

impl ConfigState {
    pub fn cargar_emisor(&mut self, e: &ConfigEmisor) {
        self.ruc = e.ruc.clone();
        self.razon_social = e.razon_social.clone();
        self.nombre_comercial = e.nombre_comercial.clone().unwrap_or_default();
        self.dir_matriz = e.dir_matriz.clone();
        self.dir_establecimiento = e.dir_establecimiento.clone();
        self.obligado_contabilidad = e.obligado_contabilidad;
        self.contribuyente_especial = e.contribuyente_especial.clone().unwrap_or_default();
        self.contribuyente_rimpe = e.contribuyente_rimpe.clone().unwrap_or_default();
        self.agente_retencion = e.agente_retencion.clone().unwrap_or_default();
        self.ambiente = e.ambiente;
        self.logo_path = e.logo_path.clone().unwrap_or_default();
        self.p12_path = e.p12_path.clone().unwrap_or_default();
    }

    pub fn cargar_smtp(&mut self, s: &ConfigSmtp) {
        self.smtp_habilitado = s.habilitado;
        self.smtp_host = s.host.clone();
        self.smtp_port = s.port.to_string();
        self.smtp_usuario = s.usuario.clone();
        self.smtp_remitente_nombre = s.remitente_nombre.clone();
        self.smtp_remitente_correo = s.remitente_correo.clone();
        self.smtp_usar_tls = s.usar_tls;
    }

    pub fn construir_emisor(&self) -> Result<ConfigEmisor, String> {
        validar_ruc(self.ruc.trim()).map_err(|e| format!("RUC inválido: {e}"))?;
        if self.razon_social.trim().is_empty() {
            return Err("La razón social es obligatoria.".to_string());
        }
        if self.dir_matriz.trim().is_empty() || self.dir_establecimiento.trim().is_empty() {
            return Err("Las direcciones matriz y establecimiento son obligatorias.".to_string());
        }
        Ok(ConfigEmisor {
            ruc: self.ruc.trim().to_string(),
            razon_social: self.razon_social.trim().to_string(),
            nombre_comercial: opt(&self.nombre_comercial),
            dir_matriz: self.dir_matriz.trim().to_string(),
            dir_establecimiento: self.dir_establecimiento.trim().to_string(),
            obligado_contabilidad: self.obligado_contabilidad,
            contribuyente_especial: opt(&self.contribuyente_especial),
            contribuyente_rimpe: opt(&self.contribuyente_rimpe),
            agente_retencion: opt(&self.agente_retencion),
            logo_path: opt(&self.logo_path),
            p12_path: opt(&self.p12_path),
            ambiente: self.ambiente,
        })
    }

    pub fn construir_smtp(&self) -> Result<ConfigSmtp, String> {
        let port = self
            .smtp_port
            .trim()
            .parse::<u16>()
            .map_err(|_| "El puerto SMTP debe ser un número válido (ej. 587 o 465).".to_string())?;
        Ok(ConfigSmtp {
            host: self.smtp_host.trim().to_string(),
            port,
            usuario: self.smtp_usuario.trim().to_string(),
            remitente_nombre: self.smtp_remitente_nombre.trim().to_string(),
            remitente_correo: self.smtp_remitente_correo.trim().to_string(),
            usar_tls: self.smtp_usar_tls,
            habilitado: self.smtp_habilitado,
        })
    }
}

fn opt(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

pub fn update_config_local(state: &mut ConfigState, msg: ConfigMessage) {
    state.mensaje_ok = None;
    state.mensaje_error = None;
    match msg {
        ConfigMessage::RucChanged(v) => state.ruc = v,
        ConfigMessage::RazonSocialChanged(v) => state.razon_social = v,
        ConfigMessage::NombreComercialChanged(v) => state.nombre_comercial = v,
        ConfigMessage::DirMatrizChanged(v) => state.dir_matriz = v,
        ConfigMessage::DirEstabChanged(v) => state.dir_establecimiento = v,
        ConfigMessage::ObligadoToggled(b) => state.obligado_contabilidad = b,
        ConfigMessage::ContribEspecialChanged(v) => state.contribuyente_especial = v,
        ConfigMessage::RimpeChanged(v) => state.contribuyente_rimpe = v,
        ConfigMessage::AgenteRetChanged(v) => state.agente_retencion = v,
        ConfigMessage::AmbienteChanged(a) => state.ambiente = a.0,
        ConfigMessage::EstablecimientoChanged(v) => state.establecimiento = v,
        ConfigMessage::PuntoEmisionChanged(v) => state.punto_emision = v,
        ConfigMessage::SiguienteSecChanged(v) => state.siguiente_secuencial = v,
        ConfigMessage::LogoElegido(Some(p)) => state.logo_path = p,
        ConfigMessage::P12Elegido(Some(p)) => {
            state.p12_path = p;
            state.info_certificado = None;
        }
        ConfigMessage::P12PasswordChanged(v) => state.p12_password = v,
        ConfigMessage::SmtpHabilitadoToggled(b) => state.smtp_habilitado = b,
        ConfigMessage::SmtpHostChanged(v) => state.smtp_host = v,
        ConfigMessage::SmtpPortChanged(v) => state.smtp_port = v,
        ConfigMessage::SmtpUsuarioChanged(v) => state.smtp_usuario = v,
        ConfigMessage::SmtpPassChanged(v) => state.smtp_password = v,
        ConfigMessage::SmtpRemitenteNombreChanged(v) => state.smtp_remitente_nombre = v,
        ConfigMessage::SmtpRemitenteCorreoChanged(v) => state.smtp_remitente_correo = v,
        ConfigMessage::SmtpTlsToggled(b) => state.smtp_usar_tls = b,
        ConfigMessage::LogoElegido(None)
        | ConfigMessage::P12Elegido(None)
        | ConfigMessage::SeleccionarLogo
        | ConfigMessage::SeleccionarP12
        | ConfigMessage::VerificarYGuardarP12
        | ConfigMessage::GuardarEmisor
        | ConfigMessage::GuardarSmtp
        | ConfigMessage::ProbarSmtp => {}
    }
}

pub fn view_config<'a>(state: &'a ConfigState) -> Element<'a, ConfigMessage> {
    let banner = container(
        row![
            text(match state.ambiente {
                Ambiente::Pruebas => "AMBIENTE ACTIVO: PRUEBAS (sin validez tributaria)",
                Ambiente::Produccion => "AMBIENTE ACTIVO: PRODUCCIÓN (facturas reales ante el SRI)",
            })
            .size(14),
            space::horizontal(),
            pick_list(
                OpcionAmbiente::TODOS,
                Some(OpcionAmbiente(state.ambiente)),
                ConfigMessage::AmbienteChanged,
            )
            .width(Length::Fixed(270.0)),
        ]
        .align_y(Alignment::Center),
    )
    .padding(12)
    .style(banner_ambiente_style(state.ambiente))
    .width(Length::Fill);

    let emisor_card = container(
        column![
            text("Datos del Emisor y Punto de Emisión").size(16),
            row![
                text_input("RUC (13 dígitos)", &state.ruc)
                    .on_input(ConfigMessage::RucChanged)
                    .width(Length::Fixed(180.0)),
                text_input("Razón social", &state.razon_social)
                    .on_input(ConfigMessage::RazonSocialChanged)
                    .width(Length::Fill),
                text_input("Nombre comercial (opcional)", &state.nombre_comercial)
                    .on_input(ConfigMessage::NombreComercialChanged)
                    .width(Length::Fill),
            ]
            .spacing(8),
            row![
                text_input("Dirección matriz", &state.dir_matriz)
                    .on_input(ConfigMessage::DirMatrizChanged)
                    .width(Length::Fill),
                text_input("Dirección establecimiento", &state.dir_establecimiento)
                    .on_input(ConfigMessage::DirEstabChanged)
                    .width(Length::Fill),
            ]
            .spacing(8),
            row![
                text_input("Contribuyente Especial (opc.)", &state.contribuyente_especial)
                    .on_input(ConfigMessage::ContribEspecialChanged)
                    .width(Length::Fill),
                text_input("Régimen RIMPE (opc.)", &state.contribuyente_rimpe)
                    .on_input(ConfigMessage::RimpeChanged)
                    .width(Length::Fill),
                text_input("Agente Retención Res. (opc.)", &state.agente_retencion)
                    .on_input(ConfigMessage::AgenteRetChanged)
                    .width(Length::Fill),
                checkbox(state.obligado_contabilidad)
                    .label("Obligado contabilidad")
                    .on_toggle(ConfigMessage::ObligadoToggled),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            rule::horizontal(1),
            row![
                text("Establecimiento:").size(13),
                text_input("001", &state.establecimiento)
                    .on_input(ConfigMessage::EstablecimientoChanged)
                    .width(Length::Fixed(65.0)),
                text("Punto Emisión:").size(13),
                text_input("001", &state.punto_emision)
                    .on_input(ConfigMessage::PuntoEmisionChanged)
                    .width(Length::Fixed(65.0)),
                text("Siguiente Secuencial:").size(13),
                text_input("1", &state.siguiente_secuencial)
                    .on_input(ConfigMessage::SiguienteSecChanged)
                    .width(Length::Fixed(90.0)),
                space::horizontal(),
                text(if state.logo_path.is_empty() {
                    "Sin logo"
                } else {
                    "Logo configurado"
                })
                .size(12),
                button(text("Elegir Logo").size(12))
                    .style(button::secondary)
                    .on_press(ConfigMessage::SeleccionarLogo),
                button(text("Guardar Emisor").size(13))
                    .style(button::primary)
                    .on_press(ConfigMessage::GuardarEmisor),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10),
    )
    .padding(16)
    .style(card_style)
    .width(Length::Fill);

    let mut p12_col = column![
        text("Certificado de Firma Electrónica (.p12 / .pfx)").size(16),
        row![
            text_input("Ruta al archivo .p12", &state.p12_path)
                .on_input(|s| ConfigMessage::P12Elegido(Some(s)))
                .width(Length::Fill),
            button(text("Elegir .p12").size(13))
                .style(button::secondary)
                .on_press(ConfigMessage::SeleccionarP12),
            text_input("Contraseña del .p12", &state.p12_password)
                .secure(true)
                .on_input(ConfigMessage::P12PasswordChanged)
                .width(Length::Fixed(210.0)),
            button(text("Verificar y Guardar Clave").size(13))
                .style(button::primary)
                .on_press(ConfigMessage::VerificarYGuardarP12),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(10);

    if let Some(info) = &state.info_certificado {
        p12_col = p12_col.push(
            container(
                column![
                    text(format!("Titular: {}", info.titular)).size(12),
                    text(format!("Emisor: {}", info.emisor)).size(12),
                    text(format!(
                        "Serial (decimal): {} | Vigencia: {} -> {}",
                        info.serial_decimal, info.valido_desde, info.valido_hasta
                    ))
                    .size(12),
                ]
                .spacing(4),
            )
            .padding(10)
            .style(soft_panel_style)
            .width(Length::Fill),
        );
    }

    let p12_card = container(p12_col)
        .padding(16)
        .style(card_style)
        .width(Length::Fill);

    let smtp_card = container(
        column![
            row![
                text("Correo Electrónico (SMTP)").size(16),
                space::horizontal(),
                checkbox(state.smtp_habilitado)
                    .label("Habilitar envío automático")
                    .on_toggle(ConfigMessage::SmtpHabilitadoToggled),
            ]
            .align_y(Alignment::Center),
            row![
                text_input("Servidor SMTP (ej. smtp.gmail.com)", &state.smtp_host)
                    .on_input(ConfigMessage::SmtpHostChanged)
                    .width(Length::Fill),
                text_input("Puerto", &state.smtp_port)
                    .on_input(ConfigMessage::SmtpPortChanged)
                    .width(Length::Fixed(80.0)),
                checkbox(state.smtp_usar_tls)
                    .label("Usar TLS/STARTTLS")
                    .on_toggle(ConfigMessage::SmtpTlsToggled),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text_input("Usuario SMTP", &state.smtp_usuario)
                    .on_input(ConfigMessage::SmtpUsuarioChanged)
                    .width(Length::Fill),
                text_input("Contraseña / App Password", &state.smtp_password)
                    .secure(true)
                    .on_input(ConfigMessage::SmtpPassChanged)
                    .width(Length::Fill),
            ]
            .spacing(8),
            row![
                text_input("Nombre del remitente", &state.smtp_remitente_nombre)
                    .on_input(ConfigMessage::SmtpRemitenteNombreChanged)
                    .width(Length::Fill),
                text_input("Correo del remitente", &state.smtp_remitente_correo)
                    .on_input(ConfigMessage::SmtpRemitenteCorreoChanged)
                    .width(Length::Fill),
                button(text("Guardar SMTP").size(13))
                    .style(button::primary)
                    .on_press(ConfigMessage::GuardarSmtp),
                {
                    let mut b = button(text(if state.probando_smtp {
                        "Probando..."
                    } else {
                        "Probar conexión"
                    }).size(13))
                    .style(button::secondary);
                    if !state.probando_smtp {
                        b = b.on_press(ConfigMessage::ProbarSmtp);
                    }
                    b
                },
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10),
    )
    .padding(16)
    .style(card_style)
    .width(Length::Fill);

    let mut root = column![banner, emisor_card, p12_card, smtp_card].spacing(14);
    if let Some(ok) = &state.mensaje_ok {
        root = root.push(text(ok).size(14).color(color_exito()));
    }
    if let Some(err) = &state.mensaje_error {
        root = root.push(text(err).size(14).color(color_error()));
    }

    scrollable(root).height(Length::Fill).into()
}
