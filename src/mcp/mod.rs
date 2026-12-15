//! Servidor MCP (Model Context Protocol) integrado para agentes de IA.
//!
//! Alcance de seguridad estricto:
//! - Únicamente consulta de catálogos/estado y pre-carga de borradores/catálogos.
//! - Prohibido y ausente por diseño cualquier permiso de firma electrónica (`.p12`),
//!   envío al SRI (Pruebas o Producción), consumo de secuenciales o envío SMTP.

pub mod handler;
#[cfg(test)]
mod tests;
pub mod transport;
pub mod types;

pub use handler::{
    MCP_SERVER_NAME, MCP_SERVER_VERSION, McpHandler, consumir_borrador_pendiente,
    definicion_herramientas, leer_config_mcp_db,
};
pub use transport::{
    McpHttpServer, ejecutar_mcp_stdio_io, ejecutar_mcp_stdio_sistema, ejecutar_servidor_http_ui,
};
pub use types::{
    BorradorFacturaPrecargada, BorradorNotaCreditoPrecargada, BorradorPrecargado,
    BorradorRetencionPrecargada, DatosBorradorPrecargado, MCP_DEFAULT_PORT, McpUiEvent,
    PREF_MCP_BORRADOR_PENDIENTE, PREF_MCP_BORRADOR_ULTIMO, PREF_MCP_HABILITADO, PREF_MCP_PUERTO,
};

/// Genera la configuración JSON sugerida para clientes MCP vía HTTP Streamable local.
pub fn snippet_config_http(puerto: u16) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "mcpServers": {
            "facturador-sri": {
                "url": format!("http://127.0.0.1:{puerto}/mcp")
            }
        }
    }))
    .unwrap_or_default()
}

/// Genera la configuración JSON sugerida para clientes MCP vía Stdio (`--mcp`).
pub fn snippet_config_stdio(ruta_binario: &str) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "mcpServers": {
            "facturador-sri": {
                "command": ruta_binario,
                "args": ["--mcp"]
            }
        }
    }))
    .unwrap_or_default()
}
