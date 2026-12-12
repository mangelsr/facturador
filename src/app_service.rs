//! Servicios de aplicación que orquestan dominio, firma, SOAP, SQLite, RIDE y correo.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::NaiveDate;
use oxixml_dom::build;
use rust_decimal::Decimal;
use thiserror::Error;
use tracing::{error, info, warn};

use crate::domain::identificacion::{validar_identificacion, validar_ruc};
use crate::domain::{
    CampoAdicional, ComprobanteBorrador, DetalleFactura, FacturaBorrador, FormaPago,
    ImpuestoRetencion, NotaCreditoBorrador, RetencionBorrador, TarifaIva, TipoComprobante,
    TipoIdentificacion, redondear_2,
};
use crate::email::{AdjuntoFacturaEmail, EmailError, enviar_factura_email};
use crate::ride::{
    DatosRideComprobante, RideError, generar_ride_comprobante_pdf,
    generar_y_guardar_ride_comprobante,
};
use crate::sri::clave_acceso::{DatosClaveAcceso, generar_clave_acceso};
use crate::sri::error::SriError;
use crate::sri::firma::{AlgoritmoFirma, CertificadoFirma, firmar_xml_xades_bes};
use crate::sri::soap::{
    ClienteSri, EstadoAutorizacion, EstadoRecepcion, MensajeSri, ResultadoEmisionSri,
};
use crate::sri::xml::generar_xml_comprobante;
use crate::storage::{SqliteStorage, StorageError};
use crate::storage::models::{
    Cliente, ConfigEmisor, EstadoFactura, FacturaRegistro, MensajeSriGuardado, Producto,
};
use crate::storage::secrets::{AlmacenSecretos, SECRETO_P12_PASSWORD, SECRETO_SMTP_PASSWORD};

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
        let secretos = Arc::clone(&self.secretos);
        run_blocking(move || {
            let info = inspeccionar_p12(&path, &password)?;
            let persisted = secretos
                .guardar(SECRETO_P12_PASSWORD, &password)
                .map_err(AppError::Otro)?;
            info!(
                titular = %info.titular,
                persisted_en_keyring = persisted,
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
}

async fn run_blocking<F, T>(f: F) -> Result<T, AppError>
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

/// Parámetros de UI para emitir una factura nueva.
#[derive(Debug, Clone)]
pub struct SolicitudEmision {
    pub establecimiento: String,
    pub punto_emision: String,
    pub fecha_emision: NaiveDate,
    pub tipo_identificacion_comprador: TipoIdentificacion,
    pub razon_social_comprador: String,
    pub identificacion_comprador: String,
    pub direccion_comprador: Option<String>,
    pub correo_comprador: Option<String>,
    pub cliente_id: Option<i64>,
    pub guardar_cliente: bool,
    pub forma_pago_codigo: String,
    pub plazo_dias: u32,
    pub propina: Decimal,
    pub formas_pago: Vec<FormaPago>,
    pub detalles: Vec<DetalleFactura>,
    pub info_adicional: Vec<CampoAdicional>,
    pub algoritmo_firma: AlgoritmoFirma,
    pub enviar_por_correo: bool,
}

/// Parámetros de UI para emitir una Nota de Crédito (`04`).
#[derive(Debug, Clone)]
pub struct SolicitudNotaCredito {
    pub establecimiento: String,
    pub punto_emision: String,
    pub fecha_emision: NaiveDate,
    pub tipo_identificacion_comprador: TipoIdentificacion,
    pub razon_social_comprador: String,
    pub identificacion_comprador: String,
    pub correo_comprador: Option<String>,
    pub cod_doc_modificado: String,
    pub num_doc_modificado: String,
    pub fecha_emision_doc_sustento: NaiveDate,
    pub motivo: String,
    pub detalles: Vec<DetalleFactura>,
    pub info_adicional: Vec<CampoAdicional>,
    pub algoritmo_firma: AlgoritmoFirma,
    pub enviar_por_correo: bool,
}

/// Parámetros de UI para emitir un Comprobante de Retención (`07`).
#[derive(Debug, Clone)]
pub struct SolicitudRetencion {
    pub establecimiento: String,
    pub punto_emision: String,
    pub fecha_emision: NaiveDate,
    pub tipo_identificacion_sujeto: TipoIdentificacion,
    pub razon_social_sujeto: String,
    pub identificacion_sujeto: String,
    pub correo_sujeto: Option<String>,
    pub periodo_fiscal: String,
    pub impuestos: Vec<ImpuestoRetencion>,
    pub info_adicional: Vec<CampoAdicional>,
    pub algoritmo_firma: AlgoritmoFirma,
    pub enviar_por_correo: bool,
}

/// Solicitud unificada para emitir cualquier tipo de comprobante soportado.
#[derive(Debug, Clone)]
pub enum SolicitudComprobante {
    Factura(SolicitudEmision),
    NotaCredito(SolicitudNotaCredito),
    Retencion(SolicitudRetencion),
}

impl SolicitudComprobante {
    pub fn tipo(&self) -> TipoComprobante {
        match self {
            Self::Factura(_) => TipoComprobante::Factura,
            Self::NotaCredito(_) => TipoComprobante::NotaCredito,
            Self::Retencion(_) => TipoComprobante::Retencion,
        }
    }

    pub fn establecimiento(&self) -> &str {
        match self {
            Self::Factura(s) => &s.establecimiento,
            Self::NotaCredito(s) => &s.establecimiento,
            Self::Retencion(s) => &s.establecimiento,
        }
    }

    pub fn punto_emision(&self) -> &str {
        match self {
            Self::Factura(s) => &s.punto_emision,
            Self::NotaCredito(s) => &s.punto_emision,
            Self::Retencion(s) => &s.punto_emision,
        }
    }

    pub fn algoritmo_firma(&self) -> AlgoritmoFirma {
        match self {
            Self::Factura(s) => s.algoritmo_firma,
            Self::NotaCredito(s) => s.algoritmo_firma,
            Self::Retencion(s) => s.algoritmo_firma,
        }
    }

    pub fn enviar_por_correo(&self) -> bool {
        match self {
            Self::Factura(s) => s.enviar_por_correo,
            Self::NotaCredito(s) => s.enviar_por_correo,
            Self::Retencion(s) => s.enviar_por_correo,
        }
    }
}

/// Resultado consolidado del flujo completo de emisión.
#[derive(Debug, Clone)]
pub struct ResultadoFlujoEmision {
    pub clave_acceso: String,
    pub numero_factura: String,
    pub estado: EstadoFactura,
    pub mensajes: Vec<String>,
    pub ride_pdf_path: Option<String>,
    pub correo_enviado: bool,
    pub nota_correo: Option<String>,
}

fn map_mensajes_sri(msgs: &[MensajeSri]) -> Vec<MensajeSriGuardado> {
    msgs.iter()
        .map(|m| MensajeSriGuardado {
            identificador: m.identificador.clone(),
            mensaje: m.mensaje.clone(),
            informacion_adicional: m.informacion_adicional.clone(),
            tipo: m.tipo.clone(),
        })
        .collect()
}

fn formatear_mensajes(msgs: &[MensajeSri]) -> Vec<String> {
    msgs.iter()
        .map(|m| match &m.informacion_adicional {
            Some(extra) => format!("[{} - {}] {}: {}", m.tipo, m.identificador, m.mensaje, extra),
            None => format!("[{} - {}] {}", m.tipo, m.identificador, m.mensaje),
        })
        .collect()
}

fn codigo_numerico_8_digitos() -> Result<String, AppError> {
    let mut buf = [0_u8; 4];
    openssl::rand::rand_bytes(&mut buf)
        .map_err(|e| AppError::Otro(format!("error generando código numérico seguro: {e}")))?;
    let raw = u32::from_be_bytes(buf);
    let val = (raw % 90_000_000) + 10_000_000;
    Ok(format!("{val:08}"))
}

/// Construye un `FacturaBorrador` desde la configuración del emisor y una solicitud.
pub fn armar_borrador_factura(
    emisor: &ConfigEmisor,
    solicitud: &SolicitudEmision,
    secuencial_num: u32,
) -> Result<FacturaBorrador, AppError> {
    let codigo_numerico = codigo_numerico_8_digitos()?;
    let clave_acceso = generar_clave_acceso(&DatosClaveAcceso {
        fecha_emision: solicitud.fecha_emision,
        codigo_documento: "01".to_string(),
        ruc_emisor: emisor.ruc.clone(),
        ambiente: emisor.ambiente,
        establecimiento: solicitud.establecimiento.clone(),
        punto_emision: solicitud.punto_emision.clone(),
        secuencial: secuencial_num,
        codigo_numerico,
    })?;

    let secuencial = format!("{secuencial_num:09}");

    let formas_pago = if solicitud.formas_pago.is_empty() {
        vec![FormaPago {
            codigo: solicitud.forma_pago_codigo.clone(),
            total: None,
            plazo: solicitud.plazo_dias,
            unidad_tiempo: "dias".to_string(),
        }]
    } else {
        solicitud.formas_pago.clone()
    };

    Ok(FacturaBorrador {
        ambiente: emisor.ambiente,
        razon_social_emisor: emisor.razon_social.clone(),
        nombre_comercial_emisor: emisor.nombre_comercial.clone(),
        ruc_emisor: emisor.ruc.clone(),
        clave_acceso,
        establecimiento: solicitud.establecimiento.clone(),
        punto_emision: solicitud.punto_emision.clone(),
        secuencial,
        dir_matriz: emisor.dir_matriz.clone(),
        dir_establecimiento: emisor.dir_establecimiento.clone(),
        contribuyente_especial: emisor.contribuyente_especial.clone(),
        obligado_contabilidad: emisor.obligado_contabilidad,
        contribuyente_rimpe: emisor.contribuyente_rimpe.clone(),
        agente_retencion: emisor.agente_retencion.clone(),
        fecha_emision: solicitud.fecha_emision,
        tipo_identificacion_comprador: solicitud.tipo_identificacion_comprador,
        razon_social_comprador: solicitud.razon_social_comprador.clone(),
        identificacion_comprador: solicitud.identificacion_comprador.clone(),
        direccion_comprador: solicitud.direccion_comprador.clone(),
        correo_comprador: solicitud.correo_comprador.clone(),
        propina: solicitud.propina,
        formas_pago,
        detalles: solicitud.detalles.clone(),
        info_adicional: solicitud.info_adicional.clone(),
    })
}

fn armar_borrador_nota_credito(
    emisor: &ConfigEmisor,
    solicitud: &SolicitudNotaCredito,
    secuencial_num: u32,
) -> Result<NotaCreditoBorrador, AppError> {
    let codigo_numerico = codigo_numerico_8_digitos()?;
    let clave_acceso = generar_clave_acceso(&DatosClaveAcceso {
        fecha_emision: solicitud.fecha_emision,
        codigo_documento: "04".to_string(),
        ruc_emisor: emisor.ruc.clone(),
        ambiente: emisor.ambiente,
        establecimiento: solicitud.establecimiento.clone(),
        punto_emision: solicitud.punto_emision.clone(),
        secuencial: secuencial_num,
        codigo_numerico,
    })?;

    Ok(NotaCreditoBorrador {
        ambiente: emisor.ambiente,
        razon_social_emisor: emisor.razon_social.clone(),
        nombre_comercial_emisor: emisor.nombre_comercial.clone(),
        ruc_emisor: emisor.ruc.clone(),
        clave_acceso,
        establecimiento: solicitud.establecimiento.clone(),
        punto_emision: solicitud.punto_emision.clone(),
        secuencial: format!("{secuencial_num:09}"),
        dir_matriz: emisor.dir_matriz.clone(),
        dir_establecimiento: emisor.dir_establecimiento.clone(),
        contribuyente_especial: emisor.contribuyente_especial.clone(),
        obligado_contabilidad: emisor.obligado_contabilidad,
        contribuyente_rimpe: emisor.contribuyente_rimpe.clone(),
        agente_retencion: emisor.agente_retencion.clone(),
        fecha_emision: solicitud.fecha_emision,
        tipo_identificacion_comprador: solicitud.tipo_identificacion_comprador,
        razon_social_comprador: solicitud.razon_social_comprador.clone(),
        identificacion_comprador: solicitud.identificacion_comprador.clone(),
        correo_comprador: solicitud.correo_comprador.clone(),
        cod_doc_modificado: solicitud.cod_doc_modificado.clone(),
        num_doc_modificado: solicitud.num_doc_modificado.clone(),
        fecha_emision_doc_sustento: solicitud.fecha_emision_doc_sustento,
        motivo: solicitud.motivo.clone(),
        detalles: solicitud.detalles.clone(),
        info_adicional: solicitud.info_adicional.clone(),
    })
}

fn armar_borrador_retencion(
    emisor: &ConfigEmisor,
    solicitud: &SolicitudRetencion,
    secuencial_num: u32,
) -> Result<RetencionBorrador, AppError> {
    let codigo_numerico = codigo_numerico_8_digitos()?;
    let clave_acceso = generar_clave_acceso(&DatosClaveAcceso {
        fecha_emision: solicitud.fecha_emision,
        codigo_documento: "07".to_string(),
        ruc_emisor: emisor.ruc.clone(),
        ambiente: emisor.ambiente,
        establecimiento: solicitud.establecimiento.clone(),
        punto_emision: solicitud.punto_emision.clone(),
        secuencial: secuencial_num,
        codigo_numerico,
    })?;

    Ok(RetencionBorrador {
        ambiente: emisor.ambiente,
        razon_social_emisor: emisor.razon_social.clone(),
        nombre_comercial_emisor: emisor.nombre_comercial.clone(),
        ruc_emisor: emisor.ruc.clone(),
        clave_acceso,
        establecimiento: solicitud.establecimiento.clone(),
        punto_emision: solicitud.punto_emision.clone(),
        secuencial: format!("{secuencial_num:09}"),
        dir_matriz: emisor.dir_matriz.clone(),
        dir_establecimiento: emisor.dir_establecimiento.clone(),
        contribuyente_especial: emisor.contribuyente_especial.clone(),
        obligado_contabilidad: emisor.obligado_contabilidad,
        contribuyente_rimpe: emisor.contribuyente_rimpe.clone(),
        agente_retencion: emisor.agente_retencion.clone(),
        fecha_emision: solicitud.fecha_emision,
        tipo_identificacion_sujeto: solicitud.tipo_identificacion_sujeto,
        razon_social_sujeto: solicitud.razon_social_sujeto.clone(),
        identificacion_sujeto: solicitud.identificacion_sujeto.clone(),
        correo_sujeto: solicitud.correo_sujeto.clone(),
        periodo_fiscal: solicitud.periodo_fiscal.clone(),
        impuestos: solicitud.impuestos.clone(),
        info_adicional: solicitud.info_adicional.clone(),
    })
}

fn armar_comprobante_borrador(
    emisor: &ConfigEmisor,
    solicitud: &SolicitudComprobante,
    secuencial_num: u32,
) -> Result<ComprobanteBorrador, AppError> {
    match solicitud {
        SolicitudComprobante::Factura(s) => {
            Ok(ComprobanteBorrador::Factura(armar_borrador_factura(emisor, s, secuencial_num)?))
        }
        SolicitudComprobante::NotaCredito(s) => Ok(ComprobanteBorrador::NotaCredito(
            armar_borrador_nota_credito(emisor, s, secuencial_num)?,
        )),
        SolicitudComprobante::Retencion(s) => Ok(ComprobanteBorrador::Retencion(
            armar_borrador_retencion(emisor, s, secuencial_num)?,
        )),
    }
}

fn validar_precondiciones_comprobante(
    db: &SqliteStorage,
    emisor: &ConfigEmisor,
    solicitud: &SolicitudComprobante,
) -> Result<(), AppError> {
    validar_ruc(&emisor.ruc)
        .map_err(|e| AppError::Validacion(format!("RUC emisor inválido: {e}")))?;

    match solicitud {
        SolicitudComprobante::Factura(s) => {
            validar_identificacion(s.tipo_identificacion_comprador, &s.identificacion_comprador)
                .map_err(|e| AppError::Validacion(format!("identificación del comprador: {e}")))?;
            if s.razon_social_comprador.trim().is_empty() {
                return Err(AppError::Validacion(
                    "la razón social del comprador no puede estar vacía".to_string(),
                ));
            }
        }
        SolicitudComprobante::NotaCredito(s) => {
            validar_identificacion(s.tipo_identificacion_comprador, &s.identificacion_comprador)
                .map_err(|e| AppError::Validacion(format!("identificación del comprador: {e}")))?;
            if s.razon_social_comprador.trim().is_empty() {
                return Err(AppError::Validacion(
                    "la razón social del comprador no puede estar vacía".to_string(),
                ));
            }
        }
        SolicitudComprobante::Retencion(s) => {
            validar_identificacion(s.tipo_identificacion_sujeto, &s.identificacion_sujeto)
                .map_err(|e| AppError::Validacion(format!("identificación del sujeto: {e}")))?;
            if s.razon_social_sujeto.trim().is_empty() {
                return Err(AppError::Validacion(
                    "la razón social del sujeto retenido no puede estar vacía".to_string(),
                ));
            }
        }
    }

    let estab = solicitud.establecimiento();
    let pto = solicitud.punto_emision();
    let punto_activo = db
        .listar_puntos_emision()?
        .into_iter()
        .any(|p| p.activo && p.establecimiento == estab && p.punto_emision == pto);
    if !punto_activo {
        return Err(AppError::Storage(StorageError::PuntoEmisionNoEncontrado(
            estab.to_string(),
            pto.to_string(),
        )));
    }

    let prueba = armar_comprobante_borrador(emisor, solicitud, 1)?;
    let _ = generar_xml_comprobante(&prueba)?;
    Ok(())
}

async fn procesar_respuesta_emision_sri(
    db: Arc<SqliteStorage>,
    secretos: Option<Arc<AlmacenSecretos>>,
    emisor: ConfigEmisor,
    comprobante: ComprobanteBorrador,
    xml_firmado: String,
    res_sri: ResultadoEmisionSri,
    enviar_por_correo: bool,
) -> Result<ResultadoFlujoEmision, AppError> {
    let clave_acceso = comprobante.clave_acceso().to_string();
    let numero_factura = format!(
        "{}-{}-{}",
        comprobante.establecimiento(),
        comprobante.punto_emision(),
        comprobante.secuencial()
    );
    let mut mensajes_legibles = formatear_mensajes(&res_sri.recepcion.mensajes);
    let mut mensajes_guardados = map_mensajes_sri(&res_sri.recepcion.mensajes);

    if res_sri.recepcion.estado != EstadoRecepcion::Recibida {
        let estado = EstadoFactura::Devuelta;
        let clave_upd = clave_acceso.clone();
        let msgs_db = mensajes_guardados.clone();
        let db_upd = Arc::clone(&db);
        run_blocking(move || {
            db_upd
                .actualizar_estado_factura(&clave_upd, estado, None, None, &msgs_db)
                .map_err(AppError::from)
        })
        .await?;
        warn!(clave_acceso = %clave_acceso, "Comprobante devuelto en recepción SRI");
        return Ok(ResultadoFlujoEmision {
            clave_acceso,
            numero_factura,
            estado,
            mensajes: mensajes_legibles,
            ride_pdf_path: None,
            correo_enviado: false,
            nota_correo: None,
        });
    }

    let mut estado_final = EstadoFactura::Recibida;
    let mut num_auth = None;
    let mut fecha_auth = None;
    let mut xml_autorizado_str = None;

    if let Some(auth) = res_sri.autorizacion {
        mensajes_legibles.extend(formatear_mensajes(&auth.mensajes));
        mensajes_guardados.extend(map_mensajes_sri(&auth.mensajes));
        num_auth = auth.numero_autorizacion;
        fecha_auth = auth.fecha_autorizacion;
        xml_autorizado_str = auth.comprobante_xml;
        estado_final = match auth.estado {
            EstadoAutorizacion::Autorizado => EstadoFactura::Autorizado,
            EstadoAutorizacion::NoAutorizado => EstadoFactura::NoAutorizado,
            EstadoAutorizacion::EnProceso | EstadoAutorizacion::Otro(_) => EstadoFactura::Recibida,
        };
    }

    info!(
        clave_acceso = %clave_acceso,
        numero_factura = %numero_factura,
        tipo = comprobante.tipo().codigo(),
        estado = estado_final.as_str(),
        "Respuesta SRI procesada"
    );

    let clave_upd = clave_acceso.clone();
    let num_auth_upd = num_auth.clone();
    let fecha_auth_upd = fecha_auth.clone();
    let msgs_upd = mensajes_guardados.clone();
    let db_upd = Arc::clone(&db);
    run_blocking(move || {
        db_upd
            .actualizar_estado_factura(
                &clave_upd,
                estado_final,
                num_auth_upd.as_deref(),
                fecha_auth_upd.as_deref(),
                &msgs_upd,
            )
            .map_err(AppError::from)
    })
    .await?;

    let mut ride_pdf_path = None;
    let mut correo_enviado = false;
    let mut nota_correo = None;

    if estado_final == EstadoFactura::Autorizado {
        let db_files = Arc::clone(&db);
        let emisor_files = emisor.clone();
        let comp_files = comprobante.clone();
        let num_auth_files = num_auth.clone();
        let fecha_auth_files = fecha_auth.clone();
        let xml_auth_final = xml_autorizado_str.unwrap_or(xml_firmado);
        let xml_auth_for_mail = xml_auth_final.clone();

        let (pdf_path, pdf_bytes_opt, importe_total) = run_blocking(move || {
            let (_, _, _, importe_total) = comp_files
                .calcular_resumen_monetario()
                .map_err(AppError::Validacion)?;
            let xml_auth_path = db_files.rutas.guardar_xml_autorizado(
                comp_files.ambiente(),
                comp_files.fecha_emision(),
                comp_files.clave_acceso(),
                &xml_auth_final,
            )?;

            let logo_p = emisor_files.logo_path.as_deref().map(PathBuf::from);
            let pdf_path = generar_y_guardar_ride_comprobante(
                &db_files.rutas,
                &DatosRideComprobante {
                    comprobante: &comp_files,
                    numero_autorizacion: num_auth_files.as_deref(),
                    fecha_autorizacion: fecha_auth_files.as_deref(),
                    logo_path: logo_p.as_deref(),
                },
            )?;

            let pdf_path_str = pdf_path.to_string_lossy().to_string();
            db_files.actualizar_archivos_factura(
                comp_files.clave_acceso(),
                None,
                Some(&xml_auth_path.to_string_lossy()),
                Some(&pdf_path_str),
            )?;

            let pdf_bytes = if enviar_por_correo {
                Some(fs::read(&pdf_path).map_err(|e| AppError::Io(e.to_string()))?)
            } else {
                None
            };
            Ok((pdf_path_str, pdf_bytes, importe_total))
        })
        .await?;

        ride_pdf_path = Some(pdf_path);

        if enviar_por_correo
            && let Some(secretos) = secretos
            && let Some(pdf_bytes) = pdf_bytes_opt
            && let Some(correo_dest) = comprobante
                .correo_receptor()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        {
            let db_smtp = Arc::clone(&db);
            let sec_smtp = Arc::clone(&secretos);
            let (smtp_opt, smtp_pass_opt) = run_blocking(move || {
                let smtp = db_smtp.obtener_smtp()?;
                let pass = sec_smtp
                    .obtener(SECRETO_SMTP_PASSWORD)
                    .map_err(AppError::Otro)?;
                Ok((smtp, pass))
            })
            .await?;

            match (smtp_opt, smtp_pass_opt) {
                (Some(smtp_cfg), Some(smtp_pass)) if smtp_cfg.habilitado => {
                    let total_str = format!("{:.2}", redondear_2(importe_total));
                    let fecha_str = comprobante.fecha_emision().format("%d/%m/%Y").to_string();
                    match enviar_factura_email(
                        &smtp_cfg,
                        &smtp_pass,
                        &AdjuntoFacturaEmail {
                            destinatario: correo_dest,
                            nombre_destinatario: comprobante.razon_social_receptor(),
                            razon_social_emisor: comprobante.razon_social_emisor(),
                            numero_factura: &numero_factura,
                            clave_acceso: &clave_acceso,
                            fecha_emision: &fecha_str,
                            importe_total: &total_str,
                            xml_autorizado: xml_auth_for_mail.as_bytes(),
                            ride_pdf: &pdf_bytes,
                        },
                    )
                    .await
                    {
                        Ok(()) => {
                            correo_enviado = true;
                            let db_mail = Arc::clone(&db);
                            let clave_mail = clave_acceso.clone();
                            if let Err(e) = run_blocking(move || {
                                db_mail
                                    .marcar_correo_enviado(&clave_mail, true)
                                    .map_err(AppError::from)
                            })
                            .await
                            {
                                warn!(clave_acceso = %clave_acceso, error = %e, "No se pudo marcar correo_enviado en SQLite");
                            }
                        }
                        Err(e) => {
                            warn!(clave_acceso = %clave_acceso, error = %e, "Falló envío SMTP automático");
                            nota_correo = Some(format!("Autorizada, pero falló envío SMTP: {e}"));
                        }
                    }
                }
                _ => {
                    nota_correo = Some(
                        "Autorizada. SMTP no configurado/habilitado; puedes reenviar luego desde Historial."
                            .to_string(),
                    );
                }
            }
        }
    }

    Ok(ResultadoFlujoEmision {
        clave_acceso,
        numero_factura,
        estado: estado_final,
        mensajes: mensajes_legibles,
        ride_pdf_path,
        correo_enviado,
        nota_correo,
    })
}

/// Ejecuta el flujo completo para cualquier tipo de comprobante (`01`, `04`, `07`).
pub async fn emitir_comprobante_con_cliente(
    db: Arc<SqliteStorage>,
    secretos: Arc<AlmacenSecretos>,
    solicitud: SolicitudComprobante,
    cliente_sri: &ClienteSri,
    espera_entre_intentos: Duration,
) -> Result<ResultadoFlujoEmision, AppError> {
    let enviar_por_correo = solicitud.enviar_por_correo();
    let db_prep = Arc::clone(&db);
    let sec_prep = Arc::clone(&secretos);

    let (emisor, comprobante, xml_firmado) = run_blocking(move || {
        let emisor = db_prep.obtener_emisor()?.ok_or_else(|| {
            AppError::Configuracion(
                "Primero debes configurar los datos del emisor en Configuración.".to_string(),
            )
        })?;

        let p12_path = emisor
            .p12_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                AppError::Configuracion(
                    "No has seleccionado un certificado .p12 en Configuración.".to_string(),
                )
            })?;
        let p12_password = sec_prep
            .obtener(SECRETO_P12_PASSWORD)
            .map_err(AppError::Otro)?
            .ok_or_else(|| {
                AppError::Configuracion(
                    "Ingresa y guarda la contraseña del certificado .p12 en Configuración."
                        .to_string(),
                )
            })?;

        let p12_bytes = fs::read(p12_path)
            .map_err(|e| AppError::Certificado(format!("no se pudo leer el .p12: {e}")))?;
        let cert_firma = CertificadoFirma::desde_p12(&p12_bytes, &p12_password).map_err(|e| {
            AppError::Certificado(format!("error al abrir el certificado .p12: {e}"))
        })?;

        validar_precondiciones_comprobante(&db_prep, &emisor, &solicitud)?;

        let mut cliente_id = None;
        if let SolicitudComprobante::Factura(ref fac_sol) = solicitud {
            cliente_id = fac_sol.cliente_id;
            if fac_sol.guardar_cliente
                && fac_sol.tipo_identificacion_comprador != TipoIdentificacion::ConsumidorFinal
                && let Ok(id) = db_prep.guardar_cliente(&Cliente {
                    id: None,
                    tipo_identificacion: fac_sol.tipo_identificacion_comprador,
                    identificacion: fac_sol.identificacion_comprador.clone(),
                    razon_social: fac_sol.razon_social_comprador.clone(),
                    direccion: fac_sol.direccion_comprador.clone(),
                    telefono: None,
                    correo: fac_sol.correo_comprador.clone(),
                })
            {
                cliente_id = Some(id);
            }
        }

        let tipo = solicitud.tipo();
        let secuencial_num = db_prep.reservar_siguiente_secuencial_tipo(
            solicitud.establecimiento(),
            solicitud.punto_emision(),
            tipo,
        )?;

        let comprobante = armar_comprobante_borrador(&emisor, &solicitud, secuencial_num)?;
        let (total_sin_impuestos, total_descuento, total_iva, importe_total) = comprobante
            .calcular_resumen_monetario()
            .map_err(AppError::Validacion)?;
        let xml_sin_firmar = generar_xml_comprobante(&comprobante)?;
        let xml_firmado =
            firmar_xml_xades_bes(&xml_sin_firmar, &cert_firma, solicitud.algoritmo_firma())?;

        let xml_sin_firmar_path = db_prep.rutas.guardar_xml_sin_firmar(
            comprobante.ambiente(),
            comprobante.fecha_emision(),
            comprobante.clave_acceso(),
            &xml_sin_firmar,
        )?;
        let xml_firmado_path = db_prep.rutas.guardar_xml_firmado(
            comprobante.ambiente(),
            comprobante.fecha_emision(),
            comprobante.clave_acceso(),
            &xml_firmado,
        )?;
        let snapshot_json = serde_json::to_string(&comprobante).ok();

        db_prep.crear_factura(&FacturaRegistro {
            id: None,
            tipo_comprobante: tipo,
            clave_acceso: comprobante.clave_acceso().to_string(),
            ambiente: comprobante.ambiente(),
            establecimiento: comprobante.establecimiento().to_string(),
            punto_emision: comprobante.punto_emision().to_string(),
            secuencial: comprobante.secuencial().to_string(),
            fecha_emision: comprobante.fecha_emision(),
            cliente_id,
            cliente_identificacion: comprobante.identificacion_receptor().to_string(),
            cliente_razon_social: comprobante.razon_social_receptor().to_string(),
            total_sin_impuestos,
            total_descuento,
            total_iva,
            importe_total,
            estado: EstadoFactura::Firmado,
            numero_autorizacion: None,
            fecha_autorizacion: None,
            mensajes_sri: vec![],
            xml_sin_firmar_path: Some(xml_sin_firmar_path.to_string_lossy().to_string()),
            xml_firmado_path: Some(xml_firmado_path.to_string_lossy().to_string()),
            xml_autorizado_path: None,
            ride_pdf_path: None,
            correo_enviado: false,
            snapshot_json,
        })?;

        info!(
            tipo = tipo.codigo(),
            clave_acceso = %comprobante.clave_acceso(),
            secuencial = %comprobante.secuencial(),
            "Comprobante firmado y registrado localmente"
        );
        Ok((emisor, comprobante, xml_firmado))
    })
    .await?;

    let clave_acceso = comprobante.clave_acceso().to_string();
    let res_sri = match cliente_sri
        .emitir_y_autorizar(
            comprobante.ambiente(),
            &xml_firmado,
            &clave_acceso,
            4,
            espera_entre_intentos,
        )
        .await
    {
        Ok(res) => res,
        Err(err) => {
            error!(clave_acceso = %clave_acceso, error = %err, "Error SOAP al emitir al SRI");
            let db_err = Arc::clone(&db);
            let clave = clave_acceso.clone();
            let err_txt = err.to_string();
            let _ = run_blocking(move || {
                db_err
                    .actualizar_estado_factura(
                        &clave,
                        EstadoFactura::Firmado,
                        None,
                        None,
                        &[MensajeSriGuardado {
                            identificador: "RED".to_string(),
                            mensaje: err_txt,
                            informacion_adicional: Some(
                                "Comprobante firmado localmente; reintenta el envío al SRI desde Historial."
                                    .to_string(),
                            ),
                            tipo: "ERROR".to_string(),
                        }],
                    )
                    .map_err(AppError::from)
            })
            .await;
            return Err(AppError::Sri(err));
        }
    };

    procesar_respuesta_emision_sri(
        db,
        Some(secretos),
        emisor,
        comprobante,
        xml_firmado,
        res_sri,
        enviar_por_correo,
    )
    .await
}

/// Ejecuta el flujo completo: validar, reservar secuencial, generar XML, firmar, enviar al SRI,
/// guardar RIDE PDF y enviar por SMTP si aplica.
pub async fn emitir_factura_completa(
    db: Arc<SqliteStorage>,
    secretos: Arc<AlmacenSecretos>,
    solicitud: SolicitudEmision,
) -> Result<ResultadoFlujoEmision, AppError> {
    let cliente_sri = ClienteSri::nuevo()?;
    emitir_factura_completa_con_cliente(db, secretos, solicitud, &cliente_sri, Duration::from_secs(2))
        .await
}

/// Variante de [`emitir_factura_completa`] que recibe un [`ClienteSri`] explícito y espera configurable.
pub async fn emitir_factura_completa_con_cliente(
    db: Arc<SqliteStorage>,
    secretos: Arc<AlmacenSecretos>,
    solicitud: SolicitudEmision,
    cliente_sri: &ClienteSri,
    espera_entre_intentos: Duration,
) -> Result<ResultadoFlujoEmision, AppError> {
    emitir_comprobante_con_cliente(
        db,
        secretos,
        SolicitudComprobante::Factura(solicitud),
        cliente_sri,
        espera_entre_intentos,
    )
    .await
}

/// Reenvía a Recepción y Autorización del SRI una factura ya firmada localmente (estado `Firmado` o `Devuelta`).
pub async fn reenviar_factura_al_sri(
    db: Arc<SqliteStorage>,
    clave_acceso: String,
) -> Result<ResultadoFlujoEmision, AppError> {
    let cliente_sri = ClienteSri::nuevo()?;
    reenviar_factura_al_sri_con_cliente(db, clave_acceso, &cliente_sri, Duration::from_secs(2))
        .await
}

/// Variante de [`reenviar_factura_al_sri`] que recibe un [`ClienteSri`] explícito y espera configurable.
pub async fn reenviar_factura_al_sri_con_cliente(
    db: Arc<SqliteStorage>,
    clave_acceso: String,
    cliente_sri: &ClienteSri,
    espera_entre_intentos: Duration,
) -> Result<ResultadoFlujoEmision, AppError> {
    let db_load = Arc::clone(&db);
    let clave_load = clave_acceso.clone();
    let (reg, emisor, borrador, xml_firmado) = run_blocking(move || {
        let reg = db_load
            .obtener_factura_por_clave(&clave_load)?
            .ok_or_else(|| {
                AppError::Validacion("No se encontró la factura en SQLite.".to_string())
            })?;

        if !matches!(reg.estado, EstadoFactura::Firmado | EstadoFactura::Devuelta) {
            return Err(AppError::Validacion(format!(
                "Solo se pueden reenviar a Recepción facturas en estado FIRMADO o DEVUELTA (estado actual: {}).",
                reg.estado.as_str()
            )));
        }

        let xml_firmado_path = reg.xml_firmado_path.as_deref().ok_or_else(|| {
            AppError::Io("La factura no tiene un archivo XML firmado registrado.".to_string())
        })?;
        let xml_firmado = fs::read_to_string(xml_firmado_path).map_err(|e| {
            AppError::Io(format!(
                "No se pudo leer el XML firmado en {xml_firmado_path}: {e}"
            ))
        })?;

        let emisor = db_load
            .obtener_emisor()?
            .ok_or_else(|| AppError::Configuracion("Falta configuración del emisor.".to_string()))?;
        let comprobante = reconstruir_comprobante_desde_registro(&reg, &xml_firmado, &emisor)?;
        Ok((reg, emisor, comprobante, xml_firmado))
    })
    .await?;

    let res_sri = match cliente_sri
        .emitir_y_autorizar(
            reg.ambiente,
            &xml_firmado,
            &reg.clave_acceso,
            4,
            espera_entre_intentos,
        )
        .await
    {
        Ok(res) => res,
        Err(err) => {
            error!(clave_acceso = %reg.clave_acceso, error = %err, "Error SOAP al reenviar al SRI");
            let db_err = Arc::clone(&db);
            let clave = reg.clave_acceso.clone();
            let estado_actual = reg.estado;
            let err_txt = err.to_string();
            let _ = run_blocking(move || {
                db_err
                    .actualizar_estado_factura(
                        &clave,
                        estado_actual,
                        None,
                        None,
                        &[MensajeSriGuardado {
                            identificador: "RED".to_string(),
                            mensaje: err_txt,
                            informacion_adicional: Some(
                                "Error de comunicación al reenviar; puedes reintentar nuevamente."
                                    .to_string(),
                            ),
                            tipo: "ERROR".to_string(),
                        }],
                    )
                    .map_err(AppError::from)
            })
            .await;
            return Err(AppError::Sri(err));
        }
    };

    procesar_respuesta_emision_sri(db, None, emisor, borrador, xml_firmado, res_sri, false).await
}

/// Reconsulta la autorización de una factura existente en el SRI y actualiza SQLite/RIDE.
pub async fn reconsultar_autorizacion_factura(
    db: Arc<SqliteStorage>,
    clave_acceso: String,
) -> Result<ResultadoFlujoEmision, AppError> {
    let cliente_sri = ClienteSri::nuevo()?;
    reconsultar_autorizacion_factura_con_cliente(db, clave_acceso, &cliente_sri).await
}

/// Variante de [`reconsultar_autorizacion_factura`] que recibe un [`ClienteSri`] explícito.
pub async fn reconsultar_autorizacion_factura_con_cliente(
    db: Arc<SqliteStorage>,
    clave_acceso: String,
    cliente_sri: &ClienteSri,
) -> Result<ResultadoFlujoEmision, AppError> {
    let db_load = Arc::clone(&db);
    let clave_load = clave_acceso.clone();
    let (reg, emisor) = run_blocking(move || {
        let reg = db_load
            .obtener_factura_por_clave(&clave_load)?
            .ok_or_else(|| {
                AppError::Validacion("No se encontró la factura en SQLite.".to_string())
            })?;
        let emisor = db_load
            .obtener_emisor()?
            .ok_or_else(|| AppError::Configuracion("Falta configuración del emisor.".to_string()))?;
        Ok((reg, emisor))
    })
    .await?;

    let auth = cliente_sri
        .consultar_autorizacion(reg.ambiente, &reg.clave_acceso)
        .await?;

    let mensajes_legibles = formatear_mensajes(&auth.mensajes);
    let mensajes_guardados = map_mensajes_sri(&auth.mensajes);
    let estado = match auth.estado {
        EstadoAutorizacion::Autorizado => EstadoFactura::Autorizado,
        EstadoAutorizacion::NoAutorizado => EstadoFactura::NoAutorizado,
        EstadoAutorizacion::EnProceso | EstadoAutorizacion::Otro(_) => EstadoFactura::Recibida,
    };

    info!(
        clave_acceso = %reg.clave_acceso,
        estado = estado.as_str(),
        "Reconsulta de autorización SRI"
    );

    let db_save = Arc::clone(&db);
    let reg_save = reg.clone();
    let num_auth = auth.numero_autorizacion.clone();
    let fecha_auth = auth.fecha_autorizacion.clone();
    let comprobante_xml = auth.comprobante_xml.clone();

    let ride_pdf_path = run_blocking(move || {
        db_save.actualizar_estado_factura(
            &reg_save.clave_acceso,
            estado,
            num_auth.as_deref(),
            fecha_auth.as_deref(),
            &mensajes_guardados,
        )?;

        let mut ride_pdf_path = reg_save.ride_pdf_path.clone();
        if estado == EstadoFactura::Autorizado {
            let xml_auth = comprobante_xml.or_else(|| {
                reg_save
                    .xml_firmado_path
                    .as_deref()
                    .and_then(|p| fs::read_to_string(p).ok())
            });
            if let Some(xml_str) = xml_auth {
                let xml_auth_path = db_save.rutas.guardar_xml_autorizado(
                    reg_save.ambiente,
                    reg_save.fecha_emision,
                    &reg_save.clave_acceso,
                    &xml_str,
                )?;

                if let Ok(comp) = reconstruir_comprobante_desde_registro(&reg_save, &xml_str, &emisor) {
                    let logo_p = emisor.logo_path.as_deref().map(PathBuf::from);
                    let pdf_path = generar_y_guardar_ride_comprobante(
                        &db_save.rutas,
                        &DatosRideComprobante {
                            comprobante: &comp,
                            numero_autorizacion: num_auth.as_deref(),
                            fecha_autorizacion: fecha_auth.as_deref(),
                            logo_path: logo_p.as_deref(),
                        },
                    )?;
                    let pdf_s = pdf_path.to_string_lossy().to_string();
                    db_save.actualizar_archivos_factura(
                        &reg_save.clave_acceso,
                        None,
                        Some(&xml_auth_path.to_string_lossy()),
                        Some(&pdf_s),
                    )?;
                    ride_pdf_path = Some(pdf_s);
                }
            }
        }
        Ok(ride_pdf_path)
    })
    .await?;

    Ok(ResultadoFlujoEmision {
        clave_acceso: reg.clave_acceso,
        numero_factura: format!("{}-{}-{}", reg.establecimiento, reg.punto_emision, reg.secuencial),
        estado,
        mensajes: mensajes_legibles,
        ride_pdf_path,
        correo_enviado: reg.correo_enviado,
        nota_correo: None,
    })
}

/// Genera o abre el RIDE PDF de una factura ya guardada (reconstruyéndolo desde el XML si hace falta).
pub fn generar_ride_desde_registro(
    db: &SqliteStorage,
    clave_acceso: &str,
) -> Result<PathBuf, AppError> {
    let reg = db
        .obtener_factura_por_clave(clave_acceso)?
        .ok_or_else(|| AppError::Validacion("Factura no encontrada.".to_string()))?;

    if let Some(p) = reg.ride_pdf_path.as_deref().map(PathBuf::from)
        && p.exists()
    {
        return Ok(p);
    }

    let emisor = db
        .obtener_emisor()?
        .ok_or_else(|| AppError::Configuracion("Falta configuración del emisor.".to_string()))?;
    let xml = leer_xml_registro(&reg)?;
    let comp = reconstruir_comprobante_desde_registro(&reg, &xml, &emisor)?;
    let logo_p = emisor.logo_path.as_deref().map(PathBuf::from);

    let pdf_path = generar_y_guardar_ride_comprobante(
        &db.rutas,
        &DatosRideComprobante {
            comprobante: &comp,
            numero_autorizacion: reg.numero_autorizacion.as_deref(),
            fecha_autorizacion: reg.fecha_autorizacion.as_deref(),
            logo_path: logo_p.as_deref(),
        },
    )?;

    db.actualizar_archivos_factura(
        clave_acceso,
        None,
        None,
        Some(&pdf_path.to_string_lossy()),
    )?;

    Ok(pdf_path)
}

/// Reenvía por correo electrónico una factura existente (XML + RIDE PDF).
pub async fn reenviar_factura_email(
    db: Arc<SqliteStorage>,
    secretos: Arc<AlmacenSecretos>,
    clave_acceso: String,
    correo_destino_override: Option<String>,
) -> Result<(), AppError> {
    let db_prep = Arc::clone(&db);
    let sec_prep = Arc::clone(&secretos);
    let (reg, emisor, smtp, smtp_pass, destinatario, xml, pdf_bytes) = run_blocking(move || {
        let reg = db_prep
            .obtener_factura_por_clave(&clave_acceso)?
            .ok_or_else(|| AppError::Validacion("Factura no encontrada.".to_string()))?;
        let emisor = db_prep
            .obtener_emisor()?
            .ok_or_else(|| AppError::Configuracion("Falta configuración del emisor.".to_string()))?;
        let smtp = db_prep.obtener_smtp()?.ok_or_else(|| {
            AppError::Configuracion("No hay configuración SMTP guardada.".to_string())
        })?;
        let smtp_pass = sec_prep
            .obtener(SECRETO_SMTP_PASSWORD)
            .map_err(AppError::Otro)?
            .ok_or_else(|| {
                AppError::Configuracion("Falta contraseña SMTP en Configuración.".to_string())
            })?;

        let xml = leer_xml_registro(&reg)?;
        let comp = reconstruir_comprobante_desde_registro(&reg, &xml, &emisor)?;
        let destinatario = correo_destino_override
            .or_else(|| comp.correo_receptor().map(ToString::to_string))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                AppError::Validacion("El comprobante no tiene correo de destino.".to_string())
            })?;

        let logo_p = emisor.logo_path.as_deref().map(PathBuf::from);
        let pdf_bytes = generar_ride_comprobante_pdf(&DatosRideComprobante {
            comprobante: &comp,
            numero_autorizacion: reg.numero_autorizacion.as_deref(),
            fecha_autorizacion: reg.fecha_autorizacion.as_deref(),
            logo_path: logo_p.as_deref(),
        })?;

        Ok((reg, emisor, smtp, smtp_pass, destinatario, xml, pdf_bytes))
    })
    .await?;

    let numero_factura = format!(
        "{}-{}-{}",
        reg.establecimiento, reg.punto_emision, reg.secuencial
    );
    let total_str = format!("{:.2}", redondear_2(reg.importe_total));
    let fecha_str = reg.fecha_emision.format("%d/%m/%Y").to_string();

    enviar_factura_email(
        &smtp,
        &smtp_pass,
        &AdjuntoFacturaEmail {
            destinatario: &destinatario,
            nombre_destinatario: &reg.cliente_razon_social,
            razon_social_emisor: &emisor.razon_social,
            numero_factura: &numero_factura,
            clave_acceso: &reg.clave_acceso,
            fecha_emision: &fecha_str,
            importe_total: &total_str,
            xml_autorizado: xml.as_bytes(),
            ride_pdf: &pdf_bytes,
        },
    )
    .await?;

    let clave_done = reg.clave_acceso.clone();
    run_blocking(move || {
        db.marcar_correo_enviado(&clave_done, true)
            .map_err(AppError::from)
    })
    .await?;
    info!(clave_acceso = %reg.clave_acceso, destinatario = %destinatario, "Factura reenviada por SMTP");
    Ok(())
}

/// Lee el XML guardado (priorizando autorizado -> firmado -> sin firmar) y extrae detalles para duplicar.
pub fn cargar_detalles_para_duplicar(
    db: &SqliteStorage,
    clave_acceso: &str,
) -> Result<(FacturaRegistro, Vec<DetalleFactura>, Option<String>, Option<String>), AppError> {
    let reg = db
        .obtener_factura_por_clave(clave_acceso)?
        .ok_or_else(|| AppError::Validacion("Factura no encontrada.".to_string()))?;
    let emisor = db
        .obtener_emisor()?
        .ok_or_else(|| AppError::Configuracion("Falta configuración del emisor.".to_string()))?;
    let xml = leer_xml_registro(&reg)?;
    let comp = reconstruir_comprobante_desde_registro(&reg, &xml, &emisor)?;
    let (detalles, dir, correo) = match comp {
        ComprobanteBorrador::Factura(b) => (b.detalles, b.direccion_comprador, b.correo_comprador),
        ComprobanteBorrador::NotaCredito(nc) => (nc.detalles, None, nc.correo_comprador),
        ComprobanteBorrador::Retencion(r) => (vec![], None, r.correo_sujeto),
    };
    Ok((reg, detalles, dir, correo))
}

fn reconstruir_comprobante_desde_registro(
    reg: &FacturaRegistro,
    xml: &str,
    emisor: &ConfigEmisor,
) -> Result<ComprobanteBorrador, AppError> {
    if let Some(json) = reg.snapshot_json.as_deref()
        && let Ok(comp) = serde_json::from_str::<ComprobanteBorrador>(json)
    {
        return Ok(comp);
    }
    reconstruir_borrador_desde_xml(xml, emisor, reg).map(ComprobanteBorrador::Factura)
}

/// Exporta el catálogo de clientes a CSV RFC-4180.
pub fn exportar_clientes_csv(clientes: &[Cliente]) -> Result<String, AppError> {
    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record([
        "tipo_id",
        "identificacion",
        "razon_social",
        "direccion",
        "telefono",
        "correo",
    ])
    .map_err(|e| AppError::Otro(format!("error generando CSV: {e}")))?;

    for c in clientes {
        wtr.write_record([
            c.tipo_identificacion.codigo(),
            c.identificacion.as_str(),
            c.razon_social.as_str(),
            c.direccion.as_deref().unwrap_or(""),
            c.telefono.as_deref().unwrap_or(""),
            c.correo.as_deref().unwrap_or(""),
        ])
        .map_err(|e| AppError::Otro(format!("error escribiendo fila CSV: {e}")))?;
    }

    let bytes = wtr
        .into_inner()
        .map_err(|e| AppError::Otro(format!("error finalizando CSV: {e}")))?;
    String::from_utf8(bytes).map_err(|e| AppError::Otro(e.to_string()))
}

/// Importa clientes desde contenido CSV RFC-4180, validando identificación y razón social.
pub fn importar_clientes_csv(
    db: &SqliteStorage,
    contenido: &str,
) -> Result<ResumenImportacionCsv, AppError> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(contenido.as_bytes());

    let mut importados = 0usize;
    let mut omitidos = 0usize;

    for record in rdr.records() {
        let Ok(rec) = record else {
            omitidos += 1;
            continue;
        };
        if rec.len() < 3 {
            omitidos += 1;
            continue;
        }
        let tipo = match rec.get(0).unwrap_or("") {
            "04" => TipoIdentificacion::Ruc,
            "05" => TipoIdentificacion::Cedula,
            "06" => TipoIdentificacion::Pasaporte,
            "07" => TipoIdentificacion::ConsumidorFinal,
            "08" => TipoIdentificacion::IdentificacionExterior,
            _ => TipoIdentificacion::Cedula,
        };
        let identificacion = rec.get(1).unwrap_or("").trim().to_string();
        let razon_social = rec.get(2).unwrap_or("").trim().to_string();

        if validar_identificacion(tipo, &identificacion).is_err() || razon_social.is_empty() {
            omitidos += 1;
            continue;
        }

        let cli = Cliente {
            id: None,
            tipo_identificacion: tipo,
            identificacion,
            razon_social,
            direccion: rec
                .get(3)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            telefono: rec
                .get(4)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            correo: rec
                .get(5)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
        };

        if db.guardar_cliente(&cli).is_ok() {
            importados += 1;
        } else {
            omitidos += 1;
        }
    }

    Ok(ResumenImportacionCsv {
        importados,
        omitidos,
    })
}

/// Exporta el catálogo de productos a CSV RFC-4180.
pub fn exportar_productos_csv(productos: &[Producto]) -> Result<String, AppError> {
    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record(["codigo_principal", "descripcion", "precio_unitario", "tarifa_iva"])
        .map_err(|e| AppError::Otro(format!("error generando CSV: {e}")))?;

    for p in productos {
        wtr.write_record([
            p.codigo_principal.as_str(),
            p.descripcion.as_str(),
            &p.precio_unitario.to_string(),
            &p.tarifa_iva.porcentaje().to_string(),
        ])
        .map_err(|e| AppError::Otro(format!("error escribiendo fila CSV: {e}")))?;
    }

    let bytes = wtr
        .into_inner()
        .map_err(|e| AppError::Otro(format!("error finalizando CSV: {e}")))?;
    String::from_utf8(bytes).map_err(|e| AppError::Otro(e.to_string()))
}

/// Importa productos desde contenido CSV RFC-4180, validando código, descripción y precio no negativo.
pub fn importar_productos_csv(
    db: &SqliteStorage,
    contenido: &str,
) -> Result<ResumenImportacionCsv, AppError> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(contenido.as_bytes());

    let mut importados = 0usize;
    let mut omitidos = 0usize;

    for record in rdr.records() {
        let Ok(rec) = record else {
            omitidos += 1;
            continue;
        };
        if rec.len() < 4 {
            omitidos += 1;
            continue;
        }
        let codigo_principal = rec.get(0).unwrap_or("").trim().to_string();
        let descripcion = rec.get(1).unwrap_or("").trim().to_string();
        let Ok(precio) = rec.get(2).unwrap_or("").trim().parse::<Decimal>() else {
            omitidos += 1;
            continue;
        };
        if codigo_principal.is_empty() || descripcion.is_empty() || precio < Decimal::ZERO {
            omitidos += 1;
            continue;
        }

        let tarifa = match rec.get(3).unwrap_or("").trim().to_ascii_lowercase().as_str() {
            "0" | "cero" => TarifaIva::Cero,
            "5" | "cinco" => TarifaIva::Cinco,
            "8" | "ocho" => TarifaIva::Ocho,
            "no_objeto" | "noobjeto" => TarifaIva::NoObjeto,
            "exento" => TarifaIva::Exento,
            _ => TarifaIva::Quince,
        };

        let prod = Producto {
            id: None,
            codigo_principal,
            codigo_auxiliar: None,
            descripcion,
            precio_unitario: precio,
            tarifa_iva: tarifa,
            activo: true,
        };

        if db.guardar_producto(&prod).is_ok() {
            importados += 1;
        } else {
            omitidos += 1;
        }
    }

    Ok(ResumenImportacionCsv {
        importados,
        omitidos,
    })
}

fn leer_xml_registro(reg: &FacturaRegistro) -> Result<String, AppError> {
    let candidatos = [
        reg.xml_autorizado_path.as_deref(),
        reg.xml_firmado_path.as_deref(),
        reg.xml_sin_firmar_path.as_deref(),
    ];
    for p in candidatos.into_iter().flatten() {
        if let Ok(txt) = fs::read_to_string(p) {
            return Ok(txt);
        }
    }
    Err(AppError::Io(
        "No se encontró el archivo XML de la factura en disco.".to_string(),
    ))
}

fn tarifa_from_codigo_porcentaje(cod: &str) -> TarifaIva {
    match cod {
        "0" => TarifaIva::Cero,
        "4" => TarifaIva::Quince,
        "5" => TarifaIva::Cinco,
        "6" => TarifaIva::NoObjeto,
        "7" => TarifaIva::Exento,
        "8" => TarifaIva::Ocho,
        _ => TarifaIva::Quince,
    }
}

fn tipo_id_from_codigo(cod: &str) -> TipoIdentificacion {
    match cod {
        "04" => TipoIdentificacion::Ruc,
        "05" => TipoIdentificacion::Cedula,
        "06" => TipoIdentificacion::Pasaporte,
        "07" => TipoIdentificacion::ConsumidorFinal,
        "08" => TipoIdentificacion::IdentificacionExterior,
        _ => TipoIdentificacion::Cedula,
    }
}

fn reconstruir_borrador_desde_xml(
    xml: &str,
    emisor: &ConfigEmisor,
    reg: &FacturaRegistro,
) -> Result<FacturaBorrador, AppError> {
    let doc = build::parse_str(xml).map_err(|e| AppError::Otro(e.to_string()))?;
    let root = doc
        .document_element()
        .ok_or_else(|| AppError::Otro("XML sin elemento raíz".to_string()))?;

    let text_of = |scope, tag| -> Option<String> {
        doc.get_elements_by_tag_name(scope, tag)
            .next()
            .and_then(|n| doc.text_content(n))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };

    let tipo_id_cod = text_of(root, "tipoIdentificacionComprador").unwrap_or_else(|| "05".to_string());
    let direccion_comprador = text_of(root, "direccionComprador");

    let mut correo_comprador = None;
    let mut info_adicional = Vec::new();
    for campo in doc.get_elements_by_tag_name(root, "campoAdicional") {
        let nombre = doc.get_attribute(campo, "nombre").unwrap_or_default().to_string();
        let valor = doc.text_content(campo).unwrap_or_default().trim().to_string();
        if nombre.eq_ignore_ascii_case("email") || nombre.eq_ignore_ascii_case("correo") {
            correo_comprador = Some(valor);
        } else if !nombre.is_empty() && !valor.is_empty() {
            info_adicional.push(CampoAdicional { nombre, valor });
        }
    }

    let mut formas_pago = Vec::new();
    for pago in doc.get_elements_by_tag_name(root, "pago") {
        let codigo = text_of(pago, "formaPago").unwrap_or_else(|| "01".to_string());
        let plazo = text_of(pago, "plazo")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        let unidad_tiempo = text_of(pago, "unidadTiempo").unwrap_or_else(|| "dias".to_string());
        formas_pago.push(FormaPago {
            codigo,
            total: None,
            plazo,
            unidad_tiempo,
        });
    }

    let mut detalles = Vec::new();
    for det in doc.get_elements_by_tag_name(root, "detalle") {
        let codigo_principal = text_of(det, "codigoPrincipal").unwrap_or_default();
        let codigo_auxiliar = text_of(det, "codigoAuxiliar");
        let descripcion = text_of(det, "descripcion").unwrap_or_default();
        let cantidad = text_of(det, "cantidad")
            .and_then(|s| s.parse::<Decimal>().ok())
            .unwrap_or(Decimal::ONE);
        let precio_unitario = text_of(det, "precioUnitario")
            .and_then(|s| s.parse::<Decimal>().ok())
            .unwrap_or(Decimal::ZERO);
        let descuento = text_of(det, "descuento")
            .and_then(|s| s.parse::<Decimal>().ok())
            .unwrap_or(Decimal::ZERO);
        let cod_pct = text_of(det, "codigoPorcentaje").unwrap_or_else(|| "4".to_string());
        detalles.push(DetalleFactura {
            codigo_principal,
            codigo_auxiliar,
            descripcion,
            cantidad,
            precio_unitario,
            descuento,
            tarifa_iva: tarifa_from_codigo_porcentaje(&cod_pct),
        });
    }

    Ok(FacturaBorrador {
        ambiente: reg.ambiente,
        razon_social_emisor: emisor.razon_social.clone(),
        nombre_comercial_emisor: emisor.nombre_comercial.clone(),
        ruc_emisor: emisor.ruc.clone(),
        clave_acceso: reg.clave_acceso.clone(),
        establecimiento: reg.establecimiento.clone(),
        punto_emision: reg.punto_emision.clone(),
        secuencial: reg.secuencial.clone(),
        dir_matriz: emisor.dir_matriz.clone(),
        dir_establecimiento: emisor.dir_establecimiento.clone(),
        contribuyente_especial: emisor.contribuyente_especial.clone(),
        obligado_contabilidad: emisor.obligado_contabilidad,
        contribuyente_rimpe: emisor.contribuyente_rimpe.clone(),
        agente_retencion: emisor.agente_retencion.clone(),
        fecha_emision: reg.fecha_emision,
        tipo_identificacion_comprador: tipo_id_from_codigo(&tipo_id_cod),
        razon_social_comprador: reg.cliente_razon_social.clone(),
        identificacion_comprador: reg.cliente_identificacion.clone(),
        direccion_comprador,
        correo_comprador,
        propina: Decimal::ZERO,
        formas_pago,
        detalles,
        info_adicional,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Ambiente;
    use crate::storage::files::RutasApp;
    use crate::storage::models::ConfigSmtp;
    use chrono::Local;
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
        let (smtp_addr2, smtp_srv2) = spawn_mock_smtp(1).await;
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

        soap_srv.abort();
        let _ = fs::remove_dir_all(&dir);
    }
}
