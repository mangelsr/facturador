//! Envío de facturas electrónicas (XML autorizado + RIDE PDF) por correo SMTP.

use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart, header::ContentType};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use thiserror::Error;

use crate::storage::models::ConfigSmtp;

#[derive(Debug, Error)]
pub enum EmailError {
    #[error("configuración SMTP deshabilitada o incompleta: {0}")]
    Configuracion(String),

    #[error("dirección de correo inválida: {0}")]
    DireccionInvalida(String),

    #[error("error al construir el mensaje MIME: {0}")]
    Mensaje(String),

    #[error("error al enviar por SMTP: {0}")]
    Smtp(String),
}

/// Datos y adjuntos para enviar una factura autorizada al cliente.
pub struct AdjuntoFacturaEmail<'a> {
    pub destinatario: &'a str,
    pub nombre_destinatario: &'a str,
    pub razon_social_emisor: &'a str,
    pub numero_factura: &'a str,
    pub clave_acceso: &'a str,
    pub fecha_emision: &'a str,
    pub importe_total: &'a str,
    pub xml_autorizado: &'a [u8],
    pub ride_pdf: &'a [u8],
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn parse_mailbox(nombre: &str, correo: &str) -> Result<Mailbox, EmailError> {
    let addr = correo
        .trim()
        .parse()
        .map_err(|e| EmailError::DireccionInvalida(format!("{correo}: {e}")))?;
    let name = if nombre.trim().is_empty() {
        None
    } else {
        Some(nombre.trim().to_string())
    };
    Ok(Mailbox::new(name, addr))
}

/// Construye el correo MIME multiparte con cuerpo texto/HTML + XML + RIDE PDF adjuntos.
pub fn construir_mensaje_factura(
    cfg: &ConfigSmtp,
    datos: &AdjuntoFacturaEmail<'_>,
) -> Result<Message, EmailError> {
    let from = parse_mailbox(&cfg.remitente_nombre, &cfg.remitente_correo)?;
    let to = parse_mailbox(datos.nombre_destinatario, datos.destinatario)?;

    let asunto = format!(
        "Factura Electrónica {} - {}",
        datos.numero_factura, datos.razon_social_emisor
    );

    let texto_plano = format!(
        "Estimado/a {},\n\nAdjuntamos su comprobante electrónico emitido por {}.\n\n\
         - Factura Nro.: {}\n\
         - Fecha de emisión: {}\n\
         - Clave de acceso: {}\n\
         - Valor total: ${}\n\n\
         Se incluyen los archivos XML autorizado y RIDE (PDF).\n\nSaludos cordiales.",
        datos.nombre_destinatario,
        datos.razon_social_emisor,
        datos.numero_factura,
        datos.fecha_emision,
        datos.clave_acceso,
        datos.importe_total,
    );

    let html = format!(
        "<div style=\"font-family: sans-serif; color: #1f2937;\">\
           <h2 style=\"color: #1c4d8a;\">Comprobante Electrónico Autorizado</h2>\
           <p>Estimado/a <strong>{}</strong>,</p>\
           <p>Adjuntamos su factura electrónica emitida por <strong>{}</strong>:</p>\
           <ul>\
             <li><strong>Factura Nro.:</strong> {}</li>\
             <li><strong>Fecha de emisión:</strong> {}</li>\
             <li><strong>Clave de acceso:</strong> <code>{}</code></li>\
             <li><strong>Valor total:</strong> ${}</li>\
           </ul>\
           <p>En este correo encontrará adjuntos el archivo <strong>XML autorizado</strong> y su representación impresa <strong>RIDE (PDF)</strong>.</p>\
         </div>",
        escape_html(datos.nombre_destinatario),
        escape_html(datos.razon_social_emisor),
        escape_html(datos.numero_factura),
        escape_html(datos.fecha_emision),
        escape_html(datos.clave_acceso),
        escape_html(datos.importe_total),
    );

    let xml_part = Attachment::new(format!("{}.xml", datos.clave_acceso)).body(
        datos.xml_autorizado.to_vec(),
        ContentType::parse("application/xml").unwrap(),
    );
    let pdf_part = Attachment::new(format!("{}.pdf", datos.clave_acceso)).body(
        datos.ride_pdf.to_vec(),
        ContentType::parse("application/pdf").unwrap(),
    );

    let cuerpo = MultiPart::alternative()
        .singlepart(SinglePart::plain(texto_plano))
        .singlepart(SinglePart::html(html));

    let multipart = MultiPart::mixed()
        .multipart(cuerpo)
        .singlepart(xml_part)
        .singlepart(pdf_part);

    Message::builder()
        .from(from)
        .to(to)
        .subject(asunto)
        .multipart(multipart)
        .map_err(|e| EmailError::Mensaje(e.to_string()))
}

fn construir_transporte(
    cfg: &ConfigSmtp,
    password: &str,
) -> Result<AsyncSmtpTransport<Tokio1Executor>, EmailError> {
    if cfg.host.trim().is_empty() {
        return Err(EmailError::Configuracion(
            "el host SMTP no puede estar vacío".to_string(),
        ));
    }

    let creds = Credentials::new(cfg.usuario.trim().to_string(), password.to_string());
    let builder = if cfg.usar_tls && cfg.port == 465 {
        AsyncSmtpTransport::<Tokio1Executor>::relay(cfg.host.trim())
            .map_err(|e| EmailError::Smtp(e.to_string()))?
            .port(cfg.port)
    } else if cfg.usar_tls {
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(cfg.host.trim())
            .map_err(|e| EmailError::Smtp(e.to_string()))?
            .port(cfg.port)
    } else {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(cfg.host.trim()).port(cfg.port)
    };

    Ok(builder.credentials(creds).build())
}

/// Envía una factura electrónica por SMTP de forma asíncrona.
pub async fn enviar_factura_email(
    cfg: &ConfigSmtp,
    password: &str,
    datos: &AdjuntoFacturaEmail<'_>,
) -> Result<(), EmailError> {
    if !cfg.habilitado {
        return Err(EmailError::Configuracion(
            "el envío SMTP está deshabilitado en Configuración".to_string(),
        ));
    }
    let mensaje = construir_mensaje_factura(cfg, datos)?;
    let transporte = construir_transporte(cfg, password)?;
    transporte
        .send(mensaje)
        .await
        .map_err(|e| EmailError::Smtp(e.to_string()))?;
    Ok(())
}

/// Verifica la conectividad y credenciales SMTP sin enviar ningún correo.
pub async fn probar_conexion_smtp(cfg: &ConfigSmtp, password: &str) -> Result<bool, EmailError> {
    let transporte = construir_transporte(cfg, password)?;
    transporte
        .test_connection()
        .await
        .map_err(|e| EmailError::Smtp(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn construye_mime_con_xml_y_pdf_adjuntos() {
        let cfg = ConfigSmtp {
            host: "smtp.ejemplo.ec".to_string(),
            port: 587,
            usuario: "facturas@ejemplo.ec".to_string(),
            remitente_nombre: "Mi Empresa S.A.".to_string(),
            remitente_correo: "facturas@ejemplo.ec".to_string(),
            usar_tls: true,
            habilitado: true,
        };

        let msg = construir_mensaje_factura(
            &cfg,
            &AdjuntoFacturaEmail {
                destinatario: "cliente@correo.ec",
                nombre_destinatario: "Juan Pérez",
                razon_social_emisor: "Mi Empresa S.A.",
                numero_factura: "001-001-000000007",
                clave_acceso: "1212202601179001691900110010010000000071234567811",
                fecha_emision: "12/12/2026",
                importe_total: "257.00",
                xml_autorizado: b"<autorizacion/>",
                ride_pdf: b"%PDF-1.4",
            },
        )
        .unwrap();

        let raw = String::from_utf8(msg.formatted()).unwrap();
        assert!(raw.contains("1212202601179001691900110010010000000071234567811.xml"));
        assert!(raw.contains("1212202601179001691900110010010000000071234567811.pdf"));
        assert!(raw.contains("application/xml"));
        assert!(raw.contains("application/pdf"));
    }

    #[tokio::test]
    async fn cubre_validaciones_transporte_y_servidor_smtp_simulado() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        use tokio::net::TcpListener;

        let mut cfg = ConfigSmtp {
            host: "smtp.ejemplo.ec".to_string(),
            port: 465,
            usuario: "user@ejemplo.ec".to_string(),
            remitente_nombre: "".to_string(),
            remitente_correo: "no-es-correo".to_string(),
            usar_tls: true,
            habilitado: false,
        };
        let adj = AdjuntoFacturaEmail {
            destinatario: "cliente@correo.ec",
            nombre_destinatario: "",
            razon_social_emisor: "Empresa",
            numero_factura: "001-001-000000001",
            clave_acceso: "123",
            fecha_emision: "12/12/2026",
            importe_total: "10.00",
            xml_autorizado: b"<xml/>",
            ride_pdf: b"%PDF",
        };

        // 1. SMTP deshabilitado
        assert!(matches!(
            enviar_factura_email(&cfg, "pw", &adj).await,
            Err(EmailError::Configuracion(_))
        ));

        // 2. Dirección inválida
        cfg.habilitado = true;
        assert!(matches!(
            construir_mensaje_factura(&cfg, &adj),
            Err(EmailError::DireccionInvalida(_))
        ));
        cfg.remitente_correo = "from@ejemplo.ec".to_string();

        // 3. Construcción de transportes TLS 465, STARTTLS 587 y host vacío
        assert!(construir_transporte(&cfg, "pw").is_ok());
        cfg.port = 587;
        assert!(construir_transporte(&cfg, "pw").is_ok());
        cfg.host = "   ".to_string();
        assert!(matches!(
            probar_conexion_smtp(&cfg, "pw").await,
            Err(EmailError::Configuracion(_))
        ));

        // 4. Servidor SMTP simulado en TCP plano (sin TLS)
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            for _ in 0..2 {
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
                                let _ = w.write_all(b"250 OK queued\r\n").await;
                            }
                            continue;
                        }
                        let upper = line.to_ascii_uppercase();
                        if upper.starts_with("EHLO") || upper.starts_with("HELO") {
                            let _ = w.write_all(b"250-mock.smtp\r\n250 AUTH PLAIN LOGIN\r\n").await;
                        } else if upper.starts_with("AUTH") {
                            let _ = w.write_all(b"235 Authentication successful\r\n").await;
                        } else if upper.starts_with("MAIL FROM") || upper.starts_with("RCPT TO") || upper.starts_with("NOOP") {
                            let _ = w.write_all(b"250 OK\r\n").await;
                        } else if upper.starts_with("DATA") {
                            in_data = true;
                            let _ = w.write_all(b"354 End data with <CR><LF>.<CR><LF>\r\n").await;
                        } else if upper.starts_with("QUIT") {
                            let _ = w.write_all(b"221 Bye\r\n").await;
                            break;
                        } else {
                            let _ = w.write_all(b"250 OK\r\n").await;
                        }
                    }
                });
            }
        });

        cfg.host = addr.ip().to_string();
        cfg.port = addr.port();
        cfg.usar_tls = false;

        assert!(probar_conexion_smtp(&cfg, "pw").await.unwrap());
        enviar_factura_email(&cfg, "pw", &adj).await.unwrap();

        // 5. Error de conexión SMTP en puerto cerrado
        cfg.port = 1;
        assert!(matches!(
            probar_conexion_smtp(&cfg, "pw").await,
            Err(EmailError::Smtp(_))
        ));

        server.abort();
    }

    #[test]
    fn escapa_html_en_cuerpo_correo() {
        let cfg = ConfigSmtp {
            host: "smtp.ejemplo.ec".to_string(),
            port: 587,
            usuario: "facturas@ejemplo.ec".to_string(),
            remitente_nombre: "Empresa A & B".to_string(),
            remitente_correo: "facturas@ejemplo.ec".to_string(),
            usar_tls: true,
            habilitado: true,
        };

        let msg = construir_mensaje_factura(
            &cfg,
            &AdjuntoFacturaEmail {
                destinatario: "cliente@correo.ec",
                nombre_destinatario: "Juan <script>alert(1)</script> & Cía",
                razon_social_emisor: "Comercial \"A & B\" S.A.",
                numero_factura: "001-001-000000001",
                clave_acceso: "1212202601179001691900110010010000000011234567811",
                fecha_emision: "12/12/2026",
                importe_total: "100.00",
                xml_autorizado: b"<autorizacion/>",
                ride_pdf: b"%PDF-1.4",
            },
        )
        .unwrap();

        let raw = String::from_utf8(msg.formatted()).unwrap();
        let html_section = raw
            .split("Content-Type: text/html")
            .nth(1)
            .expect("debe incluir parte text/html")
            .split("application/xml")
            .next()
            .unwrap()
            .replace("=\r\n", "");
        assert!(!html_section.contains("<script>"));
        assert!(html_section.contains("&lt;script&gt;alert(1)&lt;/script&gt; &amp;"));
        assert!(html_section.contains("Comercial &quot;A &amp; B&quot; S.A."));
    }
}
