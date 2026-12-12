//! Paleta visual, estilos compartidos y opciones tipadas para pick_list / combo_box.

use std::fmt;

use iced::widget::container;
use iced::{Border, Color, Shadow, Theme};

use crate::domain::{Ambiente, TarifaIva, TipoIdentificacion};
use crate::sri::firma::AlgoritmoFirma;
use crate::storage::models::{Cliente, EstadoFactura, Producto};

pub fn color_primario() -> Color {
    Color::from_rgb8(24, 78, 148)
}

pub fn color_exito() -> Color {
    Color::from_rgb8(21, 128, 61)
}

pub fn color_alerta() -> Color {
    Color::from_rgb8(180, 83, 9)
}

pub fn color_error() -> Color {
    Color::from_rgb8(185, 28, 28)
}

pub fn card_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Color::from_rgb8(255, 255, 255).into()),
        border: Border {
            color: Color::from_rgb8(218, 224, 232),
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: Shadow::default(),
        ..Default::default()
    }
}

pub fn soft_panel_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Color::from_rgb8(244, 247, 251).into()),
        border: Border {
            color: Color::from_rgb8(218, 224, 232),
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn header_bar_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Color::from_rgb8(248, 250, 252).into()),
        border: Border {
            color: Color::from_rgb8(220, 225, 233),
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

pub fn banner_ambiente_style(ambiente: Ambiente) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| match ambiente {
        Ambiente::Pruebas => container::Style {
            background: Some(Color::from_rgb8(254, 243, 199).into()),
            text_color: Some(Color::from_rgb8(146, 64, 14)),
            border: Border {
                color: Color::from_rgb8(245, 158, 11),
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        },
        Ambiente::Produccion => container::Style {
            background: Some(Color::from_rgb8(220, 252, 231).into()),
            text_color: Some(Color::from_rgb8(22, 101, 52)),
            border: Border {
                color: Color::from_rgb8(34, 197, 94),
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        },
    }
}

pub fn badge_estado_style(estado: EstadoFactura) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| {
        let (bg, fg, border) = match estado {
            EstadoFactura::Autorizado => (
                Color::from_rgb8(220, 252, 231),
                Color::from_rgb8(22, 101, 52),
                Color::from_rgb8(134, 239, 172),
            ),
            EstadoFactura::Recibida | EstadoFactura::Firmado => (
                Color::from_rgb8(219, 234, 254),
                Color::from_rgb8(30, 64, 175),
                Color::from_rgb8(147, 197, 253),
            ),
            EstadoFactura::Devuelta | EstadoFactura::NoAutorizado => (
                Color::from_rgb8(254, 226, 226),
                Color::from_rgb8(153, 27, 27),
                Color::from_rgb8(252, 165, 165),
            ),
            EstadoFactura::Borrador => (
                Color::from_rgb8(241, 245, 249),
                Color::from_rgb8(71, 85, 105),
                Color::from_rgb8(203, 213, 225),
            ),
        };
        container::Style {
            background: Some(bg.into()),
            text_color: Some(fg),
            border: Border {
                color: border,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpcionTipoId(pub TipoIdentificacion);

impl OpcionTipoId {
    pub const TODAS: [Self; 5] = [
        Self(TipoIdentificacion::Cedula),
        Self(TipoIdentificacion::Ruc),
        Self(TipoIdentificacion::ConsumidorFinal),
        Self(TipoIdentificacion::Pasaporte),
        Self(TipoIdentificacion::IdentificacionExterior),
    ];
}

impl fmt::Display for OpcionTipoId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            TipoIdentificacion::Ruc => write!(f, "04 - RUC"),
            TipoIdentificacion::Cedula => write!(f, "05 - Cédula"),
            TipoIdentificacion::Pasaporte => write!(f, "06 - Pasaporte"),
            TipoIdentificacion::ConsumidorFinal => write!(f, "07 - Consumidor Final"),
            TipoIdentificacion::IdentificacionExterior => write!(f, "08 - Id. Exterior"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpcionTarifaIva(pub TarifaIva);

impl OpcionTarifaIva {
    pub const TODAS: [Self; 6] = [
        Self(TarifaIva::Quince),
        Self(TarifaIva::Cero),
        Self(TarifaIva::Cinco),
        Self(TarifaIva::Ocho),
        Self(TarifaIva::NoObjeto),
        Self(TarifaIva::Exento),
    ];
}

impl fmt::Display for OpcionTarifaIva {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            TarifaIva::Quince => write!(f, "IVA 15%"),
            TarifaIva::Cero => write!(f, "IVA 0%"),
            TarifaIva::Cinco => write!(f, "IVA 5%"),
            TarifaIva::Ocho => write!(f, "IVA 8%"),
            TarifaIva::NoObjeto => write!(f, "No objeto"),
            TarifaIva::Exento => write!(f, "Exento"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpcionAmbiente(pub Ambiente);

impl OpcionAmbiente {
    pub const TODOS: [Self; 2] = [Self(Ambiente::Pruebas), Self(Ambiente::Produccion)];
}

impl fmt::Display for OpcionAmbiente {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Ambiente::Pruebas => write!(f, "1 - PRUEBAS (celcer.sri.gob.ec)"),
            Ambiente::Produccion => write!(f, "2 - PRODUCCIÓN (cel.sri.gob.ec)"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpcionAlgoritmo(pub AlgoritmoFirma);

impl OpcionAlgoritmo {
    pub const TODOS: [Self; 2] = [
        Self(AlgoritmoFirma::Sha1),
        Self(AlgoritmoFirma::Sha256),
    ];
}

impl fmt::Display for OpcionAlgoritmo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            AlgoritmoFirma::Sha1 => write!(f, "RSA-SHA1 (Clásico SRI)"),
            AlgoritmoFirma::Sha256 => write!(f, "RSA-SHA256 (Moderno)"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpcionFormaPago {
    pub codigo: &'static str,
    pub etiqueta: &'static str,
}

impl OpcionFormaPago {
    pub const TODAS: [Self; 6] = [
        Self {
            codigo: "01",
            etiqueta: "01 - Sin utilización del sistema financiero",
        },
        Self {
            codigo: "20",
            etiqueta: "20 - Otros con utilización del sistema financiero",
        },
        Self {
            codigo: "19",
            etiqueta: "19 - Tarjeta de crédito",
        },
        Self {
            codigo: "16",
            etiqueta: "16 - Tarjeta de débito",
        },
        Self {
            codigo: "17",
            etiqueta: "17 - Dinero electrónico",
        },
        Self {
            codigo: "15",
            etiqueta: "15 - Compensación de deudas",
        },
    ];

    pub fn desde_codigo(cod: &str) -> Self {
        Self::TODAS
            .into_iter()
            .find(|o| o.codigo == cod)
            .unwrap_or(Self::TODAS[0].clone())
    }
}

impl fmt::Display for OpcionFormaPago {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.etiqueta)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpcionClienteCombo(pub Cliente);

impl fmt::Display for OpcionClienteCombo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} — {}", self.0.identificacion, self.0.razon_social)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpcionProductoCombo(pub Producto);

impl fmt::Display for OpcionProductoCombo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} — {} (${})",
            self.0.codigo_principal, self.0.descripcion, self.0.precio_unitario
        )
    }
}
