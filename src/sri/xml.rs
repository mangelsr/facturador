//! Generación del XML de Factura electrónica v2.1.0 según Ficha Técnica del SRI.

use std::io::Cursor;

use quick_xml::Writer;
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use rust_decimal::Decimal;

use crate::domain::identificacion::{validar_identificacion, validar_ruc};
use crate::domain::{
    FacturaBorrador, FormaPago, TarifaIva, calcular_totales, formatear_cantidad_o_precio,
    redondear_2,
};
use crate::sri::clave_acceso::validar_clave_acceso;
use crate::sri::error::SriError;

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
    writer
        .write_event(Event::Start(BytesStart::new("infoTributaria")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    write_text_tag(&mut writer, "ambiente", factura.ambiente.codigo())?;
    write_text_tag(&mut writer, "tipoEmision", "1")?;
    write_text_tag(&mut writer, "razonSocial", factura.razon_social_emisor.trim())?;
    if let Some(nc) = factura.nombre_comercial_emisor.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        write_text_tag(&mut writer, "nombreComercial", nc)?;
    }
    write_text_tag(&mut writer, "ruc", factura.ruc_emisor.trim())?;
    write_text_tag(&mut writer, "claveAcceso", &factura.clave_acceso)?;
    write_text_tag(&mut writer, "codDoc", "01")?;
    write_text_tag(&mut writer, "estab", &factura.establecimiento)?;
    write_text_tag(&mut writer, "ptoEmi", &factura.punto_emision)?;
    write_text_tag(&mut writer, "secuencial", &factura.secuencial)?;
    write_text_tag(&mut writer, "dirMatriz", factura.dir_matriz.trim())?;
    if let Some(agente) = factura.agente_retencion.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        write_text_tag(&mut writer, "agenteRetencion", agente)?;
    }
    if let Some(rimpe) = factura.contribuyente_rimpe.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        write_text_tag(&mut writer, "contribuyenteRimpe", rimpe)?;
    }
    writer
        .write_event(Event::End(BytesEnd::new("infoTributaria")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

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

    writer
        .write_event(Event::Start(BytesStart::new("totalConImpuestos")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    for imp in &totales.impuestos {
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
    writer
        .write_event(Event::Start(BytesStart::new("detalles")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
    for (det, calc) in factura.detalles.iter().zip(totales.detalles.iter()) {
        writer
            .write_event(Event::Start(BytesStart::new("detalle")))
            .map_err(|e| SriError::XmlSerialization(e.to_string()))?;
        write_text_tag(&mut writer, "codigoPrincipal", det.codigo_principal.trim())?;
        if let Some(aux) = det.codigo_auxiliar.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            write_text_tag(&mut writer, "codigoAuxiliar", aux)?;
        }
        write_text_tag(&mut writer, "descripcion", det.descripcion.trim())?;
        write_text_tag(
            &mut writer,
            "cantidad",
            &formatear_cantidad_o_precio(det.cantidad),
        )?;
        write_text_tag(
            &mut writer,
            "precioUnitario",
            &formatear_cantidad_o_precio(det.precio_unitario),
        )?;
        write_text_tag(&mut writer, "descuento", &fmt2(det.descuento))?;
        write_text_tag(
            &mut writer,
            "precioTotalSinImpuesto",
            &fmt2(calc.precio_total_sin_impuesto),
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
        write_text_tag(&mut writer, "baseImponible", &fmt2(calc.base_imponible))?;
        write_text_tag(&mut writer, "valor", &fmt2(calc.valor_iva))?;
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

    // 4. infoAdicional (correo + campos adicionales personalizados)
    let mut campos = Vec::new();
    if let Some(correo) = factura.correo_comprador.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        campos.push(("Email".to_string(), correo.to_string()));
    }
    for campo in &factura.info_adicional {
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

    writer
        .write_event(Event::End(BytesEnd::new("factura")))
        .map_err(|e| SriError::XmlSerialization(e.to_string()))?;

    let bytes = writer.into_inner().into_inner();
    String::from_utf8(bytes).map_err(|e| SriError::XmlSerialization(e.to_string()))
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
}
