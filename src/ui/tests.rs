use super::*;
use crate::domain::{DetalleFactura, TarifaIva, TipoComprobante, TipoIdentificacion};
use crate::sri::clave_acceso::{DatosClaveAcceso, generar_clave_acceso};
use crate::sri::xml::generar_xml_factura;
use crate::storage::files::RutasApp;
use crate::storage::models::{ConfigEmisor, ConfigSmtp, EstadoFactura, FacturaRegistro};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use openssl::asn1::{Asn1Integer, Asn1Time};
use openssl::bn::BigNum;
use openssl::hash::MessageDigest;
use openssl::pkcs12::Pkcs12;
use openssl::pkey::PKey;
use openssl::rsa::Rsa;
use openssl::x509::{X509, X509NameBuilder};

fn temp_dir(nombre: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "facturador_ui_test_{nombre}_{}_{}",
        std::process::id(),
        chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn crear_p12(path: &std::path::Path, password: &str) {
    let rsa = Rsa::generate(2048).unwrap();
    let pkey = PKey::from_rsa(rsa).unwrap();
    let mut nb = X509NameBuilder::new().unwrap();
    nb.append_entry_by_text("C", "EC").unwrap();
    nb.append_entry_by_text("O", "UI TEST").unwrap();
    nb.append_entry_by_text("CN", "UI USER").unwrap();
    let name = nb.build();
    let mut b = X509::builder().unwrap();
    b.set_version(2).unwrap();
    let serial = Asn1Integer::from_bn(&BigNum::from_u32(777).unwrap()).unwrap();
    b.set_serial_number(&serial).unwrap();
    b.set_subject_name(&name).unwrap();
    b.set_issuer_name(&name).unwrap();
    b.set_pubkey(&pkey).unwrap();
    b.set_not_before(&Asn1Time::days_from_now(0).unwrap()).unwrap();
    b.set_not_after(&Asn1Time::days_from_now(365).unwrap()).unwrap();
    b.sign(&pkey, MessageDigest::sha256()).unwrap();
    let cert = b.build();
    let p12 = Pkcs12::builder()
        .name("test")
        .pkey(&pkey)
        .cert(&cert)
        .build2(password)
        .unwrap();
    std::fs::write(path, p12.to_der().unwrap()).unwrap();
}

#[test]
fn cubre_inicializacion_vistas_atajos_y_flujos_facturador_app() {
    let dir = temp_dir("app");
    let rutas = RutasApp::en_directorio(&dir).unwrap();
    let db = Arc::new(SqliteStorage::abrir(rutas).unwrap());
    let secretos = Arc::new(AlmacenSecretos::solo_en_memoria());

    // 1. App sin configurar -> inicia en Vista::Configuracion
    let app_vacia = FacturadorApp::con_dependencias(Arc::clone(&db), Arc::clone(&secretos));
    assert_eq!(app_vacia.vista_actual, Vista::Configuracion);
    let _ = app_vacia.theme();
    let _ = app_vacia.subscription();
    let _ = app_vacia.view();

    // 2. Configurar emisor, p12, smtp, preferencia y factura previa, luego reabrir
    let p12_path = dir.join("test.p12");
    crear_p12(&p12_path, "secret");
    db.guardar_preferencia("tema_oscuro", "1").unwrap();
    db.guardar_emisor(&ConfigEmisor {
        ruc: "1790016919001".to_string(),
        razon_social: "EMISOR UI S.A.".to_string(),
        nombre_comercial: Some("UI".to_string()),
        dir_matriz: "Quito".to_string(),
        dir_establecimiento: "Quito".to_string(),
        obligado_contabilidad: true,
        contribuyente_especial: None,
        contribuyente_rimpe: None,
        agente_retencion: None,
        logo_path: None,
        p12_path: Some(p12_path.to_string_lossy().to_string()),
        ambiente: Ambiente::Produccion,
    })
    .unwrap();
    db.guardar_smtp(&ConfigSmtp {
        host: "smtp.ejemplo.ec".to_string(),
        port: 587,
        usuario: "u@ejemplo.ec".to_string(),
        remitente_nombre: "UI".to_string(),
        remitente_correo: "u@ejemplo.ec".to_string(),
        usar_tls: true,
        habilitado: true,
    })
    .unwrap();
    secretos.guardar(SECRETO_P12_PASSWORD, "secret").unwrap();
    secretos.guardar(SECRETO_SMTP_PASSWORD, "smtppw").unwrap();

    let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
    let clave = generar_clave_acceso(&DatosClaveAcceso {
        fecha_emision: fecha,
        codigo_documento: "01".to_string(),
        ruc_emisor: "1790016919001".to_string(),
        ambiente: Ambiente::Produccion,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: 1,
        codigo_numerico: "12345678".to_string(),
    })
    .unwrap();
    let xml_str = generar_xml_factura(&crate::domain::FacturaBorrador {
        ambiente: Ambiente::Produccion,
        razon_social_emisor: "EMISOR UI S.A.".to_string(),
        nombre_comercial_emisor: None,
        ruc_emisor: "1790016919001".to_string(),
        clave_acceso: clave.clone(),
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
        tipo_identificacion_comprador: TipoIdentificacion::ConsumidorFinal,
        razon_social_comprador: "CONSUMIDOR FINAL".to_string(),
        identificacion_comprador: "9999999999999".to_string(),
        direccion_comprador: None,
        correo_comprador: None,
        propina: Decimal::ZERO,
        formas_pago: vec![],
        detalles: vec![DetalleFactura {
            codigo_principal: "P1".to_string(),
            codigo_auxiliar: None,
            descripcion: "Item".to_string(),
            cantidad: Decimal::ONE,
            precio_unitario: Decimal::TEN,
            descuento: Decimal::ZERO,
            tarifa_iva: TarifaIva::Quince,
        }],
        info_adicional: vec![],
    })
    .unwrap();
    let xml_path = db
        .rutas
        .guardar_xml_firmado(Ambiente::Produccion, fecha, &clave, &xml_str)
        .unwrap();
    db.crear_factura(&FacturaRegistro {
        id: None,
        tipo_comprobante: TipoComprobante::Factura,
        clave_acceso: clave.clone(),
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
        total_iva: Decimal::new(150, 2),
        importe_total: Decimal::new(1150, 2),
        estado: EstadoFactura::Recibida,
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

    let mut app = FacturadorApp::con_dependencias(Arc::clone(&db), Arc::clone(&secretos));
    assert_eq!(app.vista_actual, Vista::Emitir);
    assert!(app.modo_oscuro);
    assert!(app.config.info_certificado.is_some());

    // Vistas y tema
    for vista in [
        Vista::Emitir,
        Vista::Historial,
        Vista::Catalogos,
        Vista::Configuracion,
    ] {
        let _ = app.update(Message::CambiarVista(vista));
        let _ = app.view();
    }
    let _ = app.update(Message::AlternarTema);
    let _ = app.update(Message::AlternarTema);

    // Atajos de teclado
    let _ = app.update(Message::CambiarVista(Vista::Emitir));
    let _ = app.update(Message::AtajoTeclado(keyboard::Event::KeyPressed {
        key: Key::Character("d".into()),
        modified_key: Key::Character("d".into()),
        physical_key: keyboard::key::Physical::Code(keyboard::key::Code::KeyD),
        location: keyboard::Location::Standard,
        modifiers: keyboard::Modifiers::CTRL,
        text: None,
        repeat: false,
    }));
    let _ = app.update(Message::AtajoTeclado(keyboard::Event::KeyPressed {
        key: Key::Named(keyboard::key::Named::Enter),
        modified_key: Key::Named(keyboard::key::Named::Enter),
        physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Enter),
        location: keyboard::Location::Standard,
        modifiers: keyboard::Modifiers::CTRL,
        text: None,
        repeat: false,
    }));

    // Resultados asíncronos
    let _ = app.update(Message::EmisionTerminada(Ok(ResultadoFlujoEmision {
        clave_acceso: clave.clone(),
        numero_factura: "001-001-000000001".to_string(),
        estado: EstadoFactura::Autorizado,
        mensajes: vec![],
        ride_pdf_path: None,
        correo_enviado: false,
        nota_correo: None,
    })));
    let _ = app.update(Message::EmisionTerminada(Err("fallo".to_string())));
    let _ = app.update(Message::EnvioSriTerminado(Ok(ResultadoFlujoEmision {
        clave_acceso: clave.clone(),
        numero_factura: "001-001-000000001".to_string(),
        estado: EstadoFactura::Autorizado,
        mensajes: vec![],
        ride_pdf_path: None,
        correo_enviado: false,
        nota_correo: None,
    })));
    let _ = app.update(Message::EnvioSriTerminado(Err("fallo".to_string())));
    let _ = app.update(Message::ReconsultaTerminada(Ok(ResultadoFlujoEmision {
        clave_acceso: clave.clone(),
        numero_factura: "001-001-000000001".to_string(),
        estado: EstadoFactura::Autorizado,
        mensajes: vec![],
        ride_pdf_path: None,
        correo_enviado: false,
        nota_correo: None,
    })));
    let _ = app.update(Message::ReconsultaTerminada(Err("fallo".to_string())));
    let _ = app.update(Message::RideGeneradoParaAbrir(Ok(std::path::PathBuf::from(
        "/tmp/no_existe_ride_ui.pdf",
    ))));
    let _ = app.update(Message::RideGeneradoParaAbrir(Err("fallo ride".to_string())));
    let _ = app.update(Message::P12Verificado(Ok((
        InfoCertificado {
            titular: "CN=UI".to_string(),
            emisor: "CN=CA".to_string(),
            serial_decimal: "1".to_string(),
            valido_desde: "2026".to_string(),
            valido_hasta: "2027".to_string(),
        },
        false,
    ))));
    let _ = app.update(Message::P12Verificado(Err("clave mala".to_string())));
    let _ = app.update(Message::ReenvioTerminado(Ok(())));
    let _ = app.update(Message::ReenvioTerminado(Err("fallo".to_string())));
    let _ = app.update(Message::PruebaSmtpTerminada(Ok(true)));
    let _ = app.update(Message::PruebaSmtpTerminada(Ok(false)));
    let _ = app.update(Message::PruebaSmtpTerminada(Err("fallo".to_string())));

    // CSV importar y exportar (mensajes asíncronos + servicio directo)
    let _ = app.update(Message::ClientesCsvImportado(Some(Ok(
        ResumenImportacionCsv {
            importados: 5,
            omitidos: 1,
        },
    ))));
    let _ = app.update(Message::ClientesCsvImportado(Some(Err("err csv".to_string()))));
    let _ = app.update(Message::ClientesCsvImportado(None));
    let _ = app.update(Message::ProductosCsvImportado(Some(Ok(
        ResumenImportacionCsv {
            importados: 4,
            omitidos: 0,
        },
    ))));
    let _ = app.update(Message::ProductosCsvImportado(Some(Err("err csv".to_string()))));
    let _ = app.update(Message::ProductosCsvImportado(None));
    let _ = app.update(Message::CsvExportado(Ok("OK".to_string())));
    let _ = app.update(Message::CsvExportado(Err("Err".to_string())));
    let _ = app.update(Message::NoOp);

    // Emitir mensajes (error y válido)
    let _ = app.update(Message::Emitir(EmitirMessage::RazonSocialChanged(String::new())));
    let _ = app.update(Message::Emitir(EmitirMessage::EmitirFactura));
    let _ = app.update(Message::Emitir(EmitirMessage::UsarConsumidorFinal));
    let _ = app.update(Message::Emitir(EmitirMessage::LineaDescripcionChanged(
        0,
        "Item válido".to_string(),
    )));
    let _ = app.update(Message::Emitir(EmitirMessage::LineaPrecioChanged(
        0,
        "10.00".to_string(),
    )));
    let _ = app.update(Message::Emitir(EmitirMessage::EmitirFactura));
    let _ = app.update(Message::AtajoTeclado(keyboard::Event::KeyReleased {
        key: Key::Character("d".into()),
        modified_key: Key::Character("d".into()),
        physical_key: keyboard::key::Physical::Code(keyboard::key::Code::KeyD),
        location: keyboard::Location::Standard,
        modifiers: keyboard::Modifiers::NONE,
    }));
    let _ = app.update(Message::Emitir(EmitirMessage::AbrirRideResultado(
        "/tmp/no_existe_ride_ui.pdf".to_string(),
    )));
    let _ = app.update(Message::Emitir(EmitirMessage::CopiarClaveResultado(
        clave.clone(),
    )));

    // Historial mensajes
    let _ = app.update(Message::Historial(HistorialMessage::FiltroTextoChanged(
        "CONSUMIDOR".to_string(),
    )));
    let _ = app.update(Message::Historial(HistorialMessage::FiltroTipoChanged(
        crate::ui::historial::OpcionFiltroTipo::Factura,
    )));
    let _ = app.update(Message::Historial(HistorialMessage::FiltroEstadoChanged(
        crate::ui::historial::OpcionFiltroEstado::Todos,
    )));
    let _ = app.update(Message::Historial(HistorialMessage::PaginaSiguiente));
    let _ = app.update(Message::Historial(HistorialMessage::PaginaAnterior));
    let _ = app.update(Message::Historial(HistorialMessage::Refrescar));
    let _ = app.update(Message::Historial(HistorialMessage::AbrirRide(
        "no-existe".to_string(),
    )));
    let _ = app.update(Message::Historial(HistorialMessage::CopiarClave(
        clave.clone(),
    )));
    let _ = app.update(Message::Historial(HistorialMessage::ReenviarSri(
        clave.clone(),
    )));
    let _ = app.update(Message::Historial(HistorialMessage::ReconsultarSri(
        clave.clone(),
    )));
    let _ = app.update(Message::Historial(HistorialMessage::DuplicarFactura(
        clave.clone(),
    )));
    let _ = app.update(Message::Historial(HistorialMessage::DuplicarFactura(
        "no-existe".to_string(),
    )));
    let _ = app.update(Message::Historial(HistorialMessage::ReenviarCorreo(clave)));

    // Catálogos mensajes
    let _ = app.update(Message::Catalogos(CatalogosMessage::GuardarCliente));
    let _ = app.update(Message::Catalogos(CatalogosMessage::ClienteIdentChanged(
        "1710034065".to_string(),
    )));
    let _ = app.update(Message::Catalogos(CatalogosMessage::ClienteRazonChanged(
        "CLI UI".to_string(),
    )));
    let _ = app.update(Message::Catalogos(CatalogosMessage::GuardarCliente));
    if let Some(id) = app.catalogos.clientes.first().and_then(|c| c.id) {
        let _ = app.update(Message::Catalogos(CatalogosMessage::EliminarCliente(id)));
    }
    let _ = app.update(Message::Catalogos(CatalogosMessage::GuardarProducto));
    let _ = app.update(Message::Catalogos(CatalogosMessage::ProdCodigoChanged(
        "PUI".to_string(),
    )));
    let _ = app.update(Message::Catalogos(CatalogosMessage::ProdDescChanged(
        "Prod UI".to_string(),
    )));
    let _ = app.update(Message::Catalogos(CatalogosMessage::ProdPrecioChanged(
        "20.00".to_string(),
    )));
    let _ = app.update(Message::Catalogos(CatalogosMessage::GuardarProducto));
    if let Some(id) = app.catalogos.productos.first().and_then(|p| p.id) {
        let _ = app.update(Message::Catalogos(CatalogosMessage::EliminarProducto(id)));
    }
    let _ = app.update(Message::Catalogos(CatalogosMessage::ExportarClientesCsv));
    let _ = app.update(Message::Catalogos(CatalogosMessage::ImportarClientesCsv));
    let _ = app.update(Message::Catalogos(CatalogosMessage::ExportarProductosCsv));
    let _ = app.update(Message::Catalogos(CatalogosMessage::ImportarProductosCsv));
    let _ = app.update(Message::Catalogos(CatalogosMessage::BuscarClientesChanged(
        "CLI".to_string(),
    )));
    let _ = app.update(Message::Catalogos(CatalogosMessage::PaginaClientesSiguiente));
    let _ = app.update(Message::Catalogos(CatalogosMessage::PaginaClientesAnterior));
    let _ = app.update(Message::Catalogos(CatalogosMessage::BuscarProductosChanged(
        "Prod".to_string(),
    )));
    let _ = app.update(Message::Catalogos(CatalogosMessage::PaginaProductosSiguiente));
    let _ = app.update(Message::Catalogos(CatalogosMessage::PaginaProductosAnterior));
    let _ = app.update(Message::Catalogos(CatalogosMessage::LimpiarFormCliente));

    // Config mensajes
    let _ = app.update(Message::Config(ConfigMessage::SeleccionarLogo));
    let _ = app.update(Message::Config(ConfigMessage::SeleccionarP12));
    let _ = app.update(Message::Config(ConfigMessage::P12Elegido(Some(String::new()))));
    let _ = app.update(Message::Config(ConfigMessage::VerificarYGuardarP12));
    let _ = app.update(Message::Config(ConfigMessage::P12Elegido(Some(
        p12_path.to_string_lossy().to_string(),
    ))));
    let _ = app.update(Message::Config(ConfigMessage::P12PasswordChanged(
        "mala".to_string(),
    )));
    let _ = app.update(Message::Config(ConfigMessage::VerificarYGuardarP12));
    let _ = app.update(Message::Config(ConfigMessage::P12PasswordChanged(
        "secret".to_string(),
    )));
    let _ = app.update(Message::Config(ConfigMessage::VerificarYGuardarP12));

    let _ = app.update(Message::Config(ConfigMessage::EstablecimientoChanged(
        "01".to_string(),
    )));
    let _ = app.update(Message::Config(ConfigMessage::GuardarEmisor));
    let _ = app.update(Message::Config(ConfigMessage::EstablecimientoChanged(
        "001".to_string(),
    )));
    let _ = app.update(Message::Config(ConfigMessage::GuardarEmisor));
    let _ = app.update(Message::Config(ConfigMessage::RucChanged("mal".to_string())));
    let _ = app.update(Message::Config(ConfigMessage::GuardarEmisor));

    let _ = app.update(Message::Config(ConfigMessage::SmtpPortChanged("mal".to_string())));
    let _ = app.update(Message::Config(ConfigMessage::GuardarSmtp));
    let _ = app.update(Message::Config(ConfigMessage::ProbarSmtp));
    let _ = app.update(Message::Config(ConfigMessage::SmtpPortChanged("587".to_string())));
    let _ = app.update(Message::Config(ConfigMessage::GuardarSmtp));
    let _ = app.update(Message::Config(ConfigMessage::ProbarSmtp));
    let _ = app.update(Message::Config(ConfigMessage::CopiarRutaLog));

    // MCP configuración y eventos en vivo
    let _ = app.update(Message::Config(ConfigMessage::McpPuertoChanged("80".to_string())));
    let _ = app.update(Message::Config(ConfigMessage::GuardarMcp));
    assert!(app.config.mensaje_error.is_some());
    let _ = app.update(Message::Config(ConfigMessage::McpPuertoChanged("9876".to_string())));
    let _ = app.update(Message::Config(ConfigMessage::GuardarMcp));
    assert_eq!(app.mcp_puerto_activo, 9876);
    let _ = app.update(Message::Config(ConfigMessage::CopiarConfigMcpHttp));
    let _ = app.update(Message::Config(ConfigMessage::CopiarConfigMcpStdio));
    let _ = app.update(Message::Config(ConfigMessage::McpHabilitadoToggled(false)));
    assert!(!app.mcp_activo);
    let _ = app.update(Message::Config(ConfigMessage::McpHabilitadoToggled(true)));
    assert!(app.mcp_activo);

    let _ = app.update(Message::McpEvento(McpUiEvent::ServidorIniciado { puerto: 9876 }));
    let _ = app.update(Message::McpEvento(McpUiEvent::ErrorServidor("puerto ocupado".to_string())));
    let _ = app.update(Message::McpEvento(McpUiEvent::CatalogoActualizado {
        descripcion: "Cliente cargado".to_string(),
    }));
    let _ = app.update(Message::McpEvento(McpUiEvent::BorradorPrecargado(Box::new(
        crate::mcp::BorradorPrecargado {
            origen: "MCP".to_string(),
            creado_en: "2026-12-14T19:00:00-05:00".to_string(),
            nota_agente: Some("Prueba UI".to_string()),
            comprobante: crate::mcp::DatosBorradorPrecargado::Factura(
                crate::mcp::BorradorFacturaPrecargada {
                    establecimiento: "001".to_string(),
                    punto_emision: "001".to_string(),
                    tipo_identificacion: TipoIdentificacion::ConsumidorFinal,
                    identificacion: "9999999999999".to_string(),
                    razon_social: "CONSUMIDOR FINAL".to_string(),
                    direccion: None,
                    correo: None,
                    guardar_en_catalogo: false,
                    propina: Decimal::ZERO,
                    formas_pago: vec![],
                    detalles: vec![DetalleFactura {
                        codigo_principal: "MCP-1".to_string(),
                        codigo_auxiliar: None,
                        descripcion: "Item MCP".to_string(),
                        cantidad: Decimal::ONE,
                        precio_unitario: Decimal::TEN,
                        descuento: Decimal::ZERO,
                        tarifa_iva: TarifaIva::Quince,
                    }],
                    info_adicional: vec![],
                },
            ),
        },
    ))));
    assert_eq!(app.vista_actual, Vista::Emitir);
    assert_eq!(app.emitir.lineas[0].codigo_principal, "MCP-1");
    let _ = app.update(Message::McpEvento(McpUiEvent::LimpiarBorrador { nota: None }));

    let _ = std::fs::remove_dir_all(&dir);
}
