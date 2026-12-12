//! Sistema de diseño adaptable (Modo Claro y Modo Oscuro) para Iced 0.14.

use std::fmt;

use iced::theme::Palette;
use iced::widget::{button, container, pick_list, text, text_input};
use iced::{Border, Color, Shadow, Theme, Vector};

use crate::domain::{Ambiente, TarifaIva, TipoIdentificacion};
use crate::sri::firma::AlgoritmoFirma;
use crate::storage::models::{Cliente, EstadoFactura, Producto};

/// Tema global de la aplicación en modo claro u oscuro.
pub fn app_theme(oscuro: bool) -> Theme {
    if oscuro {
        Theme::custom(
            "Facturador SRI Oscuro".to_string(),
            Palette {
                background: Color::from_rgb8(11, 17, 32),
                text: Color::from_rgb8(226, 232, 240),
                primary: Color::from_rgb8(59, 130, 246),
                success: Color::from_rgb8(34, 197, 94),
                warning: Color::from_rgb8(245, 158, 11),
                danger: Color::from_rgb8(239, 68, 68),
            },
        )
    } else {
        Theme::custom(
            "Facturador SRI Claro".to_string(),
            Palette {
                background: Color::from_rgb8(243, 245, 249),
                text: Color::from_rgb8(15, 23, 42),
                primary: Color::from_rgb8(29, 78, 216),
                success: Color::from_rgb8(21, 128, 61),
                warning: Color::from_rgb8(217, 119, 6),
                danger: Color::from_rgb8(220, 38, 38),
            },
        )
    }
}

pub fn is_dark(theme: &Theme) -> bool {
    theme.palette().background.r < 0.3
}

pub fn color_blanco() -> Color {
    Color::WHITE
}

pub fn text_muted_style(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(if is_dark(theme) {
            Color::from_rgb8(148, 163, 184)
        } else {
            Color::from_rgb8(100, 116, 139)
        }),
    }
}

pub fn text_primary_style(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(if is_dark(theme) {
            Color::from_rgb8(96, 165, 250)
        } else {
            Color::from_rgb8(29, 78, 216)
        }),
    }
}

pub fn text_success_style(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(if is_dark(theme) {
            Color::from_rgb8(74, 222, 128)
        } else {
            Color::from_rgb8(21, 128, 61)
        }),
    }
}

pub fn text_warning_style(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(if is_dark(theme) {
            Color::from_rgb8(251, 191, 36)
        } else {
            Color::from_rgb8(180, 83, 9)
        }),
    }
}

pub fn text_danger_style(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(if is_dark(theme) {
            Color::from_rgb8(248, 113, 113)
        } else {
            Color::from_rgb8(185, 28, 28)
        }),
    }
}

pub fn sidebar_style(theme: &Theme) -> container::Style {
    let dark = is_dark(theme);
    container::Style {
        background: Some(if dark {
            Color::from_rgb8(7, 11, 22).into()
        } else {
            Color::from_rgb8(15, 23, 42).into()
        }),
        text_color: Some(Color::from_rgb8(241, 245, 249)),
        border: Border {
            color: if dark {
                Color::from_rgb8(30, 41, 59)
            } else {
                Color::TRANSPARENT
            },
            width: if dark { 1.0 } else { 0.0 },
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

pub fn sidebar_emisor_box_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Color::from_rgb8(23, 33, 52).into()),
        text_color: Some(Color::from_rgb8(226, 232, 240)),
        border: Border {
            color: Color::from_rgb8(51, 65, 85),
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn topbar_style(theme: &Theme) -> container::Style {
    if is_dark(theme) {
        container::Style {
            background: Some(Color::from_rgb8(15, 23, 42).into()),
            text_color: Some(Color::from_rgb8(241, 245, 249)),
            border: Border {
                color: Color::from_rgb8(30, 41, 59),
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        }
    } else {
        container::Style {
            background: Some(Color::WHITE.into()),
            border: Border {
                color: Color::from_rgb8(226, 232, 240),
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn footer_style(theme: &Theme) -> container::Style {
    if is_dark(theme) {
        container::Style {
            background: Some(Color::from_rgb8(15, 23, 42).into()),
            text_color: Some(Color::from_rgb8(148, 163, 184)),
            border: Border {
                color: Color::from_rgb8(30, 41, 59),
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        }
    } else {
        container::Style {
            background: Some(Color::from_rgb8(248, 250, 252).into()),
            text_color: Some(Color::from_rgb8(71, 85, 105)),
            border: Border {
                color: Color::from_rgb8(226, 232, 240),
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn card_style(theme: &Theme) -> container::Style {
    if is_dark(theme) {
        container::Style {
            background: Some(Color::from_rgb8(17, 24, 39).into()),
            text_color: Some(Color::from_rgb8(226, 232, 240)),
            border: Border {
                color: Color::from_rgb8(30, 41, 59),
                width: 1.0,
                radius: 10.0.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba8(0, 0, 0, 0.35),
                offset: Vector::new(0.0, 2.0),
                blur_radius: 12.0,
            },
            ..Default::default()
        }
    } else {
        container::Style {
            background: Some(Color::WHITE.into()),
            border: Border {
                color: Color::from_rgb8(226, 232, 240),
                width: 1.0,
                radius: 10.0.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba8(15, 23, 42, 0.05),
                offset: Vector::new(0.0, 2.0),
                blur_radius: 10.0,
            },
            ..Default::default()
        }
    }
}

pub fn totals_hero_style(theme: &Theme) -> container::Style {
    if is_dark(theme) {
        container::Style {
            background: Some(Color::from_rgb8(23, 37, 84).into()),
            text_color: Some(Color::from_rgb8(226, 232, 240)),
            border: Border {
                color: Color::from_rgb8(30, 64, 175),
                width: 1.0,
                radius: 10.0.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba8(0, 0, 0, 0.35),
                offset: Vector::new(0.0, 2.0),
                blur_radius: 10.0,
            },
            ..Default::default()
        }
    } else {
        container::Style {
            background: Some(Color::from_rgb8(239, 246, 255).into()),
            border: Border {
                color: Color::from_rgb8(191, 219, 254),
                width: 1.0,
                radius: 10.0.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba8(29, 78, 216, 0.06),
                offset: Vector::new(0.0, 2.0),
                blur_radius: 10.0,
            },
            ..Default::default()
        }
    }
}

pub fn table_header_style(theme: &Theme) -> container::Style {
    if is_dark(theme) {
        container::Style {
            background: Some(Color::from_rgb8(30, 41, 59).into()),
            border: Border {
                color: Color::from_rgb8(51, 65, 85),
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    } else {
        container::Style {
            background: Some(Color::from_rgb8(241, 245, 249).into()),
            border: Border {
                color: Color::from_rgb8(226, 232, 240),
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn step_badge_style(theme: &Theme) -> container::Style {
    if is_dark(theme) {
        container::Style {
            background: Some(Color::from_rgb8(30, 58, 138).into()),
            text_color: Some(Color::from_rgb8(147, 197, 253)),
            border: Border {
                color: Color::from_rgb8(59, 130, 246),
                width: 1.0,
                radius: 12.0.into(),
            },
            ..Default::default()
        }
    } else {
        container::Style {
            background: Some(Color::from_rgb8(219, 234, 254).into()),
            text_color: Some(Color::from_rgb8(29, 78, 216)),
            border: Border {
                color: Color::from_rgb8(191, 219, 254),
                width: 1.0,
                radius: 12.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn alert_error_style(theme: &Theme) -> container::Style {
    if is_dark(theme) {
        container::Style {
            background: Some(Color::from_rgb8(69, 10, 10).into()),
            text_color: Some(Color::from_rgb8(254, 202, 202)),
            border: Border {
                color: Color::from_rgb8(185, 28, 28),
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        }
    } else {
        container::Style {
            background: Some(Color::from_rgb8(254, 242, 242).into()),
            text_color: Some(Color::from_rgb8(153, 27, 27)),
            border: Border {
                color: Color::from_rgb8(252, 165, 165),
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn alert_success_style(theme: &Theme) -> container::Style {
    if is_dark(theme) {
        container::Style {
            background: Some(Color::from_rgb8(5, 46, 22).into()),
            text_color: Some(Color::from_rgb8(187, 247, 208)),
            border: Border {
                color: Color::from_rgb8(21, 128, 61),
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        }
    } else {
        container::Style {
            background: Some(Color::from_rgb8(240, 253, 244).into()),
            text_color: Some(Color::from_rgb8(22, 101, 52)),
            border: Border {
                color: Color::from_rgb8(134, 239, 172),
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn banner_ambiente_style(ambiente: Ambiente) -> impl Fn(&Theme) -> container::Style {
    move |theme: &Theme| {
        let dark = is_dark(theme);
        match (ambiente, dark) {
            (Ambiente::Pruebas, false) => container::Style {
                background: Some(Color::from_rgb8(254, 243, 199).into()),
                text_color: Some(Color::from_rgb8(146, 64, 14)),
                border: Border {
                    color: Color::from_rgb8(245, 158, 11),
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            },
            (Ambiente::Pruebas, true) => container::Style {
                background: Some(Color::from_rgb8(69, 26, 3).into()),
                text_color: Some(Color::from_rgb8(253, 230, 138)),
                border: Border {
                    color: Color::from_rgb8(217, 119, 6),
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            },
            (Ambiente::Produccion, false) => container::Style {
                background: Some(Color::from_rgb8(220, 252, 231).into()),
                text_color: Some(Color::from_rgb8(22, 101, 52)),
                border: Border {
                    color: Color::from_rgb8(34, 197, 94),
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            },
            (Ambiente::Produccion, true) => container::Style {
                background: Some(Color::from_rgb8(5, 46, 22).into()),
                text_color: Some(Color::from_rgb8(134, 239, 172)),
                border: Border {
                    color: Color::from_rgb8(22, 163, 74),
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            },
        }
    }
}

pub fn badge_estado_style(estado: EstadoFactura) -> impl Fn(&Theme) -> container::Style {
    move |theme: &Theme| {
        let dark = is_dark(theme);
        let (bg, fg, border) = match (estado, dark) {
            (EstadoFactura::Autorizado, false) => (
                Color::from_rgb8(220, 252, 231),
                Color::from_rgb8(22, 101, 52),
                Color::from_rgb8(134, 239, 172),
            ),
            (EstadoFactura::Autorizado, true) => (
                Color::from_rgb8(5, 46, 22),
                Color::from_rgb8(134, 239, 172),
                Color::from_rgb8(21, 128, 61),
            ),
            (EstadoFactura::Recibida | EstadoFactura::Firmado, false) => (
                Color::from_rgb8(219, 234, 254),
                Color::from_rgb8(30, 64, 175),
                Color::from_rgb8(147, 197, 253),
            ),
            (EstadoFactura::Recibida | EstadoFactura::Firmado, true) => (
                Color::from_rgb8(23, 37, 84),
                Color::from_rgb8(147, 197, 253),
                Color::from_rgb8(37, 99, 235),
            ),
            (EstadoFactura::Devuelta | EstadoFactura::NoAutorizado, false) => (
                Color::from_rgb8(254, 226, 226),
                Color::from_rgb8(153, 27, 27),
                Color::from_rgb8(252, 165, 165),
            ),
            (EstadoFactura::Devuelta | EstadoFactura::NoAutorizado, true) => (
                Color::from_rgb8(69, 10, 10),
                Color::from_rgb8(252, 165, 165),
                Color::from_rgb8(185, 28, 28),
            ),
            (EstadoFactura::Borrador, false) => (
                Color::from_rgb8(241, 245, 249),
                Color::from_rgb8(71, 85, 105),
                Color::from_rgb8(203, 213, 225),
            ),
            (EstadoFactura::Borrador, true) => (
                Color::from_rgb8(30, 41, 59),
                Color::from_rgb8(203, 213, 225),
                Color::from_rgb8(71, 85, 105),
            ),
        };
        container::Style {
            background: Some(bg.into()),
            text_color: Some(fg),
            border: Border {
                color: border,
                width: 1.0,
                radius: 12.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn sidebar_nav_button_style(activo: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let (bg, text_color, border_color) = if activo {
            (
                Color::from_rgb8(37, 99, 235),
                Color::WHITE,
                Color::from_rgb8(59, 130, 246),
            )
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => (
                    Color::from_rgb8(30, 41, 59),
                    Color::WHITE,
                    Color::from_rgb8(51, 65, 85),
                ),
                _ => (
                    Color::TRANSPARENT,
                    Color::from_rgb8(203, 213, 225),
                    Color::TRANSPARENT,
                ),
            }
        };
        button::Style {
            background: Some(bg.into()),
            text_color,
            border: Border {
                color: border_color,
                width: if activo { 1.0 } else { 0.0 },
                radius: 8.0.into(),
            },
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

pub fn sidebar_theme_btn_style(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => Color::from_rgb8(51, 65, 85),
        _ => Color::from_rgb8(30, 41, 59),
    };
    button::Style {
        background: Some(bg.into()),
        text_color: Color::from_rgb8(226, 232, 240),
        border: Border {
            color: Color::from_rgb8(71, 85, 105),
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn primary_btn_style(theme: &Theme, status: button::Status) -> button::Style {
    let dark = is_dark(theme);
    let bg = match status {
        button::Status::Active => {
            if dark {
                Color::from_rgb8(37, 99, 235)
            } else {
                Color::from_rgb8(29, 78, 216)
            }
        }
        button::Status::Hovered => Color::from_rgb8(59, 130, 246),
        button::Status::Pressed => Color::from_rgb8(29, 78, 216),
        button::Status::Disabled => Color::from_rgb8(100, 116, 139),
    };
    button::Style {
        background: Some(bg.into()),
        text_color: Color::WHITE,
        border: Border {
            color: bg,
            width: 1.0,
            radius: 7.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba8(29, 78, 216, 0.2),
            offset: Vector::new(0.0, 2.0),
            blur_radius: 4.0,
        },
        snap: true,
    }
}

pub fn secondary_btn_style(theme: &Theme, status: button::Status) -> button::Style {
    let dark = is_dark(theme);
    let (bg, border, text_color) = if dark {
        match status {
            button::Status::Active => (
                Color::from_rgb8(30, 41, 59),
                Color::from_rgb8(51, 65, 85),
                Color::from_rgb8(226, 232, 240),
            ),
            button::Status::Hovered => (
                Color::from_rgb8(51, 65, 85),
                Color::from_rgb8(71, 85, 105),
                Color::WHITE,
            ),
            button::Status::Pressed => (
                Color::from_rgb8(15, 23, 42),
                Color::from_rgb8(71, 85, 105),
                Color::WHITE,
            ),
            button::Status::Disabled => (
                Color::from_rgb8(17, 24, 39),
                Color::from_rgb8(30, 41, 59),
                Color::from_rgb8(100, 116, 139),
            ),
        }
    } else {
        match status {
            button::Status::Active => (
                Color::WHITE,
                Color::from_rgb8(203, 213, 225),
                Color::from_rgb8(30, 41, 59),
            ),
            button::Status::Hovered => (
                Color::from_rgb8(241, 245, 249),
                Color::from_rgb8(148, 163, 184),
                Color::from_rgb8(15, 23, 42),
            ),
            button::Status::Pressed => (
                Color::from_rgb8(226, 232, 240),
                Color::from_rgb8(148, 163, 184),
                Color::from_rgb8(15, 23, 42),
            ),
            button::Status::Disabled => (
                Color::from_rgb8(248, 250, 252),
                Color::from_rgb8(226, 232, 240),
                Color::from_rgb8(148, 163, 184),
            ),
        }
    };
    button::Style {
        background: Some(bg.into()),
        text_color,
        border: Border {
            color: border,
            width: 1.0,
            radius: 7.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn danger_soft_btn_style(theme: &Theme, status: button::Status) -> button::Style {
    let dark = is_dark(theme);
    let (bg, fg, border) = match status {
        button::Status::Hovered | button::Status::Pressed => (
            Color::from_rgb8(220, 38, 38),
            Color::WHITE,
            Color::from_rgb8(220, 38, 38),
        ),
        _ if dark => (
            Color::from_rgb8(69, 10, 10),
            Color::from_rgb8(252, 165, 165),
            Color::from_rgb8(153, 27, 27),
        ),
        _ => (
            Color::from_rgb8(254, 242, 242),
            Color::from_rgb8(185, 28, 28),
            Color::from_rgb8(254, 202, 202),
        ),
    };
    button::Style {
        background: Some(bg.into()),
        text_color: fg,
        border: Border {
            color: border,
            width: 1.0,
            radius: 7.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn input_rounded_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut base = text_input::default(theme, status);
    let dark = is_dark(theme);

    let border_color = match status {
        text_input::Status::Focused { .. } => Color::from_rgb8(59, 130, 246),
        text_input::Status::Hovered => {
            if dark {
                Color::from_rgb8(71, 85, 105)
            } else {
                Color::from_rgb8(148, 163, 184)
            }
        }
        _ => {
            if dark {
                Color::from_rgb8(51, 65, 85)
            } else {
                Color::from_rgb8(203, 213, 225)
            }
        }
    };

    if dark {
        base.background = Color::from_rgb8(15, 23, 42).into();
        base.value = Color::from_rgb8(241, 245, 249);
        base.placeholder = Color::from_rgb8(100, 116, 139);
        base.selection = Color::from_rgb8(30, 64, 175);
    } else {
        base.background = Color::WHITE.into();
        base.value = Color::from_rgb8(15, 23, 42);
        base.placeholder = Color::from_rgb8(148, 163, 184);
    }

    base.border = Border {
        color: border_color,
        width: match status {
            text_input::Status::Focused { .. } => 1.5,
            _ => 1.0,
        },
        radius: 7.0.into(),
    };
    base
}

pub fn pick_rounded_style(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let mut base = pick_list::default(theme, status);
    let dark = is_dark(theme);
    if dark {
        base.background = Color::from_rgb8(15, 23, 42).into();
        base.text_color = Color::from_rgb8(241, 245, 249);
        base.placeholder_color = Color::from_rgb8(148, 163, 184);
        base.handle_color = Color::from_rgb8(148, 163, 184);
    } else {
        base.background = Color::WHITE.into();
    }
    base.border = Border {
        color: match status {
            pick_list::Status::Opened { .. } => Color::from_rgb8(59, 130, 246),
            pick_list::Status::Hovered => {
                if dark {
                    Color::from_rgb8(71, 85, 105)
                } else {
                    Color::from_rgb8(148, 163, 184)
                }
            }
            _ => {
                if dark {
                    Color::from_rgb8(51, 65, 85)
                } else {
                    Color::from_rgb8(203, 213, 225)
                }
            }
        },
        width: 1.0,
        radius: 7.0.into(),
    };
    base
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

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;

    #[test]
    fn cubre_estilos_claro_oscuro_y_opciones_display() {
        let claro = app_theme(false);
        let oscuro = app_theme(true);
        assert!(!is_dark(&claro));
        assert!(is_dark(&oscuro));
        assert_eq!(color_blanco(), Color::WHITE);

        for theme in [&claro, &oscuro] {
            let _ = text_muted_style(theme);
            let _ = text_primary_style(theme);
            let _ = text_success_style(theme);
            let _ = text_warning_style(theme);
            let _ = text_danger_style(theme);

            let _ = sidebar_style(theme);
            let _ = sidebar_emisor_box_style(theme);
            let _ = topbar_style(theme);
            let _ = footer_style(theme);
            let _ = card_style(theme);
            let _ = totals_hero_style(theme);
            let _ = table_header_style(theme);
            let _ = step_badge_style(theme);
            let _ = alert_error_style(theme);
            let _ = alert_success_style(theme);

            for amb in [Ambiente::Pruebas, Ambiente::Produccion] {
                let _ = banner_ambiente_style(amb)(theme);
            }
            for est in [
                EstadoFactura::Autorizado,
                EstadoFactura::Recibida,
                EstadoFactura::Firmado,
                EstadoFactura::Devuelta,
                EstadoFactura::NoAutorizado,
                EstadoFactura::Borrador,
            ] {
                let _ = badge_estado_style(est)(theme);
            }

            for status in [
                button::Status::Active,
                button::Status::Hovered,
                button::Status::Pressed,
                button::Status::Disabled,
            ] {
                let _ = sidebar_nav_button_style(true)(theme, status);
                let _ = sidebar_nav_button_style(false)(theme, status);
                let _ = sidebar_theme_btn_style(theme, status);
                let _ = primary_btn_style(theme, status);
                let _ = secondary_btn_style(theme, status);
                let _ = danger_soft_btn_style(theme, status);
            }

            for status in [
                text_input::Status::Active,
                text_input::Status::Hovered,
                text_input::Status::Focused {
                    is_hovered: false,
                },
                text_input::Status::Disabled,
            ] {
                let _ = input_rounded_style(theme, status);
            }

            for status in [
                pick_list::Status::Active,
                pick_list::Status::Hovered,
                pick_list::Status::Opened {
                    is_hovered: false,
                },
            ] {
                let _ = pick_rounded_style(theme, status);
            }
        }

        for op in OpcionTipoId::TODAS {
            assert!(!op.to_string().is_empty());
        }
        for op in OpcionTarifaIva::TODAS {
            assert!(!op.to_string().is_empty());
        }
        for op in OpcionAmbiente::TODOS {
            assert!(!op.to_string().is_empty());
        }
        for op in OpcionAlgoritmo::TODOS {
            assert!(!op.to_string().is_empty());
        }
        assert_eq!(OpcionFormaPago::desde_codigo("19").codigo, "19");
        assert_eq!(OpcionFormaPago::desde_codigo("99").codigo, "01");
        assert!(!OpcionFormaPago::TODAS[0].to_string().is_empty());

        let cli_op = OpcionClienteCombo(Cliente {
            id: Some(1),
            tipo_identificacion: TipoIdentificacion::Cedula,
            identificacion: "1710034065".to_string(),
            razon_social: "JUAN".to_string(),
            direccion: None,
            telefono: None,
            correo: None,
        });
        assert!(cli_op.to_string().contains("1710034065"));

        let prod_op = OpcionProductoCombo(Producto {
            id: Some(1),
            codigo_principal: "P1".to_string(),
            codigo_auxiliar: None,
            descripcion: "Prod".to_string(),
            precio_unitario: Decimal::TEN,
            tarifa_iva: TarifaIva::Quince,
            activo: true,
        });
        assert!(prod_op.to_string().contains("P1"));
    }
}
