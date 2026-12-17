//! Orquestación de emisión, firma, envío SOAP, RIDE y correo electrónico.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use tracing::{error, info, warn};

use crate::domain::identificacion::{validar_identificacion, validar_ruc};
use crate::domain::{
    CampoAdicional, ComprobanteBorrador, DetalleFactura, FacturaBorrador, FormaPago,
    ImpuestoRetencion, NotaCreditoBorrador, RetencionBorrador, TipoComprobante,
    TipoIdentificacion, redondear_2,
};
use crate::email::{AdjuntoFacturaEmail, enviar_factura_email};
use crate::ride::{
    DatosRideComprobante, generar_ride_comprobante_pdf, generar_y_guardar_ride_comprobante,
};
use crate::sri::clave_acceso::{DatosClaveAcceso, generar_clave_acceso};
use crate::sri::firma::{AlgoritmoFirma, CertificadoFirma, firmar_xml_xades_bes};
use crate::sri::soap::{
    ClienteSri, EstadoAutorizacion, EstadoRecepcion, MensajeSri, ResultadoEmisionSri,
};
use crate::sri::xml::generar_xml_comprobante;
use crate::storage::{SqliteStorage, StorageError};
use crate::storage::models::{
    Cliente, ConfigEmisor, EstadoFactura, FacturaRegistro, MensajeSriGuardado,
};
use crate::storage::secrets::{AlmacenSecretos, SECRETO_P12_PASSWORD, SECRETO_SMTP_PASSWORD};

use super::reconstruccion::{leer_xml_registro, reconstruir_comprobante_desde_registro};
use super::{AppError, run_blocking};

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

pub(super) fn codigo_numerico_8_digitos() -> Result<String, AppError> {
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

fn persistir_autorizado_y_ride(
    db: &SqliteStorage,
    emisor: &ConfigEmisor,
    comp: &ComprobanteBorrador,
    xml_auth: &str,
    num_auth: Option<&str>,
    fecha_auth: Option<&str>,
) -> Result<PathBuf, AppError> {
    let xml_auth_path = db.rutas.guardar_xml_autorizado(
        comp.ambiente(),
        comp.fecha_emision(),
        comp.clave_acceso(),
        xml_auth,
    )?;
    let logo_p = emisor.logo_path.as_deref().map(PathBuf::from);
    let pdf_path = generar_y_guardar_ride_comprobante(
        &db.rutas,
        &DatosRideComprobante {
            comprobante: comp,
            numero_autorizacion: num_auth,
            fecha_autorizacion: fecha_auth,
            logo_path: logo_p.as_deref(),
        },
    )?;
    let pdf_path_str = pdf_path.to_string_lossy().to_string();
    db.actualizar_archivos_factura(
        comp.clave_acceso(),
        None,
        Some(&xml_auth_path.to_string_lossy()),
        Some(&pdf_path_str),
    )?;
    Ok(pdf_path)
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
            let pdf_path = persistir_autorizado_y_ride(
                &db_files,
                &emisor_files,
                &comp_files,
                &xml_auth_final,
                num_auth_files.as_deref(),
                fecha_auth_files.as_deref(),
            )?;
            let pdf_path_str = pdf_path.to_string_lossy().to_string();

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
                            ambiente: comprobante.ambiente(),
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
                if let Ok(comp) = reconstruir_comprobante_desde_registro(&reg_save, &xml_str, &emisor) {
                    let pdf_path = persistir_autorizado_y_ride(
                        &db_save,
                        &emisor,
                        &comp,
                        &xml_str,
                        num_auth.as_deref(),
                        fecha_auth.as_deref(),
                    )?;
                    ride_pdf_path = Some(pdf_path.to_string_lossy().to_string());
                } else {
                    let xml_auth_path = db_save.rutas.guardar_xml_autorizado(
                        reg_save.ambiente,
                        reg_save.fecha_emision,
                        &reg_save.clave_acceso,
                        &xml_str,
                    )?;
                    db_save.actualizar_archivos_factura(
                        &reg_save.clave_acceso,
                        None,
                        Some(&xml_auth_path.to_string_lossy()),
                        None,
                    )?;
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

    let mut smtp_reenvio = smtp;
    // El checkbox en Configuración controla el envío automático al emitir; el reenvío manual solo requiere host y remitente.
    if !smtp_reenvio.host.trim().is_empty() && !smtp_reenvio.remitente_correo.trim().is_empty() {
        smtp_reenvio.habilitado = true;
    }

    if let Err(e) = enviar_factura_email(
        &smtp_reenvio,
        &smtp_pass,
        &AdjuntoFacturaEmail {
            ambiente: reg.ambiente,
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
    .await
    {
        warn!(clave_acceso = %reg.clave_acceso, error = %e, "Falló reenvío SMTP manual");
        return Err(e.into());
    }

    let clave_done = reg.clave_acceso.clone();
    run_blocking(move || {
        db.marcar_correo_enviado(&clave_done, true)
            .map_err(AppError::from)
    })
    .await?;
    info!(clave_acceso = %reg.clave_acceso, destinatario = %destinatario, "Factura reenviada por SMTP");
    Ok(())
}
