//! Vista principal de emisión rápida de facturas.

use std::fmt;
use std::str::FromStr;

use chrono::{Local, NaiveDate};
use iced::widget::{
    button, checkbox, column, combo_box, container, pick_list, row, rule, scrollable, space, text,
    text_input,
};
use iced::{Alignment, Element, Length};
use rust_decimal::Decimal;

use crate::app_service::{
    ResultadoFlujoEmision, SolicitudComprobante, SolicitudEmision, SolicitudNotaCredito,
    SolicitudRetencion,
};
use crate::domain::identificacion::validar_identificacion;
use crate::domain::{
    CampoAdicional, ComprobanteBorrador, DetalleFactura, FormaPago, ImpuestoRetencion, TarifaIva,
    TipoComprobante, TipoIdentificacion, calcular_base_linea, calcular_totales_preview,
    redondear_2,
};
use crate::sri::firma::AlgoritmoFirma;
use crate::storage::models::{Cliente, EstadoFactura, FacturaRegistro, Producto, PuntoEmision};
use crate::ui::theme::{
    OpcionAlgoritmo, OpcionClienteCombo, OpcionFormaPago, OpcionProductoCombo, OpcionTarifaIva,
    OpcionTipoId, alert_error_style, alert_success_style, badge_estado_style, card_style,
    danger_soft_btn_style, input_rounded_style, pick_rounded_style, primary_btn_style,
    secondary_btn_style, step_badge_style, table_header_style, text_danger_style,
    text_muted_style, text_primary_style, text_success_style, totals_hero_style,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpcionTipoComprobante(pub TipoComprobante);

impl OpcionTipoComprobante {
    pub const TODAS: [Self; 3] = [
        Self(TipoComprobante::Factura),
        Self(TipoComprobante::NotaCredito),
        Self(TipoComprobante::Retencion),
    ];
}

impl fmt::Display for OpcionTipoComprobante {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            TipoComprobante::Factura => write!(f, "Factura (01)"),
            TipoComprobante::NotaCredito => write!(f, "Nota de Crédito (04)"),
            TipoComprobante::Retencion => write!(f, "Comprobante de Retención (07)"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpcionPuntoEmision {
    pub establecimiento: String,
    pub punto_emision: String,
}

impl fmt::Display for OpcionPuntoEmision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}", self.establecimiento, self.punto_emision)
    }
}

#[derive(Debug, Clone)]
pub struct FormaPagoBorrador {
    pub forma_pago: OpcionFormaPago,
    pub monto: String,
    pub plazo_dias: String,
    pub unidad_tiempo: String,
}

impl Default for FormaPagoBorrador {
    fn default() -> Self {
        Self {
            forma_pago: OpcionFormaPago::TODAS[0].clone(),
            monto: String::new(),
            plazo_dias: "0".to_string(),
            unidad_tiempo: "dias".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CampoAdicionalBorrador {
    pub nombre: String,
    pub valor: String,
}

#[derive(Debug, Clone)]
pub struct RetencionLineaBorrador {
    pub codigo: String,
    pub codigo_retencion: String,
    pub base_imponible: String,
    pub porcentaje_retener: String,
    pub num_doc_sustento: String,
    pub fecha_doc_sustento: String,
}

impl Default for RetencionLineaBorrador {
    fn default() -> Self {
        Self {
            codigo: "1".to_string(),
            codigo_retencion: "303".to_string(),
            base_imponible: "100.00".to_string(),
            porcentaje_retener: "10".to_string(),
            num_doc_sustento: "001001000000001".to_string(),
            fecha_doc_sustento: Local::now().date_naive().format("%Y-%m-%d").to_string(),
        }
    }
}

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
    TipoComprobanteChanged(OpcionTipoComprobante),
    SeleccionarPuntoEmision(OpcionPuntoEmision),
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
    PropinaChanged(String),
    AgregarFormaPago,
    EliminarFormaPago(usize),
    FormaPagoItemChanged(usize, OpcionFormaPago),
    FormaPagoMontoChanged(usize, String),
    FormaPagoPlazoChanged(usize, String),
    AgregarInfoAdicional,
    EliminarInfoAdicional(usize),
    InfoNombreChanged(usize, String),
    InfoValorChanged(usize, String),
    NcNumDocChanged(String),
    NcFechaDocChanged(String),
    NcMotivoChanged(String),
    RetPeriodoChanged(String),
    AgregarLineaRetencion,
    EliminarLineaRetencion(usize),
    RetCodigoChanged(usize, String),
    RetCodigoRetChanged(usize, String),
    RetBaseChanged(usize, String),
    RetPorcentajeChanged(usize, String),
    RetNumDocChanged(usize, String),
    RetFechaDocChanged(usize, String),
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
    pub tipo_comprobante: TipoComprobante,
    pub puntos_emision: Vec<OpcionPuntoEmision>,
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
    pub propina: String,
    pub formas_pago: Vec<FormaPagoBorrador>,
    pub info_adicional: Vec<CampoAdicionalBorrador>,
    pub nc_num_doc_modificado: String,
    pub nc_fecha_doc_sustento: String,
    pub nc_motivo: String,
    pub ret_periodo_fiscal: String,
    pub ret_lineas: Vec<RetencionLineaBorrador>,
    pub algoritmo_firma: AlgoritmoFirma,
    pub enviar_correo: bool,
    pub lineas: Vec<LineaBorrador>,
    pub emitiendo: bool,
    pub error_validacion: Option<String>,
    pub ultimo_resultado: Option<ResultadoFlujoEmision>,
}

impl EmitirState {
    pub fn nuevo(clientes: &[Cliente], productos: &[Producto]) -> Self {
        let hoy = Local::now().date_naive();
        Self {
            tipo_comprobante: TipoComprobante::Factura,
            puntos_emision: vec![OpcionPuntoEmision {
                establecimiento: "001".to_string(),
                punto_emision: "001".to_string(),
            }],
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
            propina: "0.00".to_string(),
            formas_pago: vec![FormaPagoBorrador::default()],
            info_adicional: Vec::new(),
            nc_num_doc_modificado: "001-001-000000001".to_string(),
            nc_fecha_doc_sustento: hoy.format("%Y-%m-%d").to_string(),
            nc_motivo: "Anulación / devolución".to_string(),
            ret_periodo_fiscal: hoy.format("%m/%Y").to_string(),
            ret_lineas: vec![RetencionLineaBorrador::default()],
            algoritmo_firma: AlgoritmoFirma::Sha1,
            enviar_correo: true,
            lineas: vec![LineaBorrador::default()],
            emitiendo: false,
            error_validacion: None,
            ultimo_resultado: None,
        }
    }

    pub fn recargar_puntos(&mut self, puntos: &[PuntoEmision]) {
        let activos: Vec<OpcionPuntoEmision> = puntos
            .iter()
            .filter(|p| p.activo)
            .map(|p| OpcionPuntoEmision {
                establecimiento: p.establecimiento.clone(),
                punto_emision: p.punto_emision.clone(),
            })
            .collect();
        if !activos.is_empty() {
            self.puntos_emision = activos;
        }
    }

    pub fn recargar_combos(&mut self, clientes: &[Cliente], productos: &[Producto]) {
        self.clientes_combo =
            combo_box::State::new(clientes.iter().cloned().map(OpcionClienteCombo).collect());
        self.productos_combo =
            combo_box::State::new(productos.iter().cloned().map(OpcionProductoCombo).collect());
    }

    fn aplicar_identidad_duplicada(
        &mut self,
        cliente_id: Option<i64>,
        tipo_id: TipoIdentificacion,
        identificacion: String,
        razon_social: String,
        direccion: Option<String>,
        correo: Option<String>,
    ) {
        self.cliente_seleccionado = None;
        self.producto_seleccionado = None;
        self.cliente_id = cliente_id;
        self.tipo_id = tipo_id;
        self.identificacion = identificacion;
        self.razon_social = razon_social;
        self.direccion = direccion.unwrap_or_default();
        self.correo = correo.unwrap_or_default();
    }

    fn detalles_a_lineas_borrador(detalles: Vec<DetalleFactura>) -> Vec<LineaBorrador> {
        let mut lineas: Vec<LineaBorrador> = detalles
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
        if lineas.is_empty() {
            lineas.push(LineaBorrador::default());
        }
        lineas
    }

    fn campos_adicionales_a_borrador(campos: Vec<CampoAdicional>) -> Vec<CampoAdicionalBorrador> {
        campos
            .into_iter()
            .map(|c| CampoAdicionalBorrador {
                nombre: c.nombre,
                valor: c.valor,
            })
            .collect()
    }

    pub fn cargar_comprobante_duplicado(
        &mut self,
        reg: &FacturaRegistro,
        comprobante: ComprobanteBorrador,
    ) {
        self.establecimiento = reg.establecimiento.clone();
        self.punto_emision = reg.punto_emision.clone();
        self.ultimo_resultado = None;
        self.error_validacion = None;

        match comprobante {
            ComprobanteBorrador::Factura(b) => {
                self.tipo_comprobante = TipoComprobante::Factura;
                self.aplicar_identidad_duplicada(
                    reg.cliente_id,
                    b.tipo_identificacion_comprador,
                    b.identificacion_comprador,
                    b.razon_social_comprador,
                    b.direccion_comprador,
                    b.correo_comprador,
                );
                self.propina = b.propina.normalize().to_string();
                let mut formas: Vec<FormaPagoBorrador> = b
                    .formas_pago
                    .into_iter()
                    .map(|fp| FormaPagoBorrador {
                        forma_pago: OpcionFormaPago::desde_codigo(&fp.codigo),
                        monto: fp.total.map(|t| t.normalize().to_string()).unwrap_or_default(),
                        plazo_dias: fp.plazo.to_string(),
                        unidad_tiempo: fp.unidad_tiempo,
                    })
                    .collect();
                if formas.is_empty() {
                    formas.push(FormaPagoBorrador::default());
                }
                self.forma_pago = formas[0].forma_pago.clone();
                self.plazo_dias = formas[0].plazo_dias.clone();
                self.formas_pago = formas;
                self.info_adicional = Self::campos_adicionales_a_borrador(b.info_adicional);
                self.lineas = Self::detalles_a_lineas_borrador(b.detalles);
            }
            ComprobanteBorrador::NotaCredito(nc) => {
                self.tipo_comprobante = TipoComprobante::NotaCredito;
                self.aplicar_identidad_duplicada(
                    reg.cliente_id,
                    nc.tipo_identificacion_comprador,
                    nc.identificacion_comprador,
                    nc.razon_social_comprador,
                    None,
                    nc.correo_comprador,
                );
                self.nc_num_doc_modificado = nc.num_doc_modificado;
                self.nc_fecha_doc_sustento = nc.fecha_emision_doc_sustento.format("%Y-%m-%d").to_string();
                self.nc_motivo = nc.motivo;
                self.info_adicional = Self::campos_adicionales_a_borrador(nc.info_adicional);
                self.lineas = Self::detalles_a_lineas_borrador(nc.detalles);
            }
            ComprobanteBorrador::Retencion(r) => {
                self.tipo_comprobante = TipoComprobante::Retencion;
                self.aplicar_identidad_duplicada(
                    reg.cliente_id,
                    r.tipo_identificacion_sujeto,
                    r.identificacion_sujeto,
                    r.razon_social_sujeto,
                    None,
                    r.correo_sujeto,
                );
                self.ret_periodo_fiscal = r.periodo_fiscal;
                let mut lineas_ret: Vec<RetencionLineaBorrador> = r
                    .impuestos
                    .into_iter()
                    .map(|imp| RetencionLineaBorrador {
                        codigo: imp.codigo,
                        codigo_retencion: imp.codigo_retencion,
                        base_imponible: imp.base_imponible.normalize().to_string(),
                        porcentaje_retener: imp.porcentaje_retener.normalize().to_string(),
                        num_doc_sustento: imp.num_doc_sustento,
                        fecha_doc_sustento: imp
                            .fecha_emision_doc_sustento
                            .format("%Y-%m-%d")
                            .to_string(),
                    })
                    .collect();
                if lineas_ret.is_empty() {
                    lineas_ret.push(RetencionLineaBorrador::default());
                }
                self.ret_lineas = lineas_ret;
                self.info_adicional = Self::campos_adicionales_a_borrador(r.info_adicional);
            }
        }
    }

    pub fn cargar_desde_duplicado(
        &mut self,
        reg: &FacturaRegistro,
        detalles: Vec<DetalleFactura>,
        direccion: Option<String>,
        correo: Option<String>,
    ) {
        let tipo_id = if reg.cliente_identificacion == "9999999999999" {
            TipoIdentificacion::ConsumidorFinal
        } else if reg.cliente_identificacion.len() == 13 {
            TipoIdentificacion::Ruc
        } else if reg.cliente_identificacion.len() == 10 {
            TipoIdentificacion::Cedula
        } else {
            TipoIdentificacion::Pasaporte
        };
        self.aplicar_identidad_duplicada(
            reg.cliente_id,
            tipo_id,
            reg.cliente_identificacion.clone(),
            reg.cliente_razon_social.clone(),
            direccion,
            correo,
        );
        self.establecimiento = reg.establecimiento.clone();
        self.punto_emision = reg.punto_emision.clone();
        self.lineas = Self::detalles_a_lineas_borrador(detalles);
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
        self.propina = "0.00".to_string();
        self.formas_pago = vec![FormaPagoBorrador::default()];
        self.info_adicional.clear();
        self.ret_lineas = vec![RetencionLineaBorrador::default()];
        self.error_validacion = None;
        self.ultimo_resultado = None;
    }

    fn construir_detalles(&self) -> Result<Vec<DetalleFactura>, String> {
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
            return Err("Agrega al menos un detalle al comprobante.".to_string());
        }
        Ok(detalles)
    }

    fn construir_info_adicional(&self) -> Vec<CampoAdicional> {
        self.info_adicional
            .iter()
            .filter(|c| !c.nombre.trim().is_empty() && !c.valor.trim().is_empty())
            .map(|c| CampoAdicional {
                nombre: c.nombre.trim().to_string(),
                valor: c.valor.trim().to_string(),
            })
            .collect()
    }

    pub fn construir_solicitud(&self) -> Result<SolicitudEmision, String> {
        validar_identificacion(self.tipo_id, &self.identificacion)
            .map_err(|e| format!("Identificación del comprador: {e}"))?;
        if self.razon_social.trim().is_empty() {
            return Err("Ingresa la razón social o nombre del comprador.".to_string());
        }
        if self.establecimiento.trim().len() != 3 || self.punto_emision.trim().len() != 3 {
            return Err(
                "Establecimiento y punto de emisión deben tener 3 dígitos (ej. 001).".to_string(),
            );
        }

        let detalles = self.construir_detalles()?;
        let propina = if self.propina.trim().is_empty() {
            Decimal::ZERO
        } else {
            Decimal::from_str(self.propina.trim())
                .map_err(|_| "La propina debe ser un número válido.".to_string())?
        };
        if propina < Decimal::ZERO {
            return Err("La propina no puede ser negativa.".to_string());
        }

        let mut formas_pago = Vec::with_capacity(self.formas_pago.len());
        for (idx, fp) in self.formas_pago.iter().enumerate() {
            let total = if fp.monto.trim().is_empty() {
                None
            } else {
                let m = Decimal::from_str(fp.monto.trim())
                    .map_err(|_| format!("Forma de pago #{}: monto inválido.", idx + 1))?;
                if m <= Decimal::ZERO {
                    return Err(format!(
                        "Forma de pago #{}: el monto debe ser mayor a 0.",
                        idx + 1
                    ));
                }
                Some(m)
            };
            let plazo = fp.plazo_dias.trim().parse::<u32>().unwrap_or(0);
            formas_pago.push(FormaPago {
                codigo: fp.forma_pago.codigo.to_string(),
                total,
                plazo,
                unidad_tiempo: fp.unidad_tiempo.clone(),
            });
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
            propina,
            formas_pago,
            detalles,
            info_adicional: self.construir_info_adicional(),
            algoritmo_firma: self.algoritmo_firma,
            enviar_por_correo: self.enviar_correo,
        })
    }

    pub fn construir_solicitud_comprobante(&self) -> Result<SolicitudComprobante, String> {
        match self.tipo_comprobante {
            TipoComprobante::Factura => {
                Ok(SolicitudComprobante::Factura(self.construir_solicitud()?))
            }
            TipoComprobante::NotaCredito => {
                validar_identificacion(self.tipo_id, &self.identificacion)
                    .map_err(|e| format!("Identificación del comprador: {e}"))?;
                if self.razon_social.trim().is_empty() {
                    return Err("Ingresa la razón social del comprador.".to_string());
                }
                if self.establecimiento.trim().len() != 3 || self.punto_emision.trim().len() != 3 {
                    return Err("Establecimiento y punto de emisión deben tener 3 dígitos.".to_string());
                }
                let fecha_doc = NaiveDate::parse_from_str(
                    self.nc_fecha_doc_sustento.trim(),
                    "%Y-%m-%d",
                )
                .map_err(|_| "Fecha de factura modificada inválida (usa YYYY-MM-DD).".to_string())?;
                let detalles = self.construir_detalles()?;
                Ok(SolicitudComprobante::NotaCredito(SolicitudNotaCredito {
                    establecimiento: self.establecimiento.trim().to_string(),
                    punto_emision: self.punto_emision.trim().to_string(),
                    fecha_emision: Local::now().date_naive(),
                    tipo_identificacion_comprador: self.tipo_id,
                    razon_social_comprador: self.razon_social.trim().to_string(),
                    identificacion_comprador: self.identificacion.trim().to_string(),
                    correo_comprador: opt_non_empty(&self.correo),
                    cod_doc_modificado: "01".to_string(),
                    num_doc_modificado: self.nc_num_doc_modificado.trim().to_string(),
                    fecha_emision_doc_sustento: fecha_doc,
                    motivo: self.nc_motivo.trim().to_string(),
                    detalles,
                    info_adicional: self.construir_info_adicional(),
                    algoritmo_firma: self.algoritmo_firma,
                    enviar_por_correo: self.enviar_correo,
                }))
            }
            TipoComprobante::Retencion => {
                validar_identificacion(self.tipo_id, &self.identificacion)
                    .map_err(|e| format!("Identificación del sujeto retenido: {e}"))?;
                if self.razon_social.trim().is_empty() {
                    return Err("Ingresa la razón social del sujeto retenido.".to_string());
                }
                if self.establecimiento.trim().len() != 3 || self.punto_emision.trim().len() != 3 {
                    return Err("Establecimiento y punto de emisión deben tener 3 dígitos.".to_string());
                }
                let mut impuestos = Vec::with_capacity(self.ret_lineas.len());
                for (idx, l) in self.ret_lineas.iter().enumerate() {
                    let base = Decimal::from_str(l.base_imponible.trim())
                        .map_err(|_| format!("Retención #{}: base imponible inválida.", idx + 1))?;
                    let pct = Decimal::from_str(l.porcentaje_retener.trim())
                        .map_err(|_| format!("Retención #{}: porcentaje inválido.", idx + 1))?;
                    let fecha_doc = NaiveDate::parse_from_str(l.fecha_doc_sustento.trim(), "%Y-%m-%d")
                        .map_err(|_| {
                            format!(
                                "Retención #{}: fecha doc. sustento inválida (YYYY-MM-DD).",
                                idx + 1
                            )
                        })?;
                    impuestos.push(ImpuestoRetencion {
                        codigo: l.codigo.trim().to_string(),
                        codigo_retencion: l.codigo_retencion.trim().to_string(),
                        base_imponible: base,
                        porcentaje_retener: pct,
                        cod_doc_sustento: "01".to_string(),
                        num_doc_sustento: l.num_doc_sustento.trim().to_string(),
                        fecha_emision_doc_sustento: fecha_doc,
                    });
                }
                if impuestos.is_empty() {
                    return Err("Agrega al menos un impuesto retenido.".to_string());
                }
                Ok(SolicitudComprobante::Retencion(SolicitudRetencion {
                    establecimiento: self.establecimiento.trim().to_string(),
                    punto_emision: self.punto_emision.trim().to_string(),
                    fecha_emision: Local::now().date_naive(),
                    tipo_identificacion_sujeto: self.tipo_id,
                    razon_social_sujeto: self.razon_social.trim().to_string(),
                    identificacion_sujeto: self.identificacion.trim().to_string(),
                    correo_sujeto: opt_non_empty(&self.correo),
                    periodo_fiscal: self.ret_periodo_fiscal.trim().to_string(),
                    impuestos,
                    info_adicional: self.construir_info_adicional(),
                    algoritmo_firma: self.algoritmo_firma,
                    enviar_por_correo: self.enviar_correo,
                }))
            }
        }
    }

    fn calcular_resumen_en_vivo(&self) -> (Decimal, Decimal, Decimal, Decimal) {
        if self.tipo_comprobante == TipoComprobante::Retencion {
            let mut base_tot = Decimal::ZERO;
            let mut ret_tot = Decimal::ZERO;
            for l in &self.ret_lineas {
                let base = Decimal::from_str(l.base_imponible.trim())
                    .unwrap_or(Decimal::ZERO)
                    .max(Decimal::ZERO);
                let pct = Decimal::from_str(l.porcentaje_retener.trim())
                    .unwrap_or(Decimal::ZERO)
                    .max(Decimal::ZERO);
                base_tot = redondear_2(base_tot + base);
                ret_tot = redondear_2(ret_tot + redondear_2(base * pct / Decimal::from(100)));
            }
            return (base_tot, Decimal::ZERO, Decimal::ZERO, ret_tot);
        }

        let propina = if self.tipo_comprobante == TipoComprobante::Factura {
            Decimal::from_str(self.propina.trim())
                .unwrap_or(Decimal::ZERO)
                .max(Decimal::ZERO)
        } else {
            Decimal::ZERO
        };
        let parsed: Vec<(Decimal, Decimal, Decimal, TarifaIva)> = self
            .lineas
            .iter()
            .map(|l| {
                let cant = Decimal::from_str(l.cantidad.trim()).unwrap_or(Decimal::ZERO);
                let precio = Decimal::from_str(l.precio_unitario.trim()).unwrap_or(Decimal::ZERO);
                let desc = Decimal::from_str(l.descuento.trim()).unwrap_or(Decimal::ZERO);
                (cant, precio, desc, l.tarifa_iva)
            })
            .collect();
        let tot = calcular_totales_preview(&parsed, propina);
        (
            tot.total_sin_impuestos,
            tot.total_descuento,
            tot.total_iva,
            tot.importe_total,
        )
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
        EmitirMessage::TipoComprobanteChanged(t) => state.tipo_comprobante = t.0,
        EmitirMessage::SeleccionarPuntoEmision(p) => {
            state.establecimiento = p.establecimiento;
            state.punto_emision = p.punto_emision;
        }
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
        EmitirMessage::FormaPagoChanged(fp) => {
            state.forma_pago = fp.clone();
            if let Some(first) = state.formas_pago.first_mut() {
                first.forma_pago = fp;
            }
        }
        EmitirMessage::PlazoDiasChanged(v) => {
            state.plazo_dias = v.clone();
            if let Some(first) = state.formas_pago.first_mut() {
                first.plazo_dias = v;
            }
        }
        EmitirMessage::PropinaChanged(v) => state.propina = v,
        EmitirMessage::AgregarFormaPago => state.formas_pago.push(FormaPagoBorrador::default()),
        EmitirMessage::EliminarFormaPago(idx) => {
            if state.formas_pago.len() > 1 && idx < state.formas_pago.len() {
                state.formas_pago.remove(idx);
            }
        }
        EmitirMessage::FormaPagoItemChanged(idx, fp) => {
            if let Some(item) = state.formas_pago.get_mut(idx) {
                item.forma_pago = fp.clone();
            }
            if idx == 0 {
                state.forma_pago = fp;
            }
        }
        EmitirMessage::FormaPagoMontoChanged(idx, v) => {
            if let Some(item) = state.formas_pago.get_mut(idx) {
                item.monto = v;
            }
        }
        EmitirMessage::FormaPagoPlazoChanged(idx, v) => {
            if let Some(item) = state.formas_pago.get_mut(idx) {
                item.plazo_dias = v.clone();
            }
            if idx == 0 {
                state.plazo_dias = v;
            }
        }
        EmitirMessage::AgregarInfoAdicional => state.info_adicional.push(CampoAdicionalBorrador {
            nombre: String::new(),
            valor: String::new(),
        }),
        EmitirMessage::EliminarInfoAdicional(idx) => {
            if idx < state.info_adicional.len() {
                state.info_adicional.remove(idx);
            }
        }
        EmitirMessage::InfoNombreChanged(idx, v) => {
            if let Some(c) = state.info_adicional.get_mut(idx) {
                c.nombre = v;
            }
        }
        EmitirMessage::InfoValorChanged(idx, v) => {
            if let Some(c) = state.info_adicional.get_mut(idx) {
                c.valor = v;
            }
        }
        EmitirMessage::NcNumDocChanged(v) => state.nc_num_doc_modificado = v,
        EmitirMessage::NcFechaDocChanged(v) => state.nc_fecha_doc_sustento = v,
        EmitirMessage::NcMotivoChanged(v) => state.nc_motivo = v,
        EmitirMessage::RetPeriodoChanged(v) => state.ret_periodo_fiscal = v,
        EmitirMessage::AgregarLineaRetencion => {
            state.ret_lineas.push(RetencionLineaBorrador::default());
        }
        EmitirMessage::EliminarLineaRetencion(idx) => {
            if state.ret_lineas.len() > 1 && idx < state.ret_lineas.len() {
                state.ret_lineas.remove(idx);
            }
        }
        EmitirMessage::RetCodigoChanged(idx, v) => {
            if let Some(l) = state.ret_lineas.get_mut(idx) {
                l.codigo = v;
            }
        }
        EmitirMessage::RetCodigoRetChanged(idx, v) => {
            if let Some(l) = state.ret_lineas.get_mut(idx) {
                l.codigo_retencion = v;
            }
        }
        EmitirMessage::RetBaseChanged(idx, v) => {
            if let Some(l) = state.ret_lineas.get_mut(idx) {
                l.base_imponible = v;
            }
        }
        EmitirMessage::RetPorcentajeChanged(idx, v) => {
            if let Some(l) = state.ret_lineas.get_mut(idx) {
                l.porcentaje_retener = v;
            }
        }
        EmitirMessage::RetNumDocChanged(idx, v) => {
            if let Some(l) = state.ret_lineas.get_mut(idx) {
                l.num_doc_sustento = v;
            }
        }
        EmitirMessage::RetFechaDocChanged(idx, v) => {
            if let Some(l) = state.ret_lineas.get_mut(idx) {
                l.fecha_doc_sustento = v;
            }
        }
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

    let mut cuerpo = column![
        selector_tipo_card,
        cliente_card,
        detalles_card,
        row![opciones_pago, totales_card].spacing(14),
    ]
    .spacing(14);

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Ambiente;
    use chrono::NaiveDate;

    fn cliente_demo() -> Cliente {
        Cliente {
            id: Some(10),
            tipo_identificacion: TipoIdentificacion::Cedula,
            identificacion: "1710034065".to_string(),
            razon_social: "JUAN PEREZ".to_string(),
            direccion: Some("Quito".to_string()),
            telefono: None,
            correo: Some("juan@correo.ec".to_string()),
        }
    }

    fn producto_demo() -> Producto {
        Producto {
            id: Some(20),
            codigo_principal: "SRV-1".to_string(),
            codigo_auxiliar: None,
            descripcion: "Consultoría".to_string(),
            precio_unitario: Decimal::from(50),
            tarifa_iva: TarifaIva::Quince,
            activo: true,
        }
    }

    #[test]
    fn cubre_estado_validaciones_duplicado_y_vista_emitir() {
        let cli = cliente_demo();
        let prod = producto_demo();
        let mut st = EmitirState::nuevo(std::slice::from_ref(&cli), std::slice::from_ref(&prod));
        st.recargar_combos(std::slice::from_ref(&cli), std::slice::from_ref(&prod));

        // Selección cliente y consumidor final
        update_emitir(
            &mut st,
            EmitirMessage::SeleccionarClienteCombo(OpcionClienteCombo(cli.clone())),
        );
        assert_eq!(st.cliente_id, Some(10));
        update_emitir(&mut st, EmitirMessage::UsarConsumidorFinal);
        assert_eq!(st.tipo_id, TipoIdentificacion::ConsumidorFinal);

        // Cambios de comprador y emisión
        update_emitir(
            &mut st,
            EmitirMessage::TipoIdChanged(OpcionTipoId(TipoIdentificacion::ConsumidorFinal)),
        );
        update_emitir(
            &mut st,
            EmitirMessage::TipoIdChanged(OpcionTipoId(TipoIdentificacion::Cedula)),
        );
        update_emitir(
            &mut st,
            EmitirMessage::IdentificacionChanged("1710034065".to_string()),
        );
        update_emitir(
            &mut st,
            EmitirMessage::RazonSocialChanged("MARIA".to_string()),
        );
        update_emitir(&mut st, EmitirMessage::DireccionChanged("Cuenca".to_string()));
        update_emitir(&mut st, EmitirMessage::CorreoChanged("m@e.ec".to_string()));
        update_emitir(&mut st, EmitirMessage::GuardarClienteToggled(false));
        update_emitir(&mut st, EmitirMessage::EstablecimientoChanged("002".to_string()));
        update_emitir(&mut st, EmitirMessage::PuntoEmisionChanged("003".to_string()));
        update_emitir(
            &mut st,
            EmitirMessage::FormaPagoChanged(OpcionFormaPago::TODAS[1].clone()),
        );
        update_emitir(&mut st, EmitirMessage::PlazoDiasChanged("15".to_string()));
        update_emitir(
            &mut st,
            EmitirMessage::AlgoritmoChanged(OpcionAlgoritmo(AlgoritmoFirma::Sha256)),
        );
        update_emitir(&mut st, EmitirMessage::EnviarCorreoToggled(false));

        // Productos y líneas (reemplazo de primera línea vacía + segunda línea + eliminar)
        update_emitir(
            &mut st,
            EmitirMessage::SeleccionarProductoCombo(OpcionProductoCombo(prod.clone())),
        );
        update_emitir(
            &mut st,
            EmitirMessage::SeleccionarProductoCombo(OpcionProductoCombo(prod)),
        );
        update_emitir(&mut st, EmitirMessage::AgregarLineaVacia);
        assert_eq!(st.lineas.len(), 3);
        update_emitir(&mut st, EmitirMessage::EliminarLinea(2));
        update_emitir(&mut st, EmitirMessage::LineaCodigoChanged(0, "".to_string()));
        update_emitir(
            &mut st,
            EmitirMessage::LineaDescripcionChanged(0, "Desc edit".to_string()),
        );
        update_emitir(&mut st, EmitirMessage::LineaCantidadChanged(0, "2".to_string()));
        update_emitir(&mut st, EmitirMessage::LineaPrecioChanged(0, "25.00".to_string()));
        update_emitir(&mut st, EmitirMessage::LineaDescuentoChanged(0, "".to_string()));
        update_emitir(
            &mut st,
            EmitirMessage::LineaTarifaChanged(0, OpcionTarifaIva(TarifaIva::Cero)),
        );

        let sol = st.construir_solicitud().unwrap();
        assert_eq!(sol.detalles[0].codigo_principal, "ITEM-01");
        assert_eq!(sol.plazo_dias, 15);

        // Errores de validación en construir_solicitud
        st.lineas[0].descripcion = "".to_string();
        assert!(st.construir_solicitud().is_err());
        st.lineas[0].descripcion = "OK".to_string();

        st.lineas[0].cantidad = "abc".to_string();
        assert!(st.construir_solicitud().is_err());
        st.lineas[0].cantidad = "0".to_string();
        assert!(st.construir_solicitud().is_err());
        st.lineas[0].cantidad = "1".to_string();

        st.lineas[0].precio_unitario = "abc".to_string();
        assert!(st.construir_solicitud().is_err());
        st.lineas[0].precio_unitario = "-1".to_string();
        assert!(st.construir_solicitud().is_err());
        st.lineas[0].precio_unitario = "10".to_string();

        st.lineas[0].descuento = "abc".to_string();
        assert!(st.construir_solicitud().is_err());
        st.lineas[0].descuento = "0".to_string();

        st.establecimiento = "01".to_string();
        assert!(st.construir_solicitud().is_err());
        st.establecimiento = "001".to_string();

        st.razon_social = "".to_string();
        assert!(st.construir_solicitud().is_err());
        st.razon_social = "MARIA".to_string();

        st.identificacion = "mal".to_string();
        assert!(st.construir_solicitud().is_err());
        st.identificacion = "1710034065".to_string();

        st.lineas.clear();
        assert!(st.construir_solicitud().is_err());

        // Duplicado con RUC, Cédula, Pasaporte, ConsumidorFinal y detalles vacíos
        for ident in ["9999999999999", "1790016919001", "1710034065", "AB123"] {
            let reg = FacturaRegistro {
                id: Some(1),
                tipo_comprobante: TipoComprobante::Factura,
                clave_acceso: "123".to_string(),
                ambiente: Ambiente::Pruebas,
                establecimiento: "001".to_string(),
                punto_emision: "001".to_string(),
                secuencial: "000000001".to_string(),
                fecha_emision: NaiveDate::from_ymd_opt(2026, 12, 12).unwrap(),
                cliente_id: None,
                cliente_identificacion: ident.to_string(),
                cliente_razon_social: "CLI".to_string(),
                total_sin_impuestos: Decimal::TEN,
                total_descuento: Decimal::ZERO,
                total_iva: Decimal::ZERO,
                importe_total: Decimal::TEN,
                estado: EstadoFactura::Autorizado,
                numero_autorizacion: None,
                fecha_autorizacion: None,
                mensajes_sri: vec![],
                xml_sin_firmar_path: None,
                xml_firmado_path: None,
                xml_autorizado_path: None,
                ride_pdf_path: None,
                correo_enviado: false,
                snapshot_json: None,
            };
            st.cargar_desde_duplicado(&reg, vec![], Some("Dir".to_string()), None);
        }

        // Mensajes no locales + limpiar
        for msg in [
            EmitirMessage::EmitirFactura,
            EmitirMessage::AbrirRideResultado("a.pdf".to_string()),
            EmitirMessage::CopiarClaveResultado("123".to_string()),
            EmitirMessage::LimpiarFormulario,
        ] {
            update_emitir(&mut st, msg);
        }

        // Vista en estados: normal, emitiendo + error, autorizado con PDF + correo, devuelta sin PDF
        let _ = view_emitir(&st);
        st.emitiendo = true;
        st.error_validacion = Some("Error test".to_string());
        st.ultimo_resultado = Some(ResultadoFlujoEmision {
            clave_acceso: "123".to_string(),
            numero_factura: "001-001-000000001".to_string(),
            estado: EstadoFactura::Autorizado,
            mensajes: vec!["Autorizado OK".to_string()],
            ride_pdf_path: Some("/tmp/f.pdf".to_string()),
            correo_enviado: true,
            nota_correo: None,
        });
        let _ = view_emitir(&st);

        st.ultimo_resultado = Some(ResultadoFlujoEmision {
            clave_acceso: "123".to_string(),
            numero_factura: "001-001-000000002".to_string(),
            estado: EstadoFactura::Devuelta,
            mensajes: vec!["Error SRI".to_string()],
            ride_pdf_path: Some("/tmp/f2.pdf".to_string()),
            correo_enviado: false,
            nota_correo: Some("Sin SMTP".to_string()),
        });
        let _ = view_emitir(&st);

        // Fase 3: propina, múltiples formas de pago, infoAdicional, Nota de Crédito y Retención
        update_emitir(&mut st, EmitirMessage::LimpiarFormulario);
        update_emitir(&mut st, EmitirMessage::UsarConsumidorFinal);
        update_emitir(&mut st, EmitirMessage::LineaDescripcionChanged(0, "Servicio".to_string()));
        update_emitir(&mut st, EmitirMessage::LineaPrecioChanged(0, "10.00".to_string()));
        update_emitir(&mut st, EmitirMessage::PropinaChanged("1.50".to_string()));
        update_emitir(&mut st, EmitirMessage::AgregarFormaPago);
        update_emitir(&mut st, EmitirMessage::FormaPagoMontoChanged(0, "5.00".to_string()));
        update_emitir(&mut st, EmitirMessage::FormaPagoMontoChanged(1, "8.00".to_string()));
        update_emitir(&mut st, EmitirMessage::AgregarInfoAdicional);
        update_emitir(&mut st, EmitirMessage::InfoNombreChanged(0, "Orden".to_string()));
        update_emitir(&mut st, EmitirMessage::InfoValorChanged(0, "OC-1".to_string()));
        assert!(matches!(
            st.construir_solicitud_comprobante().unwrap(),
            SolicitudComprobante::Factura(_)
        ));
        let _ = view_emitir(&st);

        update_emitir(
            &mut st,
            EmitirMessage::TipoComprobanteChanged(OpcionTipoComprobante(
                TipoComprobante::NotaCredito,
            )),
        );
        update_emitir(
            &mut st,
            EmitirMessage::NcNumDocChanged("001-001-000000001".to_string()),
        );
        update_emitir(&mut st, EmitirMessage::NcMotivoChanged("Devolución".to_string()));
        assert!(matches!(
            st.construir_solicitud_comprobante().unwrap(),
            SolicitudComprobante::NotaCredito(_)
        ));
        let _ = view_emitir(&st);

        update_emitir(
            &mut st,
            EmitirMessage::TipoComprobanteChanged(OpcionTipoComprobante(
                TipoComprobante::Retencion,
            )),
        );
        update_emitir(&mut st, EmitirMessage::RetPeriodoChanged("12/2026".to_string()));
        assert!(matches!(
            st.construir_solicitud_comprobante().unwrap(),
            SolicitudComprobante::Retencion(_)
        ));
        let _ = view_emitir(&st);

        // Fase 4: duplicación completa de Factura, NC y Retención via cargar_comprobante_duplicado
        let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let reg_dup = FacturaRegistro {
            id: Some(1),
            tipo_comprobante: TipoComprobante::Factura,
            clave_acceso: "123".to_string(),
            ambiente: crate::domain::Ambiente::Pruebas,
            establecimiento: "002".to_string(),
            punto_emision: "003".to_string(),
            secuencial: "000000010".to_string(),
            fecha_emision: fecha,
            cliente_id: Some(5),
            cliente_identificacion: "1710034065".to_string(),
            cliente_razon_social: "MARIA".to_string(),
            total_sin_impuestos: Decimal::TEN,
            total_descuento: Decimal::ZERO,
            total_iva: Decimal::ZERO,
            importe_total: Decimal::TEN,
            estado: EstadoFactura::Autorizado,
            numero_autorizacion: None,
            fecha_autorizacion: None,
            mensajes_sri: vec![],
            xml_sin_firmar_path: None,
            xml_firmado_path: None,
            xml_autorizado_path: None,
            ride_pdf_path: None,
            correo_enviado: false,
            snapshot_json: None,
        };
        let fac_comp = ComprobanteBorrador::Factura(crate::domain::FacturaBorrador {
            ambiente: crate::domain::Ambiente::Pruebas,
            razon_social_emisor: "EMISOR".to_string(),
            nombre_comercial_emisor: None,
            ruc_emisor: "1790016919001".to_string(),
            clave_acceso: "123".to_string(),
            establecimiento: "002".to_string(),
            punto_emision: "003".to_string(),
            secuencial: "000000010".to_string(),
            dir_matriz: "Quito".to_string(),
            dir_establecimiento: "Quito".to_string(),
            contribuyente_especial: None,
            obligado_contabilidad: false,
            contribuyente_rimpe: None,
            agente_retencion: None,
            fecha_emision: fecha,
            tipo_identificacion_comprador: TipoIdentificacion::Cedula,
            razon_social_comprador: "MARIA".to_string(),
            identificacion_comprador: "1710034065".to_string(),
            direccion_comprador: Some("Av. Amazonas".to_string()),
            correo_comprador: Some("maria@ejemplo.ec".to_string()),
            propina: Decimal::new(250, 2),
            formas_pago: vec![
                FormaPago {
                    codigo: "01".to_string(),
                    total: Some(Decimal::from(10)),
                    plazo: 0,
                    unidad_tiempo: "dias".to_string(),
                },
                FormaPago {
                    codigo: "19".to_string(),
                    total: Some(Decimal::from(5)),
                    plazo: 30,
                    unidad_tiempo: "dias".to_string(),
                },
            ],
            detalles: vec![DetalleFactura {
                codigo_principal: "S1".to_string(),
                codigo_auxiliar: None,
                descripcion: "Servicio".to_string(),
                cantidad: Decimal::ONE,
                precio_unitario: Decimal::from(10),
                descuento: Decimal::ZERO,
                tarifa_iva: TarifaIva::Quince,
            }],
            info_adicional: vec![CampoAdicional {
                nombre: "Proyecto".to_string(),
                valor: "PRJ-9".to_string(),
            }],
        });
        st.cargar_comprobante_duplicado(&reg_dup, fac_comp);
        assert_eq!(st.tipo_comprobante, TipoComprobante::Factura);
        assert_eq!(st.propina, "2.5");
        assert_eq!(st.formas_pago.len(), 2);
        assert_eq!(st.formas_pago[1].forma_pago.codigo, "19");
        assert_eq!(st.info_adicional.len(), 1);

        let nc_comp = ComprobanteBorrador::NotaCredito(crate::domain::NotaCreditoBorrador {
            ambiente: crate::domain::Ambiente::Pruebas,
            razon_social_emisor: "EMISOR".to_string(),
            nombre_comercial_emisor: None,
            ruc_emisor: "1790016919001".to_string(),
            clave_acceso: "123".to_string(),
            establecimiento: "002".to_string(),
            punto_emision: "003".to_string(),
            secuencial: "000000011".to_string(),
            dir_matriz: "Quito".to_string(),
            dir_establecimiento: "Quito".to_string(),
            contribuyente_especial: None,
            obligado_contabilidad: false,
            contribuyente_rimpe: None,
            agente_retencion: None,
            fecha_emision: fecha,
            tipo_identificacion_comprador: TipoIdentificacion::Cedula,
            razon_social_comprador: "MARIA".to_string(),
            identificacion_comprador: "1710034065".to_string(),
            correo_comprador: None,
            cod_doc_modificado: "01".to_string(),
            num_doc_modificado: "002-003-000000009".to_string(),
            fecha_emision_doc_sustento: fecha,
            motivo: "Error en precio".to_string(),
            detalles: vec![],
            info_adicional: vec![],
        });
        st.cargar_comprobante_duplicado(&reg_dup, nc_comp);
        assert_eq!(st.tipo_comprobante, TipoComprobante::NotaCredito);
        assert_eq!(st.nc_num_doc_modificado, "002-003-000000009");
        assert_eq!(st.nc_motivo, "Error en precio");

        let ret_comp = ComprobanteBorrador::Retencion(crate::domain::RetencionBorrador {
            ambiente: crate::domain::Ambiente::Pruebas,
            razon_social_emisor: "EMISOR".to_string(),
            nombre_comercial_emisor: None,
            ruc_emisor: "1790016919001".to_string(),
            clave_acceso: "123".to_string(),
            establecimiento: "002".to_string(),
            punto_emision: "003".to_string(),
            secuencial: "000000012".to_string(),
            dir_matriz: "Quito".to_string(),
            dir_establecimiento: "Quito".to_string(),
            contribuyente_especial: None,
            obligado_contabilidad: false,
            contribuyente_rimpe: None,
            agente_retencion: None,
            fecha_emision: fecha,
            tipo_identificacion_sujeto: TipoIdentificacion::Ruc,
            razon_social_sujeto: "PROVEEDOR".to_string(),
            identificacion_sujeto: "1790016919001".to_string(),
            correo_sujeto: None,
            periodo_fiscal: "11/2026".to_string(),
            impuestos: vec![ImpuestoRetencion {
                codigo: "1".to_string(),
                codigo_retencion: "312".to_string(),
                base_imponible: Decimal::from(200),
                porcentaje_retener: Decimal::new(175, 2),
                cod_doc_sustento: "01".to_string(),
                num_doc_sustento: "001001000000099".to_string(),
                fecha_emision_doc_sustento: fecha,
            }],
            info_adicional: vec![],
        });
        st.cargar_comprobante_duplicado(&reg_dup, ret_comp);
        assert_eq!(st.tipo_comprobante, TipoComprobante::Retencion);
        assert_eq!(st.ret_periodo_fiscal, "11/2026");
        assert_eq!(st.ret_lineas[0].codigo_retencion, "312");
    }
}
