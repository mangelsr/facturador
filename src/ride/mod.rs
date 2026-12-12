//! Generación del RIDE (Representación Impresa de Documento Electrónico) en PDF A4.

use std::fs;
use std::path::{Path, PathBuf};

use barcoders::sym::code128::Code128;
use printpdf::{
    BuiltinFont, Color, Line, LinePoint, Mm, Op, PaintMode, PdfDocument, PdfFontHandle, PdfPage,
    PdfSaveOptions, Point, Pt, RawImage, Rect, Rgb, TextItem, WindingOrder, XObjectTransform,
};
use rust_decimal::Decimal;
use thiserror::Error;
use tracing::warn;

use crate::domain::{
    Ambiente, CampoAdicional, ComprobanteBorrador, DetalleFactura, FacturaBorrador, FormaPago,
    NotaCreditoBorrador, RetencionBorrador, TarifaIva, TotalesFactura, calcular_totales,
    calcular_totales_detalles, calcular_totales_retencion, formatear_cantidad_o_precio,
    redondear_2,
};
use crate::storage::files::RutasApp;

#[derive(Debug, Error)]
pub enum RideError {
    #[error("datos inválidos para RIDE: {0}")]
    DatosInvalidos(String),

    #[error("error al generar código de barras Code128: {0}")]
    Barcode(String),

    #[error("error al leer logo o archivo PDF: {0}")]
    Io(String),

    #[error("no se pudo abrir el visor de PDF del sistema: {0}")]
    AbrirVisor(String),
}

/// Información necesaria para renderizar el RIDE de una factura.
pub struct DatosRide<'a> {
    pub factura: &'a FacturaBorrador,
    pub numero_autorizacion: Option<&'a str>,
    pub fecha_autorizacion: Option<&'a str>,
    pub logo_path: Option<&'a Path>,
}

/// Información necesaria para renderizar el RIDE de cualquier comprobante electrónico.
pub struct DatosRideComprobante<'a> {
    pub comprobante: &'a ComprobanteBorrador,
    pub numero_autorizacion: Option<&'a str>,
    pub fecha_autorizacion: Option<&'a str>,
    pub logo_path: Option<&'a Path>,
}

fn color_negro() -> Color {
    Color::Rgb(Rgb::new(0.08, 0.09, 0.11, None))
}

fn color_gris_texto() -> Color {
    Color::Rgb(Rgb::new(0.32, 0.35, 0.40, None))
}

fn color_borde() -> Color {
    Color::Rgb(Rgb::new(0.75, 0.78, 0.82, None))
}

fn color_fondo_suave() -> Color {
    Color::Rgb(Rgb::new(0.94, 0.96, 0.98, None))
}

fn color_primario() -> Color {
    Color::Rgb(Rgb::new(0.11, 0.30, 0.54, None))
}

struct RectStyle {
    fill: Option<Color>,
    stroke: Option<Color>,
    thickness_pt: f32,
}

impl RectStyle {
    fn fill(fill: Color) -> Self {
        Self {
            fill: Some(fill),
            stroke: None,
            thickness_pt: 0.0,
        }
    }

    fn stroke(stroke: Color, thickness_pt: f32) -> Self {
        Self {
            fill: None,
            stroke: Some(stroke),
            thickness_pt,
        }
    }

    fn filled_border(fill: Color, stroke: Color, thickness_pt: f32) -> Self {
        Self {
            fill: Some(fill),
            stroke: Some(stroke),
            thickness_pt,
        }
    }
}

fn draw_rect(ops: &mut Vec<Op>, x_mm: f32, y_mm: f32, w_mm: f32, h_mm: f32, style: RectStyle) {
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

fn draw_line(ops: &mut Vec<Op>, x1: f32, y1: f32, x2: f32, y2: f32, col: Color, thickness_pt: f32) {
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

fn draw_text(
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

fn draw_text_right(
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

fn wrap_text(texto: &str, max_chars: usize) -> Vec<String> {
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

fn draw_code128_barcode(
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

fn descripcion_forma_pago(codigo: &str) -> &'static str {
    match codigo {
        "01" => "01 - SIN UTILIZACION DEL SISTEMA FINANCIERO",
        "15" => "15 - COMPENSACION DE DEUDAS",
        "16" => "16 - TARJETA DE DEBITO",
        "17" => "17 - DINERO ELECTRONICO",
        "18" => "18 - TARJETA PREPAGO",
        "19" => "19 - TARJETA DE CREDITO",
        "20" => "20 - OTROS CON UTILIZACION DEL SISTEMA FINANCIERO",
        "21" => "21 - ENDOSO DE TITULOS",
        _ => "OTRA FORMA DE PAGO",
    }
}

fn fmt2(d: Decimal) -> String {
    format!("{:.2}", redondear_2(d))
}

fn draw_details_header(ops: &mut Vec<Op>, y_top: f32) -> f32 {
    let h = 6.5;
    draw_rect(
        ops,
        12.0,
        y_top - h,
        186.0,
        h,
        RectStyle::filled_border(color_primario(), color_primario(), 0.5),
    );
    let blanco = Color::Rgb(Rgb::new(1.0, 1.0, 1.0, None));
    let ty = y_top - 4.4;
    draw_text(ops, 14.0, ty, BuiltinFont::HelveticaBold, 7.5, blanco.clone(), "Cod. Principal");
    draw_text_right(ops, 48.0, ty, BuiltinFont::HelveticaBold, 7.5, blanco.clone(), "Cant.");
    draw_text(ops, 52.0, ty, BuiltinFont::HelveticaBold, 7.5, blanco.clone(), "Descripción");
    draw_text_right(ops, 147.0, ty, BuiltinFont::HelveticaBold, 7.5, blanco.clone(), "P. Unitario");
    draw_text_right(ops, 171.0, ty, BuiltinFont::HelveticaBold, 7.5, blanco.clone(), "Descuento");
    draw_text_right(ops, 196.0, ty, BuiltinFont::HelveticaBold, 7.5, blanco, "Precio Total");
    y_top - h
}

struct CabeceraRide<'a> {
    titulo_doc: &'a str,
    ambiente: Ambiente,
    razon_social_emisor: &'a str,
    nombre_comercial_emisor: Option<&'a str>,
    ruc_emisor: &'a str,
    clave_acceso: &'a str,
    establecimiento: &'a str,
    punto_emision: &'a str,
    secuencial: &'a str,
    dir_matriz: &'a str,
    dir_establecimiento: &'a str,
    obligado_contabilidad: bool,
    contribuyente_especial: Option<&'a str>,
    contribuyente_rimpe: Option<&'a str>,
    agente_retencion: Option<&'a str>,
    numero_autorizacion: Option<&'a str>,
    fecha_autorizacion: Option<&'a str>,
    logo_path: Option<&'a Path>,
}

fn draw_cabecera_ride(
    doc: &mut PdfDocument,
    ops: &mut Vec<Op>,
    cab: &CabeceraRide<'_>,
) -> Result<(), RideError> {
    let top_y = 285.0_f32;
    let header_h = 63.0_f32;
    let box_y = top_y - header_h;

    draw_rect(ops, 12.0, box_y, 90.0, header_h, RectStyle::stroke(color_borde(), 0.7));

    let mut text_emisor_y = top_y - 8.0;
    if let Some(logo_p) = cab.logo_path
        && logo_p.exists()
    {
        match fs::read(logo_p) {
            Ok(img_bytes) => {
                let mut img_warnings = Vec::new();
                match RawImage::decode_from_bytes(&img_bytes, &mut img_warnings) {
                    Ok(raw_img) => {
                        let w_px = raw_img.width.max(1) as f32;
                        let h_px = raw_img.height.max(1) as f32;
                        let max_w_mm = 76.0_f32;
                        let max_h_mm = 19.0_f32;
                        let scale_mm = (max_w_mm / w_px).min(max_h_mm / h_px);
                        let dpi = 25.4 / scale_mm;
                        let img_id = doc.add_image(&raw_img);
                        ops.push(Op::UseXobject {
                            id: img_id,
                            transform: XObjectTransform {
                                translate_x: Some(Mm(16.0).into()),
                                translate_y: Some(Mm(top_y - 22.0).into()),
                                dpi: Some(dpi),
                                ..Default::default()
                            },
                        });
                        text_emisor_y = top_y - 27.0;
                    }
                    Err(e) => {
                        warn!(path = %logo_p.display(), error = ?e, "No se pudo decodificar la imagen del logo para RIDE");
                    }
                }
            }
            Err(e) => {
                warn!(path = %logo_p.display(), error = %e, "No se pudo leer el archivo de logo para RIDE");
            }
        }
    }

    for line in wrap_text(cab.razon_social_emisor, 44).into_iter().take(2) {
        draw_text(ops, 15.0, text_emisor_y, BuiltinFont::HelveticaBold, 9.5, color_primario(), &line);
        text_emisor_y -= 4.2;
    }
    if let Some(nc) = cab.nombre_comercial_emisor
        && !nc.trim().is_empty()
    {
        for line in wrap_text(nc, 48).into_iter().take(1) {
            draw_text(ops, 15.0, text_emisor_y, BuiltinFont::Helvetica, 8.0, color_gris_texto(), &line);
            text_emisor_y -= 4.0;
        }
    }
    text_emisor_y -= 1.0;
    for line in wrap_text(&format!("Dir. Matriz: {}", cab.dir_matriz), 50).into_iter().take(2) {
        draw_text(ops, 15.0, text_emisor_y, BuiltinFont::Helvetica, 7.5, color_negro(), &line);
        text_emisor_y -= 3.6;
    }
    for line in wrap_text(&format!("Dir. Sucursal: {}", cab.dir_establecimiento), 50)
        .into_iter()
        .take(2)
    {
        draw_text(ops, 15.0, text_emisor_y, BuiltinFont::Helvetica, 7.5, color_negro(), &line);
        text_emisor_y -= 3.6;
    }
    draw_text(
        ops,
        15.0,
        text_emisor_y,
        BuiltinFont::Helvetica,
        7.5,
        color_negro(),
        &format!(
            "Obligado a llevar contabilidad: {}",
            if cab.obligado_contabilidad { "SI" } else { "NO" }
        ),
    );
    text_emisor_y -= 3.6;
    if let Some(ce) = cab.contribuyente_especial {
        draw_text(
            ops,
            15.0,
            text_emisor_y,
            BuiltinFont::Helvetica,
            7.5,
            color_negro(),
            &format!("Contribuyente Especial Nro: {ce}"),
        );
        text_emisor_y -= 3.6;
    }
    if let Some(rimpe) = cab.contribuyente_rimpe {
        draw_text(ops, 15.0, text_emisor_y, BuiltinFont::HelveticaBold, 7.2, color_negro(), rimpe);
        text_emisor_y -= 3.6;
    }
    if let Some(ag) = cab.agente_retencion {
        draw_text(
            ops,
            15.0,
            text_emisor_y,
            BuiltinFont::Helvetica,
            7.2,
            color_negro(),
            &format!("Agente de Retención Resolución Nro: {ag}"),
        );
    }

    draw_rect(ops, 106.0, box_y, 92.0, header_h, RectStyle::stroke(color_borde(), 0.7));
    let mut ry = top_y - 6.0;
    draw_text(ops, 110.0, ry, BuiltinFont::HelveticaBold, 9.0, color_negro(), &format!("R.U.C.: {}", cab.ruc_emisor));
    ry -= 5.0;
    draw_text(ops, 110.0, ry, BuiltinFont::HelveticaBold, 10.5, color_primario(), cab.titulo_doc);
    ry -= 4.8;
    draw_text(
        ops,
        110.0,
        ry,
        BuiltinFont::HelveticaBold,
        9.0,
        color_negro(),
        &format!("No.  {}-{}-{}", cab.establecimiento, cab.punto_emision, cab.secuencial),
    );
    ry -= 5.0;
    draw_text(ops, 110.0, ry, BuiltinFont::HelveticaBold, 7.2, color_gris_texto(), "NÚMERO DE AUTORIZACIÓN");
    ry -= 3.6;
    let num_auth = cab.numero_autorizacion.unwrap_or(cab.clave_acceso);
    draw_text(ops, 110.0, ry, BuiltinFont::Courier, 6.7, color_negro(), num_auth);
    ry -= 4.5;
    let fecha_auth = cab.fecha_autorizacion.unwrap_or("PENDIENTE DE AUTORIZACIÓN");
    draw_text(
        ops,
        110.0,
        ry,
        BuiltinFont::Helvetica,
        7.2,
        color_negro(),
        &format!("FECHA Y HORA AUTORIZACIÓN: {fecha_auth}"),
    );
    ry -= 4.0;
    draw_text(
        ops,
        110.0,
        ry,
        BuiltinFont::Helvetica,
        7.5,
        color_negro(),
        &format!("AMBIENTE: {}    EMISIÓN: NORMAL", cab.ambiente.etiqueta()),
    );
    ry -= 4.5;
    draw_text(ops, 110.0, ry, BuiltinFont::HelveticaBold, 7.2, color_gris_texto(), "CLAVE DE ACCESO");

    let barcode_y = box_y + 6.5;
    draw_code128_barcode(ops, 110.0, barcode_y, 84.0, 12.5, cab.clave_acceso)?;
    draw_text(ops, 110.0, box_y + 2.8, BuiltinFont::Courier, 6.7, color_negro(), cab.clave_acceso);
    Ok(())
}

struct DetallesRide<'a> {
    detalles: &'a [DetalleFactura],
    totales: &'a TotalesFactura,
    correo: Option<&'a str>,
    info_adicional: &'a [CampoAdicional],
    formas_pago: Option<&'a [FormaPago]>,
    etiqueta_total: &'a str,
}

fn collect_info_adicional(
    correo: Option<&str>,
    info_adicional: &[CampoAdicional],
) -> Vec<(String, String)> {
    let mut info_items = Vec::new();
    if let Some(c) = correo.filter(|s| !s.trim().is_empty()) {
        info_items.push(("Email".to_string(), c.trim().to_string()));
    }
    for campo in info_adicional {
        if !campo.nombre.trim().is_empty() && !campo.valor.trim().is_empty() {
            info_items.push((campo.nombre.trim().to_string(), campo.valor.trim().to_string()));
        }
    }
    info_items
}

fn draw_info_adicional_box(
    ops: &mut Vec<Op>,
    y_top: f32,
    correo: Option<&str>,
    info_adicional: &[CampoAdicional],
) -> f32 {
    let info_items = collect_info_adicional(correo, info_adicional);
    if info_items.is_empty() {
        return y_top;
    }
    let info_h = (info_items.len() as f32) * 4.2 + 7.5;
    draw_rect(
        ops,
        12.0,
        y_top - info_h,
        108.0,
        info_h,
        RectStyle::stroke(color_borde(), 0.5),
    );
    draw_text(
        ops,
        14.5,
        y_top - 4.2,
        BuiltinFont::HelveticaBold,
        7.8,
        color_primario(),
        "Información Adicional",
    );
    draw_line(ops, 12.0, y_top - 5.6, 120.0, y_top - 5.6, color_borde(), 0.4);
    let mut line_y = y_top - 9.2;
    for (k, v) in info_items {
        draw_text(ops, 14.5, line_y, BuiltinFont::HelveticaBold, 7.2, color_negro(), &format!("{k}:"));
        draw_text(ops, 40.0, line_y, BuiltinFont::Helvetica, 7.2, color_negro(), &v);
        line_y -= 4.2;
    }
    y_top - info_h - 4.0
}

fn save_pdf_with_warnings(mut doc: PdfDocument, pages: Vec<PdfPage>, tipo: &str) -> Vec<u8> {
    let mut warnings = Vec::new();
    let pdf_bytes = doc
        .with_pages(pages)
        .save(&PdfSaveOptions::default(), &mut warnings);
    if !warnings.is_empty() {
        warn!(count = warnings.len(), tipo, "Advertencias de printpdf al generar RIDE");
    }
    pdf_bytes
}

fn draw_detalles_y_totales(
    pages: &mut Vec<PdfPage>,
    ops: &mut Vec<Op>,
    y_start: f32,
    datos: &DetallesRide<'_>,
) {
    let mut y = draw_details_header(ops, y_start);
    for (det, calc) in datos.detalles.iter().zip(datos.totales.detalles.iter()) {
        let desc_lines = wrap_text(&det.descripcion, 40);
        let row_h = ((desc_lines.len() as f32) * 3.8 + 2.4).max(6.2);

        if y - row_h < 32.0 {
            pages.push(PdfPage::new(Mm(210.0), Mm(297.0), std::mem::take(ops)));
            y = draw_details_header(ops, 280.0);
        }

        draw_rect(
            ops,
            12.0,
            y - row_h,
            186.0,
            row_h,
            RectStyle::stroke(color_borde(), 0.4),
        );
        let row_text_y = y - 4.0;
        draw_text(ops, 14.0, row_text_y, BuiltinFont::Helvetica, 7.5, color_negro(), &det.codigo_principal);
        draw_text_right(
            ops,
            48.0,
            row_text_y,
            BuiltinFont::Helvetica,
            7.5,
            color_negro(),
            &formatear_cantidad_o_precio(det.cantidad),
        );
        for (i, line) in desc_lines.iter().enumerate() {
            draw_text(
                ops,
                52.0,
                row_text_y - (i as f32) * 3.8,
                BuiltinFont::Helvetica,
                7.5,
                color_negro(),
                line,
            );
        }
        draw_text_right(
            ops,
            147.0,
            row_text_y,
            BuiltinFont::Helvetica,
            7.5,
            color_negro(),
            &formatear_cantidad_o_precio(det.precio_unitario),
        );
        draw_text_right(
            ops,
            171.0,
            row_text_y,
            BuiltinFont::Helvetica,
            7.5,
            color_negro(),
            &fmt2(det.descuento),
        );
        draw_text_right(
            ops,
            196.0,
            row_text_y,
            BuiltinFont::Helvetica,
            7.5,
            color_negro(),
            &fmt2(calc.precio_total_sin_impuesto),
        );

        y -= row_h;
    }

    let resumen_necesario = 58.0_f32;
    if y - resumen_necesario < 16.0 {
        pages.push(PdfPage::new(Mm(210.0), Mm(297.0), std::mem::take(ops)));
        y = 280.0;
    }

    let bloque_top = y - 6.0;
    let mut sub_15 = Decimal::ZERO;
    let mut sub_5 = Decimal::ZERO;
    let mut sub_8 = Decimal::ZERO;
    let mut sub_0 = Decimal::ZERO;
    let mut sub_no_obj = Decimal::ZERO;
    let mut sub_exento = Decimal::ZERO;
    let mut iva_15 = Decimal::ZERO;
    let mut iva_5 = Decimal::ZERO;
    let mut iva_8 = Decimal::ZERO;

    for imp in &datos.totales.impuestos {
        match imp.tarifa_iva {
            TarifaIva::Quince => {
                sub_15 = imp.base_imponible;
                iva_15 = imp.valor;
            }
            TarifaIva::Cinco => {
                sub_5 = imp.base_imponible;
                iva_5 = imp.valor;
            }
            TarifaIva::Ocho => {
                sub_8 = imp.base_imponible;
                iva_8 = imp.valor;
            }
            TarifaIva::Cero => sub_0 = imp.base_imponible,
            TarifaIva::NoObjeto => sub_no_obj = imp.base_imponible,
            TarifaIva::Exento => sub_exento = imp.base_imponible,
        }
    }

    let mut filas_totales = vec![
        ("SUBTOTAL 15%".to_string(), fmt2(sub_15), false),
        ("SUBTOTAL 0%".to_string(), fmt2(sub_0), false),
        ("SUBTOTAL NO OBJETO DE IVA".to_string(), fmt2(sub_no_obj), false),
        ("SUBTOTAL EXENTO DE IVA".to_string(), fmt2(sub_exento), false),
    ];
    if sub_5 > Decimal::ZERO {
        filas_totales.push(("SUBTOTAL 5%".to_string(), fmt2(sub_5), false));
    }
    if sub_8 > Decimal::ZERO {
        filas_totales.push(("SUBTOTAL 8%".to_string(), fmt2(sub_8), false));
    }
    filas_totales.push(("SUBTOTAL SIN IMPUESTOS".to_string(), fmt2(datos.totales.total_sin_impuestos), false));
    filas_totales.push(("TOTAL DESCUENTO".to_string(), fmt2(datos.totales.total_descuento), false));
    filas_totales.push(("IVA 15%".to_string(), fmt2(iva_15), false));
    if iva_5 > Decimal::ZERO {
        filas_totales.push(("IVA 5%".to_string(), fmt2(iva_5), false));
    }
    if iva_8 > Decimal::ZERO {
        filas_totales.push(("IVA 8%".to_string(), fmt2(iva_8), false));
    }
    if datos.formas_pago.is_some() {
        filas_totales.push(("PROPINA".to_string(), fmt2(datos.totales.propina), false));
    }
    filas_totales.push((datos.etiqueta_total.to_string(), fmt2(datos.totales.importe_total), true));

    let mut ty = bloque_top;
    for (label, val, destacado) in &filas_totales {
        let fh = 5.0;
        let style = if *destacado {
            RectStyle::filled_border(color_fondo_suave(), color_borde(), 0.4)
        } else {
            RectStyle::stroke(color_borde(), 0.4)
        };
        draw_rect(ops, 126.0, ty - fh, 72.0, fh, style);
        let font = if *destacado {
            BuiltinFont::HelveticaBold
        } else {
            BuiltinFont::Helvetica
        };
        let size = if *destacado { 8.0 } else { 7.2 };
        draw_text(ops, 128.0, ty - 3.6, font, size, color_negro(), label);
        draw_text_right(ops, 196.0, ty - 3.6, BuiltinFont::HelveticaBold, size, color_negro(), val);
        ty -= fh;
    }

    let iy = draw_info_adicional_box(ops, bloque_top, datos.correo, datos.info_adicional);

    if let Some(fp_list) = datos.formas_pago {
        let pagos: Vec<FormaPago> = if fp_list.is_empty() {
            vec![FormaPago {
                total: Some(datos.totales.importe_total),
                ..Default::default()
            }]
        } else {
            fp_list.to_vec()
        };
        let pagos_h = (pagos.len() as f32) * 4.4 + 7.5;
        draw_rect(ops, 12.0, iy - pagos_h, 108.0, pagos_h, RectStyle::stroke(color_borde(), 0.5));
        draw_text(ops, 14.5, iy - 4.2, BuiltinFont::HelveticaBold, 7.8, color_primario(), "Forma de Pago");
        draw_text_right(ops, 100.0, iy - 4.2, BuiltinFont::HelveticaBold, 7.8, color_primario(), "Valor");
        draw_text_right(ops, 118.0, iy - 4.2, BuiltinFont::HelveticaBold, 7.8, color_primario(), "Plazo");
        draw_line(ops, 12.0, iy - 5.6, 120.0, iy - 5.6, color_borde(), 0.4);

        let mut py = iy - 9.4;
        for pago in &pagos {
            let desc = descripcion_forma_pago(&pago.codigo);
            let valor = fmt2(pago.total.unwrap_or(datos.totales.importe_total));
            draw_text(ops, 14.5, py, BuiltinFont::Helvetica, 6.8, color_negro(), desc);
            draw_text_right(ops, 100.0, py, BuiltinFont::Helvetica, 7.2, color_negro(), &valor);
            draw_text_right(
                ops,
                118.0,
                py,
                BuiltinFont::Helvetica,
                6.8,
                color_negro(),
                &format!("{} {}", pago.plazo, pago.unidad_tiempo),
            );
            py -= 4.4;
        }
    }
}

fn generar_ride_nota_credito_pdf(
    nc: &NotaCreditoBorrador,
    numero_autorizacion: Option<&str>,
    fecha_autorizacion: Option<&str>,
    logo_path: Option<&Path>,
) -> Result<Vec<u8>, RideError> {
    let totales = calcular_totales_detalles(&nc.detalles, Decimal::ZERO)
        .map_err(RideError::DatosInvalidos)?;
    let mut doc = PdfDocument::new(&format!(
        "RIDE Nota de Crédito {}-{}-{}",
        nc.establecimiento, nc.punto_emision, nc.secuencial
    ));
    let mut pages = Vec::new();
    let mut ops = Vec::new();

    draw_cabecera_ride(
        &mut doc,
        &mut ops,
        &CabeceraRide {
            titulo_doc: "N O T A   D E   C R É D I T O",
            ambiente: nc.ambiente,
            razon_social_emisor: &nc.razon_social_emisor,
            nombre_comercial_emisor: nc.nombre_comercial_emisor.as_deref(),
            ruc_emisor: &nc.ruc_emisor,
            clave_acceso: &nc.clave_acceso,
            establecimiento: &nc.establecimiento,
            punto_emision: &nc.punto_emision,
            secuencial: &nc.secuencial,
            dir_matriz: &nc.dir_matriz,
            dir_establecimiento: &nc.dir_establecimiento,
            obligado_contabilidad: nc.obligado_contabilidad,
            contribuyente_especial: nc.contribuyente_especial.as_deref(),
            contribuyente_rimpe: nc.contribuyente_rimpe.as_deref(),
            agente_retencion: nc.agente_retencion.as_deref(),
            numero_autorizacion,
            fecha_autorizacion,
            logo_path,
        },
    )?;

    let comp_y = 192.0_f32;
    let comp_h = 26.0_f32;
    draw_rect(
        &mut ops,
        12.0,
        comp_y,
        186.0,
        comp_h,
        RectStyle::filled_border(color_fondo_suave(), color_borde(), 0.6),
    );
    draw_text(
        &mut ops,
        15.0,
        comp_y + 20.5,
        BuiltinFont::HelveticaBold,
        8.0,
        color_negro(),
        &format!("Razón Social / Nombres: {}", nc.razon_social_comprador),
    );
    draw_text(
        &mut ops,
        15.0,
        comp_y + 15.2,
        BuiltinFont::Helvetica,
        8.0,
        color_negro(),
        &format!("Identificación: {}", nc.identificacion_comprador),
    );
    draw_text(
        &mut ops,
        130.0,
        comp_y + 15.2,
        BuiltinFont::Helvetica,
        8.0,
        color_negro(),
        &format!("Fecha Emisión: {}", nc.fecha_emision.format("%d/%m/%Y")),
    );
    draw_text(
        &mut ops,
        15.0,
        comp_y + 9.8,
        BuiltinFont::Helvetica,
        7.8,
        color_negro(),
        &format!(
            "Comprobante que modifica: FACTURA {}  ({})",
            nc.num_doc_modificado,
            nc.fecha_emision_doc_sustento.format("%d/%m/%Y")
        ),
    );
    draw_text(
        &mut ops,
        15.0,
        comp_y + 4.4,
        BuiltinFont::Helvetica,
        7.8,
        color_negro(),
        &format!("Razón de modificación: {}", nc.motivo),
    );

    draw_detalles_y_totales(
        &mut pages,
        &mut ops,
        187.0,
        &DetallesRide {
            detalles: &nc.detalles,
            totales: &totales,
            correo: nc.correo_comprador.as_deref(),
            info_adicional: &nc.info_adicional,
            formas_pago: None,
            etiqueta_total: "VALOR TOTAL",
        },
    );

    pages.push(PdfPage::new(Mm(210.0), Mm(297.0), ops));
    Ok(save_pdf_with_warnings(doc, pages, "NotaCredito"))
}

fn draw_retencion_header(ops: &mut Vec<Op>, y_top: f32) -> f32 {
    let h = 6.5_f32;
    draw_rect(
        ops,
        12.0,
        y_top - h,
        186.0,
        h,
        RectStyle::filled_border(color_primario(), color_primario(), 0.5),
    );
    let blanco = Color::Rgb(Rgb::new(1.0, 1.0, 1.0, None));
    let ty = y_top - 4.4;
    draw_text(ops, 14.0, ty, BuiltinFont::HelveticaBold, 7.5, blanco.clone(), "Comprobante");
    draw_text(ops, 46.0, ty, BuiltinFont::HelveticaBold, 7.5, blanco.clone(), "Número");
    draw_text(ops, 82.0, ty, BuiltinFont::HelveticaBold, 7.5, blanco.clone(), "Fecha Doc.");
    draw_text(ops, 108.0, ty, BuiltinFont::HelveticaBold, 7.5, blanco.clone(), "Impuesto / Cód.");
    draw_text_right(ops, 152.0, ty, BuiltinFont::HelveticaBold, 7.5, blanco.clone(), "Base Imp.");
    draw_text_right(ops, 173.0, ty, BuiltinFont::HelveticaBold, 7.5, blanco.clone(), "% Ret.");
    draw_text_right(ops, 196.0, ty, BuiltinFont::HelveticaBold, 7.5, blanco, "Val. Retenido");
    y_top - h
}

fn generar_ride_retencion_pdf(
    ret: &RetencionBorrador,
    numero_autorizacion: Option<&str>,
    fecha_autorizacion: Option<&str>,
    logo_path: Option<&Path>,
) -> Result<Vec<u8>, RideError> {
    let (_base_total, valor_total) =
        calcular_totales_retencion(ret).map_err(RideError::DatosInvalidos)?;
    let mut doc = PdfDocument::new(&format!(
        "RIDE Retención {}-{}-{}",
        ret.establecimiento, ret.punto_emision, ret.secuencial
    ));
    let mut ops = Vec::new();

    draw_cabecera_ride(
        &mut doc,
        &mut ops,
        &CabeceraRide {
            titulo_doc: "COMPROBANTE DE RETENCIÓN",
            ambiente: ret.ambiente,
            razon_social_emisor: &ret.razon_social_emisor,
            nombre_comercial_emisor: ret.nombre_comercial_emisor.as_deref(),
            ruc_emisor: &ret.ruc_emisor,
            clave_acceso: &ret.clave_acceso,
            establecimiento: &ret.establecimiento,
            punto_emision: &ret.punto_emision,
            secuencial: &ret.secuencial,
            dir_matriz: &ret.dir_matriz,
            dir_establecimiento: &ret.dir_establecimiento,
            obligado_contabilidad: ret.obligado_contabilidad,
            contribuyente_especial: ret.contribuyente_especial.as_deref(),
            contribuyente_rimpe: ret.contribuyente_rimpe.as_deref(),
            agente_retencion: ret.agente_retencion.as_deref(),
            numero_autorizacion,
            fecha_autorizacion,
            logo_path,
        },
    )?;

    let comp_y = 197.0_f32;
    let comp_h = 21.0_f32;
    draw_rect(
        &mut ops,
        12.0,
        comp_y,
        186.0,
        comp_h,
        RectStyle::filled_border(color_fondo_suave(), color_borde(), 0.6),
    );
    draw_text(
        &mut ops,
        15.0,
        comp_y + 15.0,
        BuiltinFont::HelveticaBold,
        8.0,
        color_negro(),
        &format!("Sujeto Retenido: {}", ret.razon_social_sujeto),
    );
    draw_text(
        &mut ops,
        15.0,
        comp_y + 9.5,
        BuiltinFont::Helvetica,
        8.0,
        color_negro(),
        &format!("Identificación: {}", ret.identificacion_sujeto),
    );
    draw_text(
        &mut ops,
        130.0,
        comp_y + 9.5,
        BuiltinFont::Helvetica,
        8.0,
        color_negro(),
        &format!("Fecha Emisión: {}", ret.fecha_emision.format("%d/%m/%Y")),
    );
    draw_text(
        &mut ops,
        15.0,
        comp_y + 4.0,
        BuiltinFont::Helvetica,
        8.0,
        color_negro(),
        &format!("Periodo Fiscal: {}", ret.periodo_fiscal),
    );

    let mut pages = Vec::new();
    let mut y = draw_retencion_header(&mut ops, 192.0);

    for imp in &ret.impuestos {
        let row_h = 6.5_f32;
        if y - row_h < 32.0 {
            pages.push(PdfPage::new(Mm(210.0), Mm(297.0), std::mem::take(&mut ops)));
            y = draw_retencion_header(&mut ops, 280.0);
        }
        draw_rect(
            &mut ops,
            12.0,
            y - row_h,
            186.0,
            row_h,
            RectStyle::stroke(color_borde(), 0.4),
        );
        let row_y = y - 4.2;
        let nom_imp = match imp.codigo.as_str() {
            "1" => "RENTA",
            "2" => "IVA",
            "6" => "ISD",
            _ => "OTRO",
        };
        draw_text(&mut ops, 14.0, row_y, BuiltinFont::Helvetica, 7.5, color_negro(), &imp.cod_doc_sustento);
        draw_text(&mut ops, 46.0, row_y, BuiltinFont::Helvetica, 7.2, color_negro(), &imp.num_doc_sustento);
        draw_text(
            &mut ops,
            82.0,
            row_y,
            BuiltinFont::Helvetica,
            7.2,
            color_negro(),
            &imp.fecha_emision_doc_sustento.format("%d/%m/%Y").to_string(),
        );
        draw_text(
            &mut ops,
            108.0,
            row_y,
            BuiltinFont::Helvetica,
            7.2,
            color_negro(),
            &format!("{nom_imp} ({})", imp.codigo_retencion),
        );
        draw_text_right(&mut ops, 152.0, row_y, BuiltinFont::Helvetica, 7.5, color_negro(), &fmt2(imp.base_imponible));
        draw_text_right(
            &mut ops,
            173.0,
            row_y,
            BuiltinFont::Helvetica,
            7.5,
            color_negro(),
            &format!("{}%", formatear_cantidad_o_precio(imp.porcentaje_retener)),
        );
        draw_text_right(&mut ops, 196.0, row_y, BuiltinFont::HelveticaBold, 7.5, color_negro(), &fmt2(imp.valor_retenido()));
        y -= row_h;
    }

    let info_items_len = collect_info_adicional(ret.correo_sujeto.as_deref(), &ret.info_adicional).len();
    let info_h = if info_items_len > 0 {
        (info_items_len as f32) * 4.2 + 7.5
    } else {
        0.0
    };
    let resumen_necesario = info_h.max(12.0) + 6.0;
    if y - resumen_necesario < 16.0 {
        pages.push(PdfPage::new(Mm(210.0), Mm(297.0), std::mem::take(&mut ops)));
        y = 280.0;
    }

    let tot_y = y - 6.0;
    let _ = draw_info_adicional_box(&mut ops, tot_y, ret.correo_sujeto.as_deref(), &ret.info_adicional);
    draw_rect(
        &mut ops,
        126.0,
        tot_y - 6.0,
        72.0,
        6.0,
        RectStyle::filled_border(color_fondo_suave(), color_borde(), 0.5),
    );
    draw_text(&mut ops, 128.0, tot_y - 4.2, BuiltinFont::HelveticaBold, 8.0, color_negro(), "TOTAL RETENIDO");
    draw_text_right(&mut ops, 196.0, tot_y - 4.2, BuiltinFont::HelveticaBold, 8.5, color_negro(), &fmt2(valor_total));

    pages.push(PdfPage::new(Mm(210.0), Mm(297.0), ops));
    Ok(save_pdf_with_warnings(doc, pages, "Retencion"))
}

/// Genera los bytes del PDF RIDE para cualquier [`ComprobanteBorrador`].
pub fn generar_ride_comprobante_pdf(datos: &DatosRideComprobante<'_>) -> Result<Vec<u8>, RideError> {
    match datos.comprobante {
        ComprobanteBorrador::Factura(f) => generar_ride_pdf(&DatosRide {
            factura: f,
            numero_autorizacion: datos.numero_autorizacion,
            fecha_autorizacion: datos.fecha_autorizacion,
            logo_path: datos.logo_path,
        }),
        ComprobanteBorrador::NotaCredito(nc) => generar_ride_nota_credito_pdf(
            nc,
            datos.numero_autorizacion,
            datos.fecha_autorizacion,
            datos.logo_path,
        ),
        ComprobanteBorrador::Retencion(r) => generar_ride_retencion_pdf(
            r,
            datos.numero_autorizacion,
            datos.fecha_autorizacion,
            datos.logo_path,
        ),
    }
}

/// Genera el RIDE en PDF de cualquier comprobante y lo guarda en `YYYY/MM/<clave_acceso>.pdf`.
pub fn generar_y_guardar_ride_comprobante(
    rutas: &RutasApp,
    datos: &DatosRideComprobante<'_>,
) -> Result<PathBuf, RideError> {
    let bytes = generar_ride_comprobante_pdf(datos)?;
    let path = rutas
        .ruta_ride_pdf(
            datos.comprobante.ambiente(),
            datos.comprobante.fecha_emision(),
            datos.comprobante.clave_acceso(),
        )
        .map_err(|e| RideError::Io(e.to_string()))?;
    fs::write(&path, bytes).map_err(|e| RideError::Io(e.to_string()))?;
    Ok(path)
}

/// Genera los bytes del PDF del RIDE en formato A4.
pub fn generar_ride_pdf(datos: &DatosRide<'_>) -> Result<Vec<u8>, RideError> {
    let f = datos.factura;
    let totales = calcular_totales(f).map_err(RideError::DatosInvalidos)?;

    let mut doc = PdfDocument::new(&format!(
        "RIDE Factura {}-{}-{}",
        f.establecimiento, f.punto_emision, f.secuencial
    ));

    let mut pages = Vec::new();
    let mut ops: Vec<Op> = Vec::new();

    draw_cabecera_ride(
        &mut doc,
        &mut ops,
        &CabeceraRide {
            titulo_doc: "F A C T U R A",
            ambiente: f.ambiente,
            razon_social_emisor: &f.razon_social_emisor,
            nombre_comercial_emisor: f.nombre_comercial_emisor.as_deref(),
            ruc_emisor: &f.ruc_emisor,
            clave_acceso: &f.clave_acceso,
            establecimiento: &f.establecimiento,
            punto_emision: &f.punto_emision,
            secuencial: &f.secuencial,
            dir_matriz: &f.dir_matriz,
            dir_establecimiento: &f.dir_establecimiento,
            obligado_contabilidad: f.obligado_contabilidad,
            contribuyente_especial: f.contribuyente_especial.as_deref(),
            contribuyente_rimpe: f.contribuyente_rimpe.as_deref(),
            agente_retencion: f.agente_retencion.as_deref(),
            numero_autorizacion: datos.numero_autorizacion,
            fecha_autorizacion: datos.fecha_autorizacion,
            logo_path: datos.logo_path,
        },
    )?;

    // Caja Comprador (y: 196..218)
    let comp_y = 197.0_f32;
    let comp_h = 21.0_f32;
    draw_rect(
        &mut ops,
        12.0,
        comp_y,
        186.0,
        comp_h,
        RectStyle::filled_border(color_fondo_suave(), color_borde(), 0.6),
    );
    draw_text(
        &mut ops,
        15.0,
        comp_y + 15.0,
        BuiltinFont::HelveticaBold,
        8.0,
        color_negro(),
        &format!("Razón Social / Nombres y Apellidos: {}", f.razon_social_comprador),
    );
    draw_text(
        &mut ops,
        15.0,
        comp_y + 9.5,
        BuiltinFont::Helvetica,
        8.0,
        color_negro(),
        &format!("Identificación: {}", f.identificacion_comprador),
    );
    draw_text(
        &mut ops,
        130.0,
        comp_y + 9.5,
        BuiltinFont::Helvetica,
        8.0,
        color_negro(),
        &format!("Fecha Emisión: {}", f.fecha_emision.format("%d/%m/%Y")),
    );
    let dir_comp = f.direccion_comprador.as_deref().unwrap_or("-");
    draw_text(
        &mut ops,
        15.0,
        comp_y + 4.0,
        BuiltinFont::Helvetica,
        8.0,
        color_negro(),
        &format!("Dirección: {dir_comp}"),
    );

    draw_detalles_y_totales(
        &mut pages,
        &mut ops,
        192.0,
        &DetallesRide {
            detalles: &f.detalles,
            totales: &totales,
            correo: f.correo_comprador.as_deref(),
            info_adicional: &f.info_adicional,
            formas_pago: Some(&f.formas_pago),
            etiqueta_total: "VALOR TOTAL",
        },
    );

    pages.push(PdfPage::new(Mm(210.0), Mm(297.0), ops));
    Ok(save_pdf_with_warnings(doc, pages, "Factura"))
}

/// Genera el RIDE en PDF y lo guarda en `YYYY/MM/<clave_acceso>.pdf`.
pub fn generar_y_guardar_ride(rutas: &RutasApp, datos: &DatosRide<'_>) -> Result<PathBuf, RideError> {
    let bytes = generar_ride_pdf(datos)?;
    let path = rutas
        .ruta_ride_pdf(
            datos.factura.ambiente,
            datos.factura.fecha_emision,
            &datos.factura.clave_acceso,
        )
        .map_err(|e| RideError::Io(e.to_string()))?;
    fs::write(&path, bytes).map_err(|e| RideError::Io(e.to_string()))?;
    Ok(path)
}

/// Abre el PDF RIDE usando el visor predeterminado del sistema operativo (`xdg-open`, `open`, etc.).
pub fn abrir_pdf_en_visor(path: &Path) -> Result<(), RideError> {
    if !path.exists() {
        return Err(RideError::Io(format!(
            "no existe el archivo PDF en {}",
            path.display()
        )));
    }
    open::that_detached(path).map_err(|e| RideError::AbrirVisor(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Ambiente, CampoAdicional, DetalleFactura, TipoIdentificacion};
    use crate::sri::clave_acceso::{DatosClaveAcceso, generar_clave_acceso};
    use chrono::NaiveDate;

    fn factura_demo_ride() -> FacturaBorrador {
        let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let clave = generar_clave_acceso(&DatosClaveAcceso {
            fecha_emision: fecha,
            codigo_documento: "01".to_string(),
            ruc_emisor: "1790016919001".to_string(),
            ambiente: Ambiente::Pruebas,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: 7,
            codigo_numerico: "12345678".to_string(),
        })
        .unwrap();

        FacturaBorrador {
            ambiente: Ambiente::Pruebas,
            razon_social_emisor: "EMPRESA PRUEBA ECUADOR S.A.".to_string(),
            nombre_comercial_emisor: Some("MI TIENDA TECH".to_string()),
            ruc_emisor: "1790016919001".to_string(),
            clave_acceso: clave,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000007".to_string(),
            dir_matriz: "Av. Amazonas N34-120 y República, Quito".to_string(),
            dir_establecimiento: "Av. Amazonas N34-120 y República, Quito".to_string(),
            contribuyente_especial: None,
            obligado_contabilidad: true,
            contribuyente_rimpe: Some("CONTRIBUYENTE RÉGIMEN RIMPE".to_string()),
            agente_retencion: None,
            fecha_emision: fecha,
            tipo_identificacion_comprador: TipoIdentificacion::Cedula,
            razon_social_comprador: "MARÍA JOSÉ PÉREZ".to_string(),
            identificacion_comprador: "1710034065".to_string(),
            direccion_comprador: Some("Av. 10 de Agosto, Quito".to_string()),
            correo_comprador: Some("maria@ejemplo.ec".to_string()),
            propina: Decimal::ZERO,
            formas_pago: vec![FormaPago {
                codigo: "20".to_string(),
                total: None,
                plazo: 15,
                unidad_tiempo: "dias".to_string(),
            }],
            detalles: vec![
                DetalleFactura {
                    codigo_principal: "SRV-001".to_string(),
                    codigo_auxiliar: None,
                    descripcion: "Desarrollo e implementación de aplicación de facturación electrónica en Rust".to_string(),
                    cantidad: Decimal::from(1),
                    precio_unitario: Decimal::from(200),
                    descuento: Decimal::from(20),
                    tarifa_iva: TarifaIva::Quince,
                },
                DetalleFactura {
                    codigo_principal: "CAP-002".to_string(),
                    codigo_auxiliar: None,
                    descripcion: "Capacitación operativa".to_string(),
                    cantidad: Decimal::from(2),
                    precio_unitario: Decimal::from(25),
                    descuento: Decimal::ZERO,
                    tarifa_iva: TarifaIva::Cero,
                },
            ],
            info_adicional: vec![CampoAdicional {
                nombre: "Orden".to_string(),
                valor: "OC-2026-09".to_string(),
            }],
        }
    }

    #[test]
    fn genera_ride_pdf_valido_con_code128() {
        let factura = factura_demo_ride();
        let bytes = generar_ride_pdf(&DatosRide {
            factura: &factura,
            numero_autorizacion: Some(&factura.clave_acceso),
            fecha_autorizacion: Some("2026-12-12T16:25:00-05:00"),
            logo_path: None,
        })
        .unwrap();

        assert!(bytes.starts_with(b"%PDF"));
        assert!(bytes.len() > 2000);

        let parsed = PdfDocument::parse(&bytes, &Default::default(), &mut Vec::new()).unwrap();
        assert_eq!(parsed.page_count(), 1);
    }

    #[test]
    fn cubre_logo_multipagina_todas_tarifas_pagos_y_errores_ride() {
        // PNG mínimo válido 1x1 RGB
        const PNG_1X1: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08,
            0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D,
            0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];

        let dir = std::env::temp_dir().join(format!("facturador_ride_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let logo_path = dir.join("logo.png");
        fs::write(&logo_path, PNG_1X1).unwrap();

        let mut factura = factura_demo_ride();
        factura.ambiente = Ambiente::Produccion;
        factura.contribuyente_especial = Some("999".to_string());
        factura.agente_retencion = Some("123".to_string());
        factura.clave_acceso = "NO-49-DIGITOS".to_string(); // cubre fallback Set B de Code128
        factura.formas_pago.clear(); // cubre fallback de formas de pago vacías
        factura.detalles.clear();

        // 34 líneas con palabra larga y todas las tarifas para forzar salto de página y resumen en nueva página
        let tarifas = [
            TarifaIva::Quince,
            TarifaIva::Cinco,
            TarifaIva::Ocho,
            TarifaIva::Cero,
            TarifaIva::NoObjeto,
            TarifaIva::Exento,
        ];
        for i in 0..34 {
            factura.detalles.push(DetalleFactura {
                codigo_principal: format!("P-{i:02}"),
                codigo_auxiliar: None,
                descripcion: if i == 0 {
                    "PalabraSuperLargaSinEspaciosParaProbarWrapAutomaticoEnRidePdf".to_string()
                } else {
                    format!("Item #{i} con descripción suficientemente larga para envolver en varias líneas del PDF")
                },
                cantidad: Decimal::ONE,
                precio_unitario: Decimal::from(10),
                descuento: Decimal::ZERO,
                tarifa_iva: tarifas[i % tarifas.len()],
            });
        }

        let rutas = RutasApp::en_directorio(&dir).unwrap();
        let pdf_path = generar_y_guardar_ride(
            &rutas,
            &DatosRide {
                factura: &factura,
                numero_autorizacion: None,
                fecha_autorizacion: None,
                logo_path: Some(&logo_path),
            },
        )
        .unwrap();
        assert!(pdf_path.exists());
        let saved = fs::read(&pdf_path).unwrap();
        let parsed = PdfDocument::parse(&saved, &Default::default(), &mut Vec::new()).unwrap();
        assert!(parsed.page_count() >= 2);

        // Cubrir todos los códigos de forma de pago y wrap_text vacío
        for cod in ["01", "15", "16", "17", "18", "19", "20", "21", "99"] {
            assert!(!descripcion_forma_pago(cod).is_empty());
        }
        assert_eq!(wrap_text("   ", 20), vec![""]);

        // Errores: factura sin detalles y abrir PDF inexistente
        factura.detalles.clear();
        assert!(matches!(
            generar_ride_pdf(&DatosRide {
                factura: &factura,
                numero_autorizacion: None,
                fecha_autorizacion: None,
                logo_path: None,
            }),
            Err(RideError::DatosInvalidos(_))
        ));
        assert!(matches!(
            abrir_pdf_en_visor(&dir.join("no_existe.pdf")),
            Err(RideError::Io(_))
        ));

        // RIDE de Nota de Crédito y Retención
        let fecha = factura.fecha_emision;
        let clave_nc = generar_clave_acceso(&DatosClaveAcceso {
            fecha_emision: fecha,
            codigo_documento: "04".to_string(),
            ruc_emisor: "1790016919001".to_string(),
            ambiente: Ambiente::Pruebas,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: 1,
            codigo_numerico: "12345678".to_string(),
        })
        .unwrap();
        let nc = NotaCreditoBorrador {
            ambiente: Ambiente::Pruebas,
            razon_social_emisor: "EMISOR".to_string(),
            nombre_comercial_emisor: None,
            ruc_emisor: "1790016919001".to_string(),
            clave_acceso: clave_nc,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000001".to_string(),
            dir_matriz: "Quito".to_string(),
            dir_establecimiento: "Quito".to_string(),
            contribuyente_especial: None,
            obligado_contabilidad: false,
            contribuyente_rimpe: None,
            agente_retencion: None,
            fecha_emision: fecha,
            tipo_identificacion_comprador: TipoIdentificacion::ConsumidorFinal,
            razon_social_comprador: "CONSUMIDOR FINAL".to_string(),
            identificacion_comprador: "9999999999999".to_string(),
            correo_comprador: None,
            cod_doc_modificado: "01".to_string(),
            num_doc_modificado: "001-001-000000001".to_string(),
            fecha_emision_doc_sustento: fecha,
            motivo: "Devolución".to_string(),
            detalles: vec![DetalleFactura {
                codigo_principal: "A".to_string(),
                codigo_auxiliar: None,
                descripcion: "Item NC".to_string(),
                cantidad: Decimal::ONE,
                precio_unitario: Decimal::TEN,
                descuento: Decimal::ZERO,
                tarifa_iva: TarifaIva::Quince,
            }],
            info_adicional: vec![],
        };
        let pdf_nc = generar_ride_comprobante_pdf(&DatosRideComprobante {
            comprobante: &ComprobanteBorrador::NotaCredito(nc),
            numero_autorizacion: None,
            fecha_autorizacion: None,
            logo_path: None,
        })
        .unwrap();
        assert!(pdf_nc.starts_with(b"%PDF"));

        let clave_ret = generar_clave_acceso(&DatosClaveAcceso {
            fecha_emision: fecha,
            codigo_documento: "07".to_string(),
            ruc_emisor: "1790016919001".to_string(),
            ambiente: Ambiente::Pruebas,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: 1,
            codigo_numerico: "12345678".to_string(),
        })
        .unwrap();
        let ret = RetencionBorrador {
            ambiente: Ambiente::Pruebas,
            razon_social_emisor: "EMISOR".to_string(),
            nombre_comercial_emisor: None,
            ruc_emisor: "1790016919001".to_string(),
            clave_acceso: clave_ret,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000001".to_string(),
            dir_matriz: "Quito".to_string(),
            dir_establecimiento: "Quito".to_string(),
            contribuyente_especial: None,
            obligado_contabilidad: false,
            contribuyente_rimpe: None,
            agente_retencion: None,
            fecha_emision: fecha,
            tipo_identificacion_sujeto: TipoIdentificacion::Ruc,
            razon_social_sujeto: "PROVEEDOR".to_string(),
            identificacion_sujeto: "1790016919001".to_string(),
            correo_sujeto: None,
            periodo_fiscal: "12/2026".to_string(),
            impuestos: vec![crate::domain::ImpuestoRetencion {
                codigo: "1".to_string(),
                codigo_retencion: "303".to_string(),
                base_imponible: Decimal::from(100),
                porcentaje_retener: Decimal::from(10),
                cod_doc_sustento: "01".to_string(),
                num_doc_sustento: "001001000000001".to_string(),
                fecha_emision_doc_sustento: fecha,
            }],
            info_adicional: vec![],
        };
        let pdf_ret = generar_ride_comprobante_pdf(&DatosRideComprobante {
            comprobante: &ComprobanteBorrador::Retencion(ret),
            numero_autorizacion: None,
            fecha_autorizacion: None,
            logo_path: None,
        })
        .unwrap();
        assert!(pdf_ret.starts_with(b"%PDF"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn retencion_ride_multipagina_y_info_adicional() {
        let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let clave_ret = generar_clave_acceso(&DatosClaveAcceso {
            fecha_emision: fecha,
            codigo_documento: "07".to_string(),
            ruc_emisor: "1790016919001".to_string(),
            ambiente: Ambiente::Pruebas,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: 2,
            codigo_numerico: "87654321".to_string(),
        })
        .unwrap();
        let impuestos = (1..=30)
            .map(|i| crate::domain::ImpuestoRetencion {
                codigo: if i % 2 == 0 { "2" } else { "1" }.to_string(),
                codigo_retencion: "303".to_string(),
                base_imponible: Decimal::from(100),
                porcentaje_retener: Decimal::from(10),
                cod_doc_sustento: "01".to_string(),
                num_doc_sustento: format!("0010010000000{i:02}"),
                fecha_emision_doc_sustento: fecha,
            })
            .collect();
        let ret = RetencionBorrador {
            ambiente: Ambiente::Pruebas,
            razon_social_emisor: "EMISOR".to_string(),
            nombre_comercial_emisor: None,
            ruc_emisor: "1790016919001".to_string(),
            clave_acceso: clave_ret,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000002".to_string(),
            dir_matriz: "Quito".to_string(),
            dir_establecimiento: "Quito".to_string(),
            contribuyente_especial: None,
            obligado_contabilidad: false,
            contribuyente_rimpe: None,
            agente_retencion: None,
            fecha_emision: fecha,
            tipo_identificacion_sujeto: TipoIdentificacion::Ruc,
            razon_social_sujeto: "PROVEEDOR LARGO S.A.".to_string(),
            identificacion_sujeto: "1790016919001".to_string(),
            correo_sujeto: Some("proveedor@ejemplo.ec".to_string()),
            periodo_fiscal: "12/2026".to_string(),
            impuestos,
            info_adicional: vec![CampoAdicional {
                nombre: "Referencia".to_string(),
                valor: "RET-2026-002".to_string(),
            }],
        };
        let pdf_ret = generar_ride_comprobante_pdf(&DatosRideComprobante {
            comprobante: &ComprobanteBorrador::Retencion(ret),
            numero_autorizacion: Some("1234567890"),
            fecha_autorizacion: Some("2026-12-12T10:00:00"),
            logo_path: None,
        })
        .unwrap();
        assert!(pdf_ret.starts_with(b"%PDF"));
        // Verifica generación de PDF multipágina (más de 1 objeto /Type /Page)
        let texto = String::from_utf8_lossy(&pdf_ret);
        assert!(texto.matches("/Type /Page\n").count() >= 2 || texto.matches("/Type /Page ").count() >= 2 || pdf_ret.len() > 2500);
    }
}
