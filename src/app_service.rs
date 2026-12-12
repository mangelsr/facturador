//! Servicios de aplicación que orquestan dominio, firma, SOAP, SQLite, RIDE y correo.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::{Local, NaiveDate};
use oxixml_dom::build;
use rust_decimal::Decimal;

use crate::domain::{
    CampoAdicional, DetalleFactura, FacturaBorrador, FormaPago, TarifaIva, TipoIdentificacion,
    calcular_totales, redondear_2,
};
use crate::email::{AdjuntoFacturaEmail, enviar_factura_email};
use crate::ride::{DatosRide, generar_ride_pdf, generar_y_guardar_ride};
use crate::sri::clave_acceso::{DatosClaveAcceso, generar_clave_acceso};
use crate::sri::firma::{AlgoritmoFirma, CertificadoFirma, firmar_xml_xades_bes};
use crate::sri::soap::{
    ClienteSri, EstadoAutorizacion, EstadoRecepcion, MensajeSri,
};
use crate::sri::xml::generar_xml_factura;
use crate::storage::SqliteStorage;
use crate::storage::models::{
    Cliente, ConfigEmisor, EstadoFactura, FacturaRegistro, MensajeSriGuardado,
};
use crate::storage::secrets::{AlmacenSecretos, SECRETO_P12_PASSWORD, SECRETO_SMTP_PASSWORD};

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
pub fn inspeccionar_p12(path: &str, password: &str) -> Result<InfoCertificado, String> {
    let bytes = fs::read(path).map_err(|e| format!("no se pudo leer el archivo .p12: {e}"))?;
    let cert = CertificadoFirma::desde_p12(&bytes, password)
        .map_err(|e| format!("no se pudo abrir el .p12 (¿contraseña incorrecta?): {e}"))?;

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

    let emisor = cert.issuer_rfc2253().map_err(|e| e.to_string())?;
    let serial_decimal = cert.serial_decimal().map_err(|e| e.to_string())?;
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
    pub detalles: Vec<DetalleFactura>,
    pub info_adicional: Vec<CampoAdicional>,
    pub algoritmo_firma: AlgoritmoFirma,
    pub enviar_por_correo: bool,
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

fn codigo_numerico_8_digitos() -> String {
    let nanos = Local::now().timestamp_nanos_opt().unwrap_or(12_345_678).abs();
    let val = (nanos % 89_999_999) + 10_000_000;
    format!("{val:08}")
}

/// Construye un `FacturaBorrador` desde la configuración del emisor y una solicitud.
pub fn armar_borrador_factura(
    emisor: &ConfigEmisor,
    solicitud: &SolicitudEmision,
    secuencial_num: u32,
) -> Result<FacturaBorrador, String> {
    let codigo_numerico = codigo_numerico_8_digitos();
    let clave_acceso = generar_clave_acceso(&DatosClaveAcceso {
        fecha_emision: solicitud.fecha_emision,
        codigo_documento: "01".to_string(),
        ruc_emisor: emisor.ruc.clone(),
        ambiente: emisor.ambiente,
        establecimiento: solicitud.establecimiento.clone(),
        punto_emision: solicitud.punto_emision.clone(),
        secuencial: secuencial_num,
        codigo_numerico,
    })
    .map_err(|e| e.to_string())?;

    let secuencial = format!("{secuencial_num:09}");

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
        propina: Decimal::ZERO,
        formas_pago: vec![FormaPago {
            codigo: solicitud.forma_pago_codigo.clone(),
            total: None,
            plazo: solicitud.plazo_dias,
            unidad_tiempo: "dias".to_string(),
        }],
        detalles: solicitud.detalles.clone(),
        info_adicional: solicitud.info_adicional.clone(),
    })
}

/// Ejecuta el flujo completo: validar, reservar secuencial, generar XML, firmar, enviar al SRI,
/// guardar RIDE PDF y enviar por SMTP si aplica.
pub async fn emitir_factura_completa(
    db: Arc<SqliteStorage>,
    secretos: Arc<AlmacenSecretos>,
    solicitud: SolicitudEmision,
) -> Result<ResultadoFlujoEmision, String> {
    let cliente_sri = ClienteSri::nuevo().map_err(|e| e.to_string())?;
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
) -> Result<ResultadoFlujoEmision, String> {
    let emisor = db
        .obtener_emisor()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Primero debes configurar los datos del emisor en Configuración.".to_string())?;

    let p12_path = emisor
        .p12_path
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "No has seleccionado un certificado .p12 en Configuración.".to_string())?;
    let p12_password = secretos
        .obtener(SECRETO_P12_PASSWORD)?
        .ok_or_else(|| "Ingresa y guarda la contraseña del certificado .p12 en Configuración.".to_string())?;

    let p12_bytes = fs::read(p12_path).map_err(|e| format!("no se pudo leer el .p12: {e}"))?;
    let cert_firma = CertificadoFirma::desde_p12(&p12_bytes, &p12_password)
        .map_err(|e| format!("error al abrir el certificado .p12: {e}"))?;

    // Guardar o actualizar cliente si se solicitó
    let mut cliente_id = solicitud.cliente_id;
    if solicitud.guardar_cliente && solicitud.tipo_identificacion_comprador != TipoIdentificacion::ConsumidorFinal {
        if let Ok(id) = db.guardar_cliente(&Cliente {
            id: None,
            tipo_identificacion: solicitud.tipo_identificacion_comprador,
            identificacion: solicitud.identificacion_comprador.clone(),
            razon_social: solicitud.razon_social_comprador.clone(),
            direccion: solicitud.direccion_comprador.clone(),
            telefono: None,
            correo: solicitud.correo_comprador.clone(),
        }) {
            cliente_id = Some(id);
        }
    }

    let secuencial_num = db
        .reservar_siguiente_secuencial(&solicitud.establecimiento, &solicitud.punto_emision)
        .map_err(|e| e.to_string())?;

    let borrador = armar_borrador_factura(&emisor, &solicitud, secuencial_num)?;
    let totales = calcular_totales(&borrador)?;
    let xml_sin_firmar = generar_xml_factura(&borrador).map_err(|e| e.to_string())?;
    let xml_firmado = firmar_xml_xades_bes(&xml_sin_firmar, &cert_firma, solicitud.algoritmo_firma)
        .map_err(|e| e.to_string())?;

    let xml_sin_firmar_path = db
        .rutas
        .guardar_xml_sin_firmar(
            borrador.ambiente,
            borrador.fecha_emision,
            &borrador.clave_acceso,
            &xml_sin_firmar,
        )
        .map_err(|e| e.to_string())?;
    let xml_firmado_path = db
        .rutas
        .guardar_xml_firmado(
            borrador.ambiente,
            borrador.fecha_emision,
            &borrador.clave_acceso,
            &xml_firmado,
        )
        .map_err(|e| e.to_string())?;

    let numero_factura = format!(
        "{}-{}-{}",
        borrador.establecimiento, borrador.punto_emision, borrador.secuencial
    );

    db.crear_factura(&FacturaRegistro {
        id: None,
        clave_acceso: borrador.clave_acceso.clone(),
        ambiente: borrador.ambiente,
        establecimiento: borrador.establecimiento.clone(),
        punto_emision: borrador.punto_emision.clone(),
        secuencial: borrador.secuencial.clone(),
        fecha_emision: borrador.fecha_emision,
        cliente_id,
        cliente_identificacion: borrador.identificacion_comprador.clone(),
        cliente_razon_social: borrador.razon_social_comprador.clone(),
        total_sin_impuestos: totales.total_sin_impuestos,
        total_descuento: totales.total_descuento,
        total_iva: totales.total_iva,
        importe_total: totales.importe_total,
        estado: EstadoFactura::Firmado,
        numero_autorizacion: None,
        fecha_autorizacion: None,
        mensajes_sri: vec![],
        xml_sin_firmar_path: Some(xml_sin_firmar_path.to_string_lossy().to_string()),
        xml_firmado_path: Some(xml_firmado_path.to_string_lossy().to_string()),
        xml_autorizado_path: None,
        ride_pdf_path: None,
        correo_enviado: false,
    })
    .map_err(|e| e.to_string())?;

    // Enviar a SRI (Recepción + Autorización)
    let res_sri = cliente_sri
        .emitir_y_autorizar(
            borrador.ambiente,
            &xml_firmado,
            &borrador.clave_acceso,
            4,
            espera_entre_intentos,
        )
        .await
        .map_err(|e| e.to_string())?;

    let mut mensajes_legibles = formatear_mensajes(&res_sri.recepcion.mensajes);
    let mut mensajes_guardados = map_mensajes_sri(&res_sri.recepcion.mensajes);

    if res_sri.recepcion.estado != EstadoRecepcion::Recibida {
        let estado = EstadoFactura::Devuelta;
        db.actualizar_estado_factura(
            &borrador.clave_acceso,
            estado,
            None,
            None,
            &mensajes_guardados,
        )
        .map_err(|e| e.to_string())?;
        return Ok(ResultadoFlujoEmision {
            clave_acceso: borrador.clave_acceso,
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

    db.actualizar_estado_factura(
        &borrador.clave_acceso,
        estado_final,
        num_auth.as_deref(),
        fecha_auth.as_deref(),
        &mensajes_guardados,
    )
    .map_err(|e| e.to_string())?;

    let mut ride_pdf_path = None;
    let mut correo_enviado = false;
    let mut nota_correo = None;

    if estado_final == EstadoFactura::Autorizado {
        let xml_auth_final = xml_autorizado_str.unwrap_or_else(|| xml_firmado.clone());
        let xml_auth_path = db
            .rutas
            .guardar_xml_autorizado(
                borrador.ambiente,
                borrador.fecha_emision,
                &borrador.clave_acceso,
                &xml_auth_final,
            )
            .map_err(|e| e.to_string())?;

        let logo_p = emisor.logo_path.as_deref().map(PathBuf::from);
        let pdf_path = generar_y_guardar_ride(
            &db.rutas,
            &DatosRide {
                factura: &borrador,
                numero_autorizacion: num_auth.as_deref(),
                fecha_autorizacion: fecha_auth.as_deref(),
                logo_path: logo_p.as_deref(),
            },
        )
        .map_err(|e| e.to_string())?;

        let pdf_path_str = pdf_path.to_string_lossy().to_string();
        db.actualizar_archivos_factura(
            &borrador.clave_acceso,
            None,
            Some(&xml_auth_path.to_string_lossy()),
            Some(&pdf_path_str),
        )
        .map_err(|e| e.to_string())?;
        ride_pdf_path = Some(pdf_path_str);

        if solicitud.enviar_por_correo {
            if let Some(correo_dest) = borrador
                .correo_comprador
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                match (
                    db.obtener_smtp().map_err(|e| e.to_string())?,
                    secretos.obtener(SECRETO_SMTP_PASSWORD)?,
                ) {
                    (Some(smtp_cfg), Some(smtp_pass)) if smtp_cfg.habilitado => {
                        let pdf_bytes = fs::read(&pdf_path).map_err(|e| e.to_string())?;
                        let total_str = format!("{:.2}", redondear_2(totales.importe_total));
                        let fecha_str = borrador.fecha_emision.format("%d/%m/%Y").to_string();
                        match enviar_factura_email(
                            &smtp_cfg,
                            &smtp_pass,
                            &AdjuntoFacturaEmail {
                                destinatario: correo_dest,
                                nombre_destinatario: &borrador.razon_social_comprador,
                                razon_social_emisor: &borrador.razon_social_emisor,
                                numero_factura: &numero_factura,
                                clave_acceso: &borrador.clave_acceso,
                                fecha_emision: &fecha_str,
                                importe_total: &total_str,
                                xml_autorizado: xml_auth_final.as_bytes(),
                                ride_pdf: &pdf_bytes,
                            },
                        )
                        .await
                        {
                            Ok(()) => {
                                correo_enviado = true;
                                let _ = db.marcar_correo_enviado(&borrador.clave_acceso, true);
                            }
                            Err(e) => {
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
    }

    Ok(ResultadoFlujoEmision {
        clave_acceso: borrador.clave_acceso,
        numero_factura,
        estado: estado_final,
        mensajes: mensajes_legibles,
        ride_pdf_path,
        correo_enviado,
        nota_correo,
    })
}

/// Reconsulta la autorización de una factura existente en el SRI y actualiza SQLite/RIDE.
pub async fn reconsultar_autorizacion_factura(
    db: Arc<SqliteStorage>,
    clave_acceso: String,
) -> Result<ResultadoFlujoEmision, String> {
    let cliente_sri = ClienteSri::nuevo().map_err(|e| e.to_string())?;
    reconsultar_autorizacion_factura_con_cliente(db, clave_acceso, &cliente_sri).await
}

/// Variante de [`reconsultar_autorizacion_factura`] que recibe un [`ClienteSri`] explícito.
pub async fn reconsultar_autorizacion_factura_con_cliente(
    db: Arc<SqliteStorage>,
    clave_acceso: String,
    cliente_sri: &ClienteSri,
) -> Result<ResultadoFlujoEmision, String> {
    let reg = db
        .obtener_factura_por_clave(&clave_acceso)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "No se encontró la factura en SQLite.".to_string())?;

    let emisor = db
        .obtener_emisor()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Falta configuración del emisor.".to_string())?;

    let auth = cliente_sri
        .consultar_autorizacion(reg.ambiente, &reg.clave_acceso)
        .await
        .map_err(|e| e.to_string())?;

    let mensajes_legibles = formatear_mensajes(&auth.mensajes);
    let mensajes_guardados = map_mensajes_sri(&auth.mensajes);
    let estado = match auth.estado {
        EstadoAutorizacion::Autorizado => EstadoFactura::Autorizado,
        EstadoAutorizacion::NoAutorizado => EstadoFactura::NoAutorizado,
        EstadoAutorizacion::EnProceso | EstadoAutorizacion::Otro(_) => EstadoFactura::Recibida,
    };

    db.actualizar_estado_factura(
        &reg.clave_acceso,
        estado,
        auth.numero_autorizacion.as_deref(),
        auth.fecha_autorizacion.as_deref(),
        &mensajes_guardados,
    )
    .map_err(|e| e.to_string())?;

    let mut ride_pdf_path = reg.ride_pdf_path.clone();
    if estado == EstadoFactura::Autorizado {
        let xml_auth = auth.comprobante_xml.or_else(|| {
            reg.xml_firmado_path
                .as_deref()
                .and_then(|p| fs::read_to_string(p).ok())
        });
        if let Some(xml_str) = xml_auth {
            let xml_auth_path = db
                .rutas
                .guardar_xml_autorizado(reg.ambiente, reg.fecha_emision, &reg.clave_acceso, &xml_str)
                .map_err(|e| e.to_string())?;

            if let Ok(borrador) = reconstruir_borrador_desde_xml(&xml_str, &emisor, &reg) {
                let logo_p = emisor.logo_path.as_deref().map(PathBuf::from);
                let pdf_path = generar_y_guardar_ride(
                    &db.rutas,
                    &DatosRide {
                        factura: &borrador,
                        numero_autorizacion: auth.numero_autorizacion.as_deref(),
                        fecha_autorizacion: auth.fecha_autorizacion.as_deref(),
                        logo_path: logo_p.as_deref(),
                    },
                )
                .map_err(|e| e.to_string())?;
                let pdf_s = pdf_path.to_string_lossy().to_string();
                db.actualizar_archivos_factura(
                    &reg.clave_acceso,
                    None,
                    Some(&xml_auth_path.to_string_lossy()),
                    Some(&pdf_s),
                )
                .map_err(|e| e.to_string())?;
                ride_pdf_path = Some(pdf_s);
            }
        }
    }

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
) -> Result<PathBuf, String> {
    let reg = db
        .obtener_factura_por_clave(clave_acceso)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Factura no encontrada.".to_string())?;

    if let Some(p) = reg.ride_pdf_path.as_deref().map(PathBuf::from)
        && p.exists()
    {
        return Ok(p);
    }

    let emisor = db
        .obtener_emisor()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Falta configuración del emisor.".to_string())?;
    let xml = leer_xml_registro(&reg)?;
    let borrador = reconstruir_borrador_desde_xml(&xml, &emisor, &reg)?;
    let logo_p = emisor.logo_path.as_deref().map(PathBuf::from);

    let pdf_path = generar_y_guardar_ride(
        &db.rutas,
        &DatosRide {
            factura: &borrador,
            numero_autorizacion: reg.numero_autorizacion.as_deref(),
            fecha_autorizacion: reg.fecha_autorizacion.as_deref(),
            logo_path: logo_p.as_deref(),
        },
    )
    .map_err(|e| e.to_string())?;

    db.actualizar_archivos_factura(
        clave_acceso,
        None,
        None,
        Some(&pdf_path.to_string_lossy()),
    )
    .map_err(|e| e.to_string())?;

    Ok(pdf_path)
}

/// Reenvía por correo electrónico una factura existente (XML + RIDE PDF).
pub async fn reenviar_factura_email(
    db: Arc<SqliteStorage>,
    secretos: Arc<AlmacenSecretos>,
    clave_acceso: String,
    correo_destino_override: Option<String>,
) -> Result<(), String> {
    let reg = db
        .obtener_factura_por_clave(&clave_acceso)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Factura no encontrada.".to_string())?;
    let emisor = db
        .obtener_emisor()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Falta configuración del emisor.".to_string())?;
    let smtp = db
        .obtener_smtp()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "No hay configuración SMTP guardada.".to_string())?;
    let smtp_pass = secretos
        .obtener(SECRETO_SMTP_PASSWORD)?
        .ok_or_else(|| "Falta contraseña SMTP en Configuración.".to_string())?;

    let xml = leer_xml_registro(&reg)?;
    let borrador = reconstruir_borrador_desde_xml(&xml, &emisor, &reg)?;
    let destinatario = correo_destino_override
        .or(borrador.correo_comprador.clone())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "La factura no tiene correo de destino.".to_string())?;

    let logo_p = emisor.logo_path.as_deref().map(PathBuf::from);
    let pdf_bytes = generar_ride_pdf(&DatosRide {
        factura: &borrador,
        numero_autorizacion: reg.numero_autorizacion.as_deref(),
        fecha_autorizacion: reg.fecha_autorizacion.as_deref(),
        logo_path: logo_p.as_deref(),
    })
    .map_err(|e| e.to_string())?;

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
    .await
    .map_err(|e| e.to_string())?;

    db.marcar_correo_enviado(&reg.clave_acceso, true)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Lee el XML guardado (priorizando autorizado -> firmado -> sin firmar) y extrae detalles para duplicar.
pub fn cargar_detalles_para_duplicar(
    db: &SqliteStorage,
    clave_acceso: &str,
) -> Result<(FacturaRegistro, Vec<DetalleFactura>, Option<String>, Option<String>), String> {
    let reg = db
        .obtener_factura_por_clave(clave_acceso)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Factura no encontrada.".to_string())?;
    let emisor = db
        .obtener_emisor()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Falta configuración del emisor.".to_string())?;
    let xml = leer_xml_registro(&reg)?;
    let borrador = reconstruir_borrador_desde_xml(&xml, &emisor, &reg)?;
    Ok((
        reg,
        borrador.detalles,
        borrador.direccion_comprador,
        borrador.correo_comprador,
    ))
}

fn leer_xml_registro(reg: &FacturaRegistro) -> Result<String, String> {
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
    Err("No se encontró el archivo XML de la factura en disco.".to_string())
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
) -> Result<FacturaBorrador, String> {
    let doc = build::parse_str(xml).map_err(|e| e.to_string())?;
    let root = doc
        .document_element()
        .ok_or_else(|| "XML sin elemento raíz".to_string())?;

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
}
