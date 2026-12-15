use super::*;
use crate::domain::{Ambiente, TarifaIva, TipoComprobante, TipoIdentificacion};
use crate::storage::SqliteStorage;
use crate::storage::files::RutasApp;
use crate::storage::models::{ConfigEmisor, ConfigSmtp};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

fn temp_db(nombre: &str) -> Arc<SqliteStorage> {
    let dir = std::env::temp_dir().join(format!(
        "facturador_mcp_test_{nombre}_{}_{}",
        std::process::id(),
        chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let rutas = RutasApp::en_directorio(&dir).unwrap();
    Arc::new(SqliteStorage::abrir(rutas).unwrap())
}

#[test]
fn protocolo_seguridad_y_herramientas_solo_precarga() {
    let db = temp_db("seguridad");
    // Guardar datos sensibles en emisor y SMTP para verificar que MCP NUNCA los expone
    db.guardar_emisor(&ConfigEmisor {
        ruc: "1790016919001".to_string(),
        razon_social: "EMPRESA TEST S.A.".to_string(),
        nombre_comercial: Some("TEST".to_string()),
        dir_matriz: "Quito".to_string(),
        dir_establecimiento: "Quito".to_string(),
        obligado_contabilidad: true,
        contribuyente_especial: None,
        contribuyente_rimpe: None,
        agente_retencion: None,
        logo_path: Some("/secreto/logo.png".to_string()),
        p12_path: Some("/secreto/firma.p12".to_string()),
        ambiente: Ambiente::Produccion,
    })
    .unwrap();
    db.guardar_smtp(&ConfigSmtp {
        host: "smtp.secreto.ec".to_string(),
        port: 587,
        usuario: "user@secreto.ec".to_string(),
        remitente_nombre: "Sec".to_string(),
        remitente_correo: "user@secreto.ec".to_string(),
        usar_tls: true,
        habilitado: true,
    })
    .unwrap();

    let handler = McpHandler::sin_ui(Arc::clone(&db));

    // 1. Initialize
    let init = handler
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-03-26" }
        }))
        .unwrap();
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(init["result"]["serverInfo"]["name"], MCP_SERVER_NAME);

    // Notificación sin id no devuelve respuesta
    assert!(
        handler
            .handle_value(json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }))
            .is_none()
    );

    // 2. Verificar que tools/list NO contenga herramientas de firma o envío
    let tools_resp = handler
        .handle_value(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
        .unwrap();
    let tools = tools_resp["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), 9);
    for forbidden in ["firmar", "emitir", "enviar", "autorizar", "sri", "smtp", "p12"] {
        assert!(
            !names.iter().any(|n| n.contains(forbidden)),
            "No debe existir herramienta con '{forbidden}': {names:?}"
        );
    }

    // 3. Intentar invocar herramientas prohibidas debe ser rechazado con error -32601
    for tool in ["firmar_xml", "emitir_factura", "enviar_sri", "enviar_correo"] {
        let err_resp = handler
            .handle_value(json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": tool, "arguments": {} }
            }))
            .unwrap();
        assert_eq!(err_resp["error"]["code"], -32601);
    }

    // 4. obtener_estado_borrador no expone p12_path ni smtp
    let estado_resp = handler
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "obtener_estado_borrador", "arguments": {} }
        }))
        .unwrap();
    let text = estado_resp["result"]["content"][0]["text"].as_str().unwrap();
    assert!(!text.contains("/secreto/firma.p12"));
    assert!(!text.contains("smtp.secreto.ec"));
    let parsed: Value = serde_json::from_str(text).unwrap();
    assert_eq!(parsed["politica_seguridad"]["modo"], "SOLO_PRECARGA");
    assert_eq!(parsed["politica_seguridad"]["permite_firmar_documentos"], false);
    assert_eq!(parsed["politica_seguridad"]["permite_enviar_sri_pruebas"], false);
    assert_eq!(parsed["politica_seguridad"]["permite_enviar_sri_produccion"], false);
    assert_eq!(parsed["politica_seguridad"]["permite_enviar_correo"], false);
}

#[test]
fn precarga_catalogos_y_borradores_y_valida_datos() {
    let db = temp_db("precarga");
    let (tx, mut rx) = mpsc::unbounded_channel();
    let handler = McpHandler::con_ui(Arc::clone(&db), tx);

    // 1. Pre-cargar cliente y producto
    let cli_resp = handler
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "precargar_cliente",
                "arguments": {
                    "tipo_identificacion": "cedula",
                    "identificacion": "1710034065",
                    "razon_social": "JUAN PEREZ",
                    "correo": "juan@ejemplo.ec"
                }
            }
        }))
        .unwrap();
    assert_eq!(cli_resp["result"]["isError"], false);
    assert!(matches!(
        rx.try_recv().unwrap(),
        McpUiEvent::CatalogoActualizado { .. }
    ));

    let prod_resp = handler
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "precargar_producto",
                "arguments": {
                    "codigo_principal": "CONS-01",
                    "descripcion": "Consultoría técnica",
                    "precio_unitario": 100.0,
                    "tarifa_iva": "15%"
                }
            }
        }))
        .unwrap();
    assert_eq!(prod_resp["result"]["isError"], false);
    assert!(matches!(
        rx.try_recv().unwrap(),
        McpUiEvent::CatalogoActualizado { .. }
    ));

    // Buscar en catálogos
    let buscar_c = handler
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": { "name": "buscar_clientes", "arguments": { "consulta": "JUAN" } }
        }))
        .unwrap();
    assert!(buscar_c["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("1710034065"));

    let buscar_p = handler
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "tools/call",
            "params": { "name": "buscar_productos", "arguments": { "consulta": "CONS" } }
        }))
        .unwrap();
    assert!(buscar_p["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Consultoría técnica"));

    // 2. Pre-cargar Factura (sin consumir secuencial)
    let seq_antes = db.listar_puntos_emision().unwrap()[0].siguiente_secuencial;
    let fac_resp = handler
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "tools/call",
            "params": {
                "name": "precargar_factura",
                "arguments": {
                    "comprador": {
                        "tipo_identificacion": "05",
                        "identificacion": "1710034065",
                        "razon_social": "JUAN PEREZ",
                        "direccion": "Av. Amazonas",
                        "correo": "juan@ejemplo.ec"
                    },
                    "detalles": [{
                        "codigo_principal": "CONS-01",
                        "descripcion": "Consultoría técnica",
                        "cantidad": 2,
                        "precio_unitario": "50.00",
                        "descuento": "10.00",
                        "tarifa_iva": "15"
                    }],
                    "formas_pago": [{ "codigo": "20", "monto": "103.50", "plazo_dias": 15 }],
                    "info_adicional": [{ "nombre": "Contrato", "valor": "C-2026" }],
                    "nota_agente": "Orden #42"
                }
            }
        }))
        .unwrap();
    assert_eq!(fac_resp["result"]["isError"], false);
    let fac_text = fac_resp["result"]["content"][0]["text"].as_str().unwrap();
    let fac_json: Value = serde_json::from_str(fac_text).unwrap();
    assert_eq!(fac_json["estado"], "PRECARGADO_EN_BORRADOR");
    assert_eq!(fac_json["firmado"], false);
    assert_eq!(fac_json["enviado_sri"], false);
    assert_eq!(fac_json["resumen_calculado"]["importe_total"], "103.50");

    let seq_despues = db.listar_puntos_emision().unwrap()[0].siguiente_secuencial;
    assert_eq!(seq_antes, seq_despues, "MCP no debe consumir secuenciales");

    match rx.try_recv().unwrap() {
        McpUiEvent::BorradorPrecargado(b) => {
            assert_eq!(b.tipo(), TipoComprobante::Factura);
            assert_eq!(b.nota_agente.as_deref(), Some("Orden #42"));
            if let DatosBorradorPrecargado::Factura(f) = b.comprobante {
                assert_eq!(f.tipo_identificacion, TipoIdentificacion::Cedula);
                assert_eq!(f.detalles[0].tarifa_iva, TarifaIva::Quince);
            } else {
                panic!("Esperaba Factura");
            }
        }
        other => panic!("Evento inesperado: {other:?}"),
    }

    // 3. Pre-cargar Nota de Crédito (normalizando 15 dígitos)
    let nc_resp = handler
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 15,
            "method": "tools/call",
            "params": {
                "name": "precargar_nota_credito",
                "arguments": {
                    "comprador": {
                        "tipo_identificacion": "ruc",
                        "identificacion": "1790016919001",
                        "razon_social": "CLIENTE RUC S.A."
                    },
                    "num_doc_modificado": "001001000000009",
                    "fecha_emision_doc_sustento": "2026-12-01",
                    "motivo": "Devolución",
                    "detalles": [{ "descripcion": "Item", "cantidad": 1, "precio_unitario": 10 }]
                }
            }
        }))
        .unwrap();
    assert_eq!(nc_resp["result"]["isError"], false);
    assert!(nc_resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("001-001-000000009"));
    assert!(matches!(
        rx.try_recv().unwrap(),
        McpUiEvent::BorradorPrecargado(_)
    ));

    // 4. Pre-cargar Retención (normalizando guiones -> 15 dígitos)
    let ret_resp = handler
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 16,
            "method": "tools/call",
            "params": {
                "name": "precargar_retencion",
                "arguments": {
                    "sujeto_retenido": {
                        "tipo_identificacion": "ruc",
                        "identificacion": "1790016919001",
                        "razon_social": "PROVEEDOR S.A."
                    },
                    "periodo_fiscal": "12/2026",
                    "impuestos": [{
                        "codigo": "1",
                        "codigo_retencion": "303",
                        "base_imponible": "200.00",
                        "porcentaje_retener": "10",
                        "num_doc_sustento": "001-001-000000005",
                        "fecha_emision_doc_sustento": "2026-12-10"
                    }]
                }
            }
        }))
        .unwrap();
    assert_eq!(ret_resp["result"]["isError"], false);
    assert!(ret_resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("20.00"));
    assert!(matches!(
        rx.try_recv().unwrap(),
        McpUiEvent::BorradorPrecargado(_)
    ));

    // 5. Limpiar borrador y validar error ante cédula inválida
    let limpiar_resp = handler
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 17,
            "method": "tools/call",
            "params": { "name": "limpiar_borrador", "arguments": {} }
        }))
        .unwrap();
    assert_eq!(limpiar_resp["result"]["isError"], false);
    assert!(matches!(
        rx.try_recv().unwrap(),
        McpUiEvent::LimpiarBorrador { .. }
    ));

    let invalid_resp = handler
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 18,
            "method": "tools/call",
            "params": {
                "name": "precargar_factura",
                "arguments": {
                    "comprador": {
                        "tipo_identificacion": "cedula",
                        "identificacion": "1234567890",
                        "razon_social": "INVALIDO"
                    },
                    "detalles": [{ "descripcion": "X", "cantidad": 1, "precio_unitario": 10 }]
                }
            }
        }))
        .unwrap();
    assert_eq!(invalid_resp["result"]["isError"], true);
}

#[test]
fn borrador_pendiente_sin_ui_se_consume_al_iniciar_app() {
    let db = temp_db("pendiente");
    let handler = McpHandler::sin_ui(Arc::clone(&db));

    let resp = handler
        .handle_value(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "precargar_factura",
                "arguments": {
                    "comprador": {
                        "tipo_identificacion": "consumidor_final",
                        "identificacion": "9999999999999",
                        "razon_social": "CONSUMIDOR FINAL"
                    },
                    "detalles": [{ "descripcion": "Café", "cantidad": 1, "precio_unitario": "3.50" }]
                }
            }
        }))
        .unwrap();
    assert_eq!(resp["result"]["isError"], false);

    let consumido = consumir_borrador_pendiente(&db).expect("debe haber borrador pendiente");
    assert_eq!(consumido.tipo(), TipoComprobante::Factura);
    assert!(
        consumir_borrador_pendiente(&db).is_none(),
        "debe limpiarse tras ser consumido"
    );
}

#[tokio::test]
async fn transporte_http_streamable_y_stdio_end_to_end() {
    let db = temp_db("e2e");
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (server, listener) = McpHttpServer::bind(0, Arc::clone(&db), Some(tx))
        .await
        .unwrap();
    let addr = server.addr;
    let srv_task = tokio::spawn(server.serve(listener));

    let client = reqwest::Client::new();
    let base_url = format!("http://{addr}");

    // 1. GET /health
    let health = client.get(format!("{base_url}/health")).send().await.unwrap();
    assert_eq!(health.status(), 200);
    let health_text = health.text().await.unwrap();
    let health_json: Value = serde_json::from_str(&health_text).unwrap();
    assert_eq!(health_json["mode"], "preload_only");
    assert_eq!(health_json["signing_allowed"], false);
    assert_eq!(health_json["sending_allowed"], false);

    // 2. GET /mcp devuelve 405 Method Not Allowed según spec Streamable HTTP
    let get_mcp = client.get(format!("{base_url}/mcp")).send().await.unwrap();
    assert_eq!(get_mcp.status(), 405);

    // 3. Origin no local rechazado con 403
    let bad_origin = client
        .post(format!("{base_url}/mcp"))
        .header("Origin", "https://evil.example.com")
        .header("Content-Type", "application/json")
        .body(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(bad_origin.status(), 403);

    // 4. Notificación sin id devuelve 202 Accepted
    let notif = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .body(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(notif.status(), 202);

    // 5. Stdio reenviando tools/call al servidor HTTP vivo de la app de escritorio
    let (in_write, in_read) = tokio::io::duplex(4096);
    let (out_write, out_read) = tokio::io::duplex(4096);
    let db_stdio = Arc::clone(&db);
    let endpoint = format!("{base_url}/mcp");
    let stdio_task = tokio::spawn(async move {
        ejecutar_mcp_stdio_io(
            db_stdio,
            BufReader::new(in_read),
            out_write,
            Some(endpoint),
        )
        .await
        .unwrap();
    });

    let mut writer = in_write;
    let mut reader = BufReader::new(out_read);

    // initialize por stdio
    writer
        .write_all(br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
        .await
        .unwrap();
    writer.write_all(b"\n").await.unwrap();
    writer.flush().await.unwrap();
    let mut resp_line = String::new();
    reader.read_line(&mut resp_line).await.unwrap();
    let init_val: Value = serde_json::from_str(&resp_line).unwrap();
    assert_eq!(init_val["id"], 1);
    assert_eq!(init_val["result"]["serverInfo"]["name"], MCP_SERVER_NAME);

    // tools/call precargar_factura por stdio -> se reenvía al HTTP vivo y dispara McpUiEvent!
    let call_msg = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "precargar_factura",
            "arguments": {
                "comprador": {
                    "tipo_identificacion": "consumidor_final",
                    "identificacion": "9999999999999",
                    "razon_social": "CONSUMIDOR FINAL"
                },
                "detalles": [{ "descripcion": "Servicio MCP", "cantidad": 1, "precio_unitario": 25 }]
            }
        }
    });
    writer
        .write_all(call_msg.to_string().as_bytes())
        .await
        .unwrap();
    writer.write_all(b"\n").await.unwrap();
    writer.flush().await.unwrap();

    resp_line.clear();
    reader.read_line(&mut resp_line).await.unwrap();
    let call_val: Value = serde_json::from_str(&resp_line).unwrap();
    assert_eq!(call_val["id"], 2);
    assert_eq!(call_val["result"]["isError"], false);

    // Verificar que la UI recibió el evento en vivo
    let ui_ev = rx.recv().await.unwrap();
    assert!(matches!(ui_ev, McpUiEvent::BorradorPrecargado(_)));

    // Verificar recursos MCP
    let res_resp = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .body(
            json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "resources/read",
                "params": { "uri": "facturador://borrador-actual" }
            })
            .to_string(),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(res_resp.status(), 200);
    let res_text = res_resp.text().await.unwrap();
    let res_val: Value = serde_json::from_str(&res_text).unwrap();
    assert!(res_val["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Servicio MCP"));

    drop(writer);
    let _ = stdio_task.await;
    srv_task.abort();
}
