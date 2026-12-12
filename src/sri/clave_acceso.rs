//! Generación y validación de Claves de Acceso de 49 dígitos (Módulo 11) del SRI.

use chrono::NaiveDate;

use crate::domain::Ambiente;
use crate::sri::error::SriError;

/// Datos necesarios para construir la Clave de Acceso de un comprobante electrónico.
#[derive(Debug, Clone)]
pub struct DatosClaveAcceso {
    pub fecha_emision: NaiveDate,
    pub codigo_documento: String,
    pub ruc_emisor: String,
    pub ambiente: Ambiente,
    pub establecimiento: String,
    pub punto_emision: String,
    pub secuencial: u32,
    pub codigo_numerico: String,
}

fn es_digitos(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_digit())
}

/// Calcula el dígito verificador Módulo 11 sobre los primeros 48 dígitos de la clave de acceso.
pub fn calcular_digito_modulo11(cadena48: &str) -> Result<u8, SriError> {
    if !es_digitos(cadena48, 48) {
        return Err(SriError::ClaveAccesoInvalida(
            "la base para Módulo 11 debe tener exactamente 48 dígitos".to_string(),
        ));
    }

    let mut factor = 2_u32;
    let mut suma = 0_u32;
    for b in cadena48.bytes().rev() {
        let digito = u32::from(b - b'0');
        suma += digito * factor;
        factor = if factor >= 7 { 2 } else { factor + 1 };
    }

    let residuo = suma % 11;
    let dv = match 11 - residuo {
        11 => 0,
        10 => 1,
        v => v as u8,
    };
    Ok(dv)
}

/// Genera una Clave de Acceso de 49 dígitos válida según la Ficha Técnica del SRI.
pub fn generar_clave_acceso(datos: &DatosClaveAcceso) -> Result<String, SriError> {
    if !es_digitos(&datos.codigo_documento, 2) {
        return Err(SriError::ClaveAccesoInvalida(
            "codDoc debe tener 2 dígitos".to_string(),
        ));
    }
    if !es_digitos(&datos.ruc_emisor, 13) {
        return Err(SriError::ClaveAccesoInvalida(
            "RUC emisor debe tener 13 dígitos".to_string(),
        ));
    }
    if !es_digitos(&datos.establecimiento, 3) || !es_digitos(&datos.punto_emision, 3) {
        return Err(SriError::ClaveAccesoInvalida(
            "establecimiento y punto de emisión deben tener 3 dígitos cada uno".to_string(),
        ));
    }
    if datos.secuencial == 0 || datos.secuencial > 999_999_999 {
        return Err(SriError::ClaveAccesoInvalida(
            "secuencial debe estar entre 1 y 999999999".to_string(),
        ));
    }
    if !es_digitos(&datos.codigo_numerico, 8) {
        return Err(SriError::ClaveAccesoInvalida(
            "código numérico debe tener 8 dígitos".to_string(),
        ));
    }

    let fecha = datos.fecha_emision.format("%d%m%Y").to_string();
    let base48 = format!(
        "{fecha}{cod_doc}{ruc}{amb}{estab}{pto}{sec:09}{cod_num}1",
        cod_doc = datos.codigo_documento,
        ruc = datos.ruc_emisor,
        amb = datos.ambiente.codigo(),
        estab = datos.establecimiento,
        pto = datos.punto_emision,
        sec = datos.secuencial,
        cod_num = datos.codigo_numerico,
    );

    let dv = calcular_digito_modulo11(&base48)?;
    Ok(format!("{base48}{dv}"))
}

/// Verifica que una Clave de Acceso tenga 49 dígitos y su dígito verificador Módulo 11 sea correcto.
pub fn validar_clave_acceso(clave: &str) -> Result<(), SriError> {
    if !es_digitos(clave, 49) {
        return Err(SriError::ClaveAccesoInvalida(
            "la clave de acceso debe tener exactamente 49 dígitos".to_string(),
        ));
    }
    let esperado = calcular_digito_modulo11(&clave[..48])?;
    let actual = clave.as_bytes()[48] - b'0';
    if actual == esperado {
        Ok(())
    } else {
        Err(SriError::ClaveAccesoInvalida(format!(
            "dígito verificador inválido: se esperaba {esperado}, se obtuvo {actual}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genera_y_valida_clave_de_acceso_49_digitos() {
        let datos = DatosClaveAcceso {
            fecha_emision: NaiveDate::from_ymd_opt(2026, 12, 12).unwrap(),
            codigo_documento: "01".to_string(),
            ruc_emisor: "1790012345001".to_string(),
            ambiente: Ambiente::Pruebas,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: 1,
            codigo_numerico: "12345678".to_string(),
        };

        let clave = generar_clave_acceso(&datos).unwrap();
        assert_eq!(clave.len(), 49);
        assert!(clave.starts_with("121220260117900123450011001001000000001123456781"));
        validar_clave_acceso(&clave).unwrap();
    }

    #[test]
    fn modulo11_maneja_casos_especiales_10_y_11() {
        // Verificar casos conocidos donde 11 - (sum % 11) da 10 (->1) y 11 (->0)
        // Para 47 ceros + último dígito:
        // d=0 -> sum=0 -> rem=0 -> 11-0=11 -> 0
        let zeros = "0".repeat(48);
        assert_eq!(calcular_digito_modulo11(&zeros).unwrap(), 0);

        // d=6 al final -> sum=6*2=12 -> rem=1 -> 11-1=10 -> 1
        let mut casi_ceros = "0".repeat(47);
        casi_ceros.push('6');
        assert_eq!(calcular_digito_modulo11(&casi_ceros).unwrap(), 1);
    }

    #[test]
    fn rechaza_parametros_y_claves_invalidas() {
        assert!(calcular_digito_modulo11("123").is_err());
        assert!(calcular_digito_modulo11(&format!("{}a", "0".repeat(47))).is_err());

        let base = DatosClaveAcceso {
            fecha_emision: NaiveDate::from_ymd_opt(2026, 12, 12).unwrap(),
            codigo_documento: "01".to_string(),
            ruc_emisor: "1790012345001".to_string(),
            ambiente: Ambiente::Produccion,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: 1,
            codigo_numerico: "12345678".to_string(),
        };
        let clave_prod = generar_clave_acceso(&base).unwrap();
        assert!(validar_clave_acceso(&clave_prod).is_ok());

        let mut mal_cod = base.clone();
        mal_cod.codigo_documento = "1".to_string();
        assert!(generar_clave_acceso(&mal_cod).is_err());

        let mut mal_ruc = base.clone();
        mal_ruc.ruc_emisor = "179".to_string();
        assert!(generar_clave_acceso(&mal_ruc).is_err());

        let mut mal_estab = base.clone();
        mal_estab.establecimiento = "01".to_string();
        assert!(generar_clave_acceso(&mal_estab).is_err());

        let mut mal_sec = base.clone();
        mal_sec.secuencial = 0;
        assert!(generar_clave_acceso(&mal_sec).is_err());

        let mut mal_num = base.clone();
        mal_num.codigo_numerico = "123".to_string();
        assert!(generar_clave_acceso(&mal_num).is_err());

        assert!(validar_clave_acceso("1234").is_err());
        let mut altered = clave_prod.into_bytes();
        altered[48] = if altered[48] == b'0' { b'1' } else { b'0' };
        assert!(validar_clave_acceso(&String::from_utf8(altered).unwrap()).is_err());
    }
}
