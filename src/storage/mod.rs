//! Capa de persistencia local (SQLite + almacenamiento de XML/PDF + secretos).

pub mod files;
pub mod migrations;
pub mod models;
pub mod secrets;

use std::str::FromStr;
use std::sync::Mutex;

use chrono::{Local, NaiveDate};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params, params_from_iter};
use rust_decimal::Decimal;
use thiserror::Error;

use crate::domain::{Ambiente, TarifaIva, TipoComprobante, TipoIdentificacion};
use crate::storage::files::RutasApp;
use crate::storage::migrations::aplicar_migraciones;
use crate::storage::models::{
    Cliente, ConfigEmisor, ConfigSmtp, EstadoFactura, FacturaRegistro, FiltroFacturas,
    MensajeSriGuardado, Producto, PuntoEmision,
};

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("error de SQLite: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("error de entrada/salida: {0}")]
    Io(String),

    #[error("dato corrupto o inválido en base de datos: {0}")]
    DatosInvalidos(String),

    #[error("no existe el punto de emisión {0}-{1}")]
    PuntoEmisionNoEncontrado(String, String),

    #[error("error de concurrencia al acceder a la base de datos")]
    Lock,
}

fn ahora_iso() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

fn ambiente_to_db(a: Ambiente) -> &'static str {
    match a {
        Ambiente::Pruebas => "pruebas",
        Ambiente::Produccion => "produccion",
    }
}

fn ambiente_from_db(s: &str) -> Result<Ambiente, StorageError> {
    match s {
        "pruebas" => Ok(Ambiente::Pruebas),
        "produccion" => Ok(Ambiente::Produccion),
        other => Err(StorageError::DatosInvalidos(format!(
            "ambiente desconocido: {other}"
        ))),
    }
}

fn tipo_id_from_codigo(cod: &str) -> Result<TipoIdentificacion, StorageError> {
    match cod {
        "04" => Ok(TipoIdentificacion::Ruc),
        "05" => Ok(TipoIdentificacion::Cedula),
        "06" => Ok(TipoIdentificacion::Pasaporte),
        "07" => Ok(TipoIdentificacion::ConsumidorFinal),
        "08" => Ok(TipoIdentificacion::IdentificacionExterior),
        other => Err(StorageError::DatosInvalidos(format!(
            "tipoIdentificacion desconocido: {other}"
        ))),
    }
}

fn tarifa_to_db(t: TarifaIva) -> &'static str {
    match t {
        TarifaIva::Cero => "Cero",
        TarifaIva::Cinco => "Cinco",
        TarifaIva::Ocho => "Ocho",
        TarifaIva::Quince => "Quince",
        TarifaIva::NoObjeto => "NoObjeto",
        TarifaIva::Exento => "Exento",
    }
}

fn tarifa_from_db(s: &str) -> Result<TarifaIva, StorageError> {
    match s {
        "Cero" => Ok(TarifaIva::Cero),
        "Cinco" => Ok(TarifaIva::Cinco),
        "Ocho" => Ok(TarifaIva::Ocho),
        "Quince" => Ok(TarifaIva::Quince),
        "NoObjeto" => Ok(TarifaIva::NoObjeto),
        "Exento" => Ok(TarifaIva::Exento),
        other => Err(StorageError::DatosInvalidos(format!(
            "tarifa IVA desconocida: {other}"
        ))),
    }
}

fn parse_decimal(s: &str) -> Result<Decimal, StorageError> {
    Decimal::from_str(s)
        .map_err(|e| StorageError::DatosInvalidos(format!("decimal inválido '{s}': {e}")))
}

fn parse_fecha(s: &str) -> Result<NaiveDate, StorageError> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|e| StorageError::DatosInvalidos(format!("fecha inválida '{s}': {e}")))
}

/// Repositorio principal respaldado por SQLite local.
pub struct SqliteStorage {
    conn: Mutex<Connection>,
    pub rutas: RutasApp,
}

impl SqliteStorage {
    /// Abre o crea la base de datos SQLite en las rutas indicadas y aplica migraciones.
    pub fn abrir(rutas: RutasApp) -> Result<Self, StorageError> {
        let db_path = rutas.db_path();
        let conn = Connection::open(db_path)?;
        aplicar_migraciones(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            rutas,
        })
    }

    /// Abre la base de datos estándar en el directorio de datos del sistema.
    pub fn abrir_sistema() -> Result<Self, StorageError> {
        let rutas = RutasApp::sistema()?;
        Self::abrir(rutas)
    }

    fn conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>, StorageError> {
        self.conn.lock().map_err(|_| StorageError::Lock)
    }

    // -------------------------------------------------------------------------
    // Preferencias de aplicación
    // -------------------------------------------------------------------------

    pub fn obtener_preferencia(&self, clave: &str) -> Result<Option<String>, StorageError> {
        let conn = self.conn()?;
        let val = conn
            .query_row(
                "SELECT valor FROM preferencias WHERE clave = ?1",
                params![clave],
                |r| r.get(0),
            )
            .optional()?;
        Ok(val)
    }

    pub fn guardar_preferencia(&self, clave: &str, valor: &str) -> Result<(), StorageError> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO preferencias (clave, valor) VALUES (?1, ?2)
             ON CONFLICT(clave) DO UPDATE SET valor = excluded.valor",
            params![clave, valor],
        )?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Emisor y SMTP
    // -------------------------------------------------------------------------

    pub fn obtener_emisor(&self) -> Result<Option<ConfigEmisor>, StorageError> {
        let conn = self.conn()?;
        let row = conn
            .query_row(
                "SELECT ruc, razon_social, nombre_comercial, dir_matriz, dir_establecimiento,
                        obligado_contabilidad, contribuyente_especial, contribuyente_rimpe,
                        agente_retencion, logo_path, p12_path, ambiente
                 FROM emisor WHERE id = 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, Option<String>>(7)?,
                        r.get::<_, Option<String>>(8)?,
                        r.get::<_, Option<String>>(9)?,
                        r.get::<_, Option<String>>(10)?,
                        r.get::<_, String>(11)?,
                    ))
                },
            )
            .optional()?;

        let Some((
            ruc,
            razon_social,
            nombre_comercial,
            dir_matriz,
            dir_establecimiento,
            obligado,
            contribuyente_especial,
            contribuyente_rimpe,
            agente_retencion,
            logo_path,
            p12_path,
            ambiente,
        )) = row
        else {
            return Ok(None);
        };

        Ok(Some(ConfigEmisor {
            ruc,
            razon_social,
            nombre_comercial,
            dir_matriz,
            dir_establecimiento,
            obligado_contabilidad: obligado != 0,
            contribuyente_especial,
            contribuyente_rimpe,
            agente_retencion,
            logo_path,
            p12_path,
            ambiente: ambiente_from_db(&ambiente)?,
        }))
    }

    pub fn guardar_emisor(&self, cfg: &ConfigEmisor) -> Result<(), StorageError> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO emisor (
                id, ruc, razon_social, nombre_comercial, dir_matriz, dir_establecimiento,
                obligado_contabilidad, contribuyente_especial, contribuyente_rimpe,
                agente_retencion, logo_path, p12_path, ambiente, actualizado_en
             ) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(id) DO UPDATE SET
                ruc = excluded.ruc,
                razon_social = excluded.razon_social,
                nombre_comercial = excluded.nombre_comercial,
                dir_matriz = excluded.dir_matriz,
                dir_establecimiento = excluded.dir_establecimiento,
                obligado_contabilidad = excluded.obligado_contabilidad,
                contribuyente_especial = excluded.contribuyente_especial,
                contribuyente_rimpe = excluded.contribuyente_rimpe,
                agente_retencion = excluded.agente_retencion,
                logo_path = excluded.logo_path,
                p12_path = excluded.p12_path,
                ambiente = excluded.ambiente,
                actualizado_en = excluded.actualizado_en",
            params![
                cfg.ruc.trim(),
                cfg.razon_social.trim(),
                cfg.nombre_comercial,
                cfg.dir_matriz.trim(),
                cfg.dir_establecimiento.trim(),
                if cfg.obligado_contabilidad { 1 } else { 0 },
                cfg.contribuyente_especial,
                cfg.contribuyente_rimpe,
                cfg.agente_retencion,
                cfg.logo_path,
                cfg.p12_path,
                ambiente_to_db(cfg.ambiente),
                ahora_iso(),
            ],
        )?;
        Ok(())
    }

    pub fn obtener_smtp(&self) -> Result<Option<ConfigSmtp>, StorageError> {
        let conn = self.conn()?;
        let row = conn
            .query_row(
                "SELECT host, port, usuario, remitente_nombre, remitente_correo, usar_tls, habilitado
                 FROM smtp_config WHERE id = 1",
                [],
                |r| {
                    Ok(ConfigSmtp {
                        host: r.get(0)?,
                        port: r.get::<_, i64>(1)? as u16,
                        usuario: r.get(2)?,
                        remitente_nombre: r.get(3)?,
                        remitente_correo: r.get(4)?,
                        usar_tls: r.get::<_, i64>(5)? != 0,
                        habilitado: r.get::<_, i64>(6)? != 0,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn guardar_smtp(&self, cfg: &ConfigSmtp) -> Result<(), StorageError> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO smtp_config (
                id, host, port, usuario, remitente_nombre, remitente_correo, usar_tls, habilitado
             ) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                host = excluded.host,
                port = excluded.port,
                usuario = excluded.usuario,
                remitente_nombre = excluded.remitente_nombre,
                remitente_correo = excluded.remitente_correo,
                usar_tls = excluded.usar_tls,
                habilitado = excluded.habilitado",
            params![
                cfg.host.trim(),
                i64::from(cfg.port),
                cfg.usuario.trim(),
                cfg.remitente_nombre.trim(),
                cfg.remitente_correo.trim(),
                if cfg.usar_tls { 1 } else { 0 },
                if cfg.habilitado { 1 } else { 0 },
            ],
        )?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Puntos de emisión y secuenciales atómicos
    // -------------------------------------------------------------------------

    pub fn listar_puntos_emision(&self) -> Result<Vec<PuntoEmision>, StorageError> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, establecimiento, punto_emision, siguiente_secuencial,
                    siguiente_secuencial_nc, siguiente_secuencial_ret, activo
             FROM puntos_emision ORDER BY establecimiento, punto_emision",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(PuntoEmision {
                id: r.get(0)?,
                establecimiento: r.get(1)?,
                punto_emision: r.get(2)?,
                siguiente_secuencial: r.get::<_, i64>(3)? as u32,
                siguiente_secuencial_nc: r.get::<_, i64>(4)? as u32,
                siguiente_secuencial_ret: r.get::<_, i64>(5)? as u32,
                activo: r.get::<_, i64>(6)? != 0,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Ajusta o crea un punto de emisión con el siguiente secuencial deseado para Facturas (`01`).
    pub fn guardar_punto_emision(
        &self,
        establecimiento: &str,
        punto_emision: &str,
        siguiente_secuencial: u32,
    ) -> Result<(), StorageError> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO puntos_emision (establecimiento, punto_emision, siguiente_secuencial, activo)
             VALUES (?1, ?2, ?3, 1)
             ON CONFLICT(establecimiento, punto_emision) DO UPDATE SET
                siguiente_secuencial = excluded.siguiente_secuencial,
                activo = 1",
            params![establecimiento, punto_emision, i64::from(siguiente_secuencial.max(1))],
        )?;
        Ok(())
    }

    /// Ajusta o crea un punto de emisión especificando secuenciales iniciales para Factura (`01`), NC (`04`) y Retención (`07`).
    pub fn guardar_punto_emision_completo(
        &self,
        establecimiento: &str,
        punto_emision: &str,
        sec_fac: u32,
        sec_nc: u32,
        sec_ret: u32,
    ) -> Result<(), StorageError> {
        let conn = self.conn()?;
        conn.execute(
            "INSERT INTO puntos_emision (
                establecimiento, punto_emision, siguiente_secuencial,
                siguiente_secuencial_nc, siguiente_secuencial_ret, activo
             ) VALUES (?1, ?2, ?3, ?4, ?5, 1)
             ON CONFLICT(establecimiento, punto_emision) DO UPDATE SET
                siguiente_secuencial = excluded.siguiente_secuencial,
                siguiente_secuencial_nc = excluded.siguiente_secuencial_nc,
                siguiente_secuencial_ret = excluded.siguiente_secuencial_ret,
                activo = 1",
            params![
                establecimiento,
                punto_emision,
                i64::from(sec_fac.max(1)),
                i64::from(sec_nc.max(1)),
                i64::from(sec_ret.max(1)),
            ],
        )?;
        Ok(())
    }

    /// Reserva e incrementa atómicamente el siguiente secuencial disponible en una transacción IMMEDIATE.
    pub fn reservar_siguiente_secuencial(
        &self,
        establecimiento: &str,
        punto_emision: &str,
    ) -> Result<u32, StorageError> {
        self.reservar_siguiente_secuencial_tipo(establecimiento, punto_emision, TipoComprobante::Factura)
    }

    /// Reserva e incrementa atómicamente el siguiente secuencial para el tipo de comprobante indicado.
    pub fn reservar_siguiente_secuencial_tipo(
        &self,
        establecimiento: &str,
        punto_emision: &str,
        tipo: TipoComprobante,
    ) -> Result<u32, StorageError> {
        let col = match tipo {
            TipoComprobante::Factura => "siguiente_secuencial",
            TipoComprobante::NotaCredito => "siguiente_secuencial_nc",
            TipoComprobante::Retencion => "siguiente_secuencial_ret",
        };
        let mut conn = self.conn()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let query_sql = format!(
            "SELECT {col} FROM puntos_emision
             WHERE establecimiento = ?1 AND punto_emision = ?2 AND activo = 1"
        );
        let actual: Option<i64> = tx
            .query_row(&query_sql, params![establecimiento, punto_emision], |r| r.get(0))
            .optional()?;

        let Some(seq) = actual else {
            return Err(StorageError::PuntoEmisionNoEncontrado(
                establecimiento.to_string(),
                punto_emision.to_string(),
            ));
        };

        let update_sql = format!(
            "UPDATE puntos_emision SET {col} = ?1
             WHERE establecimiento = ?2 AND punto_emision = ?3"
        );
        tx.execute(&update_sql, params![seq + 1, establecimiento, punto_emision])?;
        tx.commit()?;
        Ok(seq as u32)
    }

    // -------------------------------------------------------------------------
    // Clientes
    // -------------------------------------------------------------------------

    pub fn guardar_cliente(&self, cliente: &Cliente) -> Result<i64, StorageError> {
        let conn = self.conn()?;
        let ahora = ahora_iso();
        conn.execute(
            "INSERT INTO clientes (
                tipo_identificacion, identificacion, razon_social, direccion, telefono, correo, creado_en, actualizado_en
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
             ON CONFLICT(identificacion) DO UPDATE SET
                tipo_identificacion = excluded.tipo_identificacion,
                razon_social = excluded.razon_social,
                direccion = excluded.direccion,
                telefono = excluded.telefono,
                correo = excluded.correo,
                actualizado_en = excluded.actualizado_en",
            params![
                cliente.tipo_identificacion.codigo(),
                cliente.identificacion.trim(),
                cliente.razon_social.trim(),
                cliente.direccion,
                cliente.telefono,
                cliente.correo,
                ahora,
            ],
        )?;
        let id: i64 = conn.query_row(
            "SELECT id FROM clientes WHERE identificacion = ?1",
            params![cliente.identificacion.trim()],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn buscar_clientes(&self, consulta: &str) -> Result<Vec<Cliente>, StorageError> {
        let (rows, _) = self.buscar_clientes_paginado(consulta, 100, 0)?;
        Ok(rows)
    }

    pub fn buscar_clientes_paginado(
        &self,
        consulta: &str,
        limite: usize,
        offset: usize,
    ) -> Result<(Vec<Cliente>, usize), StorageError> {
        let conn = self.conn()?;
        let patron = format!("%{}%", consulta.trim());
        let total: i64 = conn.query_row(
            "SELECT COUNT(*) FROM clientes
             WHERE identificacion LIKE ?1 OR razon_social LIKE ?1",
            params![&patron],
            |r| r.get(0),
        )?;

        let mut stmt = conn.prepare(
            "SELECT id, tipo_identificacion, identificacion, razon_social, direccion, telefono, correo
             FROM clientes
             WHERE identificacion LIKE ?1 OR razon_social LIKE ?1
             ORDER BY razon_social ASC
             LIMIT ?2 OFFSET ?3",
        )?;
        let raw_rows = stmt.query_map(params![&patron, limite as i64, offset as i64], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        })?;

        let mut out = Vec::new();
        for item in raw_rows {
            let (id, tipo_cod, identificacion, razon_social, direccion, telefono, correo) = item?;
            out.push(Cliente {
                id: Some(id),
                tipo_identificacion: tipo_id_from_codigo(&tipo_cod)?,
                identificacion,
                razon_social,
                direccion,
                telefono,
                correo,
            });
        }
        Ok((out, total.max(0) as usize))
    }

    pub fn eliminar_cliente(&self, id: i64) -> Result<(), StorageError> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM clientes WHERE id = ?1", params![id])?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Productos
    // -------------------------------------------------------------------------

    pub fn guardar_producto(&self, prod: &Producto) -> Result<i64, StorageError> {
        let conn = self.conn()?;
        let ahora = ahora_iso();
        conn.execute(
            "INSERT INTO productos (
                codigo_principal, codigo_auxiliar, descripcion, precio_unitario, tarifa_iva, activo, creado_en, actualizado_en
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
             ON CONFLICT(codigo_principal) DO UPDATE SET
                codigo_auxiliar = excluded.codigo_auxiliar,
                descripcion = excluded.descripcion,
                precio_unitario = excluded.precio_unitario,
                tarifa_iva = excluded.tarifa_iva,
                activo = excluded.activo,
                actualizado_en = excluded.actualizado_en",
            params![
                prod.codigo_principal.trim(),
                prod.codigo_auxiliar,
                prod.descripcion.trim(),
                prod.precio_unitario.to_string(),
                tarifa_to_db(prod.tarifa_iva),
                if prod.activo { 1 } else { 0 },
                ahora,
            ],
        )?;
        let id: i64 = conn.query_row(
            "SELECT id FROM productos WHERE codigo_principal = ?1",
            params![prod.codigo_principal.trim()],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn buscar_productos(&self, consulta: &str) -> Result<Vec<Producto>, StorageError> {
        let (rows, _) = self.buscar_productos_paginado(consulta, 100, 0)?;
        Ok(rows)
    }

    pub fn buscar_productos_paginado(
        &self,
        consulta: &str,
        limite: usize,
        offset: usize,
    ) -> Result<(Vec<Producto>, usize), StorageError> {
        let conn = self.conn()?;
        let patron = format!("%{}%", consulta.trim());
        let total: i64 = conn.query_row(
            "SELECT COUNT(*) FROM productos
             WHERE activo = 1 AND (codigo_principal LIKE ?1 OR descripcion LIKE ?1)",
            params![&patron],
            |r| r.get(0),
        )?;

        let mut stmt = conn.prepare(
            "SELECT id, codigo_principal, codigo_auxiliar, descripcion, precio_unitario, tarifa_iva, activo
             FROM productos
             WHERE activo = 1 AND (codigo_principal LIKE ?1 OR descripcion LIKE ?1)
             ORDER BY descripcion ASC
             LIMIT ?2 OFFSET ?3",
        )?;
        let raw_rows = stmt.query_map(params![&patron, limite as i64, offset as i64], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?;

        let mut out = Vec::new();
        for item in raw_rows {
            let (id, codigo_principal, codigo_auxiliar, descripcion, precio_str, tarifa_str, activo) =
                item?;
            out.push(Producto {
                id: Some(id),
                codigo_principal,
                codigo_auxiliar,
                descripcion,
                precio_unitario: parse_decimal(&precio_str)?,
                tarifa_iva: tarifa_from_db(&tarifa_str)?,
                activo: activo != 0,
            });
        }
        Ok((out, total.max(0) as usize))
    }

    pub fn eliminar_producto(&self, id: i64) -> Result<(), StorageError> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM productos WHERE id = ?1", params![id])?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Facturas (historial, estados y rutas de archivos)
    // -------------------------------------------------------------------------

    pub fn crear_factura(&self, reg: &FacturaRegistro) -> Result<i64, StorageError> {
        let conn = self.conn()?;
        let ahora = ahora_iso();
        let mensajes_json = serde_json::to_string(&reg.mensajes_sri)
            .map_err(|e| StorageError::DatosInvalidos(e.to_string()))?;

        conn.execute(
            "INSERT INTO facturas (
                tipo_comprobante, clave_acceso, ambiente, establecimiento, punto_emision, secuencial, fecha_emision,
                cliente_id, cliente_identificacion, cliente_razon_social,
                total_sin_impuestos, total_descuento, total_iva, importe_total,
                estado, numero_autorizacion, fecha_autorizacion, mensajes_sri,
                xml_sin_firmar_path, xml_firmado_path, xml_autorizado_path, ride_pdf_path,
                correo_enviado, snapshot_json, creado_en, actualizado_en
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10,
                ?11, ?12, ?13, ?14,
                ?15, ?16, ?17, ?18,
                ?19, ?20, ?21, ?22,
                ?23, ?24, ?25, ?25
             )",
            params![
                reg.tipo_comprobante.codigo(),
                reg.clave_acceso,
                ambiente_to_db(reg.ambiente),
                reg.establecimiento,
                reg.punto_emision,
                reg.secuencial,
                reg.fecha_emision.format("%Y-%m-%d").to_string(),
                reg.cliente_id,
                reg.cliente_identificacion,
                reg.cliente_razon_social,
                reg.total_sin_impuestos.to_string(),
                reg.total_descuento.to_string(),
                reg.total_iva.to_string(),
                reg.importe_total.to_string(),
                reg.estado.as_str(),
                reg.numero_autorizacion,
                reg.fecha_autorizacion,
                mensajes_json,
                reg.xml_sin_firmar_path,
                reg.xml_firmado_path,
                reg.xml_autorizado_path,
                reg.ride_pdf_path,
                if reg.correo_enviado { 1 } else { 0 },
                reg.snapshot_json,
                ahora,
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn actualizar_estado_factura(
        &self,
        clave_acceso: &str,
        estado: EstadoFactura,
        numero_autorizacion: Option<&str>,
        fecha_autorizacion: Option<&str>,
        mensajes: &[MensajeSriGuardado],
    ) -> Result<(), StorageError> {
        let conn = self.conn()?;
        let mensajes_json = serde_json::to_string(mensajes)
            .map_err(|e| StorageError::DatosInvalidos(e.to_string()))?;
        conn.execute(
            "UPDATE facturas SET
                estado = ?1,
                numero_autorizacion = COALESCE(?2, numero_autorizacion),
                fecha_autorizacion = COALESCE(?3, fecha_autorizacion),
                mensajes_sri = ?4,
                actualizado_en = ?5
             WHERE clave_acceso = ?6",
            params![
                estado.as_str(),
                numero_autorizacion,
                fecha_autorizacion,
                mensajes_json,
                ahora_iso(),
                clave_acceso,
            ],
        )?;
        Ok(())
    }

    pub fn actualizar_archivos_factura(
        &self,
        clave_acceso: &str,
        xml_firmado_path: Option<&str>,
        xml_autorizado_path: Option<&str>,
        ride_pdf_path: Option<&str>,
    ) -> Result<(), StorageError> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE facturas SET
                xml_firmado_path = COALESCE(?1, xml_firmado_path),
                xml_autorizado_path = COALESCE(?2, xml_autorizado_path),
                ride_pdf_path = COALESCE(?3, ride_pdf_path),
                actualizado_en = ?4
             WHERE clave_acceso = ?5",
            params![
                xml_firmado_path,
                xml_autorizado_path,
                ride_pdf_path,
                ahora_iso(),
                clave_acceso,
            ],
        )?;
        Ok(())
    }

    pub fn marcar_correo_enviado(&self, clave_acceso: &str, enviado: bool) -> Result<(), StorageError> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE facturas SET correo_enviado = ?1, actualizado_en = ?2 WHERE clave_acceso = ?3",
            params![if enviado { 1 } else { 0 }, ahora_iso(), clave_acceso],
        )?;
        Ok(())
    }

    fn map_factura_row(r: &rusqlite::Row<'_>) -> Result<FacturaRegistro, StorageError> {
        let id: i64 = r.get(0)?;
        let tipo_cod: String = r.get(1)?;
        let clave_acceso: String = r.get(2)?;
        let ambiente_s: String = r.get(3)?;
        let establecimiento: String = r.get(4)?;
        let punto_emision: String = r.get(5)?;
        let secuencial: String = r.get(6)?;
        let fecha_s: String = r.get(7)?;
        let cliente_id: Option<i64> = r.get(8)?;
        let cliente_identificacion: String = r.get(9)?;
        let cliente_razon_social: String = r.get(10)?;
        let total_sin_imp_s: String = r.get(11)?;
        let total_desc_s: String = r.get(12)?;
        let total_iva_s: String = r.get(13)?;
        let importe_total_s: String = r.get(14)?;
        let estado_s: String = r.get(15)?;
        let numero_autorizacion: Option<String> = r.get(16)?;
        let fecha_autorizacion: Option<String> = r.get(17)?;
        let mensajes_json: String = r.get(18)?;
        let xml_sin_firmar_path: Option<String> = r.get(19)?;
        let xml_firmado_path: Option<String> = r.get(20)?;
        let xml_autorizado_path: Option<String> = r.get(21)?;
        let ride_pdf_path: Option<String> = r.get(22)?;
        let correo_enviado: i64 = r.get(23)?;
        let snapshot_json: Option<String> = r.get(24)?;

        let tipo_comprobante = TipoComprobante::from_codigo(&tipo_cod).ok_or_else(|| {
            StorageError::DatosInvalidos(format!("tipo de comprobante desconocido: {tipo_cod}"))
        })?;
        let estado = EstadoFactura::from_db(&estado_s).ok_or_else(|| {
            StorageError::DatosInvalidos(format!("estado de factura desconocido: {estado_s}"))
        })?;
        let mensajes_sri: Vec<MensajeSriGuardado> = serde_json::from_str(&mensajes_json)
            .map_err(|e| StorageError::DatosInvalidos(format!("mensajes_sri inválido: {e}")))?;

        Ok(FacturaRegistro {
            id: Some(id),
            tipo_comprobante,
            clave_acceso,
            ambiente: ambiente_from_db(&ambiente_s)?,
            establecimiento,
            punto_emision,
            secuencial,
            fecha_emision: parse_fecha(&fecha_s)?,
            cliente_id,
            cliente_identificacion,
            cliente_razon_social,
            total_sin_impuestos: parse_decimal(&total_sin_imp_s)?,
            total_descuento: parse_decimal(&total_desc_s)?,
            total_iva: parse_decimal(&total_iva_s)?,
            importe_total: parse_decimal(&importe_total_s)?,
            estado,
            numero_autorizacion,
            fecha_autorizacion,
            mensajes_sri,
            xml_sin_firmar_path,
            xml_firmado_path,
            xml_autorizado_path,
            ride_pdf_path,
            correo_enviado: correo_enviado != 0,
            snapshot_json,
        })
    }

    pub fn obtener_factura_por_clave(
        &self,
        clave_acceso: &str,
    ) -> Result<Option<FacturaRegistro>, StorageError> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, tipo_comprobante, clave_acceso, ambiente, establecimiento, punto_emision, secuencial, fecha_emision,
                    cliente_id, cliente_identificacion, cliente_razon_social,
                    total_sin_impuestos, total_descuento, total_iva, importe_total,
                    estado, numero_autorizacion, fecha_autorizacion, mensajes_sri,
                    xml_sin_firmar_path, xml_firmado_path, xml_autorizado_path, ride_pdf_path,
                    correo_enviado, snapshot_json
             FROM facturas WHERE clave_acceso = ?1",
        )?;
        let mut rows = stmt.query(params![clave_acceso])?;
        if let Some(row) = rows.next()? {
            Ok(Some(Self::map_factura_row(row)?))
        } else {
            Ok(None)
        }
    }

    pub fn buscar_facturas(&self, filtro: &FiltroFacturas) -> Result<Vec<FacturaRegistro>, StorageError> {
        let (rows, _) = self.buscar_facturas_paginado(filtro)?;
        Ok(rows)
    }

    pub fn buscar_facturas_paginado(
        &self,
        filtro: &FiltroFacturas,
    ) -> Result<(Vec<FacturaRegistro>, usize), StorageError> {
        let conn = self.conn()?;
        let mut where_sql = String::from(" WHERE 1=1");
        let mut args: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(tipo) = filtro.tipo_comprobante {
            where_sql.push_str(" AND tipo_comprobante = ?");
            args.push(tipo.codigo().to_string().into());
        }
        if let Some(estado) = filtro.estado {
            where_sql.push_str(" AND estado = ?");
            args.push(estado.as_str().to_string().into());
        }
        if let Some(amb) = filtro.ambiente {
            where_sql.push_str(" AND ambiente = ?");
            args.push(ambiente_to_db(amb).to_string().into());
        }
        if let Some(desde) = filtro.fecha_desde {
            where_sql.push_str(" AND fecha_emision >= ?");
            args.push(desde.format("%Y-%m-%d").to_string().into());
        }
        if let Some(hasta) = filtro.fecha_hasta {
            where_sql.push_str(" AND fecha_emision <= ?");
            args.push(hasta.format("%Y-%m-%d").to_string().into());
        }
        if let Some(texto) = filtro.texto.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let pat = format!("%{texto}%");
            where_sql.push_str(
                " AND (clave_acceso LIKE ? OR secuencial LIKE ? OR cliente_identificacion LIKE ? OR cliente_razon_social LIKE ?)",
            );
            args.push(pat.clone().into());
            args.push(pat.clone().into());
            args.push(pat.clone().into());
            args.push(pat.into());
        }

        let count_sql = format!("SELECT COUNT(*) FROM facturas{where_sql}");
        let total: i64 = conn.query_row(&count_sql, params_from_iter(args.clone()), |r| r.get(0))?;

        let limite = filtro.limite.unwrap_or(200) as i64;
        let offset = filtro.offset.unwrap_or(0) as i64;
        let select_sql = format!(
            "SELECT id, tipo_comprobante, clave_acceso, ambiente, establecimiento, punto_emision, secuencial, fecha_emision,
                    cliente_id, cliente_identificacion, cliente_razon_social,
                    total_sin_impuestos, total_descuento, total_iva, importe_total,
                    estado, numero_autorizacion, fecha_autorizacion, mensajes_sri,
                    xml_sin_firmar_path, xml_firmado_path, xml_autorizado_path, ride_pdf_path,
                    correo_enviado, snapshot_json
             FROM facturas{where_sql}
             ORDER BY fecha_emision DESC, id DESC LIMIT ? OFFSET ?"
        );
        args.push(limite.into());
        args.push(offset.into());

        let mut stmt = conn.prepare(&select_sql)?;
        let mut rows = stmt.query(params_from_iter(args))?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push(Self::map_factura_row(row)?);
        }
        Ok((out, total.max(0) as usize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::secrets::{AlmacenSecretos, SECRETO_P12_PASSWORD};

    fn temp_dir(nombre: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "facturador_test_{nombre}_{}_{}",
            std::process::id(),
            Local::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sqlite_emisor_secuenciales_catalogos_y_facturas() {
        let dir = temp_dir("sqlite");
        let rutas = RutasApp::en_directorio(&dir).unwrap();
        let db = SqliteStorage::abrir(rutas).unwrap();

        // 1. Emisor, preferencias y SMTP
        db.guardar_preferencia("tema_oscuro", "1").unwrap();
        assert_eq!(db.obtener_preferencia("tema_oscuro").unwrap().as_deref(), Some("1"));

        let emisor = ConfigEmisor {
            ruc: "1790016919001".to_string(),
            razon_social: "EMPRESA PRUEBA S.A.".to_string(),
            nombre_comercial: Some("PRUEBA".to_string()),
            dir_matriz: "Quito".to_string(),
            dir_establecimiento: "Quito".to_string(),
            obligado_contabilidad: true,
            contribuyente_especial: None,
            contribuyente_rimpe: None,
            agente_retencion: None,
            logo_path: None,
            p12_path: Some("/tmp/firma.p12".to_string()),
            ambiente: Ambiente::Pruebas,
        };
        db.guardar_emisor(&emisor).unwrap();
        assert_eq!(db.obtener_emisor().unwrap().as_ref(), Some(&emisor));

        // 2. Secuenciales atómicos
        assert_eq!(db.reservar_siguiente_secuencial("001", "001").unwrap(), 1);
        assert_eq!(db.reservar_siguiente_secuencial("001", "001").unwrap(), 2);
        db.guardar_punto_emision("001", "001", 50).unwrap();
        assert_eq!(db.reservar_siguiente_secuencial("001", "001").unwrap(), 50);
        assert_eq!(db.reservar_siguiente_secuencial("001", "001").unwrap(), 51);

        // 3. Clientes y productos (upsert + búsqueda)
        let cli_id = db
            .guardar_cliente(&Cliente {
                id: None,
                tipo_identificacion: TipoIdentificacion::Cedula,
                identificacion: "1710034065".to_string(),
                razon_social: "JUAN PEREZ".to_string(),
                direccion: Some("Quito".to_string()),
                telefono: None,
                correo: Some("juan@ejemplo.ec".to_string()),
            })
            .unwrap();
        assert_eq!(db.buscar_clientes("PEREZ").unwrap().len(), 1);

        db.guardar_producto(&Producto {
            id: None,
            codigo_principal: "SERV-01".to_string(),
            codigo_auxiliar: None,
            descripcion: "Consultoría de software".to_string(),
            precio_unitario: Decimal::new(10000, 2),
            tarifa_iva: TarifaIva::Quince,
            activo: true,
        })
        .unwrap();
        assert_eq!(db.buscar_productos("software").unwrap().len(), 1);

        // 4. Factura y archivos organizados YYYY/MM
        let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let clave = "1212202601179001691900110010010000000501234567810";
        let xml_path = db
            .rutas
            .guardar_xml_firmado(Ambiente::Pruebas, fecha, clave, "<factura/>")
            .unwrap();
        assert!(xml_path.to_string_lossy().contains("pruebas/2026/12"));

        db.crear_factura(&FacturaRegistro {
            id: None,
            tipo_comprobante: TipoComprobante::Factura,
            clave_acceso: clave.to_string(),
            ambiente: Ambiente::Pruebas,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000050".to_string(),
            fecha_emision: fecha,
            cliente_id: Some(cli_id),
            cliente_identificacion: "1710034065".to_string(),
            cliente_razon_social: "JUAN PEREZ".to_string(),
            total_sin_impuestos: Decimal::from(100),
            total_descuento: Decimal::ZERO,
            total_iva: Decimal::from(15),
            importe_total: Decimal::from(115),
            estado: EstadoFactura::Firmado,
            numero_autorizacion: None,
            fecha_autorizacion: None,
            mensajes_sri: vec![],
            xml_sin_firmar_path: None,
            xml_firmado_path: Some(xml_path.to_string_lossy().to_string()),
            xml_autorizado_path: None,
            ride_pdf_path: None,
            correo_enviado: false,
            snapshot_json: None,
        })
        .unwrap();

        db.actualizar_estado_factura(
            clave,
            EstadoFactura::Autorizado,
            Some(clave),
            Some("2026-12-12T16:20:00-05:00"),
            &[MensajeSriGuardado {
                identificador: "0".to_string(),
                mensaje: "OK".to_string(),
                informacion_adicional: None,
                tipo: "INFO".to_string(),
            }],
        )
        .unwrap();

        let encontradas = db
            .buscar_facturas(&FiltroFacturas {
                estado: Some(EstadoFactura::Autorizado),
                texto: Some("PEREZ".to_string()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(encontradas.len(), 1);
        assert_eq!(encontradas[0].estado, EstadoFactura::Autorizado);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn almacen_secretos_en_memoria_funciona() {
        let sec = AlmacenSecretos::solo_en_memoria();
        assert_eq!(sec.obtener(SECRETO_P12_PASSWORD).unwrap(), None);
        sec.guardar(SECRETO_P12_PASSWORD, "mi-clave").unwrap();
        assert_eq!(
            sec.obtener(SECRETO_P12_PASSWORD).unwrap().as_deref(),
            Some("mi-clave")
        );
        sec.eliminar(SECRETO_P12_PASSWORD).unwrap();
        assert_eq!(sec.obtener(SECRETO_P12_PASSWORD).unwrap(), None);
    }

    #[test]
    fn cubre_filtros_eliminacion_archivos_smtp_y_errores_storage() {
        let dir = temp_dir("completo");
        let rutas = RutasApp::en_directorio(&dir).unwrap();
        assert!(rutas.db_path().ends_with("facturador.sqlite3"));
        assert!(RutasApp::sistema().is_ok());

        let db = SqliteStorage::abrir(rutas).unwrap();
        assert!(db.obtener_emisor().unwrap().is_none());
        assert!(db.obtener_smtp().unwrap().is_none());
        assert!(db.obtener_preferencia("inexistente").unwrap().is_none());
        assert!(!db.listar_puntos_emision().unwrap().is_empty());

        // Emisor en Producción + SMTP
        let emisor_prod = ConfigEmisor {
            ruc: "1790016919001".to_string(),
            razon_social: "PROD S.A.".to_string(),
            nombre_comercial: None,
            dir_matriz: "Quito".to_string(),
            dir_establecimiento: "Quito".to_string(),
            obligado_contabilidad: false,
            contribuyente_especial: Some("55".to_string()),
            contribuyente_rimpe: None,
            agente_retencion: None,
            logo_path: None,
            p12_path: None,
            ambiente: Ambiente::Produccion,
        };
        db.guardar_emisor(&emisor_prod).unwrap();
        assert_eq!(db.obtener_emisor().unwrap().as_ref(), Some(&emisor_prod));

        let smtp = ConfigSmtp {
            host: "smtp.ejemplo.ec".to_string(),
            port: 587,
            usuario: "u@ejemplo.ec".to_string(),
            remitente_nombre: "Prod".to_string(),
            remitente_correo: "u@ejemplo.ec".to_string(),
            usar_tls: true,
            habilitado: true,
        };
        db.guardar_smtp(&smtp).unwrap();
        assert_eq!(db.obtener_smtp().unwrap().as_ref(), Some(&smtp));

        // Punto de emisión inexistente -> error
        assert!(matches!(
            db.reservar_siguiente_secuencial("999", "999"),
            Err(StorageError::PuntoEmisionNoEncontrado(_, _))
        ));

        // Todos los tipos de ID y tarifas + eliminar cliente/producto
        for (i, tipo) in [
            TipoIdentificacion::Ruc,
            TipoIdentificacion::Cedula,
            TipoIdentificacion::Pasaporte,
            TipoIdentificacion::ConsumidorFinal,
            TipoIdentificacion::IdentificacionExterior,
        ]
        .into_iter()
        .enumerate()
        {
            let id = db
                .guardar_cliente(&Cliente {
                    id: None,
                    tipo_identificacion: tipo,
                    identificacion: format!("ID-{i:04}"),
                    razon_social: format!("Cliente {i}"),
                    direccion: None,
                    telefono: None,
                    correo: None,
                })
                .unwrap();
            if i == 0 {
                db.eliminar_cliente(id).unwrap();
            }
        }
        assert_eq!(db.buscar_clientes("").unwrap().len(), 4);

        for (i, tarifa) in [
            TarifaIva::Cero,
            TarifaIva::Cinco,
            TarifaIva::Ocho,
            TarifaIva::Quince,
            TarifaIva::NoObjeto,
            TarifaIva::Exento,
        ]
        .into_iter()
        .enumerate()
        {
            let id = db
                .guardar_producto(&Producto {
                    id: None,
                    codigo_principal: format!("COD-{i}"),
                    codigo_auxiliar: Some(format!("AUX-{i}")),
                    descripcion: format!("Prod {i}"),
                    precio_unitario: Decimal::from(10 + i as i64),
                    tarifa_iva: tarifa,
                    activo: true,
                })
                .unwrap();
            if i == 0 {
                db.eliminar_producto(id).unwrap();
            }
        }
        assert_eq!(db.buscar_productos("").unwrap().len(), 5);

        // Guardar archivos en Producción + factura + filtros completos
        let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let clave = "1212202601179001691900120010010000000011234567810";
        let xml_sf = db
            .rutas
            .guardar_xml_sin_firmar(Ambiente::Produccion, fecha, clave, "<f/>")
            .unwrap();
        let xml_aut = db
            .rutas
            .guardar_xml_autorizado(Ambiente::Produccion, fecha, clave, "<f/>")
            .unwrap();
        let ride_p = db
            .rutas
            .ruta_ride_pdf(Ambiente::Produccion, fecha, clave)
            .unwrap();
        assert!(xml_sf.to_string_lossy().contains("produccion/2026/12"));

        db.crear_factura(&FacturaRegistro {
            id: None,
            tipo_comprobante: TipoComprobante::Factura,
            clave_acceso: clave.to_string(),
            ambiente: Ambiente::Produccion,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000001".to_string(),
            fecha_emision: fecha,
            cliente_id: None,
            cliente_identificacion: "9999999999999".to_string(),
            cliente_razon_social: "CONSUMIDOR FINAL".to_string(),
            total_sin_impuestos: Decimal::TEN,
            total_descuento: Decimal::ZERO,
            total_iva: Decimal::ZERO,
            importe_total: Decimal::TEN,
            estado: EstadoFactura::Borrador,
            numero_autorizacion: None,
            fecha_autorizacion: None,
            mensajes_sri: vec![],
            xml_sin_firmar_path: Some(xml_sf.to_string_lossy().to_string()),
            xml_firmado_path: None,
            xml_autorizado_path: None,
            ride_pdf_path: None,
            correo_enviado: false,
            snapshot_json: Some("{\"tipo\":\"demo\"}".to_string()),
        })
        .unwrap();

        db.actualizar_archivos_factura(
            clave,
            None,
            Some(&xml_aut.to_string_lossy()),
            Some(&ride_p.to_string_lossy()),
        )
        .unwrap();
        db.marcar_correo_enviado(clave, true).unwrap();

        let rec = db.obtener_factura_por_clave(clave).unwrap().unwrap();
        assert!(rec.correo_enviado);
        assert!(db.obtener_factura_por_clave("no-existe").unwrap().is_none());

        let filtradas = db
            .buscar_facturas(&FiltroFacturas {
                texto: Some("CONSUMIDOR".to_string()),
                tipo_comprobante: Some(TipoComprobante::Factura),
                estado: Some(EstadoFactura::Borrador),
                ambiente: Some(Ambiente::Produccion),
                fecha_desde: Some(fecha),
                fecha_hasta: Some(fecha),
                limite: Some(10),
                offset: Some(0),
            })
            .unwrap();
        assert_eq!(filtradas.len(), 1);

        // Estados de factura en models.rs
        for (est, s) in [
            (EstadoFactura::Borrador, "BORRADOR"),
            (EstadoFactura::Firmado, "FIRMADO"),
            (EstadoFactura::Recibida, "RECIBIDA"),
            (EstadoFactura::Devuelta, "DEVUELTA"),
            (EstadoFactura::Autorizado, "AUTORIZADO"),
            (EstadoFactura::NoAutorizado, "NO_AUTORIZADO"),
        ] {
            assert_eq!(est.as_str(), s);
            assert_eq!(EstadoFactura::from_db(s), Some(est));
        }
        assert_eq!(EstadoFactura::from_db("DESCONOCIDO"), None);

        // Helpers de parseo/conversión de errores
        assert!(ambiente_from_db("invalido").is_err());
        assert!(tipo_id_from_codigo("99").is_err());
        assert!(tarifa_from_db("X").is_err());
        assert!(parse_decimal("abc").is_err());
        assert!(parse_fecha("2026-99-99").is_err());

        // AlmacenSecretos::nuevo() con lectura/escritura/eliminación segura
        let sec_sys = AlmacenSecretos::nuevo();
        let _ = sec_sys.guardar("facturador_test_key", "val");
        let _ = sec_sys.obtener("facturador_test_key");
        let _ = sec_sys.eliminar("facturador_test_key");

        // Reabrir misma DB para cubrir ruta cuando user_version ya es 3
        drop(db);
        let db2 = SqliteStorage::abrir(RutasApp::en_directorio(&dir).unwrap()).unwrap();
        assert!(db2.obtener_emisor().unwrap().is_some());

        // Paginación y secuenciales por tipo de comprobante
        db2.guardar_punto_emision_completo("002", "001", 5, 10, 20)
            .unwrap();
        assert_eq!(
            db2.reservar_siguiente_secuencial_tipo("002", "001", TipoComprobante::Factura)
                .unwrap(),
            5
        );
        assert_eq!(
            db2.reservar_siguiente_secuencial_tipo("002", "001", TipoComprobante::NotaCredito)
                .unwrap(),
            10
        );
        assert_eq!(
            db2.reservar_siguiente_secuencial_tipo("002", "001", TipoComprobante::Retencion)
                .unwrap(),
            20
        );

        let (p1_cli, tot_cli) = db2.buscar_clientes_paginado("", 2, 0).unwrap();
        assert_eq!(tot_cli, 4);
        assert_eq!(p1_cli.len(), 2);
        let (p2_cli, _) = db2.buscar_clientes_paginado("", 2, 2).unwrap();
        assert_eq!(p2_cli.len(), 2);

        let (p1_prod, tot_prod) = db2.buscar_productos_paginado("", 3, 0).unwrap();
        assert_eq!(tot_prod, 5);
        assert_eq!(p1_prod.len(), 3);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
