//! Firma electrónica XAdES-BES (enveloped) para comprobantes XML del SRI.

use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use chrono::Local;
use openssl::hash::{MessageDigest, hash};
use openssl::pkcs12::Pkcs12;
use openssl::pkey::{PKey, Private};
use openssl::provider::Provider;
use openssl::sign::{Signer, Verifier};
use openssl::x509::X509;
use oxixml_c14n::{c14n_1_0_document, c14n_1_0_subtree};
use oxixml_dom::{Document, NodeId, build};

use crate::sri::error::SriError;

const NS_DS: &str = "http://www.w3.org/2000/09/xmldsig#";
const NS_ETSI: &str = "http://uri.etsi.org/01903/v1.3.2#";
const C14N_1_0_URI: &str = "http://www.w3.org/TR/2001/REC-xml-c14n-20010315";
const ENVELOPED_SIG_URI: &str = "http://www.w3.org/2000/09/xmldsig#enveloped-signature";
const SIGNED_PROPS_TYPE: &str = "http://uri.etsi.org/01903#SignedProperties";

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);
static LEGACY_PROVIDER_INIT: Once = Once::new();

fn asegurar_openssl_legacy() {
    LEGACY_PROVIDER_INIT.call_once(|| {
        if let Ok(provider) = Provider::try_load(None, "legacy", true) {
            std::mem::forget(provider);
        }
    });
}

/// Algoritmo de resumen y firma soportado por el validador XAdES-BES del SRI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlgoritmoFirma {
    /// RSA-SHA1 (máxima compatibilidad con validadores históricos del SRI).
    Sha1,
    /// RSA-SHA256 (estándar moderno recomendado).
    Sha256,
}

impl AlgoritmoFirma {
    fn message_digest(self) -> MessageDigest {
        match self {
            Self::Sha1 => MessageDigest::sha1(),
            Self::Sha256 => MessageDigest::sha256(),
        }
    }

    fn digest_uri(self) -> &'static str {
        match self {
            Self::Sha1 => "http://www.w3.org/2000/09/xmldsig#sha1",
            Self::Sha256 => "http://www.w3.org/2001/04/xmlenc#sha256",
        }
    }

    fn signature_uri(self) -> &'static str {
        match self {
            Self::Sha1 => "http://www.w3.org/2000/09/xmldsig#rsa-sha1",
            Self::Sha256 => "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256",
        }
    }
}

/// Certificado y clave privada extraídos de un archivo `.p12`.
pub struct CertificadoFirma {
    pub certificado: X509,
    pub clave_privada: PKey<Private>,
}

impl CertificadoFirma {
    /// Carga un archivo PKCS#12 (`.p12` / `.pfx`), habilitando el proveedor
    /// `legacy` de OpenSSL cuando el certificado usa cifrados antiguos (RC2/3DES).
    pub fn desde_p12(p12_bytes: &[u8], password: &str) -> Result<Self, SriError> {
        asegurar_openssl_legacy();
        let pkcs12 = Pkcs12::from_der(p12_bytes).map_err(|e| SriError::Pkcs12(e.to_string()))?;
        let parsed = pkcs12
            .parse2(password)
            .map_err(|e| SriError::Pkcs12(e.to_string()))?;

        let certificado = parsed.cert.ok_or(SriError::CertificadoIncompleto)?;
        let clave_privada = parsed.pkey.ok_or(SriError::CertificadoIncompleto)?;

        Ok(Self {
            certificado,
            clave_privada,
        })
    }

    /// Devuelve el nombre distinguido del emisor en orden RFC 2253 (`CN=...,O=...,C=...`).
    pub fn issuer_rfc2253(&self) -> Result<String, SriError> {
        let mut parts = Vec::new();
        for entry in self.certificado.issuer_name().entries() {
            let key = entry.object().nid().short_name().unwrap_or("OID");
            let val = std::str::from_utf8(entry.data().as_slice())
                .map_err(|e| SriError::Pkcs12(e.to_string()))?;
            parts.push(format!("{key}={val}"));
        }
        parts.reverse();
        Ok(parts.join(","))
    }

    /// Devuelve el número de serie del certificado en formato entero decimal (exigido por el SRI).
    pub fn serial_decimal(&self) -> Result<String, SriError> {
        let bn = self
            .certificado
            .serial_number()
            .to_bn()
            .map_err(|e| SriError::Pkcs12(e.to_string()))?;
        let dec = bn
            .to_dec_str()
            .map_err(|e| SriError::Pkcs12(e.to_string()))?;
        Ok(dec.to_string())
    }
}

fn next_unique_suffix() -> u64 {
    let ts = Local::now().timestamp_millis().max(0) as u64;
    let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    ts.wrapping_mul(1000).wrapping_add(seq % 1000)
}

fn escape_xml_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn digest_b64(alg: AlgoritmoFirma, data: &[u8]) -> Result<String, SriError> {
    let bytes =
        hash(alg.message_digest(), data).map_err(|e| SriError::FirmaCriptografica(e.to_string()))?;
    Ok(BASE64.encode(bytes))
}

fn find_first_element_ns(
    doc: &Document,
    ns: Option<&str>,
    local_name: &str,
) -> Result<NodeId, SriError> {
    let root = doc.document_element().ok_or_else(|| {
        SriError::EstructuraFirmaInvalida("el documento no tiene elemento raíz".to_string())
    })?;
    if let Some(ns_uri) = ns {
        doc.get_elements_by_tag_name_ns(root, Some(ns_uri), local_name)
            .next()
    } else {
        doc.get_elements_by_tag_name(root, local_name).next()
    }
    .ok_or_else(|| {
        SriError::EstructuraFirmaInvalida(format!("no se encontró el nodo <{local_name}>"))
    })
}

fn rsa_key_value_xml(cert: &X509) -> Result<String, SriError> {
    let pubkey = cert
        .public_key()
        .map_err(|e| SriError::Pkcs12(e.to_string()))?;
    if let Ok(rsa) = pubkey.rsa() {
        let mod_b64 = BASE64.encode(rsa.n().to_vec());
        let exp_b64 = BASE64.encode(rsa.e().to_vec());
        Ok(format!(
            "<ds:KeyValue><ds:RSAKeyValue><ds:Modulus>{mod_b64}</ds:Modulus><ds:Exponent>{exp_b64}</ds:Exponent></ds:RSAKeyValue></ds:KeyValue>"
        ))
    } else {
        Ok(String::new())
    }
}

fn build_signature_block(
    sig_id: &str,
    signed_info_id: &str,
    cert_id: &str,
    signed_props_id: &str,
    alg: AlgoritmoFirma,
    digest_comprobante: &str,
    digest_signed_props: &str,
    digest_key_info: &str,
    signature_value_b64: &str,
    cert_b64: &str,
    key_value_xml: &str,
    signing_time: &str,
    cert_digest_b64: &str,
    issuer_dn: &str,
    serial_dec: &str,
) -> String {
    let sig_uri = alg.signature_uri();
    let dig_uri = alg.digest_uri();
    let issuer_escaped = escape_xml_text(issuer_dn);

    format!(
        concat!(
            r#"<ds:Signature xmlns:ds="{ns_ds}" xmlns:etsi="{ns_etsi}" Id="{sig_id}">"#,
            r#"<ds:SignedInfo Id="{signed_info_id}">"#,
            r#"<ds:CanonicalizationMethod Algorithm="{c14n}"/>"#,
            r#"<ds:SignatureMethod Algorithm="{sig_uri}"/>"#,
            r##"<ds:Reference Id="Reference-Comprobante-{sig_id}" URI="#comprobante">"##,
            r#"<ds:Transforms><ds:Transform Algorithm="{enveloped}"/></ds:Transforms>"#,
            r#"<ds:DigestMethod Algorithm="{dig_uri}"/>"#,
            r#"<ds:DigestValue>{digest_comprobante}</ds:DigestValue>"#,
            r#"</ds:Reference>"#,
            r##"<ds:Reference Type="{sp_type}" URI="#{signed_props_id}">"##,
            r#"<ds:DigestMethod Algorithm="{dig_uri}"/>"#,
            r#"<ds:DigestValue>{digest_signed_props}</ds:DigestValue>"#,
            r#"</ds:Reference>"#,
            r##"<ds:Reference URI="#{cert_id}">"##,
            r#"<ds:DigestMethod Algorithm="{dig_uri}"/>"#,
            r#"<ds:DigestValue>{digest_key_info}</ds:DigestValue>"#,
            r#"</ds:Reference>"#,
            r#"</ds:SignedInfo>"#,
            r#"<ds:SignatureValue Id="SignatureValue-{sig_id}">{signature_value_b64}</ds:SignatureValue>"#,
            r#"<ds:KeyInfo Id="{cert_id}">"#,
            r#"<ds:X509Data><ds:X509Certificate>{cert_b64}</ds:X509Certificate></ds:X509Data>"#,
            r#"{key_value_xml}"#,
            r#"</ds:KeyInfo>"#,
            r#"<ds:Object Id="Object-{sig_id}">"#,
            r##"<etsi:QualifyingProperties Target="#{sig_id}">"##,
            r#"<etsi:SignedProperties Id="{signed_props_id}">"#,
            r#"<etsi:SignedSignatureProperties>"#,
            r#"<etsi:SigningTime>{signing_time}</etsi:SigningTime>"#,
            r#"<etsi:SigningCertificate><etsi:Cert>"#,
            r#"<etsi:CertDigest><ds:DigestMethod Algorithm="{dig_uri}"/><ds:DigestValue>{cert_digest_b64}</ds:DigestValue></etsi:CertDigest>"#,
            r#"<etsi:IssuerSerial><ds:X509IssuerName>{issuer_escaped}</ds:X509IssuerName><ds:X509SerialNumber>{serial_dec}</ds:X509SerialNumber></etsi:IssuerSerial>"#,
            r#"</etsi:Cert></etsi:SigningCertificate>"#,
            r#"</etsi:SignedSignatureProperties>"#,
            r#"<etsi:SignedDataObjectProperties>"#,
            r##"<etsi:DataObjectFormat ObjectReference="#Reference-Comprobante-{sig_id}">"##,
            r#"<etsi:Description>contenido comprobante</etsi:Description>"#,
            r#"<etsi:MimeType>text/xml</etsi:MimeType>"#,
            r#"</etsi:DataObjectFormat>"#,
            r#"</etsi:SignedDataObjectProperties>"#,
            r#"</etsi:SignedProperties>"#,
            r#"</etsi:QualifyingProperties>"#,
            r#"</ds:Object>"#,
            r#"</ds:Signature>"#,
        ),
        ns_ds = NS_DS,
        ns_etsi = NS_ETSI,
        sig_id = sig_id,
        signed_info_id = signed_info_id,
        c14n = C14N_1_0_URI,
        sig_uri = sig_uri,
        enveloped = ENVELOPED_SIG_URI,
        dig_uri = dig_uri,
        digest_comprobante = digest_comprobante,
        sp_type = SIGNED_PROPS_TYPE,
        signed_props_id = signed_props_id,
        digest_signed_props = digest_signed_props,
        cert_id = cert_id,
        digest_key_info = digest_key_info,
        signature_value_b64 = signature_value_b64,
        cert_b64 = cert_b64,
        key_value_xml = key_value_xml,
        signing_time = signing_time,
        cert_digest_b64 = cert_digest_b64,
        issuer_escaped = issuer_escaped,
        serial_dec = serial_dec,
    )
}

fn inject_before_closing_root(xml: &str, signature_xml: &str) -> Result<String, SriError> {
    let idx = xml.rfind("</").ok_or_else(|| {
        SriError::EstructuraFirmaInvalida("no se encontró etiqueta de cierre raíz".to_string())
    })?;
    let mut out = String::with_capacity(xml.len() + signature_xml.len());
    out.push_str(&xml[..idx]);
    out.push_str(signature_xml);
    out.push_str(&xml[idx..]);
    Ok(out)
}

/// Firma un comprobante XML del SRI aplicando el perfil **XAdES-BES** *enveloped*.
pub fn firmar_xml_xades_bes(
    xml_sin_firmar: &str,
    cert_firma: &CertificadoFirma,
    alg: AlgoritmoFirma,
) -> Result<String, SriError> {
    // 1. Canonicalizar documento original (= documento firmado sin <ds:Signature>).
    let doc_orig =
        build::parse_str(xml_sin_firmar).map_err(|e| SriError::XmlDom(e.to_string()))?;
    let root_el = doc_orig.document_element().ok_or_else(|| {
        SriError::EstructuraFirmaInvalida("documento sin elemento raíz".to_string())
    })?;
    if doc_orig.get_attribute(root_el, "id") != Some("comprobante") {
        return Err(SriError::EstructuraFirmaInvalida(
            "el elemento raíz debe tener atributo id=\"comprobante\"".to_string(),
        ));
    }

    let c14n_comprobante = c14n_1_0_document(&doc_orig, false)
        .map_err(|e| SriError::Canonicalization(e.to_string()))?;
    let digest_comprobante = digest_b64(alg, &c14n_comprobante)?;

    // 2. Datos del certificado X.509.
    let cert_der = cert_firma
        .certificado
        .to_der()
        .map_err(|e| SriError::Pkcs12(e.to_string()))?;
    let cert_b64 = BASE64.encode(&cert_der);
    let cert_digest_b64 = digest_b64(alg, &cert_der)?;
    let issuer_dn = cert_firma.issuer_rfc2253()?;
    let serial_dec = cert_firma.serial_decimal()?;
    let key_value_xml = rsa_key_value_xml(&cert_firma.certificado)?;

    let suffix = next_unique_suffix();
    let sig_id = format!("Signature-{suffix}");
    let signed_info_id = format!("Signature-SignedInfo-{suffix}");
    let cert_id = format!("Certificate-{suffix}");
    let signed_props_id = format!("SignedProperties-{suffix}");
    let signing_time = Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string();

    // 3. Construir borrador embebido para calcular C14N de <etsi:SignedProperties> y <ds:KeyInfo>
    //    heredando el contexto exacto de namespaces del documento.
    let sig_draft = build_signature_block(
        &sig_id,
        &signed_info_id,
        &cert_id,
        &signed_props_id,
        alg,
        &digest_comprobante,
        "",
        "",
        "",
        &cert_b64,
        &key_value_xml,
        &signing_time,
        &cert_digest_b64,
        &issuer_dn,
        &serial_dec,
    );
    let xml_draft = inject_before_closing_root(xml_sin_firmar, &sig_draft)?;
    let doc_draft = build::parse_str(&xml_draft).map_err(|e| SriError::XmlDom(e.to_string()))?;

    let sp_node = find_first_element_ns(&doc_draft, Some(NS_ETSI), "SignedProperties")?;
    let c14n_sp = c14n_1_0_subtree(&doc_draft, sp_node, false)
        .map_err(|e| SriError::Canonicalization(e.to_string()))?;
    let digest_signed_props = digest_b64(alg, &c14n_sp)?;

    let ki_node = find_first_element_ns(&doc_draft, Some(NS_DS), "KeyInfo")?;
    let c14n_ki = c14n_1_0_subtree(&doc_draft, ki_node, false)
        .map_err(|e| SriError::Canonicalization(e.to_string()))?;
    let digest_key_info = digest_b64(alg, &c14n_ki)?;

    // 4. Reconstruir con los digests reales y canonicalizar <ds:SignedInfo> para firmarlo.
    let sig_with_digests = build_signature_block(
        &sig_id,
        &signed_info_id,
        &cert_id,
        &signed_props_id,
        alg,
        &digest_comprobante,
        &digest_signed_props,
        &digest_key_info,
        "",
        &cert_b64,
        &key_value_xml,
        &signing_time,
        &cert_digest_b64,
        &issuer_dn,
        &serial_dec,
    );
    let xml_with_digests = inject_before_closing_root(xml_sin_firmar, &sig_with_digests)?;
    let doc_si =
        build::parse_str(&xml_with_digests).map_err(|e| SriError::XmlDom(e.to_string()))?;

    let si_node = find_first_element_ns(&doc_si, Some(NS_DS), "SignedInfo")?;
    let c14n_si = c14n_1_0_subtree(&doc_si, si_node, false)
        .map_err(|e| SriError::Canonicalization(e.to_string()))?;

    let mut signer = Signer::new(alg.message_digest(), &cert_firma.clave_privada)
        .map_err(|e| SriError::FirmaCriptografica(e.to_string()))?;
    signer
        .update(&c14n_si)
        .map_err(|e| SriError::FirmaCriptografica(e.to_string()))?;
    let sig_bytes = signer
        .sign_to_vec()
        .map_err(|e| SriError::FirmaCriptografica(e.to_string()))?;
    let sig_b64 = BASE64.encode(sig_bytes);

    // 5. Ensamblar XML final con <ds:SignatureValue>.
    let sig_final = build_signature_block(
        &sig_id,
        &signed_info_id,
        &cert_id,
        &signed_props_id,
        alg,
        &digest_comprobante,
        &digest_signed_props,
        &digest_key_info,
        &sig_b64,
        &cert_b64,
        &key_value_xml,
        &signing_time,
        &cert_digest_b64,
        &issuer_dn,
        &serial_dec,
    );
    inject_before_closing_root(xml_sin_firmar, &sig_final)
}

/// Verifica localmente los digests C14N y la firma RSA de un XML XAdES-BES.
/// Útil para pruebas automáticas antes de enviar al ambiente `celcer` del SRI.
pub fn verificar_firma_local(xml_firmado: &str, alg: AlgoritmoFirma) -> Result<(), SriError> {
    let doc = build::parse_str(xml_firmado).map_err(|e| SriError::XmlDom(e.to_string()))?;

    // Extraer certificado embebido
    let cert_node = find_first_element_ns(&doc, Some(NS_DS), "X509Certificate")?;
    let cert_b64 = doc.text_content(cert_node).unwrap_or_default();
    let cert_der = BASE64
        .decode(cert_b64.trim())
        .map_err(|e| SriError::EstructuraFirmaInvalida(e.to_string()))?;
    let cert = X509::from_der(&cert_der).map_err(|e| SriError::Pkcs12(e.to_string()))?;
    let pubkey = cert
        .public_key()
        .map_err(|e| SriError::Pkcs12(e.to_string()))?;

    // Verificar digests de SignedProperties y KeyInfo
    let sp_node = find_first_element_ns(&doc, Some(NS_ETSI), "SignedProperties")?;
    let c14n_sp = c14n_1_0_subtree(&doc, sp_node, false)
        .map_err(|e| SriError::Canonicalization(e.to_string()))?;
    let expected_sp_digest = digest_b64(alg, &c14n_sp)?;

    let ki_node = find_first_element_ns(&doc, Some(NS_DS), "KeyInfo")?;
    let c14n_ki = c14n_1_0_subtree(&doc, ki_node, false)
        .map_err(|e| SriError::Canonicalization(e.to_string()))?;
    let expected_ki_digest = digest_b64(alg, &c14n_ki)?;

    let si_node = find_first_element_ns(&doc, Some(NS_DS), "SignedInfo")?;
    let mut digests_encontrados = Vec::new();
    for ref_node in doc.get_elements_by_tag_name_ns(si_node, Some(NS_DS), "Reference") {
        let uri = doc.get_attribute(ref_node, "URI").unwrap_or_default().to_string();
        let dv_node = doc
            .get_elements_by_tag_name_ns(ref_node, Some(NS_DS), "DigestValue")
            .next()
            .ok_or_else(|| {
                SriError::EstructuraFirmaInvalida("Reference sin DigestValue".to_string())
            })?;
        let dv = doc.text_content(dv_node).unwrap_or_default();
        digests_encontrados.push((uri, dv));
    }

    // Verificar SignatureValue sobre SignedInfo canonicalizado
    let c14n_si = c14n_1_0_subtree(&doc, si_node, false)
        .map_err(|e| SriError::Canonicalization(e.to_string()))?;
    let sv_node = find_first_element_ns(&doc, Some(NS_DS), "SignatureValue")?;
    let sv_b64 = doc.text_content(sv_node).unwrap_or_default();
    let sv_bytes = BASE64
        .decode(sv_b64.trim())
        .map_err(|e| SriError::EstructuraFirmaInvalida(e.to_string()))?;

    let mut verifier = Verifier::new(alg.message_digest(), &pubkey)
        .map_err(|e| SriError::FirmaCriptografica(e.to_string()))?;
    verifier
        .update(&c14n_si)
        .map_err(|e| SriError::FirmaCriptografica(e.to_string()))?;
    let ok = verifier
        .verify(&sv_bytes)
        .map_err(|e| SriError::FirmaCriptografica(e.to_string()))?;
    if !ok {
        return Err(SriError::FirmaCriptografica(
            "SignatureValue no coincide con SignedInfo".to_string(),
        ));
    }

    // Verificar digest del comprobante removiendo <ds:Signature> (transform enveloped-signature)
    let mut doc_sin_sig =
        build::parse_str(xml_firmado).map_err(|e| SriError::XmlDom(e.to_string()))?;
    let root = doc_sin_sig.document_element().unwrap();
    let sig_node = find_first_element_ns(&doc_sin_sig, Some(NS_DS), "Signature")?;
    doc_sin_sig
        .remove_child(root, sig_node)
        .map_err(|e| SriError::XmlDom(e.to_string()))?;
    let c14n_doc = c14n_1_0_document(&doc_sin_sig, false)
        .map_err(|e| SriError::Canonicalization(e.to_string()))?;
    let expected_doc_digest = digest_b64(alg, &c14n_doc)?;

    for (uri, dv) in digests_encontrados {
        if uri == "#comprobante" && dv != expected_doc_digest {
            return Err(SriError::FirmaCriptografica(
                "DigestValue de #comprobante no coincide".to_string(),
            ));
        } else if uri.starts_with("#SignedProperties") && dv != expected_sp_digest {
            return Err(SriError::FirmaCriptografica(
                "DigestValue de SignedProperties no coincide".to_string(),
            ));
        } else if uri.starts_with("#Certificate") && dv != expected_ki_digest {
            return Err(SriError::FirmaCriptografica(
                "DigestValue de KeyInfo no coincide".to_string(),
            ));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Ambiente, DetalleFactura, FacturaBorrador, TarifaIva, TipoIdentificacion};
    use crate::sri::xml::generar_xml_factura;
    use openssl::asn1::{Asn1Integer, Asn1Time};
    use openssl::bn::BigNum;
    use openssl::rsa::Rsa;
    use openssl::x509::X509NameBuilder;

    fn crear_p12_prueba(password: &str) -> Vec<u8> {
        let rsa = Rsa::generate(2048).unwrap();
        let pkey = PKey::from_rsa(rsa).unwrap();

        let mut name_builder = X509NameBuilder::new().unwrap();
        name_builder.append_entry_by_text("C", "EC").unwrap();
        name_builder
            .append_entry_by_text("O", "EMISOR PRUEBA")
            .unwrap();
        name_builder
            .append_entry_by_text("CN", "USUARIO PRUEBA")
            .unwrap();
        let name = name_builder.build();

        let mut builder = X509::builder().unwrap();
        builder.set_version(2).unwrap();
        let serial_bn = BigNum::from_u32(987_654_321).unwrap();
        let serial = Asn1Integer::from_bn(&serial_bn).unwrap();
        builder.set_serial_number(&serial).unwrap();
        builder.set_subject_name(&name).unwrap();
        builder.set_issuer_name(&name).unwrap();
        builder.set_pubkey(&pkey).unwrap();
        builder
            .set_not_before(&Asn1Time::days_from_now(0).unwrap())
            .unwrap();
        builder
            .set_not_after(&Asn1Time::days_from_now(365).unwrap())
            .unwrap();
        builder.sign(&pkey, MessageDigest::sha256()).unwrap();
        let cert = builder.build();

        let p12 = Pkcs12::builder()
            .name("test-sri")
            .pkey(&pkey)
            .cert(&cert)
            .build2(password)
            .unwrap();
        p12.to_der().unwrap()
    }

    fn factura_ejemplo() -> FacturaBorrador {
        use crate::sri::clave_acceso::{DatosClaveAcceso, generar_clave_acceso};
        use chrono::NaiveDate;
        use rust_decimal::Decimal;

        let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let clave_acceso = generar_clave_acceso(&DatosClaveAcceso {
            fecha_emision: fecha,
            codigo_documento: "01".to_string(),
            ruc_emisor: "1790016919001".to_string(),
            ambiente: Ambiente::Pruebas,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: 1,
            codigo_numerico: "12345678".to_string(),
        })
        .unwrap();

        FacturaBorrador {
            ambiente: Ambiente::Pruebas,
            razon_social_emisor: "MIGUEL PRUEBA S.A.".to_string(),
            nombre_comercial_emisor: Some("FACTURADOR TEST".to_string()),
            ruc_emisor: "1790016919001".to_string(),
            clave_acceso,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000001".to_string(),
            dir_matriz: "Av. Amazonas y Naciones Unidas".to_string(),
            dir_establecimiento: "Av. Amazonas y Naciones Unidas".to_string(),
            contribuyente_especial: None,
            obligado_contabilidad: false,
            contribuyente_rimpe: None,
            agente_retencion: None,
            fecha_emision: fecha,
            tipo_identificacion_comprador: TipoIdentificacion::Cedula,
            razon_social_comprador: "JUAN PEREZ".to_string(),
            identificacion_comprador: "1710034065".to_string(),
            direccion_comprador: Some("Quito, Ecuador".to_string()),
            correo_comprador: Some("cliente@ejemplo.com".to_string()),
            propina: Decimal::ZERO,
            formas_pago: vec![],
            detalles: vec![DetalleFactura {
                codigo_principal: "SERV-01".to_string(),
                codigo_auxiliar: None,
                descripcion: "Servicio de consultoría técnica & desarrollo".to_string(),
                cantidad: Decimal::from(2),
                precio_unitario: Decimal::from(50),
                descuento: Decimal::ZERO,
                tarifa_iva: TarifaIva::Quince,
            }],
            info_adicional: vec![],
        }
    }

    #[test]
    fn firma_y_verifica_xades_bes_sha1_y_sha256() {
        let p12_bytes = crear_p12_prueba("clave-secreta");
        let cert_firma = CertificadoFirma::desde_p12(&p12_bytes, "clave-secreta").unwrap();
        assert_eq!(cert_firma.serial_decimal().unwrap(), "987654321");

        let xml_base = generar_xml_factura(&factura_ejemplo()).unwrap();
        assert!(xml_base.contains("<codigoPorcentaje>4</codigoPorcentaje>"));
        assert!(xml_base.contains("<importeTotal>115.00</importeTotal>"));

        for alg in [AlgoritmoFirma::Sha1, AlgoritmoFirma::Sha256] {
            let xml_firmado = firmar_xml_xades_bes(&xml_base, &cert_firma, alg).unwrap();
            assert!(xml_firmado.contains("<ds:X509SerialNumber>987654321</ds:X509SerialNumber>"));
            verificar_firma_local(&xml_firmado, alg).unwrap();
        }
    }

    #[test]
    fn cubre_errores_pkcs12_estructura_y_firma_alterada() {
        assert!(matches!(
            CertificadoFirma::desde_p12(b"basura", "123"),
            Err(SriError::Pkcs12(_))
        ));
        let p12_bytes = crear_p12_prueba("clave-real");
        assert!(matches!(
            CertificadoFirma::desde_p12(&p12_bytes, "clave-mala"),
            Err(SriError::Pkcs12(_))
        ));

        let cert_firma = CertificadoFirma::desde_p12(&p12_bytes, "clave-real").unwrap();
        assert!(cert_firma.issuer_rfc2253().unwrap().contains("CN=USUARIO PRUEBA"));
        assert_eq!(escape_xml_text("A & B < C > D"), "A &amp; B &lt; C &gt; D");

        // XML inválido o sin atributo id="comprobante"
        assert!(matches!(
            firmar_xml_xades_bes("<no_cerrado>", &cert_firma, AlgoritmoFirma::Sha256),
            Err(SriError::XmlDom(_))
        ));
        assert!(matches!(
            firmar_xml_xades_bes("<factura/>", &cert_firma, AlgoritmoFirma::Sha256),
            Err(SriError::EstructuraFirmaInvalida(_))
        ));
        assert!(matches!(
            inject_before_closing_root("<factura/>", "<sig/>"),
            Err(SriError::EstructuraFirmaInvalida(_))
        ));

        let xml_base = generar_xml_factura(&factura_ejemplo()).unwrap();
        let xml_firmado =
            firmar_xml_xades_bes(&xml_base, &cert_firma, AlgoritmoFirma::Sha256).unwrap();

        // Alterar texto del comprobante -> cambia #comprobante o SignatureValue
        let alterado_doc = xml_firmado.replace("JUAN PEREZ", "OTRO NOMBRE");
        assert!(verificar_firma_local(&alterado_doc, AlgoritmoFirma::Sha256).is_err());

        // Alterar SignatureValue directamente -> falla verify
        let sv_start = xml_firmado.find("<ds:SignatureValue").unwrap();
        let sv_gt = xml_firmado[sv_start..].find('>').unwrap() + sv_start + 1;
        let sv_end = xml_firmado[sv_gt..].find("</ds:SignatureValue>").unwrap() + sv_gt;
        let mut sv_alterado = xml_firmado.clone();
        sv_alterado.replace_range(sv_gt..sv_end, &BASE64.encode(b"firma-falsa"));
        assert!(verificar_firma_local(&sv_alterado, AlgoritmoFirma::Sha256).is_err());

        // Base64 inválido en certificado y SignatureValue
        let bad_cert = xml_firmado.replace(
            "<ds:X509Certificate>",
            "<ds:X509Certificate>***",
        );
        assert!(verificar_firma_local(&bad_cert, AlgoritmoFirma::Sha256).is_err());

        let mut sv_bad_b64 = xml_firmado.clone();
        sv_bad_b64.replace_range(sv_gt..sv_end, "***not-b64***");
        assert!(verificar_firma_local(&sv_bad_b64, AlgoritmoFirma::Sha256).is_err());

        // Alterar #SignedProperties y #KeyInfo sin invalidar su XML (cambia su digest respecto a SignedInfo)
        let sp_alt = xml_firmado.replace("text/xml", "application/xml");
        assert!(verificar_firma_local(&sp_alt, AlgoritmoFirma::Sha256).is_err());
        let ki_alt = xml_firmado.replace("<ds:RSAKeyValue>", "<ds:RSAKeyValue Id=\"k\">");
        assert!(verificar_firma_local(&ki_alt, AlgoritmoFirma::Sha256).is_err());

        // Reference sin DigestValue / documento sin nodos requeridos
        let no_dv = xml_firmado.replace("<ds:DigestValue>", "<ds:Otro>");
        let no_dv = no_dv.replace("</ds:DigestValue>", "</ds:Otro>");
        assert!(verificar_firma_local(&no_dv, AlgoritmoFirma::Sha256).is_err());
        assert!(find_first_element_ns(&build::parse_str("<a/>").unwrap(), None, "b").is_err());

        // Certificado con clave EC (no RSA) -> rsa_key_value_xml devuelve vacío
        let ec_group = openssl::ec::EcGroup::from_curve_name(openssl::nid::Nid::X9_62_PRIME256V1).unwrap();
        let ec_key = openssl::ec::EcKey::generate(&ec_group).unwrap();
        let ec_pkey = PKey::from_ec_key(ec_key).unwrap();
        let mut nb = X509NameBuilder::new().unwrap();
        nb.append_entry_by_text("CN", "EC").unwrap();
        let ec_name = nb.build();
        let mut xb = X509::builder().unwrap();
        xb.set_subject_name(&ec_name).unwrap();
        xb.set_issuer_name(&ec_name).unwrap();
        xb.set_pubkey(&ec_pkey).unwrap();
        xb.set_not_before(&Asn1Time::days_from_now(0).unwrap()).unwrap();
        xb.set_not_after(&Asn1Time::days_from_now(30).unwrap()).unwrap();
        xb.sign(&ec_pkey, MessageDigest::sha256()).unwrap();
        let ec_cert = xb.build();
        assert_eq!(rsa_key_value_xml(&ec_cert).unwrap(), "");
    }
}
