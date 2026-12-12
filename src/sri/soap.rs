//! Cliente SOAP para los servicios web Offline del SRI (Recepción y Autorización).

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use oxixml_dom::{Document, NodeId, build};
use reqwest::Client;

use crate::domain::Ambiente;
use crate::sri::error::SriError;

pub const URL_RECEPCION_PRUEBAS: &str =
    "https://celcer.sri.gob.ec/comprobantes-electronicos-ws/RecepcionComprobantesOffline";
pub const URL_AUTORIZACION_PRUEBAS: &str =
    "https://celcer.sri.gob.ec/comprobantes-electronicos-ws/AutorizacionComprobantesOffline";

pub const URL_RECEPCION_PRODUCCION: &str =
    "https://cel.sri.gob.ec/comprobantes-electronicos-ws/RecepcionComprobantesOffline";
pub const URL_AUTORIZACION_PRODUCCION: &str =
    "https://cel.sri.gob.ec/comprobantes-electronicos-ws/AutorizacionComprobantesOffline";

/// Mensaje individual devuelto por el SRI (error o advertencia).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MensajeSri {
    pub identificador: String,
    pub mensaje: String,
    pub informacion_adicional: Option<String>,
    pub tipo: String,
}

/// Estado devuelto por `RecepcionComprobantesOffline`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoRecepcion {
    Recibida,
    Devuelta,
    Otro(String),
}

/// Resultado parseado de `validarComprobante`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RespuestaRecepcion {
    pub estado: EstadoRecepcion,
    pub clave_acceso: Option<String>,
    pub mensajes: Vec<MensajeSri>,
}

/// Estado devuelto por `AutorizacionComprobantesOffline`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoAutorizacion {
    Autorizado,
    NoAutorizado,
    EnProceso,
    Otro(String),
}

/// Resultado parseado de `autorizacionComprobante`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RespuestaAutorizacion {
    pub estado: EstadoAutorizacion,
    pub numero_autorizacion: Option<String>,
    pub fecha_autorizacion: Option<String>,
    pub ambiente: Option<String>,
    pub comprobante_xml: Option<String>,
    pub mensajes: Vec<MensajeSri>,
}

/// Resultado combinado del flujo completo Recepción + Autorización.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultadoEmisionSri {
    pub recepcion: RespuestaRecepcion,
    pub autorizacion: Option<RespuestaAutorizacion>,
}

/// Cliente HTTP/SOAP para interactuar con los Web Services del SRI.
#[derive(Debug, Clone)]
pub struct ClienteSri {
    http: Client,
    url_recepcion_override: Option<String>,
    url_autorizacion_override: Option<String>,
}

impl ClienteSri {
    pub fn nuevo() -> Result<Self, SriError> {
        let http = Client::builder()
            .timeout(Duration::from_secs(25))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| SriError::Http(e.to_string()))?;
        Ok(Self {
            http,
            url_recepcion_override: None,
            url_autorizacion_override: None,
        })
    }

    /// Crea un cliente apuntando a URLs explícitas (útil para pruebas locales o proxies).
    pub fn con_endpoints(
        url_recepcion: impl Into<String>,
        url_autorizacion: impl Into<String>,
    ) -> Result<Self, SriError> {
        let mut cliente = Self::nuevo()?;
        cliente.url_recepcion_override = Some(url_recepcion.into());
        cliente.url_autorizacion_override = Some(url_autorizacion.into());
        Ok(cliente)
    }

    pub fn url_recepcion(ambiente: Ambiente) -> &'static str {
        match ambiente {
            Ambiente::Pruebas => URL_RECEPCION_PRUEBAS,
            Ambiente::Produccion => URL_RECEPCION_PRODUCCION,
        }
    }

    pub fn url_autorizacion(ambiente: Ambiente) -> &'static str {
        match ambiente {
            Ambiente::Pruebas => URL_AUTORIZACION_PRUEBAS,
            Ambiente::Produccion => URL_AUTORIZACION_PRODUCCION,
        }
    }

    /// Construye el sobre SOAP para `validarComprobante` con el XML firmado en Base64.
    pub fn construir_sobre_recepcion(xml_firmado: &str) -> String {
        let b64 = BASE64.encode(xml_firmado.as_bytes());
        format!(
            concat!(
                r#"<soapenv:Envelope xmlns:soapenv="http://schemas.xmlsoap.org/soap/envelope/" xmlns:ec="http://ec.gob.sri.ws.recepcion">"#,
                r#"<soapenv:Header/>"#,
                r#"<soapenv:Body>"#,
                r#"<ec:validarComprobante>"#,
                r#"<xml>{b64}</xml>"#,
                r#"</ec:validarComprobante>"#,
                r#"</soapenv:Body>"#,
                r#"</soapenv:Envelope>"#,
            ),
            b64 = b64
        )
    }

    /// Construye el sobre SOAP para `autorizacionComprobante` usando la Clave de Acceso.
    pub fn construir_sobre_autorizacion(clave_acceso: &str) -> String {
        format!(
            concat!(
                r#"<soapenv:Envelope xmlns:soapenv="http://schemas.xmlsoap.org/soap/envelope/" xmlns:ec="http://ec.gob.sri.ws.autorizacion">"#,
                r#"<soapenv:Header/>"#,
                r#"<soapenv:Body>"#,
                r#"<ec:autorizacionComprobante>"#,
                r#"<claveAccesoComprobante>{clave}</claveAccesoComprobante>"#,
                r#"</ec:autorizacionComprobante>"#,
                r#"</soapenv:Body>"#,
                r#"</soapenv:Envelope>"#,
            ),
            clave = clave_acceso.trim()
        )
    }

    async fn post_soap(&self, url: &str, body: String) -> Result<String, SriError> {
        let resp = self
            .http
            .post(url)
            .header("Content-Type", "text/xml; charset=utf-8")
            .header("SOAPAction", "")
            .body(body)
            .send()
            .await
            .map_err(|e| SriError::Http(e.to_string()))?;

        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| SriError::Http(e.to_string()))?;

        if !status.is_success() {
            return Err(SriError::Http(format!(
                "HTTP {status} desde {url}: {}",
                text.chars().take(300).collect::<String>()
            )));
        }
        Ok(text)
    }

    /// Envía un XML firmado al Web Service de Recepción (`validarComprobante`).
    pub async fn enviar_recepcion(
        &self,
        ambiente: Ambiente,
        xml_firmado: &str,
    ) -> Result<RespuestaRecepcion, SriError> {
        let sobre = Self::construir_sobre_recepcion(xml_firmado);
        let url = self
            .url_recepcion_override
            .as_deref()
            .unwrap_or_else(|| Self::url_recepcion(ambiente));
        let resp_xml = self.post_soap(url, sobre).await?;
        parsear_respuesta_recepcion(&resp_xml)
    }

    /// Consulta el estado de autorización (`autorizacionComprobante`) por Clave de Acceso.
    pub async fn consultar_autorizacion(
        &self,
        ambiente: Ambiente,
        clave_acceso: &str,
    ) -> Result<RespuestaAutorizacion, SriError> {
        let sobre = Self::construir_sobre_autorizacion(clave_acceso);
        let url = self
            .url_autorizacion_override
            .as_deref()
            .unwrap_or_else(|| Self::url_autorizacion(ambiente));
        let resp_xml = self.post_soap(url, sobre).await?;
        parsear_respuesta_autorizacion(&resp_xml)
    }

    /// Flujo completo: envía a Recepción y, si es `RECIBIDA`, consulta Autorización con reintentos.
    pub async fn emitir_y_autorizar(
        &self,
        ambiente: Ambiente,
        xml_firmado: &str,
        clave_acceso: &str,
        max_intentos_autorizacion: usize,
        espera_entre_intentos: Duration,
    ) -> Result<ResultadoEmisionSri, SriError> {
        let recepcion = self.enviar_recepcion(ambiente, xml_firmado).await?;
        if recepcion.estado != EstadoRecepcion::Recibida {
            return Ok(ResultadoEmisionSri {
                recepcion,
                autorizacion: None,
            });
        }

        let intentos = max_intentos_autorizacion.max(1);
        let mut ultima_auth = None;
        for intento in 0..intentos {
            if intento > 0 || !espera_entre_intentos.is_zero() {
                tokio::time::sleep(espera_entre_intentos).await;
            }
            let auth = self.consultar_autorizacion(ambiente, clave_acceso).await?;
            let terminado = matches!(
                auth.estado,
                EstadoAutorizacion::Autorizado | EstadoAutorizacion::NoAutorizado
            );
            ultima_auth = Some(auth);
            if terminado {
                break;
            }
        }

        Ok(ResultadoEmisionSri {
            recepcion,
            autorizacion: ultima_auth,
        })
    }
}

fn text_of_child(doc: &Document, parent: NodeId, tag: &str) -> Option<String> {
    doc.get_elements_by_tag_name(parent, tag)
        .next()
        .and_then(|n| doc.text_content(n))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn parse_mensajes(doc: &Document, scope: NodeId) -> Vec<MensajeSri> {
    let mut out = Vec::new();
    for node in doc.get_elements_by_tag_name(scope, "mensaje") {
        // Ignorar nodos hoja <mensaje> cuyo padre también es <mensaje> (el campo texto interno).
        if doc
            .parent(node)
            .and_then(|p| doc.element(p))
            .is_some_and(|el| el.name().local_name() == "mensaje")
        {
            continue;
        }
        // Solo procesar contenedores <mensaje> que tengan al menos <identificador> o <tipo>.
        let identificador = text_of_child(doc, node, "identificador").unwrap_or_default();
        let tipo = text_of_child(doc, node, "tipo").unwrap_or_default();
        if identificador.is_empty() && tipo.is_empty() {
            continue;
        }
        // Buscar el texto del hijo <mensaje> directo si existe.
        let texto_mensaje = doc
            .children(node)
            .find(|&c| doc.element(c).is_some_and(|el| el.name().local_name() == "mensaje"))
            .and_then(|c| doc.text_content(c))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let informacion_adicional = text_of_child(doc, node, "informacionAdicional");

        out.push(MensajeSri {
            identificador,
            mensaje: texto_mensaje,
            informacion_adicional,
            tipo,
        });
    }
    out
}

/// Parsea la respuesta XML SOAP de `validarComprobante`.
pub fn parsear_respuesta_recepcion(soap_xml: &str) -> Result<RespuestaRecepcion, SriError> {
    let doc = build::parse_str(soap_xml).map_err(|e| SriError::SoapRespuesta(e.to_string()))?;
    let root = doc
        .document_element()
        .ok_or_else(|| SriError::SoapRespuesta("respuesta SOAP vacía".to_string()))?;

    if let Some(fault) = doc.get_elements_by_tag_name(root, "Fault").next() {
        let fault_str = text_of_child(&doc, fault, "faultstring")
            .unwrap_or_else(|| "SOAP Fault sin detalle".to_string());
        return Err(SriError::SoapRespuesta(fault_str));
    }

    let resp_node = doc
        .get_elements_by_tag_name(root, "RespuestaRecepcionComprobante")
        .next()
        .unwrap_or(root);

    let estado_raw = text_of_child(&doc, resp_node, "estado").ok_or_else(|| {
        SriError::SoapRespuesta("la respuesta de recepción no contiene <estado>".to_string())
    })?;

    let estado = match estado_raw.as_str() {
        "RECIBIDA" => EstadoRecepcion::Recibida,
        "DEVUELTA" => EstadoRecepcion::Devuelta,
        _ => EstadoRecepcion::Otro(estado_raw),
    };

    let clave_acceso = text_of_child(&doc, resp_node, "claveAcceso");
    let mensajes = parse_mensajes(&doc, resp_node);

    Ok(RespuestaRecepcion {
        estado,
        clave_acceso,
        mensajes,
    })
}

/// Parsea la respuesta XML SOAP de `autorizacionComprobante`.
pub fn parsear_respuesta_autorizacion(soap_xml: &str) -> Result<RespuestaAutorizacion, SriError> {
    let doc = build::parse_str(soap_xml).map_err(|e| SriError::SoapRespuesta(e.to_string()))?;
    let root = doc
        .document_element()
        .ok_or_else(|| SriError::SoapRespuesta("respuesta SOAP vacía".to_string()))?;

    if let Some(fault) = doc.get_elements_by_tag_name(root, "Fault").next() {
        let fault_str = text_of_child(&doc, fault, "faultstring")
            .unwrap_or_else(|| "SOAP Fault sin detalle".to_string());
        return Err(SriError::SoapRespuesta(fault_str));
    }

    let resp_node = doc
        .get_elements_by_tag_name(root, "RespuestaAutorizacionComprobante")
        .next()
        .unwrap_or(root);

    let Some(auth_node) = doc.get_elements_by_tag_name(resp_node, "autorizacion").next() else {
        return Ok(RespuestaAutorizacion {
            estado: EstadoAutorizacion::EnProceso,
            numero_autorizacion: None,
            fecha_autorizacion: None,
            ambiente: None,
            comprobante_xml: None,
            mensajes: parse_mensajes(&doc, resp_node),
        });
    };

    let estado_raw = text_of_child(&doc, auth_node, "estado").ok_or_else(|| {
        SriError::SoapRespuesta("el nodo <autorizacion> no contiene <estado>".to_string())
    })?;
    let estado = match estado_raw.as_str() {
        "AUTORIZADO" => EstadoAutorizacion::Autorizado,
        "NO AUTORIZADO" => EstadoAutorizacion::NoAutorizado,
        "EN PROCESO" | "PPR" => EstadoAutorizacion::EnProceso,
        _ => EstadoAutorizacion::Otro(estado_raw),
    };

    Ok(RespuestaAutorizacion {
        estado,
        numero_autorizacion: text_of_child(&doc, auth_node, "numeroAutorizacion"),
        fecha_autorizacion: text_of_child(&doc, auth_node, "fechaAutorizacion"),
        ambiente: text_of_child(&doc, auth_node, "ambiente"),
        comprobante_xml: doc
            .get_elements_by_tag_name(auth_node, "comprobante")
            .next()
            .and_then(|n| doc.text_content(n))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        mensajes: parse_mensajes(&doc, auth_node),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn construye_sobres_soap_validos() {
        let sobre_rec = ClienteSri::construir_sobre_recepcion("<factura/>");
        assert!(sobre_rec.contains("<ec:validarComprobante><xml>PGZhY3R1cmEvPg==</xml></ec:validarComprobante>"));

        let sobre_auth =
            ClienteSri::construir_sobre_autorizacion("1212202601179001691900110010010000000011234567813");
        assert!(sobre_auth.contains(
            "<claveAccesoComprobante>1212202601179001691900110010010000000011234567813</claveAccesoComprobante>"
        ));
    }

    #[test]
    fn parsea_recepcion_devuelta_con_mensajes() {
        let xml = r#"
        <soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/">
           <soap:Body>
              <ns2:validarComprobanteResponse xmlns:ns2="http://ec.gob.sri.ws.recepcion">
                 <RespuestaRecepcionComprobante>
                    <estado>DEVUELTA</estado>
                    <comprobantes>
                       <comprobante>
                          <claveAcceso>1212202601179001691900110010010000000011234567813</claveAcceso>
                          <mensajes>
                             <mensaje>
                                <identificador>43</identificador>
                                <mensaje>CLAVE DE ACCESO REGISTRADA</mensaje>
                                <informacionAdicional>Ya existe el comprobante</informacionAdicional>
                                <tipo>ERROR</tipo>
                             </mensaje>
                          </mensajes>
                       </comprobante>
                    </comprobantes>
                 </RespuestaRecepcionComprobante>
              </ns2:validarComprobanteResponse>
           </soap:Body>
        </soap:Envelope>"#;

        let resp = parsear_respuesta_recepcion(xml).unwrap();
        assert_eq!(resp.estado, EstadoRecepcion::Devuelta);
        assert_eq!(
            resp.clave_acceso.as_deref(),
            Some("1212202601179001691900110010010000000011234567813")
        );
        assert_eq!(resp.mensajes.len(), 1);
        assert_eq!(resp.mensajes[0].identificador, "43");
        assert_eq!(resp.mensajes[0].mensaje, "CLAVE DE ACCESO REGISTRADA");
        assert_eq!(
            resp.mensajes[0].informacion_adicional.as_deref(),
            Some("Ya existe el comprobante")
        );
        assert_eq!(resp.mensajes[0].tipo, "ERROR");
    }

    #[test]
    fn parsea_autorizacion_con_cdata_y_en_proceso() {
        let xml_ok = r#"
        <soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/">
           <soap:Body>
              <ns2:autorizacionComprobanteResponse xmlns:ns2="http://ec.gob.sri.ws.autorizacion">
                 <RespuestaAutorizacionComprobante>
                    <claveAccesoConsultada>1212202601179001691900110010010000000011234567813</claveAccesoConsultada>
                    <numeroComprobantes>1</numeroComprobantes>
                    <autorizaciones>
                       <autorizacion>
                          <estado>AUTORIZADO</estado>
                          <numeroAutorizacion>1212202601179001691900110010010000000011234567813</numeroAutorizacion>
                          <fechaAutorizacion>2026-12-12T16:10:00-05:00</fechaAutorizacion>
                          <ambiente>PRUEBAS</ambiente>
                          <comprobante><![CDATA[<factura id="comprobante" version="2.1.0"><infoTributaria/></factura>]]></comprobante>
                          <mensajes/>
                       </autorizacion>
                    </autorizaciones>
                 </RespuestaAutorizacionComprobante>
              </ns2:autorizacionComprobanteResponse>
           </soap:Body>
        </soap:Envelope>"#;

        let resp = parsear_respuesta_autorizacion(xml_ok).unwrap();
        assert_eq!(resp.estado, EstadoAutorizacion::Autorizado);
        assert_eq!(
            resp.fecha_autorizacion.as_deref(),
            Some("2026-12-12T16:10:00-05:00")
        );
        assert_eq!(
            resp.comprobante_xml.as_deref(),
            Some(r#"<factura id="comprobante" version="2.1.0"><infoTributaria/></factura>"#)
        );

        let xml_vacio = r#"
        <soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/">
           <soap:Body>
              <ns2:autorizacionComprobanteResponse xmlns:ns2="http://ec.gob.sri.ws.autorizacion">
                 <RespuestaAutorizacionComprobante>
                    <numeroComprobantes>0</numeroComprobantes>
                    <autorizaciones/>
                 </RespuestaAutorizacionComprobante>
              </ns2:autorizacionComprobanteResponse>
           </soap:Body>
        </soap:Envelope>"#;

        let en_proc = parsear_respuesta_autorizacion(xml_vacio).unwrap();
        assert_eq!(en_proc.estado, EstadoAutorizacion::EnProceso);
    }

    #[tokio::test]
    async fn cubre_errores_parseo_urls_y_flujo_http_soap_local() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        assert_eq!(ClienteSri::url_recepcion(Ambiente::Pruebas), URL_RECEPCION_PRUEBAS);
        assert_eq!(ClienteSri::url_recepcion(Ambiente::Produccion), URL_RECEPCION_PRODUCCION);
        assert_eq!(ClienteSri::url_autorizacion(Ambiente::Pruebas), URL_AUTORIZACION_PRUEBAS);
        assert_eq!(ClienteSri::url_autorizacion(Ambiente::Produccion), URL_AUTORIZACION_PRODUCCION);

        // Errores de parseo
        assert!(parsear_respuesta_recepcion("").is_err());
        assert!(parsear_respuesta_autorizacion("").is_err());
        assert!(parsear_respuesta_recepcion("<root/>").is_err());
        assert!(parsear_respuesta_recepcion("<soap><Fault><faultstring>Fallo X</faultstring></Fault></soap>").is_err());
        assert!(parsear_respuesta_autorizacion("<soap><Fault/></soap>").is_err());
        assert!(parsear_respuesta_autorizacion("<RespuestaAutorizacionComprobante><autorizacion/></RespuestaAutorizacionComprobante>").is_err());

        // Estados alternativos y mensajes anidados/vacíos
        let rec_otro = parsear_respuesta_recepcion(
            "<RespuestaRecepcionComprobante><estado>EXTRA</estado><mensajes><mensaje><mensaje>ignorado</mensaje></mensaje></mensajes></RespuestaRecepcionComprobante>",
        )
        .unwrap();
        assert_eq!(rec_otro.estado, EstadoRecepcion::Otro("EXTRA".to_string()));
        assert!(rec_otro.mensajes.is_empty());

        let auth_no = parsear_respuesta_autorizacion(
            "<RespuestaAutorizacionComprobante><autorizacion><estado>NO AUTORIZADO</estado></autorizacion></RespuestaAutorizacionComprobante>",
        )
        .unwrap();
        assert_eq!(auth_no.estado, EstadoAutorizacion::NoAutorizado);

        let auth_ppr = parsear_respuesta_autorizacion(
            "<RespuestaAutorizacionComprobante><autorizacion><estado>PPR</estado></autorizacion></RespuestaAutorizacionComprobante>",
        )
        .unwrap();
        assert_eq!(auth_ppr.estado, EstadoAutorizacion::EnProceso);

        let auth_otro = parsear_respuesta_autorizacion(
            "<RespuestaAutorizacionComprobante><autorizacion><estado>OTRO_EST</estado></autorizacion></RespuestaAutorizacionComprobante>",
        )
        .unwrap();
        assert_eq!(auth_otro.estado, EstadoAutorizacion::Otro("OTRO_EST".to_string()));

        // Servidor HTTP mock para probar enviar_recepcion, consultar_autorizacion y emitir_y_autorizar
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let auth_calls = Arc::new(AtomicUsize::new(0));
        let auth_calls_srv = Arc::clone(&auth_calls);

        let srv = tokio::spawn(async move {
            for _ in 0..5 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let auth_calls_srv = Arc::clone(&auth_calls_srv);
                tokio::spawn(async move {
                    let mut buf = vec![0_u8; 8192];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let (status, body) = if req.contains("POST /err500") {
                        ("500 Internal Server Error", "Fallo del servidor".to_string())
                    } else if req.contains("POST /rec_dev") {
                        (
                            "200 OK",
                            "<RespuestaRecepcionComprobante><estado>DEVUELTA</estado></RespuestaRecepcionComprobante>"
                                .to_string(),
                        )
                    } else if req.contains("POST /rec_ok") {
                        (
                            "200 OK",
                            "<RespuestaRecepcionComprobante><estado>RECIBIDA</estado></RespuestaRecepcionComprobante>"
                                .to_string(),
                        )
                    } else if req.contains("POST /auth") {
                        let c = auth_calls_srv.fetch_add(1, Ordering::SeqCst);
                        if c == 0 {
                            (
                                "200 OK",
                                "<RespuestaAutorizacionComprobante><autorizacion><estado>EN PROCESO</estado></autorizacion></RespuestaAutorizacionComprobante>"
                                    .to_string(),
                            )
                        } else {
                            (
                                "200 OK",
                                "<RespuestaAutorizacionComprobante><autorizacion><estado>AUTORIZADO</estado><numeroAutorizacion>123</numeroAutorizacion></autorizacion></RespuestaAutorizacionComprobante>"
                                    .to_string(),
                            )
                        }
                    } else {
                        ("404 Not Found", "no".to_string())
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: text/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        // 1. Error HTTP 500
        let cli_err = ClienteSri::con_endpoints(
            format!("http://{addr}/err500"),
            format!("http://{addr}/auth"),
        )
        .unwrap();
        assert!(matches!(
            cli_err.enviar_recepcion(Ambiente::Pruebas, "<factura/>").await,
            Err(SriError::Http(_))
        ));

        // 2. Recepción DEVUELTA (corta sin consultar autorización)
        let cli_dev = ClienteSri::con_endpoints(
            format!("http://{addr}/rec_dev"),
            format!("http://{addr}/auth"),
        )
        .unwrap();
        let res_dev = cli_dev
            .emitir_y_autorizar(Ambiente::Pruebas, "<factura/>", "123", 2, Duration::ZERO)
            .await
            .unwrap();
        assert_eq!(res_dev.recepcion.estado, EstadoRecepcion::Devuelta);
        assert!(res_dev.autorizacion.is_none());

        // 3. Recepción RECIBIDA + 1 intento EN PROCESO + 2.º intento AUTORIZADO
        let cli_ok = ClienteSri::con_endpoints(
            format!("http://{addr}/rec_ok"),
            format!("http://{addr}/auth"),
        )
        .unwrap();
        let res_ok = cli_ok
            .emitir_y_autorizar(
                Ambiente::Produccion,
                "<factura/>",
                "123",
                3,
                Duration::from_millis(1),
            )
            .await
            .unwrap();
        assert_eq!(res_ok.recepcion.estado, EstadoRecepcion::Recibida);
        assert_eq!(
            res_ok.autorizacion.unwrap().estado,
            EstadoAutorizacion::Autorizado
        );
        assert_eq!(auth_calls.load(Ordering::SeqCst), 2);

        // 4. Error de conexión en puerto cerrado
        let cli_conn_err = ClienteSri::con_endpoints("http://127.0.0.1:1/r", "http://127.0.0.1:1/a").unwrap();
        assert!(matches!(
            cli_conn_err.consultar_autorizacion(Ambiente::Pruebas, "123").await,
            Err(SriError::Http(_))
        ));

        srv.abort();
    }
}
