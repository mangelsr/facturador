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
    let cliente_sri = ClienteSri::nuevo().map_err(|e| e.to_string())?;
    let res_sri = cliente_sri
        .emitir_y_autorizar(
            borrador.ambiente,
            &xml_firmado,
            &borrador.clave_acceso,
            4,
            Duration::from_secs(2),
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
    let reg = db
        .obtener_factura_por_clave(&clave_acceso)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "No se encontró la factura en SQLite.".to_string())?;

    let emisor = db
        .obtener_emisor()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "Falta configuración del emisor.".to_string())?;

    let cliente_sri = ClienteSri::nuevo().map_err(|e| e.to_string())?;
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
