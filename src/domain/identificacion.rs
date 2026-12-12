//! Validación de identificaciones ecuatorianas según reglas del SRI y Registro Civil.

use thiserror::Error;

use crate::domain::TipoIdentificacion;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum IdentificacionError {
    #[error("la identificación no puede estar vacía")]
    Vacia,
    #[error("la cédula debe tener exactamente 10 dígitos numéricos")]
    LongitudCedula,
    #[error("el RUC debe tener exactamente 13 dígitos numéricos")]
    LongitudRuc,
    #[error("código de provincia inválido ({0})")]
    ProvinciaInvalida(u8),
    #[error("tercer dígito inválido ({0})")]
    TercerDigitoInvalido(u8),
    #[error("código de establecimiento del RUC inválido (no puede ser 000)")]
    EstablecimientoInvalido,
    #[error("dígito verificador inválido")]
    DigitoVerificadorInvalido,
    #[error("consumidor final debe identificarse como 9999999999999")]
    ConsumidorFinalInvalido,
    #[error("identificación extranjera/pasaporte inválida (entre 1 y 20 caracteres alfanuméricos)")]
    PasaporteInvalido,
}

fn parse_digits(s: &str) -> Option<Vec<u8>> {
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(s.bytes().map(|b| b - b'0').collect())
}

fn validar_provincia(d0: u8, d1: u8) -> Result<(), IdentificacionError> {
    let prov = d0 * 10 + d1;
    if (1..=24).contains(&prov) || prov == 30 {
        Ok(())
    } else {
        Err(IdentificacionError::ProvinciaInvalida(prov))
    }
}

/// Valida una cédula ecuatoriana de 10 dígitos (Módulo 10).
pub fn validar_cedula(cedula: &str) -> Result<(), IdentificacionError> {
    if cedula.len() != 10 {
        return Err(IdentificacionError::LongitudCedula);
    }
    let d = parse_digits(cedula).ok_or(IdentificacionError::LongitudCedula)?;
    validar_provincia(d[0], d[1])?;
    if d[2] > 5 {
        return Err(IdentificacionError::TercerDigitoInvalido(d[2]));
    }

    let pesos = [2_u8, 1, 2, 1, 2, 1, 2, 1, 2];
    let mut suma = 0_u32;
    for i in 0..9 {
        let mut prod = d[i] * pesos[i];
        if prod >= 10 {
            prod -= 9;
        }
        suma += u32::from(prod);
    }
    let esperado = ((10 - (suma % 10)) % 10) as u8;
    if d[9] == esperado {
        Ok(())
    } else {
        Err(IdentificacionError::DigitoVerificadorInvalido)
    }
}

fn modulo11_ruc(digitos: &[u8], pesos: &[u8]) -> Result<u8, IdentificacionError> {
    let suma: u32 = digitos
        .iter()
        .zip(pesos.iter())
        .map(|(&d, &p)| u32::from(d) * u32::from(p))
        .sum();
    let rem = suma % 11;
    let dv = if rem == 0 { 0 } else { 11 - rem };
    if dv == 10 {
        return Err(IdentificacionError::DigitoVerificadorInvalido);
    }
    Ok(dv as u8)
}

/// Valida un RUC ecuatoriano de 13 dígitos (persona natural, sociedad pública o privada).
pub fn validar_ruc(ruc: &str) -> Result<(), IdentificacionError> {
    if ruc.len() != 13 {
        return Err(IdentificacionError::LongitudRuc);
    }
    let d = parse_digits(ruc).ok_or(IdentificacionError::LongitudRuc)?;
    validar_provincia(d[0], d[1])?;

    match d[2] {
        0..=5 => {
            validar_cedula(&ruc[..10])?;
            if &ruc[10..13] == "000" {
                return Err(IdentificacionError::EstablecimientoInvalido);
            }
            Ok(())
        }
        6 => {
            if &ruc[9..13] == "0000" {
                return Err(IdentificacionError::EstablecimientoInvalido);
            }
            let dv = modulo11_ruc(&d[..8], &[3, 2, 7, 6, 5, 4, 3, 2])?;
            if d[8] == dv {
                Ok(())
            } else {
                Err(IdentificacionError::DigitoVerificadorInvalido)
            }
        }
        9 => {
            if &ruc[10..13] == "000" {
                return Err(IdentificacionError::EstablecimientoInvalido);
            }
            let dv = modulo11_ruc(&d[..9], &[4, 3, 2, 7, 6, 5, 4, 3, 2])?;
            if d[9] == dv {
                Ok(())
            } else {
                Err(IdentificacionError::DigitoVerificadorInvalido)
            }
        }
        otro => Err(IdentificacionError::TercerDigitoInvalido(otro)),
    }
}

/// Valida cualquier identificación según su `TipoIdentificacion` del catálogo SRI.
pub fn validar_identificacion(
    tipo: TipoIdentificacion,
    valor: &str,
) -> Result<(), IdentificacionError> {
    let trimmed = valor.trim();
    if trimmed.is_empty() {
        return Err(IdentificacionError::Vacia);
    }
    match tipo {
        TipoIdentificacion::Cedula => validar_cedula(trimmed),
        TipoIdentificacion::Ruc => validar_ruc(trimmed),
        TipoIdentificacion::ConsumidorFinal => {
            if trimmed == "9999999999999" {
                Ok(())
            } else {
                Err(IdentificacionError::ConsumidorFinalInvalido)
            }
        }
        TipoIdentificacion::Pasaporte | TipoIdentificacion::IdentificacionExterior => {
            if (1..=20).contains(&trimmed.len())
                && trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-')
            {
                Ok(())
            } else {
                Err(IdentificacionError::PasaporteInvalido)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn construir_cedula(base9: &str) -> String {
        let d: Vec<u8> = base9.bytes().map(|b| b - b'0').collect();
        let pesos = [2_u8, 1, 2, 1, 2, 1, 2, 1, 2];
        let mut suma = 0_u32;
        for i in 0..9 {
            let mut p = d[i] * pesos[i];
            if p >= 10 {
                p -= 9;
            }
            suma += u32::from(p);
        }
        let dv = (10 - (suma % 10)) % 10;
        format!("{base9}{dv}")
    }

    fn construir_ruc_privado(base9: &str) -> String {
        let d: Vec<u8> = base9.bytes().map(|b| b - b'0').collect();
        let dv = modulo11_ruc(&d, &[4, 3, 2, 7, 6, 5, 4, 3, 2]).unwrap();
        format!("{base9}{dv}001")
    }

    fn construir_ruc_publico(base8: &str) -> String {
        let d: Vec<u8> = base8.bytes().map(|b| b - b'0').collect();
        let dv = modulo11_ruc(&d, &[3, 2, 7, 6, 5, 4, 3, 2]).unwrap();
        format!("{base8}{dv}0001")
    }

    #[test]
    fn valida_cedulas_y_rucs() {
        let ced = construir_cedula("171003406");
        assert!(validar_cedula(&ced).is_ok());
        assert!(validar_ruc(&format!("{ced}001")).is_ok());
        assert_eq!(
            validar_ruc(&format!("{ced}000")),
            Err(IdentificacionError::EstablecimientoInvalido)
        );

        let ruc_priv = construir_ruc_privado("179001691");
        assert!(validar_ruc(&ruc_priv).is_ok());

        let ruc_pub = construir_ruc_publico("17600015");
        assert!(validar_ruc(&ruc_pub).is_ok());

        assert!(validar_identificacion(TipoIdentificacion::ConsumidorFinal, "9999999999999").is_ok());
        assert!(validar_identificacion(TipoIdentificacion::Pasaporte, "AB-123456").is_ok());
    }

    #[test]
    fn rechaza_identificaciones_invalidas() {
        assert_eq!(
            validar_cedula("9910034065"),
            Err(IdentificacionError::ProvinciaInvalida(99))
        );
        assert_eq!(
            validar_cedula("1710034060"),
            Err(IdentificacionError::DigitoVerificadorInvalido)
        );
        assert_eq!(
            validar_ruc("1770016919001"),
            Err(IdentificacionError::TercerDigitoInvalido(7))
        );
    }

    #[test]
    fn cubre_todos_los_errores_y_casos_especiales_identificacion() {
        // Vacía y con espacios
        assert_eq!(
            validar_identificacion(TipoIdentificacion::Cedula, "   "),
            Err(IdentificacionError::Vacia)
        );
        // Longitud y caracteres no numéricos en cédula
        assert_eq!(validar_cedula("123"), Err(IdentificacionError::LongitudCedula));
        assert_eq!(validar_cedula("171003406A"), Err(IdentificacionError::LongitudCedula));
        // Tercer dígito > 5 en cédula
        assert_eq!(
            validar_cedula("1760034065"),
            Err(IdentificacionError::TercerDigitoInvalido(6))
        );
        // Provincia 30 (ecuatorianos en el exterior) válida
        let ced_ext = construir_cedula("301003406");
        assert!(validar_identificacion(TipoIdentificacion::Cedula, &ced_ext).is_ok());

        // Longitud y caracteres no numéricos en RUC
        assert_eq!(validar_ruc("12345"), Err(IdentificacionError::LongitudRuc));
        assert_eq!(validar_ruc("179001691900A"), Err(IdentificacionError::LongitudRuc));

        // RUC público (tercer dígito 6): estab 0000 y dígito verificador malo
        let ruc_pub = construir_ruc_publico("17600015");
        assert!(validar_identificacion(TipoIdentificacion::Ruc, &ruc_pub).is_ok());
        assert_eq!(
            validar_ruc("1760001510000"),
            Err(IdentificacionError::EstablecimientoInvalido)
        );
        let mut ruc_pub_mal = ruc_pub.clone().into_bytes();
        ruc_pub_mal[8] = if ruc_pub_mal[8] == b'0' { b'1' } else { b'0' };
        assert_eq!(
            validar_ruc(&String::from_utf8(ruc_pub_mal).unwrap()),
            Err(IdentificacionError::DigitoVerificadorInvalido)
        );

        // RUC privado (tercer dígito 9): estab 000 y dígito verificador malo
        let ruc_priv = construir_ruc_privado("179001691");
        assert_eq!(
            validar_ruc("1790016919000"),
            Err(IdentificacionError::EstablecimientoInvalido)
        );
        let mut ruc_priv_mal = ruc_priv.into_bytes();
        ruc_priv_mal[9] = if ruc_priv_mal[9] == b'0' { b'1' } else { b'0' };
        assert_eq!(
            validar_ruc(&String::from_utf8(ruc_priv_mal).unwrap()),
            Err(IdentificacionError::DigitoVerificadorInvalido)
        );

        // Módulo 11 con dv == 10 (ej. 00000001 * pesos -> suma=2 -> rem=2 -> dv=9; buscamos suma%11==1 -> dv=10)
        // Base 8 con último dígito = 6 -> suma = 6*2 = 12 -> 12 % 11 = 1 -> dv = 10 -> DigitoVerificadorInvalido
        assert_eq!(
            validar_ruc("1760000200001"), // 1*3+7*2+6*7+0+0+0+0+2*2 = 3+14+42+4=63%11=8 -> dv=3, probemos uno exacto
            Err(IdentificacionError::DigitoVerificadorInvalido)
        );
        // Exacto dv == 10: d=[1,0,6,0,0,0,0,9] -> 1*3 + 6*7 + 9*2 = 3+42+18 = 63; queremos sum%11==1, e.g. 67: 1*3+6*7+0+... -> 45, faltan 22 (sum=67%11=1): d[1]=1(+2=47), d[7]=? mejor usar helper directo:
        assert_eq!(
            modulo11_ruc(&[0, 0, 0, 0, 0, 0, 0, 6], &[3, 2, 7, 6, 5, 4, 3, 2]),
            Err(IdentificacionError::DigitoVerificadorInvalido)
        );

        // Consumidor final inválido
        assert_eq!(
            validar_identificacion(TipoIdentificacion::ConsumidorFinal, "9999999999998"),
            Err(IdentificacionError::ConsumidorFinalInvalido)
        );

        // Pasaporte e identificación exterior
        assert!(validar_identificacion(TipoIdentificacion::IdentificacionExterior, "EXT-9988").is_ok());
        assert_eq!(
            validar_identificacion(TipoIdentificacion::Pasaporte, "AB@123"),
            Err(IdentificacionError::PasaporteInvalido)
        );
        assert_eq!(
            validar_identificacion(TipoIdentificacion::IdentificacionExterior, &"A".repeat(21)),
            Err(IdentificacionError::PasaporteInvalido)
        );
    }
}
