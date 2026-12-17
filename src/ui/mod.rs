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
    cargar_comprobante_para_duplicar, inspeccionar_p12,
};
use crate::domain::Ambiente;
use crate::email::probar_conexion_smtp;
use crate::mcp::{
    McpUiEvent, PREF_MCP_HABILITADO, PREF_MCP_PUERTO, consumir_borrador_pendiente,
    ejecutar_servidor_http_ui, leer_config_mcp_db, snippet_config_http, snippet_config_stdio,
};
use crate::ride::abrir_pdf_en_visor;
use crate::storage::{CampoRutaEmisor, SqliteStorage};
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
    McpEvento(McpUiEvent),
    AtajoTeclado(keyboard::Event),
    NoOp,
}

pub struct FacturadorApp {
    services: AppServices,
    vista_actual: Vista,
    ambiente_activo: Ambiente,
    modo_oscuro: bool,
    mcp_activo: bool,
    mcp_puerto_activo: u16,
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
        config.log_path = db
            .rutas
            .log_path()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();

        let mut emitir = EmitirState::nuevo(&clientes_combo, &productos_combo);
        emitir.recargar_puntos(&puntos);
        emitir.establecimiento = config.establecimiento.clone();
        emitir.punto_emision = config.punto_emision.clone();

        let (mcp_activo, mcp_puerto_activo) = leer_config_mcp_db(db);
        config.mcp_habilitado = mcp_activo;
        config.mcp_puerto = mcp_puerto_activo.to_string();
        config.mcp_estado = if mcp_activo {
            format!("Iniciando en http://127.0.0.1:{mcp_puerto_activo}/mcp...")
        } else {
            "Deshabilitado".to_string()
        };

        let borrador_pendiente = consumir_borrador_pendiente(db);
        let mut vista_inicial = if db.obtener_emisor().ok().flatten().is_none() {
            Vista::Configuracion
        } else {
            Vista::Emitir
        };
        if let Some(borrador) = &borrador_pendiente {
            emitir.cargar_borrador_precargado(borrador);
            vista_inicial = Vista::Emitir;
        }

        let catalogos = CatalogosState {
            clientes,
            total_clientes,
            productos,
            total_productos,
            ..Default::default()
        };

        let historial = HistorialState {
            facturas,
            total_registros: total_facturas,
            ..Default::default()
        };

        let modo_oscuro = db
            .obtener_preferencia("tema_oscuro")
            .ok()
            .flatten()
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));

        let estado_global = if borrador_pendiente.is_some() {
            "Borrador pre-cargado vía MCP listo para revisar (sin firma ni envío).".to_string()
        } else if vista_inicial == Vista::Configuracion {
            "Configura los datos de tu RUC y certificado .p12 para comenzar a emitir.".to_string()
        } else {
            format!("Listo • Base SQLite: {}", db.rutas.db_path().display())
        };

        Self {
            services,
            vista_actual: vista_inicial,
            ambiente_activo,
            modo_oscuro,
            mcp_activo,
            mcp_puerto_activo,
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
        let teclado = keyboard::listen().map(Message::AtajoTeclado);
        if self.mcp_activo {
            let mcp_sub = Subscription::run_with(
                McpSubscriptionKey {
                    puerto: self.mcp_puerto_activo,
                    db: Arc::clone(&self.services.db),
                },
                mcp_subscription_stream,
            )
            .map(Message::McpEvento);
            Subscription::batch([teclado, mcp_sub])
        } else {
            teclado
        }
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
                ambiente: self.historial.filtro_ambiente.to_ambiente(),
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
                        self.estado_global = match &r.nota_correo {
                            Some(nota) => {
                                format!("Factura {} -> {} | {nota}", r.numero_factura, r.estado.as_str())
                            }
                            None => format!("Factura {} -> {}", r.numero_factura, r.estado.as_str()),
                        };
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
                        self.config.mensaje_ok = Some(if self.config.smtp_habilitado {
                            "Conexión SMTP verificada correctamente.".to_string()
                        } else {
                            "Conexión SMTP verificada. Activa 'Habilitar envío automático' y pulsa 'Guardar SMTP' para enviar al emitir.".to_string()
                        });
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
            Message::McpEvento(ev) => {
                match ev {
                    McpUiEvent::ServidorIniciado { puerto } => {
                        self.config.mcp_estado =
                            format!("Activo en http://127.0.0.1:{puerto}/mcp (solo pre-carga)");
                    }
                    McpUiEvent::ErrorServidor(err) => {
                        self.config.mcp_estado = format!("Error: {err}");
                    }
                    McpUiEvent::BorradorPrecargado(borrador) => {
                        let etiqueta = borrador.tipo().etiqueta();
                        self.emitir.cargar_borrador_precargado(&borrador);
                        self.vista_actual = Vista::Emitir;
                        self.config.mcp_precargas_sesion += 1;
                        self.estado_global = format!(
                            "MCP: {etiqueta} pre-cargado en borrador (sin firma ni envío)."
                        );
                    }
                    McpUiEvent::LimpiarBorrador { nota } => {
                        self.emitir.limpiar();
                        self.estado_global = nota.unwrap_or_else(|| {
                            "MCP: formulario de emisión restablecido.".to_string()
                        });
                    }
                    McpUiEvent::CatalogoActualizado { descripcion } => {
                        self.recargar_catalogos();
                        self.config.mcp_precargas_sesion += 1;
                        self.estado_global = descripcion;
                    }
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
            HistorialMessage::FiltroAmbienteChanged(amb) => {
                self.historial.filtro_ambiente = amb;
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
                match cargar_comprobante_para_duplicar(&self.services.db, &clave) {
                    Ok(dup) => {
                        let desc = format!(
                            "{}-{}-{}",
                            dup.registro.establecimiento,
                            dup.registro.punto_emision,
                            dup.registro.secuencial
                        );
                        self.emitir
                            .cargar_comprobante_duplicado(&dup.registro, dup.comprobante);
                        self.vista_actual = Vista::Emitir;
                        self.estado_global = format!("Comprobante {desc} duplicado como borrador.");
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
                let services = self.services.clone();
                return Task::perform(
                    async move {
                        let csv = services
                            .exportar_todos_clientes_csv()
                            .await
                            .map_err(|e| e.to_string())?;
                        guardar_csv_con_dialogo("clientes.csv", &csv, "Clientes exportados a CSV.")
                            .await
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
                let services = self.services.clone();
                return Task::perform(
                    async move {
                        let csv = services
                            .exportar_todos_productos_csv()
                            .await
                            .map_err(|e| e.to_string())?;
                        guardar_csv_con_dialogo("productos.csv", &csv, "Productos exportados a CSV.")
                            .await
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
            ConfigMessage::SeleccionarLogo => Task::perform(
                async {
                    let f = rfd::AsyncFileDialog::new()
                        .add_filter("Imagen", &["png", "jpg", "jpeg"])
                        .pick_file()
                        .await;
                    f.map(|h| h.path().to_string_lossy().to_string())
                },
                |p| Message::Config(ConfigMessage::LogoElegido(p)),
            ),
            ConfigMessage::SeleccionarP12 => Task::perform(
                async {
                    let f = rfd::AsyncFileDialog::new()
                        .add_filter("Certificado PKCS#12", &["p12", "pfx"])
                        .pick_file()
                        .await;
                    f.map(|h| h.path().to_string_lossy().to_string())
                },
                |p| Message::Config(ConfigMessage::P12Elegido(p)),
            ),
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
            ConfigMessage::SmtpHabilitadoToggled(b) => {
                update_config_local(&mut self.config, ConfigMessage::SmtpHabilitadoToggled(b));
                let _ = self.services.db.actualizar_smtp_habilitado(b);
                Task::none()
            }
            ConfigMessage::GuardarSmtp => match self.config.construir_smtp() {
                Ok(smtp) => {
                    if let Err(e) = self.services.db.guardar_smtp(&smtp) {
                        self.config.mensaje_error = Some(e.to_string());
                    } else {
                        match self
                            .services
                            .secretos
                            .guardar(SECRETO_SMTP_PASSWORD, &self.config.smtp_password)
                        {
                            Ok(persisted) => {
                                let sufijo_pass = if persisted {
                                    ""
                                } else {
                                    " (clave solo en memoria para esta sesión)"
                                };
                                let sufijo_auto = if smtp.habilitado {
                                    ""
                                } else {
                                    " — Nota: 'Habilitar envío automático' está desmarcado."
                                };
                                self.config.mensaje_ok = Some(format!(
                                    "Configuración SMTP guardada{sufijo_pass}{sufijo_auto}"
                                ));
                            }
                            Err(e) => {
                                self.config.mensaje_error = Some(format!(
                                    "SMTP guardado, pero falló al guardar contraseña: {e}"
                                ));
                            }
                        }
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
            ConfigMessage::McpHabilitadoToggled(b) => {
                self.config.mcp_habilitado = b;
                self.mcp_activo = b;
                let _ = self
                    .services
                    .db
                    .guardar_preferencia(PREF_MCP_HABILITADO, if b { "1" } else { "0" });
                self.config.mcp_estado = if b {
                    format!("Iniciando en http://127.0.0.1:{}/mcp...", self.mcp_puerto_activo)
                } else {
                    "Deshabilitado".to_string()
                };
                self.estado_global = if b {
                    "Servidor MCP local habilitado (solo pre-carga).".to_string()
                } else {
                    "Servidor MCP local deshabilitado.".to_string()
                };
                Task::none()
            }
            ConfigMessage::GuardarMcp => match self.config.validar_puerto_mcp() {
                Ok(puerto) => {
                    if let Err(e) = self.services.db.guardar_preferencia(
                        PREF_MCP_HABILITADO,
                        if self.config.mcp_habilitado { "1" } else { "0" },
                    ) {
                        self.config.mensaje_error = Some(e.to_string());
                        return Task::none();
                    }
                    if let Err(e) = self
                        .services
                        .db
                        .guardar_preferencia(PREF_MCP_PUERTO, &puerto.to_string())
                    {
                        self.config.mensaje_error = Some(e.to_string());
                        return Task::none();
                    }
                    self.mcp_activo = self.config.mcp_habilitado;
                    self.mcp_puerto_activo = puerto;
                    self.config.mcp_estado = if self.mcp_activo {
                        format!("Activo/Reiniciando en http://127.0.0.1:{puerto}/mcp")
                    } else {
                        "Deshabilitado".to_string()
                    };
                    self.config.mensaje_ok = Some(format!(
                        "Configuración MCP guardada (puerto {puerto}, solo pre-carga)."
                    ));
                    self.estado_global = format!("MCP configurado en 127.0.0.1:{puerto}.");
                    Task::none()
                }
                Err(e) => {
                    self.config.mensaje_error = Some(e);
                    Task::none()
                }
            },
            ConfigMessage::CopiarConfigMcpHttp => {
                let json = snippet_config_http(self.mcp_puerto_activo);
                self.estado_global =
                    format!("Configuración MCP HTTP (puerto {}) copiada.", self.mcp_puerto_activo);
                iced::clipboard::write(json)
            }
            ConfigMessage::CopiarConfigMcpStdio => {
                let ruta = std::env::current_exe()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|_| "facturador".to_string());
                let json = snippet_config_stdio(&ruta);
                self.estado_global = "Configuración MCP Stdio (--mcp) copiada.".to_string();
                iced::clipboard::write(json)
            }
            ConfigMessage::CopiarRutaLog => {
                if self.config.log_path.is_empty() {
                    self.estado_global = "Ruta de log no disponible.".to_string();
                    Task::none()
                } else {
                    self.estado_global = format!("Ruta de log copiada: {}", self.config.log_path);
                    iced::clipboard::write(self.config.log_path.clone())
                }
            }
            ConfigMessage::LogoElegido(Some(p)) => {
                let _ = self
                    .services
                    .db
                    .actualizar_ruta_emisor(CampoRutaEmisor::Logo, &p);
                update_config_local(&mut self.config, ConfigMessage::LogoElegido(Some(p)));
                Task::none()
            }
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
                        text("MCP AGENTES IA").size(10),
                        text(if self.mcp_activo {
                            format!("127.0.0.1:{} • Solo pre-carga", self.mcp_puerto_activo)
                        } else {
                            "Deshabilitado".to_string()
                        })
                        .size(11),
                    ]
                    .spacing(2),
                )
                .padding(10)
                .style(sidebar_emisor_box_style)
                .width(Length::Fill),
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

async fn guardar_csv_con_dialogo(
    nombre_archivo: &'static str,
    contenido: &str,
    mensaje_ok: &'static str,
) -> Result<String, String> {
    let file = rfd::AsyncFileDialog::new()
        .set_file_name(nombre_archivo)
        .add_filter("CSV", &["csv"])
        .save_file()
        .await;
    match file {
        Some(f) => f
            .write(contenido.as_bytes())
            .await
            .map(|_| mensaje_ok.to_string())
            .map_err(|e| e.to_string()),
        None => Ok("Exportación cancelada.".to_string()),
    }
}

#[derive(Clone)]
struct McpSubscriptionKey {
    puerto: u16,
    db: Arc<SqliteStorage>,
}

impl std::hash::Hash for McpSubscriptionKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.puerto.hash(state);
        (Arc::as_ptr(&self.db) as usize).hash(state);
    }
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn mcp_subscription_stream(
    key: &McpSubscriptionKey,
) -> iced::futures::stream::BoxStream<'static, McpUiEvent> {
    use iced::futures::{SinkExt, StreamExt};
    let puerto = key.puerto;
    let db = Arc::clone(&key.db);
    iced::stream::channel(
        32,
        move |mut output: iced::futures::channel::mpsc::Sender<McpUiEvent>| async move {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let _guard = AbortOnDrop(tokio::spawn(ejecutar_servidor_http_ui(puerto, db, tx)));
            while let Some(ev) = rx.recv().await {
                if output.send(ev).await.is_err() {
                    break;
                }
            }
        },
    )
    .boxed()
}

#[cfg(test)]
mod tests;
