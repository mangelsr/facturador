//! Modelos de dominio y cálculos tributarios para facturación electrónica del SRI.

pub mod identificacion;

use std::collections::BTreeMap;

use chrono::NaiveDate;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

/// Ambiente de emisión ante el SRI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ambiente {
    Pruebas,
    Produccion,
}

impl Ambiente {
    /// Código numérico esperado en `<infoTributaria><ambiente>`.
    pub fn codigo(self) -> &'static str {
        match self {
            Self::Pruebas => "1",
            Self::Produccion => "2",
        }
    }

    /// Nombre legible para UI y RIDE.
    pub fn etiqueta(self) -> &'static str {
        match self {
            Self::Pruebas => "PRUEBAS",
            Self::Produccion => "PRODUCCIÓN",
        }
    }
}

/// Tipo de identificación del comprador según catálogo del SRI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TipoIdentificacion {
    Ruc,
    Cedula,
    Pasaporte,
    ConsumidorFinal,
    IdentificacionExterior,
}

impl TipoIdentificacion {
    pub fn codigo(self) -> &'static str {
        match self {
            Self::Ruc => "04",
            Self::Cedula => "05",
            Self::Pasaporte => "06",
            Self::ConsumidorFinal => "07",
            Self::IdentificacionExterior => "08",
        }
    }
}

/// Tarifas vigentes de IVA en el esquema XML 2.1.0 del SRI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TarifaIva {
    Cero,
    Cinco,
    Ocho,
    Quince,
    NoObjeto,
    Exento,
}

impl TarifaIva {
    /// Código de impuesto (`2` = IVA).
    pub const CODIGO_IMPUESTO: &'static str = "2";

    /// Código de porcentaje según tabla del SRI.
    pub fn codigo_porcentaje(self) -> &'static str {
        match self {
            Self::Cero => "0",
            Self::Quince => "4",
            Self::Cinco => "5",
            Self::NoObjeto => "6",
            Self::Exento => "7",
            Self::Ocho => "8",
        }
    }

    /// Tasa porcentual decimal (p. ej. `15` para IVA 15%).
    pub fn porcentaje(self) -> Decimal {
        match self {
            Self::Cero | Self::NoObjeto | Self::Exento => Decimal::ZERO,
            Self::Cinco => Decimal::from(5),
            Self::Ocho => Decimal::from(8),
            Self::Quince => Decimal::from(15),
        }
    }
}

/// Campo adicional libre en `<infoAdicional>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampoAdicional {
    pub nombre: String,
    pub valor: String,
}

/// Forma de pago según catálogo del SRI (p. ej. `"01"` = Sin utilización del sistema financiero).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormaPago {
    pub codigo: String,
    pub total: Option<Decimal>,
    pub plazo: u32,
    pub unidad_tiempo: String,
}

impl Default for FormaPago {
    fn default() -> Self {
        Self {
            codigo: "01".to_string(),
            total: None,
            plazo: 0,
            unidad_tiempo: "dias".to_string(),
        }
    }
}

/// Línea de detalle de una factura.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetalleFactura {
    pub codigo_principal: String,
    pub codigo_auxiliar: Option<String>,
    pub descripcion: String,
    pub cantidad: Decimal,
    pub precio_unitario: Decimal,
    pub descuento: Decimal,
    pub tarifa_iva: TarifaIva,
}

/// Datos de entrada para construir una Factura electrónica (v2.1.0).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FacturaBorrador {
    pub ambiente: Ambiente,
    pub razon_social_emisor: String,
    pub nombre_comercial_emisor: Option<String>,
    pub ruc_emisor: String,
    pub clave_acceso: String,
    pub establecimiento: String,
    pub punto_emision: String,
    pub secuencial: String,
    pub dir_matriz: String,
    pub dir_establecimiento: String,
    pub contribuyente_especial: Option<String>,
    pub obligado_contabilidad: bool,
    pub contribuyente_rimpe: Option<String>,
    pub agente_retencion: Option<String>,
    pub fecha_emision: NaiveDate,
    pub tipo_identificacion_comprador: TipoIdentificacion,
    pub razon_social_comprador: String,
    pub identificacion_comprador: String,
    pub direccion_comprador: Option<String>,
    pub correo_comprador: Option<String>,
    pub propina: Decimal,
    pub formas_pago: Vec<FormaPago>,
    pub detalles: Vec<DetalleFactura>,
    pub info_adicional: Vec<CampoAdicional>,
}

/// Resultado calculado por línea de detalle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetalleCalculado {
    pub precio_total_sin_impuesto: Decimal,
    pub base_imponible: Decimal,
    pub valor_iva: Decimal,
}

/// Acumulado de impuesto por tarifa para `<totalConImpuestos>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotalImpuesto {
    pub tarifa_iva: TarifaIva,
    pub codigo_porcentaje: &'static str,
    pub base_imponible: Decimal,
    pub valor: Decimal,
}

/// Resumen financiero exacto de una factura.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotalesFactura {
    pub total_sin_impuestos: Decimal,
    pub total_descuento: Decimal,
    pub total_iva: Decimal,
    pub propina: Decimal,
    pub importe_total: Decimal,
    pub detalles: Vec<DetalleCalculado>,
    pub impuestos: Vec<TotalImpuesto>,
}

/// Redondeo comercial estándar a 2 decimales (`MidpointAwayFromZero`).
pub fn redondear_2(v: Decimal) -> Decimal {
    v.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

/// Calcula la base imponible (subtotal sin impuestos) de una línea, acotada a >= 0.
pub fn calcular_base_linea(cantidad: Decimal, precio_unitario: Decimal, descuento: Decimal) -> Decimal {
    redondear_2((cantidad * precio_unitario) - descuento).max(Decimal::ZERO)
}

fn acumular_totales<'a>(
    items: impl Iterator<Item = (Decimal, Decimal, TarifaIva)>,
    capacidad: usize,
    propina: Decimal,
) -> TotalesFactura {
    let mut total_sin_impuestos = Decimal::ZERO;
    let mut total_descuento = Decimal::ZERO;
    let mut por_tarifa: BTreeMap<&'static str, TotalImpuesto> = BTreeMap::new();
    let mut detalles_calc = Vec::with_capacity(capacidad);
    let cien = Decimal::from(100);

    for (base, descuento_aplicado, tarifa_iva) in items {
        let valor_iva = redondear_2(base * tarifa_iva.porcentaje() / cien);

        total_sin_impuestos = redondear_2(total_sin_impuestos + base);
        total_descuento = redondear_2(total_descuento + redondear_2(descuento_aplicado));

        let cod_pct = tarifa_iva.codigo_porcentaje();
        let entry = por_tarifa.entry(cod_pct).or_insert(TotalImpuesto {
            tarifa_iva,
            codigo_porcentaje: cod_pct,
            base_imponible: Decimal::ZERO,
            valor: Decimal::ZERO,
        });
        entry.base_imponible = redondear_2(entry.base_imponible + base);
        entry.valor = redondear_2(entry.valor + valor_iva);

        detalles_calc.push(DetalleCalculado {
            precio_total_sin_impuesto: base,
            base_imponible: base,
            valor_iva,
        });
    }

    let impuestos: Vec<TotalImpuesto> = por_tarifa.into_values().collect();
    let total_iva = redondear_2(impuestos.iter().map(|i| i.valor).sum());
    let propina = redondear_2(propina);
    let importe_total = redondear_2(total_sin_impuestos + total_iva + propina);

    TotalesFactura {
        total_sin_impuestos,
        total_descuento,
        total_iva,
        propina,
        importe_total,
        detalles: detalles_calc,
        impuestos,
    }
}

/// Calcula una vista previa de totales usando exactamente las mismas reglas de agrupación por tarifa,
/// tolerando líneas vacías o cantidades en cero durante la edición interactiva.
pub fn calcular_totales_preview(
    lineas: &[(Decimal, Decimal, Decimal, TarifaIva)],
    propina: Decimal,
) -> TotalesFactura {
    let iter = lineas.iter().map(|&(cant, precio, desc, tarifa)| {
        let base = calcular_base_linea(cant.max(Decimal::ZERO), precio.max(Decimal::ZERO), desc.max(Decimal::ZERO));
        (base, desc.max(Decimal::ZERO), tarifa)
    });
    acumular_totales(iter, lineas.len(), propina)
}

/// Formatea un decimal a mínimo 2 decimales y hasta 6 decimales (sin ceros sobrantes tras el 2.º decimal).
pub fn formatear_cantidad_o_precio(v: Decimal) -> String {
    let rounded = v.round_dp_with_strategy(6, RoundingStrategy::MidpointAwayFromZero);
    let s = rounded.normalize().to_string();
    match s.find('.') {
        None => format!("{s}.00"),
        Some(idx) => {
            let decs = s.len() - idx - 1;
            if decs == 1 {
                format!("{s}0")
            } else {
                s
            }
        }
    }
}

/// Calcula subtotales, descuentos, IVA por tarifa e importe total de la factura.
pub fn calcular_totales(factura: &FacturaBorrador) -> Result<TotalesFactura, String> {
    if factura.detalles.is_empty() {
        return Err("la factura debe contener al menos un detalle".to_string());
    }

    let mut items = Vec::with_capacity(factura.detalles.len());
    for (idx, det) in factura.detalles.iter().enumerate() {
        if det.cantidad <= Decimal::ZERO {
            return Err(format!("detalle #{}: la cantidad debe ser mayor a 0", idx + 1));
        }
        if det.precio_unitario < Decimal::ZERO || det.descuento < Decimal::ZERO {
            return Err(format!(
                "detalle #{}: precio unitario y descuento no pueden ser negativos",
                idx + 1
            ));
        }

        let bruto = det.cantidad * det.precio_unitario;
        let base = redondear_2(bruto - det.descuento);
        if base < Decimal::ZERO {
            return Err(format!(
                "detalle #{}: el descuento supera el subtotal de la línea",
                idx + 1
            ));
        }

        items.push((base, det.descuento, det.tarifa_iva));
    }

    Ok(acumular_totales(
        items.into_iter(),
        factura.detalles.len(),
        factura.propina,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn borrador_base(detalles: Vec<DetalleFactura>) -> FacturaBorrador {
        FacturaBorrador {
            ambiente: Ambiente::Produccion,
            razon_social_emisor: "EMISOR".to_string(),
            nombre_comercial_emisor: None,
            ruc_emisor: "1790016919001".to_string(),
            clave_acceso: "0".repeat(49),
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000001".to_string(),
            dir_matriz: "Quito".to_string(),
            dir_establecimiento: "Quito".to_string(),
            contribuyente_especial: None,
            obligado_contabilidad: false,
            contribuyente_rimpe: None,
            agente_retencion: None,
            fecha_emision: NaiveDate::from_ymd_opt(2026, 12, 12).unwrap(),
            tipo_identificacion_comprador: TipoIdentificacion::ConsumidorFinal,
            razon_social_comprador: "CONSUMIDOR FINAL".to_string(),
            identificacion_comprador: "9999999999999".to_string(),
            direccion_comprador: None,
            correo_comprador: None,
            propina: Decimal::new(125, 2),
            formas_pago: vec![FormaPago::default()],
            detalles,
            info_adicional: vec![],
        }
    }

    #[test]
    fn cubre_enums_formateo_y_errores_de_totales() {
        assert_eq!(Ambiente::Pruebas.codigo(), "1");
        assert_eq!(Ambiente::Produccion.codigo(), "2");
        assert_eq!(Ambiente::Pruebas.etiqueta(), "PRUEBAS");
        assert_eq!(Ambiente::Produccion.etiqueta(), "PRODUCCIÓN");

        assert_eq!(TipoIdentificacion::Ruc.codigo(), "04");
        assert_eq!(TipoIdentificacion::Cedula.codigo(), "05");
        assert_eq!(TipoIdentificacion::Pasaporte.codigo(), "06");
        assert_eq!(TipoIdentificacion::ConsumidorFinal.codigo(), "07");
        assert_eq!(TipoIdentificacion::IdentificacionExterior.codigo(), "08");

        assert_eq!(TarifaIva::Cero.codigo_porcentaje(), "0");
        assert_eq!(TarifaIva::Quince.codigo_porcentaje(), "4");
        assert_eq!(TarifaIva::Cinco.codigo_porcentaje(), "5");
        assert_eq!(TarifaIva::NoObjeto.codigo_porcentaje(), "6");
        assert_eq!(TarifaIva::Exento.codigo_porcentaje(), "7");
        assert_eq!(TarifaIva::Ocho.codigo_porcentaje(), "8");

        assert_eq!(TarifaIva::Cero.porcentaje(), Decimal::ZERO);
        assert_eq!(TarifaIva::NoObjeto.porcentaje(), Decimal::ZERO);
        assert_eq!(TarifaIva::Exento.porcentaje(), Decimal::ZERO);
        assert_eq!(TarifaIva::Cinco.porcentaje(), Decimal::from(5));
        assert_eq!(TarifaIva::Ocho.porcentaje(), Decimal::from(8));
        assert_eq!(TarifaIva::Quince.porcentaje(), Decimal::from(15));

        assert_eq!(formatear_cantidad_o_precio(Decimal::from(5)), "5.00");
        assert_eq!(
            formatear_cantidad_o_precio(Decimal::from_str("5.1").unwrap()),
            "5.10"
        );
        assert_eq!(
            formatear_cantidad_o_precio(Decimal::from_str("5.1234567").unwrap()),
            "5.123457"
        );

        // Detalles vacíos
        assert!(calcular_totales(&borrador_base(vec![])).is_err());

        // Cantidad <= 0
        let det_cant_cero = DetalleFactura {
            codigo_principal: "A".to_string(),
            codigo_auxiliar: None,
            descripcion: "Item".to_string(),
            cantidad: Decimal::ZERO,
            precio_unitario: Decimal::TEN,
            descuento: Decimal::ZERO,
            tarifa_iva: TarifaIva::Cinco,
        };
        assert!(calcular_totales(&borrador_base(vec![det_cant_cero])).is_err());

        // Precio o descuento negativo
        let det_neg = DetalleFactura {
            codigo_principal: "A".to_string(),
            codigo_auxiliar: None,
            descripcion: "Item".to_string(),
            cantidad: Decimal::ONE,
            precio_unitario: Decimal::new(-1, 0),
            descuento: Decimal::ZERO,
            tarifa_iva: TarifaIva::Ocho,
        };
        assert!(calcular_totales(&borrador_base(vec![det_neg])).is_err());

        // Descuento > subtotal
        let det_desc_excesivo = DetalleFactura {
            codigo_principal: "A".to_string(),
            codigo_auxiliar: None,
            descripcion: "Item".to_string(),
            cantidad: Decimal::ONE,
            precio_unitario: Decimal::TEN,
            descuento: Decimal::from(15),
            tarifa_iva: TarifaIva::NoObjeto,
        };
        assert!(calcular_totales(&borrador_base(vec![det_desc_excesivo])).is_err());

        // Todas las tarifas acumuladas en un borrador válido
        let tot = calcular_totales(&borrador_base(vec![
            DetalleFactura {
                codigo_principal: "1".to_string(),
                codigo_auxiliar: None,
                descripcion: "5%".to_string(),
                cantidad: Decimal::ONE,
                precio_unitario: Decimal::from(100),
                descuento: Decimal::ZERO,
                tarifa_iva: TarifaIva::Cinco,
            },
            DetalleFactura {
                codigo_principal: "2".to_string(),
                codigo_auxiliar: None,
                descripcion: "8%".to_string(),
                cantidad: Decimal::ONE,
                precio_unitario: Decimal::from(100),
                descuento: Decimal::ZERO,
                tarifa_iva: TarifaIva::Ocho,
            },
            DetalleFactura {
                codigo_principal: "3".to_string(),
                codigo_auxiliar: None,
                descripcion: "NoObj".to_string(),
                cantidad: Decimal::ONE,
                precio_unitario: Decimal::from(50),
                descuento: Decimal::ZERO,
                tarifa_iva: TarifaIva::NoObjeto,
            },
            DetalleFactura {
                codigo_principal: "4".to_string(),
                codigo_auxiliar: None,
                descripcion: "Exento".to_string(),
                cantidad: Decimal::ONE,
                precio_unitario: Decimal::from(50),
                descuento: Decimal::ZERO,
                tarifa_iva: TarifaIva::Exento,
            },
        ]))
        .unwrap();
        assert_eq!(tot.total_sin_impuestos, Decimal::from(300));
        assert_eq!(tot.total_iva, Decimal::from(13));
        assert_eq!(tot.importe_total, Decimal::new(31425, 2));

        // Preview en vivo coincide exactamente con calcular_totales
        let preview = calcular_totales_preview(
            &[
                (Decimal::ONE, Decimal::from(100), Decimal::ZERO, TarifaIva::Cinco),
                (Decimal::ONE, Decimal::from(100), Decimal::ZERO, TarifaIva::Ocho),
                (Decimal::ONE, Decimal::from(50), Decimal::ZERO, TarifaIva::NoObjeto),
                (Decimal::ONE, Decimal::from(50), Decimal::ZERO, TarifaIva::Exento),
            ],
            Decimal::new(125, 2),
        );
        assert_eq!(preview, tot);
    }
}
