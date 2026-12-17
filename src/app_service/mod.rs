//! Servicios de aplicación que orquestan dominio, firma, SOAP, SQLite, RIDE y correo.

mod csv_io;
mod emision;
mod reconstruccion;
#[cfg(test)]
mod tests;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use thiserror::Error;
use tracing::info;

use crate::sri::error::SriError;
use crate::sri::firma::CertificadoFirma;
use crate::sri::soap::ClienteSri;
use crate::ride::RideError;
use crate::email::EmailError;
use crate::storage::{CampoRutaEmisor, SqliteStorage, StorageError};
use crate::storage::secrets::{AlmacenSecretos, SECRETO_P12_PASSWORD};

pub use csv_io::{
    exportar_clientes_csv, exportar_productos_csv, exportar_todos_clientes_csv_desde_db,
    exportar_todos_productos_csv_desde_db, importar_clientes_csv, importar_productos_csv,
};
pub use emision::{
    ResultadoFlujoEmision, SolicitudComprobante, SolicitudEmision, SolicitudNotaCredito,
    SolicitudRetencion, armar_borrador_factura, emitir_comprobante_con_cliente,
    emitir_factura_completa, emitir_factura_completa_con_cliente, generar_ride_desde_registro,
    reconsultar_autorizacion_factura, reconsultar_autorizacion_factura_con_cliente,
    reenviar_factura_al_sri, reenviar_factura_al_sri_con_cliente, reenviar_factura_email,
};
pub use reconstruccion::{
    ComprobanteDuplicado, DatosDuplicacion, cargar_comprobante_para_duplicar,
    cargar_detalles_para_duplicar,
};

#[cfg(test)]
use crate::domain::{
    CampoAdicional, DetalleFactura, FacturaBorrador, FormaPago, ImpuestoRetencion,
    NotaCreditoBorrador, RetencionBorrador, TarifaIva, TipoComprobante, TipoIdentificacion,
};
#[cfg(test)]
use crate::sri::firma::AlgoritmoFirma;
#[cfg(test)]
use crate::storage::models::{Cliente, ConfigEmisor, EstadoFactura, FacturaRegistro, Producto};
#[cfg(test)]
use emision::codigo_numerico_8_digitos;
#[cfg(test)]
use reconstruccion::{
    leer_xml_registro, reconstruir_borrador_desde_xml, reconstruir_comprobante_desde_registro,
    tarifa_from_codigo_porcentaje, tipo_id_from_codigo,
};
#[cfg(test)]
use rust_decimal::Decimal;

/// Errores tipados de la capa de servicios de aplicación.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    Configuracion(String),

    #[error("{0}")]
    Validacion(String),

    #[error("{0}")]
    Certificado(String),

    #[error(transparent)]
    Storage(#[from] StorageError),

    #[error(transparent)]
    Sri(#[from] SriError),

    #[error(transparent)]
    Ride(#[from] RideError),

    #[error(transparent)]
    Email(#[from] EmailError),

    #[error("error de entrada/salida: {0}")]
    Io(String),

    #[error("{0}")]
    Otro(String),
}

/// Resumen de importación de catálogos CSV.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumenImportacionCsv {
    pub importados: usize,
    pub omitidos: usize,
}

/// Contenedor de servicios de aplicación que centraliza dependencias y ejecución asíncrona.
#[derive(Clone)]
pub struct AppServices {
    pub db: Arc<SqliteStorage>,
    pub secretos: Arc<AlmacenSecretos>,
    pub cliente_sri: ClienteSri,
}

impl AppServices {
    pub fn nuevo(
        db: Arc<SqliteStorage>,
        secretos: Arc<AlmacenSecretos>,
    ) -> Result<Self, AppError> {
        let cliente_sri = ClienteSri::nuevo()?;
        Ok(Self {
            db,
            secretos,
            cliente_sri,
        })
    }

    pub fn con_cliente(
        db: Arc<SqliteStorage>,
        secretos: Arc<AlmacenSecretos>,
        cliente_sri: ClienteSri,
    ) -> Self {
        Self {
            db,
            secretos,
            cliente_sri,
        }
    }

    pub async fn emitir_factura(
        &self,
        solicitud: SolicitudEmision,
    ) -> Result<ResultadoFlujoEmision, AppError> {
        self.emitir_comprobante(SolicitudComprobante::Factura(solicitud))
            .await
    }

    pub async fn emitir_comprobante(
        &self,
        solicitud: SolicitudComprobante,
    ) -> Result<ResultadoFlujoEmision, AppError> {
        emitir_comprobante_con_cliente(
            Arc::clone(&self.db),
            Arc::clone(&self.secretos),
            solicitud,
            &self.cliente_sri,
            Duration::from_secs(2),
        )
        .await
    }

    pub async fn reenviar_factura_sri(
        &self,
        clave_acceso: String,
    ) -> Result<ResultadoFlujoEmision, AppError> {
        reenviar_factura_al_sri_con_cliente(
            Arc::clone(&self.db),
            clave_acceso,
            &self.cliente_sri,
            Duration::from_secs(2),
        )
        .await
    }

    pub async fn reconsultar_autorizacion(
        &self,
        clave_acceso: String,
    ) -> Result<ResultadoFlujoEmision, AppError> {
        reconsultar_autorizacion_factura_con_cliente(
            Arc::clone(&self.db),
            clave_acceso,
            &self.cliente_sri,
        )
        .await
    }

    pub async fn reenviar_email(
        &self,
        clave_acceso: String,
        correo_destino_override: Option<String>,
    ) -> Result<(), AppError> {
        reenviar_factura_email(
            Arc::clone(&self.db),
            Arc::clone(&self.secretos),
            clave_acceso,
            correo_destino_override,
        )
        .await
    }

    pub async fn generar_ride(&self, clave_acceso: String) -> Result<PathBuf, AppError> {
        let db = Arc::clone(&self.db);
        run_blocking(move || generar_ride_desde_registro(&db, &clave_acceso)).await
    }

    pub async fn verificar_y_guardar_p12(
        &self,
        path: String,
        password: String,
    ) -> Result<(InfoCertificado, bool), AppError> {
        let db = Arc::clone(&self.db);
        let secretos = Arc::clone(&self.secretos);
        run_blocking(move || {
            let info = inspeccionar_p12(&path, &password)?;
            let persisted = secretos
                .guardar(SECRETO_P12_PASSWORD, &password)
                .map_err(AppError::Otro)?;
            let emisor_actualizado = db.actualizar_ruta_emisor(CampoRutaEmisor::P12, &path)?;
            info!(
                titular = %info.titular,
                persisted_en_keyring = persisted,
                emisor_actualizado,
                "Certificado .p12 verificado"
            );
            Ok((info, persisted))
        })
        .await
    }

    pub async fn importar_clientes_csv_archivo(
        &self,
        path: PathBuf,
    ) -> Result<ResumenImportacionCsv, AppError> {
        let db = Arc::clone(&self.db);
        run_blocking(move || {
            let contenido =
                fs::read_to_string(&path).map_err(|e| AppError::Io(e.to_string()))?;
            importar_clientes_csv(&db, &contenido)
        })
        .await
    }

    pub async fn importar_productos_csv_archivo(
        &self,
        path: PathBuf,
    ) -> Result<ResumenImportacionCsv, AppError> {
        let db = Arc::clone(&self.db);
        run_blocking(move || {
            let contenido =
                fs::read_to_string(&path).map_err(|e| AppError::Io(e.to_string()))?;
            importar_productos_csv(&db, &contenido)
        })
        .await
    }

    pub async fn exportar_todos_clientes_csv(&self) -> Result<String, AppError> {
        let db = Arc::clone(&self.db);
        run_blocking(move || exportar_todos_clientes_csv_desde_db(&db)).await
    }

    pub async fn exportar_todos_productos_csv(&self) -> Result<String, AppError> {
        let db = Arc::clone(&self.db);
        run_blocking(move || exportar_todos_productos_csv_desde_db(&db)).await
    }
}

pub(super) async fn run_blocking<F, T>(f: F) -> Result<T, AppError>
where
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Otro(format!("error en tarea de fondo: {e}")))?
}

/// Metadatos legibles de un certificado `.p12` para mostrar en Configuración.
#[derive(Debug, Clone)]
pub struct InfoCertificado {
    pub titular: String,
    pub emisor: String,
    pub serial_decimal: String,
    pub valido_desde: String,
    pub valido_hasta: String,
}

/// Lee un archivo `.p12` con su contraseña y extrae titular, emisor y vigencia.
pub fn inspeccionar_p12(path: &str, password: &str) -> Result<InfoCertificado, AppError> {
    let bytes =
        fs::read(path).map_err(|e| AppError::Certificado(format!("no se pudo leer el archivo .p12: {e}")))?;
    let cert = CertificadoFirma::desde_p12(&bytes, password).map_err(|e| {
        AppError::Certificado(format!("no se pudo abrir el .p12 (¿contraseña incorrecta?): {e}"))
    })?;

    let titular = cert
        .certificado
        .subject_name()
        .entries()
        .filter_map(|e| {
            let k = e.object().nid().short_name().ok()?;
            let v = std::str::from_utf8(e.data().as_slice()).ok()?;
            Some(format!("{k}={v}"))
        })
        .collect::<Vec<_>>()
        .join(", ");

    let emisor = cert.issuer_rfc2253()?;
    let serial_decimal = cert.serial_decimal()?;
    let valido_desde = cert.certificado.not_before().to_string();
    let valido_hasta = cert.certificado.not_after().to_string();

    Ok(InfoCertificado {
        titular,
        emisor,
        serial_decimal,
        valido_desde,
        valido_hasta,
    })
}

