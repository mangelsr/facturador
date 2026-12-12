//! Modelos persistidos en SQLite para configuración, catálogos y comprobantes.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::domain::{Ambiente, TarifaIva, TipoComprobante, TipoIdentificacion};

/// Estado del ciclo de vida de una factura en la base de datos local.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EstadoFactura {
    Borrador,
    Firmado,
    Recibida,
    Devuelta,
    Autorizado,
    NoAutorizado,
}

impl EstadoFactura {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Borrador => "BORRADOR",
            Self::Firmado => "FIRMADO",
            Self::Recibida => "RECIBIDA",
            Self::Devuelta => "DEVUELTA",
            Self::Autorizado => "AUTORIZADO",
            Self::NoAutorizado => "NO_AUTORIZADO",
        }
    }

    pub fn from_db(s: &str) -> Option<Self> {
        match s {
            "BORRADOR" => Some(Self::Borrador),
            "FIRMADO" => Some(Self::Firmado),
            "RECIBIDA" => Some(Self::Recibida),
            "DEVUELTA" => Some(Self::Devuelta),
            "AUTORIZADO" => Some(Self::Autorizado),
            "NO_AUTORIZADO" => Some(Self::NoAutorizado),
            _ => None,
        }
    }
}

/// Configuración tributaria del emisor (fila única).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigEmisor {
    pub ruc: String,
    pub razon_social: String,
    pub nombre_comercial: Option<String>,
    pub dir_matriz: String,
    pub dir_establecimiento: String,
    pub obligado_contabilidad: bool,
    pub contribuyente_especial: Option<String>,
    pub contribuyente_rimpe: Option<String>,
    pub agente_retencion: Option<String>,
    pub logo_path: Option<String>,
    pub p12_path: Option<String>,
    pub ambiente: Ambiente,
}

/// Configuración de servidor SMTP para envío automático de comprobantes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigSmtp {
    pub host: String,
    pub port: u16,
    pub usuario: String,
    pub remitente_nombre: String,
    pub remitente_correo: String,
    pub usar_tls: bool,
    pub habilitado: bool,
}

/// Punto de emisión y control de secuenciales por tipo de comprobante.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PuntoEmision {
    pub id: i64,
    pub establecimiento: String,
    pub punto_emision: String,
    pub siguiente_secuencial: u32,
    pub siguiente_secuencial_nc: u32,
    pub siguiente_secuencial_ret: u32,
    pub activo: bool,
}

/// Cliente guardado en catálogo local.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cliente {
    pub id: Option<i64>,
    pub tipo_identificacion: TipoIdentificacion,
    pub identificacion: String,
    pub razon_social: String,
    pub direccion: Option<String>,
    pub telefono: Option<String>,
    pub correo: Option<String>,
}

/// Producto o servicio guardado en catálogo local.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Producto {
    pub id: Option<i64>,
    pub codigo_principal: String,
    pub codigo_auxiliar: Option<String>,
    pub descripcion: String,
    pub precio_unitario: Decimal,
    pub tarifa_iva: TarifaIva,
    pub activo: bool,
}

/// Mensaje del SRI serializable para auditoría en historial.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MensajeSriGuardado {
    pub identificador: String,
    pub mensaje: String,
    pub informacion_adicional: Option<String>,
    pub tipo: String,
}

/// Registro histórico de comprobante emitido o en proceso.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FacturaRegistro {
    pub id: Option<i64>,
    pub tipo_comprobante: TipoComprobante,
    pub clave_acceso: String,
    pub ambiente: Ambiente,
    pub establecimiento: String,
    pub punto_emision: String,
    pub secuencial: String,
    pub fecha_emision: NaiveDate,
    pub cliente_id: Option<i64>,
    pub cliente_identificacion: String,
    pub cliente_razon_social: String,
    pub total_sin_impuestos: Decimal,
    pub total_descuento: Decimal,
    pub total_iva: Decimal,
    pub importe_total: Decimal,
    pub estado: EstadoFactura,
    pub numero_autorizacion: Option<String>,
    pub fecha_autorizacion: Option<String>,
    pub mensajes_sri: Vec<MensajeSriGuardado>,
    pub xml_sin_firmar_path: Option<String>,
    pub xml_firmado_path: Option<String>,
    pub xml_autorizado_path: Option<String>,
    pub ride_pdf_path: Option<String>,
    pub correo_enviado: bool,
    pub snapshot_json: Option<String>,
}

/// Criterios de búsqueda para listar comprobantes en el historial.
#[derive(Debug, Clone, Default)]
pub struct FiltroFacturas {
    pub texto: Option<String>,
    pub tipo_comprobante: Option<TipoComprobante>,
    pub estado: Option<EstadoFactura>,
    pub ambiente: Option<Ambiente>,
    pub fecha_desde: Option<NaiveDate>,
    pub fecha_hasta: Option<NaiveDate>,
    pub limite: Option<usize>,
    pub offset: Option<usize>,
}
