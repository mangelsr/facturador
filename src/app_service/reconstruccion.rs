//! Reconstrucción de comprobantes desde `snapshot_json` o XML para RIDE, SMTP y duplicación.

use std::fs;

use chrono::NaiveDate;
use oxixml_dom::{Document, NodeId, build};
use rust_decimal::Decimal;

use crate::domain::{
    CampoAdicional, ComprobanteBorrador, DetalleFactura, FacturaBorrador, FormaPago,
    ImpuestoRetencion, NotaCreditoBorrador, RetencionBorrador, TarifaIva, TipoComprobante,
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
    match reg.tipo_comprobante {
        TipoComprobante::Factura => {
            reconstruir_borrador_desde_xml(xml, emisor, reg).map(ComprobanteBorrador::Factura)
        }
        TipoComprobante::NotaCredito => {
            reconstruir_nota_credito_desde_xml(xml, emisor, reg).map(ComprobanteBorrador::NotaCredito)
        }
        TipoComprobante::Retencion => {
            reconstruir_retencion_desde_xml(xml, emisor, reg).map(ComprobanteBorrador::Retencion)
        }
    }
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

fn parse_xml_root(xml: &str) -> Result<(Document, NodeId), AppError> {
    let doc = build::parse_str(xml).map_err(|e| AppError::Otro(e.to_string()))?;
    let root = doc
        .document_element()
        .ok_or_else(|| AppError::Otro("XML sin elemento raíz".to_string()))?;
    Ok((doc, root))
}

fn xml_text_of(doc: &Document, scope: NodeId, tag: &str) -> Option<String> {
    doc.get_elements_by_tag_name(scope, tag)
        .next()
        .and_then(|n| doc.text_content(n))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn extraer_info_adicional(doc: &Document, root: NodeId) -> (Option<String>, Vec<CampoAdicional>) {
    let mut correo = None;
    let mut info_adicional = Vec::new();
    for campo in doc.get_elements_by_tag_name(root, "campoAdicional") {
        let nombre = doc.get_attribute(campo, "nombre").unwrap_or_default().to_string();
        let valor = doc.text_content(campo).unwrap_or_default().trim().to_string();
        if nombre.eq_ignore_ascii_case("email") || nombre.eq_ignore_ascii_case("correo") {
            correo = Some(valor);
        } else if !nombre.is_empty() && !valor.is_empty() {
            info_adicional.push(CampoAdicional { nombre, valor });
        }
    }
    (correo, info_adicional)
}

fn extraer_detalles(doc: &Document, root: NodeId) -> Vec<DetalleFactura> {
    let mut detalles = Vec::new();
    for det in doc.get_elements_by_tag_name(root, "detalle") {
        let codigo_principal = xml_text_of(doc, det, "codigoPrincipal")
            .or_else(|| xml_text_of(doc, det, "codigoInterno"))
            .unwrap_or_default();
        let codigo_auxiliar = xml_text_of(doc, det, "codigoAuxiliar")
            .or_else(|| xml_text_of(doc, det, "codigoAdicional"));
        let descripcion = xml_text_of(doc, det, "descripcion").unwrap_or_default();
        let cantidad = xml_text_of(doc, det, "cantidad")
            .and_then(|s| s.parse::<Decimal>().ok())
            .unwrap_or(Decimal::ONE);
        let precio_unitario = xml_text_of(doc, det, "precioUnitario")
            .and_then(|s| s.parse::<Decimal>().ok())
            .unwrap_or(Decimal::ZERO);
        let descuento = xml_text_of(doc, det, "descuento")
            .and_then(|s| s.parse::<Decimal>().ok())
            .unwrap_or(Decimal::ZERO);
        let cod_pct = xml_text_of(doc, det, "codigoPorcentaje").unwrap_or_else(|| "4".to_string());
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
    detalles
}

fn parse_fecha_sri(texto: Option<String>, fallback: NaiveDate) -> NaiveDate {
    texto
        .and_then(|s| NaiveDate::parse_from_str(s.trim(), "%d/%m/%Y").ok())
        .unwrap_or(fallback)
}

pub(super) fn reconstruir_borrador_desde_xml(
    xml: &str,
    emisor: &ConfigEmisor,
    reg: &FacturaRegistro,
) -> Result<FacturaBorrador, AppError> {
    let (doc, root) = parse_xml_root(xml)?;
    let tipo_id_cod =
        xml_text_of(&doc, root, "tipoIdentificacionComprador").unwrap_or_else(|| "05".to_string());
    let direccion_comprador = xml_text_of(&doc, root, "direccionComprador");
    let propina = xml_text_of(&doc, root, "propina")
        .and_then(|s| s.parse::<Decimal>().ok())
        .unwrap_or(Decimal::ZERO);
    let (correo_comprador, info_adicional) = extraer_info_adicional(&doc, root);

    let mut formas_pago = Vec::new();
    for pago in doc.get_elements_by_tag_name(root, "pago") {
        let codigo = xml_text_of(&doc, pago, "formaPago").unwrap_or_else(|| "01".to_string());
        let total = xml_text_of(&doc, pago, "total").and_then(|s| s.parse::<Decimal>().ok());
        let plazo = xml_text_of(&doc, pago, "plazo")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        let unidad_tiempo =
            xml_text_of(&doc, pago, "unidadTiempo").unwrap_or_else(|| "dias".to_string());
        formas_pago.push(FormaPago {
            codigo,
            total,
            plazo,
            unidad_tiempo,
        });
    }

    let detalles = extraer_detalles(&doc, root);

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
        propina,
        formas_pago,
        detalles,
        info_adicional,
    })
}

fn reconstruir_nota_credito_desde_xml(
    xml: &str,
    emisor: &ConfigEmisor,
    reg: &FacturaRegistro,
) -> Result<NotaCreditoBorrador, AppError> {
    let (doc, root) = parse_xml_root(xml)?;
    let tipo_id_cod =
        xml_text_of(&doc, root, "tipoIdentificacionComprador").unwrap_or_else(|| "05".to_string());
    let cod_doc_modificado =
        xml_text_of(&doc, root, "codDocModificado").unwrap_or_else(|| "01".to_string());
    let num_doc_modificado =
        xml_text_of(&doc, root, "numDocModificado").unwrap_or_else(|| "001-001-000000001".to_string());
    let fecha_emision_doc_sustento =
        parse_fecha_sri(xml_text_of(&doc, root, "fechaEmisionDocSustento"), reg.fecha_emision);
    let motivo = xml_text_of(&doc, root, "motivo").unwrap_or_else(|| "Modificación".to_string());
    let (correo_comprador, info_adicional) = extraer_info_adicional(&doc, root);
    let detalles = extraer_detalles(&doc, root);

    Ok(NotaCreditoBorrador {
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
        correo_comprador,
        cod_doc_modificado,
        num_doc_modificado,
        fecha_emision_doc_sustento,
        motivo,
        detalles,
        info_adicional,
    })
}

fn parsear_retencion_nodo(
    doc: &Document,
    nodo: NodeId,
    cod_doc_sustento: String,
    num_doc_sustento: String,
    fecha_emision_doc_sustento: NaiveDate,
) -> ImpuestoRetencion {
    ImpuestoRetencion {
        codigo: xml_text_of(doc, nodo, "codigo").unwrap_or_else(|| "1".to_string()),
        codigo_retencion: xml_text_of(doc, nodo, "codigoRetencion").unwrap_or_default(),
        base_imponible: xml_text_of(doc, nodo, "baseImponible")
            .and_then(|s| s.parse::<Decimal>().ok())
            .unwrap_or(Decimal::ZERO),
        porcentaje_retener: xml_text_of(doc, nodo, "porcentajeRetener")
            .and_then(|s| s.parse::<Decimal>().ok())
            .unwrap_or(Decimal::ZERO),
        cod_doc_sustento,
        num_doc_sustento,
        fecha_emision_doc_sustento,
    }
}

fn reconstruir_retencion_desde_xml(
    xml: &str,
    emisor: &ConfigEmisor,
    reg: &FacturaRegistro,
) -> Result<RetencionBorrador, AppError> {
    let (doc, root) = parse_xml_root(xml)?;
    let tipo_id_cod = xml_text_of(&doc, root, "tipoIdentificacionSujetoRetenido")
        .unwrap_or_else(|| "04".to_string());
    let periodo_fiscal = xml_text_of(&doc, root, "periodoFiscal")
        .unwrap_or_else(|| reg.fecha_emision.format("%m/%Y").to_string());
    let (correo_sujeto, info_adicional) = extraer_info_adicional(&doc, root);

    let mut impuestos = Vec::new();
    for doc_sus in doc.get_elements_by_tag_name(root, "docSustento") {
        let cod_doc = xml_text_of(&doc, doc_sus, "codDocSustento").unwrap_or_else(|| "01".to_string());
        let num_doc = xml_text_of(&doc, doc_sus, "numDocSustento")
            .unwrap_or_else(|| "001001000000001".to_string());
        let fecha_doc = parse_fecha_sri(
            xml_text_of(&doc, doc_sus, "fechaEmisionDocSustento"),
            reg.fecha_emision,
        );
        for ret in doc.get_elements_by_tag_name(doc_sus, "retencion") {
            impuestos.push(parsear_retencion_nodo(
                &doc,
                ret,
                cod_doc.clone(),
                num_doc.clone(),
                fecha_doc,
            ));
        }
    }
    if impuestos.is_empty() {
        for imp in doc.get_elements_by_tag_name(root, "impuesto") {
            let cod_doc =
                xml_text_of(&doc, imp, "codDocSustento").unwrap_or_else(|| "01".to_string());
            let num_doc = xml_text_of(&doc, imp, "numDocSustento")
                .unwrap_or_else(|| "001001000000001".to_string());
            let fecha_doc = parse_fecha_sri(
                xml_text_of(&doc, imp, "fechaEmisionDocSustento"),
                reg.fecha_emision,
            );
            impuestos.push(parsear_retencion_nodo(&doc, imp, cod_doc, num_doc, fecha_doc));
        }
    }

    Ok(RetencionBorrador {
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
        tipo_identificacion_sujeto: tipo_id_from_codigo(&tipo_id_cod),
        razon_social_sujeto: reg.cliente_razon_social.clone(),
        identificacion_sujeto: reg.cliente_identificacion.clone(),
        correo_sujeto,
        periodo_fiscal,
        impuestos,
        info_adicional,
    })
}
