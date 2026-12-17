//! Vista de historial de facturas emitidas, KPIs, filtros y acciones rápidas.

use std::fmt;

use iced::widget::{
    button, column, container, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Alignment, Element, Length};
use rust_decimal::Decimal;

use crate::domain::{Ambiente, TipoComprobante};
use crate::storage::models::{EstadoFactura, FacturaRegistro};
use crate::ui::theme::{
    badge_ambiente_style, badge_estado_style, card_style, input_rounded_style, pick_rounded_style,
    primary_btn_style, secondary_btn_style, text_danger_style, text_muted_style,
    text_primary_style, text_success_style, text_warning_style,
};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpcionFiltroTipo {
    Todos,
    Factura,
    NotaCredito,
    Retencion,
}

impl OpcionFiltroTipo {
    pub const TODAS: [Self; 4] = [
        Self::Todos,
        Self::Factura,
        Self::NotaCredito,
        Self::Retencion,
    ];

    pub fn to_tipo(self) -> Option<TipoComprobante> {
        match self {
            Self::Todos => None,
            Self::Factura => Some(TipoComprobante::Factura),
            Self::NotaCredito => Some(TipoComprobante::NotaCredito),
            Self::Retencion => Some(TipoComprobante::Retencion),
        }
    }
}

impl fmt::Display for OpcionFiltroTipo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Todos => write!(f, "Todos los tipos"),
            Self::Factura => write!(f, "Factura (01)"),
            Self::NotaCredito => write!(f, "Nota de Crédito (04)"),
            Self::Retencion => write!(f, "Retención (07)"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpcionFiltroAmbiente {
    Todos,
    Pruebas,
    Produccion,
}

impl OpcionFiltroAmbiente {
    pub const TODAS: [Self; 3] = [Self::Todos, Self::Pruebas, Self::Produccion];

    pub fn to_ambiente(self) -> Option<Ambiente> {
        match self {
            Self::Todos => None,
            Self::Pruebas => Some(Ambiente::Pruebas),
            Self::Produccion => Some(Ambiente::Produccion),
        }
    }
}

impl fmt::Display for OpcionFiltroAmbiente {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Todos => write!(f, "Todos los ambientes"),
            Self::Pruebas => write!(f, "Pruebas (Sin validez)"),
            Self::Produccion => write!(f, "Producción"),
        }
    }
}

pub const POR_PAGINA_HISTORIAL: usize = 25;

#[derive(Debug, Clone)]
pub enum HistorialMessage {
    FiltroTextoChanged(String),
    FiltroTipoChanged(OpcionFiltroTipo),
    FiltroEstadoChanged(OpcionFiltroEstado),
    FiltroAmbienteChanged(OpcionFiltroAmbiente),
    PaginaAnterior,
    PaginaSiguiente,
    Refrescar,
    AbrirRide(String),
    CopiarClave(String),
    ReenviarSri(String),
    ReconsultarSri(String),
    DuplicarFactura(String),
    ReenviarCorreo(String),
}

pub struct HistorialState {
    pub filtro_texto: String,
    pub filtro_tipo: OpcionFiltroTipo,
    pub filtro_estado: OpcionFiltroEstado,
    pub filtro_ambiente: OpcionFiltroAmbiente,
    pub pagina: usize,
    pub total_registros: usize,
    pub facturas: Vec<FacturaRegistro>,
    pub clave_ocupada: Option<String>,
}

impl Default for HistorialState {
    fn default() -> Self {
        Self {
            filtro_texto: String::new(),
            filtro_tipo: OpcionFiltroTipo::Todos,
            filtro_estado: OpcionFiltroEstado::Todos,
            filtro_ambiente: OpcionFiltroAmbiente::Todos,
            pagina: 0,
            total_registros: 0,
            facturas: Vec::new(),
            clave_ocupada: None,
        }
    }
}

fn kpi_card<'a>(
    titulo: &'a str,
    valor: String,
    estilo_valor: fn(&iced::Theme) -> iced::widget::text::Style,
) -> Element<'a, HistorialMessage> {
    container(
        column![
            text(titulo).size(11).style(text_muted_style),
            text(valor).size(20).style(estilo_valor),
        ]
        .spacing(4),
    )
    .padding(14)
    .style(card_style)
    .width(Length::Fill)
    .into()
}

pub fn view_historial<'a>(state: &'a HistorialState) -> Element<'a, HistorialMessage> {
    let total_count = state.facturas.len();
    let autorizadas = state
        .facturas
        .iter()
        .filter(|f| f.estado == EstadoFactura::Autorizado)
        .count();
    let pendientes_o_error = total_count.saturating_sub(autorizadas);
    let pruebas_count = state
        .facturas
        .iter()
        .filter(|f| f.ambiente == Ambiente::Pruebas)
        .count();
    let monto_produccion: Decimal = state
        .facturas
        .iter()
        .filter(|f| f.estado == EstadoFactura::Autorizado && f.ambiente == Ambiente::Produccion)
        .map(|f| f.importe_total)
        .sum();
    let monto_pruebas: Decimal = state
        .facturas
        .iter()
        .filter(|f| f.estado == EstadoFactura::Autorizado && f.ambiente == Ambiente::Pruebas)
        .map(|f| f.importe_total)
        .sum();

    let (titulo_monto, valor_monto, estilo_monto) = if pruebas_count > 0 && monto_produccion.is_zero() {
        (
            "Autorizado Pruebas (Sin validez)",
            format!("${:.2}", monto_pruebas),
            text_warning_style as fn(&iced::Theme) -> iced::widget::text::Style,
        )
    } else if pruebas_count > 0 {
        (
            "Facturado Producción",
            format!("${:.2}", monto_produccion),
            text_success_style as fn(&iced::Theme) -> iced::widget::text::Style,
        )
    } else {
        (
            "Facturado Autorizado",
            format!("${:.2}", monto_produccion),
            text_success_style as fn(&iced::Theme) -> iced::widget::text::Style,
        )
    };

    let kpis = row![
        kpi_card("Comprobantes", total_count.to_string(), text_primary_style),
        kpi_card("Autorizados", autorizadas.to_string(), text_success_style),
        kpi_card("En espera / Error", pendientes_o_error.to_string(), text_warning_style),
        kpi_card(titulo_monto, valor_monto, estilo_monto),
    ]
    .spacing(12);

    let barra_filtros = container(
        row![
            text_input(
                "Buscar por cliente, RUC/cédula, secuencial o clave de acceso...",
                &state.filtro_texto
            )
            .style(input_rounded_style)
            .on_input(HistorialMessage::FiltroTextoChanged)
            .width(Length::Fill),
            pick_list(
                OpcionFiltroAmbiente::TODAS,
                Some(state.filtro_ambiente),
                HistorialMessage::FiltroAmbienteChanged,
            )
            .style(pick_rounded_style)
            .width(Length::Fixed(180.0)),
            pick_list(
                OpcionFiltroTipo::TODAS,
                Some(state.filtro_tipo),
                HistorialMessage::FiltroTipoChanged,
            )
            .style(pick_rounded_style)
            .width(Length::Fixed(175.0)),
            pick_list(
                OpcionFiltroEstado::TODAS,
                Some(state.filtro_estado),
                HistorialMessage::FiltroEstadoChanged,
            )
            .style(pick_rounded_style)
            .width(Length::Fixed(185.0)),
            button(text("Actualizar").size(13))
                .padding([8, 14])
                .style(secondary_btn_style)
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
            container(
                column![
                    text("No hay facturas que coincidan con el filtro").size(15),
                    text("Cuando emitas comprobantes aparecerán aquí con su estado SRI y RIDE PDF.")
                        .size(12)
                        .style(text_muted_style),
                ]
                .spacing(4),
            )
            .padding(28)
            .style(card_style)
            .width(Length::Fill),
        );
    } else {
        for fac in &state.facturas {
            let numero = format!("{}-{}-{}", fac.establecimiento, fac.punto_emision, fac.secuencial);
            let ocupada = state.clave_ocupada.as_deref() == Some(fac.clave_acceso.as_str());

            let mut acciones = row![
                button(text("RIDE PDF").size(12))
                    .padding([6, 11])
                    .style(primary_btn_style)
                    .on_press(HistorialMessage::AbrirRide(fac.clave_acceso.clone())),
                button(text("Copiar Clave").size(12))
                    .padding([6, 11])
                    .style(secondary_btn_style)
                    .on_press(HistorialMessage::CopiarClave(fac.clave_acceso.clone())),
                button(text("Duplicar").size(12))
                    .padding([6, 11])
                    .style(secondary_btn_style)
                    .on_press(HistorialMessage::DuplicarFactura(fac.clave_acceso.clone())),
            ]
            .spacing(6);

            if matches!(fac.estado, EstadoFactura::Firmado | EstadoFactura::Devuelta) {
                let mut btn = button(
                    text(if ocupada {
                        "Enviando..."
                    } else {
                        "Enviar al SRI"
                    })
                    .size(12),
                )
                .padding([6, 11])
                .style(secondary_btn_style);
                if !ocupada {
                    btn = btn.on_press(HistorialMessage::ReenviarSri(fac.clave_acceso.clone()));
                }
                acciones = acciones.push(btn);
            } else if matches!(
                fac.estado,
                EstadoFactura::Recibida | EstadoFactura::NoAutorizado
            ) {
                let mut btn = button(
                    text(if ocupada {
                        "Consultando..."
                    } else {
                        "Reconsultar SRI"
                    })
                    .size(12),
                )
                .padding([6, 11])
                .style(secondary_btn_style);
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
                let mut btn_mail = button(
                    text(if ocupada { "Enviando..." } else { label_mail }).size(12),
                )
                .padding([6, 11])
                .style(secondary_btn_style);
                if !ocupada {
                    btn_mail =
                        btn_mail.on_press(HistorialMessage::ReenviarCorreo(fac.clave_acceso.clone()));
                }
                acciones = acciones.push(btn_mail);
            }

            let es_pruebas = fac.ambiente == Ambiente::Pruebas;
            let etiqueta_ambiente = if es_pruebas {
                "PRUEBAS • SIN VALIDEZ"
            } else {
                "PRODUCCIÓN"
            };
            let estilo_total = if es_pruebas {
                text_warning_style
            } else {
                text_success_style
            };

            let mut card_col = column![
                row![
                    container(text(fac.tipo_comprobante.etiqueta_corta()).size(10))
                        .padding([2, 7])
                        .style(badge_estado_style(fac.estado)),
                    container(text(etiqueta_ambiente).size(10))
                        .padding([2, 8])
                        .style(badge_ambiente_style(fac.ambiente)),
                    text(numero).size(15),
                    text(fac.fecha_emision.format("%d/%m/%Y").to_string())
                        .size(13)
                        .style(text_muted_style),
                    container(text(fac.estado.as_str()).size(11))
                        .padding([3, 10])
                        .style(badge_estado_style(fac.estado)),
                    text(format!(
                        "{} • {}",
                        fac.cliente_razon_social, fac.cliente_identificacion
                    ))
                    .size(13)
                    .width(Length::Fill),
                    text(format!("${:.2}", fac.importe_total))
                        .size(16)
                        .style(estilo_total),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                row![
                    text(format!("Clave: {}", fac.clave_acceso))
                        .size(11)
                        .style(text_muted_style),
                    space::horizontal(),
                    acciones,
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(8);

            if es_pruebas {
                card_col = card_col.push(
                    text("Documento emitido en ambiente de pruebas del SRI (sin validez tributaria).")
                        .size(11)
                        .style(text_warning_style),
                );
            }

            if !fac.mensajes_sri.is_empty() {
                card_col = card_col.push(rule::horizontal(1));
                for m in &fac.mensajes_sri {
                    let msg_txt = match &m.informacion_adicional {
                        Some(extra) => {
                            format!("[{} {}] {}: {}", m.tipo, m.identificador, m.mensaje, extra)
                        }
                        None => format!("[{} {}] {}", m.tipo, m.identificador, m.mensaje),
                    };
                    let st = if fac.estado == EstadoFactura::Autorizado {
                        text_success_style
                    } else {
                        text_danger_style
                    };
                    card_col = card_col.push(text(msg_txt).size(11).style(st));
                }
            }

            lista = lista.push(
                container(card_col)
                    .padding(14)
                    .style(card_style)
                    .width(Length::Fill),
            );
        }
    }

    let total_reg = state.total_registros.max(state.facturas.len());
    let inicio = if state.facturas.is_empty() {
        0
    } else {
        state.pagina * POR_PAGINA_HISTORIAL + 1
    };
    let fin = state.pagina * POR_PAGINA_HISTORIAL + state.facturas.len();
    let mut prev_btn = button(text("Anterior").size(12))
        .padding([5, 11])
        .style(secondary_btn_style);
    if state.pagina > 0 {
        prev_btn = prev_btn.on_press(HistorialMessage::PaginaAnterior);
    }
    let mut next_btn = button(text("Siguiente").size(12))
        .padding([5, 11])
        .style(secondary_btn_style);
    if fin < total_reg {
        next_btn = next_btn.on_press(HistorialMessage::PaginaSiguiente);
    }
    let paginacion = row![
        text(format!("Mostrando {inicio}-{fin} de {total_reg}"))
            .size(12)
            .style(text_muted_style),
        space::horizontal(),
        prev_btn,
        text(format!("Página {}", state.pagina + 1)).size(12),
        next_btn,
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    column![
        kpis,
        barra_filtros,
        scrollable(lista).height(Length::Fill),
        paginacion,
    ]
    .spacing(12)
    .height(Length::Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Ambiente;
    use crate::storage::models::MensajeSriGuardado;
    use chrono::NaiveDate;

    fn factura_reg(clave: &str, estado: EstadoFactura, correo_enviado: bool) -> FacturaRegistro {
        FacturaRegistro {
            id: Some(1),
            tipo_comprobante: TipoComprobante::Factura,
            clave_acceso: clave.to_string(),
            ambiente: Ambiente::Pruebas,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000001".to_string(),
            fecha_emision: NaiveDate::from_ymd_opt(2026, 12, 12).unwrap(),
            cliente_id: None,
            cliente_identificacion: "1710034065".to_string(),
            cliente_razon_social: "JUAN PEREZ".to_string(),
            total_sin_impuestos: Decimal::from(100),
            total_descuento: Decimal::ZERO,
            total_iva: Decimal::from(15),
            importe_total: Decimal::from(115),
            estado,
            numero_autorizacion: None,
            fecha_autorizacion: None,
            mensajes_sri: vec![
                MensajeSriGuardado {
                    identificador: "0".to_string(),
                    mensaje: "OK".to_string(),
                    informacion_adicional: Some("Extra".to_string()),
                    tipo: "INFO".to_string(),
                },
                MensajeSriGuardado {
                    identificador: "1".to_string(),
                    mensaje: "Sin extra".to_string(),
                    informacion_adicional: None,
                    tipo: "WARN".to_string(),
                },
            ],
            xml_sin_firmar_path: None,
            xml_firmado_path: None,
            xml_autorizado_path: None,
            ride_pdf_path: None,
            correo_enviado,
            snapshot_json: None,
        }
    }

    #[test]
    fn cubre_opciones_filtro_y_renderizado_historial() {
        for op in OpcionFiltroEstado::TODAS {
            let _ = op.to_estado();
            assert!(!op.to_string().is_empty());
        }
        for op in OpcionFiltroAmbiente::TODAS {
            let _ = op.to_ambiente();
            assert!(!op.to_string().is_empty());
        }

        // Lista vacía
        let mut st = HistorialState::default();
        let _ = view_historial(&st);

        // Lista con varios estados, ambientes y clave ocupada
        let mut fac_prod = factura_reg("CLAVE-2", EstadoFactura::Autorizado, true);
        fac_prod.ambiente = Ambiente::Produccion;
        st.facturas = vec![
            factura_reg("CLAVE-1", EstadoFactura::Autorizado, false),
            fac_prod,
            factura_reg("CLAVE-3", EstadoFactura::Recibida, false),
            factura_reg("CLAVE-4", EstadoFactura::Firmado, false),
            factura_reg("CLAVE-5", EstadoFactura::NoAutorizado, false),
            factura_reg("CLAVE-6", EstadoFactura::Devuelta, false),
        ];
        st.clave_ocupada = Some("CLAVE-1".to_string());
        let _ = view_historial(&st);

        st.clave_ocupada = Some("CLAVE-3".to_string());
        let _ = view_historial(&st);
    }
}
