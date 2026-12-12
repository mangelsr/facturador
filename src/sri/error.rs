//! Tipos de error del motor SRI.

use thiserror::Error;

/// Errores producidos al generar, serializar o firmar comprobantes del SRI.
#[derive(Debug, Error)]
pub enum SriError {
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
}
