//! Manejo seguro de contraseñas (.p12 y SMTP) usando el keyring del sistema
//! con respaldo en memoria para la sesión actual si no hay servicio de llavero.

use std::collections::HashMap;
use std::sync::RwLock;

use keyring::Entry;
use tracing::warn;

const SERVICIO_KEYRING: &str = "ec.facturador.sri";

pub const SECRETO_P12_PASSWORD: &str = "p12_password";
pub const SECRETO_SMTP_PASSWORD: &str = "smtp_password";

/// Almacén híbrido (llavero del SO + caché en memoria por sesión).
#[derive(Debug, Default)]
pub struct AlmacenSecretos {
    sesion: RwLock<HashMap<String, String>>,
    solo_sesion: bool,
}

impl AlmacenSecretos {
    pub fn nuevo() -> Self {
        Self::default()
    }

    /// Crea un almacén que solo guarda secretos en memoria durante la sesión (ideal para pruebas).
    pub fn solo_en_memoria() -> Self {
        Self {
            sesion: RwLock::new(HashMap::new()),
            solo_sesion: true,
        }
    }

    /// Guarda un secreto en memoria y trata de persistirlo en el keyring del sistema.
    /// Devuelve `Ok(true)` si se guardó en el keyring del SO, o `Ok(false)` si solo quedó en memoria.
    pub fn guardar(&self, clave: &str, valor: &str) -> Result<bool, String> {
        {
            let mut map = self
                .sesion
                .write()
                .map_err(|e| format!("lock de secretos: {e}"))?;
            map.insert(clave.to_string(), valor.to_string());
        }

        if self.solo_sesion {
            return Ok(false);
        }

        match Entry::new(SERVICIO_KEYRING, clave) {
            Ok(entry) => match entry.set_password(valor) {
                Ok(()) => Ok(true),
                Err(e) => {
                    warn!(clave = %clave, error = %e, "No se pudo guardar secreto en keyring del sistema");
                    Ok(false)
                }
            },
            Err(e) => {
                warn!(clave = %clave, error = %e, "No se pudo inicializar entrada en keyring del sistema");
                Ok(false)
            }
        }
    }

    /// Obtiene un secreto desde la caché de sesión o desde el keyring del sistema.
    pub fn obtener(&self, clave: &str) -> Result<Option<String>, String> {
        {
            let map = self
                .sesion
                .read()
                .map_err(|e| format!("lock de secretos: {e}"))?;
            if let Some(v) = map.get(clave) {
                return Ok(Some(v.clone()));
            }
        }

        if self.solo_sesion {
            return Ok(None);
        }

        let Ok(entry) = Entry::new(SERVICIO_KEYRING, clave) else {
            return Ok(None);
        };
        match entry.get_password() {
            Ok(val) => {
                if let Ok(mut map) = self.sesion.write() {
                    map.insert(clave.to_string(), val.clone());
                }
                Ok(Some(val))
            }
            Err(keyring::Error::NoEntry) | Err(keyring::Error::NoDefaultStore) => Ok(None),
            Err(e) => {
                warn!(clave = %clave, error = %e, "Error leyendo secreto del keyring del sistema");
                Ok(None)
            }
        }
    }

    /// Elimina un secreto de la sesión y del keyring del sistema.
    pub fn eliminar(&self, clave: &str) -> Result<(), String> {
        {
            let mut map = self
                .sesion
                .write()
                .map_err(|e| format!("lock de secretos: {e}"))?;
            map.remove(clave);
        }

        if !self.solo_sesion
            && let Ok(entry) = Entry::new(SERVICIO_KEYRING, clave)
        {
            let _ = entry.delete_credential();
        }
        Ok(())
    }
}
