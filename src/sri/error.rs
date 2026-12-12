//! Tipos de error del motor SRI.

use thiserror::Error;

/// Errores producidos al validar, generar, firmar o enviar comprobantes al SRI.
#[derive(Debug, Error)]
pub enum SriError {
    #[error("clave de acceso inválida: {0}")]
    ClaveAccesoInvalida(String),

    #[error("datos de factura inválidos: {0}")]
    ValidacionFactura(String),

    #[error("error al serializar XML: {0}")]
    XmlSerialization(String),

    #[error("error al parsear o manipular DOM XML: {0}")]
    XmlDom(String),

    #[error("error en canonicalización C14N: {0}")]
    Canonicalization(String),

    #[error("error al leer certificado PKCS#12 (.p12): {0}")]
    Pkcs12(String),

    #[error("el certificado .p12 no contiene clave privada o certificado X.509")]
    CertificadoIncompleto,

    #[error("error criptográfico al firmar: {0}")]
    FirmaCriptografica(String),

    #[error("estructura XML inválida para firma: {0}")]
    EstructuraFirmaInvalida(String),

    #[error("error de comunicación HTTP con el SRI: {0}")]
    Http(String),

    #[error("respuesta SOAP inesperada del SRI: {0}")]
    SoapRespuesta(String),
}
