//! Estado, validación y lógica de actualización para la emisión de comprobantes electrónicos.

mod view;
#[cfg(test)]
mod tests;

pub use view::view_emitir;

use std::fmt;
use std::str::FromStr;

use chrono::{Local, NaiveDate};
use iced::widget::combo_box;
use rust_decimal::Decimal;

use crate::app_service::{
    ResultadoFlujoEmision, SolicitudComprobante, SolicitudEmision, SolicitudNotaCredito,
    SolicitudRetencion,
};
use crate::domain::identificacion::validar_identificacion;
use crate::domain::{
    CampoAdicional, ComprobanteBorrador, DetalleFactura, FormaPago, ImpuestoRetencion, TarifaIva,
    TipoComprobante, TipoIdentificacion, calcular_totales_preview, redondear_2,
};
use crate::mcp::{BorradorPrecargado, DatosBorradorPrecargado};
use crate::sri::firma::AlgoritmoFirma;
use crate::storage::models::{Cliente, FacturaRegistro, Producto, PuntoEmision};
use crate::ui::theme::{
    OpcionAlgoritmo, OpcionClienteCombo, OpcionFormaPago, OpcionProductoCombo, OpcionTarifaIva,
    OpcionTipoId,
};
#[cfg(test)]
use crate::storage::models::EstadoFactura;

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
    DescartarAvisoMcp,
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
    pub mcp_aviso: Option<String>,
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
            mcp_aviso: None,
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

    fn formas_pago_a_borrador(formas_pago: Vec<FormaPago>) -> Vec<FormaPagoBorrador> {
        let mut formas: Vec<FormaPagoBorrador> = formas_pago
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
        formas
    }

    fn retenciones_a_borrador(impuestos: Vec<ImpuestoRetencion>) -> Vec<RetencionLineaBorrador> {
        let mut lineas_ret: Vec<RetencionLineaBorrador> = impuestos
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
        lineas_ret
    }

    /// Pre-carga en el formulario un borrador enviado por un agente IA vía MCP (sin emitir ni firmar).
    pub fn cargar_borrador_precargado(&mut self, borrador: &BorradorPrecargado) {
        self.ultimo_resultado = None;
        self.error_validacion = None;
        let nota = borrador
            .nota_agente
            .as_deref()
            .map(|n| format!(" Nota del agente: {n}"))
            .unwrap_or_default();
        self.mcp_aviso = Some(format!(
            "Borrador pre-cargado por agente IA vía MCP (sin firma ni envío). Revisa los datos antes de emitir.{nota}"
        ));

        match borrador.comprobante.clone() {
            DatosBorradorPrecargado::Factura(f) => {
                self.tipo_comprobante = TipoComprobante::Factura;
                self.establecimiento = f.establecimiento;
                self.punto_emision = f.punto_emision;
                self.aplicar_identidad_duplicada(
                    None,
                    f.tipo_identificacion,
                    f.identificacion,
                    f.razon_social,
                    f.direccion,
                    f.correo,
                );
                self.guardar_cliente = f.guardar_en_catalogo;
                self.propina = f.propina.normalize().to_string();
                let formas = Self::formas_pago_a_borrador(f.formas_pago);
                self.forma_pago = formas[0].forma_pago.clone();
                self.plazo_dias = formas[0].plazo_dias.clone();
                self.formas_pago = formas;
                self.info_adicional = Self::campos_adicionales_a_borrador(f.info_adicional);
                self.lineas = Self::detalles_a_lineas_borrador(f.detalles);
            }
            DatosBorradorPrecargado::NotaCredito(nc) => {
                self.tipo_comprobante = TipoComprobante::NotaCredito;
                self.establecimiento = nc.establecimiento;
                self.punto_emision = nc.punto_emision;
                self.aplicar_identidad_duplicada(
                    None,
                    nc.tipo_identificacion,
                    nc.identificacion,
                    nc.razon_social,
                    None,
                    nc.correo,
                );
                self.nc_num_doc_modificado = nc.num_doc_modificado;
                self.nc_fecha_doc_sustento = nc.fecha_emision_doc_sustento.format("%Y-%m-%d").to_string();
                self.nc_motivo = nc.motivo;
                self.info_adicional = Self::campos_adicionales_a_borrador(nc.info_adicional);
                self.lineas = Self::detalles_a_lineas_borrador(nc.detalles);
            }
            DatosBorradorPrecargado::Retencion(r) => {
                self.tipo_comprobante = TipoComprobante::Retencion;
                self.establecimiento = r.establecimiento;
                self.punto_emision = r.punto_emision;
                self.aplicar_identidad_duplicada(
                    None,
                    r.tipo_identificacion,
                    r.identificacion,
                    r.razon_social,
                    None,
                    r.correo,
                );
                self.ret_periodo_fiscal = r.periodo_fiscal;
                self.ret_lineas = Self::retenciones_a_borrador(r.impuestos);
                self.info_adicional = Self::campos_adicionales_a_borrador(r.info_adicional);
            }
        }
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
                let formas = Self::formas_pago_a_borrador(b.formas_pago);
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
                self.ret_lineas = Self::retenciones_a_borrador(r.impuestos);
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
        self.mcp_aviso = None;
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
        EmitirMessage::DescartarAvisoMcp => state.mcp_aviso = None,
        EmitirMessage::EmitirFactura
        | EmitirMessage::AbrirRideResultado(_)
        | EmitirMessage::CopiarClaveResultado(_) => {}
    }
}
