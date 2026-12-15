# Facturador SRI (Escritorio en Rust + Iced)

Aplicación de escritorio nativa escrita en **Rust** con **Iced** para emitir facturas electrónicas bajo el esquema *Off-line* del **Servicio de Rentas Internas (SRI) de Ecuador**, con persistencia local en **SQLite**, firma electrónica **XAdES-BES**, generación de **RIDE en PDF** y envío automático por **correo SMTP**.

---

## Características implementadas

- **Emisión rápida de facturas (`01`, esquema XML v2.1.0)**:
  - Buscador instantáneo de clientes y productos/servicios, además de botón directo para *Consumidor Final* (`9999999999999`).
  - Validación local de Cédula (Módulo 10), RUC natural/privado/público (Módulo 11) y Pasaporte.
  - Generación automática de **Clave de Acceso de 49 dígitos** (Módulo 11).
  - Cálculos financieros exactos con `rust_decimal` (tarifas IVA `15%`, `0%`, `5%`, `8%`, no objeto y exento, descuentos y formas de pago).
  - Atajo `Ctrl+Enter` para emitir sin bloquear la interfaz.
- **Firma electrónica XAdES-BES (`.p12` / `.pfx`)**:
  - Firma *enveloped* con canonicalización XML C14N 1.0 (`oxixml-c14n`) y soporte para `RSA-SHA1` y `RSA-SHA256`.
  - Carga del proveedor `legacy` de OpenSSL cuando el `.p12` utiliza cifrados clásicos (RC2/3DES).
  - Inspección de titular, emisor, número de serie en formato decimal y fechas de vigencia desde Configuración.
- **Integración SOAP con el SRI**:
  - Envío a `RecepcionComprobantesOffline` (`validarComprobante`) y consulta con reintentos a `AutorizacionComprobantesOffline` (`autorizacionComprobante`) en **Pruebas (`celcer.sri.gob.ec`)** y **Producción (`cel.sri.gob.ec`)**.
- **RIDE en PDF y Correo SMTP**:
  - Generación de RIDE en formato A4 (`printpdf`) con código de barras vectorial **Code128** (`barcoders`), logo opcional, paginación automática y apertura directa en el visor del sistema.
  - Envío MIME multiparte (XML autorizado + RIDE PDF) vía SMTP con STARTTLS/SMTPS (`lettre`).
- **Persistencia local en SQLite y archivos ordenados**:
  - Base de datos SQLite embebida (`rusqlite` con `bundled`), reserva transaccional atómica de secuenciales y catálogos con importación/exportación CSV.
  - XMLs y PDFs organizados en disco por ambiente, año y mes (`comprobantes/<ambiente>/<YYYY>/<MM>/`).
  - Contraseñas de `.p12` y SMTP almacenadas mediante el keyring del sistema operativo con respaldo en memoria por sesión.

---

## Estructura del proyecto

```text
src/
├── main.rs            # Punto de entrada de la aplicación de escritorio (Iced 0.14)
├── lib.rs             # Exportación de módulos de librería
├── app_service.rs     # Orquestador de emisión, reconsulta, duplicación y correo
├── domain/            # Modelos de factura, cálculos Decimal y validadores de RUC/cédula
├── sri/               # Clave de acceso (Módulo 11), XML v2.1.0, firma XAdES-BES y cliente SOAP
├── storage/           # Migraciones SQLite, repositorios, rutas en disco y manejo de secretos
├── mcp/               # Servidor MCP local (solo pre-carga de borradores y catálogos)
├── ride/              # Generación de PDF RIDE con código de barras Code128
├── email/             # Cliente SMTP asíncrono para XML + RIDE PDF
└── ui/                # Vistas Iced: Emitir, Historial, Catálogos y Configuración
```

---

## Requisitos previos

- **Toolchain de Rust** (`cargo` / `rustc` compatible con `edition = "2024"`).
- **OpenSSL** instalado en el sistema (con cabeceras de desarrollo y `pkg-config` en Linux, p. ej. `libssl-dev` y `pkg-config`).
- Para emitir ante el SRI:
  - Archivo de firma electrónica en formato **`.p12` / `.pfx`** (se recomienda archivo en disco, no solo token físico USB).
  - RUC habilitado para facturación electrónica en el portal **SRI en Línea** (comenzando en ambiente de **Pruebas** antes de pasar a **Producción**).

---

## Compilación, pruebas y ejecución

```bash
# Ejecutar la suite de pruebas unitarias
cargo test

# Compilar en modo desarrollo
cargo build

# Ejecutar la aplicación de escritorio
cargo run
```

Para generar un binario optimizado:

```bash
cargo build --release
```

---

## Primeros pasos en la aplicación

1. Abre la aplicación (`cargo run`). Si aún no hay un emisor guardado, iniciará en la pestaña **Configuración**.
2. Completa los datos de tu **RUC**, razón social, direcciones, establecimiento/punto de emisión y el **siguiente secuencial** deseado.
3. Mantén activo el ambiente **1 - PRUEBAS** mientras realizas pruebas de certificación.
4. Selecciona tu archivo **`.p12`**, ingresa su contraseña y pulsa **Verificar y Guardar Clave** para validar la vigencia del certificado.
5. *(Opcional)* Configura tu servidor **SMTP** (puerto `587` STARTTLS o `465` TLS) y usa **Probar conexión** si deseas enviar las facturas automáticamente por correo.
6. Pasa a **Emitir Factura**, selecciona un cliente (o usa *Consumidor Final*), agrega líneas y emite la factura.

---

## Ubicación de datos locales

La base de datos `facturador.sqlite3` y la carpeta `comprobantes/` se almacenan en el directorio estándar de datos locales del usuario según el sistema operativo (por ejemplo, `~/.local/share/facturador/` en Linux).

---

## Estado actual del desarrollo

- **MVP implementado**: Emisión completa de **Facturas (`01`)**, **Notas de Crédito (`04`)** y **Retenciones (`07`)**, historial con reconsulta/duplicación/reenvío, catálogos CRUD con CSV, RIDE PDF, correo SMTP y servidor **MCP** local para agentes de IA.

---

## Servidor MCP para Agentes de IA (Solo Pre-carga)

La aplicación incluye un servidor **Model Context Protocol (MCP)** diseñado con **permisos estrictamente limitados a consulta de catálogos y pre-carga de información**:

- **Permitido**: buscar/pre-cargar clientes y productos en SQLite, consultar estado no sensible y pre-cargar borradores de Factura (`01`), Nota de Crédito (`04`) y Retención (`07`) en la pantalla **Emitir**.
- **Bloqueado por diseño**: no existen herramientas ni acceso a secretos para firmar documentos (`.p12`), consumir secuenciales, enviar comprobantes al SRI (ni en Pruebas ni en Producción) o enviar correos SMTP.

### Modos de conexión

1. **HTTP Streamable local (en vivo con la app abierta)**:
   - Activo por defecto en `http://127.0.0.1:8787/mcp` (configurable o desactivable desde **Configuración → Servidor MCP**).
   - Actualiza en tiempo real el formulario **Emitir** y los catálogos de la ventana abierta.
2. **Stdio (`facturador --mcp`)**:
   - Ejecuta `facturador --mcp` para clientes stdio (Claude Desktop, Cursor, Antigravity, etc.).
   - Si la app de escritorio está abierta en `127.0.0.1:8787`, sincroniza las pre-cargas en vivo; si está cerrada, guarda el borrador pendiente en SQLite para cargarlo automáticamente al abrir la app.
