//! Vista principal de emisión rápida de facturas.

use std::str::FromStr;

use chrono::Local;
use iced::widget::{
    button, checkbox, column, combo_box, container, pick_list, row, rule, scrollable, space, text,
    text_input,
};
use iced::{Alignment, Element, Length};
use rust_decimal::Decimal;

use crate::app_service::{ResultadoFlujoEmision, SolicitudEmision};
use crate::domain::identificacion::validar_identificacion;
use crate::domain::{DetalleFactura, TarifaIva, TipoIdentificacion, redondear_2};
use crate::sri::firma::AlgoritmoFirma;
use crate::storage::models::{Cliente, EstadoFactura, FacturaRegistro, Producto};
use crate::ui::theme::{
    OpcionAlgoritmo, OpcionClienteCombo, OpcionFormaPago, OpcionProductoCombo, OpcionTarifaIva,
    OpcionTipoId, badge_estado_style, card_style, color_error, color_exito, soft_panel_style,
};

#[derive(Debug, Clone)]
pub struct LineaBorrador {
    pub codigo_principal: String,
    pub descripcion: String,
    pub cantidad: String,
    pub precio_unitario: String,
    pub descuento: String,
    pub tarifa_iva: TarifaIva,
}

impl Default for LineaBorrador {
    fn default() -> Self {
        Self {
            codigo_principal: "SERV-01".to_string(),
            descripcion: String::new(),
            cantidad: "1".to_string(),
            precio_unitario: "0.00".to_string(),
            descuento: "0.00".to_string(),
            tarifa_iva: TarifaIva::Quince,
        }
    }
}

#[derive(Debug, Clone)]
pub enum EmitirMessage {
    SeleccionarClienteCombo(OpcionClienteCombo),
    UsarConsumidorFinal,
    TipoIdChanged(OpcionTipoId),
    IdentificacionChanged(String),
    RazonSocialChanged(String),
    DireccionChanged(String),
    CorreoChanged(String),
    GuardarClienteToggled(bool),
    EstablecimientoChanged(String),
    PuntoEmisionChanged(String),
    FormaPagoChanged(OpcionFormaPago),
    PlazoDiasChanged(String),
    AlgoritmoChanged(OpcionAlgoritmo),
    EnviarCorreoToggled(bool),
    SeleccionarProductoCombo(OpcionProductoCombo),
    AgregarLineaVacia,
    EliminarLinea(usize),
    LineaCodigoChanged(usize, String),
    LineaDescripcionChanged(usize, String),
    LineaCantidadChanged(usize, String),
    LineaPrecioChanged(usize, String),
    LineaDescuentoChanged(usize, String),
    LineaTarifaChanged(usize, OpcionTarifaIva),
    EmitirFactura,
    LimpiarFormulario,
    AbrirRideResultado(String),
    CopiarClaveResultado(String),
}

pub struct EmitirState {
    pub clientes_combo: combo_box::State<OpcionClienteCombo>,
    pub cliente_seleccionado: Option<OpcionClienteCombo>,
    pub productos_combo: combo_box::State<OpcionProductoCombo>,
    pub producto_seleccionado: Option<OpcionProductoCombo>,
    pub cliente_id: Option<i64>,
    pub tipo_id: TipoIdentificacion,
    pub identificacion: String,
    pub razon_social: String,
    pub direccion: String,
    pub correo: String,
    pub guardar_cliente: bool,
    pub establecimiento: String,
    pub punto_emision: String,
    pub forma_pago: OpcionFormaPago,
    pub plazo_dias: String,
    pub algoritmo_firma: AlgoritmoFirma,
    pub enviar_correo: bool,
    pub lineas: Vec<LineaBorrador>,
    pub emitiendo: bool,
    pub error_validacion: Option<String>,
    pub ultimo_resultado: Option<ResultadoFlujoEmision>,
}

impl EmitirState {
    pub fn nuevo(clientes: &[Cliente], productos: &[Producto]) -> Self {
        let mut s = Self {
            clientes_combo: combo_box::State::new(
                clientes.iter().cloned().map(OpcionClienteCombo).collect(),
            ),
            cliente_seleccionado: None,
            productos_combo: combo_box::State::new(
                productos.iter().cloned().map(OpcionProductoCombo).collect(),
            ),
            producto_seleccionado: None,
            cliente_id: None,
            tipo_id: TipoIdentificacion::ConsumidorFinal,
            identificacion: "9999999999999".to_string(),
            razon_social: "CONSUMIDOR FINAL".to_string(),
            direccion: String::new(),
            correo: String::new(),
            guardar_cliente: true,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            forma_pago: OpcionFormaPago::TODAS[0].clone(),
            plazo_dias: "0".to_string(),
            algoritmo_firma: AlgoritmoFirma::Sha1,
            enviar_correo: true,
            lineas: vec![LineaBorrador::default()],
            emitiendo: false,
            error_validacion: None,
            ultimo_resultado: None,
        };
        if s.lineas.is_empty() {
            s.lineas.push(LineaBorrador::default());
        }
        s
    }

    pub fn recargar_combos(&mut self, clientes: &[Cliente], productos: &[Producto]) {
        self.clientes_combo =
            combo_box::State::new(clientes.iter().cloned().map(OpcionClienteCombo).collect());
        self.productos_combo =
            combo_box::State::new(productos.iter().cloned().map(OpcionProductoCombo).collect());
    }

    pub fn cargar_desde_duplicado(
        &mut self,
        reg: &FacturaRegistro,
        detalles: Vec<DetalleFactura>,
        direccion: Option<String>,
        correo: Option<String>,
    ) {
        self.cliente_id = reg.cliente_id;
        self.identificacion = reg.cliente_identificacion.clone();
        self.razon_social = reg.cliente_razon_social.clone();
        self.tipo_id = if reg.cliente_identificacion == "9999999999999" {
            TipoIdentificacion::ConsumidorFinal
        } else if reg.cliente_identificacion.len() == 13 {
            TipoIdentificacion::Ruc
        } else if reg.cliente_identificacion.len() == 10 {
            TipoIdentificacion::Cedula
        } else {
            TipoIdentificacion::Pasaporte
        };
        self.direccion = direccion.unwrap_or_default();
        self.correo = correo.unwrap_or_default();
        self.establecimiento = reg.establecimiento.clone();
        self.punto_emision = reg.punto_emision.clone();
        self.lineas = detalles
            .into_iter()
            .map(|d| LineaBorrador {
                codigo_principal: d.codigo_principal,
                descripcion: d.descripcion,
                cantidad: d.cantidad.normalize().to_string(),
                precio_unitario: d.precio_unitario.normalize().to_string(),
                descuento: d.descuento.normalize().to_string(),
                tarifa_iva: d.tarifa_iva,
            })
            .collect();
        if self.lineas.is_empty() {
            self.lineas.push(LineaBorrador::default());
        }
        self.ultimo_resultado = None;
        self.error_validacion = None;
    }

    pub fn limpiar(&mut self) {
        self.cliente_seleccionado = None;
        self.producto_seleccionado = None;
        self.cliente_id = None;
        self.tipo_id = TipoIdentificacion::ConsumidorFinal;
        self.identificacion = "9999999999999".to_string();
        self.razon_social = "CONSUMIDOR FINAL".to_string();
        self.direccion.clear();
        self.correo.clear();
        self.lineas = vec![LineaBorrador::default()];
        self.error_validacion = None;
        self.ultimo_resultado = None;
    }

    pub fn construir_solicitud(&self) -> Result<SolicitudEmision, String> {
        validar_identificacion(self.tipo_id, &self.identificacion)
            .map_err(|e| format!("Identificación del comprador: {e}"))?;
        if self.razon_social.trim().is_empty() {
            return Err("Ingresa la razón social o nombre del comprador.".to_string());
        }
        if self.establecimiento.trim().len() != 3 || self.punto_emision.trim().len() != 3 {
            return Err("Establecimiento y punto de emisión deben tener 3 dígitos (ej. 001).".to_string());
        }

        let mut detalles = Vec::with_capacity(self.lineas.len());
        for (idx, l) in self.lineas.iter().enumerate() {
            if l.descripcion.trim().is_empty() {
                return Err(format!("Línea #{}: la descripción no puede estar vacía.", idx + 1));
            }
            let cantidad = Decimal::from_str(l.cantidad.trim())
                .map_err(|_| format!("Línea #{}: cantidad inválida.", idx + 1))?;
            let precio = Decimal::from_str(l.precio_unitario.trim())
                .map_err(|_| format!("Línea #{}: precio unitario inválido.", idx + 1))?;
            let descuento = if l.descuento.trim().is_empty() {
                Decimal::ZERO
            } else {
                Decimal::from_str(l.descuento.trim())
                    .map_err(|_| format!("Línea #{}: descuento inválido.", idx + 1))?
            };
            if cantidad <= Decimal::ZERO {
                return Err(format!("Línea #{}: la cantidad debe ser mayor a 0.", idx + 1));
            }
            if precio < Decimal::ZERO || descuento < Decimal::ZERO {
                return Err(format!(
                    "Línea #{}: precio y descuento no pueden ser negativos.",
                    idx + 1
                ));
            }
            detalles.push(DetalleFactura {
                codigo_principal: if l.codigo_principal.trim().is_empty() {
                    format!("ITEM-{:02}", idx + 1)
                } else {
                    l.codigo_principal.trim().to_string()
                },
                codigo_auxiliar: None,
                descripcion: l.descripcion.trim().to_string(),
                cantidad,
                precio_unitario: precio,
                descuento,
                tarifa_iva: l.tarifa_iva,
            });
        }

        if detalles.is_empty() {
            return Err("Agrega al menos un detalle a la factura.".to_string());
        }

        let plazo_dias = self.plazo_dias.trim().parse::<u32>().unwrap_or(0);

        Ok(SolicitudEmision {
            establecimiento: self.establecimiento.trim().to_string(),
            punto_emision: self.punto_emision.trim().to_string(),
            fecha_emision: Local::now().date_naive(),
            tipo_identificacion_comprador: self.tipo_id,
            razon_social_comprador: self.razon_social.trim().to_string(),
            identificacion_comprador: self.identificacion.trim().to_string(),
            direccion_comprador: opt_non_empty(&self.direccion),
            correo_comprador: opt_non_empty(&self.correo),
            cliente_id: self.cliente_id,
            guardar_cliente: self.guardar_cliente,
            forma_pago_codigo: self.forma_pago.codigo.to_string(),
            plazo_dias,
            detalles,
            info_adicional: vec![],
            algoritmo_firma: self.algoritmo_firma,
            enviar_por_correo: self.enviar_correo,
        })
    }

    fn calcular_resumen_en_vivo(&self) -> (Decimal, Decimal, Decimal, Decimal) {
        let mut sub_sin_imp = Decimal::ZERO;
        let mut total_desc = Decimal::ZERO;
        let mut total_iva = Decimal::ZERO;
        let cien = Decimal::from(100);

        for l in &self.lineas {
            let cant = Decimal::from_str(l.cantidad.trim()).unwrap_or(Decimal::ZERO);
            let precio = Decimal::from_str(l.precio_unitario.trim()).unwrap_or(Decimal::ZERO);
            let desc = Decimal::from_str(l.descuento.trim()).unwrap_or(Decimal::ZERO);
            let base = redondear_2((cant * precio) - desc).max(Decimal::ZERO);
            let iva = redondear_2(base * l.tarifa_iva.porcentaje() / cien);

            sub_sin_imp = redondear_2(sub_sin_imp + base);
            total_desc = redondear_2(total_desc + redondear_2(desc.max(Decimal::ZERO)));
            total_iva = redondear_2(total_iva + iva);
        }
        let total = redondear_2(sub_sin_imp + total_iva);
        (sub_sin_imp, total_desc, total_iva, total)
    }
}

fn opt_non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

pub fn update_emitir(state: &mut EmitirState, msg: EmitirMessage) {
    state.error_validacion = None;
    match msg {
        EmitirMessage::SeleccionarClienteCombo(sel) => {
            state.cliente_id = sel.0.id;
            state.tipo_id = sel.0.tipo_identificacion;
            state.identificacion = sel.0.identificacion.clone();
            state.razon_social = sel.0.razon_social.clone();
            state.direccion = sel.0.direccion.clone().unwrap_or_default();
            state.correo = sel.0.correo.clone().unwrap_or_default();
            state.cliente_seleccionado = Some(sel);
        }
        EmitirMessage::UsarConsumidorFinal => {
            state.cliente_seleccionado = None;
            state.cliente_id = None;
            state.tipo_id = TipoIdentificacion::ConsumidorFinal;
            state.identificacion = "9999999999999".to_string();
            state.razon_social = "CONSUMIDOR FINAL".to_string();
            state.direccion.clear();
            state.correo.clear();
        }
        EmitirMessage::TipoIdChanged(t) => {
            state.tipo_id = t.0;
            if t.0 == TipoIdentificacion::ConsumidorFinal {
                state.identificacion = "9999999999999".to_string();
                state.razon_social = "CONSUMIDOR FINAL".to_string();
            }
        }
        EmitirMessage::IdentificacionChanged(v) => {
            state.identificacion = v;
            state.cliente_id = None;
        }
        EmitirMessage::RazonSocialChanged(v) => state.razon_social = v,
        EmitirMessage::DireccionChanged(v) => state.direccion = v,
        EmitirMessage::CorreoChanged(v) => state.correo = v,
        EmitirMessage::GuardarClienteToggled(b) => state.guardar_cliente = b,
        EmitirMessage::EstablecimientoChanged(v) => state.establecimiento = v,
        EmitirMessage::PuntoEmisionChanged(v) => state.punto_emision = v,
        EmitirMessage::FormaPagoChanged(fp) => state.forma_pago = fp,
        EmitirMessage::PlazoDiasChanged(v) => state.plazo_dias = v,
        EmitirMessage::AlgoritmoChanged(a) => state.algoritmo_firma = a.0,
        EmitirMessage::EnviarCorreoToggled(b) => state.enviar_correo = b,
        EmitirMessage::SeleccionarProductoCombo(sel) => {
            let nueva = LineaBorrador {
                codigo_principal: sel.0.codigo_principal.clone(),
                descripcion: sel.0.descripcion.clone(),
                cantidad: "1".to_string(),
                precio_unitario: sel.0.precio_unitario.normalize().to_string(),
                descuento: "0.00".to_string(),
                tarifa_iva: sel.0.tarifa_iva,
            };
            // Reemplazar primera línea si está vacía para mayor agilidad
            if state.lineas.len() == 1 && state.lineas[0].descripcion.trim().is_empty() {
                state.lineas[0] = nueva;
            } else {
                state.lineas.push(nueva);
            }
            state.producto_seleccionado = None;
        }
        EmitirMessage::AgregarLineaVacia => state.lineas.push(LineaBorrador::default()),
        EmitirMessage::EliminarLinea(idx) => {
            if state.lineas.len() > 1 && idx < state.lineas.len() {
                state.lineas.remove(idx);
            }
        }
        EmitirMessage::LineaCodigoChanged(idx, v) => {
            if let Some(l) = state.lineas.get_mut(idx) {
                l.codigo_principal = v;
            }
        }
        EmitirMessage::LineaDescripcionChanged(idx, v) => {
            if let Some(l) = state.lineas.get_mut(idx) {
                l.descripcion = v;
            }
        }
        EmitirMessage::LineaCantidadChanged(idx, v) => {
            if let Some(l) = state.lineas.get_mut(idx) {
                l.cantidad = v;
            }
        }
        EmitirMessage::LineaPrecioChanged(idx, v) => {
            if let Some(l) = state.lineas.get_mut(idx) {
                l.precio_unitario = v;
            }
        }
        EmitirMessage::LineaDescuentoChanged(idx, v) => {
            if let Some(l) = state.lineas.get_mut(idx) {
                l.descuento = v;
            }
        }
        EmitirMessage::LineaTarifaChanged(idx, t) => {
            if let Some(l) = state.lineas.get_mut(idx) {
                l.tarifa_iva = t.0;
            }
        }
        EmitirMessage::LimpiarFormulario => state.limpiar(),
        EmitirMessage::EmitirFactura
        | EmitirMessage::AbrirRideResultado(_)
        | EmitirMessage::CopiarClaveResultado(_) => {}
    }
}

pub fn view_emitir<'a>(state: &'a EmitirState) -> Element<'a, EmitirMessage> {
    let (subtotal, descuento, iva, total) = state.calcular_resumen_en_vivo();

    // 1. Tarjeta de Cliente
    let cliente_card = container(
        column![
            row![
                text("1. Datos del Comprador").size(16),
                space::horizontal(),
                button(text("Consumidor Final").size(13))
                    .style(button::secondary)
                    .on_press(EmitirMessage::UsarConsumidorFinal),
            ]
            .align_y(Alignment::Center),
            combo_box(
                &state.clientes_combo,
                "Buscar cliente guardado por RUC, cédula o nombre...",
                state.cliente_seleccionado.as_ref(),
                EmitirMessage::SeleccionarClienteCombo,
            )
            .width(Length::Fill),
            row![
                pick_list(
                    OpcionTipoId::TODAS,
                    Some(OpcionTipoId(state.tipo_id)),
                    EmitirMessage::TipoIdChanged,
                )
                .width(Length::Fixed(200.0)),
                text_input("Identificación (RUC / Cédula)", &state.identificacion)
                    .on_input(EmitirMessage::IdentificacionChanged)
                    .width(Length::Fixed(180.0)),
                text_input("Razón social / Nombres", &state.razon_social)
                    .on_input(EmitirMessage::RazonSocialChanged)
                    .width(Length::Fill),
            ]
            .spacing(10),
            row![
                text_input("Dirección (opcional)", &state.direccion)
                    .on_input(EmitirMessage::DireccionChanged)
                    .width(Length::Fill),
                text_input("Correo electrónico (para envío de XML/RIDE)", &state.correo)
                    .on_input(EmitirMessage::CorreoChanged)
                    .width(Length::Fill),
                checkbox(state.guardar_cliente)
                    .label("Guardar en catálogo")
                    .on_toggle(EmitirMessage::GuardarClienteToggled),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(10),
    )
    .padding(16)
    .style(card_style)
    .width(Length::Fill);

    // 2. Tarjeta de Detalles
    let mut tabla = column![
        row![
            text("Código").size(12).width(Length::Fixed(95.0)),
            text("Descripción").size(12).width(Length::Fill),
            text("Cant.").size(12).width(Length::Fixed(70.0)),
            text("P. Unit.").size(12).width(Length::Fixed(90.0)),
            text("Desc.").size(12).width(Length::Fixed(75.0)),
            text("IVA").size(12).width(Length::Fixed(115.0)),
            text("Subtotal").size(12).width(Length::Fixed(85.0)),
            space::horizontal().width(Length::Fixed(34.0)),
        ]
        .spacing(8),
        rule::horizontal(1),
    ]
    .spacing(6);

    for (idx, linea) in state.lineas.iter().enumerate() {
        let cant = Decimal::from_str(linea.cantidad.trim()).unwrap_or(Decimal::ZERO);
        let precio = Decimal::from_str(linea.precio_unitario.trim()).unwrap_or(Decimal::ZERO);
        let desc = Decimal::from_str(linea.descuento.trim()).unwrap_or(Decimal::ZERO);
        let base_linea = redondear_2((cant * precio) - desc).max(Decimal::ZERO);

        let fila = row![
            text_input("Código", &linea.codigo_principal)
                .on_input(move |v| EmitirMessage::LineaCodigoChanged(idx, v))
                .width(Length::Fixed(95.0)),
            text_input("Descripción del producto o servicio", &linea.descripcion)
                .on_input(move |v| EmitirMessage::LineaDescripcionChanged(idx, v))
                .width(Length::Fill),
            text_input("1", &linea.cantidad)
                .on_input(move |v| EmitirMessage::LineaCantidadChanged(idx, v))
                .width(Length::Fixed(70.0)),
            text_input("0.00", &linea.precio_unitario)
                .on_input(move |v| EmitirMessage::LineaPrecioChanged(idx, v))
                .width(Length::Fixed(90.0)),
            text_input("0.00", &linea.descuento)
                .on_input(move |v| EmitirMessage::LineaDescuentoChanged(idx, v))
                .width(Length::Fixed(75.0)),
            pick_list(
                OpcionTarifaIva::TODAS,
                Some(OpcionTarifaIva(linea.tarifa_iva)),
                move |t| EmitirMessage::LineaTarifaChanged(idx, t),
            )
            .width(Length::Fixed(115.0)),
            text(format!("${:.2}", base_linea))
                .size(14)
                .width(Length::Fixed(85.0)),
            button(text("X").size(12))
                .style(button::danger)
                .on_press(EmitirMessage::EliminarLinea(idx))
                .width(Length::Fixed(34.0)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        tabla = tabla.push(fila);
    }

    let detalles_card = container(
        column![
            row![
                text("2. Detalles de la Factura").size(16),
                space::horizontal(),
                combo_box(
                    &state.productos_combo,
                    "Agregar desde catálogo de productos...",
                    state.producto_seleccionado.as_ref(),
                    EmitirMessage::SeleccionarProductoCombo,
                )
                .width(Length::Fixed(340.0)),
                button(text("+ Línea manual").size(13))
                    .style(button::secondary)
                    .on_press(EmitirMessage::AgregarLineaVacia),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            tabla,
        ]
        .spacing(12),
    )
    .padding(16)
    .style(card_style)
    .width(Length::Fill);

    // 3. Pago, opciones y Totales
    let opciones_pago = container(
        column![
            text("3. Emisión y Forma de Pago").size(16),
            row![
                text("Estab.").size(13),
                text_input("001", &state.establecimiento)
                    .on_input(EmitirMessage::EstablecimientoChanged)
                    .width(Length::Fixed(58.0)),
                text("Pto. Emi.").size(13),
                text_input("001", &state.punto_emision)
                    .on_input(EmitirMessage::PuntoEmisionChanged)
                    .width(Length::Fixed(58.0)),
                text("Plazo (días)").size(13),
                text_input("0", &state.plazo_dias)
                    .on_input(EmitirMessage::PlazoDiasChanged)
                    .width(Length::Fixed(60.0)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                pick_list(
                    OpcionFormaPago::TODAS.to_vec(),
                    Some(state.forma_pago.clone()),
                    EmitirMessage::FormaPagoChanged,
                )
                .width(Length::Fill),
                pick_list(
                    OpcionAlgoritmo::TODOS,
                    Some(OpcionAlgoritmo(state.algoritmo_firma)),
                    EmitirMessage::AlgoritmoChanged,
                )
                .width(Length::Fixed(210.0)),
            ]
            .spacing(10),
            checkbox(state.enviar_correo)
                .label("Enviar XML autorizado + RIDE PDF por correo automáticamente")
                .on_toggle(EmitirMessage::EnviarCorreoToggled),
        ]
        .spacing(10),
    )
    .padding(16)
    .style(card_style)
    .width(Length::FillPortion(3));

    let mut emitir_btn = button(
        text(if state.emitiendo {
            "Emitiendo y autorizando en SRI..."
        } else {
            "Emitir Factura (Ctrl+Enter)"
        })
        .size(15),
    )
    .style(button::primary)
    .width(Length::Fill);
    if !state.emitiendo {
        emitir_btn = emitir_btn.on_press(EmitirMessage::EmitirFactura);
    }

    let totales_card = container(
        column![
            row![text("Subtotal sin impuestos:"), space::horizontal(), text(format!("${:.2}", subtotal))],
            row![text("Descuento:"), space::horizontal(), text(format!("${:.2}", descuento))],
            row![text("IVA:"), space::horizontal(), text(format!("${:.2}", iva))],
            rule::horizontal(1),
            row![
                text("TOTAL:").size(18),
                space::horizontal(),
                text(format!("${:.2}", total)).size(20).color(color_exito()),
            ]
            .align_y(Alignment::Center),
            emitir_btn,
            button(text("Limpiar formulario").size(13))
                .style(button::secondary)
                .on_press(EmitirMessage::LimpiarFormulario)
                .width(Length::Fill),
        ]
        .spacing(8),
    )
    .padding(16)
    .style(soft_panel_style)
    .width(Length::FillPortion(2));

    let mut cuerpo = column![
        cliente_card,
        detalles_card,
        row![opciones_pago, totales_card].spacing(14),
    ]
    .spacing(14);

    if let Some(err) = &state.error_validacion {
        cuerpo = cuerpo.push(
            container(text(err).color(color_error()).size(14))
                .padding(12)
                .style(card_style)
                .width(Length::Fill),
        );
    }

    if let Some(res) = &state.ultimo_resultado {
        let mut msgs_col = column![
            row![
                text(format!("Factura {}", res.numero_factura)).size(16),
                container(text(res.estado.as_str()).size(12))
                    .padding([3, 8])
                    .style(badge_estado_style(res.estado)),
                space::horizontal(),
                button(text("Copiar Clave").size(12))
                    .style(button::secondary)
                    .on_press(EmitirMessage::CopiarClaveResultado(res.clave_acceso.clone())),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text(format!("Clave de acceso: {}", res.clave_acceso)).size(12),
        ]
        .spacing(6);

        if let Some(pdf_path) = &res.ride_pdf_path {
            msgs_col = msgs_col.push(
                row![
                    button(text("Abrir RIDE PDF").size(13))
                        .style(button::primary)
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
            let color = if res.estado == EstadoFactura::Autorizado {
                color_exito()
            } else {
                color_error()
            };
            msgs_col = msgs_col.push(text(m).size(12).color(color));
        }

        cuerpo = cuerpo.push(
            container(msgs_col)
                .padding(14)
                .style(card_style)
                .width(Length::Fill),
        );
    }

    scrollable(cuerpo).height(Length::Fill).into()
}
