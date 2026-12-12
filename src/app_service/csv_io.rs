//! Importación y exportación RFC-4180 de catálogos de clientes y productos.

use rust_decimal::Decimal;

use crate::domain::identificacion::validar_identificacion;
use crate::domain::{TarifaIva, TipoIdentificacion};
use crate::storage::SqliteStorage;
use crate::storage::models::{Cliente, Producto};

use super::{AppError, ResumenImportacionCsv};

fn recolectar_todos<T, F>(mut cargar_pagina: F) -> Result<Vec<T>, AppError>
where
    F: FnMut(usize, usize) -> Result<(Vec<T>, usize), crate::storage::StorageError>,
{
    const LOTE: usize = 500;
    let mut todos = Vec::new();
    let mut offset = 0usize;
    loop {
        let (mut pagina, total) = cargar_pagina(LOTE, offset)?;
        if pagina.is_empty() {
            break;
        }
        todos.append(&mut pagina);
        if todos.len() >= total {
            break;
        }
        offset = todos.len();
    }
    Ok(todos)
}

/// Exporta todo el catálogo de clientes almacenado en SQLite a CSV RFC-4180.
pub fn exportar_todos_clientes_csv_desde_db(db: &SqliteStorage) -> Result<String, AppError> {
    let clientes = recolectar_todos(|limite, offset| db.buscar_clientes_paginado("", limite, offset))?;
    exportar_clientes_csv(&clientes)
}

/// Exporta todo el catálogo de productos activos almacenado en SQLite a CSV RFC-4180.
pub fn exportar_todos_productos_csv_desde_db(db: &SqliteStorage) -> Result<String, AppError> {
    let productos =
        recolectar_todos(|limite, offset| db.buscar_productos_paginado("", limite, offset))?;
    exportar_productos_csv(&productos)
}


/// Exporta el catálogo de clientes a CSV RFC-4180.
pub fn exportar_clientes_csv(clientes: &[Cliente]) -> Result<String, AppError> {
    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record([
        "tipo_id",
        "identificacion",
        "razon_social",
        "direccion",
        "telefono",
        "correo",
    ])
    .map_err(|e| AppError::Otro(format!("error generando CSV: {e}")))?;

    for c in clientes {
        wtr.write_record([
            c.tipo_identificacion.codigo(),
            c.identificacion.as_str(),
            c.razon_social.as_str(),
            c.direccion.as_deref().unwrap_or(""),
            c.telefono.as_deref().unwrap_or(""),
            c.correo.as_deref().unwrap_or(""),
        ])
        .map_err(|e| AppError::Otro(format!("error escribiendo fila CSV: {e}")))?;
    }

    let bytes = wtr
        .into_inner()
        .map_err(|e| AppError::Otro(format!("error finalizando CSV: {e}")))?;
    String::from_utf8(bytes).map_err(|e| AppError::Otro(e.to_string()))
}

/// Importa clientes desde contenido CSV RFC-4180, validando identificación y razón social.
pub fn importar_clientes_csv(
    db: &SqliteStorage,
    contenido: &str,
) -> Result<ResumenImportacionCsv, AppError> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(contenido.as_bytes());

    let mut importados = 0usize;
    let mut omitidos = 0usize;

    for record in rdr.records() {
        let Ok(rec) = record else {
            omitidos += 1;
            continue;
        };
        if rec.len() < 3 {
            omitidos += 1;
            continue;
        }
        let tipo = match rec.get(0).unwrap_or("") {
            "04" => TipoIdentificacion::Ruc,
            "05" => TipoIdentificacion::Cedula,
            "06" => TipoIdentificacion::Pasaporte,
            "07" => TipoIdentificacion::ConsumidorFinal,
            "08" => TipoIdentificacion::IdentificacionExterior,
            _ => TipoIdentificacion::Cedula,
        };
        let identificacion = rec.get(1).unwrap_or("").trim().to_string();
        let razon_social = rec.get(2).unwrap_or("").trim().to_string();

        if validar_identificacion(tipo, &identificacion).is_err() || razon_social.is_empty() {
            omitidos += 1;
            continue;
        }

        let cli = Cliente {
            id: None,
            tipo_identificacion: tipo,
            identificacion,
            razon_social,
            direccion: rec
                .get(3)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            telefono: rec
                .get(4)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            correo: rec
                .get(5)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
        };

        if db.guardar_cliente(&cli).is_ok() {
            importados += 1;
        } else {
            omitidos += 1;
        }
    }

    Ok(ResumenImportacionCsv {
        importados,
        omitidos,
    })
}

/// Exporta el catálogo de productos a CSV RFC-4180.
pub fn exportar_productos_csv(productos: &[Producto]) -> Result<String, AppError> {
    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record(["codigo_principal", "descripcion", "precio_unitario", "tarifa_iva"])
        .map_err(|e| AppError::Otro(format!("error generando CSV: {e}")))?;

    for p in productos {
        wtr.write_record([
            p.codigo_principal.as_str(),
            p.descripcion.as_str(),
            &p.precio_unitario.to_string(),
            &p.tarifa_iva.porcentaje().to_string(),
        ])
        .map_err(|e| AppError::Otro(format!("error escribiendo fila CSV: {e}")))?;
    }

    let bytes = wtr
        .into_inner()
        .map_err(|e| AppError::Otro(format!("error finalizando CSV: {e}")))?;
    String::from_utf8(bytes).map_err(|e| AppError::Otro(e.to_string()))
}

/// Importa productos desde contenido CSV RFC-4180, validando código, descripción y precio no negativo.
pub fn importar_productos_csv(
    db: &SqliteStorage,
    contenido: &str,
) -> Result<ResumenImportacionCsv, AppError> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(contenido.as_bytes());

    let mut importados = 0usize;
    let mut omitidos = 0usize;

    for record in rdr.records() {
        let Ok(rec) = record else {
            omitidos += 1;
            continue;
        };
        if rec.len() < 4 {
            omitidos += 1;
            continue;
        }
        let codigo_principal = rec.get(0).unwrap_or("").trim().to_string();
        let descripcion = rec.get(1).unwrap_or("").trim().to_string();
        let Ok(precio) = rec.get(2).unwrap_or("").trim().parse::<Decimal>() else {
            omitidos += 1;
            continue;
        };
        if codigo_principal.is_empty() || descripcion.is_empty() || precio < Decimal::ZERO {
            omitidos += 1;
            continue;
        }

        let tarifa = match rec.get(3).unwrap_or("").trim().to_ascii_lowercase().as_str() {
            "0" | "cero" => TarifaIva::Cero,
            "5" | "cinco" => TarifaIva::Cinco,
            "8" | "ocho" => TarifaIva::Ocho,
            "no_objeto" | "noobjeto" => TarifaIva::NoObjeto,
            "exento" => TarifaIva::Exento,
            _ => TarifaIva::Quince,
        };

        let prod = Producto {
            id: None,
            codigo_principal,
            codigo_auxiliar: None,
            descripcion,
            precio_unitario: precio,
            tarifa_iva: tarifa,
            activo: true,
        };

        if db.guardar_producto(&prod).is_ok() {
            importados += 1;
        } else {
            omitidos += 1;
        }
    }

    Ok(ResumenImportacionCsv {
        importados,
        omitidos,
    })
}
