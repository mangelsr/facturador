//! Vista de historial de facturas emitidas, filtros y acciones rápidas.

use std::fmt;

use iced::widget::{
    button, column, container, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Alignment, Element, Length};

use crate::storage::models::{EstadoFactura, FacturaRegistro};
use crate::ui::theme::{badge_estado_style, card_style, color_error, color_exito};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpcionFiltroEstado {
    Todos,
    Autorizado,
    Recibida,
    Firmado,
    Devuelta,
    NoAutorizado,
}

impl OpcionFiltroEstado {
    pub const TODAS: [Self; 6] = [
        Self::Todos,
        Self::Autorizado,
        Self::Recibida,
        Self::Firmado,
        Self::Devuelta,
        Self::NoAutorizado,
    ];

    pub fn to_estado(self) -> Option<EstadoFactura> {
        match self {
            Self::Todos => None,
            Self::Autorizado => Some(EstadoFactura::Autorizado),
            Self::Recibida => Some(EstadoFactura::Recibida),
            Self::Firmado => Some(EstadoFactura::Firmado),
            Self::Devuelta => Some(EstadoFactura::Devuelta),
            Self::NoAutorizado => Some(EstadoFactura::NoAutorizado),
        }
    }
}

impl fmt::Display for OpcionFiltroEstado {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Todos => write!(f, "Todos los estados"),
            Self::Autorizado => write!(f, "AUTORIZADO"),
            Self::Recibida => write!(f, "RECIBIDA (En espera)"),
            Self::Firmado => write!(f, "FIRMADO (Sin enviar)"),
            Self::Devuelta => write!(f, "DEVUELTA"),
            Self::NoAutorizado => write!(f, "NO AUTORIZADO"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum HistorialMessage {
    FiltroTextoChanged(String),
    FiltroEstadoChanged(OpcionFiltroEstado),
    Refrescar,
    AbrirRide(String),
    CopiarClave(String),
    ReconsultarSri(String),
    DuplicarFactura(String),
    ReenviarCorreo(String),
}

pub struct HistorialState {
    pub filtro_texto: String,
    pub filtro_estado: OpcionFiltroEstado,
    pub facturas: Vec<FacturaRegistro>,
    pub clave_ocupada: Option<String>,
}

impl Default for HistorialState {
    fn default() -> Self {
        Self {
            filtro_texto: String::new(),
            filtro_estado: OpcionFiltroEstado::Todos,
            facturas: Vec::new(),
            clave_ocupada: None,
        }
    }
}

pub fn view_historial<'a>(state: &'a HistorialState) -> Element<'a, HistorialMessage> {
    let barra_filtros = container(
        row![
            text_input(
                "Buscar por cliente, RUC/cédula, secuencial o clave de acceso...",
                &state.filtro_texto
            )
            .on_input(HistorialMessage::FiltroTextoChanged)
            .width(Length::Fill),
            pick_list(
                OpcionFiltroEstado::TODAS,
                Some(state.filtro_estado),
                HistorialMessage::FiltroEstadoChanged,
            )
            .width(Length::Fixed(210.0)),
            button(text("Actualizar").size(13))
                .style(button::secondary)
                .on_press(HistorialMessage::Refrescar),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding(14)
    .style(card_style)
    .width(Length::Fill);

    let mut lista = column![].spacing(10);

    if state.facturas.is_empty() {
        lista = lista.push(
            container(text("No se encontraron facturas registradas con los filtros actuales.").size(14))
                .padding(24)
                .style(card_style)
                .width(Length::Fill),
        );
    } else {
        for fac in &state.facturas {
            let numero = format!("{}-{}-{}", fac.establecimiento, fac.punto_emision, fac.secuencial);
            let ocupada = state.clave_ocupada.as_deref() == Some(fac.clave_acceso.as_str());

            let mut acciones = row![
                button(text("RIDE PDF").size(12))
                    .style(button::primary)
                    .on_press(HistorialMessage::AbrirRide(fac.clave_acceso.clone())),
                button(text("Copiar Clave").size(12))
                    .style(button::secondary)
                    .on_press(HistorialMessage::CopiarClave(fac.clave_acceso.clone())),
                button(text("Duplicar").size(12))
                    .style(button::secondary)
                    .on_press(HistorialMessage::DuplicarFactura(fac.clave_acceso.clone())),
            ]
            .spacing(6);

            if matches!(
                fac.estado,
                EstadoFactura::Recibida | EstadoFactura::Firmado | EstadoFactura::NoAutorizado
            ) {
                let mut btn = button(text(if ocupada { "Consultando..." } else { "Reconsultar SRI" }).size(12))
                    .style(button::secondary);
                if !ocupada {
                    btn = btn.on_press(HistorialMessage::ReconsultarSri(fac.clave_acceso.clone()));
                }
                acciones = acciones.push(btn);
            }

            if fac.estado == EstadoFactura::Autorizado {
                let label_mail = if fac.correo_enviado {
                    "Reenviar Correo"
                } else {
                    "Enviar Correo"
                };
                let mut btn_mail = button(text(if ocupada { "Enviando..." } else { label_mail }).size(12))
                    .style(button::secondary);
                if !ocupada {
                    btn_mail = btn_mail.on_press(HistorialMessage::ReenviarCorreo(fac.clave_acceso.clone()));
                }
                acciones = acciones.push(btn_mail);
            }

            let mut card_col = column![
                row![
                    text(numero).size(15),
                    text(fac.fecha_emision.format("%d/%m/%Y").to_string()).size(13),
                    container(text(fac.estado.as_str()).size(11))
                        .padding([2, 8])
                        .style(badge_estado_style(fac.estado)),
                    text(format!("{} ({})", fac.cliente_razon_social, fac.cliente_identificacion))
                        .size(13)
                        .width(Length::Fill),
                    text(format!("${:.2}", fac.importe_total))
                        .size(15)
                        .color(color_exito()),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                row![
                    text(format!("Clave: {}", fac.clave_acceso)).size(11),
                    space::horizontal(),
                    acciones,
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(8);

            if !fac.mensajes_sri.is_empty() {
                card_col = card_col.push(rule::horizontal(1));
                for m in &fac.mensajes_sri {
                    let msg_txt = match &m.informacion_adicional {
                        Some(extra) => format!("[{} {}] {}: {}", m.tipo, m.identificador, m.mensaje, extra),
                        None => format!("[{} {}] {}", m.tipo, m.identificador, m.mensaje),
                    };
                    let col = if fac.estado == EstadoFactura::Autorizado {
                        color_exito()
                    } else {
                        color_error()
                    };
                    card_col = card_col.push(text(msg_txt).size(11).color(col));
                }
            }

            lista = lista.push(
                container(card_col)
                    .padding(12)
                    .style(card_style)
                    .width(Length::Fill),
            );
        }
    }

    column![
        barra_filtros,
        scrollable(lista).height(Length::Fill),
    ]
    .spacing(12)
    .height(Length::Fill)
    .into()
}
