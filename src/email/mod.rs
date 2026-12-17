//! Envío de facturas electrónicas (XML autorizado + RIDE PDF) por correo SMTP.

use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart, header::ContentType};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use thiserror::Error;

use crate::domain::Ambiente;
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
    pub ambiente: Ambiente,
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

/// Construye el cuerpo HTML estilizado y compatible con clientes de correo (tablas + CSS en línea).
fn construir_html_factura(datos: &AdjuntoFacturaEmail<'_>) -> String {
    let emisor = escape_html(datos.razon_social_emisor);
    let destinatario = escape_html(datos.nombre_destinatario);
    let numero = escape_html(datos.numero_factura);
    let fecha = escape_html(datos.fecha_emision);
    let clave = escape_html(datos.clave_acceso);
    let total = escape_html(datos.importe_total);
    let es_pruebas = datos.ambiente == Ambiente::Pruebas;

    let (
        header_style,
        badge_style,
        badge_texto,
        subtitulo_header,
        titulo_doc,
        aviso_pruebas_row,
        etiqueta_ambiente,
        color_ambiente,
        color_total,
        nota_xml,
        pie_nota,
    ) = if es_pruebas {
        (
            "background-color:#b45309; background:linear-gradient(135deg, #b45309 0%, #92400e 100%); padding:28px 28px 24px 28px;",
            "display:inline-block; background-color:#fef3c7; color:#92400e; border:1px solid #f59e0b; font-size:12px; font-weight:700; letter-spacing:0.4px; padding:4px 10px; border-radius:999px;",
            "&#9888; AMBIENTE DE PRUEBAS &bull; SIN VALIDEZ TRIBUTARIA",
            "#fde68a",
            "Factura Electrónica (PRUEBAS)",
            r#"<tr>
            <td style="padding:18px 28px 0 28px;">
              <table role="presentation" width="100%" cellspacing="0" cellpadding="0" border="0" style="background-color:#fef3c7; border:1px solid #f59e0b; border-radius:8px;">
                <tr>
                  <td style="padding:12px 16px; font-size:13px; line-height:1.5; color:#92400e;">
                    <strong>Documento de prueba:</strong> Este comprobante fue emitido en el <strong>ambiente de pruebas del SRI</strong> y <strong>no tiene validez tributaria</strong> ni efectos fiscales.
                  </td>
                </tr>
              </table>
            </td>
          </tr>"#,
            "PRUEBAS (Sin validez tributaria)",
            "#b45309",
            "#b45309",
            "Archivo XML generado en el ambiente de pruebas del SRI (sin validez tributaria).",
            "Este es un envío de prueba generado en el ambiente de pruebas del SRI. No tiene validez tributaria.",
        )
    } else {
        (
            "background-color:#1c4d8a; background:linear-gradient(135deg, #1c4d8a 0%, #153a6b 100%); padding:28px 28px 24px 28px;",
            "display:inline-block; background-color:#dcfce7; color:#166534; font-size:12px; font-weight:700; letter-spacing:0.4px; padding:4px 10px; border-radius:999px;",
            "&#10003; AUTORIZADO POR EL SRI",
            "#cbd5e1",
            "Factura Electrónica",
            "",
            "Producción",
            "#166534",
            "#1c4d8a",
            "Archivo tributario válido ante el SRI.",
            "Este es un envío automático de comprobantes electrónicos. Por favor, conserve el archivo XML y PDF para su respaldo tributario.",
        )
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="es">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Comprobante Electrónico Autorizado</title>
</head>
<body style="margin:0; padding:0; background-color:#f1f5f9; font-family:-apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif; color:#1e293b;">
  <table role="presentation" width="100%" cellspacing="0" cellpadding="0" border="0" style="background-color:#f1f5f9; padding:24px 12px;">
    <tr>
      <td align="center">
        <table role="presentation" width="100%" cellspacing="0" cellpadding="0" border="0" style="max-width:600px; background-color:#ffffff; border-radius:12px; overflow:hidden; border:1px solid #e2e8f0;">
          <tr>
            <td style="{header_style}">
              <table role="presentation" width="100%" cellspacing="0" cellpadding="0" border="0">
                <tr>
                  <td>
                    <span style="{badge_style}">{badge_texto}</span>
                  </td>
                </tr>
                <tr>
                  <td style="padding-top:12px;">
                    <h1 style="margin:0; font-size:22px; line-height:1.25; font-weight:700; color:#ffffff;">{titulo_doc}</h1>
                    <p style="margin:4px 0 0 0; font-size:14px; color:{subtitulo_header};">{emisor}</p>
                  </td>
                </tr>
              </table>
            </td>
          </tr>
          {aviso_pruebas_row}
          <tr>
            <td style="padding:26px 28px 14px 28px;">
              <p style="margin:0 0 10px 0; font-size:15px; line-height:1.5; color:#0f172a;">Estimado/a <strong>{destinatario}</strong>,</p>
              <p style="margin:0; font-size:14px; line-height:1.6; color:#475569;">Le informamos que su comprobante electrónico ha sido procesado. A continuación encontrará el resumen:</p>
            </td>
          </tr>
          <tr>
            <td style="padding:8px 28px 18px 28px;">
              <table role="presentation" width="100%" cellspacing="0" cellpadding="0" border="0" style="background-color:#f8fafc; border:1px solid #e2e8f0; border-radius:10px;">
                <tr>
                  <td style="padding:18px 20px;">
                    <table role="presentation" width="100%" cellspacing="0" cellpadding="0" border="0">
                      <tr>
                        <td width="55%" valign="top" style="padding-bottom:12px;">
                          <div style="font-size:12px; color:#64748b; text-transform:uppercase; letter-spacing:0.4px; margin-bottom:4px;">Nro. de Comprobante</div>
                          <div style="font-size:15px; font-weight:700; color:#0f172a;">{numero}</div>
                        </td>
                        <td width="45%" valign="top" align="right" style="padding-bottom:12px;">
                          <div style="font-size:12px; color:#64748b; text-transform:uppercase; letter-spacing:0.4px; margin-bottom:4px;">Fecha de Emisión</div>
                          <div style="font-size:15px; font-weight:600; color:#0f172a;">{fecha}</div>
                        </td>
                      </tr>
                      <tr>
                        <td colspan="2" style="padding-bottom:14px;">
                          <div style="font-size:12px; color:#64748b; text-transform:uppercase; letter-spacing:0.4px; margin-bottom:4px;">Ambiente</div>
                          <div style="font-size:13px; font-weight:700; color:{color_ambiente};">{etiqueta_ambiente}</div>
                        </td>
                      </tr>
                    </table>
                    <table role="presentation" width="100%" cellspacing="0" cellpadding="0" border="0">
                      <tr>
                        <td style="border-top:1px solid #e2e8f0; padding-top:14px;">
                          <table role="presentation" width="100%" cellspacing="0" cellpadding="0" border="0">
                            <tr>
                              <td valign="middle" style="font-size:13px; font-weight:600; color:#475569;">Valor Total</td>
                              <td valign="middle" align="right" style="font-size:24px; font-weight:800; color:{color_total};">${total}</td>
                            </tr>
                          </table>
                        </td>
                      </tr>
                    </table>
                    <table role="presentation" width="100%" cellspacing="0" cellpadding="0" border="0" style="margin-top:14px;">
                      <tr>
                        <td style="background-color:#ffffff; border:1px dashed #cbd5e1; border-radius:8px; padding:10px 12px;">
                          <div style="font-size:12px; color:#64748b; margin-bottom:4px;">Clave de Acceso (SRI)</div>
                          <div style="font-family:ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace; font-size:12px; color:#0f172a; word-break:break-all; line-height:1.45;">{clave}</div>
                        </td>
                      </tr>
                    </table>
                  </td>
                </tr>
              </table>
            </td>
          </tr>
          <tr>
            <td style="padding:0 28px 24px 28px;">
              <table role="presentation" width="100%" cellspacing="0" cellpadding="0" border="0" style="background-color:#eff6ff; border:1px solid #bfdbfe; border-radius:8px;">
                <tr>
                  <td style="padding:14px 16px; font-size:13px; line-height:1.55; color:#1e3a8a;">
                    <strong>Archivos adjuntos en este correo:</strong><br />
                    &#8226; <strong>RIDE (PDF):</strong> Representación impresa del comprobante.<br />
                    &#8226; <strong>XML Autorizado:</strong> {nota_xml}
                  </td>
                </tr>
              </table>
            </td>
          </tr>
          <tr>
            <td style="background-color:#f8fafc; border-top:1px solid #e2e8f0; padding:18px 28px; text-align:center;">
              <p style="margin:0 0 4px 0; font-size:13px; font-weight:600; color:#334155;">Gracias por su preferencia — {emisor}</p>
              <p style="margin:0; font-size:12px; color:#64748b;">{pie_nota}</p>
            </td>
          </tr>
        </table>
      </td>
    </tr>
  </table>
</body>
</html>"#
    )
}

/// Construye el correo MIME multiparte con cuerpo texto/HTML + XML + RIDE PDF adjuntos.
pub fn construir_mensaje_factura(
    cfg: &ConfigSmtp,
    datos: &AdjuntoFacturaEmail<'_>,
) -> Result<Message, EmailError> {
    let from = parse_mailbox(&cfg.remitente_nombre, &cfg.remitente_correo)?;
    let to = parse_mailbox(datos.nombre_destinatario, datos.destinatario)?;

    let es_pruebas = datos.ambiente == Ambiente::Pruebas;
    let asunto = if es_pruebas {
        format!(
            "[PRUEBAS - SIN VALIDEZ TRIBUTARIA] Factura Electrónica {} - {}",
            datos.numero_factura, datos.razon_social_emisor
        )
    } else {
        format!(
            "Factura Electrónica {} - {}",
            datos.numero_factura, datos.razon_social_emisor
        )
    };

    let aviso_plano = if es_pruebas {
        "*** AMBIENTE DE PRUEBAS: ESTE COMPROBANTE NO TIENE VALIDEZ TRIBUTARIA ***\n\n"
    } else {
        ""
    };
    let ambiente_plano = if es_pruebas {
        "PRUEBAS (Sin validez tributaria)"
    } else {
        "Producción"
    };

    let texto_plano = format!(
        "{aviso_plano}Estimado/a {},\n\nAdjuntamos su comprobante electrónico emitido por {}.\n\n\
         - Factura Nro.: {}\n\
         - Ambiente: {ambiente_plano}\n\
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

    let html = construir_html_factura(datos);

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
                ambiente: Ambiente::Produccion,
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
            ambiente: Ambiente::Pruebas,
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
                ambiente: Ambiente::Pruebas,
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
        assert!(raw.contains("[PRUEBAS - SIN VALIDEZ TRIBUTARIA]"));
        assert!(html_section.contains("AMBIENTE DE PRUEBAS"));
        assert!(html_section.contains("no tiene validez tributaria"));
    }
}
