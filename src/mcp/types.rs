//! Tipos de datos, DTOs y validadores de entrada para el servidor MCP (solo pre-carga).

use std::str::FromStr;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::domain::identificacion::validar_identificacion;
use crate::domain::{
    CampoAdicional, DetalleFactura, FormaPago, ImpuestoRetencion, TarifaIva, TipoComprobante,
    TipoIdentificacion,
};

/// Puerto TCP local por defecto para el servidor MCP embebido en la app de escritorio.
pub const MCP_DEFAULT_PORT: u16 = 8787;

/// Claves de persistencia en la tabla `preferencias` de SQLite.
pub const PREF_MCP_HABILITADO: &str = "mcp_habilitado";
pub const PREF_MCP_PUERTO: &str = "mcp_puerto";
pub const PREF_MCP_BORRADOR_PENDIENTE: &str = "mcp_borrador_pendiente";
pub const PREF_MCP_BORRADOR_ULTIMO: &str = "mcp_borrador_ultimo";

/// Eventos emitidos por el servidor MCP hacia la interfaz gráfica de escritorio.
#[derive(Debug, Clone)]
pub enum McpUiEvent {
    ServidorIniciado { puerto: u16 },
    ErrorServidor(String),
    BorradorPrecargado(Box<BorradorPrecargado>),
    LimpiarBorrador { nota: Option<String> },
    CatalogoActualizado { descripcion: String },
}

/// Borrador de comprobante pre-cargado por un agente IA (nunca firmado ni enviado).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BorradorPrecargado {
    pub origen: String,
    pub creado_en: String,
    pub nota_agente: Option<String>,
    pub comprobante: DatosBorradorPrecargado,
}

impl BorradorPrecargado {
    pub fn tipo(&self) -> TipoComprobante {
        match &self.comprobante {
            DatosBorradorPrecargado::Factura(_) => TipoComprobante::Factura,
            DatosBorradorPrecargado::NotaCredito(_) => TipoComprobante::NotaCredito,
            DatosBorradorPrecargado::Retencion(_) => TipoComprobante::Retencion,
        }
    }
}

/// Datos específicos del borrador pre-cargado por tipo de comprobante.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tipo_comprobante", content = "datos")]
pub enum DatosBorradorPrecargado {
    Factura(BorradorFacturaPrecargada),
    NotaCredito(BorradorNotaCreditoPrecargada),
    Retencion(BorradorRetencionPrecargada),
}

/// Datos pre-cargables de una Factura (`01`) en el formulario Emitir.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BorradorFacturaPrecargada {
    pub establecimiento: String,
    pub punto_emision: String,
    pub tipo_identificacion: TipoIdentificacion,
    pub identificacion: String,
    pub razon_social: String,
    pub direccion: Option<String>,
    pub correo: Option<String>,
    pub guardar_en_catalogo: bool,
    pub propina: Decimal,
    pub formas_pago: Vec<FormaPago>,
    pub detalles: Vec<DetalleFactura>,
    pub info_adicional: Vec<CampoAdicional>,
}

/// Datos pre-cargables de una Nota de Crédito (`04`) en el formulario Emitir.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BorradorNotaCreditoPrecargada {
    pub establecimiento: String,
    pub punto_emision: String,
    pub tipo_identificacion: TipoIdentificacion,
    pub identificacion: String,
    pub razon_social: String,
    pub correo: Option<String>,
    pub num_doc_modificado: String,
    pub fecha_emision_doc_sustento: NaiveDate,
    pub motivo: String,
    pub detalles: Vec<DetalleFactura>,
    pub info_adicional: Vec<CampoAdicional>,
}

/// Datos pre-cargables de un Comprobante de Retención (`07`) en el formulario Emitir.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BorradorRetencionPrecargada {
    pub establecimiento: String,
    pub punto_emision: String,
    pub tipo_identificacion: TipoIdentificacion,
    pub identificacion: String,
    pub razon_social: String,
    pub correo: Option<String>,
    pub periodo_fiscal: String,
    pub impuestos: Vec<ImpuestoRetencion>,
    pub info_adicional: Vec<CampoAdicional>,
}

#[derive(Debug, Deserialize)]
pub struct PersonaInput {
    pub tipo_identificacion: String,
    pub identificacion: String,
    pub razon_social: String,
    pub direccion: Option<String>,
    pub correo: Option<String>,
    pub guardar_en_catalogo: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct DetalleInput {
    pub codigo_principal: Option<String>,
    pub descripcion: String,
    pub cantidad: Value,
    pub precio_unitario: Value,
    pub descuento: Option<Value>,
    pub tarifa_iva: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct FormaPagoInput {
    pub codigo: String,
    pub monto: Option<Value>,
    pub plazo_dias: Option<u32>,
    pub unidad_tiempo: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CampoAdicionalInput {
    pub nombre: String,
    pub valor: String,
}

#[derive(Debug, Deserialize)]
pub struct PrecargarFacturaInput {
    pub establecimiento: Option<String>,
    pub punto_emision: Option<String>,
    pub comprador: PersonaInput,
    pub detalles: Vec<DetalleInput>,
    pub formas_pago: Option<Vec<FormaPagoInput>>,
    pub propina: Option<Value>,
    pub info_adicional: Option<Vec<CampoAdicionalInput>>,
    pub nota_agente: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PrecargarNotaCreditoInput {
    pub establecimiento: Option<String>,
    pub punto_emision: Option<String>,
    pub comprador: PersonaInput,
    pub num_doc_modificado: String,
    pub fecha_emision_doc_sustento: String,
    pub motivo: String,
    pub detalles: Vec<DetalleInput>,
    pub info_adicional: Option<Vec<CampoAdicionalInput>>,
    pub nota_agente: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ImpuestoRetencionInput {
    pub codigo: String,
    pub codigo_retencion: String,
    pub base_imponible: Value,
    pub porcentaje_retener: Value,
    pub cod_doc_sustento: Option<String>,
    pub num_doc_sustento: String,
    pub fecha_emision_doc_sustento: String,
}

#[derive(Debug, Deserialize)]
pub struct PrecargarRetencionInput {
    pub establecimiento: Option<String>,
    pub punto_emision: Option<String>,
    pub sujeto_retenido: PersonaInput,
    pub periodo_fiscal: String,
    pub impuestos: Vec<ImpuestoRetencionInput>,
    pub info_adicional: Option<Vec<CampoAdicionalInput>>,
    pub nota_agente: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PrecargarClienteInput {
    pub tipo_identificacion: String,
    pub identificacion: String,
    pub razon_social: String,
    pub direccion: Option<String>,
    pub telefono: Option<String>,
    pub correo: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PrecargarProductoInput {
    pub codigo_principal: String,
    pub codigo_auxiliar: Option<String>,
    pub descripcion: String,
    pub precio_unitario: Value,
    pub tarifa_iva: Option<String>,
}

/// Parsea el tipo de identificación aceptando códigos SRI (`04`..`08`) o nombres legibles.
pub fn parse_tipo_identificacion(raw: &str) -> Result<TipoIdentificacion, String> {
    let norm = raw.trim().to_ascii_lowercase();
    match norm.as_str() {
        "04" | "ruc" => Ok(TipoIdentificacion::Ruc),
        "05" | "cedula" | "cédula" => Ok(TipoIdentificacion::Cedula),
        "06" | "pasaporte" => Ok(TipoIdentificacion::Pasaporte),
        "07" | "consumidor_final" | "consumidor final" => Ok(TipoIdentificacion::ConsumidorFinal),
        "08" | "exterior" | "identificacion_exterior" | "identificación exterior" => {
            Ok(TipoIdentificacion::IdentificacionExterior)
        }
        _ => Err(format!(
            "tipo_identificacion inválido '{raw}'. Usa 'ruc' (04), 'cedula' (05), 'pasaporte' (06), 'consumidor_final' (07) o 'exterior' (08)."
        )),
    }
}

/// Parsea la tarifa de IVA aceptando porcentajes (`0`, `5`, `8`, `15`) o variantes textuales.
pub fn parse_tarifa_iva(raw: &str) -> Result<TarifaIva, String> {
    let norm = raw.trim().to_ascii_lowercase().replace('%', "");
    match norm.as_str() {
        "0" | "cero" => Ok(TarifaIva::Cero),
        "5" | "cinco" => Ok(TarifaIva::Cinco),
        "8" | "ocho" => Ok(TarifaIva::Ocho),
        "15" | "quince" => Ok(TarifaIva::Quince),
        "no_objeto" | "no objeto" | "noobjeto" => Ok(TarifaIva::NoObjeto),
        "exento" => Ok(TarifaIva::Exento),
        _ => Err(format!(
            "tarifa_iva inválida '{raw}'. Usa '15', '0', '5', '8', 'no_objeto' o 'exento'."
        )),
    }
}

/// Convierte un valor JSON (número o texto) en `Decimal` sin pérdida por punto flotante.
pub fn parse_decimal_value(v: &Value, campo: &str) -> Result<Decimal, String> {
    match v {
        Value::String(s) => Decimal::from_str(s.trim())
            .map_err(|_| format!("{campo}: valor decimal inválido '{s}'.")),
        Value::Number(n) => Decimal::from_str(&n.to_string())
            .map_err(|_| format!("{campo}: valor numérico inválido '{n}'.")),
        _ => Err(format!("{campo}: se esperaba número o cadena decimal.")),
    }
}

/// Valida que establecimiento o punto de emisión tenga exactamente 3 dígitos ASCII.
pub fn validar_codigo_3_digitos(raw: &str, campo: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.len() != 3 || !t.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("{campo} debe tener exactamente 3 dígitos (ej. '001')."));
    }
    Ok(t.to_string())
}

/// Normaliza un número de documento modificado de Nota de Crédito al formato `001-001-000000001`.
pub fn normalizar_num_doc_con_guiones(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    let digitos: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
    if t.len() == 17 {
        let partes: Vec<&str> = t.split('-').collect();
        if partes.len() == 3
            && partes[0].len() == 3
            && partes[1].len() == 3
            && partes[2].len() == 9
            && digitos.len() == 15
        {
            return Ok(t.to_string());
        }
    }
    if digitos.len() == 15 && t.len() == 15 {
        return Ok(format!(
            "{}-{}-{}",
            &digitos[0..3],
            &digitos[3..6],
            &digitos[6..15]
        ));
    }
    Err("num_doc_modificado debe tener formato '001-001-000000001' (o 15 dígitos).".to_string())
}

/// Normaliza un número de documento sustento de Retención a 15 dígitos (`001001000000001`).
pub fn normalizar_num_doc_15_digitos(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.len() == 15 && t.chars().all(|c| c.is_ascii_digit()) {
        return Ok(t.to_string());
    }
    if t.len() == 17 {
        let partes: Vec<&str> = t.split('-').collect();
        let digitos: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
        if partes.len() == 3
            && partes[0].len() == 3
            && partes[1].len() == 3
            && partes[2].len() == 9
            && digitos.len() == 15
        {
            return Ok(digitos);
        }
    }
    Err("num_doc_sustento debe tener 15 dígitos (ej. '001001000000001').".to_string())
}

/// Valida el periodo fiscal `MM/YYYY` para comprobantes de retención.
pub fn validar_periodo_fiscal(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    let partes: Vec<&str> = t.split('/').collect();
    if partes.len() != 2 || partes[0].len() != 2 || partes[1].len() != 4 {
        return Err("periodo_fiscal debe tener formato MM/YYYY (ej. '12/2026').".to_string());
    }
    let mes = partes[0]
        .parse::<u32>()
        .map_err(|_| "periodo_fiscal: mes inválido.".to_string())?;
    let anio = partes[1]
        .parse::<u32>()
        .map_err(|_| "periodo_fiscal: año inválido.".to_string())?;
    if !(1..=12).contains(&mes) || !(2000..=2100).contains(&anio) {
        return Err("periodo_fiscal fuera de rango (MM entre 01 y 12).".to_string());
    }
    Ok(t.to_string())
}

/// Resultado validado y normalizado de comprador o sujeto retenido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonaValidada {
    pub tipo_identificacion: TipoIdentificacion,
    pub identificacion: String,
    pub razon_social: String,
    pub direccion: Option<String>,
    pub correo: Option<String>,
}

/// Valida datos de comprador o sujeto retenido y los normaliza.
pub fn validar_persona(input: &PersonaInput, etiqueta: &str) -> Result<PersonaValidada, String> {
    let tipo_identificacion = parse_tipo_identificacion(&input.tipo_identificacion)?;
    let identificacion = input.identificacion.trim().to_string();
    validar_identificacion(tipo_identificacion, &identificacion)
        .map_err(|e| format!("{etiqueta}: identificación inválida ({e})."))?;
    let razon_social = input.razon_social.trim().to_string();
    if razon_social.is_empty() {
        return Err(format!("{etiqueta}: la razón social no puede estar vacía."));
    }
    Ok(PersonaValidada {
        tipo_identificacion,
        identificacion,
        razon_social,
        direccion: opt_non_empty(input.direccion.as_deref()),
        correo: opt_non_empty(input.correo.as_deref()),
    })
}

/// Valida y convierte las líneas de detalle recibidas desde MCP.
pub fn convertir_detalles(inputs: &[DetalleInput]) -> Result<Vec<DetalleFactura>, String> {
    if inputs.is_empty() {
        return Err("Debe incluir al menos una línea en 'detalles'.".to_string());
    }
    let mut out = Vec::with_capacity(inputs.len());
    for (idx, item) in inputs.iter().enumerate() {
        let n = idx + 1;
        let descripcion = item.descripcion.trim().to_string();
        if descripcion.is_empty() {
            return Err(format!("Línea #{n}: 'descripcion' no puede estar vacía."));
        }
        let cantidad = parse_decimal_value(&item.cantidad, &format!("Línea #{n} cantidad"))?;
        if cantidad <= Decimal::ZERO {
            return Err(format!("Línea #{n}: 'cantidad' debe ser mayor a 0."));
        }
        let precio =
            parse_decimal_value(&item.precio_unitario, &format!("Línea #{n} precio_unitario"))?;
        if precio < Decimal::ZERO {
            return Err(format!("Línea #{n}: 'precio_unitario' no puede ser negativo."));
        }
        let descuento = match &item.descuento {
            Some(v) => {
                let d = parse_decimal_value(v, &format!("Línea #{n} descuento"))?;
                if d < Decimal::ZERO {
                    return Err(format!("Línea #{n}: 'descuento' no puede ser negativo."));
                }
                d
            }
            None => Decimal::ZERO,
        };
        let tarifa_iva = match item.tarifa_iva.as_deref() {
            Some(t) => parse_tarifa_iva(t)?,
            None => TarifaIva::Quince,
        };
        let codigo_principal = item
            .codigo_principal
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("ITEM-{n:02}"));

        out.push(DetalleFactura {
            codigo_principal,
            codigo_auxiliar: None,
            descripcion,
            cantidad,
            precio_unitario: precio,
            descuento,
            tarifa_iva,
        });
    }
    Ok(out)
}

/// Convierte campos adicionales libres filtrando entradas vacías.
pub fn convertir_info_adicional(
    inputs: Option<&[CampoAdicionalInput]>,
) -> Vec<CampoAdicional> {
    inputs
        .unwrap_or(&[])
        .iter()
        .filter(|c| !c.nombre.trim().is_empty() && !c.valor.trim().is_empty())
        .map(|c| CampoAdicional {
            nombre: c.nombre.trim().to_string(),
            valor: c.valor.trim().to_string(),
        })
        .collect()
}

pub fn opt_non_empty(s: Option<&str>) -> Option<String> {
    s.map(str::trim)
        .filter(|t| !t.is_empty())
        .map(ToOwned::to_owned)
}
