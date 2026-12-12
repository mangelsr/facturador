//! Primitivas gráficas PDF A4 y generación de código de barras Code128 para RIDE.

use barcoders::sym::code128::Code128;
use printpdf::{
    BuiltinFont, Color, Line, LinePoint, Mm, Op, PaintMode, PdfFontHandle, Point, Pt, Rect, Rgb,
    TextItem, WindingOrder,
};

use super::RideError;

pub(super) fn color_negro() -> Color {
    Color::Rgb(Rgb::new(0.08, 0.09, 0.11, None))
}

pub(super) fn color_gris_texto() -> Color {
    Color::Rgb(Rgb::new(0.32, 0.35, 0.40, None))
}

pub(super) fn color_borde() -> Color {
    Color::Rgb(Rgb::new(0.75, 0.78, 0.82, None))
}

pub(super) fn color_fondo_suave() -> Color {
    Color::Rgb(Rgb::new(0.94, 0.96, 0.98, None))
}

pub(super) fn color_primario() -> Color {
    Color::Rgb(Rgb::new(0.11, 0.30, 0.54, None))
}

pub(super) struct RectStyle {
    fill: Option<Color>,
    stroke: Option<Color>,
    thickness_pt: f32,
}

impl RectStyle {
    pub(super) fn fill(fill: Color) -> Self {
        Self {
            fill: Some(fill),
            stroke: None,
            thickness_pt: 0.0,
        }
    }

    pub(super) fn stroke(stroke: Color, thickness_pt: f32) -> Self {
        Self {
            fill: None,
            stroke: Some(stroke),
            thickness_pt,
        }
    }

    pub(super) fn filled_border(fill: Color, stroke: Color, thickness_pt: f32) -> Self {
        Self {
            fill: Some(fill),
            stroke: Some(stroke),
            thickness_pt,
        }
    }
}

pub(super) fn draw_rect(ops: &mut Vec<Op>, x_mm: f32, y_mm: f32, w_mm: f32, h_mm: f32, style: RectStyle) {
    let mode = match (style.fill, style.stroke) {
        (Some(f), Some(s)) => {
            ops.push(Op::SetFillColor { col: f });
            ops.push(Op::SetOutlineColor { col: s });
            ops.push(Op::SetOutlineThickness {
                pt: Pt(style.thickness_pt),
            });
            Some(PaintMode::FillStroke)
        }
        (Some(f), None) => {
            ops.push(Op::SetFillColor { col: f });
            Some(PaintMode::Fill)
        }
        (None, Some(s)) => {
            ops.push(Op::SetOutlineColor { col: s });
            ops.push(Op::SetOutlineThickness {
                pt: Pt(style.thickness_pt),
            });
            Some(PaintMode::Stroke)
        }
        (None, None) => None,
    };
    ops.push(Op::DrawRectangle {
        rectangle: Rect {
            x: Mm(x_mm).into(),
            y: Mm(y_mm).into(),
            width: Mm(w_mm).into(),
            height: Mm(h_mm).into(),
            mode,
            winding_order: Some(WindingOrder::NonZero),
        },
    });
}

pub(super) fn draw_line(ops: &mut Vec<Op>, x1: f32, y1: f32, x2: f32, y2: f32, col: Color, thickness_pt: f32) {
    ops.push(Op::SetOutlineColor { col });
    ops.push(Op::SetOutlineThickness {
        pt: Pt(thickness_pt),
    });
    ops.push(Op::DrawLine {
        line: Line {
            points: vec![
                LinePoint {
                    p: Point::new(Mm(x1), Mm(y1)),
                    bezier: false,
                },
                LinePoint {
                    p: Point::new(Mm(x2), Mm(y2)),
                    bezier: false,
                },
            ],
            is_closed: false,
        },
    });
}

pub(super) fn draw_text(
    ops: &mut Vec<Op>,
    x_mm: f32,
    y_mm: f32,
    font: BuiltinFont,
    size_pt: f32,
    col: Color,
    texto: &str,
) {
    ops.push(Op::SetFillColor { col });
    ops.push(Op::StartTextSection);
    ops.push(Op::SetTextCursor {
        pos: Point::new(Mm(x_mm), Mm(y_mm)),
    });
    ops.push(Op::SetFont {
        font: PdfFontHandle::Builtin(font),
        size: Pt(size_pt),
    });
    ops.push(Op::ShowText {
        items: vec![TextItem::Text(texto.to_string())],
    });
    ops.push(Op::EndTextSection);
}

fn approx_text_width_mm(texto: &str, size_pt: f32) -> f32 {
    let pt_to_mm = 0.352_778;
    let avg_factor = 0.52;
    (texto.chars().count() as f32) * size_pt * avg_factor * pt_to_mm
}

pub(super) fn draw_text_right(
    ops: &mut Vec<Op>,
    x_right_mm: f32,
    y_mm: f32,
    font: BuiltinFont,
    size_pt: f32,
    col: Color,
    texto: &str,
) {
    let w = approx_text_width_mm(texto, size_pt);
    draw_text(ops, (x_right_mm - w).max(12.0), y_mm, font, size_pt, col, texto);
}

pub(super) fn wrap_text(texto: &str, max_chars: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in texto.split_whitespace() {
        if current.is_empty() {
            if word.chars().count() > max_chars {
                let mut chunk = String::new();
                for ch in word.chars() {
                    chunk.push(ch);
                    if chunk.chars().count() >= max_chars {
                        lines.push(chunk);
                        chunk = String::new();
                    }
                }
                current = chunk;
            } else {
                current.push_str(word);
            }
        } else if current.chars().count() + 1 + word.chars().count() <= max_chars {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(current);
            current = word.to_string();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

pub(super) fn draw_code128_barcode(
    ops: &mut Vec<Op>,
    x_mm: f32,
    y_mm: f32,
    width_mm: f32,
    height_mm: f32,
    clave: &str,
) -> Result<(), RideError> {
    let payload = if clave.len() == 49 && clave.bytes().all(|b| b.is_ascii_digit()) {
        // Code128 Set C para 48 dígitos en pares + Set B para el 49.º dígito.
        format!("\u{0106}{}\u{0181}{}", &clave[..48], &clave[48..])
    } else {
        format!("\u{0181}{clave}")
    };

    let barcode = Code128::new(&payload).map_err(|e| RideError::Barcode(e.to_string()))?;
    let encoded = barcode.encode();
    if encoded.is_empty() {
        return Err(RideError::Barcode("código de barras vacío".to_string()));
    }

    let module_w = width_mm / (encoded.len() as f32);
    let mut i = 0;
    while i < encoded.len() {
        if encoded[i] == 1 {
            let start = i;
            while i < encoded.len() && encoded[i] == 1 {
                i += 1;
            }
            let run = (i - start) as f32;
            draw_rect(
                ops,
                x_mm + (start as f32) * module_w,
                y_mm,
                run * module_w,
                height_mm,
                RectStyle::fill(Color::Rgb(Rgb::new(0.0, 0.0, 0.0, None))),
            );
        } else {
            i += 1;
        }
    }
    Ok(())
}
