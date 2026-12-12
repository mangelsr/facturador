//! Generación del XML de Factura electrónica v2.1.0 según Ficha Técnica del SRI.

use std::collections::BTreeMap;
use std::io::Cursor;

use quick_xml::Writer;
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use rust_decimal::Decimal;

use crate::domain::identificacion::{validar_identificacion, validar_ruc};
use crate::domain::{
    Ambiente, CampoAdicional, ComprobanteBorrador, DetalleFactura, FacturaBorrador, FormaPago,
    ImpuestoRetencion, NotaCreditoBorrador, RetencionBorrador, TarifaIva, TotalImpuesto,
    TotalesFactura, calcular_totales, calcular_totales_detalles, calcular_totales_retencion,
    formatear_cantidad_o_precio, redondear_2,
};
use crate::sri::clave_acceso::validar_clave_acceso;
use crate::sri::error::SriError;

struct InfoTributariaInput<'a> {
    ambiente: Ambiente,
    razon_social: &'a str,
    nombre_comercial: Option<&'a str>,
    ruc: &'a str,
    clave_acceso: &'a str,
    cod_doc: &'a str,
    establecimiento: &'a str,
    punto_emision: &'a str,
    secuencial: &'a str,
    dir_matriz: &'a str,
    agente_retencion: Option<&'a str>,
    contribuyente_rimpe: Option<&'a str>,
}

fn write_info_tributaria<W: std::io::Write>(
    writer: &mut Writer<W>,
    info: &InfoTributariaInput<'_>,
) -> Result<(), SriError> {
    writer
        .write_event(Event::Start(BytesStart::new("infoTributaria")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    write_text_tag(writer, "ambiente", info.ambiente.codigo())?;
    write_text_tag(writer, "tipoEmision", "1")?;
    write_text_tag(writer, "razonSocial", info.razon_social.trim())?;
    if let Some(nc) = info.nombre_comercial.map(str::trim).filter(|s| !s.is_empty()) {
        write_text_tag(writer, "nombreComercial", nc)?;
    }
    write_text_tag(writer, "ruc", info.ruc.trim())?;
    write_text_tag(writer, "claveAcceso", info.clave_acceso)?;
    write_text_tag(writer, "codDoc", info.cod_doc)?;
    write_text_tag(writer, "estab", info.establecimiento)?;
    write_text_tag(writer, "ptoEmi", info.punto_emision)?;
    write_text_tag(writer, "secuencial", info.secuencial)?;
    write_text_tag(writer, "dirMatriz", info.dir_matriz.trim())?;
    if let Some(agente) = info.agente_retencion.map(str::trim).filter(|s| !s.is_empty()) {
        write_text_tag(writer, "agenteRetencion", agente)?;
    }
    if let Some(rimpe) = info.contribuyente_rimpe.map(str::trim).filter(|s| !s.is_empty()) {
        write_text_tag(writer, "contribuyenteRimpe", rimpe)?;
    }
    writer
        .write_event(Event::End(BytesEnd::new("infoTributaria")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    Ok(())
}

fn write_total_con_impuestos<W: std::io::Write>(
    writer: &mut Writer<W>,
    impuestos: &[TotalImpuesto],
) -> Result<(), SriError> {
    writer
        .write_event(Event::Start(BytesStart::new("totalConImpuestos")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    for imp in impuestos {
        writer
            .write_event(Event::Start(BytesStart::new("totalImpuesto")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        write_text_tag(writer, "codigo", TarifaIva::CODIGO_IMPUESTO)?;
        write_text_tag(writer, "codigoPorcentaje", imp.codigo_porcentaje)?;
        write_text_tag(writer, "baseImponible", &fmt2(imp.base_imponible))?;
        write_text_tag(writer, "valor", &fmt2(imp.valor))?;
        writer
            .write_event(Event::End(BytesEnd::new("totalImpuesto")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    }
    writer
        .write_event(Event::End(BytesEnd::new("totalConImpuestos")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    Ok(())
}

fn write_detalles<W: std::io::Write>(
    writer: &mut Writer<W>,
    detalles: &[DetalleFactura],
    totales: &TotalesFactura,
    es_nota_credito: bool,
) -> Result<(), SriError> {
    writer
        .write_event(Event::Start(BytesStart::new("detalles")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    let (tag_cod, tag_aux) = if es_nota_credito {
        ("codigoInterno", "codigoAdicional")
    } else {
        ("codigoPrincipal", "codigoAuxiliar")
    };

    for (det, calc) in detalles.iter().zip(totales.detalles.iter()) {
        writer
            .write_event(Event::Start(BytesStart::new("detalle")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        write_text_tag(writer, tag_cod, det.codigo_principal.trim())?;
        if let Some(aux) = det.codigo_auxiliar.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            write_text_tag(writer, tag_aux, aux)?;
        }
        write_text_tag(writer, "descripcion", det.descripcion.trim())?;
        write_text_tag(writer, "cantidad", &formatear_cantidad_o_precio(det.cantidad))?;
        write_text_tag(
            writer,
            "precioUnitario",
            &formatear_cantidad_o_precio(det.precio_unitario),
        )?;
        write_text_tag(writer, "descuento", &fmt2(det.descuento))?;
        write_text_tag(
            writer,
            "precioTotalSinImpuesto",
            &fmt2(calc.precio_total_sin_impuesto),
        )?;

        writer
            .write_event(Event::Start(BytesStart::new("impuestos")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        writer
            .write_event(Event::Start(BytesStart::new("impuesto")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        write_text_tag(writer, "codigo", TarifaIva::CODIGO_IMPUESTO)?;
        write_text_tag(writer, "codigoPorcentaje", det.tarifa_iva.codigo_porcentaje())?;
        write_text_tag(writer, "tarifa", &fmt2(det.tarifa_iva.porcentaje()))?;
        write_text_tag(writer, "baseImponible", &fmt2(calc.base_imponible))?;
        write_text_tag(writer, "valor", &fmt2(calc.valor_iva))?;
        writer
            .write_event(Event::End(BytesEnd::new("impuesto")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        writer
            .write_event(Event::End(BytesEnd::new("impuestos")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

        writer
            .write_event(Event::End(BytesEnd::new("detalle")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    }
    writer
        .write_event(Event::End(BytesEnd::new("detalles")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    Ok(())
}

fn write_info_adicional<W: std::io::Write>(
    writer: &mut Writer<W>,
    correo_receptor: Option<&str>,
    info_adicional: &[CampoAdicional],
) -> Result<(), SriError> {
    let mut campos = Vec::new();
    if let Some(correo) = correo_receptor.map(str::trim).filter(|s| !s.is_empty()) {
        campos.push(("Email".to_string(), correo.to_string()));
    }
    for campo in info_adicional {
        if !campo.nombre.trim().is_empty() && !campo.valor.trim().is_empty() {
            campos.push((campo.nombre.trim().to_string(), campo.valor.trim().to_string()));
        }
    }

    if !campos.is_empty() {
        writer
            .write_event(Event::Start(BytesStart::new("infoAdicional")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        for (nombre, valor) in campos {
            let mut campo = BytesStart::new("campoAdicional");
            campo.push_attribute(("nombre", nombre.as_str()));
            writer
                .write_event(Event::Start(campo))
                .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
            writer
                .write_event(Event::Text(BytesText::new(&valor)))
                .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
            writer
                .write_event(Event::End(BytesEnd::new("campoAdicional")))
                .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        }
        writer
            .write_event(Event::End(BytesEnd::new("infoAdicional")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    }
    Ok(())
}

fn fmt2(v: Decimal) -> String {
    format!("{:.2}", redondear_2(v))
}

fn write_text_tag<W: std::io::Write>(
    writer: &mut Writer<W>,
    tag: &str,
    value: &str,
) -> Result<(), SriError> {
    writer
        .write_event(Event::Start(BytesStart::new(tag)))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    writer
        .write_event(Event::Text(BytesText::new(value)))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    writer
        .write_event(Event::End(BytesEnd::new(tag)))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    Ok(())
}

/// Valida las reglas de negocio mínimas de la factura y serializa el XML v2.1.0 sin firmar.
pub fn generar_xml_factura(factura: &FacturaBorrador) -> Result<String, SriError> {
    validar_ruc(&factura.ruc_emisor)
        .map_err(|e| SriError::ValidacionFactura(format!("RUC emisor inválido: {e}")))?;
    validar_identificacion(
        factura.tipo_identificacion_comprador,
        &factura.identificacion_comprador,
    )
    .map_err(|e| SriError::ValidacionFactura(format!("identificación del comprador: {e}")))?;
    validar_clave_acceso(&factura.clave_acceso)?;

    let totales = calcular_totales(factura).map_err(SriError::ValidacionFactura)?;

    let mut writer = Writer::new(Cursor::new(Vec::new()));
    writer
        .write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    let mut root = BytesStart::new("factura");
    root.push_attribute(("id", "comprobante"));
    root.push_attribute(("version", "2.1.0"));
    writer
        .write_event(Event::Start(root))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    // 1. infoTributaria
    write_info_tributaria(
        &mut writer,
        &InfoTributariaInput {
            ambiente: factura.ambiente,
            razon_social: &factura.razon_social_emisor,
            nombre_comercial: factura.nombre_comercial_emisor.as_deref(),
            ruc: &factura.ruc_emisor,
            clave_acceso: &factura.clave_acceso,
            cod_doc: "01",
            establecimiento: &factura.establecimiento,
            punto_emision: &factura.punto_emision,
            secuencial: &factura.secuencial,
            dir_matriz: &factura.dir_matriz,
            agente_retencion: factura.agente_retencion.as_deref(),
            contribuyente_rimpe: factura.contribuyente_rimpe.as_deref(),
        },
    )?;

    // 2. infoFactura
    writer
        .write_event(Event::Start(BytesStart::new("infoFactura")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    let fecha_str = factura.fecha_emision.format("%d/%m/%Y").to_string();
    write_text_tag(&mut writer, "fechaEmision", &fecha_str)?;
    write_text_tag(
        &mut writer,
        "dirEstablecimiento",
        factura.dir_establecimiento.trim(),
    )?;
    if let Some(ce) = factura.contribuyente_especial.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        write_text_tag(&mut writer, "contribuyenteEspecial", ce)?;
    }
    write_text_tag(
        &mut writer,
        "obligadoContabilidad",
        if factura.obligado_contabilidad {
            "SI"
        } else {
            "NO"
        },
    )?;
    write_text_tag(
        &mut writer,
        "tipoIdentificacionComprador",
        factura.tipo_identificacion_comprador.codigo(),
    )?;
    write_text_tag(
        &mut writer,
        "razonSocialComprador",
        factura.razon_social_comprador.trim(),
    )?;
    write_text_tag(
        &mut writer,
        "identificacionComprador",
        factura.identificacion_comprador.trim(),
    )?;
    if let Some(dir) = factura.direccion_comprador.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        write_text_tag(&mut writer, "direccionComprador", dir)?;
    }
    write_text_tag(
        &mut writer,
        "totalSinImpuestos",
        &fmt2(totales.total_sin_impuestos),
    )?;
    write_text_tag(&mut writer, "totalDescuento", &fmt2(totales.total_descuento))?;

    write_total_con_impuestos(&mut writer, &totales.impuestos)?;

    write_text_tag(&mut writer, "propina", &fmt2(totales.propina))?;
    write_text_tag(&mut writer, "importeTotal", &fmt2(totales.importe_total))?;
    write_text_tag(&mut writer, "moneda", "DOLAR")?;

    let formas_pago: Vec<FormaPago> = if factura.formas_pago.is_empty() {
        vec![FormaPago {
            total: Some(totales.importe_total),
            ..Default::default()
        }]
    } else {
        factura.formas_pago.clone()
    };

    writer
        .write_event(Event::Start(BytesStart::new("pagos")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    for pago in &formas_pago {
        let monto_pago = pago.total.unwrap_or(totales.importe_total);
        writer
            .write_event(Event::Start(BytesStart::new("pago")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        write_text_tag(&mut writer, "formaPago", &pago.codigo)?;
        write_text_tag(&mut writer, "total", &fmt2(monto_pago))?;
        write_text_tag(&mut writer, "plazo", &pago.plazo.to_string())?;
        write_text_tag(&mut writer, "unidadTiempo", &pago.unidad_tiempo)?;
        writer
            .write_event(Event::End(BytesEnd::new("pago")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    }
    writer
        .write_event(Event::End(BytesEnd::new("pagos")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    writer
        .write_event(Event::End(BytesEnd::new("infoFactura")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    // 3. detalles
    write_detalles(&mut writer, &factura.detalles, &totales, false)?;

    // 4. infoAdicional (correo + campos adicionales personalizados)
    write_info_adicional(
        &mut writer,
        factura.correo_comprador.as_deref(),
        &factura.info_adicional,
    )?;

    writer
        .write_event(Event::End(BytesEnd::new("factura")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    let bytes = writer.into_inner().into_inner();
    String::from_utf8(bytes).map_err(|e| SriError::XmlSerialization(e.to_string()))
}

/// Valida y serializa el XML v1.1.0 sin firmar de una Nota de Crédito (`codDoc = "04"`).
pub fn generar_xml_nota_credito(nc: &NotaCreditoBorrador) -> Result<String, SriError> {
    validar_ruc(&nc.ruc_emisor)
        .map_err(|e| SriError::ValidacionFactura(format!("RUC emisor inválido: {e}")))?;
    validar_identificacion(nc.tipo_identificacion_comprador, &nc.identificacion_comprador)
        .map_err(|e| SriError::ValidacionFactura(format!("identificación del comprador: {e}")))?;
    validar_clave_acceso(&nc.clave_acceso)?;
    if nc.num_doc_modificado.trim().len() != 17 {
        return Err(SriError::ValidacionFactura(
            "numDocModificado debe tener formato 001-001-000000001 (17 caracteres)".to_string(),
        ));
    }
    if nc.motivo.trim().is_empty() {
        return Err(SriError::ValidacionFactura(
            "el motivo de la nota de crédito es obligatorio".to_string(),
        ));
    }

    let totales = calcular_totales_detalles(&nc.detalles, Decimal::ZERO)
        .map_err(SriError::ValidacionFactura)?;

    let mut writer = Writer::new(Cursor::new(Vec::new()));
    writer
        .write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    let mut root = BytesStart::new("notaCredito");
    root.push_attribute(("id", "comprobante"));
    root.push_attribute(("version", "1.1.0"));
    writer
        .write_event(Event::Start(root))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    write_info_tributaria(
        &mut writer,
        &InfoTributariaInput {
            ambiente: nc.ambiente,
            razon_social: &nc.razon_social_emisor,
            nombre_comercial: nc.nombre_comercial_emisor.as_deref(),
            ruc: &nc.ruc_emisor,
            clave_acceso: &nc.clave_acceso,
            cod_doc: "04",
            establecimiento: &nc.establecimiento,
            punto_emision: &nc.punto_emision,
            secuencial: &nc.secuencial,
            dir_matriz: &nc.dir_matriz,
            agente_retencion: nc.agente_retencion.as_deref(),
            contribuyente_rimpe: nc.contribuyente_rimpe.as_deref(),
        },
    )?;

    writer
        .write_event(Event::Start(BytesStart::new("infoNotaCredito")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    write_text_tag(
        &mut writer,
        "fechaEmision",
        &nc.fecha_emision.format("%d/%m/%Y").to_string(),
    )?;
    write_text_tag(&mut writer, "dirEstablecimiento", nc.dir_establecimiento.trim())?;
    write_text_tag(
        &mut writer,
        "tipoIdentificacionComprador",
        nc.tipo_identificacion_comprador.codigo(),
    )?;
    write_text_tag(&mut writer, "razonSocialComprador", nc.razon_social_comprador.trim())?;
    write_text_tag(
        &mut writer,
        "identificacionComprador",
        nc.identificacion_comprador.trim(),
    )?;
    if let Some(ce) = nc.contribuyente_especial.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        write_text_tag(&mut writer, "contribuyenteEspecial", ce)?;
    }
    write_text_tag(
        &mut writer,
        "obligadoContabilidad",
        if nc.obligado_contabilidad { "SI" } else { "NO" },
    )?;
    write_text_tag(&mut writer, "codDocModificado", nc.cod_doc_modificado.trim())?;
    write_text_tag(&mut writer, "numDocModificado", nc.num_doc_modificado.trim())?;
    write_text_tag(
        &mut writer,
        "fechaEmisionDocSustento",
        &nc.fecha_emision_doc_sustento.format("%d/%m/%Y").to_string(),
    )?;
    write_text_tag(&mut writer, "totalSinImpuestos", &fmt2(totales.total_sin_impuestos))?;
    write_text_tag(&mut writer, "valorModificacion", &fmt2(totales.importe_total))?;
    write_text_tag(&mut writer, "moneda", "DOLAR")?;
    write_total_con_impuestos(&mut writer, &totales.impuestos)?;
    write_text_tag(&mut writer, "motivo", nc.motivo.trim())?;
    writer
        .write_event(Event::End(BytesEnd::new("infoNotaCredito")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    write_detalles(&mut writer, &nc.detalles, &totales, true)?;
    write_info_adicional(&mut writer, nc.correo_comprador.as_deref(), &nc.info_adicional)?;

    writer
        .write_event(Event::End(BytesEnd::new("notaCredito")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    let bytes = writer.into_inner().into_inner();
    String::from_utf8(bytes).map_err(|e| SriError::XmlSerialization(e.to_string()))
}

/// Valida y serializa el XML v2.0.0 sin firmar de un Comprobante de Retención (`codDoc = "07"`).
pub fn generar_xml_retencion(ret: &RetencionBorrador) -> Result<String, SriError> {
    validar_ruc(&ret.ruc_emisor)
        .map_err(|e| SriError::ValidacionFactura(format!("RUC emisor inválido: {e}")))?;
    validar_identificacion(ret.tipo_identificacion_sujeto, &ret.identificacion_sujeto)
        .map_err(|e| SriError::ValidacionFactura(format!("identificación sujeto retenido: {e}")))?;
    validar_clave_acceso(&ret.clave_acceso)?;
    if ret.periodo_fiscal.trim().len() != 7 || !ret.periodo_fiscal.contains('/') {
        return Err(SriError::ValidacionFactura(
            "periodoFiscal debe tener formato MM/YYYY (ej. 12/2026)".to_string(),
        ));
    }
    let _ = calcular_totales_retencion(ret).map_err(SriError::ValidacionFactura)?;

    let mut writer = Writer::new(Cursor::new(Vec::new()));
    writer
        .write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    let mut root = BytesStart::new("comprobanteRetencion");
    root.push_attribute(("id", "comprobante"));
    root.push_attribute(("version", "2.0.0"));
    writer
        .write_event(Event::Start(root))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    write_info_tributaria(
        &mut writer,
        &InfoTributariaInput {
            ambiente: ret.ambiente,
            razon_social: &ret.razon_social_emisor,
            nombre_comercial: ret.nombre_comercial_emisor.as_deref(),
            ruc: &ret.ruc_emisor,
            clave_acceso: &ret.clave_acceso,
            cod_doc: "07",
            establecimiento: &ret.establecimiento,
            punto_emision: &ret.punto_emision,
            secuencial: &ret.secuencial,
            dir_matriz: &ret.dir_matriz,
            agente_retencion: ret.agente_retencion.as_deref(),
            contribuyente_rimpe: ret.contribuyente_rimpe.as_deref(),
        },
    )?;

    writer
        .write_event(Event::Start(BytesStart::new("infoCompRetencion")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    write_text_tag(
        &mut writer,
        "fechaEmision",
        &ret.fecha_emision.format("%d/%m/%Y").to_string(),
    )?;
    write_text_tag(&mut writer, "dirEstablecimiento", ret.dir_establecimiento.trim())?;
    if let Some(ce) = ret.contribuyente_especial.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        write_text_tag(&mut writer, "contribuyenteEspecial", ce)?;
    }
    write_text_tag(
        &mut writer,
        "obligadoContabilidad",
        if ret.obligado_contabilidad { "SI" } else { "NO" },
    )?;
    write_text_tag(
        &mut writer,
        "tipoIdentificacionSujetoRetenido",
        ret.tipo_identificacion_sujeto.codigo(),
    )?;
    write_text_tag(&mut writer, "parteRel", "NO")?;
    write_text_tag(&mut writer, "razonSocialSujetoRetenido", ret.razon_social_sujeto.trim())?;
    write_text_tag(
        &mut writer,
        "identificacionSujetoRetenido",
        ret.identificacion_sujeto.trim(),
    )?;
    write_text_tag(&mut writer, "periodoFiscal", ret.periodo_fiscal.trim())?;
    writer
        .write_event(Event::End(BytesEnd::new("infoCompRetencion")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    // Agrupar retenciones por documento sustento para esquema v2.0.0
    let mut por_doc: BTreeMap<(String, String, String), Vec<&ImpuestoRetencion>> = BTreeMap::new();
    for imp in &ret.impuestos {
        let key = (
            imp.cod_doc_sustento.trim().to_string(),
            imp.num_doc_sustento.trim().to_string(),
            imp.fecha_emision_doc_sustento.format("%d/%m/%Y").to_string(),
        );
        por_doc.entry(key).or_default().push(imp);
    }

    writer
        .write_event(Event::Start(BytesStart::new("docsSustento")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    for ((cod_doc_sus, num_doc_sus, fecha_doc_sus), items) in por_doc {
        let base_doc = redondear_2(items.iter().map(|i| i.base_imponible).sum());
        writer
            .write_event(Event::Start(BytesStart::new("docSustento")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        write_text_tag(&mut writer, "codSustento", "01")?;
        write_text_tag(&mut writer, "codDocSustento", &cod_doc_sus)?;
        write_text_tag(&mut writer, "numDocSustento", &num_doc_sus)?;
        write_text_tag(&mut writer, "fechaEmisionDocSustento", &fecha_doc_sus)?;
        write_text_tag(&mut writer, "pagoLocExt", "01")?;
        write_text_tag(&mut writer, "totalSinImpuestos", &fmt2(base_doc))?;
        write_text_tag(&mut writer, "importeTotal", &fmt2(base_doc))?;

        writer
            .write_event(Event::Start(BytesStart::new("impuestosDocSustento")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        writer
            .write_event(Event::Start(BytesStart::new("impuestoDocSustento")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        write_text_tag(&mut writer, "codImpuestoDocSustento", "2")?;
        write_text_tag(&mut writer, "codigoPorcentaje", "0")?;
        write_text_tag(&mut writer, "baseImponible", &fmt2(base_doc))?;
        write_text_tag(&mut writer, "tarifa", "0.00")?;
        write_text_tag(&mut writer, "valorImpuesto", "0.00")?;
        writer
            .write_event(Event::End(BytesEnd::new("impuestoDocSustento")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        writer
            .write_event(Event::End(BytesEnd::new("impuestosDocSustento")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

        writer
            .write_event(Event::Start(BytesStart::new("retenciones")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        for imp in items {
            writer
                .write_event(Event::Start(BytesStart::new("retencion")))
                .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
            write_text_tag(&mut writer, "codigo", imp.codigo.trim())?;
            write_text_tag(&mut writer, "codigoRetencion", imp.codigo_retencion.trim())?;
            write_text_tag(&mut writer, "baseImponible", &fmt2(imp.base_imponible))?;
            write_text_tag(
                &mut writer,
                "porcentajeRetener",
                &formatear_cantidad_o_precio(imp.porcentaje_retener),
            )?;
            write_text_tag(&mut writer, "valorRetenido", &fmt2(imp.valor_retenido()))?;
            writer
                .write_event(Event::End(BytesEnd::new("retencion")))
                .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        }
        writer
            .write_event(Event::End(BytesEnd::new("retenciones")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

        writer
            .write_event(Event::Start(BytesStart::new("pagos")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        writer
            .write_event(Event::Start(BytesStart::new("pago")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        write_text_tag(&mut writer, "formaPago", "01")?;
        write_text_tag(&mut writer, "total", &fmt2(base_doc))?;
        writer
            .write_event(Event::End(BytesEnd::new("pago")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        writer
            .write_event(Event::End(BytesEnd::new("pagos")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

        writer
            .write_event(Event::End(BytesEnd::new("docSustento")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    }
    writer
        .write_event(Event::End(BytesEnd::new("docsSustento")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    write_info_adicional(&mut writer, ret.correo_sujeto.as_deref(), &ret.info_adicional)?;

    writer
        .write_event(Event::End(BytesEnd::new("comprobanteRetencion")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    let bytes = writer.into_inner().into_inner();
    String::from_utf8(bytes).map_err(|e| SriError::XmlSerialization(e.to_string()))
}

/// Serializa cualquier [`ComprobanteBorrador`] a XML sin firmar según su tipo.
pub fn generar_xml_comprobante(comprobante: &ComprobanteBorrador) -> Result<String, SriError> {
    match comprobante {
        ComprobanteBorrador::Factura(f) => generar_xml_factura(f),
        ComprobanteBorrador::NotaCredito(nc) => generar_xml_nota_credito(nc),
        ComprobanteBorrador::Retencion(r) => generar_xml_retencion(r),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Ambiente, CampoAdicional, DetalleFactura, TipoIdentificacion};
    use crate::sri::clave_acceso::{DatosClaveAcceso, generar_clave_acceso};
    use chrono::NaiveDate;
    use rust_decimal::Decimal;

    #[test]
    fn calcula_varias_tarifas_iva_y_redondeo_decimal() {
        let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let clave = generar_clave_acceso(&DatosClaveAcceso {
            fecha_emision: fecha,
            codigo_documento: "01".to_string(),
            ruc_emisor: "1790016919001".to_string(),
            ambiente: Ambiente::Pruebas,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: 42,
            codigo_numerico: "12345678".to_string(),
        })
        .unwrap();

        let factura = FacturaBorrador {
            ambiente: Ambiente::Pruebas,
            razon_social_emisor: "EMPRESA PRUEBA S.A.".to_string(),
            nombre_comercial_emisor: Some("PRUEBA".to_string()),
            ruc_emisor: "1790016919001".to_string(),
            clave_acceso: clave,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000042".to_string(),
            dir_matriz: "Quito".to_string(),
            dir_establecimiento: "Quito".to_string(),
            contribuyente_especial: None,
            obligado_contabilidad: true,
            contribuyente_rimpe: Some("CONTRIBUYENTE RÉGIMEN RIMPE".to_string()),
            agente_retencion: None,
            fecha_emision: fecha,
            tipo_identificacion_comprador: TipoIdentificacion::ConsumidorFinal,
            razon_social_comprador: "CONSUMIDOR FINAL".to_string(),
            identificacion_comprador: "9999999999999".to_string(),
            direccion_comprador: None,
            correo_comprador: Some("test@correo.ec".to_string()),
            propina: Decimal::ZERO,
            formas_pago: vec![],
            detalles: vec![
                DetalleFactura {
                    codigo_principal: "P1".to_string(),
                    codigo_auxiliar: None,
                    descripcion: "Servicio gravado 15%".to_string(),
                    cantidad: Decimal::new(3, 0),
                    precio_unitario: Decimal::new(333333, 4), // 33.3333 -> 100.00
                    descuento: Decimal::new(1000, 2),         // 10.00 -> base 90.00, iva 13.50
                    tarifa_iva: TarifaIva::Quince,
                },
                DetalleFactura {
                    codigo_principal: "P2".to_string(),
                    codigo_auxiliar: Some("AUX2".to_string()),
                    descripcion: "Producto tarifa 0%".to_string(),
                    cantidad: Decimal::new(1, 0),
                    precio_unitario: Decimal::new(2550, 2), // 25.50
                    descuento: Decimal::ZERO,
                    tarifa_iva: TarifaIva::Cero,
                },
            ],
            info_adicional: vec![CampoAdicional {
                nombre: "Observacion".to_string(),
                valor: "Orden #100".to_string(),
            }],
        };

        let xml = generar_xml_factura(&factura).unwrap();
        assert!(xml.contains("<totalSinImpuestos>115.50</totalSinImpuestos>"));
        assert!(xml.contains("<totalDescuento>10.00</totalDescuento>"));
        assert!(xml.contains("<importeTotal>129.00</importeTotal>"));
        assert!(xml.contains("<precioUnitario>33.3333</precioUnitario>"));
        assert!(xml.contains("<contribuyenteRimpe>CONTRIBUYENTE RÉGIMEN RIMPE</contribuyenteRimpe>"));
    }

    #[test]
    fn serializa_campos_opcionales_y_valida_errores_xml() {
        let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let clave = generar_clave_acceso(&DatosClaveAcceso {
            fecha_emision: fecha,
            codigo_documento: "01".to_string(),
            ruc_emisor: "1790016919001".to_string(),
            ambiente: Ambiente::Produccion,
            establecimiento: "002".to_string(),
            punto_emision: "003".to_string(),
            secuencial: 7,
            codigo_numerico: "87654321".to_string(),
        })
        .unwrap();

        let mut factura = FacturaBorrador {
            ambiente: Ambiente::Produccion,
            razon_social_emisor: "EMISOR COMPACTO S.A.".to_string(),
            nombre_comercial_emisor: Some("   ".to_string()),
            ruc_emisor: "1790016919001".to_string(),
            clave_acceso: clave,
            establecimiento: "002".to_string(),
            punto_emision: "003".to_string(),
            secuencial: "000000007".to_string(),
            dir_matriz: "Guayaquil".to_string(),
            dir_establecimiento: "Guayaquil".to_string(),
            contribuyente_especial: Some("1234".to_string()),
            obligado_contabilidad: false,
            contribuyente_rimpe: None,
            agente_retencion: Some("00000001".to_string()),
            fecha_emision: fecha,
            tipo_identificacion_comprador: TipoIdentificacion::Ruc,
            razon_social_comprador: "COMPRADOR S.A.".to_string(),
            identificacion_comprador: "1790016919001".to_string(),
            direccion_comprador: Some("Av. 9 de Octubre".to_string()),
            correo_comprador: None,
            propina: Decimal::ZERO,
            formas_pago: vec![FormaPago {
                codigo: "19".to_string(),
                total: Some(Decimal::from(105)),
                plazo: 30,
                unidad_tiempo: "dias".to_string(),
            }],
            detalles: vec![DetalleFactura {
                codigo_principal: "P1".to_string(),
                codigo_auxiliar: Some("AUX".to_string()),
                descripcion: "Producto 5%".to_string(),
                cantidad: Decimal::ONE,
                precio_unitario: Decimal::from(100),
                descuento: Decimal::ZERO,
                tarifa_iva: TarifaIva::Cinco,
            }],
            info_adicional: vec![CampoAdicional {
                nombre: "".to_string(),
                valor: "ignorado".to_string(),
            }],
        };

        let xml = generar_xml_factura(&factura).unwrap();
        assert!(xml.contains("<obligadoContabilidad>NO</obligadoContabilidad>"));
        assert!(xml.contains("<contribuyenteEspecial>1234</contribuyenteEspecial>"));
        assert!(xml.contains("<agenteRetencion>00000001</agenteRetencion>"));
        assert!(xml.contains("<direccionComprador>Av. 9 de Octubre</direccionComprador>"));
        assert!(xml.contains("<codigoAuxiliar>AUX</codigoAuxiliar>"));
        assert!(xml.contains("<formaPago>19</formaPago>"));
        assert!(!xml.contains("<nombreComercial>"));
        assert!(!xml.contains("<infoAdicional>"));

        // Errores de validación
        factura.ruc_emisor = "123".to_string();
        assert!(matches!(
            generar_xml_factura(&factura),
            Err(SriError::ValidacionFactura(_))
        ));
        factura.ruc_emisor = "1790016919001".to_string();

        factura.identificacion_comprador = "mal".to_string();
        assert!(matches!(
            generar_xml_factura(&factura),
            Err(SriError::ValidacionFactura(_))
        ));
        factura.identificacion_comprador = "1790016919001".to_string();

        factura.clave_acceso = "123".to_string();
        assert!(matches!(
            generar_xml_factura(&factura),
            Err(SriError::ClaveAccesoInvalida(_))
        ));
    }

    #[test]
    fn genera_xml_nota_credito_y_retencion() {
        let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let clave_nc = generar_clave_acceso(&DatosClaveAcceso {
            fecha_emision: fecha,
            codigo_documento: "04".to_string(),
            ruc_emisor: "1790016919001".to_string(),
            ambiente: Ambiente::Pruebas,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: 1,
            codigo_numerico: "12345678".to_string(),
        })
        .unwrap();

        let nc = NotaCreditoBorrador {
            ambiente: Ambiente::Pruebas,
            razon_social_emisor: "EMISOR S.A.".to_string(),
            nombre_comercial_emisor: None,
            ruc_emisor: "1790016919001".to_string(),
            clave_acceso: clave_nc,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000001".to_string(),
            dir_matriz: "Quito".to_string(),
            dir_establecimiento: "Quito".to_string(),
            contribuyente_especial: None,
            obligado_contabilidad: true,
            contribuyente_rimpe: None,
            agente_retencion: None,
            fecha_emision: fecha,
            tipo_identificacion_comprador: TipoIdentificacion::Cedula,
            razon_social_comprador: "JUAN PEREZ".to_string(),
            identificacion_comprador: "1710034065".to_string(),
            correo_comprador: Some("juan@ec.com".to_string()),
            cod_doc_modificado: "01".to_string(),
            num_doc_modificado: "001-001-000000001".to_string(),
            fecha_emision_doc_sustento: fecha,
            motivo: "Devolución parcial".to_string(),
            detalles: vec![DetalleFactura {
                codigo_principal: "P1".to_string(),
                codigo_auxiliar: None,
                descripcion: "Producto devuelto".to_string(),
                cantidad: Decimal::ONE,
                precio_unitario: Decimal::from(50),
                descuento: Decimal::ZERO,
                tarifa_iva: TarifaIva::Quince,
            }],
            info_adicional: vec![],
        };
        let xml_nc = generar_xml_comprobante(&ComprobanteBorrador::NotaCredito(nc)).unwrap();
        assert!(xml_nc.contains(r#"<notaCredito id="comprobante" version="1.1.0">"#));
        assert!(xml_nc.contains("<codDoc>04</codDoc>"));
        assert!(xml_nc.contains("<codigoInterno>P1</codigoInterno>"));
        assert!(xml_nc.contains("<motivo>Devolución parcial</motivo>"));

        let clave_ret = generar_clave_acceso(&DatosClaveAcceso {
            fecha_emision: fecha,
            codigo_documento: "07".to_string(),
            ruc_emisor: "1790016919001".to_string(),
            ambiente: Ambiente::Pruebas,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: 1,
            codigo_numerico: "87654321".to_string(),
        })
        .unwrap();

        let ret = RetencionBorrador {
            ambiente: Ambiente::Pruebas,
            razon_social_emisor: "EMISOR S.A.".to_string(),
            nombre_comercial_emisor: None,
            ruc_emisor: "1790016919001".to_string(),
            clave_acceso: clave_ret,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000001".to_string(),
            dir_matriz: "Quito".to_string(),
            dir_establecimiento: "Quito".to_string(),
            contribuyente_especial: None,
            obligado_contabilidad: true,
            contribuyente_rimpe: None,
            agente_retencion: None,
            fecha_emision: fecha,
            tipo_identificacion_sujeto: TipoIdentificacion::Ruc,
            razon_social_sujeto: "PROVEEDOR S.A.".to_string(),
            identificacion_sujeto: "1790016919001".to_string(),
            correo_sujeto: None,
            periodo_fiscal: "12/2026".to_string(),
            impuestos: vec![ImpuestoRetencion {
                codigo: "1".to_string(),
                codigo_retencion: "303".to_string(),
                base_imponible: Decimal::from(200),
                porcentaje_retener: Decimal::from(10),
                cod_doc_sustento: "01".to_string(),
                num_doc_sustento: "001001000000001".to_string(),
                fecha_emision_doc_sustento: fecha,
            }],
            info_adicional: vec![],
        };
        let xml_ret = generar_xml_comprobante(&ComprobanteBorrador::Retencion(ret)).unwrap();
        assert!(xml_ret.contains(r#"<comprobanteRetencion id="comprobante" version="2.0.0">"#));
        assert!(xml_ret.contains("<codDoc>07</codDoc>"));
        assert!(xml_ret.contains("<valorRetenido>20.00</valorRetenido>"));
    }
}
