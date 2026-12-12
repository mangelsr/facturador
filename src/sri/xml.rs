//! Generación del XML de Factura electrónica v2.1.0 según Ficha Técnica del SRI.

use std::collections::BTreeMap;
use std::io::Cursor;

use quick_xml::Writer;
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};

use crate::domain::{FacturaBorrador, TarifaIva};
use crate::sri::error::SriError;

struct ImpuestoAcumulado {
    codigo_porcentaje: &'static str,
    base_imponible: f64,
    valor: f64,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn fmt2(v: f64) -> String {
    format!("{:.2}", round2(v))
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

/// Serializa una factura en XML v2.1.0 sin firmar, listo para firma XAdES-BES.
pub fn generar_xml_factura(factura: &FacturaBorrador) -> Result<String, SriError> {
    if factura.detalles.is_empty() {
        return Err(SriError::XmlSerialization(
            "la factura debe contener al menos un detalle".to_string(),
        ));
    }

    let mut total_sin_impuestos = 0.0_f64;
    let mut total_descuento = 0.0_f64;
    let mut impuestos_agrupados: BTreeMap<&'static str, ImpuestoAcumulado> = BTreeMap::new();

    struct DetalleCalculado<'a> {
        codigo_principal: &'a str,
        descripcion: &'a str,
        cantidad: f64,
        precio_unitario: f64,
        descuento: f64,
        precio_total_sin_impuesto: f64,
        tarifa_iva: TarifaIva,
        valor_iva: f64,
    }

    let mut detalles_calc = Vec::with_capacity(factura.detalles.len());
    for det in &factura.detalles {
        let base = round2((det.cantidad * det.precio_unitario) - det.descuento);
        let valor_iva = round2(base * (det.tarifa_iva.porcentaje() / 100.0));

        total_sin_impuestos = round2(total_sin_impuestos + base);
        total_descuento = round2(total_descuento + det.descuento);

        let cod_pct = det.tarifa_iva.codigo_porcentaje();
        let entry = impuestos_agrupados
            .entry(cod_pct)
            .or_insert(ImpuestoAcumulado {
                codigo_porcentaje: cod_pct,
                base_imponible: 0.0,
                valor: 0.0,
            });
        entry.base_imponible = round2(entry.base_imponible + base);
        entry.valor = round2(entry.valor + valor_iva);

        detalles_calc.push(DetalleCalculado {
            codigo_principal: &det.codigo_principal,
            descripcion: &det.descripcion,
            cantidad: det.cantidad,
            precio_unitario: det.precio_unitario,
            descuento: det.descuento,
            precio_total_sin_impuesto: base,
            tarifa_iva: det.tarifa_iva,
            valor_iva,
        });
    }

    let total_iva: f64 = round2(impuestos_agrupados.values().map(|i| i.valor).sum());
    let importe_total = round2(total_sin_impuestos + total_iva);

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
    writer
        .write_event(Event::Start(BytesStart::new("infoTributaria")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    write_text_tag(&mut writer, "ambiente", factura.ambiente.codigo())?;
    write_text_tag(&mut writer, "tipoEmision", "1")?;
    write_text_tag(&mut writer, "razonSocial", &factura.razon_social_emisor)?;
    if let Some(nc) = &factura.nombre_comercial_emisor {
        write_text_tag(&mut writer, "nombreComercial", nc)?;
    }
    write_text_tag(&mut writer, "ruc", &factura.ruc_emisor)?;
    write_text_tag(&mut writer, "claveAcceso", &factura.clave_acceso)?;
    write_text_tag(&mut writer, "codDoc", "01")?;
    write_text_tag(&mut writer, "estab", &factura.establecimiento)?;
    write_text_tag(&mut writer, "ptoEmi", &factura.punto_emision)?;
    write_text_tag(&mut writer, "secuencial", &factura.secuencial)?;
    write_text_tag(&mut writer, "dirMatriz", &factura.dir_matriz)?;
    writer
        .write_event(Event::End(BytesEnd::new("infoTributaria")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    // 2. infoFactura
    writer
        .write_event(Event::Start(BytesStart::new("infoFactura")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    write_text_tag(&mut writer, "fechaEmision", &factura.fecha_emision)?;
    write_text_tag(
        &mut writer,
        "dirEstablecimiento",
        &factura.dir_establecimiento,
    )?;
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
        &factura.razon_social_comprador,
    )?;
    write_text_tag(
        &mut writer,
        "identificacionComprador",
        &factura.identificacion_comprador,
    )?;
    if let Some(dir) = &factura.direccion_comprador {
        write_text_tag(&mut writer, "direccionComprador", dir)?;
    }
    write_text_tag(
        &mut writer,
        "totalSinImpuestos",
        &fmt2(total_sin_impuestos),
    )?;
    write_text_tag(&mut writer, "totalDescuento", &fmt2(total_descuento))?;

    writer
        .write_event(Event::Start(BytesStart::new("totalConImpuestos")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    for imp in impuestos_agrupados.values() {
        writer
            .write_event(Event::Start(BytesStart::new("totalImpuesto")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        write_text_tag(&mut writer, "codigo", TarifaIva::CODIGO_IMPUESTO)?;
        write_text_tag(&mut writer, "codigoPorcentaje", imp.codigo_porcentaje)?;
        write_text_tag(&mut writer, "baseImponible", &fmt2(imp.base_imponible))?;
        write_text_tag(&mut writer, "valor", &fmt2(imp.valor))?;
        writer
            .write_event(Event::End(BytesEnd::new("totalImpuesto")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    }
    writer
        .write_event(Event::End(BytesEnd::new("totalConImpuestos")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    write_text_tag(&mut writer, "propina", "0.00")?;
    write_text_tag(&mut writer, "importeTotal", &fmt2(importe_total))?;
    write_text_tag(&mut writer, "moneda", "DOLAR")?;

    writer
        .write_event(Event::Start(BytesStart::new("pagos")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    writer
        .write_event(Event::Start(BytesStart::new("pago")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    write_text_tag(&mut writer, "formaPago", &factura.forma_pago_codigo)?;
    write_text_tag(&mut writer, "total", &fmt2(importe_total))?;
    write_text_tag(&mut writer, "plazo", "0")?;
    write_text_tag(&mut writer, "unidadTiempo", "dias")?;
    writer
        .write_event(Event::End(BytesEnd::new("pago")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    writer
        .write_event(Event::End(BytesEnd::new("pagos")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    writer
        .write_event(Event::End(BytesEnd::new("infoFactura")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    // 3. detalles
    writer
        .write_event(Event::Start(BytesStart::new("detalles")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    for det in detalles_calc {
        writer
            .write_event(Event::Start(BytesStart::new("detalle")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        write_text_tag(&mut writer, "codigoPrincipal", det.codigo_principal)?;
        write_text_tag(&mut writer, "descripcion", det.descripcion)?;
        write_text_tag(&mut writer, "cantidad", &fmt2(det.cantidad))?;
        write_text_tag(&mut writer, "precioUnitario", &fmt2(det.precio_unitario))?;
        write_text_tag(&mut writer, "descuento", &fmt2(det.descuento))?;
        write_text_tag(
            &mut writer,
            "precioTotalSinImpuesto",
            &fmt2(det.precio_total_sin_impuesto),
        )?;

        writer
            .write_event(Event::Start(BytesStart::new("impuestos")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        writer
            .write_event(Event::Start(BytesStart::new("impuesto")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        write_text_tag(&mut writer, "codigo", TarifaIva::CODIGO_IMPUESTO)?;
        write_text_tag(
            &mut writer,
            "codigoPorcentaje",
            det.tarifa_iva.codigo_porcentaje(),
        )?;
        write_text_tag(&mut writer, "tarifa", &fmt2(det.tarifa_iva.porcentaje()))?;
        write_text_tag(
            &mut writer,
            "baseImponible",
            &fmt2(det.precio_total_sin_impuesto),
        )?;
        write_text_tag(&mut writer, "valor", &fmt2(det.valor_iva))?;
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

    // 4. infoAdicional (opcional)
    if let Some(correo) = &factura.correo_comprador {
        writer
            .write_event(Event::Start(BytesStart::new("infoAdicional")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        let mut campo = BytesStart::new("campoAdicional");
        campo.push_attribute(("nombre", "Email"));
        writer
            .write_event(Event::Start(campo))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        writer
            .write_event(Event::Text(BytesText::new(correo)))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        writer
            .write_event(Event::End(BytesEnd::new("campoAdicional")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        writer
            .write_event(Event::End(BytesEnd::new("infoAdicional")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    }

    writer
        .write_event(Event::End(BytesEnd::new("factura")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    let bytes = writer.into_inner().into_inner();
    String::from_utf8(bytes).map_err(|e| SriError::XmlSerialization(e.to_string()))
}
