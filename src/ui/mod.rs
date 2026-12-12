//! Coordinador raíz de la interfaz gráfica Iced con barra lateral y área de trabajo.

pub mod catalogos;
pub mod config;
pub mod emitir;
pub mod historial;
pub mod theme;

use std::path::PathBuf;
use std::sync::Arc;

use iced::keyboard::{self, Key};
use iced::widget::{button, column, container, row, space, text};
use iced::{Alignment, Element, Length, Subscription, Task, Theme};

use crate::app_service::{
    AppServices, InfoCertificado, ResultadoFlujoEmision, ResumenImportacionCsv,
    cargar_detalles_para_duplicar, exportar_clientes_csv, exportar_productos_csv,
    inspeccionar_p12,
};
use crate::domain::Ambiente;
use crate::email::probar_conexion_smtp;
use crate::ride::abrir_pdf_en_visor;
use crate::storage::SqliteStorage;
use crate::storage::models::FiltroFacturas;
use crate::storage::secrets::{AlmacenSecretos, SECRETO_P12_PASSWORD, SECRETO_SMTP_PASSWORD};
use crate::ui::catalogos::{
    CatalogosMessage, CatalogosState, POR_PAGINA_CATALOGO, update_catalogos_local, view_catalogos,
};
use crate::ui::config::{ConfigMessage, ConfigState, update_config_local, view_config};
use crate::ui::emitir::{EmitirMessage, EmitirState, update_emitir, view_emitir};
use crate::ui::historial::{
    HistorialMessage, HistorialState, POR_PAGINA_HISTORIAL, view_historial,
};
use crate::ui::theme::{
    app_theme, banner_ambiente_style, color_blanco, footer_style, sidebar_emisor_box_style,
    sidebar_nav_button_style, sidebar_style, sidebar_theme_btn_style, text_muted_style,
    topbar_style,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vista {
    Emitir,
    Historial,
    Catalogos,
    Configuracion,
}

#[derive(Debug, Clone)]
pub enum Message {
    CambiarVista(Vista),
    AlternarTema,
    Emitir(EmitirMessage),
    Historial(HistorialMessage),
    Catalogos(CatalogosMessage),
    Config(ConfigMessage),
    EmisionTerminada(Result<ResultadoFlujoEmision, String>),
    EnvioSriTerminado(Result<ResultadoFlujoEmision, String>),
    ReconsultaTerminada(Result<ResultadoFlujoEmision, String>),
    RideGeneradoParaAbrir(Result<PathBuf, String>),
    P12Verificado(Result<(InfoCertificado, bool), String>),
    ReenvioTerminado(Result<(), String>),
    PruebaSmtpTerminada(Result<bool, String>),
    ClientesCsvImportado(Option<Result<ResumenImportacionCsv, String>>),
    ProductosCsvImportado(Option<Result<ResumenImportacionCsv, String>>),
    CsvExportado(Result<String, String>),
    AtajoTeclado(keyboard::Event),
    NoOp,
}

pub struct FacturadorApp {
    services: AppServices,
    vista_actual: Vista,
    ambiente_activo: Ambiente,
    modo_oscuro: bool,
    estado_global: String,
    emitir: EmitirState,
    historial: HistorialState,
    catalogos: CatalogosState,
    config: ConfigState,
}

impl FacturadorApp {
    pub fn new() -> (Self, Task<Message>) {
        let db = Arc::new(SqliteStorage::abrir_sistema().expect("no se pudo abrir SQLite local"));
        let secretos = Arc::new(AlmacenSecretos::nuevo());
        (Self::con_dependencias(db, secretos), Task::none())
    }

    pub fn con_dependencias(db: Arc<SqliteStorage>, secretos: Arc<AlmacenSecretos>) -> Self {
        let services =
            AppServices::nuevo(db, secretos).expect("no se pudo inicializar servicios de aplicación");
        let db = &services.db;
        let secretos = &services.secretos;

        let (clientes_combo, _) = db.buscar_clientes_paginado("", 500, 0).unwrap_or_default();
        let (productos_combo, _) = db.buscar_productos_paginado("", 500, 0).unwrap_or_default();
        let (clientes, total_clientes) = db
            .buscar_clientes_paginado("", POR_PAGINA_CATALOGO, 0)
            .unwrap_or_default();
        let (productos, total_productos) = db
            .buscar_productos_paginado("", POR_PAGINA_CATALOGO, 0)
            .unwrap_or_default();
        let (facturas, total_facturas) = db
            .buscar_facturas_paginado(&FiltroFacturas {
                limite: Some(POR_PAGINA_HISTORIAL),
                offset: Some(0),
                ..Default::default()
            })
            .unwrap_or_default();

        let mut config = ConfigState::default();
        let mut ambiente_activo = Ambiente::Pruebas;
        if let Ok(Some(emisor)) = db.obtener_emisor() {
            ambiente_activo = emisor.ambiente;
            config.cargar_emisor(&emisor);
        }
        let puntos = db.listar_puntos_emision().unwrap_or_default();
        if let Some(p) = puntos.first() {
            config.establecimiento = p.establecimiento.clone();
            config.punto_emision = p.punto_emision.clone();
            config.siguiente_secuencial = p.siguiente_secuencial.to_string();
            config.siguiente_sec_nc = p.siguiente_secuencial_nc.to_string();
            config.siguiente_sec_ret = p.siguiente_secuencial_ret.to_string();
        }
        config.puntos_emision = puntos.clone();
        if let Ok(Some(smtp)) = db.obtener_smtp() {
            config.cargar_smtp(&smtp);
        }
        if let Ok(Some(pass)) = secretos.obtener(SECRETO_P12_PASSWORD) {
            config.p12_password = pass.clone();
            if !config.p12_path.is_empty()
                && let Ok(info) = inspeccionar_p12(&config.p12_path, &pass)
            {
                config.info_certificado = Some(info);
            }
        }
        if let Ok(Some(pass)) = secretos.obtener(SECRETO_SMTP_PASSWORD) {
            config.smtp_password = pass;
        }

        let mut emitir = EmitirState::nuevo(&clientes_combo, &productos_combo);
        emitir.recargar_puntos(&puntos);
        emitir.establecimiento = config.establecimiento.clone();
        emitir.punto_emision = config.punto_emision.clone();

        let vista_inicial = if db.obtener_emisor().ok().flatten().is_none() {
            Vista::Configuracion
        } else {
            Vista::Emitir
        };

        let mut catalogos = CatalogosState::default();
        catalogos.clientes = clientes;
        catalogos.total_clientes = total_clientes;
        catalogos.productos = productos;
        catalogos.total_productos = total_productos;

        let mut historial = HistorialState::default();
        historial.facturas = facturas;
        historial.total_registros = total_facturas;

        let modo_oscuro = db
            .obtener_preferencia("tema_oscuro")
            .ok()
            .flatten()
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));

        let estado_global = if vista_inicial == Vista::Configuracion {
            "Configura los datos de tu RUC y certificado .p12 para comenzar a emitir.".to_string()
        } else {
            format!("Listo • Base SQLite: {}", db.rutas.db_path().display())
        };

        Self {
            services,
            vista_actual: vista_inicial,
            ambiente_activo,
            modo_oscuro,
            estado_global,
            emitir,
            historial,
            catalogos,
            config,
        }
    }

    pub fn theme(&self) -> Theme {
        app_theme(self.modo_oscuro)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        keyboard::listen().map(Message::AtajoTeclado)
    }

    fn recargar_catalogos(&mut self) {
        let (clientes_combo, _) = self
            .services
            .db
            .buscar_clientes_paginado("", 500, 0)
            .unwrap_or_default();
        let (productos_combo, _) = self
            .services
            .db
            .buscar_productos_paginado("", 500, 0)
            .unwrap_or_default();
        self.emitir.recargar_combos(&clientes_combo, &productos_combo);

        let (clientes, total_clientes) = self
            .services
            .db
            .buscar_clientes_paginado(
                &self.catalogos.filtro_clientes,
                POR_PAGINA_CATALOGO,
                self.catalogos.pagina_clientes * POR_PAGINA_CATALOGO,
            )
            .unwrap_or_default();
        let (productos, total_productos) = self
            .services
            .db
            .buscar_productos_paginado(
                &self.catalogos.filtro_productos,
                POR_PAGINA_CATALOGO,
                self.catalogos.pagina_productos * POR_PAGINA_CATALOGO,
            )
            .unwrap_or_default();
        self.catalogos.clientes = clientes;
        self.catalogos.total_clientes = total_clientes;
        self.catalogos.productos = productos;
        self.catalogos.total_productos = total_productos;
    }

    fn recargar_historial(&mut self) {
        let (facturas, total) = self
            .services
            .db
            .buscar_facturas_paginado(&FiltroFacturas {
                texto: Some(self.historial.filtro_texto.clone()),
                tipo_comprobante: self.historial.filtro_tipo.to_tipo(),
                estado: self.historial.filtro_estado.to_estado(),
                limite: Some(POR_PAGINA_HISTORIAL),
                offset: Some(self.historial.pagina * POR_PAGINA_HISTORIAL),
                ..Default::default()
            })
            .unwrap_or_default();
        self.historial.facturas = facturas;
        self.historial.total_registros = total;
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::CambiarVista(v) => {
                self.vista_actual = v;
                if v == Vista::Historial {
                    self.recargar_historial();
                } else if v == Vista::Catalogos {
                    self.recargar_catalogos();
                }
                Task::none()
            }
            Message::AlternarTema => {
                self.modo_oscuro = !self.modo_oscuro;
                let valor = if self.modo_oscuro { "1" } else { "0" };
                let _ = self.services.db.guardar_preferencia("tema_oscuro", valor);
                self.estado_global = if self.modo_oscuro {
                    "Modo oscuro activado.".to_string()
                } else {
                    "Modo claro activado.".to_string()
                };
                Task::none()
            }
            Message::AtajoTeclado(ev) => {
                if let keyboard::Event::KeyPressed {
                    key,
                    modifiers,
                    ..
                } = ev
                    && modifiers.command()
                {
                    if matches!(key, Key::Named(keyboard::key::Named::Enter))
                        && self.vista_actual == Vista::Emitir
                        && !self.emitir.emitiendo
                    {
                        return self.update(Message::Emitir(EmitirMessage::EmitirFactura));
                    }
                    if let Key::Character(c) = &key
                        && c.eq_ignore_ascii_case("d")
                    {
                        return self.update(Message::AlternarTema);
                    }
                }
                Task::none()
            }
            Message::Emitir(msg) => self.handle_emitir(msg),
            Message::Historial(msg) => self.handle_historial(msg),
            Message::Catalogos(msg) => self.handle_catalogos(msg),
            Message::Config(msg) => self.handle_config(msg),
            Message::EmisionTerminada(res) => {
                self.emitir.emitiendo = false;
                match res {
                    Ok(r) => {
                        self.estado_global =
                            format!("Factura {} -> {}", r.numero_factura, r.estado.as_str());
                        self.emitir.ultimo_resultado = Some(r);
                        self.recargar_catalogos();
                        self.recargar_historial();
                    }
                    Err(e) => {
                        self.emitir.error_validacion = Some(e.clone());
                        self.estado_global = format!("Error al emitir: {e}");
                        self.recargar_historial();
                    }
                }
                Task::none()
            }
            Message::EnvioSriTerminado(res) => {
                self.historial.clave_ocupada = None;
                match res {
                    Ok(r) => {
                        self.estado_global =
                            format!("Envío SRI {}: {}", r.numero_factura, r.estado.as_str());
                        self.recargar_historial();
                    }
                    Err(e) => {
                        self.estado_global = format!("Error al enviar al SRI: {e}");
                        self.recargar_historial();
                    }
                }
                Task::none()
            }
            Message::ReconsultaTerminada(res) => {
                self.historial.clave_ocupada = None;
                match res {
                    Ok(r) => {
                        self.estado_global =
                            format!("Reconsulta {}: {}", r.numero_factura, r.estado.as_str());
                        self.recargar_historial();
                    }
                    Err(e) => {
                        self.estado_global = format!("Error al reconsultar: {e}");
                    }
                }
                Task::none()
            }
            Message::RideGeneradoParaAbrir(res) => {
                self.historial.clave_ocupada = None;
                match res {
                    Ok(path) => {
                        if let Err(e) = abrir_pdf_en_visor(&path) {
                            self.estado_global = format!("Error al abrir PDF: {e}");
                        } else {
                            self.estado_global = format!("RIDE PDF abierto: {}", path.display());
                        }
                        self.recargar_historial();
                    }
                    Err(e) => {
                        self.estado_global = format!("No se pudo generar RIDE: {e}");
                    }
                }
                Task::none()
            }
            Message::P12Verificado(res) => {
                match res {
                    Ok((info, persisted)) => {
                        self.config.info_certificado = Some(info);
                        self.config.mensaje_ok = Some(if persisted {
                            "Certificado verificado y clave guardada en el keyring del sistema."
                                .to_string()
                        } else {
                            "Certificado verificado (clave guardada en memoria para esta sesión)."
                                .to_string()
                        });
                    }
                    Err(e) => {
                        self.config.info_certificado = None;
                        self.config.mensaje_error = Some(e);
                    }
                }
                Task::none()
            }
            Message::ReenvioTerminado(res) => {
                self.historial.clave_ocupada = None;
                match res {
                    Ok(()) => {
                        self.estado_global = "Correo reenviado correctamente.".to_string();
                        self.recargar_historial();
                    }
                    Err(e) => {
                        self.estado_global = format!("Error al reenviar correo: {e}");
                    }
                }
                Task::none()
            }
            Message::PruebaSmtpTerminada(res) => {
                self.config.probando_smtp = false;
                match res {
                    Ok(true) => {
                        self.config.mensaje_ok =
                            Some("Conexión SMTP verificada correctamente.".to_string());
                    }
                    Ok(false) => {
                        self.config.mensaje_error =
                            Some("El servidor SMTP rechazó la prueba de conexión.".to_string());
                    }
                    Err(e) => {
                        self.config.mensaje_error = Some(format!("Error SMTP: {e}"));
                    }
                }
                Task::none()
            }
            Message::ClientesCsvImportado(Some(res)) => {
                match res {
                    Ok(r) => {
                        self.recargar_catalogos();
                        self.estado_global = if r.omitidos > 0 {
                            format!(
                                "Clientes importados desde CSV: {} (omitidos: {})",
                                r.importados, r.omitidos
                            )
                        } else {
                            format!("Clientes importados desde CSV: {}", r.importados)
                        };
                    }
                    Err(e) => {
                        self.estado_global = format!("Error importando clientes CSV: {e}");
                    }
                }
                Task::none()
            }
            Message::ProductosCsvImportado(Some(res)) => {
                match res {
                    Ok(r) => {
                        self.recargar_catalogos();
                        self.estado_global = if r.omitidos > 0 {
                            format!(
                                "Productos importados desde CSV: {} (omitidos: {})",
                                r.importados, r.omitidos
                            )
                        } else {
                            format!("Productos importados desde CSV: {}", r.importados)
                        };
                    }
                    Err(e) => {
                        self.estado_global = format!("Error importando productos CSV: {e}");
                    }
                }
                Task::none()
            }
            Message::CsvExportado(res) => {
                match res {
                    Ok(msg) => self.estado_global = msg,
                    Err(e) => self.estado_global = format!("Error exportando CSV: {e}"),
                }
                Task::none()
            }
            Message::ClientesCsvImportado(None)
            | Message::ProductosCsvImportado(None)
            | Message::NoOp => Task::none(),
        }
    }

    fn handle_emitir(&mut self, msg: EmitirMessage) -> Task<Message> {
        match msg {
            EmitirMessage::EmitirFactura => match self.emitir.construir_solicitud_comprobante() {
                Ok(solicitud) => {
                    self.emitir.emitiendo = true;
                    self.emitir.error_validacion = None;
                    self.estado_global = "Firmando comprobante y comunicando con SRI...".to_string();
                    let services = self.services.clone();
                    Task::perform(
                        async move {
                            services
                                .emitir_comprobante(solicitud)
                                .await
                                .map_err(|e| e.to_string())
                        },
                        Message::EmisionTerminada,
                    )
                }
                Err(err) => {
                    self.emitir.error_validacion = Some(err);
                    Task::none()
                }
            },
            EmitirMessage::AbrirRideResultado(path) => {
                if let Err(e) = abrir_pdf_en_visor(std::path::Path::new(&path)) {
                    self.estado_global = format!("No se pudo abrir el PDF: {e}");
                }
                Task::none()
            }
            EmitirMessage::CopiarClaveResultado(clave) => {
                self.estado_global = "Clave de acceso copiada al portapapeles.".to_string();
                iced::clipboard::write(clave)
            }
            otro => {
                update_emitir(&mut self.emitir, otro);
                Task::none()
            }
        }
    }

    fn handle_historial(&mut self, msg: HistorialMessage) -> Task<Message> {
        match msg {
            HistorialMessage::FiltroTextoChanged(v) => {
                self.historial.filtro_texto = v;
                self.historial.pagina = 0;
                self.recargar_historial();
                Task::none()
            }
            HistorialMessage::FiltroTipoChanged(tipo) => {
                self.historial.filtro_tipo = tipo;
                self.historial.pagina = 0;
                self.recargar_historial();
                Task::none()
            }
            HistorialMessage::FiltroEstadoChanged(est) => {
                self.historial.filtro_estado = est;
                self.historial.pagina = 0;
                self.recargar_historial();
                Task::none()
            }
            HistorialMessage::PaginaAnterior => {
                self.historial.pagina = self.historial.pagina.saturating_sub(1);
                self.recargar_historial();
                Task::none()
            }
            HistorialMessage::PaginaSiguiente => {
                self.historial.pagina += 1;
                self.recargar_historial();
                Task::none()
            }
            HistorialMessage::Refrescar => {
                self.recargar_historial();
                self.estado_global = "Historial actualizado.".to_string();
                Task::none()
            }
            HistorialMessage::AbrirRide(clave) => {
                self.historial.clave_ocupada = Some(clave.clone());
                self.estado_global = "Generando RIDE PDF...".to_string();
                let services = self.services.clone();
                Task::perform(
                    async move {
                        services
                            .generar_ride(clave)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::RideGeneradoParaAbrir,
                )
            }
            HistorialMessage::CopiarClave(clave) => {
                self.estado_global = "Clave de acceso copiada al portapapeles.".to_string();
                iced::clipboard::write(clave)
            }
            HistorialMessage::ReenviarSri(clave) => {
                self.historial.clave_ocupada = Some(clave.clone());
                self.estado_global = "Enviando comprobante firmado al SRI...".to_string();
                let services = self.services.clone();
                Task::perform(
                    async move {
                        services
                            .reenviar_factura_sri(clave)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::EnvioSriTerminado,
                )
            }
            HistorialMessage::ReconsultarSri(clave) => {
                self.historial.clave_ocupada = Some(clave.clone());
                self.estado_global = "Consultando autorización en SRI...".to_string();
                let services = self.services.clone();
                Task::perform(
                    async move {
                        services
                            .reconsultar_autorizacion(clave)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::ReconsultaTerminada,
                )
            }
            HistorialMessage::DuplicarFactura(clave) => {
                match cargar_detalles_para_duplicar(&self.services.db, &clave) {
                    Ok((reg, detalles, dir, correo)) => {
                        self.emitir.cargar_desde_duplicado(&reg, detalles, dir, correo);
                        self.vista_actual = Vista::Emitir;
                        self.estado_global = format!(
                            "Factura {}-{}-{} duplicada como borrador.",
                            reg.establecimiento, reg.punto_emision, reg.secuencial
                        );
                    }
                    Err(e) => self.estado_global = format!("Error al duplicar: {e}"),
                }
                Task::none()
            }
            HistorialMessage::ReenviarCorreo(clave) => {
                self.historial.clave_ocupada = Some(clave.clone());
                self.estado_global = "Enviando correo SMTP al cliente...".to_string();
                let services = self.services.clone();
                Task::perform(
                    async move {
                        services
                            .reenviar_email(clave, None)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::ReenvioTerminado,
                )
            }
        }
    }

    fn handle_catalogos(&mut self, msg: CatalogosMessage) -> Task<Message> {
        match msg {
            CatalogosMessage::GuardarCliente => match self.catalogos.construir_cliente() {
                Ok(c) => match self.services.db.guardar_cliente(&c) {
                    Ok(_) => {
                        self.catalogos.limpiar_cliente();
                        self.recargar_catalogos();
                        self.estado_global = "Cliente guardado en SQLite.".to_string();
                    }
                    Err(e) => self.catalogos.error_form = Some(e.to_string()),
                },
                Err(e) => self.catalogos.error_form = Some(e),
            },
            CatalogosMessage::EliminarCliente(id) => {
                if let Err(e) = self.services.db.eliminar_cliente(id) {
                    self.catalogos.error_form = Some(e.to_string());
                } else {
                    self.recargar_catalogos();
                    self.estado_global = "Cliente eliminado.".to_string();
                }
            }
            CatalogosMessage::GuardarProducto => match self.catalogos.construir_producto() {
                Ok(p) => match self.services.db.guardar_producto(&p) {
                    Ok(_) => {
                        self.catalogos.limpiar_producto();
                        self.recargar_catalogos();
                        self.estado_global = "Producto guardado en SQLite.".to_string();
                    }
                    Err(e) => self.catalogos.error_form = Some(e.to_string()),
                },
                Err(e) => self.catalogos.error_form = Some(e),
            },
            CatalogosMessage::EliminarProducto(id) => {
                if let Err(e) = self.services.db.eliminar_producto(id) {
                    self.catalogos.error_form = Some(e.to_string());
                } else {
                    self.recargar_catalogos();
                    self.estado_global = "Producto eliminado.".to_string();
                }
            }
            CatalogosMessage::ExportarClientesCsv => {
                let csv = match exportar_clientes_csv(&self.catalogos.clientes) {
                    Ok(c) => c,
                    Err(e) => {
                        self.estado_global = format!("Error exportando CSV: {e}");
                        return Task::none();
                    }
                };
                return Task::perform(
                    async move {
                        let file = rfd::AsyncFileDialog::new()
                            .set_file_name("clientes.csv")
                            .add_filter("CSV", &["csv"])
                            .save_file()
                            .await;
                        match file {
                            Some(f) => f
                                .write(csv.as_bytes())
                                .await
                                .map(|_| "Clientes exportados a CSV.".to_string())
                                .map_err(|e| e.to_string()),
                            None => Ok("Exportación cancelada.".to_string()),
                        }
                    },
                    Message::CsvExportado,
                );
            }
            CatalogosMessage::ImportarClientesCsv => {
                let services = self.services.clone();
                return Task::perform(
                    async move {
                        let file = rfd::AsyncFileDialog::new()
                            .add_filter("CSV", &["csv"])
                            .pick_file()
                            .await?;
                        Some(
                            services
                                .importar_clientes_csv_archivo(file.path().to_path_buf())
                                .await
                                .map_err(|e| e.to_string()),
                        )
                    },
                    Message::ClientesCsvImportado,
                );
            }
            CatalogosMessage::ExportarProductosCsv => {
                let csv = match exportar_productos_csv(&self.catalogos.productos) {
                    Ok(c) => c,
                    Err(e) => {
                        self.estado_global = format!("Error exportando CSV: {e}");
                        return Task::none();
                    }
                };
                return Task::perform(
                    async move {
                        let file = rfd::AsyncFileDialog::new()
                            .set_file_name("productos.csv")
                            .add_filter("CSV", &["csv"])
                            .save_file()
                            .await;
                        match file {
                            Some(f) => f
                                .write(csv.as_bytes())
                                .await
                                .map(|_| "Productos exportados a CSV.".to_string())
                                .map_err(|e| e.to_string()),
                            None => Ok("Exportación cancelada.".to_string()),
                        }
                    },
                    Message::CsvExportado,
                );
            }
            CatalogosMessage::ImportarProductosCsv => {
                let services = self.services.clone();
                return Task::perform(
                    async move {
                        let file = rfd::AsyncFileDialog::new()
                            .add_filter("CSV", &["csv"])
                            .pick_file()
                            .await?;
                        Some(
                            services
                                .importar_productos_csv_archivo(file.path().to_path_buf())
                                .await
                                .map_err(|e| e.to_string()),
                        )
                    },
                    Message::ProductosCsvImportado,
                );
            }
            CatalogosMessage::BuscarClientesChanged(v) => {
                self.catalogos.filtro_clientes = v;
                self.catalogos.pagina_clientes = 0;
                self.recargar_catalogos();
            }
            CatalogosMessage::PaginaClientesAnterior => {
                self.catalogos.pagina_clientes = self.catalogos.pagina_clientes.saturating_sub(1);
                self.recargar_catalogos();
            }
            CatalogosMessage::PaginaClientesSiguiente => {
                self.catalogos.pagina_clientes += 1;
                self.recargar_catalogos();
            }
            CatalogosMessage::BuscarProductosChanged(v) => {
                self.catalogos.filtro_productos = v;
                self.catalogos.pagina_productos = 0;
                self.recargar_catalogos();
            }
            CatalogosMessage::PaginaProductosAnterior => {
                self.catalogos.pagina_productos = self.catalogos.pagina_productos.saturating_sub(1);
                self.recargar_catalogos();
            }
            CatalogosMessage::PaginaProductosSiguiente => {
                self.catalogos.pagina_productos += 1;
                self.recargar_catalogos();
            }
            otro => update_catalogos_local(&mut self.catalogos, otro),
        }
        Task::none()
    }

    fn handle_config(&mut self, msg: ConfigMessage) -> Task<Message> {
        match msg {
            ConfigMessage::SeleccionarLogo => {
                return Task::perform(
                    async {
                        let f = rfd::AsyncFileDialog::new()
                            .add_filter("Imagen", &["png", "jpg", "jpeg"])
                            .pick_file()
                            .await;
                        f.map(|h| h.path().to_string_lossy().to_string())
                    },
                    |p| Message::Config(ConfigMessage::LogoElegido(p)),
                );
            }
            ConfigMessage::SeleccionarP12 => {
                return Task::perform(
                    async {
                        let f = rfd::AsyncFileDialog::new()
                            .add_filter("Certificado PKCS#12", &["p12", "pfx"])
                            .pick_file()
                            .await;
                        f.map(|h| h.path().to_string_lossy().to_string())
                    },
                    |p| Message::Config(ConfigMessage::P12Elegido(p)),
                );
            }
            ConfigMessage::VerificarYGuardarP12 => {
                if self.config.p12_path.trim().is_empty() {
                    self.config.mensaje_error =
                        Some("Selecciona primero el archivo .p12.".to_string());
                    return Task::none();
                }
                let services = self.services.clone();
                let path = self.config.p12_path.trim().to_string();
                let pass = self.config.p12_password.clone();
                Task::perform(
                    async move {
                        services
                            .verificar_y_guardar_p12(path, pass)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::P12Verificado,
                )
            }
            ConfigMessage::GuardarEmisor => match self.config.construir_emisor() {
                Ok(emisor) => {
                    let estab = self.config.establecimiento.trim().to_string();
                    let pto = self.config.punto_emision.trim().to_string();
                    let seq = self
                        .config
                        .siguiente_secuencial
                        .trim()
                        .parse::<u32>()
                        .unwrap_or(1);
                    let seq_nc = self
                        .config
                        .siguiente_sec_nc
                        .trim()
                        .parse::<u32>()
                        .unwrap_or(1);
                    let seq_ret = self
                        .config
                        .siguiente_sec_ret
                        .trim()
                        .parse::<u32>()
                        .unwrap_or(1);
                    if estab.len() != 3 || pto.len() != 3 {
                        self.config.mensaje_error = Some(
                            "Establecimiento y punto de emisión deben tener 3 dígitos.".to_string(),
                        );
                        return Task::none();
                    }
                    if let Err(e) = self.services.db.guardar_emisor(&emisor) {
                        self.config.mensaje_error = Some(e.to_string());
                    } else if let Err(e) = self.services.db.guardar_punto_emision_completo(
                        &estab,
                        &pto,
                        seq,
                        seq_nc,
                        seq_ret,
                    ) {
                        self.config.mensaje_error = Some(e.to_string());
                    } else {
                        self.ambiente_activo = emisor.ambiente;
                        self.emitir.establecimiento = estab;
                        self.emitir.punto_emision = pto;
                        let puntos = self.services.db.listar_puntos_emision().unwrap_or_default();
                        self.config.puntos_emision = puntos.clone();
                        self.emitir.recargar_puntos(&puntos);
                        self.config.mensaje_ok =
                            Some("Configuración del emisor guardada.".to_string());
                        self.estado_global = "Datos del emisor actualizados.".to_string();
                    }
                    Task::none()
                }
                Err(e) => {
                    self.config.mensaje_error = Some(e);
                    Task::none()
                }
            },
            ConfigMessage::GuardarSmtp => match self.config.construir_smtp() {
                Ok(smtp) => {
                    if let Err(e) = self.services.db.guardar_smtp(&smtp) {
                        self.config.mensaje_error = Some(e.to_string());
                    } else {
                        let _ = self
                            .services
                            .secretos
                            .guardar(SECRETO_SMTP_PASSWORD, &self.config.smtp_password);
                        self.config.mensaje_ok = Some("Configuración SMTP guardada.".to_string());
                    }
                    Task::none()
                }
                Err(e) => {
                    self.config.mensaje_error = Some(e);
                    Task::none()
                }
            },
            ConfigMessage::ProbarSmtp => match self.config.construir_smtp() {
                Ok(smtp) => {
                    self.config.probando_smtp = true;
                    let pass = self.config.smtp_password.clone();
                    Task::perform(
                        async move {
                            probar_conexion_smtp(&smtp, &pass)
                                .await
                                .map_err(|e| e.to_string())
                        },
                        Message::PruebaSmtpTerminada,
                    )
                }
                Err(e) => {
                    self.config.mensaje_error = Some(e);
                    Task::none()
                }
            },
            otro => {
                update_config_local(&mut self.config, otro);
                Task::none()
            }
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let emisor_resumen = if self.config.ruc.trim().is_empty() {
            "Sin configurar".to_string()
        } else {
            format!(
                "{}\nRUC {}",
                self.config.razon_social, self.config.ruc
            )
        };

        let sidebar = container(
            column![
                column![
                    text("Facturador SRI").size(20).color(color_blanco()),
                    text("Comprobantes Electrónicos v2.1.0")
                        .size(11)
                        .color(iced::Color::from_rgb8(148, 163, 184)),
                ]
                .spacing(3),
                container(text(emisor_resumen).size(12))
                    .padding(10)
                    .style(sidebar_emisor_box_style)
                    .width(Length::Fill),
                column![
                    nav_btn("Emitir Factura", None, Vista::Emitir, self.vista_actual),
                    nav_btn(
                        "Historial",
                        Some(self.historial.total_registros.max(self.historial.facturas.len())),
                        Vista::Historial,
                        self.vista_actual
                    ),
                    nav_btn(
                        "Catálogos",
                        Some(
                            self.catalogos.total_clientes.max(self.catalogos.clientes.len())
                                + self.catalogos.total_productos.max(self.catalogos.productos.len()),
                        ),
                        Vista::Catalogos,
                        self.vista_actual
                    ),
                    nav_btn(
                        "Configuración",
                        None,
                        Vista::Configuracion,
                        self.vista_actual
                    ),
                ]
                .spacing(6),
                space::vertical(),
                button(
                    row![
                        text(if self.modo_oscuro {
                            "Cambiar a Modo Claro"
                        } else {
                            "Cambiar a Modo Oscuro"
                        })
                        .size(12),
                        space::horizontal(),
                        text("Ctrl+D").size(10),
                    ]
                    .align_y(Alignment::Center),
                )
                .padding([8, 12])
                .width(Length::Fill)
                .style(sidebar_theme_btn_style)
                .on_press(Message::AlternarTema),
                container(
                    column![
                        text("AMBIENTE ACTIVO").size(10),
                        text(match self.ambiente_activo {
                            Ambiente::Pruebas => "MODO PRUEBAS (celcer)",
                            Ambiente::Produccion => "PRODUCCIÓN (cel)",
                        })
                        .size(12),
                    ]
                    .spacing(2),
                )
                .padding(10)
                .style(banner_ambiente_style(self.ambiente_activo))
                .width(Length::Fill),
            ]
            .spacing(12),
        )
        .padding(16)
        .width(Length::Fixed(240.0))
        .height(Length::Fill)
        .style(sidebar_style);

        let (titulo_pagina, subtitulo_pagina) = match self.vista_actual {
            Vista::Emitir => (
                "Emitir Factura Electrónica",
                "Completa el comprador, añade líneas y firma con un clic (Ctrl+Enter).",
            ),
            Vista::Historial => (
                "Historial de Comprobantes",
                "Consulta estados, descarga RIDE PDF, reintenta autorizaciones o reenvía correos.",
            ),
            Vista::Catalogos => (
                "Catálogos Locales",
                "Administra tus clientes frecuentes y productos/servicios con soporte CSV.",
            ),
            Vista::Configuracion => (
                "Configuración del Sistema",
                "Datos del contribuyente, secuenciales, certificado .p12 y servidor SMTP.",
            ),
        };

        let topbar = container(
            row![
                column![
                    text(titulo_pagina).size(20),
                    text(subtitulo_pagina).size(12).style(text_muted_style),
                ]
                .spacing(2),
                space::horizontal(),
                container(
                    text(format!(
                        "Serie {}-{}",
                        self.emitir.establecimiento, self.emitir.punto_emision
                    ))
                    .size(12),
                )
                .padding([5, 12])
                .style(banner_ambiente_style(self.ambiente_activo)),
            ]
            .align_y(Alignment::Center),
        )
        .padding([14, 24])
        .style(topbar_style)
        .width(Length::Fill);

        let contenido: Element<'_, Message> = match self.vista_actual {
            Vista::Emitir => view_emitir(&self.emitir).map(Message::Emitir),
            Vista::Historial => view_historial(&self.historial).map(Message::Historial),
            Vista::Catalogos => view_catalogos(&self.catalogos).map(Message::Catalogos),
            Vista::Configuracion => view_config(&self.config).map(Message::Config),
        };

        let footer = container(text(&self.estado_global).size(12))
            .padding([7, 24])
            .style(footer_style)
            .width(Length::Fill);

        let workspace = column![
            topbar,
            container(contenido)
                .padding([18, 24])
                .width(Length::Fill)
                .height(Length::Fill),
            footer,
        ]
        .width(Length::Fill)
        .height(Length::Fill);

        row![sidebar, workspace]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

fn nav_btn<'a>(
    label: &'a str,
    badge: Option<usize>,
    target: Vista,
    actual: Vista,
) -> Element<'a, Message> {
    let activo = target == actual;
    let contenido: Element<'a, Message> = match badge {
        Some(n) => row![
            text(label).size(14),
            space::horizontal(),
            text(n.to_string()).size(12),
        ]
        .align_y(Alignment::Center)
        .into(),
        None => text(label).size(14).into(),
    };

    button(contenido)
        .padding([10, 12])
        .width(Length::Fill)
        .style(sidebar_nav_button_style(activo))
        .on_press(Message::CambiarVista(target))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{DetalleFactura, TarifaIva, TipoComprobante, TipoIdentificacion};
    use crate::sri::clave_acceso::{DatosClaveAcceso, generar_clave_acceso};
    use crate::sri::xml::generar_xml_factura;
    use crate::storage::files::RutasApp;
    use crate::storage::models::{ConfigEmisor, ConfigSmtp, EstadoFactura, FacturaRegistro};
    use chrono::NaiveDate;
    use rust_decimal::Decimal;
    use openssl::asn1::{Asn1Integer, Asn1Time};
    use openssl::bn::BigNum;
    use openssl::hash::MessageDigest;
    use openssl::pkcs12::Pkcs12;
    use openssl::pkey::PKey;
    use openssl::rsa::Rsa;
    use openssl::x509::{X509, X509NameBuilder};

    fn temp_dir(nombre: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "facturador_ui_test_{nombre}_{}_{}",
            std::process::id(),
            chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn crear_p12(path: &std::path::Path, password: &str) {
        let rsa = Rsa::generate(2048).unwrap();
        let pkey = PKey::from_rsa(rsa).unwrap();
        let mut nb = X509NameBuilder::new().unwrap();
        nb.append_entry_by_text("C", "EC").unwrap();
        nb.append_entry_by_text("O", "UI TEST").unwrap();
        nb.append_entry_by_text("CN", "UI USER").unwrap();
        let name = nb.build();
        let mut b = X509::builder().unwrap();
        b.set_version(2).unwrap();
        let serial = Asn1Integer::from_bn(&BigNum::from_u32(777).unwrap()).unwrap();
        b.set_serial_number(&serial).unwrap();
        b.set_subject_name(&name).unwrap();
        b.set_issuer_name(&name).unwrap();
        b.set_pubkey(&pkey).unwrap();
        b.set_not_before(&Asn1Time::days_from_now(0).unwrap()).unwrap();
        b.set_not_after(&Asn1Time::days_from_now(365).unwrap()).unwrap();
        b.sign(&pkey, MessageDigest::sha256()).unwrap();
        let cert = b.build();
        let p12 = Pkcs12::builder()
            .name("test")
            .pkey(&pkey)
            .cert(&cert)
            .build2(password)
            .unwrap();
        std::fs::write(path, p12.to_der().unwrap()).unwrap();
    }

    #[test]
    fn cubre_inicializacion_vistas_atajos_y_flujos_facturador_app() {
        let dir = temp_dir("app");
        let rutas = RutasApp::en_directorio(&dir).unwrap();
        let db = Arc::new(SqliteStorage::abrir(rutas).unwrap());
        let secretos = Arc::new(AlmacenSecretos::solo_en_memoria());

        // 1. App sin configurar -> inicia en Vista::Configuracion
        let app_vacia = FacturadorApp::con_dependencias(Arc::clone(&db), Arc::clone(&secretos));
        assert_eq!(app_vacia.vista_actual, Vista::Configuracion);
        let _ = app_vacia.theme();
        let _ = app_vacia.subscription();
        let _ = app_vacia.view();

        // 2. Configurar emisor, p12, smtp, preferencia y factura previa, luego reabrir
        let p12_path = dir.join("test.p12");
        crear_p12(&p12_path, "secret");
        db.guardar_preferencia("tema_oscuro", "1").unwrap();
        db.guardar_emisor(&ConfigEmisor {
            ruc: "1790016919001".to_string(),
            razon_social: "EMISOR UI S.A.".to_string(),
            nombre_comercial: Some("UI".to_string()),
            dir_matriz: "Quito".to_string(),
            dir_establecimiento: "Quito".to_string(),
            obligado_contabilidad: true,
            contribuyente_especial: None,
            contribuyente_rimpe: None,
            agente_retencion: None,
            logo_path: None,
            p12_path: Some(p12_path.to_string_lossy().to_string()),
            ambiente: Ambiente::Produccion,
        })
        .unwrap();
        db.guardar_smtp(&ConfigSmtp {
            host: "smtp.ejemplo.ec".to_string(),
            port: 587,
            usuario: "u@ejemplo.ec".to_string(),
            remitente_nombre: "UI".to_string(),
            remitente_correo: "u@ejemplo.ec".to_string(),
            usar_tls: true,
            habilitado: true,
        })
        .unwrap();
        secretos.guardar(SECRETO_P12_PASSWORD, "secret").unwrap();
        secretos.guardar(SECRETO_SMTP_PASSWORD, "smtppw").unwrap();

        let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        let clave = generar_clave_acceso(&DatosClaveAcceso {
            fecha_emision: fecha,
            codigo_documento: "01".to_string(),
            ruc_emisor: "1790016919001".to_string(),
            ambiente: Ambiente::Produccion,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: 1,
            codigo_numerico: "12345678".to_string(),
        })
        .unwrap();
        let xml_str = generar_xml_factura(&crate::domain::FacturaBorrador {
            ambiente: Ambiente::Produccion,
            razon_social_emisor: "EMISOR UI S.A.".to_string(),
            nombre_comercial_emisor: None,
            ruc_emisor: "1790016919001".to_string(),
            clave_acceso: clave.clone(),
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000001".to_string(),
            dir_matriz: "Quito".to_string(),
            dir_establecimiento: "Quito".to_string(),
            contribuyente_especial: None,
            obligado_contabilidad: true,
            contribuyente_rimpe: None,
            agente_retencion: None,
            fecha_emision: fecha,
            tipo_identificacion_comprador: TipoIdentificacion::ConsumidorFinal,
            razon_social_comprador: "CONSUMIDOR FINAL".to_string(),
            identificacion_comprador: "9999999999999".to_string(),
            direccion_comprador: None,
            correo_comprador: None,
            propina: Decimal::ZERO,
            formas_pago: vec![],
            detalles: vec![DetalleFactura {
                codigo_principal: "P1".to_string(),
                codigo_auxiliar: None,
                descripcion: "Item".to_string(),
                cantidad: Decimal::ONE,
                precio_unitario: Decimal::TEN,
                descuento: Decimal::ZERO,
                tarifa_iva: TarifaIva::Quince,
            }],
            info_adicional: vec![],
        })
        .unwrap();
        let xml_path = db
            .rutas
            .guardar_xml_firmado(Ambiente::Produccion, fecha, &clave, &xml_str)
            .unwrap();
        db.crear_factura(&FacturaRegistro {
            id: None,
            tipo_comprobante: TipoComprobante::Factura,
            clave_acceso: clave.clone(),
            ambiente: Ambiente::Produccion,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000001".to_string(),
            fecha_emision: fecha,
            cliente_id: None,
            cliente_identificacion: "9999999999999".to_string(),
            cliente_razon_social: "CONSUMIDOR FINAL".to_string(),
            total_sin_impuestos: Decimal::TEN,
            total_descuento: Decimal::ZERO,
            total_iva: Decimal::new(150, 2),
            importe_total: Decimal::new(1150, 2),
            estado: EstadoFactura::Recibida,
            numero_autorizacion: None,
            fecha_autorizacion: None,
            mensajes_sri: vec![],
            xml_sin_firmar_path: None,
            xml_firmado_path: Some(xml_path.to_string_lossy().to_string()),
            xml_autorizado_path: None,
            ride_pdf_path: None,
            correo_enviado: false,
            snapshot_json: None,
        })
        .unwrap();

        let mut app = FacturadorApp::con_dependencias(Arc::clone(&db), Arc::clone(&secretos));
        assert_eq!(app.vista_actual, Vista::Emitir);
        assert!(app.modo_oscuro);
        assert!(app.config.info_certificado.is_some());

        // Vistas y tema
        for vista in [
            Vista::Emitir,
            Vista::Historial,
            Vista::Catalogos,
            Vista::Configuracion,
        ] {
            let _ = app.update(Message::CambiarVista(vista));
            let _ = app.view();
        }
        let _ = app.update(Message::AlternarTema);
        let _ = app.update(Message::AlternarTema);

        // Atajos de teclado
        let _ = app.update(Message::CambiarVista(Vista::Emitir));
        let _ = app.update(Message::AtajoTeclado(keyboard::Event::KeyPressed {
            key: Key::Character("d".into()),
            modified_key: Key::Character("d".into()),
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::KeyD),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::CTRL,
            text: None,
            repeat: false,
        }));
        let _ = app.update(Message::AtajoTeclado(keyboard::Event::KeyPressed {
            key: Key::Named(keyboard::key::Named::Enter),
            modified_key: Key::Named(keyboard::key::Named::Enter),
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Enter),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::CTRL,
            text: None,
            repeat: false,
        }));

        // Resultados asíncronos
        let _ = app.update(Message::EmisionTerminada(Ok(ResultadoFlujoEmision {
            clave_acceso: clave.clone(),
            numero_factura: "001-001-000000001".to_string(),
            estado: EstadoFactura::Autorizado,
            mensajes: vec![],
            ride_pdf_path: None,
            correo_enviado: false,
            nota_correo: None,
        })));
        let _ = app.update(Message::EmisionTerminada(Err("fallo".to_string())));
        let _ = app.update(Message::EnvioSriTerminado(Ok(ResultadoFlujoEmision {
            clave_acceso: clave.clone(),
            numero_factura: "001-001-000000001".to_string(),
            estado: EstadoFactura::Autorizado,
            mensajes: vec![],
            ride_pdf_path: None,
            correo_enviado: false,
            nota_correo: None,
        })));
        let _ = app.update(Message::EnvioSriTerminado(Err("fallo".to_string())));
        let _ = app.update(Message::ReconsultaTerminada(Ok(ResultadoFlujoEmision {
            clave_acceso: clave.clone(),
            numero_factura: "001-001-000000001".to_string(),
            estado: EstadoFactura::Autorizado,
            mensajes: vec![],
            ride_pdf_path: None,
            correo_enviado: false,
            nota_correo: None,
        })));
        let _ = app.update(Message::ReconsultaTerminada(Err("fallo".to_string())));
        let _ = app.update(Message::RideGeneradoParaAbrir(Ok(std::path::PathBuf::from(
            "/tmp/no_existe_ride_ui.pdf",
        ))));
        let _ = app.update(Message::RideGeneradoParaAbrir(Err("fallo ride".to_string())));
        let _ = app.update(Message::P12Verificado(Ok((
            InfoCertificado {
                titular: "CN=UI".to_string(),
                emisor: "CN=CA".to_string(),
                serial_decimal: "1".to_string(),
                valido_desde: "2026".to_string(),
                valido_hasta: "2027".to_string(),
            },
            false,
        ))));
        let _ = app.update(Message::P12Verificado(Err("clave mala".to_string())));
        let _ = app.update(Message::ReenvioTerminado(Ok(())));
        let _ = app.update(Message::ReenvioTerminado(Err("fallo".to_string())));
        let _ = app.update(Message::PruebaSmtpTerminada(Ok(true)));
        let _ = app.update(Message::PruebaSmtpTerminada(Ok(false)));
        let _ = app.update(Message::PruebaSmtpTerminada(Err("fallo".to_string())));

        // CSV importar y exportar (mensajes asíncronos + servicio directo)
        let _ = app.update(Message::ClientesCsvImportado(Some(Ok(
            ResumenImportacionCsv {
                importados: 5,
                omitidos: 1,
            },
        ))));
        let _ = app.update(Message::ClientesCsvImportado(Some(Err("err csv".to_string()))));
        let _ = app.update(Message::ClientesCsvImportado(None));
        let _ = app.update(Message::ProductosCsvImportado(Some(Ok(
            ResumenImportacionCsv {
                importados: 4,
                omitidos: 0,
            },
        ))));
        let _ = app.update(Message::ProductosCsvImportado(Some(Err("err csv".to_string()))));
        let _ = app.update(Message::ProductosCsvImportado(None));
        let _ = app.update(Message::CsvExportado(Ok("OK".to_string())));
        let _ = app.update(Message::CsvExportado(Err("Err".to_string())));
        let _ = app.update(Message::NoOp);

        // Emitir mensajes (error y válido)
        let _ = app.update(Message::Emitir(EmitirMessage::RazonSocialChanged(String::new())));
        let _ = app.update(Message::Emitir(EmitirMessage::EmitirFactura));
        let _ = app.update(Message::Emitir(EmitirMessage::UsarConsumidorFinal));
        let _ = app.update(Message::Emitir(EmitirMessage::LineaDescripcionChanged(
            0,
            "Item válido".to_string(),
        )));
        let _ = app.update(Message::Emitir(EmitirMessage::LineaPrecioChanged(
            0,
            "10.00".to_string(),
        )));
        let _ = app.update(Message::Emitir(EmitirMessage::EmitirFactura));
        let _ = app.update(Message::AtajoTeclado(keyboard::Event::KeyReleased {
            key: Key::Character("d".into()),
            modified_key: Key::Character("d".into()),
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::KeyD),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::NONE,
        }));
        let _ = app.update(Message::Emitir(EmitirMessage::AbrirRideResultado(
            "/tmp/no_existe_ride_ui.pdf".to_string(),
        )));
        let _ = app.update(Message::Emitir(EmitirMessage::CopiarClaveResultado(
            clave.clone(),
        )));

        // Historial mensajes
        let _ = app.update(Message::Historial(HistorialMessage::FiltroTextoChanged(
            "CONSUMIDOR".to_string(),
        )));
        let _ = app.update(Message::Historial(HistorialMessage::FiltroTipoChanged(
            crate::ui::historial::OpcionFiltroTipo::Factura,
        )));
        let _ = app.update(Message::Historial(HistorialMessage::FiltroEstadoChanged(
            crate::ui::historial::OpcionFiltroEstado::Todos,
        )));
        let _ = app.update(Message::Historial(HistorialMessage::PaginaSiguiente));
        let _ = app.update(Message::Historial(HistorialMessage::PaginaAnterior));
        let _ = app.update(Message::Historial(HistorialMessage::Refrescar));
        let _ = app.update(Message::Historial(HistorialMessage::AbrirRide(
            "no-existe".to_string(),
        )));
        let _ = app.update(Message::Historial(HistorialMessage::CopiarClave(
            clave.clone(),
        )));
        let _ = app.update(Message::Historial(HistorialMessage::ReenviarSri(
            clave.clone(),
        )));
        let _ = app.update(Message::Historial(HistorialMessage::ReconsultarSri(
            clave.clone(),
        )));
        let _ = app.update(Message::Historial(HistorialMessage::DuplicarFactura(
            clave.clone(),
        )));
        let _ = app.update(Message::Historial(HistorialMessage::DuplicarFactura(
            "no-existe".to_string(),
        )));
        let _ = app.update(Message::Historial(HistorialMessage::ReenviarCorreo(clave)));

        // Catálogos mensajes
        let _ = app.update(Message::Catalogos(CatalogosMessage::GuardarCliente));
        let _ = app.update(Message::Catalogos(CatalogosMessage::ClienteIdentChanged(
            "1710034065".to_string(),
        )));
        let _ = app.update(Message::Catalogos(CatalogosMessage::ClienteRazonChanged(
            "CLI UI".to_string(),
        )));
        let _ = app.update(Message::Catalogos(CatalogosMessage::GuardarCliente));
        if let Some(id) = app.catalogos.clientes.first().and_then(|c| c.id) {
            let _ = app.update(Message::Catalogos(CatalogosMessage::EliminarCliente(id)));
        }
        let _ = app.update(Message::Catalogos(CatalogosMessage::GuardarProducto));
        let _ = app.update(Message::Catalogos(CatalogosMessage::ProdCodigoChanged(
            "PUI".to_string(),
        )));
        let _ = app.update(Message::Catalogos(CatalogosMessage::ProdDescChanged(
            "Prod UI".to_string(),
        )));
        let _ = app.update(Message::Catalogos(CatalogosMessage::ProdPrecioChanged(
            "20.00".to_string(),
        )));
        let _ = app.update(Message::Catalogos(CatalogosMessage::GuardarProducto));
        if let Some(id) = app.catalogos.productos.first().and_then(|p| p.id) {
            let _ = app.update(Message::Catalogos(CatalogosMessage::EliminarProducto(id)));
        }
        let _ = app.update(Message::Catalogos(CatalogosMessage::ExportarClientesCsv));
        let _ = app.update(Message::Catalogos(CatalogosMessage::ImportarClientesCsv));
        let _ = app.update(Message::Catalogos(CatalogosMessage::ExportarProductosCsv));
        let _ = app.update(Message::Catalogos(CatalogosMessage::ImportarProductosCsv));
        let _ = app.update(Message::Catalogos(CatalogosMessage::BuscarClientesChanged(
            "CLI".to_string(),
        )));
        let _ = app.update(Message::Catalogos(CatalogosMessage::PaginaClientesSiguiente));
        let _ = app.update(Message::Catalogos(CatalogosMessage::PaginaClientesAnterior));
        let _ = app.update(Message::Catalogos(CatalogosMessage::BuscarProductosChanged(
            "Prod".to_string(),
        )));
        let _ = app.update(Message::Catalogos(CatalogosMessage::PaginaProductosSiguiente));
        let _ = app.update(Message::Catalogos(CatalogosMessage::PaginaProductosAnterior));
        let _ = app.update(Message::Catalogos(CatalogosMessage::LimpiarFormCliente));

        // Config mensajes
        let _ = app.update(Message::Config(ConfigMessage::SeleccionarLogo));
        let _ = app.update(Message::Config(ConfigMessage::SeleccionarP12));
        let _ = app.update(Message::Config(ConfigMessage::P12Elegido(Some(String::new()))));
        let _ = app.update(Message::Config(ConfigMessage::VerificarYGuardarP12));
        let _ = app.update(Message::Config(ConfigMessage::P12Elegido(Some(
            p12_path.to_string_lossy().to_string(),
        ))));
        let _ = app.update(Message::Config(ConfigMessage::P12PasswordChanged(
            "mala".to_string(),
        )));
        let _ = app.update(Message::Config(ConfigMessage::VerificarYGuardarP12));
        let _ = app.update(Message::Config(ConfigMessage::P12PasswordChanged(
            "secret".to_string(),
        )));
        let _ = app.update(Message::Config(ConfigMessage::VerificarYGuardarP12));

        let _ = app.update(Message::Config(ConfigMessage::EstablecimientoChanged(
            "01".to_string(),
        )));
        let _ = app.update(Message::Config(ConfigMessage::GuardarEmisor));
        let _ = app.update(Message::Config(ConfigMessage::EstablecimientoChanged(
            "001".to_string(),
        )));
        let _ = app.update(Message::Config(ConfigMessage::GuardarEmisor));
        let _ = app.update(Message::Config(ConfigMessage::RucChanged("mal".to_string())));
        let _ = app.update(Message::Config(ConfigMessage::GuardarEmisor));

        let _ = app.update(Message::Config(ConfigMessage::SmtpPortChanged("mal".to_string())));
        let _ = app.update(Message::Config(ConfigMessage::GuardarSmtp));
        let _ = app.update(Message::Config(ConfigMessage::ProbarSmtp));
        let _ = app.update(Message::Config(ConfigMessage::SmtpPortChanged("587".to_string())));
        let _ = app.update(Message::Config(ConfigMessage::GuardarSmtp));
        let _ = app.update(Message::Config(ConfigMessage::ProbarSmtp));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
