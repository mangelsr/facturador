use super::*;
use crate::domain::Ambiente;
use chrono::NaiveDate;

fn cliente_demo() -> Cliente {
    Cliente {
        id: Some(10),
        tipo_identificacion: TipoIdentificacion::Cedula,
        identificacion: "1710034065".to_string(),
        razon_social: "JUAN PEREZ".to_string(),
        direccion: Some("Quito".to_string()),
        telefono: None,
        correo: Some("juan@correo.ec".to_string()),
    }
}

fn producto_demo() -> Producto {
    Producto {
        id: Some(20),
        codigo_principal: "SRV-1".to_string(),
        codigo_auxiliar: None,
        descripcion: "Consultoría".to_string(),
        precio_unitario: Decimal::from(50),
        tarifa_iva: TarifaIva::Quince,
        activo: true,
    }
}

#[test]
fn cubre_estado_validaciones_duplicado_y_vista_emitir() {
    let cli = cliente_demo();
    let prod = producto_demo();
    let mut st = EmitirState::nuevo(std::slice::from_ref(&cli), std::slice::from_ref(&prod));
    st.recargar_combos(std::slice::from_ref(&cli), std::slice::from_ref(&prod));

    // Selección cliente y consumidor final
    update_emitir(
        &mut st,
        EmitirMessage::SeleccionarClienteCombo(OpcionClienteCombo(cli.clone())),
    );
    assert_eq!(st.cliente_id, Some(10));
    update_emitir(&mut st, EmitirMessage::UsarConsumidorFinal);
    assert_eq!(st.tipo_id, TipoIdentificacion::ConsumidorFinal);

    // Cambios de comprador y emisión
    update_emitir(
        &mut st,
        EmitirMessage::TipoIdChanged(OpcionTipoId(TipoIdentificacion::ConsumidorFinal)),
    );
    update_emitir(
        &mut st,
        EmitirMessage::TipoIdChanged(OpcionTipoId(TipoIdentificacion::Cedula)),
    );
    update_emitir(
        &mut st,
        EmitirMessage::IdentificacionChanged("1710034065".to_string()),
    );
    update_emitir(
        &mut st,
        EmitirMessage::RazonSocialChanged("MARIA".to_string()),
    );
    update_emitir(&mut st, EmitirMessage::DireccionChanged("Cuenca".to_string()));
    update_emitir(&mut st, EmitirMessage::CorreoChanged("m@e.ec".to_string()));
    update_emitir(&mut st, EmitirMessage::GuardarClienteToggled(false));
    update_emitir(&mut st, EmitirMessage::EstablecimientoChanged("002".to_string()));
    update_emitir(&mut st, EmitirMessage::PuntoEmisionChanged("003".to_string()));
    update_emitir(
        &mut st,
        EmitirMessage::FormaPagoChanged(OpcionFormaPago::TODAS[1].clone()),
    );
    update_emitir(&mut st, EmitirMessage::PlazoDiasChanged("15".to_string()));
    update_emitir(
        &mut st,
        EmitirMessage::AlgoritmoChanged(OpcionAlgoritmo(AlgoritmoFirma::Sha256)),
    );
    update_emitir(&mut st, EmitirMessage::EnviarCorreoToggled(false));

    // Productos y líneas (reemplazo de primera línea vacía + segunda línea + eliminar)
    update_emitir(
        &mut st,
        EmitirMessage::SeleccionarProductoCombo(OpcionProductoCombo(prod.clone())),
    );
    update_emitir(
        &mut st,
        EmitirMessage::SeleccionarProductoCombo(OpcionProductoCombo(prod)),
    );
    update_emitir(&mut st, EmitirMessage::AgregarLineaVacia);
    assert_eq!(st.lineas.len(), 3);
    update_emitir(&mut st, EmitirMessage::EliminarLinea(2));
    update_emitir(&mut st, EmitirMessage::LineaCodigoChanged(0, "".to_string()));
    update_emitir(
        &mut st,
        EmitirMessage::LineaDescripcionChanged(0, "Desc edit".to_string()),
    );
    update_emitir(&mut st, EmitirMessage::LineaCantidadChanged(0, "2".to_string()));
    update_emitir(&mut st, EmitirMessage::LineaPrecioChanged(0, "25.00".to_string()));
    update_emitir(&mut st, EmitirMessage::LineaDescuentoChanged(0, "".to_string()));
    update_emitir(
        &mut st,
        EmitirMessage::LineaTarifaChanged(0, OpcionTarifaIva(TarifaIva::Cero)),
    );

    let sol = st.construir_solicitud().unwrap();
    assert_eq!(sol.detalles[0].codigo_principal, "ITEM-01");
    assert_eq!(sol.plazo_dias, 15);

    // Errores de validación en construir_solicitud
    st.lineas[0].descripcion = "".to_string();
    assert!(st.construir_solicitud().is_err());
    st.lineas[0].descripcion = "OK".to_string();

    st.lineas[0].cantidad = "abc".to_string();
    assert!(st.construir_solicitud().is_err());
    st.lineas[0].cantidad = "0".to_string();
    assert!(st.construir_solicitud().is_err());
    st.lineas[0].cantidad = "1".to_string();

    st.lineas[0].precio_unitario = "abc".to_string();
    assert!(st.construir_solicitud().is_err());
    st.lineas[0].precio_unitario = "-1".to_string();
    assert!(st.construir_solicitud().is_err());
    st.lineas[0].precio_unitario = "10".to_string();

    st.lineas[0].descuento = "abc".to_string();
    assert!(st.construir_solicitud().is_err());
    st.lineas[0].descuento = "0".to_string();

    st.establecimiento = "01".to_string();
    assert!(st.construir_solicitud().is_err());
    st.establecimiento = "001".to_string();

    st.razon_social = "".to_string();
    assert!(st.construir_solicitud().is_err());
    st.razon_social = "MARIA".to_string();

    st.identificacion = "mal".to_string();
    assert!(st.construir_solicitud().is_err());
    st.identificacion = "1710034065".to_string();

    st.lineas.clear();
    assert!(st.construir_solicitud().is_err());

    // Duplicado con RUC, Cédula, Pasaporte, ConsumidorFinal y detalles vacíos
    for ident in ["9999999999999", "1790016919001", "1710034065", "AB123"] {
        let reg = FacturaRegistro {
            id: Some(1),
            tipo_comprobante: TipoComprobante::Factura,
            clave_acceso: "123".to_string(),
            ambiente: Ambiente::Pruebas,
            establecimiento: "001".to_string(),
            punto_emision: "001".to_string(),
            secuencial: "000000001".to_string(),
            fecha_emision: NaiveDate::from_ymd_opt(2026, 12, 12).unwrap(),
            cliente_id: None,
            cliente_identificacion: ident.to_string(),
            cliente_razon_social: "CLI".to_string(),
            total_sin_impuestos: Decimal::TEN,
            total_descuento: Decimal::ZERO,
            total_iva: Decimal::ZERO,
            importe_total: Decimal::TEN,
            estado: EstadoFactura::Autorizado,
            numero_autorizacion: None,
            fecha_autorizacion: None,
            mensajes_sri: vec![],
            xml_sin_firmar_path: None,
            xml_firmado_path: None,
            xml_autorizado_path: None,
            ride_pdf_path: None,
            correo_enviado: false,
            snapshot_json: None,
        };
        st.cargar_desde_duplicado(&reg, vec![], Some("Dir".to_string()), None);
    }

    // Mensajes no locales + limpiar
    for msg in [
        EmitirMessage::EmitirFactura,
        EmitirMessage::AbrirRideResultado("a.pdf".to_string()),
        EmitirMessage::CopiarClaveResultado("123".to_string()),
        EmitirMessage::LimpiarFormulario,
    ] {
        update_emitir(&mut st, msg);
    }

    // Vista en estados: normal, emitiendo + error, autorizado con PDF + correo, devuelta sin PDF
    let _ = view_emitir(&st);
    st.emitiendo = true;
    st.error_validacion = Some("Error test".to_string());
    st.ultimo_resultado = Some(ResultadoFlujoEmision {
        clave_acceso: "123".to_string(),
        numero_factura: "001-001-000000001".to_string(),
        estado: EstadoFactura::Autorizado,
        mensajes: vec!["Autorizado OK".to_string()],
        ride_pdf_path: Some("/tmp/f.pdf".to_string()),
        correo_enviado: true,
        nota_correo: None,
    });
    let _ = view_emitir(&st);

    st.ultimo_resultado = Some(ResultadoFlujoEmision {
        clave_acceso: "123".to_string(),
        numero_factura: "001-001-000000002".to_string(),
        estado: EstadoFactura::Devuelta,
        mensajes: vec!["Error SRI".to_string()],
        ride_pdf_path: Some("/tmp/f2.pdf".to_string()),
        correo_enviado: false,
        nota_correo: Some("Sin SMTP".to_string()),
    });
    let _ = view_emitir(&st);

    // Fase 3: propina, múltiples formas de pago, infoAdicional, Nota de Crédito y Retención
    update_emitir(&mut st, EmitirMessage::LimpiarFormulario);
    update_emitir(&mut st, EmitirMessage::UsarConsumidorFinal);
    update_emitir(&mut st, EmitirMessage::LineaDescripcionChanged(0, "Servicio".to_string()));
    update_emitir(&mut st, EmitirMessage::LineaPrecioChanged(0, "10.00".to_string()));
    update_emitir(&mut st, EmitirMessage::PropinaChanged("1.50".to_string()));
    update_emitir(&mut st, EmitirMessage::AgregarFormaPago);
    update_emitir(&mut st, EmitirMessage::FormaPagoMontoChanged(0, "5.00".to_string()));
    update_emitir(&mut st, EmitirMessage::FormaPagoMontoChanged(1, "8.00".to_string()));
    update_emitir(&mut st, EmitirMessage::AgregarInfoAdicional);
    update_emitir(&mut st, EmitirMessage::InfoNombreChanged(0, "Orden".to_string()));
    update_emitir(&mut st, EmitirMessage::InfoValorChanged(0, "OC-1".to_string()));
    assert!(matches!(
        st.construir_solicitud_comprobante().unwrap(),
        SolicitudComprobante::Factura(_)
    ));
    let _ = view_emitir(&st);

    update_emitir(
        &mut st,
        EmitirMessage::TipoComprobanteChanged(OpcionTipoComprobante(
            TipoComprobante::NotaCredito,
        )),
    );
    update_emitir(
        &mut st,
        EmitirMessage::NcNumDocChanged("001-001-000000001".to_string()),
    );
    update_emitir(&mut st, EmitirMessage::NcMotivoChanged("Devolución".to_string()));
    assert!(matches!(
        st.construir_solicitud_comprobante().unwrap(),
        SolicitudComprobante::NotaCredito(_)
    ));
    let _ = view_emitir(&st);

    update_emitir(
        &mut st,
        EmitirMessage::TipoComprobanteChanged(OpcionTipoComprobante(
            TipoComprobante::Retencion,
        )),
    );
    update_emitir(&mut st, EmitirMessage::RetPeriodoChanged("12/2026".to_string()));
    assert!(matches!(
        st.construir_solicitud_comprobante().unwrap(),
        SolicitudComprobante::Retencion(_)
    ));
    let _ = view_emitir(&st);

    // Fase 4: duplicación completa de Factura, NC y Retención via cargar_comprobante_duplicado
    let fecha = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
    let reg_dup = FacturaRegistro {
        id: Some(1),
        tipo_comprobante: TipoComprobante::Factura,
        clave_acceso: "123".to_string(),
        ambiente: crate::domain::Ambiente::Pruebas,
        establecimiento: "002".to_string(),
        punto_emision: "003".to_string(),
        secuencial: "000000010".to_string(),
        fecha_emision: fecha,
        cliente_id: Some(5),
        cliente_identificacion: "1710034065".to_string(),
        cliente_razon_social: "MARIA".to_string(),
        total_sin_impuestos: Decimal::TEN,
        total_descuento: Decimal::ZERO,
        total_iva: Decimal::ZERO,
        importe_total: Decimal::TEN,
        estado: EstadoFactura::Autorizado,
        numero_autorizacion: None,
        fecha_autorizacion: None,
        mensajes_sri: vec![],
        xml_sin_firmar_path: None,
        xml_firmado_path: None,
        xml_autorizado_path: None,
        ride_pdf_path: None,
        correo_enviado: false,
        snapshot_json: None,
    };
    let fac_comp = ComprobanteBorrador::Factura(crate::domain::FacturaBorrador {
        ambiente: crate::domain::Ambiente::Pruebas,
        razon_social_emisor: "EMISOR".to_string(),
        nombre_comercial_emisor: None,
        ruc_emisor: "1790016919001".to_string(),
        clave_acceso: "123".to_string(),
        establecimiento: "002".to_string(),
        punto_emision: "003".to_string(),
        secuencial: "000000010".to_string(),
        dir_matriz: "Quito".to_string(),
        dir_establecimiento: "Quito".to_string(),
        contribuyente_especial: None,
        obligado_contabilidad: false,
        contribuyente_rimpe: None,
        agente_retencion: None,
        fecha_emision: fecha,
        tipo_identificacion_comprador: TipoIdentificacion::Cedula,
        razon_social_comprador: "MARIA".to_string(),
        identificacion_comprador: "1710034065".to_string(),
        direccion_comprador: Some("Av. Amazonas".to_string()),
        correo_comprador: Some("maria@ejemplo.ec".to_string()),
        propina: Decimal::new(250, 2),
        formas_pago: vec![
            FormaPago {
                codigo: "01".to_string(),
                total: Some(Decimal::from(10)),
                plazo: 0,
                unidad_tiempo: "dias".to_string(),
            },
            FormaPago {
                codigo: "19".to_string(),
                total: Some(Decimal::from(5)),
                plazo: 30,
                unidad_tiempo: "dias".to_string(),
            },
        ],
        detalles: vec![DetalleFactura {
            codigo_principal: "S1".to_string(),
            codigo_auxiliar: None,
            descripcion: "Servicio".to_string(),
            cantidad: Decimal::ONE,
            precio_unitario: Decimal::from(10),
            descuento: Decimal::ZERO,
            tarifa_iva: TarifaIva::Quince,
        }],
        info_adicional: vec![CampoAdicional {
            nombre: "Proyecto".to_string(),
            valor: "PRJ-9".to_string(),
        }],
    });
    st.cargar_comprobante_duplicado(&reg_dup, fac_comp);
    assert_eq!(st.tipo_comprobante, TipoComprobante::Factura);
    assert_eq!(st.propina, "2.5");
    assert_eq!(st.formas_pago.len(), 2);
    assert_eq!(st.formas_pago[1].forma_pago.codigo, "19");
    assert_eq!(st.info_adicional.len(), 1);

    let nc_comp = ComprobanteBorrador::NotaCredito(crate::domain::NotaCreditoBorrador {
        ambiente: crate::domain::Ambiente::Pruebas,
        razon_social_emisor: "EMISOR".to_string(),
        nombre_comercial_emisor: None,
        ruc_emisor: "1790016919001".to_string(),
        clave_acceso: "123".to_string(),
        establecimiento: "002".to_string(),
        punto_emision: "003".to_string(),
        secuencial: "000000011".to_string(),
        dir_matriz: "Quito".to_string(),
        dir_establecimiento: "Quito".to_string(),
        contribuyente_especial: None,
        obligado_contabilidad: false,
        contribuyente_rimpe: None,
        agente_retencion: None,
        fecha_emision: fecha,
        tipo_identificacion_comprador: TipoIdentificacion::Cedula,
        razon_social_comprador: "MARIA".to_string(),
        identificacion_comprador: "1710034065".to_string(),
        correo_comprador: None,
        cod_doc_modificado: "01".to_string(),
        num_doc_modificado: "002-003-000000009".to_string(),
        fecha_emision_doc_sustento: fecha,
        motivo: "Error en precio".to_string(),
        detalles: vec![],
        info_adicional: vec![],
    });
    st.cargar_comprobante_duplicado(&reg_dup, nc_comp);
    assert_eq!(st.tipo_comprobante, TipoComprobante::NotaCredito);
    assert_eq!(st.nc_num_doc_modificado, "002-003-000000009");
    assert_eq!(st.nc_motivo, "Error en precio");

    let ret_comp = ComprobanteBorrador::Retencion(crate::domain::RetencionBorrador {
        ambiente: crate::domain::Ambiente::Pruebas,
        razon_social_emisor: "EMISOR".to_string(),
        nombre_comercial_emisor: None,
        ruc_emisor: "1790016919001".to_string(),
        clave_acceso: "123".to_string(),
        establecimiento: "002".to_string(),
        punto_emision: "003".to_string(),
        secuencial: "000000012".to_string(),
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
        periodo_fiscal: "11/2026".to_string(),
        impuestos: vec![ImpuestoRetencion {
            codigo: "1".to_string(),
            codigo_retencion: "312".to_string(),
            base_imponible: Decimal::from(200),
            porcentaje_retener: Decimal::new(175, 2),
            cod_doc_sustento: "01".to_string(),
            num_doc_sustento: "001001000000099".to_string(),
            fecha_emision_doc_sustento: fecha,
        }],
        info_adicional: vec![],
    });
    st.cargar_comprobante_duplicado(&reg_dup, ret_comp);
    assert_eq!(st.tipo_comprobante, TipoComprobante::Retencion);
    assert_eq!(st.ret_periodo_fiscal, "11/2026");
    assert_eq!(st.ret_lineas[0].codigo_retencion, "312");

    // Pre-carga MCP en EmitirState (Factura, Nota de Crédito, Retención)
    let b_fac = BorradorPrecargado {
        origen: "MCP".to_string(),
        creado_en: "2026-12-14T19:00:00-05:00".to_string(),
        nota_agente: Some("Pedido #99".to_string()),
        comprobante: DatosBorradorPrecargado::Factura(crate::mcp::BorradorFacturaPrecargada {
            establecimiento: "002".to_string(),
            punto_emision: "003".to_string(),
            tipo_identificacion: TipoIdentificacion::Cedula,
            identificacion: "1710034065".to_string(),
            razon_social: "JUAN MCP".to_string(),
            direccion: Some("Quito".to_string()),
            correo: Some("juan@mcp.ec".to_string()),
            guardar_en_catalogo: true,
            propina: Decimal::ZERO,
            formas_pago: vec![FormaPago::default()],
            detalles: vec![DetalleFactura {
                codigo_principal: "M-1".to_string(),
                codigo_auxiliar: None,
                descripcion: "Servicio IA".to_string(),
                cantidad: Decimal::ONE,
                precio_unitario: Decimal::from(40),
                descuento: Decimal::ZERO,
                tarifa_iva: TarifaIva::Quince,
            }],
            info_adicional: vec![CampoAdicional {
                nombre: "Ref".to_string(),
                valor: "MCP".to_string(),
            }],
        }),
    };
    st.cargar_borrador_precargado(&b_fac);
    assert_eq!(st.tipo_comprobante, TipoComprobante::Factura);
    assert_eq!(st.razon_social, "JUAN MCP");
    assert!(st.mcp_aviso.as_deref().unwrap().contains("Pedido #99"));
    let _ = view_emitir(&st);
    update_emitir(&mut st, EmitirMessage::DescartarAvisoMcp);
    assert!(st.mcp_aviso.is_none());

    let b_nc = BorradorPrecargado {
        origen: "MCP".to_string(),
        creado_en: "2026-12-14T19:00:00-05:00".to_string(),
        nota_agente: None,
        comprobante: DatosBorradorPrecargado::NotaCredito(
            crate::mcp::BorradorNotaCreditoPrecargada {
                establecimiento: "001".to_string(),
                punto_emision: "001".to_string(),
                tipo_identificacion: TipoIdentificacion::Ruc,
                identificacion: "1790016919001".to_string(),
                razon_social: "EMPRESA MCP".to_string(),
                correo: None,
                num_doc_modificado: "001-001-000000010".to_string(),
                fecha_emision_doc_sustento: fecha,
                motivo: "Anulación".to_string(),
                detalles: vec![DetalleFactura {
                    codigo_principal: "M-1".to_string(),
                    codigo_auxiliar: None,
                    descripcion: "Servicio IA".to_string(),
                    cantidad: Decimal::ONE,
                    precio_unitario: Decimal::TEN,
                    descuento: Decimal::ZERO,
                    tarifa_iva: TarifaIva::Quince,
                }],
                info_adicional: vec![],
            },
        ),
    };
    st.cargar_borrador_precargado(&b_nc);
    assert_eq!(st.tipo_comprobante, TipoComprobante::NotaCredito);
    assert_eq!(st.nc_num_doc_modificado, "001-001-000000010");

    let b_ret = BorradorPrecargado {
        origen: "MCP".to_string(),
        creado_en: "2026-12-14T19:00:00-05:00".to_string(),
        nota_agente: None,
        comprobante: DatosBorradorPrecargado::Retencion(
            crate::mcp::BorradorRetencionPrecargada {
                establecimiento: "001".to_string(),
                punto_emision: "001".to_string(),
                tipo_identificacion: TipoIdentificacion::Ruc,
                identificacion: "1790016919001".to_string(),
                razon_social: "PROVEEDOR MCP".to_string(),
                correo: None,
                periodo_fiscal: "12/2026".to_string(),
                impuestos: vec![ImpuestoRetencion {
                    codigo: "1".to_string(),
                    codigo_retencion: "303".to_string(),
                    base_imponible: Decimal::from(100),
                    porcentaje_retener: Decimal::TEN,
                    cod_doc_sustento: "01".to_string(),
                    num_doc_sustento: "001001000000001".to_string(),
                    fecha_emision_doc_sustento: fecha,
                }],
                info_adicional: vec![],
            },
        ),
    };
    st.cargar_borrador_precargado(&b_ret);
    assert_eq!(st.tipo_comprobante, TipoComprobante::Retencion);
    assert_eq!(st.ret_periodo_fiscal, "12/2026");
}
