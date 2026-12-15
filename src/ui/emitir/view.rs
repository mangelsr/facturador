//! Vista de emisión rápida para Factura, Nota de Crédito y Comprobante de Retención.

use std::str::FromStr;

use iced::widget::{
    button, checkbox, column, combo_box, container, pick_list, row, rule, scrollable, space, text,
    text_input,
};
use iced::{Alignment, Element, Length};
use rust_decimal::Decimal;

use crate::domain::{TipoComprobante, calcular_base_linea};
use crate::storage::models::EstadoFactura;
use crate::ui::theme::{
    OpcionAlgoritmo, OpcionFormaPago, OpcionTarifaIva, OpcionTipoId, alert_error_style,
    alert_success_style, badge_estado_style, card_style, danger_soft_btn_style, input_rounded_style,
    pick_rounded_style, primary_btn_style, secondary_btn_style, step_badge_style,
    table_header_style, text_danger_style, text_muted_style, text_primary_style,
    text_success_style, totals_hero_style,
};

use super::{EmitirMessage, EmitirState, OpcionPuntoEmision, OpcionTipoComprobante};

fn section_title<'a>(num: &'a str, titulo: &'a str) -> Element<'a, EmitirMessage> {
    row![
        container(text(num).size(12))
            .padding([3, 9])
            .style(step_badge_style),
        text(titulo).size(16),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

pub fn view_emitir<'a>(state: &'a EmitirState) -> Element<'a, EmitirMessage> {
    let (subtotal, descuento, iva, total) = state.calcular_resumen_en_vivo();

    // 0. Tipo de comprobante y Punto de Emisión
    let punto_actual = OpcionPuntoEmision {
        establecimiento: state.establecimiento.clone(),
        punto_emision: state.punto_emision.clone(),
    };
    let selector_tipo_card = container(
        row![
            text("Tipo de comprobante:").size(13),
            pick_list(
                OpcionTipoComprobante::TODAS,
                Some(OpcionTipoComprobante(state.tipo_comprobante)),
                EmitirMessage::TipoComprobanteChanged,
            )
            .style(pick_rounded_style)
            .width(Length::Fixed(245.0)),
            space::horizontal(),
            text("Punto de emisión:").size(13),
            pick_list(
                state.puntos_emision.clone(),
                Some(punto_actual),
                EmitirMessage::SeleccionarPuntoEmision,
            )
            .style(pick_rounded_style)
            .width(Length::Fixed(110.0)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding(14)
    .style(card_style)
    .width(Length::Fill);

    // 1. Cliente / Sujeto Retenido
    let cliente_card = container(
        column![
            row![
                section_title("1", "Datos del Comprador"),
                space::horizontal(),
                button(text("Consumidor Final").size(12))
                    .padding([6, 12])
                    .style(secondary_btn_style)
                    .on_press(EmitirMessage::UsarConsumidorFinal),
            ]
            .align_y(Alignment::Center),
            combo_box(
                &state.clientes_combo,
                "Buscar cliente guardado por RUC, cédula o razón social...",
                state.cliente_seleccionado.as_ref(),
                EmitirMessage::SeleccionarClienteCombo,
            )
            .input_style(input_rounded_style)
            .width(Length::Fill),
            row![
                column![
                    text("Tipo de identificación").size(11).style(text_muted_style),
                    pick_list(
                        OpcionTipoId::TODAS,
                        Some(OpcionTipoId(state.tipo_id)),
                        EmitirMessage::TipoIdChanged,
                    )
                    .style(pick_rounded_style)
                    .width(Length::Fill),
                ]
                .spacing(4)
                .width(Length::Fixed(195.0)),
                column![
                    text("RUC / Cédula / Pasaporte").size(11).style(text_muted_style),
                    text_input("9999999999999", &state.identificacion)
                        .style(input_rounded_style)
                        .on_input(EmitirMessage::IdentificacionChanged)
                        .width(Length::Fill),
                ]
                .spacing(4)
                .width(Length::Fixed(185.0)),
                column![
                    text("Razón Social / Nombres y Apellidos").size(11).style(text_muted_style),
                    text_input("CONSUMIDOR FINAL", &state.razon_social)
                        .style(input_rounded_style)
                        .on_input(EmitirMessage::RazonSocialChanged)
                        .width(Length::Fill),
                ]
                .spacing(4)
                .width(Length::Fill),
            ]
            .spacing(12),
            row![
                column![
                    text("Dirección (opcional)").size(11).style(text_muted_style),
                    text_input("Dirección del comprador", &state.direccion)
                        .style(input_rounded_style)
                        .on_input(EmitirMessage::DireccionChanged)
                        .width(Length::Fill),
                ]
                .spacing(4)
                .width(Length::Fill),
                column![
                    text("Correo electrónico (para envío automático)").size(11).style(text_muted_style),
                    text_input("cliente@correo.com", &state.correo)
                        .style(input_rounded_style)
                        .on_input(EmitirMessage::CorreoChanged)
                        .width(Length::Fill),
                ]
                .spacing(4)
                .width(Length::Fill),
                container(
                    checkbox(state.guardar_cliente)
                        .label("Guardar en catálogo")
                        .on_toggle(EmitirMessage::GuardarClienteToggled),
                )
                .padding([14, 4]),
            ]
            .spacing(12)
            .align_y(Alignment::End),
        ]
        .spacing(12),
    )
    .padding(18)
    .style(card_style)
    .width(Length::Fill);

    // 2. Detalles
    let header_tabla = container(
        row![
            text("CÓDIGO").size(11).style(text_muted_style).width(Length::Fixed(95.0)),
            text("DESCRIPCIÓN").size(11).style(text_muted_style).width(Length::Fill),
            text("CANT.").size(11).style(text_muted_style).width(Length::Fixed(70.0)),
            text("P. UNIT.").size(11).style(text_muted_style).width(Length::Fixed(90.0)),
            text("DESC.").size(11).style(text_muted_style).width(Length::Fixed(75.0)),
            text("TARIFA").size(11).style(text_muted_style).width(Length::Fixed(115.0)),
            text("SUBTOTAL").size(11).style(text_muted_style).width(Length::Fixed(85.0)),
            space::horizontal().width(Length::Fixed(34.0)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([7, 10])
    .style(table_header_style)
    .width(Length::Fill);

    let mut tabla = column![header_tabla].spacing(8);

    for (idx, linea) in state.lineas.iter().enumerate() {
        let cant = Decimal::from_str(linea.cantidad.trim()).unwrap_or(Decimal::ZERO);
        let precio = Decimal::from_str(linea.precio_unitario.trim()).unwrap_or(Decimal::ZERO);
        let desc = Decimal::from_str(linea.descuento.trim()).unwrap_or(Decimal::ZERO);
        let base_linea = calcular_base_linea(cant, precio, desc);

        let fila = row![
            text_input("Código", &linea.codigo_principal)
                .style(input_rounded_style)
                .on_input(move |v| EmitirMessage::LineaCodigoChanged(idx, v))
                .width(Length::Fixed(95.0)),
            text_input("Descripción del producto o servicio", &linea.descripcion)
                .style(input_rounded_style)
                .on_input(move |v| EmitirMessage::LineaDescripcionChanged(idx, v))
                .width(Length::Fill),
            text_input("1", &linea.cantidad)
                .style(input_rounded_style)
                .on_input(move |v| EmitirMessage::LineaCantidadChanged(idx, v))
                .width(Length::Fixed(70.0)),
            text_input("0.00", &linea.precio_unitario)
                .style(input_rounded_style)
                .on_input(move |v| EmitirMessage::LineaPrecioChanged(idx, v))
                .width(Length::Fixed(90.0)),
            text_input("0.00", &linea.descuento)
                .style(input_rounded_style)
                .on_input(move |v| EmitirMessage::LineaDescuentoChanged(idx, v))
                .width(Length::Fixed(75.0)),
            pick_list(
                OpcionTarifaIva::TODAS,
                Some(OpcionTarifaIva(linea.tarifa_iva)),
                move |t| EmitirMessage::LineaTarifaChanged(idx, t),
            )
            .style(pick_rounded_style)
            .width(Length::Fixed(115.0)),
            text(format!("${:.2}", base_linea))
                .size(14)
                .width(Length::Fixed(85.0)),
            button(text("×").size(15))
                .padding([5, 10])
                .style(danger_soft_btn_style)
                .on_press(EmitirMessage::EliminarLinea(idx))
                .width(Length::Fixed(34.0)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        tabla = tabla.push(fila);
    }

    // 2. Detalles o Retenciones (y datos de Nota de Crédito si aplica)
    let detalles_card = if state.tipo_comprobante == TipoComprobante::Retencion {
        let mut tabla_ret = column![
            row![
                text("IMP. (1=Rta,2=IVA)").size(11).style(text_muted_style).width(Length::Fixed(110.0)),
                text("CÓD. RET.").size(11).style(text_muted_style).width(Length::Fixed(85.0)),
                text("BASE IMP.").size(11).style(text_muted_style).width(Length::Fixed(95.0)),
                text("% RET.").size(11).style(text_muted_style).width(Length::Fixed(70.0)),
                text("DOC. SUSTENTO (15 DIG)").size(11).style(text_muted_style).width(Length::Fill),
                text("FECHA DOC.").size(11).style(text_muted_style).width(Length::Fixed(105.0)),
                space::horizontal().width(Length::Fixed(34.0)),
            ]
            .spacing(8)
        ]
        .spacing(8);

        for (idx, l) in state.ret_lineas.iter().enumerate() {
            tabla_ret = tabla_ret.push(
                row![
                    text_input("1", &l.codigo)
                        .style(input_rounded_style)
                        .on_input(move |v| EmitirMessage::RetCodigoChanged(idx, v))
                        .width(Length::Fixed(110.0)),
                    text_input("303", &l.codigo_retencion)
                        .style(input_rounded_style)
                        .on_input(move |v| EmitirMessage::RetCodigoRetChanged(idx, v))
                        .width(Length::Fixed(85.0)),
                    text_input("100.00", &l.base_imponible)
                        .style(input_rounded_style)
                        .on_input(move |v| EmitirMessage::RetBaseChanged(idx, v))
                        .width(Length::Fixed(95.0)),
                    text_input("10", &l.porcentaje_retener)
                        .style(input_rounded_style)
                        .on_input(move |v| EmitirMessage::RetPorcentajeChanged(idx, v))
                        .width(Length::Fixed(70.0)),
                    text_input("001001000000001", &l.num_doc_sustento)
                        .style(input_rounded_style)
                        .on_input(move |v| EmitirMessage::RetNumDocChanged(idx, v))
                        .width(Length::Fill),
                    text_input("2026-12-12", &l.fecha_doc_sustento)
                        .style(input_rounded_style)
                        .on_input(move |v| EmitirMessage::RetFechaDocChanged(idx, v))
                        .width(Length::Fixed(105.0)),
                    button(text("×").size(15))
                        .padding([5, 10])
                        .style(danger_soft_btn_style)
                        .on_press(EmitirMessage::EliminarLineaRetencion(idx))
                        .width(Length::Fixed(34.0)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }

        container(
            column![
                row![
                    section_title("2", "Impuestos Retenidos"),
                    space::horizontal(),
                    text("Periodo fiscal (MM/YYYY):").size(12).style(text_muted_style),
                    text_input("12/2026", &state.ret_periodo_fiscal)
                        .style(input_rounded_style)
                        .on_input(EmitirMessage::RetPeriodoChanged)
                        .width(Length::Fixed(100.0)),
                    button(text("+ Retención").size(13))
                        .padding([7, 12])
                        .style(secondary_btn_style)
                        .on_press(EmitirMessage::AgregarLineaRetencion),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                tabla_ret,
            ]
            .spacing(12),
        )
        .padding(18)
        .style(card_style)
        .width(Length::Fill)
    } else {
        let mut det_col = column![
            row![
                section_title(
                    "2",
                    if state.tipo_comprobante == TipoComprobante::NotaCredito {
                        "Detalles de la Nota de Crédito"
                    } else {
                        "Detalles de la Factura"
                    }
                ),
                space::horizontal(),
                combo_box(
                    &state.productos_combo,
                    "Buscar producto en catálogo para añadir...",
                    state.producto_seleccionado.as_ref(),
                    EmitirMessage::SeleccionarProductoCombo,
                )
                .input_style(input_rounded_style)
                .width(Length::Fixed(340.0)),
                button(text("+ Línea manual").size(13))
                    .padding([7, 12])
                    .style(secondary_btn_style)
                    .on_press(EmitirMessage::AgregarLineaVacia),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(12);

        if state.tipo_comprobante == TipoComprobante::NotaCredito {
            det_col = det_col.push(
                row![
                    text_input("Factura mod. (001-001-000000001)", &state.nc_num_doc_modificado)
                        .style(input_rounded_style)
                        .on_input(EmitirMessage::NcNumDocChanged)
                        .width(Length::Fixed(220.0)),
                    text_input("Fecha doc. (YYYY-MM-DD)", &state.nc_fecha_doc_sustento)
                        .style(input_rounded_style)
                        .on_input(EmitirMessage::NcFechaDocChanged)
                        .width(Length::Fixed(160.0)),
                    text_input("Motivo de modificación", &state.nc_motivo)
                        .style(input_rounded_style)
                        .on_input(EmitirMessage::NcMotivoChanged)
                        .width(Length::Fill),
                ]
                .spacing(10),
            );
        }

        det_col = det_col.push(tabla);
        container(det_col)
            .padding(18)
            .style(card_style)
            .width(Length::Fill)
    };

    // 3. Pago, Propina, Info Adicional y Totales
    let mut opciones_col = column![
        section_title("3", "Emisión, Pagos e Información Adicional"),
        row![
            column![
                text("Estab.").size(11).style(text_muted_style),
                text_input("001", &state.establecimiento)
                    .style(input_rounded_style)
                    .on_input(EmitirMessage::EstablecimientoChanged)
                    .width(Length::Fixed(64.0)),
            ]
            .spacing(4),
            column![
                text("Pto. Emi.").size(11).style(text_muted_style),
                text_input("001", &state.punto_emision)
                    .style(input_rounded_style)
                    .on_input(EmitirMessage::PuntoEmisionChanged)
                    .width(Length::Fixed(64.0)),
            ]
            .spacing(4),
            column![
                text("Propina ($)").size(11).style(text_muted_style),
                text_input("0.00", &state.propina)
                    .style(input_rounded_style)
                    .on_input(EmitirMessage::PropinaChanged)
                    .width(Length::Fixed(80.0)),
            ]
            .spacing(4),
            column![
                text("Algoritmo de firma").size(11).style(text_muted_style),
                pick_list(
                    OpcionAlgoritmo::TODOS,
                    Some(OpcionAlgoritmo(state.algoritmo_firma)),
                    EmitirMessage::AlgoritmoChanged,
                )
                .style(pick_rounded_style)
                .width(Length::Fill),
            ]
            .spacing(4)
            .width(Length::Fill),
        ]
        .spacing(10),
    ]
    .spacing(10);

    if state.tipo_comprobante == TipoComprobante::Factura {
        opciones_col = opciones_col.push(
            row![
                text("Formas de pago SRI").size(12).style(text_muted_style),
                space::horizontal(),
                button(text("+ Forma de pago").size(11))
                    .padding([4, 9])
                    .style(secondary_btn_style)
                    .on_press(EmitirMessage::AgregarFormaPago),
            ]
            .align_y(Alignment::Center),
        );
        for (idx, fp) in state.formas_pago.iter().enumerate() {
            opciones_col = opciones_col.push(
                row![
                    pick_list(
                        OpcionFormaPago::TODAS.to_vec(),
                        Some(fp.forma_pago.clone()),
                        move |sel| EmitirMessage::FormaPagoItemChanged(idx, sel),
                    )
                    .style(pick_rounded_style)
                    .width(Length::Fill),
                    text_input("Monto (opc.)", &fp.monto)
                        .style(input_rounded_style)
                        .on_input(move |v| EmitirMessage::FormaPagoMontoChanged(idx, v))
                        .width(Length::Fixed(95.0)),
                    text_input("Días", &fp.plazo_dias)
                        .style(input_rounded_style)
                        .on_input(move |v| EmitirMessage::FormaPagoPlazoChanged(idx, v))
                        .width(Length::Fixed(60.0)),
                    button(text("×").size(13))
                        .padding([4, 8])
                        .style(danger_soft_btn_style)
                        .on_press(EmitirMessage::EliminarFormaPago(idx)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
    }

    opciones_col = opciones_col.push(
        row![
            text("Información adicional (opcional)").size(12).style(text_muted_style),
            space::horizontal(),
            button(text("+ Campo adicional").size(11))
                .padding([4, 9])
                .style(secondary_btn_style)
                .on_press(EmitirMessage::AgregarInfoAdicional),
        ]
        .align_y(Alignment::Center),
    );
    for (idx, campo) in state.info_adicional.iter().enumerate() {
        opciones_col = opciones_col.push(
            row![
                text_input("Nombre (ej. Orden)", &campo.nombre)
                    .style(input_rounded_style)
                    .on_input(move |v| EmitirMessage::InfoNombreChanged(idx, v))
                    .width(Length::Fixed(160.0)),
                text_input("Valor", &campo.valor)
                    .style(input_rounded_style)
                    .on_input(move |v| EmitirMessage::InfoValorChanged(idx, v))
                    .width(Length::Fill),
                button(text("×").size(13))
                    .padding([4, 8])
                    .style(danger_soft_btn_style)
                    .on_press(EmitirMessage::EliminarInfoAdicional(idx)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }

    opciones_col = opciones_col.push(
        checkbox(state.enviar_correo)
            .label("Enviar XML autorizado + RIDE PDF por correo automáticamente")
            .on_toggle(EmitirMessage::EnviarCorreoToggled),
    );

    let opciones_pago = container(opciones_col)
        .padding(18)
        .style(card_style)
        .width(Length::FillPortion(3));

    let mut emitir_btn = button(
        text(if state.emitiendo {
            "Firmando y autorizando en SRI..."
        } else {
            "Emitir Factura (Ctrl+Enter)"
        })
        .size(15),
    )
    .padding([11, 16])
    .style(primary_btn_style)
    .width(Length::Fill);
    if !state.emitiendo {
        emitir_btn = emitir_btn.on_press(EmitirMessage::EmitirFactura);
    }

    let totales_card = container(
        column![
            text("Resumen Financiero").size(14).style(text_primary_style),
            row![
                text("Subtotal sin impuestos").size(13).style(text_muted_style),
                space::horizontal(),
                text(format!("${:.2}", subtotal)).size(14)
            ],
            row![
                text("Total descuento").size(13).style(text_muted_style),
                space::horizontal(),
                text(format!("${:.2}", descuento)).size(14)
            ],
            row![
                text("IVA").size(13).style(text_muted_style),
                space::horizontal(),
                text(format!("${:.2}", iva)).size(14)
            ],
            rule::horizontal(1),
            row![
                text("TOTAL A PAGAR").size(15),
                space::horizontal(),
                text(format!("${:.2}", total)).size(24).style(text_success_style),
            ]
            .align_y(Alignment::Center),
            emitir_btn,
            button(text("Limpiar formulario").size(13))
                .padding([8, 12])
                .style(secondary_btn_style)
                .on_press(EmitirMessage::LimpiarFormulario)
                .width(Length::Fill),
        ]
        .spacing(9),
    )
    .padding(18)
    .style(totals_hero_style)
    .width(Length::FillPortion(2));

    let mut cuerpo = column![].spacing(14);
    if let Some(aviso) = &state.mcp_aviso {
        cuerpo = cuerpo.push(
            container(
                row![
                    text(aviso).size(12),
                    space::horizontal(),
                    button(text("Ocultar").size(11))
                        .padding([4, 10])
                        .style(secondary_btn_style)
                        .on_press(EmitirMessage::DescartarAvisoMcp),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .padding(12)
            .style(alert_success_style)
            .width(Length::Fill),
        );
    }
    cuerpo = cuerpo
        .push(selector_tipo_card)
        .push(cliente_card)
        .push(detalles_card)
        .push(row![opciones_pago, totales_card].spacing(14));

    if let Some(err) = &state.error_validacion {
        cuerpo = cuerpo.push(
            container(text(err).size(13))
                .padding(12)
                .style(alert_error_style)
                .width(Length::Fill),
        );
    }

    if let Some(res) = &state.ultimo_resultado {
        let mut msgs_col = column![
            row![
                text(format!("Comprobante {}", res.numero_factura)).size(16),
                container(text(res.estado.as_str()).size(11))
                    .padding([3, 10])
                    .style(badge_estado_style(res.estado)),
                space::horizontal(),
                button(text("Copiar Clave").size(12))
                    .padding([6, 12])
                    .style(secondary_btn_style)
                    .on_press(EmitirMessage::CopiarClaveResultado(res.clave_acceso.clone())),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text(format!("Clave de acceso: {}", res.clave_acceso))
                .size(12)
                .style(text_muted_style),
        ]
        .spacing(8);

        if let Some(pdf_path) = &res.ride_pdf_path {
            msgs_col = msgs_col.push(
                row![
                    button(text("Abrir RIDE PDF").size(13))
                        .padding([7, 14])
                        .style(primary_btn_style)
                        .on_press(EmitirMessage::AbrirRideResultado(pdf_path.clone())),
                    text(if res.correo_enviado {
                        "Correo enviado al cliente."
                    } else {
                        res.nota_correo
                            .as_deref()
                            .unwrap_or("RIDE PDF guardado localmente.")
                    })
                    .size(13),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            );
        }

        for m in &res.mensajes {
            let st = if res.estado == EstadoFactura::Autorizado {
                text_success_style
            } else {
                text_danger_style
            };
            msgs_col = msgs_col.push(text(m).size(12).style(st));
        }

        let box_style = if res.estado == EstadoFactura::Autorizado {
            alert_success_style
        } else {
            card_style
        };

        cuerpo = cuerpo.push(
            container(msgs_col)
                .padding(16)
                .style(box_style)
                .width(Length::Fill),
        );
    }

    scrollable(cuerpo).height(Length::Fill).into()
}
