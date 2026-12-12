//! Reconstrucción de comprobantes desde `snapshot_json` o XML para RIDE, SMTP y duplicación.

use std::fs;

use oxixml_dom::build;
use rust_decimal::Decimal;

use crate::domain::{
    CampoAdicional, ComprobanteBorrador, DetalleFactura, FacturaBorrador, FormaPago, TarifaIva,
    TipoIdentificacion,
};
use crate::storage::SqliteStorage;
use crate::storage::models::{ConfigEmisor, FacturaRegistro};

use super::AppError;

/// Tupla heredada de datos para duplicar una factura como borrador.
pub type DatosDuplicacion = (
    FacturaRegistro,
    Vec<DetalleFactura>,
    Option<String>,
    Option<String>,
);

/// Comprobante completo listo para duplicarse en la vista de emisión.
#[derive(Debug, Clone)]
pub struct ComprobanteDuplicado {
    pub registro: FacturaRegistro,
    pub comprobante: ComprobanteBorrador,
}

/// Lee el snapshot JSON o XML guardado del comprobante y lo reconstruye íntegramente para duplicar.
pub fn cargar_comprobante_para_duplicar(
    db: &SqliteStorage,
    clave_acceso: &str,
) -> Result<ComprobanteDuplicado, AppError> {
    let reg = db
        .obtener_factura_por_clave(clave_acceso)?
        .ok_or_else(|| AppError::Validacion("Factura no encontrada.".to_string()))?;
    let emisor = db
        .obtener_emisor()?
        .ok_or_else(|| AppError::Configuracion("Falta configuración del emisor.".to_string()))?;
    let xml = leer_xml_registro(&reg)?;
    let comprobante = reconstruir_comprobante_desde_registro(&reg, &xml, &emisor)?;
    Ok(ComprobanteDuplicado {
        registro: reg,
        comprobante,
    })
}

/// Lee el XML guardado (priorizando autorizado -> firmado -> sin firmar) y extrae detalles para duplicar.
pub fn cargar_detalles_para_duplicar(
    db: &SqliteStorage,
    clave_acceso: &str,
) -> Result<DatosDuplicacion, AppError> {
    let dup = cargar_comprobante_para_duplicar(db, clave_acceso)?;
    let (detalles, dir, correo) = match dup.comprobante {
        ComprobanteBorrador::Factura(b) => (b.detalles, b.direccion_comprador, b.correo_comprador),
        ComprobanteBorrador::NotaCredito(nc) => (nc.detalles, None, nc.correo_comprador),
        ComprobanteBorrador::Retencion(r) => (vec![], None, r.correo_sujeto),
    };
    Ok((dup.registro, detalles, dir, correo))
}


pub(super) fn reconstruir_comprobante_desde_registro(
    reg: &FacturaRegistro,
    xml: &str,
    emisor: &ConfigEmisor,
) -> Result<ComprobanteBorrador, AppError> {
    if let Some(json) = reg.snapshot_json.as_deref()
        && let Ok(comp) = serde_json::from_str::<ComprobanteBorrador>(json)
    {
        return Ok(comp);
    }
    reconstruir_borrador_desde_xml(xml, emisor, reg).map(ComprobanteBorrador::Factura)
}


pub(super) fn leer_xml_registro(reg: &FacturaRegistro) -> Result<String, AppError> {
    let candidatos = [
        reg.xml_autorizado_path.as_deref(),
        reg.xml_firmado_path.as_deref(),
        reg.xml_sin_firmar_path.as_deref(),
    ];
    for p in candidatos.into_iter().flatten() {
        if let Ok(txt) = fs::read_to_string(p) {
            return Ok(txt);
        }
    }
    Err(AppError::Io(
        "No se encontró el archivo XML de la factura en disco.".to_string(),
    ))
}

pub(super) fn tarifa_from_codigo_porcentaje(cod: &str) -> TarifaIva {
    match cod {
        "0" => TarifaIva::Cero,
        "4" => TarifaIva::Quince,
        "5" => TarifaIva::Cinco,
        "6" => TarifaIva::NoObjeto,
        "7" => TarifaIva::Exento,
        "8" => TarifaIva::Ocho,
        _ => TarifaIva::Quince,
    }
}

pub(super) fn tipo_id_from_codigo(cod: &str) -> TipoIdentificacion {
    match cod {
        "04" => TipoIdentificacion::Ruc,
        "05" => TipoIdentificacion::Cedula,
        "06" => TipoIdentificacion::Pasaporte,
        "07" => TipoIdentificacion::ConsumidorFinal,
        "08" => TipoIdentificacion::IdentificacionExterior,
        _ => TipoIdentificacion::Cedula,
    }
}

pub(super) fn reconstruir_borrador_desde_xml(
    xml: &str,
    emisor: &ConfigEmisor,
    reg: &FacturaRegistro,
) -> Result<FacturaBorrador, AppError> {
    let doc = build::parse_str(xml).map_err(|e| AppError::Otro(e.to_string()))?;
    let root = doc
        .document_element()
        .ok_or_else(|| AppError::Otro("XML sin elemento raíz".to_string()))?;

    let text_of = |scope, tag| -> Option<String> {
        doc.get_elements_by_tag_name(scope, tag)
            .next()
            .and_then(|n| doc.text_content(n))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };

    let tipo_id_cod = text_of(root, "tipoIdentificacionComprador").unwrap_or_else(|| "05".to_string());
    let direccion_comprador = text_of(root, "direccionComprador");

    let mut correo_comprador = None;
    let mut info_adicional = Vec::new();
    for campo in doc.get_elements_by_tag_name(root, "campoAdicional") {
        let nombre = doc.get_attribute(campo, "nombre").unwrap_or_default().to_string();
        let valor = doc.text_content(campo).unwrap_or_default().trim().to_string();
        if nombre.eq_ignore_ascii_case("email") || nombre.eq_ignore_ascii_case("correo") {
            correo_comprador = Some(valor);
        } else if !nombre.is_empty() && !valor.is_empty() {
            info_adicional.push(CampoAdicional { nombre, valor });
        }
    }

    let mut formas_pago = Vec::new();
    for pago in doc.get_elements_by_tag_name(root, "pago") {
        let codigo = text_of(pago, "formaPago").unwrap_or_else(|| "01".to_string());
        let plazo = text_of(pago, "plazo")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        let unidad_tiempo = text_of(pago, "unidadTiempo").unwrap_or_else(|| "dias".to_string());
        formas_pago.push(FormaPago {
            codigo,
            total: None,
            plazo,
            unidad_tiempo,
        });
    }

    let mut detalles = Vec::new();
    for det in doc.get_elements_by_tag_name(root, "detalle") {
        let codigo_principal = text_of(det, "codigoPrincipal").unwrap_or_default();
        let codigo_auxiliar = text_of(det, "codigoAuxiliar");
        let descripcion = text_of(det, "descripcion").unwrap_or_default();
        let cantidad = text_of(det, "cantidad")
            .and_then(|s| s.parse::<Decimal>().ok())
            .unwrap_or(Decimal::ONE);
        let precio_unitario = text_of(det, "precioUnitario")
            .and_then(|s| s.parse::<Decimal>().ok())
            .unwrap_or(Decimal::ZERO);
        let descuento = text_of(det, "descuento")
            .and_then(|s| s.parse::<Decimal>().ok())
            .unwrap_or(Decimal::ZERO);
        let cod_pct = text_of(det, "codigoPorcentaje").unwrap_or_else(|| "4".to_string());
        detalles.push(DetalleFactura {
            codigo_principal,
            codigo_auxiliar,
            descripcion,
            cantidad,
            precio_unitario,
            descuento,
            tarifa_iva: tarifa_from_codigo_porcentaje(&cod_pct),
        });
    }

    Ok(FacturaBorrador {
        ambiente: reg.ambiente,
        razon_social_emisor: emisor.razon_social.clone(),
        nombre_comercial_emisor: emisor.nombre_comercial.clone(),
        ruc_emisor: emisor.ruc.clone(),
        clave_acceso: reg.clave_acceso.clone(),
        establecimiento: reg.establecimiento.clone(),
        punto_emision: reg.punto_emision.clone(),
        secuencial: reg.secuencial.clone(),
        dir_matriz: emisor.dir_matriz.clone(),
        dir_establecimiento: emisor.dir_establecimiento.clone(),
        contribuyente_especial: emisor.contribuyente_especial.clone(),
        obligado_contabilidad: emisor.obligado_contabilidad,
        contribuyente_rimpe: emisor.contribuyente_rimpe.clone(),
        agente_retencion: emisor.agente_retencion.clone(),
        fecha_emision: reg.fecha_emision,
        tipo_identificacion_comprador: tipo_id_from_codigo(&tipo_id_cod),
        razon_social_comprador: reg.cliente_razon_social.clone(),
        identificacion_comprador: reg.cliente_identificacion.clone(),
        direccion_comprador,
        correo_comprador,
        propina: Decimal::ZERO,
        formas_pago,
        detalles,
        info_adicional,
    })
}
