//! Vista de configuración del Emisor, Punto de Emisión, Certificado .p12 y SMTP.

use iced::widget::{
    button, checkbox, column, container, pick_list, row, rule, scrollable, space, text,
    text_input,
};
use iced::{Alignment, Element, Length};

use crate::app_service::InfoCertificado;
use crate::domain::Ambiente;
use crate::domain::identificacion::validar_ruc;
use crate::mcp::MCP_DEFAULT_PORT;
use crate::storage::models::{ConfigEmisor, ConfigSmtp, PuntoEmision};
use crate::ui::theme::{
    OpcionAmbiente, alert_error_style, alert_success_style, banner_ambiente_style, card_style,
    input_rounded_style, pick_rounded_style, primary_btn_style, secondary_btn_style,
    text_muted_style,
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
    SiguienteSecNcChanged(String),
    SiguienteSecRetChanged(String),
    SeleccionarPuntoEmision(usize),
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
    McpHabilitadoToggled(bool),
    McpPuertoChanged(String),
    GuardarMcp,
    CopiarConfigMcpHttp,
    CopiarConfigMcpStdio,
    CopiarRutaLog,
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
    pub puntos_emision: Vec<PuntoEmision>,
    pub establecimiento: String,
    pub punto_emision: String,
    pub siguiente_secuencial: String,
    pub siguiente_sec_nc: String,
    pub siguiente_sec_ret: String,
    pub smtp_habilitado: bool,
    pub smtp_host: String,
    pub smtp_port: String,
    pub smtp_usuario: String,
    pub smtp_password: String,
    pub smtp_remitente_nombre: String,
    pub smtp_remitente_correo: String,
    pub smtp_usar_tls: bool,
    pub probando_smtp: bool,
    pub mcp_habilitado: bool,
    pub mcp_puerto: String,
    pub mcp_estado: String,
    pub mcp_precargas_sesion: usize,
    pub log_path: String,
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
            puntos_emision: Vec::new(),
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            siguiente_secuencial: "1".to_string(),
            siguiente_sec_nc: "1".to_string(),
            siguiente_sec_ret: "1".to_string(),
            smtp_habilitado: false,
            smtp_host: "smtp.gmail.com".to_string(),
            smtp_port: "587".to_string(),
            smtp_usuario: String::new(),
            smtp_password: String::new(),
            smtp_remitente_nombre: String::new(),
            smtp_remitente_correo: String::new(),
            smtp_usar_tls: true,
            probando_smtp: false,
            mcp_habilitado: true,
            mcp_puerto: MCP_DEFAULT_PORT.to_string(),
            mcp_estado: "Detenido".to_string(),
            mcp_precargas_sesion: 0,
            log_path: String::new(),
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

    pub fn validar_puerto_mcp(&self) -> Result<u16, String> {
        let port = self
            .mcp_puerto
            .trim()
            .parse::<u16>()
            .map_err(|_| "El puerto MCP debe ser un número entero válido.".to_string())?;
        if port < 1024 {
            return Err("El puerto MCP debe estar entre 1024 y 65535.".to_string());
        }
        Ok(port)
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
        ConfigMessage::SiguienteSecNcChanged(v) => state.siguiente_sec_nc = v,
        ConfigMessage::SiguienteSecRetChanged(v) => state.siguiente_sec_ret = v,
        ConfigMessage::SeleccionarPuntoEmision(idx) => {
            if let Some(p) = state.puntos_emision.get(idx) {
                state.establecimiento = p.establecimiento.clone();
                state.punto_emision = p.punto_emision.clone();
                state.siguiente_secuencial = p.siguiente_secuencial.to_string();
                state.siguiente_sec_nc = p.siguiente_secuencial_nc.to_string();
                state.siguiente_sec_ret = p.siguiente_secuencial_ret.to_string();
            }
        }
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
        ConfigMessage::McpHabilitadoToggled(b) => state.mcp_habilitado = b,
        ConfigMessage::McpPuertoChanged(v) => state.mcp_puerto = v,
        ConfigMessage::LogoElegido(None)
        | ConfigMessage::P12Elegido(None)
        | ConfigMessage::SeleccionarLogo
        | ConfigMessage::SeleccionarP12
        | ConfigMessage::VerificarYGuardarP12
        | ConfigMessage::GuardarEmisor
        | ConfigMessage::GuardarSmtp
        | ConfigMessage::ProbarSmtp
        | ConfigMessage::GuardarMcp
        | ConfigMessage::CopiarConfigMcpHttp
        | ConfigMessage::CopiarConfigMcpStdio
        | ConfigMessage::CopiarRutaLog => {}
    }
}

pub fn view_config<'a>(state: &'a ConfigState) -> Element<'a, ConfigMessage> {
    let banner = container(
        row![
            column![
                text(match state.ambiente {
                    Ambiente::Pruebas => "AMBIENTE DE PRUEBAS (Sin validez tributaria)",
                    Ambiente::Produccion => "AMBIENTE DE PRODUCCIÓN (Emisión oficial ante el SRI)",
                })
                .size(14),
                text("Recuerda pulsar 'Guardar Emisor' después de cambiar el ambiente.")
                    .size(11),
            ]
            .spacing(2),
            space::horizontal(),
            pick_list(
                OpcionAmbiente::TODOS,
                Some(OpcionAmbiente(state.ambiente)),
                ConfigMessage::AmbienteChanged,
            )
            .style(pick_rounded_style)
            .width(Length::Fixed(275.0)),
        ]
        .align_y(Alignment::Center),
    )
    .padding(14)
    .style(banner_ambiente_style(state.ambiente))
    .width(Length::Fill);

    let emisor_card = container(
        column![
            text("Datos del Emisor y Secuencial").size(16),
            row![
                column![
                    text("RUC (13 dígitos)").size(11).style(text_muted_style),
                    text_input("1790016919001", &state.ruc)
                        .style(input_rounded_style)
                        .on_input(ConfigMessage::RucChanged)
                        .width(Length::Fixed(180.0)),
                ]
                .spacing(4),
                column![
                    text("Razón Social").size(11).style(text_muted_style),
                    text_input("Razón social registrada en el SRI", &state.razon_social)
                        .style(input_rounded_style)
                        .on_input(ConfigMessage::RazonSocialChanged)
                        .width(Length::Fill),
                ]
                .spacing(4)
                .width(Length::Fill),
                column![
                    text("Nombre Comercial (opcional)").size(11).style(text_muted_style),
                    text_input("Nombre comercial", &state.nombre_comercial)
                        .style(input_rounded_style)
                        .on_input(ConfigMessage::NombreComercialChanged)
                        .width(Length::Fill),
                ]
                .spacing(4)
                .width(Length::Fill),
            ]
            .spacing(10),
            row![
                column![
                    text("Dirección Matriz").size(11).style(text_muted_style),
                    text_input("Dirección matriz", &state.dir_matriz)
                        .style(input_rounded_style)
                        .on_input(ConfigMessage::DirMatrizChanged)
                        .width(Length::Fill),
                ]
                .spacing(4)
                .width(Length::Fill),
                column![
                    text("Dirección Establecimiento").size(11).style(text_muted_style),
                    text_input("Dirección establecimiento", &state.dir_establecimiento)
                        .style(input_rounded_style)
                        .on_input(ConfigMessage::DirEstabChanged)
                        .width(Length::Fill),
                ]
                .spacing(4)
                .width(Length::Fill),
            ]
            .spacing(10),
            row![
                text_input("Contribuyente Especial (opc.)", &state.contribuyente_especial)
                    .style(input_rounded_style)
                    .on_input(ConfigMessage::ContribEspecialChanged)
                    .width(Length::Fill),
                text_input("Régimen RIMPE (opc.)", &state.contribuyente_rimpe)
                    .style(input_rounded_style)
                    .on_input(ConfigMessage::RimpeChanged)
                    .width(Length::Fill),
                text_input("Agente Retención Res. (opc.)", &state.agente_retencion)
                    .style(input_rounded_style)
                    .on_input(ConfigMessage::AgenteRetChanged)
                    .width(Length::Fill),
                checkbox(state.obligado_contabilidad)
                    .label("Obligado contabilidad")
                    .on_toggle(ConfigMessage::ObligadoToggled),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            rule::horizontal(1),
            row![
                text("Estab.").size(13),
                text_input("001", &state.establecimiento)
                    .style(input_rounded_style)
                    .on_input(ConfigMessage::EstablecimientoChanged)
                    .width(Length::Fixed(60.0)),
                text("Pto. Emisión").size(13),
                text_input("001", &state.punto_emision)
                    .style(input_rounded_style)
                    .on_input(ConfigMessage::PuntoEmisionChanged)
                    .width(Length::Fixed(60.0)),
                text("Sec. Fac").size(12),
                text_input("1", &state.siguiente_secuencial)
                    .style(input_rounded_style)
                    .on_input(ConfigMessage::SiguienteSecChanged)
                    .width(Length::Fixed(70.0)),
                text("Sec. NC").size(12),
                text_input("1", &state.siguiente_sec_nc)
                    .style(input_rounded_style)
                    .on_input(ConfigMessage::SiguienteSecNcChanged)
                    .width(Length::Fixed(70.0)),
                text("Sec. Ret").size(12),
                text_input("1", &state.siguiente_sec_ret)
                    .style(input_rounded_style)
                    .on_input(ConfigMessage::SiguienteSecRetChanged)
                    .width(Length::Fixed(70.0)),
                space::horizontal(),
                text(if state.logo_path.is_empty() {
                    "Sin logo"
                } else {
                    "Logo listo"
                })
                .size(12)
                .style(text_muted_style),
                button(text("Elegir Logo").size(12))
                    .padding([7, 12])
                    .style(secondary_btn_style)
                    .on_press(ConfigMessage::SeleccionarLogo),
                button(text("Guardar Emisor").size(13))
                    .padding([8, 16])
                    .style(primary_btn_style)
                    .on_press(ConfigMessage::GuardarEmisor),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            {
                let mut puntos_row = row![
                    text("Puntos guardados:").size(12).style(text_muted_style),
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                for (idx, p) in state.puntos_emision.iter().enumerate() {
                    let activo = p.establecimiento == state.establecimiento
                        && p.punto_emision == state.punto_emision;
                    let label = format!(
                        "{}-{} (F:{} NC:{} R:{})",
                        p.establecimiento,
                        p.punto_emision,
                        p.siguiente_secuencial,
                        p.siguiente_secuencial_nc,
                        p.siguiente_secuencial_ret
                    );
                    let mut b = button(text(label).size(11)).padding([4, 9]);
                    b = if activo {
                        b.style(primary_btn_style)
                    } else {
                        b.style(secondary_btn_style)
                    };
                    puntos_row = puntos_row.push(b.on_press(ConfigMessage::SeleccionarPuntoEmision(idx)));
                }
                puntos_row
            },
        ]
        .spacing(11),
    )
    .padding(18)
    .style(card_style)
    .width(Length::Fill);

    let mut p12_col = column![
        text("Certificado de Firma Electrónica (.p12 / .pfx)").size(16),
        row![
            text_input("Ruta al archivo .p12", &state.p12_path)
                .style(input_rounded_style)
                .on_input(|s| ConfigMessage::P12Elegido(Some(s)))
                .width(Length::Fill),
            button(text("Elegir .p12").size(13))
                .padding([8, 12])
                .style(secondary_btn_style)
                .on_press(ConfigMessage::SeleccionarP12),
            text_input("Contraseña del .p12", &state.p12_password)
                .style(input_rounded_style)
                .secure(true)
                .on_input(ConfigMessage::P12PasswordChanged)
                .width(Length::Fixed(210.0)),
            button(text("Verificar y Guardar Clave").size(13))
                .padding([8, 14])
                .style(primary_btn_style)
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
                    text(format!("Certificado válido • Titular: {}", info.titular)).size(12),
                    text(format!("Emisor: {}", info.emisor)).size(12),
                    text(format!(
                        "Serial decimal: {} • Vigencia: {} -> {}",
                        info.serial_decimal, info.valido_desde, info.valido_hasta
                    ))
                    .size(12),
                ]
                .spacing(4),
            )
            .padding(12)
            .style(alert_success_style)
            .width(Length::Fill),
        );
    }

    let p12_card = container(p12_col)
        .padding(18)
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
                    .style(input_rounded_style)
                    .on_input(ConfigMessage::SmtpHostChanged)
                    .width(Length::Fill),
                text_input("Puerto", &state.smtp_port)
                    .style(input_rounded_style)
                    .on_input(ConfigMessage::SmtpPortChanged)
                    .width(Length::Fixed(85.0)),
                checkbox(state.smtp_usar_tls)
                    .label("Usar TLS/STARTTLS")
                    .on_toggle(ConfigMessage::SmtpTlsToggled),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            row![
                text_input("Usuario SMTP", &state.smtp_usuario)
                    .style(input_rounded_style)
                    .on_input(ConfigMessage::SmtpUsuarioChanged)
                    .width(Length::Fill),
                text_input("Contraseña / App Password", &state.smtp_password)
                    .style(input_rounded_style)
                    .secure(true)
                    .on_input(ConfigMessage::SmtpPassChanged)
                    .width(Length::Fill),
            ]
            .spacing(10),
            row![
                text_input("Nombre del remitente", &state.smtp_remitente_nombre)
                    .style(input_rounded_style)
                    .on_input(ConfigMessage::SmtpRemitenteNombreChanged)
                    .width(Length::Fill),
                text_input("Correo del remitente", &state.smtp_remitente_correo)
                    .style(input_rounded_style)
                    .on_input(ConfigMessage::SmtpRemitenteCorreoChanged)
                    .width(Length::Fill),
                button(text("Guardar SMTP").size(13))
                    .padding([8, 14])
                    .style(primary_btn_style)
                    .on_press(ConfigMessage::GuardarSmtp),
                {
                    let mut b = button(
                        text(if state.probando_smtp {
                            "Probando..."
                        } else {
                            "Probar conexión"
                        })
                        .size(13),
                    )
                    .padding([8, 14])
                    .style(secondary_btn_style);
                    if !state.probando_smtp {
                        b = b.on_press(ConfigMessage::ProbarSmtp);
                    }
                    b
                },
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(11),
    )
    .padding(18)
    .style(card_style)
    .width(Length::Fill);

    let mcp_card = container(
        column![
            row![
                text("Servidor MCP para Agentes de IA (Solo Pre-carga)").size(16),
                space::horizontal(),
                checkbox(state.mcp_habilitado)
                    .label("Habilitar servidor MCP local (127.0.0.1)")
                    .on_toggle(ConfigMessage::McpHabilitadoToggled),
            ]
            .align_y(Alignment::Center),
            text(
                "Modo seguro: permite a agentes IA consultar catálogos y pre-cargar borradores. Firma (.p12), envío al SRI (Pruebas/Producción) y correo SMTP bloqueados."
            )
            .size(12)
            .style(text_muted_style),
            row![
                text("Puerto local:").size(13),
                text_input("8787", &state.mcp_puerto)
                    .style(input_rounded_style)
                    .on_input(ConfigMessage::McpPuertoChanged)
                    .width(Length::Fixed(90.0)),
                button(text("Aplicar y Guardar MCP").size(13))
                    .padding([8, 14])
                    .style(primary_btn_style)
                    .on_press(ConfigMessage::GuardarMcp),
                space::horizontal(),
                button(text("Copiar JSON HTTP").size(12))
                    .padding([7, 12])
                    .style(secondary_btn_style)
                    .on_press(ConfigMessage::CopiarConfigMcpHttp),
                button(text("Copiar JSON Stdio (--mcp)").size(12))
                    .padding([7, 12])
                    .style(secondary_btn_style)
                    .on_press(ConfigMessage::CopiarConfigMcpStdio),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text(format!(
                "Estado: {} • Pre-cargas en sesión: {}",
                state.mcp_estado, state.mcp_precargas_sesion
            ))
            .size(12)
            .style(text_muted_style),
        ]
        .spacing(10),
    )
    .padding(18)
    .style(card_style)
    .width(Length::Fill);

    let diagnostico_card = container(
        row![
            column![
                text("Diagnóstico y Logs").size(16),
                text(if state.log_path.is_empty() {
                    "Archivo de logs: (sin inicializar)".to_string()
                } else {
                    format!("Archivo de logs: {}", state.log_path)
                })
                .size(12)
                .style(text_muted_style),
            ]
            .spacing(4),
            space::horizontal(),
            button(text("Copiar ruta de log").size(13))
                .padding([8, 12])
                .style(secondary_btn_style)
                .on_press(ConfigMessage::CopiarRutaLog),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding(16)
    .style(card_style)
    .width(Length::Fill);

    let root = column![
        banner,
        emisor_card,
        p12_card,
        smtp_card,
        mcp_card,
        diagnostico_card,
    ]
    .spacing(14);

    let mut layout = column![].spacing(10).height(Length::Fill);
    if let Some(ok) = &state.mensaje_ok {
        layout = layout.push(
            container(text(ok).size(13))
                .padding(12)
                .style(alert_success_style)
                .width(Length::Fill),
        );
    }
    if let Some(err) = &state.mensaje_error {
        layout = layout.push(
            container(text(err).size(13))
                .padding(12)
                .style(alert_error_style)
                .width(Length::Fill),
        );
    }
    layout = layout.push(scrollable(root).height(Length::Fill));

    layout.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cubre_validaciones_estado_local_y_vista_config() {
        let mut st = ConfigState::default();

        // Errores de construcción
        assert!(st.construir_emisor().is_err());
        update_config_local(&mut st, ConfigMessage::RucChanged("1790016919001".to_string()));
        assert!(st.construir_emisor().is_err());
        update_config_local(
            &mut st,
            ConfigMessage::RazonSocialChanged("EMISOR S.A.".to_string()),
        );
        assert!(st.construir_emisor().is_err());
        update_config_local(&mut st, ConfigMessage::DirMatrizChanged("Quito".to_string()));
        update_config_local(&mut st, ConfigMessage::DirEstabChanged("Quito".to_string()));
        update_config_local(
            &mut st,
            ConfigMessage::NombreComercialChanged("EMISOR".to_string()),
        );
        update_config_local(&mut st, ConfigMessage::ObligadoToggled(true));
        update_config_local(
            &mut st,
            ConfigMessage::ContribEspecialChanged("123".to_string()),
        );
        update_config_local(&mut st, ConfigMessage::RimpeChanged("RIMPE".to_string()));
        update_config_local(&mut st, ConfigMessage::AgenteRetChanged("001".to_string()));
        update_config_local(
            &mut st,
            ConfigMessage::AmbienteChanged(OpcionAmbiente(Ambiente::Produccion)),
        );
        update_config_local(&mut st, ConfigMessage::EstablecimientoChanged("002".to_string()));
        update_config_local(&mut st, ConfigMessage::PuntoEmisionChanged("003".to_string()));
        update_config_local(&mut st, ConfigMessage::SiguienteSecChanged("10".to_string()));
        update_config_local(&mut st, ConfigMessage::LogoElegido(Some("/tmp/logo.png".to_string())));
        update_config_local(&mut st, ConfigMessage::P12Elegido(Some("/tmp/cert.p12".to_string())));
        update_config_local(&mut st, ConfigMessage::P12PasswordChanged("pw".to_string()));

        let emisor = st.construir_emisor().unwrap();
        assert_eq!(emisor.ambiente, Ambiente::Produccion);

        // SMTP
        update_config_local(&mut st, ConfigMessage::SmtpPortChanged("no_num".to_string()));
        assert!(st.construir_smtp().is_err());
        update_config_local(&mut st, ConfigMessage::SmtpHabilitadoToggled(true));
        update_config_local(&mut st, ConfigMessage::SmtpHostChanged("smtp.x.ec".to_string()));
        update_config_local(&mut st, ConfigMessage::SmtpPortChanged("587".to_string()));
        update_config_local(&mut st, ConfigMessage::SmtpUsuarioChanged("u".to_string()));
        update_config_local(&mut st, ConfigMessage::SmtpPassChanged("p".to_string()));
        update_config_local(
            &mut st,
            ConfigMessage::SmtpRemitenteNombreChanged("Emp".to_string()),
        );
        update_config_local(
            &mut st,
            ConfigMessage::SmtpRemitenteCorreoChanged("u@x.ec".to_string()),
        );
        update_config_local(&mut st, ConfigMessage::SmtpTlsToggled(false));
        let smtp = st.construir_smtp().unwrap();
        assert!(smtp.habilitado);

        // Cargar y mensajes no locales
        let mut st2 = ConfigState::default();
        st2.cargar_emisor(&emisor);
        st2.cargar_smtp(&smtp);
        assert_eq!(st2.ruc, "1790016919001");
        assert_eq!(st2.smtp_host, "smtp.x.ec");

        for msg in [
            ConfigMessage::LogoElegido(None),
            ConfigMessage::P12Elegido(None),
            ConfigMessage::SeleccionarLogo,
            ConfigMessage::SeleccionarP12,
            ConfigMessage::VerificarYGuardarP12,
            ConfigMessage::GuardarEmisor,
            ConfigMessage::GuardarSmtp,
            ConfigMessage::ProbarSmtp,
            ConfigMessage::GuardarMcp,
            ConfigMessage::CopiarConfigMcpHttp,
            ConfigMessage::CopiarConfigMcpStdio,
            ConfigMessage::CopiarRutaLog,
        ] {
            update_config_local(&mut st2, msg);
        }

        // Vista en ambos ambientes, con certificado, mensajes y probando_smtp
        let _ = view_config(&ConfigState::default());
        st.info_certificado = Some(InfoCertificado {
            titular: "CN=Test".to_string(),
            emisor: "CN=CA".to_string(),
            serial_decimal: "99".to_string(),
            valido_desde: "2026".to_string(),
            valido_hasta: "2027".to_string(),
        });
        st.probando_smtp = true;
        st.log_path = "/tmp/facturador.log".to_string();
        st.mensaje_ok = Some("OK".to_string());
        st.mensaje_error = Some("Err".to_string());
        let _ = view_config(&st);
    }
}
