//! Transportes MCP locales: HTTP Streamable (127.0.0.1) y Stdio (JSON-RPC por líneas).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::UnboundedSender;
use tracing::{info, warn};

use crate::storage::SqliteStorage;

use super::handler::{McpHandler, leer_config_mcp_db};
use super::types::McpUiEvent;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Servidor HTTP local (exclusivamente en `127.0.0.1`) para el protocolo MCP Streamable HTTP.
pub struct McpHttpServer {
    pub addr: SocketAddr,
    handler: McpHandler,
}

impl McpHttpServer {
    /// Enlaza un listener TCP estrictamente en `127.0.0.1:<puerto>` (usa `0` para puerto efímero).
    pub async fn bind(
        puerto: u16,
        db: Arc<SqliteStorage>,
        ui_tx: Option<UnboundedSender<McpUiEvent>>,
    ) -> Result<(Self, TcpListener), String> {
        let addr = SocketAddr::from(([127, 0, 0, 1], puerto));
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|e| format!("No se pudo iniciar servidor MCP en {addr}: {e}"))?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| format!("No se pudo leer dirección local MCP: {e}"))?;
        let handler = match ui_tx {
            Some(tx) => McpHandler::con_ui(db, tx),
            None => McpHandler::sin_ui(db),
        };
        Ok((
            Self {
                addr: local_addr,
                handler,
            },
            listener,
        ))
    }

    /// Ejecuta el bucle de aceptación de conexiones HTTP hasta que la tarea sea cancelada.
    pub async fn serve(self, listener: TcpListener) {
        let handler = self.handler;
        loop {
            match listener.accept().await {
                Ok((stream, _peer)) => {
                    let h = handler.clone();
                    tokio::spawn(async move {
                        let _ = tokio::time::timeout(
                            REQUEST_TIMEOUT,
                            handle_http_connection(stream, h),
                        )
                        .await;
                    });
                }
                Err(e) => {
                    warn!("Error aceptando conexión MCP HTTP: {e}");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
    }
}

/// Inicia el servidor HTTP MCP en `127.0.0.1:<puerto>` y notifica estado a la UI.
pub async fn ejecutar_servidor_http_ui(
    puerto: u16,
    db: Arc<SqliteStorage>,
    ui_tx: UnboundedSender<McpUiEvent>,
) {
    match McpHttpServer::bind(puerto, db, Some(ui_tx.clone())).await {
        Ok((server, listener)) => {
            let actual_port = server.addr.port();
            info!("Servidor MCP local escuchando en http://127.0.0.1:{actual_port}/mcp (solo pre-carga)");
            let _ = ui_tx.send(McpUiEvent::ServidorIniciado {
                puerto: actual_port,
            });
            server.serve(listener).await;
        }
        Err(err) => {
            warn!("Servidor MCP no iniciado: {err}");
            let _ = ui_tx.send(McpUiEvent::ErrorServidor(err));
        }
    }
}

/// Ejecuta el servidor MCP por `stdin`/`stdout` (para clientes como Claude Desktop / Cursor / Antigravity).
pub async fn ejecutar_mcp_stdio_sistema(puerto_override: Option<u16>) -> Result<(), String> {
    let db = Arc::new(
        SqliteStorage::abrir_sistema()
            .map_err(|e| format!("No se pudo abrir SQLite local: {e}"))?,
    );
    let (_, puerto_db) = leer_config_mcp_db(&db);
    let puerto = puerto_override.unwrap_or(puerto_db);
    let live_endpoint = Some(format!("http://127.0.0.1:{puerto}/mcp"));

    let stdin = tokio::io::BufReader::new(tokio::io::stdin());
    let stdout = tokio::io::stdout();
    ejecutar_mcp_stdio_io(db, stdin, stdout, live_endpoint).await
}

/// Ejecuta el bucle JSON-RPC 2.0 sobre cualquier par `AsyncBufRead`/`AsyncWrite` (ideal para pruebas).
pub async fn ejecutar_mcp_stdio_io<R, W>(
    db: Arc<SqliteStorage>,
    mut reader: R,
    mut writer: W,
    live_endpoint: Option<String>,
) -> Result<(), String>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let handler = McpHandler::sin_ui(db);
    let http_client = reqwest::Client::builder()
        .connect_timeout(Duration::from_millis(200))
        .timeout(Duration::from_secs(5))
        .build()
        .ok();

    let mut line = String::new();
    loop {
        line.clear();
        let bytes = reader
            .read_line(&mut line)
            .await
            .map_err(|e| format!("Error leyendo stdin MCP: {e}"))?;
        if bytes == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let response = if let (Some(endpoint), Some(client)) = (&live_endpoint, &http_client)
            && debe_reenviar_a_ui_viva(trimmed)
        {
            match reenviar_json_rpc_http(client, endpoint, trimmed).await {
                Some(resp) => Some(resp),
                None => handler.handle_json_rpc_line(trimmed),
            }
        } else {
            handler.handle_json_rpc_line(trimmed)
        };

        if let Some(resp) = response {
            let serialized = serde_json::to_string(&resp)
                .map_err(|e| format!("Error serializando respuesta MCP: {e}"))?;
            writer
                .write_all(serialized.as_bytes())
                .await
                .map_err(|e| format!("Error escribiendo stdout MCP: {e}"))?;
            writer
                .write_all(b"\n")
                .await
                .map_err(|e| format!("Error escribiendo salto de línea MCP: {e}"))?;
            writer
                .flush()
                .await
                .map_err(|e| format!("Error haciendo flush MCP: {e}"))?;
        }
    }
    Ok(())
}

fn debe_reenviar_a_ui_viva(raw_json: &str) -> bool {
    let Ok(val) = serde_json::from_str::<Value>(raw_json) else {
        return false;
    };
    matches!(
        val.get("method").and_then(Value::as_str),
        Some("tools/call" | "resources/read")
    )
}

async fn reenviar_json_rpc_http(
    client: &reqwest::Client,
    endpoint: &str,
    raw_json: &str,
) -> Option<Value> {
    let resp = client
        .post(endpoint)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(raw_json.to_string())
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let text = resp.text().await.ok()?;
    if text.trim().is_empty() {
        return None;
    }
    serde_json::from_str::<Value>(&text).ok()
}

struct HttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

async fn handle_http_connection(mut stream: TcpStream, handler: McpHandler) {
    let req = match read_http_request(&mut stream).await {
        Ok(Some(r)) => r,
        Ok(None) => return,
        Err((status, msg)) => {
            let _ = write_http_response(
                &mut stream,
                status,
                "application/json",
                None,
                &[],
                json!({ "error": msg }).to_string().as_bytes(),
            )
            .await;
            return;
        }
    };

    if !host_es_local(req.headers.get("host").map(String::as_str)) {
        let _ = write_http_response(
            &mut stream,
            "403 Forbidden",
            "application/json",
            None,
            &[],
            br#"{"error":"Host no permitido; solo localhost."}"#,
        )
        .await;
        return;
    }

    let origin_opt = req.headers.get("origin").map(String::as_str);
    if !origin_es_local(origin_opt) {
        let _ = write_http_response(
            &mut stream,
            "403 Forbidden",
            "application/json",
            None,
            &[],
            br#"{"error":"Origin no permitido; solo localhost."}"#,
        )
        .await;
        return;
    }

    let mut extra_headers: Vec<(&str, String)> = Vec::new();
    if let Some(origin) = origin_opt
        && origin != "null"
    {
        extra_headers.push(("Access-Control-Allow-Origin", origin.to_string()));
        extra_headers.push(("Vary", "Origin".to_string()));
    }
    let session_id = req
        .headers
        .get("mcp-session-id")
        .cloned()
        .unwrap_or_else(|| "facturador-mcp-local".to_string());

    match (req.method.as_str(), req.path.as_str()) {
        ("OPTIONS", "/mcp" | "/") => {
            extra_headers.push((
                "Access-Control-Allow-Methods",
                "POST, GET, DELETE, OPTIONS".to_string(),
            ));
            extra_headers.push((
                "Access-Control-Allow-Headers",
                "Content-Type, Accept, Mcp-Session-Id".to_string(),
            ));
            let _ =
                write_http_response(&mut stream, "204 No Content", "text/plain", None, &extra_headers, b"")
                    .await;
        }
        ("GET", "/health") => {
            let payload = json!({
                "status": "ok",
                "mode": "preload_only",
                "signing_allowed": false,
                "sending_allowed": false
            })
            .to_string();
            let _ = write_http_response(
                &mut stream,
                "200 OK",
                "application/json",
                None,
                &extra_headers,
                payload.as_bytes(),
            )
            .await;
        }
        ("GET", "/mcp" | "/") => {
            extra_headers.push(("Allow", "POST, DELETE, OPTIONS".to_string()));
            let _ = write_http_response(
                &mut stream,
                "405 Method Not Allowed",
                "application/json",
                None,
                &extra_headers,
                br#"{"error":"SSE GET no habilitado; usa POST /mcp con JSON-RPC."}"#,
            )
            .await;
        }
        ("DELETE", "/mcp" | "/") => {
            let _ =
                write_http_response(&mut stream, "204 No Content", "text/plain", None, &extra_headers, b"")
                    .await;
        }
        ("POST", "/mcp" | "/") => {
            let val: Value = match serde_json::from_slice(&req.body) {
                Ok(v) => v,
                Err(e) => {
                    let err_body = json!({
                        "jsonrpc": "2.0",
                        "id": null,
                        "error": { "code": -32700, "message": format!("JSON inválido: {e}") }
                    })
                    .to_string();
                    let _ = write_http_response(
                        &mut stream,
                        "400 Bad Request",
                        "application/json",
                        Some(&session_id),
                        &extra_headers,
                        err_body.as_bytes(),
                    )
                    .await;
                    return;
                }
            };

            match handler.handle_value(val) {
                Some(resp) => {
                    let body = serde_json::to_vec(&resp).unwrap_or_default();
                    let _ = write_http_response(
                        &mut stream,
                        "200 OK",
                        "application/json",
                        Some(&session_id),
                        &extra_headers,
                        &body,
                    )
                    .await;
                }
                None => {
                    let _ = write_http_response(
                        &mut stream,
                        "202 Accepted",
                        "application/json",
                        Some(&session_id),
                        &extra_headers,
                        b"",
                    )
                    .await;
                }
            }
        }
        _ => {
            let _ = write_http_response(
                &mut stream,
                "404 Not Found",
                "application/json",
                None,
                &extra_headers,
                br#"{"error":"Ruta no encontrada. Usa /mcp o /health."}"#,
            )
            .await;
        }
    }
}

async fn read_http_request(
    stream: &mut TcpStream,
) -> Result<Option<HttpRequest>, (&'static str, String)> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0_u8; 2048];
    let header_end;

    loop {
        let n = stream
            .read(&mut chunk)
            .await
            .map_err(|e| ("400 Bad Request", format!("Error de lectura: {e}")))?;
        if n == 0 {
            if buf.is_empty() {
                return Ok(None);
            }
            return Err(("400 Bad Request", "Conexión cerrada antes de completar headers.".to_string()));
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err(("431 Request Header Fields Too Large", "Headers demasiado grandes.".to_string()));
        }
    }

    let header_str = std::str::from_utf8(&buf[..header_end - 4])
        .map_err(|_| ("400 Bad Request", "Headers HTTP no son UTF-8 válido.".to_string()))?;
    let mut lines = header_str.split("\r\n");
    let request_line = lines
        .next()
        .ok_or(("400 Bad Request", "Falta línea de solicitud HTTP.".to_string()))?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or(("400 Bad Request", "Falta método HTTP.".to_string()))?
        .to_ascii_uppercase();
    let raw_target = parts
        .next()
        .ok_or(("400 Bad Request", "Falta ruta HTTP.".to_string()))?;
    let path = raw_target.split('?').next().unwrap_or("/").to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let mut body = buf[header_end..].to_vec();
    let is_chunked = headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));

    if is_chunked {
        while !chunked_terminado(&body) {
            if body.len() > MAX_BODY_BYTES {
                return Err(("413 Payload Too Large", "Cuerpo chunked excede límite.".to_string()));
            }
            let n = stream
                .read(&mut chunk)
                .await
                .map_err(|e| ("400 Bad Request", format!("Error leyendo cuerpo chunked: {e}")))?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body = decodificar_chunked(&body)?;
    } else if let Some(len_str) = headers.get("content-length") {
        let content_len = len_str
            .parse::<usize>()
            .map_err(|_| ("400 Bad Request", "Content-Length inválido.".to_string()))?;
        if content_len > MAX_BODY_BYTES {
            return Err(("413 Payload Too Large", "Cuerpo excede el máximo de 2 MiB.".to_string()));
        }
        while body.len() < content_len {
            let n = stream
                .read(&mut chunk)
                .await
                .map_err(|e| ("400 Bad Request", format!("Error leyendo cuerpo: {e}")))?;
            if n == 0 {
                return Err(("400 Bad Request", "Cuerpo HTTP truncado.".to_string()));
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body.truncate(content_len);
    }

    Ok(Some(HttpRequest {
        method,
        path,
        headers,
        body,
    }))
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn chunked_terminado(buf: &[u8]) -> bool {
    find_subslice(buf, b"0\r\n\r\n").is_some()
}

fn decodificar_chunked(raw: &[u8]) -> Result<Vec<u8>, (&'static str, String)> {
    let mut out = Vec::new();
    let mut idx = 0;
    while idx < raw.len() {
        let Some(rel_end) = find_subslice(&raw[idx..], b"\r\n") else {
            return Err(("400 Bad Request", "Chunk HTTP incompleto.".to_string()));
        };
        let size_line = std::str::from_utf8(&raw[idx..idx + rel_end])
            .map_err(|_| ("400 Bad Request", "Tamaño de chunk inválido.".to_string()))?;
        let hex_part = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(hex_part, 16)
            .map_err(|_| ("400 Bad Request", "Tamaño hexadecimal de chunk inválido.".to_string()))?;
        idx += rel_end + 2;
        if size == 0 {
            break;
        }
        if idx + size + 2 > raw.len() {
            return Err(("400 Bad Request", "Datos de chunk truncados.".to_string()));
        }
        if out.len() + size > MAX_BODY_BYTES {
            return Err(("413 Payload Too Large", "Cuerpo chunked excede límite.".to_string()));
        }
        out.extend_from_slice(&raw[idx..idx + size]);
        idx += size + 2;
    }
    Ok(out)
}

fn host_es_local(host: Option<&str>) -> bool {
    let Some(h) = host else {
        return true;
    };
    let lower = h.trim().to_ascii_lowercase();
    let name = if lower.starts_with('[') {
        lower.split(']').next().unwrap_or("").trim_start_matches('[')
    } else {
        lower.split(':').next().unwrap_or("")
    };
    matches!(name, "127.0.0.1" | "localhost" | "::1")
}

fn origin_es_local(origin: Option<&str>) -> bool {
    let Some(o) = origin else {
        return true;
    };
    let lower = o.trim().to_ascii_lowercase();
    lower == "null"
        || lower.starts_with("http://localhost")
        || lower.starts_with("http://127.0.0.1")
        || lower.starts_with("https://localhost")
        || lower.starts_with("https://127.0.0.1")
}

async fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    session_id: Option<&str>,
    extra_headers: &[(&str, String)],
    body: &[u8],
) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(sid) = session_id {
        head.push_str(&format!("Mcp-Session-Id: {sid}\r\n"));
    }
    for (k, v) in extra_headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    if !body.is_empty() {
        stream.write_all(body).await?;
    }
    stream.flush().await
}
