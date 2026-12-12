//! Migraciones versionadas del esquema SQLite.

use rusqlite::Connection;

const MIGRACION_V1: &str = r#"
CREATE TABLE IF NOT EXISTS emisor (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    ruc TEXT NOT NULL,
    razon_social TEXT NOT NULL,
    nombre_comercial TEXT,
    dir_matriz TEXT NOT NULL,
    dir_establecimiento TEXT NOT NULL,
    obligado_contabilidad INTEGER NOT NULL DEFAULT 0,
    contribuyente_especial TEXT,
    contribuyente_rimpe TEXT,
    agente_retencion TEXT,
    logo_path TEXT,
    p12_path TEXT,
    ambiente TEXT NOT NULL DEFAULT 'pruebas',
    actualizado_en TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS smtp_config (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    host TEXT NOT NULL,
    port INTEGER NOT NULL DEFAULT 587,
    usuario TEXT NOT NULL,
    remitente_nombre TEXT NOT NULL,
    remitente_correo TEXT NOT NULL,
    usar_tls INTEGER NOT NULL DEFAULT 1,
    habilitado INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS puntos_emision (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    establecimiento TEXT NOT NULL,
    punto_emision TEXT NOT NULL,
    siguiente_secuencial INTEGER NOT NULL DEFAULT 1,
    activo INTEGER NOT NULL DEFAULT 1,
    UNIQUE(establecimiento, punto_emision)
);

INSERT OR IGNORE INTO puntos_emision (establecimiento, punto_emision, siguiente_secuencial, activo)
VALUES ('001', '001', 1, 1);

CREATE TABLE IF NOT EXISTS clientes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    tipo_identificacion TEXT NOT NULL,
    identificacion TEXT NOT NULL UNIQUE,
    razon_social TEXT NOT NULL,
    direccion TEXT,
    telefono TEXT,
    correo TEXT,
    creado_en TEXT NOT NULL,
    actualizado_en TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_clientes_razon_social ON clientes(razon_social);

CREATE TABLE IF NOT EXISTS productos (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    codigo_principal TEXT NOT NULL UNIQUE,
    codigo_auxiliar TEXT,
    descripcion TEXT NOT NULL,
    precio_unitario TEXT NOT NULL,
    tarifa_iva TEXT NOT NULL,
    activo INTEGER NOT NULL DEFAULT 1,
    creado_en TEXT NOT NULL,
    actualizado_en TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_productos_descripcion ON productos(descripcion);

CREATE TABLE IF NOT EXISTS facturas (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    clave_acceso TEXT NOT NULL UNIQUE,
    ambiente TEXT NOT NULL,
    establecimiento TEXT NOT NULL,
    punto_emision TEXT NOT NULL,
    secuencial TEXT NOT NULL,
    fecha_emision TEXT NOT NULL,
    cliente_id INTEGER REFERENCES clientes(id) ON DELETE SET NULL,
    cliente_identificacion TEXT NOT NULL,
    cliente_razon_social TEXT NOT NULL,
    total_sin_impuestos TEXT NOT NULL,
    total_descuento TEXT NOT NULL,
    total_iva TEXT NOT NULL,
    importe_total TEXT NOT NULL,
    estado TEXT NOT NULL,
    numero_autorizacion TEXT,
    fecha_autorizacion TEXT,
    mensajes_sri TEXT NOT NULL DEFAULT '[]',
    xml_sin_firmar_path TEXT,
    xml_firmado_path TEXT,
    xml_autorizado_path TEXT,
    ride_pdf_path TEXT,
    correo_enviado INTEGER NOT NULL DEFAULT 0,
    creado_en TEXT NOT NULL,
    actualizado_en TEXT NOT NULL,
    UNIQUE(ambiente, establecimiento, punto_emision, secuencial)
);

CREATE INDEX IF NOT EXISTS idx_facturas_fecha ON facturas(fecha_emision);
CREATE INDEX IF NOT EXISTS idx_facturas_estado ON facturas(estado);
CREATE INDEX IF NOT EXISTS idx_facturas_cliente_ident ON facturas(cliente_identificacion);
"#;

const MIGRACION_V2: &str = r#"
CREATE TABLE IF NOT EXISTS preferencias (
    clave TEXT PRIMARY KEY,
    valor TEXT NOT NULL
);
"#;

const MIGRACION_V3: &str = r#"
ALTER TABLE puntos_emision ADD COLUMN siguiente_secuencial_nc INTEGER NOT NULL DEFAULT 1;
ALTER TABLE puntos_emision ADD COLUMN siguiente_secuencial_ret INTEGER NOT NULL DEFAULT 1;

CREATE TABLE facturas_v3 (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    tipo_comprobante TEXT NOT NULL DEFAULT '01',
    clave_acceso TEXT NOT NULL UNIQUE,
    ambiente TEXT NOT NULL,
    establecimiento TEXT NOT NULL,
    punto_emision TEXT NOT NULL,
    secuencial TEXT NOT NULL,
    fecha_emision TEXT NOT NULL,
    cliente_id INTEGER REFERENCES clientes(id) ON DELETE SET NULL,
    cliente_identificacion TEXT NOT NULL,
    cliente_razon_social TEXT NOT NULL,
    total_sin_impuestos TEXT NOT NULL,
    total_descuento TEXT NOT NULL,
    total_iva TEXT NOT NULL,
    importe_total TEXT NOT NULL,
    estado TEXT NOT NULL,
    numero_autorizacion TEXT,
    fecha_autorizacion TEXT,
    mensajes_sri TEXT NOT NULL DEFAULT '[]',
    xml_sin_firmar_path TEXT,
    xml_firmado_path TEXT,
    xml_autorizado_path TEXT,
    ride_pdf_path TEXT,
    correo_enviado INTEGER NOT NULL DEFAULT 0,
    snapshot_json TEXT,
    creado_en TEXT NOT NULL,
    actualizado_en TEXT NOT NULL,
    UNIQUE(ambiente, tipo_comprobante, establecimiento, punto_emision, secuencial)
);

INSERT INTO facturas_v3 (
    id, tipo_comprobante, clave_acceso, ambiente, establecimiento, punto_emision, secuencial,
    fecha_emision, cliente_id, cliente_identificacion, cliente_razon_social,
    total_sin_impuestos, total_descuento, total_iva, importe_total,
    estado, numero_autorizacion, fecha_autorizacion, mensajes_sri,
    xml_sin_firmar_path, xml_firmado_path, xml_autorizado_path, ride_pdf_path,
    correo_enviado, snapshot_json, creado_en, actualizado_en
)
SELECT
    id, '01', clave_acceso, ambiente, establecimiento, punto_emision, secuencial,
    fecha_emision, cliente_id, cliente_identificacion, cliente_razon_social,
    total_sin_impuestos, total_descuento, total_iva, importe_total,
    estado, numero_autorizacion, fecha_autorizacion, mensajes_sri,
    xml_sin_firmar_path, xml_firmado_path, xml_autorizado_path, ride_pdf_path,
    correo_enviado, NULL, creado_en, actualizado_en
FROM facturas;

DROP TABLE facturas;
ALTER TABLE facturas_v3 RENAME TO facturas;

CREATE INDEX IF NOT EXISTS idx_facturas_fecha ON facturas(fecha_emision);
CREATE INDEX IF NOT EXISTS idx_facturas_estado ON facturas(estado);
CREATE INDEX IF NOT EXISTS idx_facturas_cliente_ident ON facturas(cliente_identificacion);
CREATE INDEX IF NOT EXISTS idx_facturas_tipo ON facturas(tipo_comprobante);
"#;

/// Ejecuta todas las migraciones pendientes usando `PRAGMA user_version`.
pub fn aplicar_migraciones(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
    let version_actual: u32 = conn.query_row("PRAGMA user_version;", [], |row| row.get(0))?;

    if version_actual < 1 {
        conn.execute_batch(MIGRACION_V1)?;
        conn.execute_batch("PRAGMA user_version = 1;")?;
    }
    if version_actual < 2 {
        conn.execute_batch(MIGRACION_V2)?;
        conn.execute_batch("PRAGMA user_version = 2;")?;
    }
    if version_actual < 3 {
        conn.execute_batch(MIGRACION_V3)?;
        conn.execute_batch("PRAGMA user_version = 3;")?;
    }

    Ok(())
}
