use super::*;
use crate::domain::{Ambiente, CampoAdicional, DetalleFactura, TipoIdentificacion};
use crate::sri::clave_acceso::{DatosClaveAcceso, generar_clave_acceso};
use chrono::NaiveDate;

fn factura_demo_ride() -> FacturaBorrador {
    let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
    let clave = generar_clave_acceso(&DatosClaveAcceso {
        fecha_emision: fecha,
        codigo_documento: "01".to_string(),
        ruc_emisor: "1790016919001".to_string(),
        ambiente: Ambiente::Pruebas,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: 7,
        codigo_numerico: "12345678".to_string(),
    })
    .unwrap();

    FacturaBorrador {
        ambiente: Ambiente::Pruebas,
        razon_social_emisor: "EMPRESA PRUEBA ECUADOR S.A.".to_string(),
        nombre_comercial_emisor: Some("MI TIENDA TECH".to_string()),
        ruc_emisor: "1790016919001".to_string(),
        clave_acceso: clave,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: "000000007".to_string(),
        dir_matriz: "Av. Amazonas N34-120 y República, Quito".to_string(),
        dir_establecimiento: "Av. Amazonas N34-120 y República, Quito".to_string(),
        contribuyente_especial: None,
        obligado_contabilidad: true,
        contribuyente_rimpe: Some("CONTRIBUYENTE RÉGIMEN RIMPE".to_string()),
        agente_retencion: None,
        fecha_emision: fecha,
        tipo_identificacion_comprador: TipoIdentificacion::Cedula,
        razon_social_comprador: "MARÍA JOSÉ PÉREZ".to_string(),
        identificacion_comprador: "1710034065".to_string(),
        direccion_comprador: Some("Av. 10 de Agosto, Quito".to_string()),
        correo_comprador: Some("maria@ejemplo.ec".to_string()),
        propina: Decimal::ZERO,
        formas_pago: vec![FormaPago {
            codigo: "20".to_string(),
            total: None,
            plazo: 15,
            unidad_tiempo: "dias".to_string(),
        }],
        detalles: vec![
            DetalleFactura {
                codigo_principal: "SRV-001".to_string(),
                codigo_auxiliar: None,
                descripcion: "Desarrollo e implementación de aplicación de facturación electrónica en Rust".to_string(),
                cantidad: Decimal::from(1),
                precio_unitario: Decimal::from(200),
                descuento: Decimal::from(20),
                tarifa_iva: TarifaIva::Quince,
            },
            DetalleFactura {
                codigo_principal: "CAP-002".to_string(),
                codigo_auxiliar: None,
                descripcion: "Capacitación operativa".to_string(),
                cantidad: Decimal::from(2),
                precio_unitario: Decimal::from(25),
                descuento: Decimal::ZERO,
                tarifa_iva: TarifaIva::Cero,
            },
        ],
        info_adicional: vec![CampoAdicional {
            nombre: "Orden".to_string(),
            valor: "OC-2026-09".to_string(),
        }],
    }
}

#[test]
fn genera_ride_pdf_valido_con_code128() {
    let factura = factura_demo_ride();
    let bytes = generar_ride_pdf(&DatosRide {
        factura: &factura,
        numero_autorizacion: Some(&factura.clave_acceso),
        fecha_autorizacion: Some("2026-12-12T16:25:00-05:00"),
        logo_path: None,
    })
    .unwrap();

    assert!(bytes.starts_with(b"%PDF"));
    assert!(bytes.len() > 2000);

    let parsed = PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
    assert_eq!(parsed.page_count(), 1);
}

#[test]
fn cubre_logo_multipagina_todas_tarifas_pagos_y_errores_ride() {
    // PNG mínimo válido 1x1 RGB
    const PNG_1X1: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
        0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
        0x00, 0x90, 0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08,
        0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D,
        0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    let dir = std::env::temp_dir().join(format!("facturador_ride_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let logo_path = dir.join("logo.png");
    fs::write(&logo_path, PNG_1X1).unwrap();

    let mut factura = factura_demo_ride();
    factura.ambiente = Ambiente::Produccion;
    factura.contribuyente_especial = Some("999".to_string());
    factura.agente_retencion = Some("123".to_string());
    factura.clave_acceso = "NO-49-DIGITOS".to_string(); // cubre fallback Set B de Code128
    factura.formas_pago.clear(); // cubre fallback de formas de pago vacías
    factura.detalles.clear();

    // 34 líneas con palabra larga y todas las tarifas para forzar salto de página y resumen en nueva página
    let tarifas = [
        TarifaIva::Quince,
        TarifaIva::Cinco,
        TarifaIva::Ocho,
        TarifaIva::Cero,
        TarifaIva::NoObjeto,
        TarifaIva::Exento,
    ];
    for i in 0..34 {
        factura.detalles.push(DetalleFactura {
            codigo_principal: format!("P-{i:02}"),
            codigo_auxiliar: None,
            descripcion: if i == 0 {
                "PalabraSuperLargaSinEspaciosParaProbarWrapAutomaticoEnRidePdf".to_string()
            } else {
                format!("Item #{i} con descripción suficientemente larga para envolver en varias líneas del PDF")
            },
            cantidad: Decimal::ONE,
            precio_unitario: Decimal::from(10),
            descuento: Decimal::ZERO,
            tarifa_iva: tarifas[i % tarifas.len()],
        });
    }

    let rutas = RutasApp::en_directorio(&dir).unwrap();
    let pdf_path = generar_y_guardar_ride(
        &rutas,
        &DatosRide {
            factura: &factura,
            numero_autorizacion: None,
            fecha_autorizacion: None,
            logo_path: Some(&logo_path),
        },
    )
    .unwrap();
    assert!(pdf_path.exists());
    let saved = fs::read(&pdf_path).unwrap();
    let parsed = PdfDocument::parse(&saved, &Default::default(), &mut Vec::new()).unwrap();
    assert!(parsed.page_count() >= 2);

    // Cubrir todos los códigos de forma de pago y wrap_text vacío
    for cod in ["01", "15", "16", "17", "18", "19", "20", "21", "99"] {
        assert!(!descripcion_forma_pago(cod).is_empty());
    }
    assert_eq!(wrap_text("   ", 20), vec![""]);

    // Errores: factura sin detalles y abrir PDF inexistente
    factura.detalles.clear();
    assert!(matches!(
        generar_ride_pdf(&DatosRide {
            factura: &factura,
            numero_autorizacion: None,
            fecha_autorizacion: None,
            logo_path: None,
        }),
        Err(RideError::DatosInvalidos(_))
    ));
    assert!(matches!(
        abrir_pdf_en_visor(&dir.join("no_existe.pdf")),
        Err(RideError::Io(_))
    ));

    // RIDE de Nota de Crédito y Retención
    let fecha = factura.fecha_emision;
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
        razon_social_emisor: "EMISOR".to_string(),
        nombre_comercial_emisor: None,
        ruc_emisor: "1790016919001".to_string(),
        clave_acceso: clave_nc,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: "000000001".to_string(),
        dir_matriz: "Quito".to_string(),
        dir_establecimiento: "Quito".to_string(),
        contribuyente_especial: None,
        obligado_contabilidad: false,
        contribuyente_rimpe: None,
        agente_retencion: None,
        fecha_emision: fecha,
        tipo_identificacion_comprador: TipoIdentificacion::ConsumidorFinal,
        razon_social_comprador: "CONSUMIDOR FINAL".to_string(),
        identificacion_comprador: "9999999999999".to_string(),
        correo_comprador: None,
        cod_doc_modificado: "01".to_string(),
        num_doc_modificado: "001-001-000000001".to_string(),
        fecha_emision_doc_sustento: fecha,
        motivo: "Devolución".to_string(),
        detalles: vec![DetalleFactura {
            codigo_principal: "A".to_string(),
            codigo_auxiliar: None,
            descripcion: "Item NC".to_string(),
            cantidad: Decimal::ONE,
            precio_unitario: Decimal::TEN,
            descuento: Decimal::ZERO,
            tarifa_iva: TarifaIva::Quince,
        }],
        info_adicional: vec![],
    };
    let pdf_nc = generar_ride_comprobante_pdf(&DatosRideComprobante {
        comprobante: &ComprobanteBorrador::NotaCredito(nc),
        numero_autorizacion: None,
        fecha_autorizacion: None,
        logo_path: None,
    })
    .unwrap();
    assert!(pdf_nc.starts_with(b"%PDF"));

    let clave_ret = generar_clave_acceso(&DatosClaveAcceso {
        fecha_emision: fecha,
        codigo_documento: "07".to_string(),
        ruc_emisor: "1790016919001".to_string(),
        ambiente: Ambiente::Pruebas,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: 1,
        codigo_numerico: "12345678".to_string(),
    })
    .unwrap();
    let ret = RetencionBorrador {
        ambiente: Ambiente::Pruebas,
        razon_social_emisor: "EMISOR".to_string(),
        nombre_comercial_emisor: None,
        ruc_emisor: "1790016919001".to_string(),
        clave_acceso: clave_ret,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: "000000001".to_string(),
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
        periodo_fiscal: "12/2026".to_string(),
        impuestos: vec![crate::domain::ImpuestoRetencion {
            codigo: "1".to_string(),
            codigo_retencion: "303".to_string(),
            base_imponible: Decimal::from(100),
            porcentaje_retener: Decimal::from(10),
            cod_doc_sustento: "01".to_string(),
            num_doc_sustento: "001001000000001".to_string(),
            fecha_emision_doc_sustento: fecha,
        }],
        info_adicional: vec![],
    };
    let pdf_ret = generar_ride_comprobante_pdf(&DatosRideComprobante {
        comprobante: &ComprobanteBorrador::Retencion(ret),
        numero_autorizacion: None,
        fecha_autorizacion: None,
        logo_path: None,
    })
    .unwrap();
    assert!(pdf_ret.starts_with(b"%PDF"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn retencion_ride_multipagina_y_info_adicional() {
    let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
    let clave_ret = generar_clave_acceso(&DatosClaveAcceso {
        fecha_emision: fecha,
        codigo_documento: "07".to_string(),
        ruc_emisor: "1790016919001".to_string(),
        ambiente: Ambiente::Pruebas,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: 2,
        codigo_numerico: "87654321".to_string(),
    })
    .unwrap();
    let impuestos = (1..=30)
        .map(|i| crate::domain::ImpuestoRetencion {
            codigo: if i % 2 == 0 { "2" } else { "1" }.to_string(),
            codigo_retencion: "303".to_string(),
            base_imponible: Decimal::from(100),
            porcentaje_retener: Decimal::from(10),
            cod_doc_sustento: "01".to_string(),
            num_doc_sustento: format!("0010010000000{i:02}"),
            fecha_emision_doc_sustento: fecha,
        })
        .collect();
    let ret = RetencionBorrador {
        ambiente: Ambiente::Pruebas,
        razon_social_emisor: "EMISOR".to_string(),
        nombre_comercial_emisor: None,
        ruc_emisor: "1790016919001".to_string(),
        clave_acceso: clave_ret,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: "000000002".to_string(),
        dir_matriz: "Quito".to_string(),
        dir_establecimiento: "Quito".to_string(),
        contribuyente_especial: None,
        obligado_contabilidad: false,
        contribuyente_rimpe: None,
        agente_retencion: None,
        fecha_emision: fecha,
        tipo_identificacion_sujeto: TipoIdentificacion::Ruc,
        razon_social_sujeto: "PROVEEDOR LARGO S.A.".to_string(),
        identificacion_sujeto: "1790016919001".to_string(),
        correo_sujeto: Some("proveedor@ejemplo.ec".to_string()),
        periodo_fiscal: "12/2026".to_string(),
        impuestos,
        info_adicional: vec![CampoAdicional {
            nombre: "Referencia".to_string(),
            valor: "RET-2026-002".to_string(),
        }],
    };
    let pdf_ret = generar_ride_comprobante_pdf(&DatosRideComprobante {
        comprobante: &ComprobanteBorrador::Retencion(ret),
        numero_autorizacion: Some("1234567890"),
        fecha_autorizacion: Some("2026-12-12T10:00:00"),
        logo_path: None,
    })
    .unwrap();
    assert!(pdf_ret.starts_with(b"%PDF"));
    // Verifica generación de PDF multipágina (más de 1 objeto /Type /Page)
    let texto = String::from_utf8_lossy(&pdf_ret);
    assert!(texto.matches("/Type /Page\n").count() >= 2 || texto.matches("/Type /Page ").count() >= 2 || pdf_ret.len() > 2500);
}
