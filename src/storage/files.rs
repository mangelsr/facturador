//! Organización en disco de base de datos, XMLs y PDFs RIDE por año/mes.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{Datelike, NaiveDate};
use directories::ProjectDirs;

use crate::domain::Ambiente;
use crate::storage::StorageError;

/// Rutas locales de datos de la aplicación.
#[derive(Debug, Clone)]
pub struct RutasApp {
    pub base_dir: PathBuf,
}

impl RutasApp {
    /// Usa el directorio estándar de datos del usuario en el sistema operativo.
    pub fn sistema() -> Result<Self, StorageError> {
        let dirs = ProjectDirs::from("ec", "facturador", "facturador").ok_or_else(|| {
            StorageError::Io("no se pudo determinar el directorio de datos del usuario".to_string())
        })?;
        let base_dir = dirs.data_local_dir().to_path_buf();
        fs::create_dir_all(&base_dir).map_err(|e| StorageError::Io(e.to_string()))?;
        Ok(Self { base_dir })
    }

    /// Crea una instancia apuntando a un directorio explícito (útil para pruebas o modo portable).
    pub fn en_directorio(base_dir: impl Into<PathBuf>) -> Result<Self, StorageError> {
        let base_dir = base_dir.into();
        fs::create_dir_all(&base_dir).map_err(|e| StorageError::Io(e.to_string()))?;
        Ok(Self { base_dir })
    }

    pub fn db_path(&self) -> PathBuf {
        self.base_dir.join("facturador.sqlite3")
    }

    pub fn carpeta_comprobante(&self, ambiente: Ambiente, fecha: NaiveDate) -> PathBuf {
        let amb = match ambiente {
            Ambiente::Pruebas => "pruebas",
            Ambiente::Produccion => "produccion",
        };
        self.base_dir
            .join("comprobantes")
            .join(amb)
            .join(format!("{:04}", fecha.year()))
            .join(format!("{:02}", fecha.month()))
    }

    fn guardar_archivo(&self, path: &Path, contenido: &[u8]) -> Result<PathBuf, StorageError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| StorageError::Io(e.to_string()))?;
        }
        fs::write(path, contenido).map_err(|e| StorageError::Io(e.to_string()))?;
        Ok(path.to_path_buf())
    }

    pub fn guardar_xml_sin_firmar(
        &self,
        ambiente: Ambiente,
        fecha: NaiveDate,
        clave_acceso: &str,
        xml: &str,
    ) -> Result<PathBuf, StorageError> {
        let path = self
            .carpeta_comprobante(ambiente, fecha)
            .join(format!("{clave_acceso}_sin_firmar.xml"));
        self.guardar_archivo(&path, xml.as_bytes())
    }

    pub fn guardar_xml_firmado(
        &self,
        ambiente: Ambiente,
        fecha: NaiveDate,
        clave_acceso: &str,
        xml: &str,
    ) -> Result<PathBuf, StorageError> {
        let path = self
            .carpeta_comprobante(ambiente, fecha)
            .join(format!("{clave_acceso}_firmado.xml"));
        self.guardar_archivo(&path, xml.as_bytes())
    }

    pub fn guardar_xml_autorizado(
        &self,
        ambiente: Ambiente,
        fecha: NaiveDate,
        clave_acceso: &str,
        xml: &str,
    ) -> Result<PathBuf, StorageError> {
        let path = self
            .carpeta_comprobante(ambiente, fecha)
            .join(format!("{clave_acceso}.xml"));
        self.guardar_archivo(&path, xml.as_bytes())
    }

    pub fn ruta_ride_pdf(
        &self,
        ambiente: Ambiente,
        fecha: NaiveDate,
        clave_acceso: &str,
    ) -> Result<PathBuf, StorageError> {
        let dir = self.carpeta_comprobante(ambiente, fecha);
        fs::create_dir_all(&dir).map_err(|e| StorageError::Io(e.to_string()))?;
        Ok(dir.join(format!("{clave_acceso}.pdf")))
    }

    /// Devuelve la ruta del archivo de logs y crea el directorio `logs/` si no existe.
    pub fn log_path(&self) -> Result<PathBuf, StorageError> {
        let dir = self.base_dir.join("logs");
        fs::create_dir_all(&dir).map_err(|e| StorageError::Io(e.to_string()))?;
        Ok(dir.join("facturador.log"))
    }

    /// Rota `facturador.log` a `facturador.log.1` si supera `max_bytes` y retorna la ruta activa.
    pub fn rotar_log_si_excede(&self, max_bytes: u64) -> Result<PathBuf, StorageError> {
        let lp = self.log_path()?;
        if let Ok(meta) = fs::metadata(&lp)
            && meta.len() >= max_bytes
        {
            let backup = lp.with_extension("log.1");
            let _ = fs::remove_file(&backup);
            fs::rename(&lp, &backup).map_err(|e| StorageError::Io(e.to_string()))?;
        }
        Ok(lp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_path_crea_directorio_logs_y_rota_si_excede() {
        let base = std::env::temp_dir().join(format!("facturador_log_{}", std::process::id()));
        let rutas = RutasApp::en_directorio(base.clone()).unwrap();
        let lp = rutas.log_path().unwrap();
        assert!(lp.ends_with("logs/facturador.log"));
        assert!(base.join("logs").exists());

        fs::write(&lp, b"0123456789abcdef").unwrap();
        let rotado = rutas.rotar_log_si_excede(8).unwrap();
        assert_eq!(rotado, lp);
        assert!(lp.with_extension("log.1").exists());
        assert!(!lp.exists());

        let _ = fs::remove_dir_all(&base);
    }
}
