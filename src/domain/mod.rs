//! Modelos de dominio para facturación electrónica del SRI.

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
    /// Código de impuesto (2 = IVA).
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

    /// Tasa porcentual numérica (p. ej. 15.0 para IVA 15%).
    pub fn porcentaje(self) -> f64 {
        match self {
            Self::Cero | Self::NoObjeto | Self::Exento => 0.0,
            Self::Cinco => 5.0,
            Self::Ocho => 8.0,
            Self::Quince => 15.0,
        }
    }
}

/// Datos mínimos de una línea de detalle de factura.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetalleFactura {
    pub codigo_principal: String,
    pub descripcion: String,
    pub cantidad: f64,
    pub precio_unitario: f64,
    pub descuento: f64,
    pub tarifa_iva: TarifaIva,
}

/// Datos de entrada para construir el XML de una Factura (v2.1.0).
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
    pub obligado_contabilidad: bool,
    pub fecha_emision: String,
    pub tipo_identificacion_comprador: TipoIdentificacion,
    pub razon_social_comprador: String,
    pub identificacion_comprador: String,
    pub direccion_comprador: Option<String>,
    pub correo_comprador: Option<String>,
    pub forma_pago_codigo: String,
    pub detalles: Vec<DetalleFactura>,
}
