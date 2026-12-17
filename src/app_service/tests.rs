use super::*;
use crate::domain::{Ambiente, ComprobanteBorrador};
use crate::storage::files::RutasApp;
use crate::storage::models::ConfigSmtp;
use crate::storage::secrets::SECRETO_SMTP_PASSWORD;
use chrono::{Local, NaiveDate};
use openssl::asn1::{Asn1Integer, Asn1Time};
use openssl::bn::BigNum;
use openssl::hash::MessageDigest;
use openssl::pkcs12::Pkcs12;
use openssl::pkey::PKey;
use openssl::rsa::Rsa;
use openssl::x509::{X509, X509NameBuilder};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

fn temp_dir(nombre: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "facturador_app_svc_{nombre}_{}_{}",
        std::process::id(),
        Local::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn crear_p12(path: &std::path::Path, password: &str) {
    let rsa = Rsa::generate(2048).unwrap();
    let pkey = PKey::from_rsa(rsa).unwrap();
    let mut nb = X509NameBuilder::new().unwrap();
    nb.append_entry_by_text("C", "EC").unwrap();
    nb.append_entry_by_text("O", "EMISOR TEST").unwrap();
    nb.append_entry_by_text("CN", "TEST USER").unwrap();
    let name = nb.build();
    let mut b = X509::builder().unwrap();
    b.set_version(2).unwrap();
    let serial = Asn1Integer::from_bn(&BigNum::from_u32(12345).unwrap()).unwrap();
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
    fs::write(path, p12.to_der().unwrap()).unwrap();
}

fn emisor_demo(p12_path: Option<String>) -> ConfigEmisor {
    ConfigEmisor {
        ruc: "1790016919001".to_string(),
        razon_social: "EMISOR DEMO S.A.".to_string(),
        nombre_comercial: Some("DEMO".to_string()),
        dir_matriz: "Quito".to_string(),
        dir_establecimiento: "Quito".to_string(),
        obligado_contabilidad: true,
        contribuyente_especial: None,
        contribuyente_rimpe: None,
        agente_retencion: None,
        logo_path: None,
        p12_path,
        ambiente: Ambiente::Pruebas,
    }
}

fn solicitud_demo() -> SolicitudEmision {
    SolicitudEmision {
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        fecha_emision: NaiveDate::from_ymd_opt(2026, 12, 12).unwrap(),
        tipo_identificacion_comprador: TipoIdentificacion::Cedula,
        razon_social_comprador: "JUAN PEREZ".to_string(),
        identificacion_comprador: "1710034065".to_string(),
        direccion_comprador: Some("Quito".to_string()),
        correo_comprador: Some("cliente@ejemplo.ec".to_string()),
        cliente_id: None,
        guardar_cliente: true,
        forma_pago_codigo: "01".to_string(),
        plazo_dias: 0,
        propina: Decimal::ZERO,
        formas_pago: vec![],
        detalles: vec![DetalleFactura {
            codigo_principal: "P01".to_string(),
            codigo_auxiliar: Some("AUX1".to_string()),
            descripcion: "Servicio técnico".to_string(),
            cantidad: Decimal::ONE,
            precio_unitario: Decimal::from(100),
            descuento: Decimal::ZERO,
            tarifa_iva: TarifaIva::Quince,
        }],
        info_adicional: vec![CampoAdicional {
            nombre: "Nota".to_string(),
            valor: "Gracias".to_string(),
        }],
        algoritmo_firma: AlgoritmoFirma::Sha256,
        enviar_por_correo: true,
    }
}

async fn spawn_mock_smtp(max_conns: usize) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        for _ in 0..max_conns {
            let Ok((sock, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let (r, mut w) = sock.into_split();
                let mut lines = BufReader::new(r).lines();
                let _ = w.write_all(b"220 mock.smtp ESMTP\r\n").await;
                let mut in_data = false;
                while let Ok(Some(line)) = lines.next_line().await {
                    if in_data {
                        if line == "." {
                            in_data = false;
                            let _ = w.write_all(b"250 OK\r\n").await;
                        }
                        continue;
                    }
                    let up = line.to_ascii_uppercase();
                    if up.starts_with("EHLO") || up.starts_with("HELO") {
                        let _ = w.write_all(b"250-mock.smtp\r\n250 AUTH PLAIN LOGIN\r\n").await;
                    } else if up.starts_with("AUTH") {
                        let _ = w.write_all(b"235 OK\r\n").await;
                    } else if up.starts_with("DATA") {
                        in_data = true;
                        let _ = w.write_all(b"354 Data\r\n").await;
                    } else if up.starts_with("QUIT") {
                        let _ = w.write_all(b"221 Bye\r\n").await;
                        break;
                    } else {
                        let _ = w.write_all(b"250 OK\r\n").await;
                    }
                }
            });
        }
    });
    (addr, handle)
}

#[test]
fn cubre_inspeccion_p12_y_reconstruccion_xml() {
    let dir = temp_dir("p12_xml");
    let p12_path = dir.join("cert.p12");
    crear_p12(&p12_path, "secret");

    let info = inspeccionar_p12(p12_path.to_str().unwrap(), "secret").unwrap();
    assert!(info.titular.contains("TEST USER"));
    assert!(info.emisor.contains("EMISOR TEST"));
    assert_eq!(info.serial_decimal, "12345");

    assert!(inspeccionar_p12(dir.join("no.p12").to_str().unwrap(), "secret").is_err());
    assert!(inspeccionar_p12(p12_path.to_str().unwrap(), "mala").is_err());

    // Armar borrador con error
    let mut sol = solicitud_demo();
    sol.establecimiento = "01".to_string();
    assert!(armar_borrador_factura(&emisor_demo(None), &sol, 1).is_err());

    // Mapeos auxiliares y reconstrucción completa de tarifas/tipos ID
    for cod in ["0", "4", "5", "6", "7", "8", "99"] {
        let _ = tarifa_from_codigo_porcentaje(cod);
    }
    for cod in ["04", "05", "06", "07", "08", "99"] {
        let _ = tipo_id_from_codigo(cod);
    }

    let reg = FacturaRegistro {
        id: None,
        tipo_comprobante: TipoComprobante::Factura,
        clave_acceso: "1212202601179001691900110010010000000011234567810".to_string(),
        ambiente: Ambiente::Pruebas,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: "000000001".to_string(),
        fecha_emision: NaiveDate::from_ymd_opt(2026, 12, 12).unwrap(),
        cliente_id: None,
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
        xml_firmado_path: None,
        xml_autorizado_path: None,
        ride_pdf_path: None,
        correo_enviado: false,
        snapshot_json: None,
    };
    assert!(leer_xml_registro(&reg).is_err());

    // Reconstrucción XML con múltiples tarifas IVA, pago con plazo/unidadTiempo y todos los campos
    let xml_multi = r#"<?xml version="1.0" encoding="UTF-8"?>
<factura id="comprobante" version="2.1.0">
  <infoFactura>
<tipoIdentificacionComprador>04</tipoIdentificacionComprador>
<direccionComprador>Guayaquil</direccionComprador>
<pagos><pago><formaPago>19</formaPago><total>100.00</total><plazo>30</plazo><unidadTiempo>meses</unidadTiempo></pago></pagos>
  </infoFactura>
  <detalles>
<detalle><codigoPrincipal>A</codigoPrincipal><descripcion>D0</descripcion><cantidad>1</cantidad><precioUnitario>10</precioUnitario><descuento>0</descuento><impuestos><impuesto><codigoPorcentaje>0</codigoPorcentaje></impuesto></impuestos></detalle>
<detalle><codigoPrincipal>B</codigoPrincipal><descripcion>D5</descripcion><cantidad>1</cantidad><precioUnitario>10</precioUnitario><descuento>0</descuento><impuestos><impuesto><codigoPorcentaje>5</codigoPorcentaje></impuesto></impuestos></detalle>
<detalle><codigoPrincipal>C</codigoPrincipal><descripcion>D6</descripcion><cantidad>1</cantidad><precioUnitario>10</precioUnitario><descuento>0</descuento><impuestos><impuesto><codigoPorcentaje>6</codigoPorcentaje></impuesto></impuestos></detalle>
<detalle><codigoPrincipal>D</codigoPrincipal><descripcion>D7</descripcion><cantidad>1</cantidad><precioUnitario>10</precioUnitario><descuento>0</descuento><impuestos><impuesto><codigoPorcentaje>7</codigoPorcentaje></impuesto></impuestos></detalle>
<detalle><codigoPrincipal>E</codigoPrincipal><descripcion>D8</descripcion><cantidad>1</cantidad><precioUnitario>10</precioUnitario><descuento>0</descuento><impuestos><impuesto><codigoPorcentaje>8</codigoPorcentaje></impuesto></impuestos></detalle>
  </detalles>
  <infoAdicional>
<campoAdicional nombre="correo">x@y.ec</campoAdicional>
<campoAdicional nombre="Obs">Valor</campoAdicional>
  </infoAdicional>
</factura>"#;
    let rec_b = reconstruir_borrador_desde_xml(xml_multi, &emisor_demo(None), &reg).unwrap();
    assert_eq!(rec_b.tipo_identificacion_comprador, TipoIdentificacion::Ruc);
    assert_eq!(rec_b.detalles.len(), 5);
    assert_eq!(rec_b.detalles[1].tarifa_iva, TarifaIva::Cinco);
    assert_eq!(rec_b.detalles[2].tarifa_iva, TarifaIva::NoObjeto);
    assert_eq!(rec_b.detalles[3].tarifa_iva, TarifaIva::Exento);
    assert_eq!(rec_b.detalles[4].tarifa_iva, TarifaIva::Ocho);
    assert_eq!(rec_b.formas_pago[0].plazo, 30);
    assert_eq!(rec_b.correo_comprador.as_deref(), Some("x@y.ec"));
    assert_eq!(rec_b.info_adicional.len(), 1);
    assert!(reconstruir_borrador_desde_xml("<mal", &emisor_demo(None), &reg).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn cubre_flujo_emision_reconsulta_ride_duplicar_y_reenvio() {
    let dir = temp_dir("flujo");
    let p12_path = dir.join("cert.p12");
    crear_p12(&p12_path, "pw123");

    let db = Arc::new(SqliteStorage::abrir(RutasApp::en_directorio(&dir).unwrap()).unwrap());
    let secretos = Arc::new(AlmacenSecretos::solo_en_memoria());

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let soap_addr = listener.local_addr().unwrap();
    let soap_srv = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = vec![0_u8; 16384];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let (status, body) = if req.contains("POST /rec_dev") {
                    (
                        "200 OK",
                        r#"<RespuestaRecepcionComprobante><estado>DEVUELTA</estado><mensajes><mensaje><identificador>43</identificador><mensaje>DEVUELTA</mensaje><informacionAdicional>Detalle</informacionAdicional><tipo>ERROR</tipo></mensaje></mensajes></RespuestaRecepcionComprobante>"#.to_string(),
                    )
                } else if req.contains("POST /rec_ok") {
                    (
                        "200 OK",
                        r#"<RespuestaRecepcionComprobante><estado>RECIBIDA</estado></RespuestaRecepcionComprobante>"#.to_string(),
                    )
                } else if req.contains("POST /auth_no") {
                    (
                        "200 OK",
                        r#"<RespuestaAutorizacionComprobante><autorizacion><estado>NO AUTORIZADO</estado><mensajes><mensaje><identificador>65</identificador><mensaje>FIRMA INVALIDA</mensaje><tipo>ERROR</tipo></mensaje></mensajes></autorizacion></RespuestaAutorizacionComprobante>"#.to_string(),
                    )
                } else if req.contains("POST /auth_ok") {
                    (
                        "200 OK",
                        r#"<RespuestaAutorizacionComprobante><autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>99887766</numeroAutorizacion><fechaAutorizacion>2026-12-12T17:00:00-05:00</fechaAutorizacion></autorizacion></RespuestaAutorizacionComprobante>"#.to_string(),
                    )
                } else {
                    (
                        "200 OK",
                        r#"<RespuestaAutorizacionComprobante><autorizacion><estado>EN PROCESO</estado></autorizacion></RespuestaAutorizacionComprobante>"#.to_string(),
                    )
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: text/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    let cli_dev = ClienteSri::con_endpoints(
        format!("http://{soap_addr}/rec_dev"),
        format!("http://{soap_addr}/auth_ok"),
    )
    .unwrap();

    // Precondiciones faltantes
    assert!(
        emitir_factura_completa_con_cliente(
            Arc::clone(&db),
            Arc::clone(&secretos),
            solicitud_demo(),
            &cli_dev,
            Duration::ZERO,
        )
        .await
        .is_err()
    );
    db.guardar_emisor(&emisor_demo(None)).unwrap();
    assert!(
        emitir_factura_completa_con_cliente(
            Arc::clone(&db),
            Arc::clone(&secretos),
            solicitud_demo(),
            &cli_dev,
            Duration::ZERO,
        )
        .await
        .is_err()
    );
    db.guardar_emisor(&emisor_demo(Some(p12_path.to_string_lossy().to_string())))
        .unwrap();
    assert!(
        emitir_factura_completa_con_cliente(
            Arc::clone(&db),
            Arc::clone(&secretos),
            solicitud_demo(),
            &cli_dev,
            Duration::ZERO,
        )
        .await
        .is_err()
    );
    secretos.guardar(SECRETO_P12_PASSWORD, "pw123").unwrap();

    // 1. Emisión DEVUELTA
    let res_dev = emitir_factura_completa_con_cliente(
        Arc::clone(&db),
        Arc::clone(&secretos),
        solicitud_demo(),
        &cli_dev,
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(res_dev.estado, EstadoFactura::Devuelta);
    assert_eq!(res_dev.mensajes.len(), 1);

    // 2. Emisión RECIBIDA -> NO AUTORIZADO
    let cli_no = ClienteSri::con_endpoints(
        format!("http://{soap_addr}/rec_ok"),
        format!("http://{soap_addr}/auth_no"),
    )
    .unwrap();
    let res_no = emitir_factura_completa_con_cliente(
        Arc::clone(&db),
        Arc::clone(&secretos),
        solicitud_demo(),
        &cli_no,
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(res_no.estado, EstadoFactura::NoAutorizado);

    // 3. Reconsulta de la factura anterior -> AUTORIZADO (usa xml_firmado_path de respaldo)
    let cli_ok = ClienteSri::con_endpoints(
        format!("http://{soap_addr}/rec_ok"),
        format!("http://{soap_addr}/auth_ok"),
    )
    .unwrap();
    let res_re = reconsultar_autorizacion_factura_con_cliente(
        Arc::clone(&db),
        res_no.clave_acceso.clone(),
        &cli_ok,
    )
    .await
    .unwrap();
    assert_eq!(res_re.estado, EstadoFactura::Autorizado);
    assert!(res_re.ride_pdf_path.is_some());

    // 4. Emisión AUTORIZADA sin SMTP configurado -> nota_correo
    let res_aut_sin_smtp = emitir_factura_completa_con_cliente(
        Arc::clone(&db),
        Arc::clone(&secretos),
        solicitud_demo(),
        &cli_ok,
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(res_aut_sin_smtp.estado, EstadoFactura::Autorizado);
    assert!(!res_aut_sin_smtp.correo_enviado);
    assert!(res_aut_sin_smtp.nota_correo.is_some());

    // 5. Emisión AUTORIZADA con SMTP mock activo -> correo_enviado = true
    let (smtp_addr, smtp_srv) = spawn_mock_smtp(2).await;
    db.guardar_smtp(&ConfigSmtp {
        host: smtp_addr.ip().to_string(),
        port: smtp_addr.port(),
        usuario: "u@ejemplo.ec".to_string(),
        remitente_nombre: "Emisor".to_string(),
        remitente_correo: "u@ejemplo.ec".to_string(),
        usar_tls: false,
        habilitado: true,
    })
    .unwrap();
    secretos.guardar(SECRETO_SMTP_PASSWORD, "smtppw").unwrap();

    let res_aut_smtp = emitir_factura_completa_con_cliente(
        Arc::clone(&db),
        Arc::clone(&secretos),
        solicitud_demo(),
        &cli_ok,
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert!(res_aut_smtp.correo_enviado);

    // 6. Reenvío de correo desde historial
    reenviar_factura_email(
        Arc::clone(&db),
        Arc::clone(&secretos),
        res_aut_sin_smtp.clave_acceso.clone(),
        Some("otro@ejemplo.ec".to_string()),
    )
    .await
    .unwrap();

    // 7. Error SMTP al emitir cuando puerto cerrado
    db.guardar_smtp(&ConfigSmtp {
        host: "127.0.0.1".to_string(),
        port: 1,
        usuario: "u@ejemplo.ec".to_string(),
        remitente_nombre: "Emisor".to_string(),
        remitente_correo: "u@ejemplo.ec".to_string(),
        usar_tls: false,
        habilitado: true,
    })
    .unwrap();
    let res_smtp_err = emitir_factura_completa_con_cliente(
        Arc::clone(&db),
        Arc::clone(&secretos),
        solicitud_demo(),
        &cli_ok,
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert!(!res_smtp_err.correo_enviado);
    assert!(res_smtp_err.nota_correo.unwrap().contains("falló envío SMTP"));

    // 8. RIDE desde registro (existente y regenerado al borrar PDF) y duplicación
    let pdf_existente = generar_ride_desde_registro(&db, &res_aut_smtp.clave_acceso).unwrap();
    assert!(pdf_existente.exists());
    fs::remove_file(&pdf_existente).unwrap();
    let pdf_regen = generar_ride_desde_registro(&db, &res_aut_smtp.clave_acceso).unwrap();
    assert!(pdf_regen.exists());

    let (reg_dup, dets_dup, dir_dup, correo_dup) =
        cargar_detalles_para_duplicar(&db, &res_aut_smtp.clave_acceso).unwrap();
    assert_eq!(reg_dup.clave_acceso, res_aut_smtp.clave_acceso);
    assert_eq!(dets_dup.len(), 1);
    assert_eq!(dir_dup.as_deref(), Some("Quito"));
    assert_eq!(correo_dup.as_deref(), Some("cliente@ejemplo.ec"));

    assert!(generar_ride_desde_registro(&db, "inexistente").is_err());
    assert!(cargar_detalles_para_duplicar(&db, "inexistente").is_err());
    assert!(
        reconsultar_autorizacion_factura_con_cliente(
            Arc::clone(&db),
            "inexistente".to_string(),
            &cli_ok
        )
        .await
        .is_err()
    );
    assert!(
        reenviar_factura_email(
            Arc::clone(&db),
            Arc::clone(&secretos),
            "inexistente".to_string(),
            None
        )
        .await
        .is_err()
    );

    // Cubrir wrappers públicos y errores adicionales (emisor/smtp/password/xml faltantes, EN PROCESO y comprobante_xml en reconsulta)
    let db_vacia = Arc::new(SqliteStorage::abrir(RutasApp::en_directorio(dir.join("vacia")).unwrap()).unwrap());
    let sec_vacio = Arc::new(AlmacenSecretos::solo_en_memoria());
    assert!(
        emitir_factura_completa(Arc::clone(&db_vacia), Arc::clone(&sec_vacio), solicitud_demo())
            .await
            .is_err()
    );
    assert!(
        reconsultar_autorizacion_factura(Arc::clone(&db_vacia), "no-existe".to_string())
            .await
            .is_err()
    );

    // Reconsulta EN PROCESO
    let cli_proc = ClienteSri::con_endpoints(
        format!("http://{soap_addr}/rec_ok"),
        format!("http://{soap_addr}/auth_proc"),
    )
    .unwrap();
    let res_proc = reconsultar_autorizacion_factura_con_cliente(
        Arc::clone(&db),
        res_no.clave_acceso.clone(),
        &cli_proc,
    )
    .await
    .unwrap();
    assert_eq!(res_proc.estado, EstadoFactura::Recibida);

    // Reenvío email sin override (usa correo del XML) con SMTP mock y errores de falta de password/destino
    let (smtp_addr2, smtp_srv2) = spawn_mock_smtp(2).await;
    db.guardar_smtp(&ConfigSmtp {
        host: smtp_addr2.ip().to_string(),
        port: smtp_addr2.port(),
        usuario: "u@ejemplo.ec".to_string(),
        remitente_nombre: "Emisor".to_string(),
        remitente_correo: "u@ejemplo.ec".to_string(),
        usar_tls: false,
        habilitado: true,
    })
    .unwrap();
    reenviar_factura_email(
        Arc::clone(&db),
        Arc::clone(&secretos),
        res_aut_smtp.clave_acceso.clone(),
        None,
    )
    .await
    .unwrap();

    // El reenvío manual desde Historial funciona aunque el envío automático esté deshabilitado
    assert!(db.actualizar_smtp_habilitado(false).unwrap());
    reenviar_factura_email(
        Arc::clone(&db),
        Arc::clone(&secretos),
        res_aut_smtp.clave_acceso.clone(),
        None,
    )
    .await
    .unwrap();

    // Error al reenviar sin contraseña SMTP
    secretos.eliminar(SECRETO_SMTP_PASSWORD).unwrap();
    assert!(
        reenviar_factura_email(
            Arc::clone(&db),
            Arc::clone(&secretos),
            res_aut_smtp.clave_acceso.clone(),
            None,
        )
        .await
        .is_err()
    );

    // Error al reenviar cuando factura no tiene correo y override es None
    let mut sol_sin_correo = solicitud_demo();
    sol_sin_correo.correo_comprador = None;
    sol_sin_correo.enviar_por_correo = false;
    let res_sin_correo = emitir_factura_completa_con_cliente(
        Arc::clone(&db),
        Arc::clone(&secretos),
        sol_sin_correo,
        &cli_ok,
        Duration::ZERO,
    )
    .await
    .unwrap();
    secretos.guardar(SECRETO_SMTP_PASSWORD, "pw").unwrap();
    assert!(
        reenviar_factura_email(
            Arc::clone(&db),
            Arc::clone(&secretos),
            res_sin_correo.clave_acceso,
            None,
        )
        .await
        .is_err()
    );

    // Error de punto de emisión inexistente en solicitud
    let mut sol_mal_pto = solicitud_demo();
    sol_mal_pto.establecimiento = "999".to_string();
    assert!(
        emitir_factura_completa_con_cliente(
            Arc::clone(&db),
            Arc::clone(&secretos),
            sol_mal_pto,
            &cli_ok,
            Duration::ZERO,
        )
        .await
        .is_err()
    );

    // Error de .p12 inexistente o clave errónea
    secretos.guardar(SECRETO_P12_PASSWORD, "clave-mala").unwrap();
    assert!(
        emitir_factura_completa_con_cliente(
            Arc::clone(&db),
            Arc::clone(&secretos),
            solicitud_demo(),
            &cli_ok,
            Duration::ZERO,
        )
        .await
        .is_err()
    );

    smtp_srv2.abort();
    soap_srv.abort();
    smtp_srv.abort();
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn protege_secuenciales_en_validaciones_y_permite_reenviar_desde_firmado() {
    let dir = temp_dir("fase1_resiliencia");
    let p12_path = dir.join("cert.p12");
    crear_p12(&p12_path, "pw123");

    let db = Arc::new(SqliteStorage::abrir(RutasApp::en_directorio(&dir).unwrap()).unwrap());
    let secretos = Arc::new(AlmacenSecretos::solo_en_memoria());
    db.guardar_emisor(&emisor_demo(Some(p12_path.to_string_lossy().to_string())))
        .unwrap();
    secretos.guardar(SECRETO_P12_PASSWORD, "pw123").unwrap();
    db.guardar_punto_emision("001", "001", 10).unwrap();

    let cli_cerrado = ClienteSri::con_endpoints(
        "http://127.0.0.1:1/rec",
        "http://127.0.0.1:1/auth",
    )
    .unwrap();

    // 1. Si falla validación (identificación inválida, descuento excesivo, o punto inexistente),
    //    el secuencial NO debe incrementarse ni guardarse el cliente.
    let mut sol_id_mala = solicitud_demo();
    sol_id_mala.identificacion_comprador = "0000000000".to_string();
    assert!(
        emitir_factura_completa_con_cliente(
            Arc::clone(&db),
            Arc::clone(&secretos),
            sol_id_mala,
            &cli_cerrado,
            Duration::ZERO,
        )
        .await
        .is_err()
    );

    let mut sol_desc_malo = solicitud_demo();
    sol_desc_malo.detalles[0].descuento = Decimal::from(500);
    assert!(
        emitir_factura_completa_con_cliente(
            Arc::clone(&db),
            Arc::clone(&secretos),
            sol_desc_malo,
            &cli_cerrado,
            Duration::ZERO,
        )
        .await
        .is_err()
    );

    let pto = db.listar_puntos_emision().unwrap();
    assert_eq!(pto[0].siguiente_secuencial, 10);
    assert!(db.buscar_clientes("").unwrap().is_empty());

    // 2. Si pasa validación pero falla red al enviar al SRI, debe quedar en FIRMADO con mensaje RED
    let res_red = emitir_factura_completa_con_cliente(
        Arc::clone(&db),
        Arc::clone(&secretos),
        solicitud_demo(),
        &cli_cerrado,
        Duration::ZERO,
    )
    .await;
    assert!(matches!(res_red, Err(AppError::Sri(_))));

    let pto_despues = db.listar_puntos_emision().unwrap();
    assert_eq!(pto_despues[0].siguiente_secuencial, 11);

    let facturas = db.buscar_facturas(&Default::default()).unwrap();
    assert_eq!(facturas.len(), 1);
    assert_eq!(facturas[0].estado, EstadoFactura::Firmado);
    assert_eq!(facturas[0].mensajes_sri.len(), 1);
    assert_eq!(facturas[0].mensajes_sri[0].identificador, "RED");

    // 3. Reenviar la factura FIRMADO contra un servidor SOAP disponible -> AUTORIZADO + RIDE
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let soap_addr = listener.local_addr().unwrap();
    let soap_srv = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = vec![0_u8; 16384];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let body = if req.contains("POST /rec") {
                    r#"<RespuestaRecepcionComprobante><estado>RECIBIDA</estado></RespuestaRecepcionComprobante>"#
                } else {
                    r#"<RespuestaAutorizacionComprobante><autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>11223344</numeroAutorizacion><fechaAutorizacion>2026-12-12T17:45:00-05:00</fechaAutorizacion></autorizacion></RespuestaAutorizacionComprobante>"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    let cli_ok = ClienteSri::con_endpoints(
        format!("http://{soap_addr}/rec"),
        format!("http://{soap_addr}/auth"),
    )
    .unwrap();

    let res_reenvio = reenviar_factura_al_sri_con_cliente(
        Arc::clone(&db),
        facturas[0].clave_acceso.clone(),
        &cli_ok,
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(res_reenvio.estado, EstadoFactura::Autorizado);
    assert!(res_reenvio.ride_pdf_path.is_some());

    // Reenviar una factura ya AUTORIZADO debe rechazarse
    assert!(
        reenviar_factura_al_sri_con_cliente(
            Arc::clone(&db),
            facturas[0].clave_acceso.clone(),
            &cli_ok,
            Duration::ZERO,
        )
        .await
        .is_err()
    );

    soap_srv.abort();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cubre_csv_rfc4180_y_codigo_numerico_csprng() {
    let dir = temp_dir("csv_csprng");
    let db = SqliteStorage::abrir(RutasApp::en_directorio(&dir).unwrap()).unwrap();

    // Código numérico seguro de 8 dígitos
    let c1 = codigo_numerico_8_digitos().unwrap();
    let c2 = codigo_numerico_8_digitos().unwrap();
    assert_eq!(c1.len(), 8);
    assert!(c1.bytes().all(|b| b.is_ascii_digit()));
    assert_eq!(c2.len(), 8);
    assert!(c2.bytes().all(|b| b.is_ascii_digit()));

    // CSV clientes con comas y comillas + fila inválida omitida
    let clientes_orig = vec![Cliente {
        id: None,
        tipo_identificacion: TipoIdentificacion::Ruc,
        identificacion: "1790016919001".to_string(),
        razon_social: "IMPORTADORA \"A, B\" & CIA".to_string(),
        direccion: Some("Av. Amazonas, Nro. 100".to_string()),
        telefono: Some("022334455".to_string()),
        correo: Some("ventas@ab.ec".to_string()),
    }];
    let csv_cli = exportar_clientes_csv(&clientes_orig).unwrap();
    let csv_cli_con_error = format!("{csv_cli}05,9999999999,INVALIDO,,,\n");
    let res_cli = importar_clientes_csv(&db, &csv_cli_con_error).unwrap();
    assert_eq!(res_cli.importados, 1);
    assert_eq!(res_cli.omitidos, 1);
    let guardados_cli = db.buscar_clientes("IMPORTADORA").unwrap();
    assert_eq!(guardados_cli.len(), 1);
    assert_eq!(guardados_cli[0].razon_social, "IMPORTADORA \"A, B\" & CIA");
    assert_eq!(
        guardados_cli[0].direccion.as_deref(),
        Some("Av. Amazonas, Nro. 100")
    );

    // CSV productos con comas + fila inválida omitida
    let prods_orig = vec![Producto {
        id: None,
        codigo_principal: "SRV-10".to_string(),
        codigo_auxiliar: None,
        descripcion: "Soporte técnico, mensual (24/7)".to_string(),
        precio_unitario: Decimal::new(15050, 2),
        tarifa_iva: TarifaIva::Quince,
        activo: true,
    }];
    let csv_prod = exportar_productos_csv(&prods_orig).unwrap();
    let csv_prod_con_error = format!("{csv_prod}BAD,Sin precio válido,-5,15\n");
    let res_prod = importar_productos_csv(&db, &csv_prod_con_error).unwrap();
    assert_eq!(res_prod.importados, 1);
    assert_eq!(res_prod.omitidos, 1);
    let guardados_prod = db.buscar_productos("SRV-10").unwrap();
    assert_eq!(guardados_prod.len(), 1);
    assert_eq!(
        guardados_prod[0].descripcion,
        "Soporte técnico, mensual (24/7)"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn app_services_ejecuta_tareas_bloqueantes_en_background() {
    let dir = temp_dir("app_services_async");
    let p12_path = dir.join("cert.p12");
    crear_p12(&p12_path, "secret");

    let db = Arc::new(SqliteStorage::abrir(RutasApp::en_directorio(&dir).unwrap()).unwrap());
    let secretos = Arc::new(AlmacenSecretos::solo_en_memoria());
    let services = AppServices::nuevo(Arc::clone(&db), Arc::clone(&secretos)).unwrap();

    let (info, persisted) = services
        .verificar_y_guardar_p12(
            p12_path.to_string_lossy().to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();
    assert!(info.titular.contains("TEST USER"));
    assert!(!persisted);
    assert_eq!(
        secretos.obtener(SECRETO_P12_PASSWORD).unwrap().as_deref(),
        Some("secret")
    );
    // Si existe emisor previo sin p12_path, verificar_y_guardar_p12 lo persiste en SQLite.
    db.guardar_emisor(&emisor_demo(None)).unwrap();
    services
        .verificar_y_guardar_p12(
            p12_path.to_string_lossy().to_string(),
            "secret".to_string(),
        )
        .await
        .unwrap();
    assert_eq!(
        db.obtener_emisor().unwrap().unwrap().p12_path.as_deref(),
        Some(p12_path.to_string_lossy().as_ref())
    );

    let cli_csv_path = dir.join("clientes.csv");
    fs::write(
        &cli_csv_path,
        "tipo_id,identificacion,razon_social,direccion,telefono,correo\n05,1710034065,JUAN PEREZ,Quito,,juan@ec.com\n",
    )
    .unwrap();
    let res_cli = services
        .importar_clientes_csv_archivo(cli_csv_path)
        .await
        .unwrap();
    assert_eq!(res_cli.importados, 1);

    let prod_csv_path = dir.join("productos.csv");
    fs::write(
        &prod_csv_path,
        "codigo_principal,descripcion,precio_unitario,tarifa_iva\nP1,Servicio,25.00,15\n",
    )
    .unwrap();
    let res_prod = services
        .importar_productos_csv_archivo(prod_csv_path)
        .await
        .unwrap();
    assert_eq!(res_prod.importados, 1);

    assert!(services.generar_ride("inexistente".to_string()).await.is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn emite_nota_credito_y_retencion_con_snapshot_json() {
    let dir = temp_dir("multi_comprobante");
    let p12_path = dir.join("cert.p12");
    crear_p12(&p12_path, "pw123");

    let db = Arc::new(SqliteStorage::abrir(RutasApp::en_directorio(&dir).unwrap()).unwrap());
    let secretos = Arc::new(AlmacenSecretos::solo_en_memoria());
    db.guardar_emisor(&emisor_demo(Some(p12_path.to_string_lossy().to_string())))
        .unwrap();
    secretos.guardar(SECRETO_P12_PASSWORD, "pw123").unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let soap_addr = listener.local_addr().unwrap();
    let soap_srv = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = vec![0_u8; 16384];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let body = if req.contains("POST /rec") {
                    r#"<RespuestaRecepcionComprobante><estado>RECIBIDA</estado></RespuestaRecepcionComprobante>"#
                } else {
                    r#"<RespuestaAutorizacionComprobante><autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>99887766</numeroAutorizacion><fechaAutorizacion>2026-12-12T18:00:00-05:00</fechaAutorizacion></autorizacion></RespuestaAutorizacionComprobante>"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    let cli = ClienteSri::con_endpoints(
        format!("http://{soap_addr}/rec"),
        format!("http://{soap_addr}/auth"),
    )
    .unwrap();

    let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
    // 1. Nota de Crédito (04)
    let res_nc = emitir_comprobante_con_cliente(
        Arc::clone(&db),
        Arc::clone(&secretos),
        SolicitudComprobante::NotaCredito(SolicitudNotaCredito {
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            fecha_emision: fecha,
            tipo_identificacion_comprador: TipoIdentificacion::Cedula,
            razon_social_comprador: "JUAN PEREZ".to_string(),
            identificacion_comprador: "1710034065".to_string(),
            correo_comprador: None,
            cod_doc_modificado: "01".to_string(),
            num_doc_modificado: "001-001-000000001".to_string(),
            fecha_emision_doc_sustento: fecha,
            motivo: "Devolución".to_string(),
            detalles: vec![DetalleFactura {
                codigo_principal: "P01".to_string(),
                codigo_auxiliar: None,
                descripcion: "Servicio devuelto".to_string(),
                cantidad: Decimal::ONE,
                precio_unitario: Decimal::from(50),
                descuento: Decimal::ZERO,
                tarifa_iva: TarifaIva::Quince,
            }],
            info_adicional: vec![],
            algoritmo_firma: AlgoritmoFirma::Sha256,
            enviar_por_correo: false,
        }),
        &cli,
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(res_nc.estado, EstadoFactura::Autorizado);
    assert!(res_nc.ride_pdf_path.is_some());

    // 2. Retención (07) con secuencial independiente 000000001
    let res_ret = emitir_comprobante_con_cliente(
        Arc::clone(&db),
        Arc::clone(&secretos),
        SolicitudComprobante::Retencion(SolicitudRetencion {
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            fecha_emision: fecha,
            tipo_identificacion_sujeto: TipoIdentificacion::Ruc,
            razon_social_sujeto: "PROVEEDOR S.A.".to_string(),
            identificacion_sujeto: "1790016919001".to_string(),
            correo_sujeto: None,
            periodo_fiscal: "12/2026".to_string(),
            impuestos: vec![ImpuestoRetencion {
                codigo: "1".to_string(),
                codigo_retencion: "303".to_string(),
                base_imponible: Decimal::from(100),
                porcentaje_retener: Decimal::from(10),
                cod_doc_sustento: "01".to_string(),
                num_doc_sustento: "001001000000001".to_string(),
                fecha_emision_doc_sustento: fecha,
            }],
            info_adicional: vec![],
            algoritmo_firma: AlgoritmoFirma::Sha256,
            enviar_por_correo: false,
        }),
        &cli,
        Duration::ZERO,
    )
    .await
    .unwrap();
    assert_eq!(res_ret.estado, EstadoFactura::Autorizado);
    assert_eq!(res_ret.numero_factura, "001-001-000000001");

    // Verificar snapshot_json persistido y regeneración de RIDE desde snapshot tras borrar PDF
    let reg_nc = db.obtener_factura_por_clave(&res_nc.clave_acceso).unwrap().unwrap();
    assert_eq!(reg_nc.tipo_comprobante, TipoComprobante::NotaCredito);
    assert!(reg_nc.snapshot_json.is_some());
    fs::remove_file(res_nc.ride_pdf_path.as_deref().unwrap()).unwrap();
    assert!(generar_ride_desde_registro(&db, &res_nc.clave_acceso).unwrap().exists());

    // Verificar duplicación completa de Nota de Crédito y Retención desde snapshot
    let dup_nc = cargar_comprobante_para_duplicar(&db, &res_nc.clave_acceso).unwrap();
    assert!(matches!(dup_nc.comprobante, ComprobanteBorrador::NotaCredito(_)));
    let dup_ret = cargar_comprobante_para_duplicar(&db, &res_ret.clave_acceso).unwrap();
    assert!(matches!(dup_ret.comprobante, ComprobanteBorrador::Retencion(_)));

    soap_srv.abort();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn exportar_todos_catalogos_csv_desde_sqlite() {
    let dir = temp_dir("csv_full");
    let rutas = RutasApp::en_directorio(dir.clone()).unwrap();
    let db = SqliteStorage::abrir(rutas).unwrap();

    for i in 1..=3 {
        db.guardar_cliente(&Cliente {
            id: None,
            tipo_identificacion: TipoIdentificacion::Cedula,
            identificacion: match i {
                1 => "1710034065",
                2 => "1713175071",
                _ => "0926687856",
            }
            .to_string(),
            razon_social: format!("Cliente {i}"),
            direccion: None,
            telefono: None,
            correo: None,
        })
        .unwrap();
        db.guardar_producto(&Producto {
            id: None,
            codigo_principal: format!("P0{i}"),
            codigo_auxiliar: None,
            descripcion: format!("Producto {i}"),
            precio_unitario: Decimal::from(i * 10),
            tarifa_iva: TarifaIva::Quince,
            activo: true,
        })
        .unwrap();
    }

    let csv_cli = exportar_todos_clientes_csv_desde_db(&db).unwrap();
    assert_eq!(csv_cli.lines().count(), 4);
    let csv_prod = exportar_todos_productos_csv_desde_db(&db).unwrap();
    assert_eq!(csv_prod.lines().count(), 4);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reconstruccion_xml_fallback_sin_snapshot_para_los_tres_comprobantes() {
    use crate::sri::clave_acceso::{DatosClaveAcceso, generar_clave_acceso};
    use crate::sri::xml::generar_xml_comprobante;

    let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
    let emisor = emisor_demo(None);

    let clave_fac = generar_clave_acceso(&DatosClaveAcceso {
        fecha_emision: fecha,
        codigo_documento: "01".to_string(),
        ruc_emisor: emisor.ruc.clone(),
        ambiente: Ambiente::Pruebas,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: 10,
        codigo_numerico: "11112222".to_string(),
    })
    .unwrap();
    let fac_comp = ComprobanteBorrador::Factura(FacturaBorrador {
        ambiente: Ambiente::Pruebas,
        razon_social_emisor: emisor.razon_social.clone(),
        nombre_comercial_emisor: None,
        ruc_emisor: emisor.ruc.clone(),
        clave_acceso: clave_fac.clone(),
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: "000000010".to_string(),
        dir_matriz: emisor.dir_matriz.clone(),
        dir_establecimiento: emisor.dir_establecimiento.clone(),
        contribuyente_especial: None,
        obligado_contabilidad: false,
        contribuyente_rimpe: None,
        agente_retencion: None,
        fecha_emision: fecha,
        tipo_identificacion_comprador: TipoIdentificacion::Cedula,
        razon_social_comprador: "JUAN PEREZ".to_string(),
        identificacion_comprador: "1710034065".to_string(),
        direccion_comprador: Some("Quito".to_string()),
        correo_comprador: Some("juan@ejemplo.ec".to_string()),
        propina: Decimal::new(250, 2),
        formas_pago: vec![FormaPago {
            codigo: "19".to_string(),
            total: Some(Decimal::new(11750, 2)),
            plazo: 15,
            unidad_tiempo: "dias".to_string(),
        }],
        detalles: vec![DetalleFactura {
            codigo_principal: "P1".to_string(),
            codigo_auxiliar: None,
            descripcion: "Producto".to_string(),
            cantidad: Decimal::ONE,
            precio_unitario: Decimal::from(100),
            descuento: Decimal::ZERO,
            tarifa_iva: TarifaIva::Quince,
        }],
        info_adicional: vec![CampoAdicional {
            nombre: "Orden".to_string(),
            valor: "OC-7".to_string(),
        }],
    });
    let xml_fac = generar_xml_comprobante(&fac_comp).unwrap();
    let reg_fac = FacturaRegistro {
        id: None,
        tipo_comprobante: TipoComprobante::Factura,
        clave_acceso: clave_fac,
        ambiente: Ambiente::Pruebas,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: "000000010".to_string(),
        fecha_emision: fecha,
        cliente_id: None,
        cliente_identificacion: "1710034065".to_string(),
        cliente_razon_social: "JUAN PEREZ".to_string(),
        total_sin_impuestos: Decimal::from(100),
        total_descuento: Decimal::ZERO,
        total_iva: Decimal::from(15),
        importe_total: Decimal::new(11750, 2),
        estado: EstadoFactura::Autorizado,
        numero_autorizacion: None,
        fecha_autorizacion: None,
        mensajes_sri: vec![],
        xml_sin_firmar_path: None,
        xml_firmado_path: None,
        xml_autorizado_path: None,
        ride_pdf_path: None,
        correo_enviado: false,
        snapshot_json: None,
    };
    match reconstruir_comprobante_desde_registro(&reg_fac, &xml_fac, &emisor).unwrap() {
        ComprobanteBorrador::Factura(f) => {
            assert_eq!(f.propina, Decimal::new(250, 2));
            assert_eq!(f.formas_pago[0].codigo, "19");
            assert_eq!(f.formas_pago[0].total, Some(Decimal::new(11750, 2)));
            assert_eq!(f.info_adicional[0].valor, "OC-7");
        }
        _ => panic!("Se esperaba Factura"),
    }

    // Nota de Crédito sin snapshot_json
    let clave_nc = generar_clave_acceso(&DatosClaveAcceso {
        fecha_emision: fecha,
        codigo_documento: "04".to_string(),
        ruc_emisor: emisor.ruc.clone(),
        ambiente: Ambiente::Pruebas,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: 11,
        codigo_numerico: "33334444".to_string(),
    })
    .unwrap();
    let nc_comp = ComprobanteBorrador::NotaCredito(NotaCreditoBorrador {
        ambiente: Ambiente::Pruebas,
        razon_social_emisor: emisor.razon_social.clone(),
        nombre_comercial_emisor: None,
        ruc_emisor: emisor.ruc.clone(),
        clave_acceso: clave_nc.clone(),
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: "000000011".to_string(),
        dir_matriz: emisor.dir_matriz.clone(),
        dir_establecimiento: emisor.dir_establecimiento.clone(),
        contribuyente_especial: None,
        obligado_contabilidad: false,
        contribuyente_rimpe: None,
        agente_retencion: None,
        fecha_emision: fecha,
        tipo_identificacion_comprador: TipoIdentificacion::Cedula,
        razon_social_comprador: "JUAN PEREZ".to_string(),
        identificacion_comprador: "1710034065".to_string(),
        correo_comprador: Some("nc@ejemplo.ec".to_string()),
        cod_doc_modificado: "01".to_string(),
        num_doc_modificado: "001-001-000000001".to_string(),
        fecha_emision_doc_sustento: fecha,
        motivo: "Devolución total".to_string(),
        detalles: vec![DetalleFactura {
            codigo_principal: "NC1".to_string(),
            codigo_auxiliar: None,
            descripcion: "Ítem NC".to_string(),
            cantidad: Decimal::ONE,
            precio_unitario: Decimal::from(50),
            descuento: Decimal::ZERO,
            tarifa_iva: TarifaIva::Quince,
        }],
        info_adicional: vec![],
    });
    let xml_nc = generar_xml_comprobante(&nc_comp).unwrap();
    let reg_nc = FacturaRegistro {
        tipo_comprobante: TipoComprobante::NotaCredito,
        clave_acceso: clave_nc,
        ..reg_fac.clone()
    };
    match reconstruir_comprobante_desde_registro(&reg_nc, &xml_nc, &emisor).unwrap() {
        ComprobanteBorrador::NotaCredito(nc) => {
            assert_eq!(nc.num_doc_modificado, "001-001-000000001");
            assert_eq!(nc.motivo, "Devolución total");
            assert_eq!(nc.detalles.len(), 1);
            assert_eq!(nc.correo_comprador.as_deref(), Some("nc@ejemplo.ec"));
        }
        _ => panic!("Se esperaba NotaCredito"),
    }

    // Retención sin snapshot_json
    let clave_ret = generar_clave_acceso(&DatosClaveAcceso {
        fecha_emision: fecha,
        codigo_documento: "07".to_string(),
        ruc_emisor: emisor.ruc.clone(),
        ambiente: Ambiente::Pruebas,
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: 12,
        codigo_numerico: "55556666".to_string(),
    })
    .unwrap();
    let ret_comp = ComprobanteBorrador::Retencion(RetencionBorrador {
        ambiente: Ambiente::Pruebas,
        razon_social_emisor: emisor.razon_social.clone(),
        nombre_comercial_emisor: None,
        ruc_emisor: emisor.ruc.clone(),
        clave_acceso: clave_ret.clone(),
        establecimiento: "001".to_string(),
        punto_emision: "001".to_string(),
        secuencial: "000000012".to_string(),
        dir_matriz: emisor.dir_matriz.clone(),
        dir_establecimiento: emisor.dir_establecimiento.clone(),
        contribuyente_especial: None,
        obligado_contabilidad: false,
        contribuyente_rimpe: None,
        agente_retencion: None,
        fecha_emision: fecha,
        tipo_identificacion_sujeto: TipoIdentificacion::Ruc,
        razon_social_sujeto: "PROVEEDOR S.A.".to_string(),
        identificacion_sujeto: "1790016919001".to_string(),
        correo_sujeto: Some("ret@ejemplo.ec".to_string()),
        periodo_fiscal: "12/2026".to_string(),
        impuestos: vec![ImpuestoRetencion {
            codigo: "1".to_string(),
            codigo_retencion: "303".to_string(),
            base_imponible: Decimal::from(200),
            porcentaje_retener: Decimal::from(10),
            cod_doc_sustento: "01".to_string(),
            num_doc_sustento: "001001000000088".to_string(),
            fecha_emision_doc_sustento: fecha,
        }],
        info_adicional: vec![],
    });
    let xml_ret = generar_xml_comprobante(&ret_comp).unwrap();
    let reg_ret = FacturaRegistro {
        tipo_comprobante: TipoComprobante::Retencion,
        clave_acceso: clave_ret,
        cliente_identificacion: "1790016919001".to_string(),
        cliente_razon_social: "PROVEEDOR S.A.".to_string(),
        ..reg_fac
    };
    match reconstruir_comprobante_desde_registro(&reg_ret, &xml_ret, &emisor).unwrap() {
        ComprobanteBorrador::Retencion(r) => {
            assert_eq!(r.periodo_fiscal, "12/2026");
            assert_eq!(r.impuestos.len(), 1);
            assert_eq!(r.impuestos[0].codigo_retencion, "303");
            assert_eq!(r.impuestos[0].num_doc_sustento, "001001000000088");
            assert_eq!(r.correo_sujeto.as_deref(), Some("ret@ejemplo.ec"));
        }
        _ => panic!("Se esperaba Retencion"),
    }
}
