use super::*;
use crate::storage::secrets::{AlmacenSecretos, SECRETO_P12_PASSWORD};

fn temp_dir(nombre: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "facturador_test_{nombre}_{}_{}",
        std::process::id(),
        Local::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn sqlite_emisor_secuenciales_catalogos_y_facturas() {
    let dir = temp_dir("sqlite");
    let rutas = RutasApp::en_directorio(&dir).unwrap();
    let db = SqliteStorage::abrir(rutas).unwrap();

    // 1. Emisor, preferencias y SMTP
    db.guardar_preferencia("tema_oscuro", "1").unwrap();
    assert_eq!(db.obtener_preferencia("tema_oscuro").unwrap().as_deref(), Some("1"));

    let emisor = ConfigEmisor {
        ruc: "1790016919001".to_string(),
        razon_social: "EMPRESA PRUEBA S.A.".to_string(),
        nombre_comercial: Some("PRUEBA".to_string()),
        dir_matriz: "Quito".to_string(),
        dir_establecimiento: "Quito".to_string(),
        obligado_contabilidad: true,
        contribuyente_especial: None,
        contribuyente_rimpe: None,
        agente_retencion: None,
        logo_path: None,
        p12_path: Some("/tmp/firma.p12".to_string()),
        ambiente: Ambiente::Pruebas,
    };
    db.guardar_emisor(&emisor).unwrap();
    assert_eq!(db.obtener_emisor().unwrap().as_ref(), Some(&emisor));

    // 2. Secuenciales atómicos
    assert_eq!(db.reservar_siguiente_secuencial("001", "001").unwrap(), 1);
    assert_eq!(db.reservar_siguiente_secuencial("001", "001").unwrap(), 2);
    db.guardar_punto_emision("001", "001", 50).unwrap();
    assert_eq!(db.reservar_siguiente_secuencial("001", "001").unwrap(), 50);
    assert_eq!(db.reservar_siguiente_secuencial("001", "001").unwrap(), 51);

    // 3. Clientes y productos (upsert + búsqueda)
    let cli_id = db
        .guardar_cliente(&Cliente {
            id: None,
            tipo_identificacion: TipoIdentificacion::Cedula,
            identificacion: "1710034065".to_string(),
            razon_social: "JUAN PEREZ".to_string(),
            direccion: Some("Quito".to_string()),
            telefono: None,
            correo: Some("juan@ejemplo.ec".to_string()),
        })
        .unwrap();
    assert_eq!(db.buscar_clientes("PEREZ").unwrap().len(), 1);

    db.guardar_producto(&Producto {
        id: None,
        codigo_principal: "SERV-01".to_string(),
        codigo_auxiliar: None,
        descripcion: "Consultoría de software".to_string(),
        precio_unitario: Decimal::new(10000, 2),
        tarifa_iva: TarifaIva::Quince,
        activo: true,
    })
    .unwrap();
    assert_eq!(db.buscar_productos("software").unwrap().len(), 1);

    // 4. Factura y archivos organizados YYYY/MM
    let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
    let clave = "1212202601179001691900110010010000000501234567810";
    let xml_path = db
        .rutas
        .guardar_xml_firmado(Ambiente::Pruebas, fecha, clave, "<factura/>")
        .unwrap();
    assert!(xml_path.to_string_lossy().contains("pruebas/2026/12"));

    db.crear_factura(&FacturaRegistro {
        id: None,
        tipo_comprobante: TipoComprobante::Factura,
        clave_acceso: clave.to_string(),
        ambiente: Ambiente::Pruebas,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: "000000050".to_string(),
        fecha_emision: fecha,
        cliente_id: Some(cli_id),
        cliente_identificacion: "1710034065".to_string(),
        cliente_razon_social: "JUAN PEREZ".to_string(),
        total_sin_impuestos: Decimal::from(100),
        total_descuento: Decimal::ZERO,
        total_iva: Decimal::from(15),
        importe_total: Decimal::from(115),
        estado: EstadoFactura::Firmado,
        numero_autorizacion: None,
        fecha_autorizacion: None,
        mensajes_sri: vec![],
        xml_sin_firmar_path: None,
        xml_firmado_path: Some(xml_path.to_string_lossy().to_string()),
        xml_autorizado_path: None,
        ride_pdf_path: None,
        correo_enviado: false,
        snapshot_json: None,
    })
    .unwrap();

    db.actualizar_estado_factura(
        clave,
        EstadoFactura::Autorizado,
        Some(clave),
        Some("2026-12-12T16:20:00-05:00"),
        &[MensajeSriGuardado {
            identificador: "0".to_string(),
            mensaje: "OK".to_string(),
            informacion_adicional: None,
            tipo: "INFO".to_string(),
        }],
    )
    .unwrap();

    let encontradas = db
        .buscar_facturas(&FiltroFacturas {
            estado: Some(EstadoFactura::Autorizado),
            texto: Some("PEREZ".to_string()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(encontradas.len(), 1);
    assert_eq!(encontradas[0].estado, EstadoFactura::Autorizado);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn almacen_secretos_en_memoria_funciona() {
    let sec = AlmacenSecretos::solo_en_memoria();
    assert_eq!(sec.obtener(SECRETO_P12_PASSWORD).unwrap(), None);
    sec.guardar(SECRETO_P12_PASSWORD, "mi-clave").unwrap();
    assert_eq!(
        sec.obtener(SECRETO_P12_PASSWORD).unwrap().as_deref(),
        Some("mi-clave")
    );
    sec.eliminar(SECRETO_P12_PASSWORD).unwrap();
    assert_eq!(sec.obtener(SECRETO_P12_PASSWORD).unwrap(), None);
}

#[test]
fn cubre_filtros_eliminacion_archivos_smtp_y_errores_storage() {
    let dir = temp_dir("completo");
    let rutas = RutasApp::en_directorio(&dir).unwrap();
    assert!(rutas.db_path().ends_with("facturador.sqlite3"));
    assert!(RutasApp::sistema().is_ok());

    let db = SqliteStorage::abrir(rutas).unwrap();
    assert!(db.obtener_emisor().unwrap().is_none());
    assert!(db.obtener_smtp().unwrap().is_none());
    assert!(db.obtener_preferencia("inexistente").unwrap().is_none());
    assert!(!db.listar_puntos_emision().unwrap().is_empty());

    // Emisor en Producción + SMTP
    let emisor_prod = ConfigEmisor {
        ruc: "1790016919001".to_string(),
        razon_social: "PROD S.A.".to_string(),
        nombre_comercial: None,
        dir_matriz: "Quito".to_string(),
        dir_establecimiento: "Quito".to_string(),
        obligado_contabilidad: false,
        contribuyente_especial: Some("55".to_string()),
        contribuyente_rimpe: None,
        agente_retencion: None,
        logo_path: None,
        p12_path: None,
        ambiente: Ambiente::Produccion,
    };
    db.guardar_emisor(&emisor_prod).unwrap();
    assert_eq!(db.obtener_emisor().unwrap().as_ref(), Some(&emisor_prod));

    let smtp = ConfigSmtp {
        host: "smtp.ejemplo.ec".to_string(),
        port: 587,
        usuario: "u@ejemplo.ec".to_string(),
        remitente_nombre: "Prod".to_string(),
        remitente_correo: "u@ejemplo.ec".to_string(),
        usar_tls: true,
        habilitado: true,
    };
    db.guardar_smtp(&smtp).unwrap();
    assert_eq!(db.obtener_smtp().unwrap().as_ref(), Some(&smtp));

    // Punto de emisión inexistente -> error
    assert!(matches!(
        db.reservar_siguiente_secuencial("999", "999"),
        Err(StorageError::PuntoEmisionNoEncontrado(_, _))
    ));

    // Todos los tipos de ID y tarifas + eliminar cliente/producto
    for (i, tipo) in [
        TipoIdentificacion::Ruc,
        TipoIdentificacion::Cedula,
        TipoIdentificacion::Pasaporte,
        TipoIdentificacion::ConsumidorFinal,
        TipoIdentificacion::IdentificacionExterior,
    ]
    .into_iter()
    .enumerate()
    {
        let id = db
            .guardar_cliente(&Cliente {
                id: None,
                tipo_identificacion: tipo,
                identificacion: format!("ID-{i:04}"),
                razon_social: format!("Cliente {i}"),
                direccion: None,
                telefono: None,
                correo: None,
            })
            .unwrap();
        if i == 0 {
            db.eliminar_cliente(id).unwrap();
        }
    }
    assert_eq!(db.buscar_clientes("").unwrap().len(), 4);

    for (i, tarifa) in [
        TarifaIva::Cero,
        TarifaIva::Cinco,
        TarifaIva::Ocho,
        TarifaIva::Quince,
        TarifaIva::NoObjeto,
        TarifaIva::Exento,
    ]
    .into_iter()
    .enumerate()
    {
        let id = db
            .guardar_producto(&Producto {
                id: None,
                codigo_principal: format!("COD-{i}"),
                codigo_auxiliar: Some(format!("AUX-{i}")),
                descripcion: format!("Prod {i}"),
                precio_unitario: Decimal::from(10 + i as i64),
                tarifa_iva: tarifa,
                activo: true,
            })
            .unwrap();
        if i == 0 {
            db.eliminar_producto(id).unwrap();
        }
    }
    assert_eq!(db.buscar_productos("").unwrap().len(), 5);

    // Guardar archivos en Producción + factura + filtros completos
    let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
    let clave = "1212202601179001691900120010010000000011234567810";
    let xml_sf = db
        .rutas
        .guardar_xml_sin_firmar(Ambiente::Produccion, fecha, clave, "<f/>")
        .unwrap();
    let xml_aut = db
        .rutas
        .guardar_xml_autorizado(Ambiente::Produccion, fecha, clave, "<f/>")
        .unwrap();
    let ride_p = db
        .rutas
        .ruta_ride_pdf(Ambiente::Produccion, fecha, clave)
        .unwrap();
    assert!(xml_sf.to_string_lossy().contains("produccion/2026/12"));

    db.crear_factura(&FacturaRegistro {
        id: None,
        tipo_comprobante: TipoComprobante::Factura,
        clave_acceso: clave.to_string(),
        ambiente: Ambiente::Produccion,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: "000000001".to_string(),
        fecha_emision: fecha,
        cliente_id: None,
        cliente_identificacion: "9999999999999".to_string(),
        cliente_razon_social: "CONSUMIDOR FINAL".to_string(),
        total_sin_impuestos: Decimal::TEN,
        total_descuento: Decimal::ZERO,
        total_iva: Decimal::ZERO,
        importe_total: Decimal::TEN,
        estado: EstadoFactura::Borrador,
        numero_autorizacion: None,
        fecha_autorizacion: None,
        mensajes_sri: vec![],
        xml_sin_firmar_path: Some(xml_sf.to_string_lossy().to_string()),
        xml_firmado_path: None,
        xml_autorizado_path: None,
        ride_pdf_path: None,
        correo_enviado: false,
        snapshot_json: Some("{\"tipo\":\"demo\"}".to_string()),
    })
    .unwrap();

    db.actualizar_archivos_factura(
        clave,
        None,
        Some(&xml_aut.to_string_lossy()),
        Some(&ride_p.to_string_lossy()),
    )
    .unwrap();
    db.marcar_correo_enviado(clave, true).unwrap();

    let rec = db.obtener_factura_por_clave(clave).unwrap().unwrap();
    assert!(rec.correo_enviado);
    assert!(db.obtener_factura_por_clave("no-existe").unwrap().is_none());

    let filtradas = db
        .buscar_facturas(&FiltroFacturas {
            texto: Some("CONSUMIDOR".to_string()),
            tipo_comprobante: Some(TipoComprobante::Factura),
            estado: Some(EstadoFactura::Borrador),
            ambiente: Some(Ambiente::Produccion),
            fecha_desde: Some(fecha),
            fecha_hasta: Some(fecha),
            limite: Some(10),
            offset: Some(0),
        })
        .unwrap();
    assert_eq!(filtradas.len(), 1);

    // Estados de factura en models.rs
    for (est, s) in [
        (EstadoFactura::Borrador, "BORRADOR"),
        (EstadoFactura::Firmado, "FIRMADO"),
        (EstadoFactura::Recibida, "RECIBIDA"),
        (EstadoFactura::Devuelta, "DEVUELTA"),
        (EstadoFactura::Autorizado, "AUTORIZADO"),
        (EstadoFactura::NoAutorizado, "NO_AUTORIZADO"),
    ] {
        assert_eq!(est.as_str(), s);
        assert_eq!(EstadoFactura::from_db(s), Some(est));
    }
    assert_eq!(EstadoFactura::from_db("DESCONOCIDO"), None);

    // Helpers de parseo/conversión de errores
    assert!(ambiente_from_db("invalido").is_err());
    assert!(tipo_id_from_codigo("99").is_err());
    assert!(tarifa_from_db("X").is_err());
    assert!(parse_decimal("abc").is_err());
    assert!(parse_fecha("2026-99-99").is_err());

    // AlmacenSecretos::nuevo() con lectura/escritura/eliminación segura
    let sec_sys = AlmacenSecretos::nuevo();
    let _ = sec_sys.guardar("facturador_test_key", "val");
    let _ = sec_sys.obtener("facturador_test_key");
    let _ = sec_sys.eliminar("facturador_test_key");

    // Reabrir misma DB para cubrir ruta cuando user_version ya es 3
    drop(db);
    let db2 = SqliteStorage::abrir(RutasApp::en_directorio(&dir).unwrap()).unwrap();
    assert!(db2.obtener_emisor().unwrap().is_some());

    // Paginación y secuenciales por tipo de comprobante
    db2.guardar_punto_emision_completo("002", "001", 5, 10, 20)
        .unwrap();
    assert_eq!(
        db2.reservar_siguiente_secuencial_tipo("002", "001", TipoComprobante::Factura)
            .unwrap(),
        5
    );
    assert_eq!(
        db2.reservar_siguiente_secuencial_tipo("002", "001", TipoComprobante::NotaCredito)
            .unwrap(),
        10
    );
    assert_eq!(
        db2.reservar_siguiente_secuencial_tipo("002", "001", TipoComprobante::Retencion)
            .unwrap(),
        20
    );

    let (p1_cli, tot_cli) = db2.buscar_clientes_paginado("", 2, 0).unwrap();
    assert_eq!(tot_cli, 4);
    assert_eq!(p1_cli.len(), 2);
    let (p2_cli, _) = db2.buscar_clientes_paginado("", 2, 2).unwrap();
    assert_eq!(p2_cli.len(), 2);

    let (p1_prod, tot_prod) = db2.buscar_productos_paginado("", 3, 0).unwrap();
    assert_eq!(tot_prod, 5);
    assert_eq!(p1_prod.len(), 3);

    let _ = std::fs::remove_dir_all(&dir);
}
