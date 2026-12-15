//! Manejador del protocolo MCP (JSON-RPC 2.0) restringido estrictamente a pre-carga y consulta.
//!
//! Por diseño arquitectónico este módulo NO recibe acceso a secretos (`.p12` / SMTP),
//! ni al módulo de firma XAdES-BES, ni al cliente SOAP del SRI en ningún ambiente.

use std::sync::Arc;

use chrono::{Local, NaiveDate};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use crate::domain::identificacion::validar_identificacion;
use crate::domain::{
    FormaPago, ImpuestoRetencion, TarifaIva, calcular_totales_preview, redondear_2,
};
use crate::storage::SqliteStorage;
use crate::storage::models::{Cliente, Producto};

use super::types::{
    BorradorFacturaPrecargada, BorradorNotaCreditoPrecargada, BorradorPrecargado,
    BorradorRetencionPrecargada, DatosBorradorPrecargado, MCP_DEFAULT_PORT, McpUiEvent,
    PREF_MCP_BORRADOR_PENDIENTE, PREF_MCP_BORRADOR_ULTIMO, PREF_MCP_HABILITADO, PREF_MCP_PUERTO,
    PrecargarClienteInput, PrecargarFacturaInput, PrecargarNotaCreditoInput,
    PrecargarProductoInput, PrecargarRetencionInput, convertir_detalles,
    convertir_info_adicional, normalizar_num_doc_15_digitos, normalizar_num_doc_con_guiones,
    opt_non_empty, parse_decimal_value, parse_tarifa_iva, parse_tipo_identificacion,
    validar_codigo_3_digitos, validar_periodo_fiscal, validar_persona,
};

pub const MCP_SERVER_NAME: &str = "facturador-sri-mcp";
pub const MCP_SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

const PROTOCOLOS_SOPORTADOS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// Lee desde SQLite si el servidor MCP local está habilitado y su puerto configurado.
pub fn leer_config_mcp_db(db: &SqliteStorage) -> (bool, u16) {
    let habilitado = db
        .obtener_preferencia(PREF_MCP_HABILITADO)
        .ok()
        .flatten()
        .is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("false"));
    let puerto = db
        .obtener_preferencia(PREF_MCP_PUERTO)
        .ok()
        .flatten()
        .and_then(|s| s.trim().parse::<u16>().ok())
        .filter(|p| *p >= 1024)
        .unwrap_or(MCP_DEFAULT_PORT);
    (habilitado, puerto)
}

/// Consume y limpia un borrador pendiente guardado en SQLite (si existe).
pub fn consumir_borrador_pendiente(db: &SqliteStorage) -> Option<BorradorPrecargado> {
    let raw = db
        .obtener_preferencia(PREF_MCP_BORRADOR_PENDIENTE)
        .ok()
        .flatten()?;
    if raw.trim().is_empty() {
        return None;
    }
    let _ = db.guardar_preferencia(PREF_MCP_BORRADOR_PENDIENTE, "");
    serde_json::from_str::<BorradorPrecargado>(&raw).ok()
}

/// Manejador MCP sin privilegios de firma ni envío.
#[derive(Clone)]
pub struct McpHandler {
    db: Arc<SqliteStorage>,
    ui_tx: Option<UnboundedSender<McpUiEvent>>,
}

impl McpHandler {
    /// Crea un manejador conectado a la UI en vivo (modo app de escritorio).
    pub fn con_ui(db: Arc<SqliteStorage>, ui_tx: UnboundedSender<McpUiEvent>) -> Self {
        Self {
            db,
            ui_tx: Some(ui_tx),
        }
    }

    /// Crea un manejador independiente sin UI en vivo (persiste borradores pendientes en SQLite).
    pub fn sin_ui(db: Arc<SqliteStorage>) -> Self {
        Self { db, ui_tx: None }
    }

    /// Procesa una línea JSON-RPC 2.0 y devuelve `None` si fue notificación sin respuesta.
    pub fn handle_json_rpc_line(&self, raw: &str) -> Option<Value> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        match serde_json::from_str::<Value>(trimmed) {
            Ok(val) => self.handle_value(val),
            Err(e) => Some(json_rpc_error(
                Value::Null,
                -32700,
                format!("JSON inválido: {e}"),
            )),
        }
    }

    /// Procesa un objeto o lote JSON-RPC 2.0.
    pub fn handle_value(&self, val: Value) -> Option<Value> {
        match val {
            Value::Array(items) => {
                if items.is_empty() {
                    return Some(json_rpc_error(
                        Value::Null,
                        -32600,
                        "Lote JSON-RPC vacío.".to_string(),
                    ));
                }
                let responses: Vec<Value> = items
                    .into_iter()
                    .filter_map(|item| self.handle_single_request(item))
                    .collect();
                if responses.is_empty() {
                    None
                } else {
                    Some(Value::Array(responses))
                }
            }
            other => self.handle_single_request(other),
        }
    }

    fn handle_single_request(&self, req: Value) -> Option<Value> {
        let Some(obj) = req.as_object() else {
            return Some(json_rpc_error(
                Value::Null,
                -32600,
                "Solicitud JSON-RPC inválida.".to_string(),
            ));
        };

        let id = obj.get("id").cloned();
        let method = obj.get("method").and_then(Value::as_str);
        let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

        let Some(method) = method else {
            return Some(json_rpc_error(
                id.unwrap_or(Value::Null),
                -32600,
                "Falta el campo 'method'.".to_string(),
            ));
        };

        // Notificaciones JSON-RPC (sin campo `id`) no deben devolver respuesta.
        if id.is_none() {
            let _ = self.dispatch_method(method, params);
            return None;
        }
        let req_id = id.unwrap_or(Value::Null);

        match self.dispatch_method(method, params) {
            Ok(result) => Some(json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": result,
            })),
            Err((code, message)) => Some(json_rpc_error(req_id, code, message)),
        }
    }

    fn dispatch_method(&self, method: &str, params: Value) -> Result<Value, (i64, String)> {
        match method {
            "initialize" => Ok(self.handle_initialize(&params)),
            "notifications/initialized" | "notifications/cancelled" => Ok(json!({})),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": definicion_herramientas() })),
            "tools/call" => self.handle_tools_call(params),
            "resources/list" => Ok(json!({ "resources": definicion_recursos() })),
            "resources/read" => self.handle_resources_read(params),
            other => Err((-32601, format!("Método MCP no soportado: {other}"))),
        }
    }

    fn handle_initialize(&self, params: &Value) -> Value {
        let requested = params
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or("2025-03-26");
        let negotiated = if PROTOCOLOS_SOPORTADOS.contains(&requested) {
            requested
        } else {
            "2025-03-26"
        };

        json!({
            "protocolVersion": negotiated,
            "capabilities": {
                "tools": { "listChanged": false },
                "resources": { "subscribe": false, "listChanged": false }
            },
            "serverInfo": {
                "name": MCP_SERVER_NAME,
                "version": MCP_SERVER_VERSION
            },
            "instructions": "Servidor MCP de Facturador SRI (Ecuador). Permisos limitados EXCLUSIVAMENTE a consultar catálogos/estado y pre-cargar borradores (facturas, notas de crédito, retenciones, clientes y productos) en la aplicación de escritorio. No existen herramientas para firmar documentos (.p12), enviar comprobantes al SRI en ningún ambiente (pruebas o producción) ni enviar correos."
        })
    }

    fn handle_tools_call(&self, params: Value) -> Result<Value, (i64, String)> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| (-32602, "Falta el nombre de herramienta 'name'.".to_string()))?;
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));

        let outcome = match name {
            "precargar_factura" => self.tool_precargar_factura(args),
            "precargar_nota_credito" => self.tool_precargar_nota_credito(args),
            "precargar_retencion" => self.tool_precargar_retencion(args),
            "limpiar_borrador" => self.tool_limpiar_borrador(args),
            "precargar_cliente" => self.tool_precargar_cliente(args),
            "precargar_producto" => self.tool_precargar_producto(args),
            "buscar_clientes" => self.tool_buscar_clientes(args),
            "buscar_productos" => self.tool_buscar_productos(args),
            "obtener_estado_borrador" => self.tool_obtener_estado(),
            _ => {
                return Err((
                    -32601,
                    format!(
                        "Herramienta '{name}' no disponible o denegada: este servidor MCP solo permite pre-carga de información y consulta de catálogos (prohibido firmar o enviar en cualquier ambiente)."
                    ),
                ));
            }
        };

        match outcome {
            Ok(payload) => Ok(tool_text_ok(&payload)),
            Err(err_msg) => Ok(tool_text_err(&err_msg)),
        }
    }

    fn handle_resources_read(&self, params: Value) -> Result<Value, (i64, String)> {
        let uri = params
            .get("uri")
            .and_then(Value::as_str)
            .ok_or_else(|| (-32602, "Falta 'uri' del recurso.".to_string()))?;

        let data = match uri {
            "facturador://estado" => self
                .tool_obtener_estado()
                .map_err(|e| (-32603, e))?,
            "facturador://clientes" => {
                let (clientes, total) = self
                    .db
                    .buscar_clientes_paginado("", 200, 0)
                    .map_err(|e| (-32603, e.to_string()))?;
                json!({ "total": total, "clientes": clientes })
            }
            "facturador://productos" => {
                let (productos, total) = self
                    .db
                    .buscar_productos_paginado("", 200, 0)
                    .map_err(|e| (-32603, e.to_string()))?;
                json!({ "total": total, "productos": productos })
            }
            "facturador://borrador-actual" => {
                let borrador = self.leer_ultimo_borrador();
                json!({ "borrador": borrador })
            }
            _ => {
                return Err((-32602, format!("Recurso MCP desconocido: {uri}")));
            }
        };

        let text = serde_json::to_string_pretty(&data).unwrap_or_else(|_| data.to_string());
        Ok(json!({
            "contents": [{
                "uri": uri,
                "mimeType": "application/json",
                "text": text
            }]
        }))
    }

    fn resolver_estab_punto(
        &self,
        estab_opt: Option<&str>,
        pto_opt: Option<&str>,
    ) -> Result<(String, String), String> {
        let puntos = self.db.listar_puntos_emision().unwrap_or_default();
        let default_estab = puntos
            .iter()
            .find(|p| p.activo)
            .map(|p| p.establecimiento.as_str())
            .unwrap_or("001");
        let default_pto = puntos
            .iter()
            .find(|p| p.activo)
            .map(|p| p.punto_emision.as_str())
            .unwrap_or("001");

        let estab = validar_codigo_3_digitos(
            estab_opt.unwrap_or(default_estab),
            "establecimiento",
        )?;
        let pto = validar_codigo_3_digitos(
            pto_opt.unwrap_or(default_pto),
            "punto_emision",
        )?;
        Ok((estab, pto))
    }

    fn guardar_y_notificar_borrador(&self, borrador: BorradorPrecargado) -> Result<(), String> {
        let json_str = serde_json::to_string(&borrador)
            .map_err(|e| format!("No se pudo serializar el borrador: {e}"))?;
        self.db
            .guardar_preferencia(PREF_MCP_BORRADOR_ULTIMO, &json_str)
            .map_err(|e| format!("Error guardando borrador en SQLite: {e}"))?;

        if let Some(tx) = &self.ui_tx {
            let _ = tx.send(McpUiEvent::BorradorPrecargado(Box::new(borrador)));
        } else {
            self.db
                .guardar_preferencia(PREF_MCP_BORRADOR_PENDIENTE, &json_str)
                .map_err(|e| format!("Error guardando borrador pendiente en SQLite: {e}"))?;
        }
        Ok(())
    }

    fn leer_ultimo_borrador(&self) -> Option<BorradorPrecargado> {
        self.db
            .obtener_preferencia(PREF_MCP_BORRADOR_ULTIMO)
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
            .and_then(|s| serde_json::from_str(&s).ok())
    }

    fn tool_precargar_factura(&self, args: Value) -> Result<Value, String> {
        let input: PrecargarFacturaInput = serde_json::from_value(args)
            .map_err(|e| format!("Parámetros inválidos para precargar_factura: {e}"))?;
        let (estab, pto) = self.resolver_estab_punto(
            input.establecimiento.as_deref(),
            input.punto_emision.as_deref(),
        )?;
        let persona = validar_persona(&input.comprador, "comprador")?;
        let detalles = convertir_detalles(&input.detalles)?;
        let propina = match &input.propina {
            Some(v) => {
                let p = parse_decimal_value(v, "propina")?;
                if p < Decimal::ZERO {
                    return Err("propina no puede ser negativa.".to_string());
                }
                p
            }
            None => Decimal::ZERO,
        };

        let mut formas_pago = Vec::new();
        for (idx, fp) in input.formas_pago.unwrap_or_default().into_iter().enumerate() {
            let codigo = fp.codigo.trim().to_string();
            if codigo.is_empty() {
                return Err(format!("Forma de pago #{}: 'codigo' no puede estar vacío.", idx + 1));
            }
            let total = match &fp.monto {
                Some(m) => {
                    let dec = parse_decimal_value(m, &format!("Forma de pago #{} monto", idx + 1))?;
                    if dec <= Decimal::ZERO {
                        return Err(format!("Forma de pago #{}: monto debe ser mayor a 0.", idx + 1));
                    }
                    Some(dec)
                }
                None => None,
            };
            formas_pago.push(FormaPago {
                codigo,
                total,
                plazo: fp.plazo_dias.unwrap_or(0),
                unidad_tiempo: opt_non_empty(fp.unidad_tiempo.as_deref())
                    .unwrap_or_else(|| "dias".to_string()),
            });
        }
        if formas_pago.is_empty() {
            formas_pago.push(FormaPago::default());
        }

        let info_adicional = convertir_info_adicional(input.info_adicional.as_deref());
        let preview_input: Vec<(Decimal, Decimal, Decimal, TarifaIva)> = detalles
            .iter()
            .map(|d| (d.cantidad, d.precio_unitario, d.descuento, d.tarifa_iva))
            .collect();
        let totales = calcular_totales_preview(&preview_input, propina);

        let borrador = BorradorPrecargado {
            origen: "MCP".to_string(),
            creado_en: Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string(),
            nota_agente: opt_non_empty(input.nota_agente.as_deref()),
            comprobante: DatosBorradorPrecargado::Factura(BorradorFacturaPrecargada {
                establecimiento: estab.clone(),
                punto_emision: pto.clone(),
                tipo_identificacion: persona.tipo_identificacion,
                identificacion: persona.identificacion.clone(),
                razon_social: persona.razon_social.clone(),
                direccion: persona.direccion,
                correo: persona.correo,
                guardar_en_catalogo: input.comprador.guardar_en_catalogo.unwrap_or(true),
                propina,
                formas_pago,
                detalles,
                info_adicional,
            }),
        };

        self.guardar_y_notificar_borrador(borrador)?;

        Ok(json!({
            "estado": "PRECARGADO_EN_BORRADOR",
            "tipo_comprobante": "01 - FACTURA",
            "serie": format!("{estab}-{pto}"),
            "comprador": {
                "identificacion": persona.identificacion,
                "razon_social": persona.razon_social
            },
            "resumen_calculado": {
                "subtotal_sin_impuestos": totales.total_sin_impuestos.to_string(),
                "total_descuento": totales.total_descuento.to_string(),
                "total_iva": totales.total_iva.to_string(),
                "importe_total": totales.importe_total.to_string()
            },
            "firmado": false,
            "enviado_sri": false,
            "enviado_correo": false,
            "mensaje": "Factura pre-cargada en la pantalla Emitir de la aplicación. No fue firmada ni enviada; el usuario debe revisarla y emitirla manualmente."
        }))
    }

    fn tool_precargar_nota_credito(&self, args: Value) -> Result<Value, String> {
        let input: PrecargarNotaCreditoInput = serde_json::from_value(args)
            .map_err(|e| format!("Parámetros inválidos para precargar_nota_credito: {e}"))?;
        let (estab, pto) = self.resolver_estab_punto(
            input.establecimiento.as_deref(),
            input.punto_emision.as_deref(),
        )?;
        let persona = validar_persona(&input.comprador, "comprador")?;
        let num_doc_modificado = normalizar_num_doc_con_guiones(&input.num_doc_modificado)?;
        let fecha_doc = NaiveDate::parse_from_str(
            input.fecha_emision_doc_sustento.trim(),
            "%Y-%m-%d",
        )
        .map_err(|_| "fecha_emision_doc_sustento inválida (usa formato YYYY-MM-DD).".to_string())?;
        let motivo = input.motivo.trim().to_string();
        if motivo.is_empty() {
            return Err("motivo de la nota de crédito no puede estar vacío.".to_string());
        }
        let detalles = convertir_detalles(&input.detalles)?;
        let info_adicional = convertir_info_adicional(input.info_adicional.as_deref());

        let preview_input: Vec<(Decimal, Decimal, Decimal, TarifaIva)> = detalles
            .iter()
            .map(|d| (d.cantidad, d.precio_unitario, d.descuento, d.tarifa_iva))
            .collect();
        let totales = calcular_totales_preview(&preview_input, Decimal::ZERO);

        let borrador = BorradorPrecargado {
            origen: "MCP".to_string(),
            creado_en: Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string(),
            nota_agente: opt_non_empty(input.nota_agente.as_deref()),
            comprobante: DatosBorradorPrecargado::NotaCredito(BorradorNotaCreditoPrecargada {
                establecimiento: estab.clone(),
                punto_emision: pto.clone(),
                tipo_identificacion: persona.tipo_identificacion,
                identificacion: persona.identificacion.clone(),
                razon_social: persona.razon_social.clone(),
                correo: persona.correo,
                num_doc_modificado: num_doc_modificado.clone(),
                fecha_emision_doc_sustento: fecha_doc,
                motivo,
                detalles,
                info_adicional,
            }),
        };

        self.guardar_y_notificar_borrador(borrador)?;

        Ok(json!({
            "estado": "PRECARGADO_EN_BORRADOR",
            "tipo_comprobante": "04 - NOTA DE CRÉDITO",
            "serie": format!("{estab}-{pto}"),
            "num_doc_modificado": num_doc_modificado,
            "comprador": {
                "identificacion": persona.identificacion,
                "razon_social": persona.razon_social
            },
            "resumen_calculado": {
                "subtotal_sin_impuestos": totales.total_sin_impuestos.to_string(),
                "total_descuento": totales.total_descuento.to_string(),
                "total_iva": totales.total_iva.to_string(),
                "importe_total": totales.importe_total.to_string()
            },
            "firmado": false,
            "enviado_sri": false,
            "enviado_correo": false,
            "mensaje": "Nota de Crédito pre-cargada en borrador. No fue firmada ni enviada."
        }))
    }

    fn tool_precargar_retencion(&self, args: Value) -> Result<Value, String> {
        let input: PrecargarRetencionInput = serde_json::from_value(args)
            .map_err(|e| format!("Parámetros inválidos para precargar_retencion: {e}"))?;
        let (estab, pto) = self.resolver_estab_punto(
            input.establecimiento.as_deref(),
            input.punto_emision.as_deref(),
        )?;
        let persona = validar_persona(&input.sujeto_retenido, "sujeto_retenido")?;
        let periodo_fiscal = validar_periodo_fiscal(&input.periodo_fiscal)?;

        if input.impuestos.is_empty() {
            return Err("Debe incluir al menos un impuesto en 'impuestos'.".to_string());
        }
        let mut impuestos = Vec::with_capacity(input.impuestos.len());
        let mut total_retenido = Decimal::ZERO;
        for (idx, item) in input.impuestos.iter().enumerate() {
            let n = idx + 1;
            let codigo = item.codigo.trim().to_string();
            if !matches!(codigo.as_str(), "1" | "2" | "6") {
                return Err(format!(
                    "Impuesto #{n}: codigo debe ser '1' (Renta), '2' (IVA) o '6' (ISD)."
                ));
            }
            let codigo_retencion = item.codigo_retencion.trim().to_string();
            if codigo_retencion.is_empty() {
                return Err(format!("Impuesto #{n}: codigo_retencion no puede estar vacío."));
            }
            let base = parse_decimal_value(&item.base_imponible, &format!("Impuesto #{n} base_imponible"))?;
            let pct = parse_decimal_value(&item.porcentaje_retener, &format!("Impuesto #{n} porcentaje_retener"))?;
            if base <= Decimal::ZERO || pct < Decimal::ZERO {
                return Err(format!(
                    "Impuesto #{n}: base_imponible debe ser > 0 y porcentaje_retener >= 0."
                ));
            }
            let num_doc_sustento = normalizar_num_doc_15_digitos(&item.num_doc_sustento)?;
            let fecha_doc = NaiveDate::parse_from_str(
                item.fecha_emision_doc_sustento.trim(),
                "%Y-%m-%d",
            )
            .map_err(|_| {
                format!("Impuesto #{n}: fecha_emision_doc_sustento inválida (usa YYYY-MM-DD).")
            })?;
            let cod_doc_sustento = opt_non_empty(item.cod_doc_sustento.as_deref())
                .unwrap_or_else(|| "01".to_string());

            let imp = ImpuestoRetencion {
                codigo,
                codigo_retencion,
                base_imponible: base,
                porcentaje_retener: pct,
                cod_doc_sustento,
                num_doc_sustento,
                fecha_emision_doc_sustento: fecha_doc,
            };
            total_retenido = redondear_2(total_retenido + imp.valor_retenido());
            impuestos.push(imp);
        }

        let info_adicional = convertir_info_adicional(input.info_adicional.as_deref());
        let borrador = BorradorPrecargado {
            origen: "MCP".to_string(),
            creado_en: Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string(),
            nota_agente: opt_non_empty(input.nota_agente.as_deref()),
            comprobante: DatosBorradorPrecargado::Retencion(BorradorRetencionPrecargada {
                establecimiento: estab.clone(),
                punto_emision: pto.clone(),
                tipo_identificacion: persona.tipo_identificacion,
                identificacion: persona.identificacion.clone(),
                razon_social: persona.razon_social.clone(),
                correo: persona.correo,
                periodo_fiscal: periodo_fiscal.clone(),
                impuestos,
                info_adicional,
            }),
        };

        self.guardar_y_notificar_borrador(borrador)?;

        Ok(json!({
            "estado": "PRECARGADO_EN_BORRADOR",
            "tipo_comprobante": "07 - COMPROBANTE DE RETENCIÓN",
            "serie": format!("{estab}-{pto}"),
            "periodo_fiscal": periodo_fiscal,
            "sujeto_retenido": {
                "identificacion": persona.identificacion,
                "razon_social": persona.razon_social
            },
            "total_retenido": total_retenido.to_string(),
            "firmado": false,
            "enviado_sri": false,
            "enviado_correo": false,
            "mensaje": "Comprobante de Retención pre-cargado en borrador. No fue firmado ni enviado."
        }))
    }

    fn tool_limpiar_borrador(&self, args: Value) -> Result<Value, String> {
        let nota = args
            .get("nota")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let _ = self.db.guardar_preferencia(PREF_MCP_BORRADOR_PENDIENTE, "");
        let _ = self.db.guardar_preferencia(PREF_MCP_BORRADOR_ULTIMO, "");
        if let Some(tx) = &self.ui_tx {
            let _ = tx.send(McpUiEvent::LimpiarBorrador { nota });
        }
        Ok(json!({
            "estado": "BORRADOR_LIMPIADO",
            "mensaje": "Formulario de emisión restablecido a valores vacíos."
        }))
    }

    fn tool_precargar_cliente(&self, args: Value) -> Result<Value, String> {
        let input: PrecargarClienteInput = serde_json::from_value(args)
            .map_err(|e| format!("Parámetros inválidos para precargar_cliente: {e}"))?;
        let tipo_id = parse_tipo_identificacion(&input.tipo_identificacion)?;
        let identificacion = input.identificacion.trim().to_string();
        validar_identificacion(tipo_id, &identificacion)
            .map_err(|e| format!("Identificación inválida: {e}"))?;
        let razon_social = input.razon_social.trim().to_string();
        if razon_social.is_empty() {
            return Err("razon_social no puede estar vacía.".to_string());
        }

        let cliente = Cliente {
            id: None,
            tipo_identificacion: tipo_id,
            identificacion: identificacion.clone(),
            razon_social: razon_social.clone(),
            direccion: opt_non_empty(input.direccion.as_deref()),
            telefono: opt_non_empty(input.telefono.as_deref()),
            correo: opt_non_empty(input.correo.as_deref()),
        };
        let id = self
            .db
            .guardar_cliente(&cliente)
            .map_err(|e| format!("Error guardando cliente en SQLite: {e}"))?;

        if let Some(tx) = &self.ui_tx {
            let _ = tx.send(McpUiEvent::CatalogoActualizado {
                descripcion: format!("Cliente '{razon_social}' ({identificacion}) pre-cargado vía MCP."),
            });
        }

        Ok(json!({
            "estado": "PRECARGADO_EN_CATALOGO",
            "cliente_id": id,
            "identificacion": identificacion,
            "razon_social": razon_social
        }))
    }

    fn tool_precargar_producto(&self, args: Value) -> Result<Value, String> {
        let input: PrecargarProductoInput = serde_json::from_value(args)
            .map_err(|e| format!("Parámetros inválidos para precargar_producto: {e}"))?;
        let codigo_principal = input.codigo_principal.trim().to_string();
        if codigo_principal.is_empty() {
            return Err("codigo_principal no puede estar vacío.".to_string());
        }
        let descripcion = input.descripcion.trim().to_string();
        if descripcion.is_empty() {
            return Err("descripcion no puede estar vacía.".to_string());
        }
        let precio = parse_decimal_value(&input.precio_unitario, "precio_unitario")?;
        if precio < Decimal::ZERO {
            return Err("precio_unitario no puede ser negativo.".to_string());
        }
        let tarifa_iva = match input.tarifa_iva.as_deref() {
            Some(t) => parse_tarifa_iva(t)?,
            None => TarifaIva::Quince,
        };

        let prod = Producto {
            id: None,
            codigo_principal: codigo_principal.clone(),
            codigo_auxiliar: opt_non_empty(input.codigo_auxiliar.as_deref()),
            descripcion: descripcion.clone(),
            precio_unitario: precio,
            tarifa_iva,
            activo: true,
        };
        let id = self
            .db
            .guardar_producto(&prod)
            .map_err(|e| format!("Error guardando producto en SQLite: {e}"))?;

        if let Some(tx) = &self.ui_tx {
            let _ = tx.send(McpUiEvent::CatalogoActualizado {
                descripcion: format!("Producto '{codigo_principal} - {descripcion}' pre-cargado vía MCP."),
            });
        }

        Ok(json!({
            "estado": "PRECARGADO_EN_CATALOGO",
            "producto_id": id,
            "codigo_principal": codigo_principal,
            "descripcion": descripcion,
            "precio_unitario": precio.to_string()
        }))
    }

    fn tool_buscar_clientes(&self, args: Value) -> Result<Value, String> {
        let consulta = args
            .get("consulta")
            .and_then(Value::as_str)
            .unwrap_or("");
        let limite = args
            .get("limite")
            .and_then(Value::as_u64)
            .map(|n| n.clamp(1, 100) as usize)
            .unwrap_or(25);
        let (clientes, total) = self
            .db
            .buscar_clientes_paginado(consulta, limite, 0)
            .map_err(|e| e.to_string())?;
        Ok(json!({
            "total": total,
            "clientes": clientes
        }))
    }

    fn tool_buscar_productos(&self, args: Value) -> Result<Value, String> {
        let consulta = args
            .get("consulta")
            .and_then(Value::as_str)
            .unwrap_or("");
        let limite = args
            .get("limite")
            .and_then(Value::as_u64)
            .map(|n| n.clamp(1, 100) as usize)
            .unwrap_or(25);
        let (productos, total) = self
            .db
            .buscar_productos_paginado(consulta, limite, 0)
            .map_err(|e| e.to_string())?;
        Ok(json!({
            "total": total,
            "productos": productos
        }))
    }

    fn tool_obtener_estado(&self) -> Result<Value, String> {
        // Exponer únicamente metadatos públicos del emisor (nunca rutas de .p12 ni credenciales SMTP).
        let emisor_publico = self
            .db
            .obtener_emisor()
            .map_err(|e| e.to_string())?
            .map(|e| {
                json!({
                    "ruc": e.ruc,
                    "razon_social": e.razon_social,
                    "nombre_comercial": e.nombre_comercial,
                    "ambiente": e.ambiente.etiqueta(),
                })
            });

        let puntos: Vec<Value> = self
            .db
            .listar_puntos_emision()
            .unwrap_or_default()
            .into_iter()
            .map(|p| {
                json!({
                    "establecimiento": p.establecimiento,
                    "punto_emision": p.punto_emision,
                    "activo": p.activo
                })
            })
            .collect();

        let ultimo_borrador = self.leer_ultimo_borrador();

        Ok(json!({
            "politica_seguridad": {
                "modo": "SOLO_PRECARGA",
                "permite_firmar_documentos": false,
                "permite_enviar_sri_pruebas": false,
                "permite_enviar_sri_produccion": false,
                "permite_enviar_correo": false,
                "consume_secuenciales": false
            },
            "emisor": emisor_publico,
            "puntos_emision": puntos,
            "ultimo_borrador_precargado": ultimo_borrador
        }))
    }
}

fn json_rpc_error(id: Value, code: i64, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn tool_text_ok(payload: &Value) -> Value {
    let text = serde_json::to_string_pretty(payload).unwrap_or_else(|_| payload.to_string());
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": false
    })
}

fn tool_text_err(message: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true
    })
}

fn schema_persona(campo_direccion: bool) -> Value {
    let mut props = serde_json::Map::new();
    props.insert(
        "tipo_identificacion".into(),
        json!({
            "type": "string",
            "description": "Tipo: 'ruc' (04), 'cedula' (05), 'pasaporte' (06), 'consumidor_final' (07), 'exterior' (08)."
        }),
    );
    props.insert(
        "identificacion".into(),
        json!({ "type": "string", "description": "Número de RUC, cédula, pasaporte o 9999999999999." }),
    );
    props.insert(
        "razon_social".into(),
        json!({ "type": "string", "description": "Nombre o razón social." }),
    );
    if campo_direccion {
        props.insert("direccion".into(), json!({ "type": "string" }));
        props.insert(
            "guardar_en_catalogo".into(),
            json!({ "type": "boolean", "description": "Marca la casilla de guardar cliente al emitir manualmente." }),
        );
    }
    props.insert("correo".into(), json!({ "type": "string" }));

    json!({
        "type": "object",
        "properties": props,
        "required": ["tipo_identificacion", "identificacion", "razon_social"]
    })
}

fn schema_detalles() -> Value {
    json!({
        "type": "array",
        "minItems": 1,
        "items": {
            "type": "object",
            "properties": {
                "codigo_principal": { "type": "string" },
                "descripcion": { "type": "string" },
                "cantidad": { "type": ["string", "number"] },
                "precio_unitario": { "type": ["string", "number"] },
                "descuento": { "type": ["string", "number"] },
                "tarifa_iva": {
                    "type": "string",
                    "description": "Tarifa IVA: '15' (defecto), '0', '5', '8', 'no_objeto' o 'exento'."
                }
            },
            "required": ["descripcion", "cantidad", "precio_unitario"]
        }
    })
}

fn schema_info_adicional() -> Value {
    json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                "nombre": { "type": "string" },
                "valor": { "type": "string" }
            },
            "required": ["nombre", "valor"]
        }
    })
}

/// Definición declarativa de herramientas MCP permitidas (únicamente consulta y pre-carga).
pub fn definicion_herramientas() -> Vec<Value> {
    vec![
        json!({
            "name": "precargar_factura",
            "description": "Pre-carga un borrador de Factura electrónica (01) en la pantalla Emitir de la aplicación de escritorio. NUNCA firma el XML ni envía al SRI ni por correo.",
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "establecimiento": { "type": "string", "description": "3 dígitos, ej. '001'." },
                    "punto_emision": { "type": "string", "description": "3 dígitos, ej. '001'." },
                    "comprador": schema_persona(true),
                    "detalles": schema_detalles(),
                    "formas_pago": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "codigo": { "type": "string", "description": "Código SRI: '01' sin sistema financiero, '19' tarjeta crédito, '20' otros con sistema financiero, etc." },
                                "monto": { "type": ["string", "number"] },
                                "plazo_dias": { "type": "integer", "minimum": 0 },
                                "unidad_tiempo": { "type": "string" }
                            },
                            "required": ["codigo"]
                        }
                    },
                    "propina": { "type": ["string", "number"] },
                    "info_adicional": schema_info_adicional(),
                    "nota_agente": { "type": "string", "description": "Nota visible para el usuario en el banner de pre-carga." }
                },
                "required": ["comprador", "detalles"]
            }
        }),
        json!({
            "name": "precargar_nota_credito",
            "description": "Pre-carga un borrador de Nota de Crédito (04) en la pantalla Emitir de la aplicación de escritorio. NUNCA firma ni envía al SRI.",
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "establecimiento": { "type": "string" },
                    "punto_emision": { "type": "string" },
                    "comprador": schema_persona(false),
                    "num_doc_modificado": { "type": "string", "description": "Factura modificada en formato '001-001-000000001'." },
                    "fecha_emision_doc_sustento": { "type": "string", "description": "Fecha YYYY-MM-DD." },
                    "motivo": { "type": "string" },
                    "detalles": schema_detalles(),
                    "info_adicional": schema_info_adicional(),
                    "nota_agente": { "type": "string" }
                },
                "required": ["comprador", "num_doc_modificado", "fecha_emision_doc_sustento", "motivo", "detalles"]
            }
        }),
        json!({
            "name": "precargar_retencion",
            "description": "Pre-carga un borrador de Comprobante de Retención (07) en la pantalla Emitir de la aplicación de escritorio. NUNCA firma ni envía al SRI.",
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "establecimiento": { "type": "string" },
                    "punto_emision": { "type": "string" },
                    "sujeto_retenido": schema_persona(false),
                    "periodo_fiscal": { "type": "string", "description": "Formato MM/YYYY, ej. '12/2026'." },
                    "impuestos": {
                        "type": "array",
                        "minItems": 1,
                        "items": {
                            "type": "object",
                            "properties": {
                                "codigo": { "type": "string", "description": "'1' Renta, '2' IVA, '6' ISD." },
                                "codigo_retencion": { "type": "string", "description": "Código tabla SRI, ej. '303', '312', '1'." },
                                "base_imponible": { "type": ["string", "number"] },
                                "porcentaje_retener": { "type": ["string", "number"] },
                                "cod_doc_sustento": { "type": "string" },
                                "num_doc_sustento": { "type": "string", "description": "15 dígitos, ej. '001001000000001'." },
                                "fecha_emision_doc_sustento": { "type": "string", "description": "Fecha YYYY-MM-DD." }
                            },
                            "required": ["codigo", "codigo_retencion", "base_imponible", "porcentaje_retener", "num_doc_sustento", "fecha_emision_doc_sustento"]
                        }
                    },
                    "info_adicional": schema_info_adicional(),
                    "nota_agente": { "type": "string" }
                },
                "required": ["sujeto_retenido", "periodo_fiscal", "impuestos"]
            }
        }),
        json!({
            "name": "limpiar_borrador",
            "description": "Limpia el formulario de borrador actual en la pantalla Emitir.",
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "nota": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "precargar_cliente",
            "description": "Pre-carga o actualiza un cliente en el catálogo local SQLite para usarlo en comprobantes.",
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tipo_identificacion": { "type": "string" },
                    "identificacion": { "type": "string" },
                    "razon_social": { "type": "string" },
                    "direccion": { "type": "string" },
                    "telefono": { "type": "string" },
                    "correo": { "type": "string" }
                },
                "required": ["tipo_identificacion", "identificacion", "razon_social"]
            }
        }),
        json!({
            "name": "precargar_producto",
            "description": "Pre-carga o actualiza un producto o servicio en el catálogo local SQLite.",
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "codigo_principal": { "type": "string" },
                    "codigo_auxiliar": { "type": "string" },
                    "descripcion": { "type": "string" },
                    "precio_unitario": { "type": ["string", "number"] },
                    "tarifa_iva": { "type": "string", "description": "'15', '0', '5', '8', 'no_objeto', 'exento'." }
                },
                "required": ["codigo_principal", "descripcion", "precio_unitario"]
            }
        }),
        json!({
            "name": "buscar_clientes",
            "description": "Busca clientes guardados en el catálogo local por RUC, cédula o razón social (solo lectura).",
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "consulta": { "type": "string" },
                    "limite": { "type": "integer", "minimum": 1, "maximum": 100 }
                }
            }
        }),
        json!({
            "name": "buscar_productos",
            "description": "Busca productos/servicios en el catálogo local por código o descripción (solo lectura).",
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {
                    "consulta": { "type": "string" },
                    "limite": { "type": "integer", "minimum": 1, "maximum": 100 }
                }
            }
        }),
        json!({
            "name": "obtener_estado_borrador",
            "description": "Consulta metadatos no sensibles del emisor, puntos de emisión, último borrador pre-cargado y política de seguridad (solo pre-carga).",
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true },
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        }),
    ]
}

fn definicion_recursos() -> Vec<Value> {
    vec![
        json!({
            "uri": "facturador://estado",
            "name": "Estado y política del Facturador",
            "description": "Metadatos públicos del emisor, puntos de emisión y política de permisos (solo pre-carga).",
            "mimeType": "application/json"
        }),
        json!({
            "uri": "facturador://clientes",
            "name": "Catálogo de clientes",
            "description": "Lista de clientes guardados en SQLite.",
            "mimeType": "application/json"
        }),
        json!({
            "uri": "facturador://productos",
            "name": "Catálogo de productos y servicios",
            "description": "Lista de productos/servicios activos en SQLite.",
            "mimeType": "application/json"
        }),
        json!({
            "uri": "facturador://borrador-actual",
            "name": "Último borrador pre-cargado",
            "description": "Último borrador pre-cargado vía MCP en formato JSON.",
            "mimeType": "application/json"
        }),
    ]
}
