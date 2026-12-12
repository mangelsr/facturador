//! Vista CRUD de catálogos de Clientes y Productos/Servicios con CSV.

use std::str::FromStr;

use iced::widget::{
    button, column, container, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Alignment, Element, Length};
use rust_decimal::Decimal;

use crate::domain::identificacion::validar_identificacion;
use crate::domain::{TarifaIva, TipoIdentificacion};
use crate::storage::models::{Cliente, Producto};
use crate::ui::theme::{
    OpcionTarifaIva, OpcionTipoId, alert_error_style, card_style, danger_soft_btn_style,
    input_rounded_style, pick_rounded_style, primary_btn_style, secondary_btn_style,
    text_muted_style, text_success_style,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubTabCatalogo {
    Clientes,
    Productos,
}

#[derive(Debug, Clone)]
pub enum CatalogosMessage {
    CambiarSubTab(SubTabCatalogo),
    BuscarClientesChanged(String),
    ClienteTipoChanged(OpcionTipoId),
    ClienteIdentChanged(String),
    ClienteRazonChanged(String),
    ClienteDirChanged(String),
    ClienteTelChanged(String),
    ClienteCorreoChanged(String),
    GuardarCliente,
    EditarCliente(usize),
    EliminarCliente(i64),
    LimpiarFormCliente,
    ExportarClientesCsv,
    ImportarClientesCsv,
    BuscarProductosChanged(String),
    ProdCodigoChanged(String),
    ProdAuxChanged(String),
    ProdDescChanged(String),
    ProdPrecioChanged(String),
    ProdTarifaChanged(OpcionTarifaIva),
    GuardarProducto,
    EditarProducto(usize),
    EliminarProducto(i64),
    LimpiarFormProducto,
    ExportarProductosCsv,
    ImportarProductosCsv,
    PaginaClientesAnterior,
    PaginaClientesSiguiente,
    PaginaProductosAnterior,
    PaginaProductosSiguiente,
}

pub const POR_PAGINA_CATALOGO: usize = 25;

pub struct CatalogosState {
    pub sub_tab: SubTabCatalogo,
    pub clientes: Vec<Cliente>,
    pub total_clientes: usize,
    pub pagina_clientes: usize,
    pub filtro_clientes: String,
    pub cli_tipo: TipoIdentificacion,
    pub cli_ident: String,
    pub cli_razon: String,
    pub cli_dir: String,
    pub cli_tel: String,
    pub cli_correo: String,
    pub productos: Vec<Producto>,
    pub total_productos: usize,
    pub pagina_productos: usize,
    pub filtro_productos: String,
    pub prod_codigo: String,
    pub prod_aux: String,
    pub prod_desc: String,
    pub prod_precio: String,
    pub prod_tarifa: TarifaIva,
    pub error_form: Option<String>,
}

impl Default for CatalogosState {
    fn default() -> Self {
        Self {
            sub_tab: SubTabCatalogo::Clientes,
            clientes: Vec::new(),
            total_clientes: 0,
            pagina_clientes: 0,
            filtro_clientes: String::new(),
            cli_tipo: TipoIdentificacion::Cedula,
            cli_ident: String::new(),
            cli_razon: String::new(),
            cli_dir: String::new(),
            cli_tel: String::new(),
            cli_correo: String::new(),
            productos: Vec::new(),
            total_productos: 0,
            pagina_productos: 0,
            filtro_productos: String::new(),
            prod_codigo: String::new(),
            prod_aux: String::new(),
            prod_desc: String::new(),
            prod_precio: "0.00".to_string(),
            prod_tarifa: TarifaIva::Quince,
            error_form: None,
        }
    }
}

impl CatalogosState {
    pub fn construir_cliente(&self) -> Result<Cliente, String> {
        validar_identificacion(self.cli_tipo, &self.cli_ident)
            .map_err(|e| format!("Identificación inválida: {e}"))?;
        if self.cli_razon.trim().is_empty() {
            return Err("La razón social no puede estar vacía.".to_string());
        }
        Ok(Cliente {
            id: None,
            tipo_identificacion: self.cli_tipo,
            identificacion: self.cli_ident.trim().to_string(),
            razon_social: self.cli_razon.trim().to_string(),
            direccion: opt_str(&self.cli_dir),
            telefono: opt_str(&self.cli_tel),
            correo: opt_str(&self.cli_correo),
        })
    }

    pub fn construir_producto(&self) -> Result<Producto, String> {
        if self.prod_codigo.trim().is_empty() {
            return Err("El código principal es obligatorio.".to_string());
        }
        if self.prod_desc.trim().is_empty() {
            return Err("La descripción es obligatoria.".to_string());
        }
        let precio = Decimal::from_str(self.prod_precio.trim())
            .map_err(|_| "Precio unitario inválido.".to_string())?;
        if precio < Decimal::ZERO {
            return Err("El precio no puede ser negativo.".to_string());
        }
        Ok(Producto {
            id: None,
            codigo_principal: self.prod_codigo.trim().to_string(),
            codigo_auxiliar: opt_str(&self.prod_aux),
            descripcion: self.prod_desc.trim().to_string(),
            precio_unitario: precio,
            tarifa_iva: self.prod_tarifa,
            activo: true,
        })
    }

    pub fn limpiar_cliente(&mut self) {
        self.cli_ident.clear();
        self.cli_razon.clear();
        self.cli_dir.clear();
        self.cli_tel.clear();
        self.cli_correo.clear();
    }

    pub fn limpiar_producto(&mut self) {
        self.prod_codigo.clear();
        self.prod_aux.clear();
        self.prod_desc.clear();
        self.prod_precio = "0.00".to_string();
        self.prod_tarifa = TarifaIva::Quince;
    }
}

fn opt_str(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

pub fn update_catalogos_local(state: &mut CatalogosState, msg: CatalogosMessage) {
    state.error_form = None;
    match msg {
        CatalogosMessage::CambiarSubTab(t) => state.sub_tab = t,
        CatalogosMessage::BuscarClientesChanged(v) => state.filtro_clientes = v,
        CatalogosMessage::ClienteTipoChanged(t) => state.cli_tipo = t.0,
        CatalogosMessage::ClienteIdentChanged(v) => state.cli_ident = v,
        CatalogosMessage::ClienteRazonChanged(v) => state.cli_razon = v,
        CatalogosMessage::ClienteDirChanged(v) => state.cli_dir = v,
        CatalogosMessage::ClienteTelChanged(v) => state.cli_tel = v,
        CatalogosMessage::ClienteCorreoChanged(v) => state.cli_correo = v,
        CatalogosMessage::EditarCliente(idx) => {
            if let Some(c) = state.clientes.get(idx) {
                state.cli_tipo = c.tipo_identificacion;
                state.cli_ident = c.identificacion.clone();
                state.cli_razon = c.razon_social.clone();
                state.cli_dir = c.direccion.clone().unwrap_or_default();
                state.cli_tel = c.telefono.clone().unwrap_or_default();
                state.cli_correo = c.correo.clone().unwrap_or_default();
            }
        }
        CatalogosMessage::LimpiarFormCliente => state.limpiar_cliente(),
        CatalogosMessage::BuscarProductosChanged(v) => state.filtro_productos = v,
        CatalogosMessage::ProdCodigoChanged(v) => state.prod_codigo = v,
        CatalogosMessage::ProdAuxChanged(v) => state.prod_aux = v,
        CatalogosMessage::ProdDescChanged(v) => state.prod_desc = v,
        CatalogosMessage::ProdPrecioChanged(v) => state.prod_precio = v,
        CatalogosMessage::ProdTarifaChanged(t) => state.prod_tarifa = t.0,
        CatalogosMessage::EditarProducto(idx) => {
            if let Some(p) = state.productos.get(idx) {
                state.prod_codigo = p.codigo_principal.clone();
                state.prod_aux = p.codigo_auxiliar.clone().unwrap_or_default();
                state.prod_desc = p.descripcion.clone();
                state.prod_precio = p.precio_unitario.normalize().to_string();
                state.prod_tarifa = p.tarifa_iva;
            }
        }
        CatalogosMessage::LimpiarFormProducto => state.limpiar_producto(),
        CatalogosMessage::GuardarCliente
        | CatalogosMessage::EliminarCliente(_)
        | CatalogosMessage::ExportarClientesCsv
        | CatalogosMessage::ImportarClientesCsv
        | CatalogosMessage::GuardarProducto
        | CatalogosMessage::EliminarProducto(_)
        | CatalogosMessage::ExportarProductosCsv
        | CatalogosMessage::ImportarProductosCsv
        | CatalogosMessage::PaginaClientesAnterior
        | CatalogosMessage::PaginaClientesSiguiente
        | CatalogosMessage::PaginaProductosAnterior
        | CatalogosMessage::PaginaProductosSiguiente => {}
    }
}

pub fn view_catalogos<'a>(state: &'a CatalogosState) -> Element<'a, CatalogosMessage> {
    let total_cli = state.total_clientes.max(state.clientes.len());
    let total_prod = state.total_productos.max(state.productos.len());
    let tabs = row![
        tab_btn(
            format!("Clientes ({total_cli})"),
            SubTabCatalogo::Clientes,
            state.sub_tab
        ),
        tab_btn(
            format!("Productos y Servicios ({total_prod})"),
            SubTabCatalogo::Productos,
            state.sub_tab
        ),
    ]
    .spacing(10);

    let contenido = match state.sub_tab {
        SubTabCatalogo::Clientes => view_clientes(state),
        SubTabCatalogo::Productos => view_productos(state),
    };

    let mut root = column![tabs, contenido].spacing(12).height(Length::Fill);
    if let Some(err) = &state.error_form {
        root = root.push(
            container(text(err).size(13))
                .padding(10)
                .style(alert_error_style)
                .width(Length::Fill),
        );
    }
    root.into()
}

fn tab_btn<'a>(
    label: String,
    target: SubTabCatalogo,
    actual: SubTabCatalogo,
) -> Element<'a, CatalogosMessage> {
    let b = button(text(label).size(13)).padding([8, 16]);
    if target == actual {
        b.style(primary_btn_style)
    } else {
        b.style(secondary_btn_style)
    }
    .on_press(CatalogosMessage::CambiarSubTab(target))
    .into()
}

fn view_clientes<'a>(state: &'a CatalogosState) -> Element<'a, CatalogosMessage> {
    let form = container(
        column![
            text("Agregar o Actualizar Cliente").size(15),
            row![
                pick_list(
                    OpcionTipoId::TODAS,
                    Some(OpcionTipoId(state.cli_tipo)),
                    CatalogosMessage::ClienteTipoChanged,
                )
                .style(pick_rounded_style)
                .width(Length::Fixed(190.0)),
                text_input("Identificación", &state.cli_ident)
                    .style(input_rounded_style)
                    .on_input(CatalogosMessage::ClienteIdentChanged)
                    .width(Length::Fixed(165.0)),
                text_input("Razón social / Nombres", &state.cli_razon)
                    .style(input_rounded_style)
                    .on_input(CatalogosMessage::ClienteRazonChanged)
                    .width(Length::Fill),
            ]
            .spacing(8),
            row![
                text_input("Dirección", &state.cli_dir)
                    .style(input_rounded_style)
                    .on_input(CatalogosMessage::ClienteDirChanged)
                    .width(Length::Fill),
                text_input("Teléfono", &state.cli_tel)
                    .style(input_rounded_style)
                    .on_input(CatalogosMessage::ClienteTelChanged)
                    .width(Length::Fixed(140.0)),
                text_input("Correo electrónico", &state.cli_correo)
                    .style(input_rounded_style)
                    .on_input(CatalogosMessage::ClienteCorreoChanged)
                    .width(Length::Fill),
            ]
            .spacing(8),
            row![
                button(text("Guardar Cliente").size(13))
                    .padding([8, 14])
                    .style(primary_btn_style)
                    .on_press(CatalogosMessage::GuardarCliente),
                button(text("Limpiar").size(13))
                    .padding([8, 12])
                    .style(secondary_btn_style)
                    .on_press(CatalogosMessage::LimpiarFormCliente),
                space::horizontal(),
                button(text("Importar CSV").size(12))
                    .padding([7, 12])
                    .style(secondary_btn_style)
                    .on_press(CatalogosMessage::ImportarClientesCsv),
                button(text("Exportar CSV").size(12))
                    .padding([7, 12])
                    .style(secondary_btn_style)
                    .on_press(CatalogosMessage::ExportarClientesCsv),
            ]
            .spacing(8),
        ]
        .spacing(10),
    )
    .padding(16)
    .style(card_style)
    .width(Length::Fill);

    let filtro = state.filtro_clientes.trim().to_lowercase();
    let mut filas = column![].spacing(8);
    for (idx, c) in state.clientes.iter().enumerate() {
        if !filtro.is_empty()
            && !c.identificacion.to_lowercase().contains(&filtro)
            && !c.razon_social.to_lowercase().contains(&filtro)
        {
            continue;
        }
        let id = c.id.unwrap_or_default();
        let mut del_btn = button(text("Eliminar").size(12))
            .padding([5, 10])
            .style(danger_soft_btn_style);
        if c.id.is_some() {
            del_btn = del_btn.on_press(CatalogosMessage::EliminarCliente(id));
        }
        filas = filas.push(
            container(
                row![
                    text(c.identificacion.as_str())
                        .size(13)
                        .width(Length::Fixed(135.0)),
                    text(c.razon_social.as_str()).size(13).width(Length::Fill),
                    text(c.correo.as_deref().unwrap_or("-"))
                        .size(12)
                        .style(text_muted_style)
                        .width(Length::Fixed(220.0)),
                    button(text("Editar").size(12))
                        .padding([5, 10])
                        .style(secondary_btn_style)
                        .on_press(CatalogosMessage::EditarCliente(idx)),
                    del_btn,
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(10)
            .style(card_style),
        );
    }

    let total_cli = state.total_clientes.max(state.clientes.len());
    let paginacion = paginacion_bar(
        state.pagina_clientes,
        state.clientes.len(),
        total_cli,
        POR_PAGINA_CATALOGO,
        CatalogosMessage::PaginaClientesAnterior,
        CatalogosMessage::PaginaClientesSiguiente,
    );

    column![
        form,
        text_input("Filtrar clientes por identificación o nombre...", &state.filtro_clientes)
            .style(input_rounded_style)
            .on_input(CatalogosMessage::BuscarClientesChanged),
        rule::horizontal(1),
        scrollable(filas).height(Length::Fill),
        paginacion,
    ]
    .spacing(10)
    .height(Length::Fill)
    .into()
}

fn paginacion_bar<'a>(
    pagina: usize,
    en_pagina: usize,
    total: usize,
    por_pagina: usize,
    msg_prev: CatalogosMessage,
    msg_next: CatalogosMessage,
) -> Element<'a, CatalogosMessage> {
    let inicio = if en_pagina == 0 { 0 } else { pagina * por_pagina + 1 };
    let fin = pagina * por_pagina + en_pagina;
    let mut prev = button(text("Anterior").size(12))
        .padding([5, 10])
        .style(secondary_btn_style);
    if pagina > 0 {
        prev = prev.on_press(msg_prev);
    }
    let mut next = button(text("Siguiente").size(12))
        .padding([5, 10])
        .style(secondary_btn_style);
    if fin < total {
        next = next.on_press(msg_next);
    }
    row![
        text(format!("Mostrando {inicio}-{fin} de {total}"))
            .size(12)
            .style(text_muted_style),
        space::horizontal(),
        prev,
        text(format!("Página {}", pagina + 1)).size(12),
        next,
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn view_productos<'a>(state: &'a CatalogosState) -> Element<'a, CatalogosMessage> {
    let form = container(
        column![
            text("Agregar o Actualizar Producto / Servicio").size(15),
            row![
                text_input("Código principal", &state.prod_codigo)
                    .style(input_rounded_style)
                    .on_input(CatalogosMessage::ProdCodigoChanged)
                    .width(Length::Fixed(140.0)),
                text_input("Cód. auxiliar (opc.)", &state.prod_aux)
                    .style(input_rounded_style)
                    .on_input(CatalogosMessage::ProdAuxChanged)
                    .width(Length::Fixed(140.0)),
                text_input("Descripción", &state.prod_desc)
                    .style(input_rounded_style)
                    .on_input(CatalogosMessage::ProdDescChanged)
                    .width(Length::Fill),
                text_input("Precio unit.", &state.prod_precio)
                    .style(input_rounded_style)
                    .on_input(CatalogosMessage::ProdPrecioChanged)
                    .width(Length::Fixed(100.0)),
                pick_list(
                    OpcionTarifaIva::TODAS,
                    Some(OpcionTarifaIva(state.prod_tarifa)),
                    CatalogosMessage::ProdTarifaChanged,
                )
                .style(pick_rounded_style)
                .width(Length::Fixed(120.0)),
            ]
            .spacing(8),
            row![
                button(text("Guardar Producto").size(13))
                    .padding([8, 14])
                    .style(primary_btn_style)
                    .on_press(CatalogosMessage::GuardarProducto),
                button(text("Limpiar").size(13))
                    .padding([8, 12])
                    .style(secondary_btn_style)
                    .on_press(CatalogosMessage::LimpiarFormProducto),
                space::horizontal(),
                button(text("Importar CSV").size(12))
                    .padding([7, 12])
                    .style(secondary_btn_style)
                    .on_press(CatalogosMessage::ImportarProductosCsv),
                button(text("Exportar CSV").size(12))
                    .padding([7, 12])
                    .style(secondary_btn_style)
                    .on_press(CatalogosMessage::ExportarProductosCsv),
            ]
            .spacing(8),
        ]
        .spacing(10),
    )
    .padding(16)
    .style(card_style)
    .width(Length::Fill);

    let filtro = state.filtro_productos.trim().to_lowercase();
    let mut filas = column![].spacing(8);
    for (idx, p) in state.productos.iter().enumerate() {
        if !filtro.is_empty()
            && !p.codigo_principal.to_lowercase().contains(&filtro)
            && !p.descripcion.to_lowercase().contains(&filtro)
        {
            continue;
        }
        let id = p.id.unwrap_or_default();
        let mut del_btn = button(text("Eliminar").size(12))
            .padding([5, 10])
            .style(danger_soft_btn_style);
        if p.id.is_some() {
            del_btn = del_btn.on_press(CatalogosMessage::EliminarProducto(id));
        }
        filas = filas.push(
            container(
                row![
                    text(p.codigo_principal.as_str())
                        .size(13)
                        .width(Length::Fixed(115.0)),
                    text(p.descripcion.as_str()).size(13).width(Length::Fill),
                    text(format!("${}", p.precio_unitario))
                        .size(13)
                        .style(text_success_style)
                        .width(Length::Fixed(90.0)),
                    text(OpcionTarifaIva(p.tarifa_iva).to_string())
                        .size(12)
                        .style(text_muted_style)
                        .width(Length::Fixed(90.0)),
                    button(text("Editar").size(12))
                        .padding([5, 10])
                        .style(secondary_btn_style)
                        .on_press(CatalogosMessage::EditarProducto(idx)),
                    del_btn,
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(10)
            .style(card_style),
        );
    }

    let total_prod = state.total_productos.max(state.productos.len());
    let paginacion = paginacion_bar(
        state.pagina_productos,
        state.productos.len(),
        total_prod,
        POR_PAGINA_CATALOGO,
        CatalogosMessage::PaginaProductosAnterior,
        CatalogosMessage::PaginaProductosSiguiente,
    );

    column![
        form,
        text_input("Filtrar productos por código o descripción...", &state.filtro_productos)
            .style(input_rounded_style)
            .on_input(CatalogosMessage::BuscarProductosChanged),
        rule::horizontal(1),
        scrollable(filas).height(Length::Fill),
        paginacion,
    ]
    .spacing(10)
    .height(Length::Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cubre_validaciones_estado_local_y_vistas_catalogos() {
        let mut st = CatalogosState::default();

        // Errores cliente
        assert!(st.construir_cliente().is_err());
        update_catalogos_local(
            &mut st,
            CatalogosMessage::ClienteTipoChanged(OpcionTipoId(TipoIdentificacion::Cedula)),
        );
        update_catalogos_local(
            &mut st,
            CatalogosMessage::ClienteIdentChanged("1710034065".to_string()),
        );
        assert!(st.construir_cliente().is_err()); // razón vacía
        update_catalogos_local(
            &mut st,
            CatalogosMessage::ClienteRazonChanged("JUAN PEREZ".to_string()),
        );
        update_catalogos_local(
            &mut st,
            CatalogosMessage::ClienteDirChanged("Quito".to_string()),
        );
        update_catalogos_local(
            &mut st,
            CatalogosMessage::ClienteTelChanged("0999".to_string()),
        );
        update_catalogos_local(
            &mut st,
            CatalogosMessage::ClienteCorreoChanged("j@e.ec".to_string()),
        );
        let cli = st.construir_cliente().unwrap();
        assert_eq!(cli.razon_social, "JUAN PEREZ");

        // Errores producto
        assert!(st.construir_producto().is_err());
        update_catalogos_local(&mut st, CatalogosMessage::ProdCodigoChanged("P1".to_string()));
        assert!(st.construir_producto().is_err());
        update_catalogos_local(&mut st, CatalogosMessage::ProdDescChanged("Desc".to_string()));
        update_catalogos_local(
            &mut st,
            CatalogosMessage::ProdPrecioChanged("mal".to_string()),
        );
        assert!(st.construir_producto().is_err());
        update_catalogos_local(
            &mut st,
            CatalogosMessage::ProdPrecioChanged("-5".to_string()),
        );
        assert!(st.construir_producto().is_err());
        update_catalogos_local(
            &mut st,
            CatalogosMessage::ProdPrecioChanged("12.50".to_string()),
        );
        update_catalogos_local(&mut st, CatalogosMessage::ProdAuxChanged("A1".to_string()));
        update_catalogos_local(
            &mut st,
            CatalogosMessage::ProdTarifaChanged(OpcionTarifaIva(TarifaIva::Cero)),
        );
        let prod = st.construir_producto().unwrap();
        assert_eq!(prod.codigo_principal, "P1");

        // Editar y limpiar
        st.clientes = vec![Cliente { id: Some(1), ..cli }];
        st.productos = vec![Producto { id: Some(1), ..prod }];
        update_catalogos_local(&mut st, CatalogosMessage::LimpiarFormCliente);
        update_catalogos_local(&mut st, CatalogosMessage::LimpiarFormProducto);
        update_catalogos_local(&mut st, CatalogosMessage::EditarCliente(0));
        update_catalogos_local(&mut st, CatalogosMessage::EditarProducto(0));
        assert_eq!(st.cli_ident, "1710034065");
        assert_eq!(st.prod_codigo, "P1");

        // Mensajes no locales no alteran estado
        for msg in [
            CatalogosMessage::GuardarCliente,
            CatalogosMessage::EliminarCliente(1),
            CatalogosMessage::ExportarClientesCsv,
            CatalogosMessage::ImportarClientesCsv,
            CatalogosMessage::GuardarProducto,
            CatalogosMessage::EliminarProducto(1),
            CatalogosMessage::ExportarProductosCsv,
            CatalogosMessage::ImportarProductosCsv,
        ] {
            update_catalogos_local(&mut st, msg);
        }

        // Vistas en ambos sub-tabs con filtros y error
        st.error_form = Some("Error de prueba".to_string());
        update_catalogos_local(
            &mut st,
            CatalogosMessage::BuscarClientesChanged("NO_MATCH".to_string()),
        );
        let _ = view_catalogos(&st);
        update_catalogos_local(
            &mut st,
            CatalogosMessage::BuscarClientesChanged("".to_string()),
        );
        let _ = view_catalogos(&st);

        update_catalogos_local(
            &mut st,
            CatalogosMessage::CambiarSubTab(SubTabCatalogo::Productos),
        );
        update_catalogos_local(
            &mut st,
            CatalogosMessage::BuscarProductosChanged("NO_MATCH".to_string()),
        );
        let _ = view_catalogos(&st);
        update_catalogos_local(
            &mut st,
            CatalogosMessage::BuscarProductosChanged("".to_string()),
        );
        let _ = view_catalogos(&st);
    }
}
