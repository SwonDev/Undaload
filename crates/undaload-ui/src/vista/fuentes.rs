//! Fuentes: a quién se pregunta y qué contestó la última vez.

use crate::idioma::text;
use rune::{El, Icon, Tx, col, row};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Switch};
use undaload_idioma::rotulo;
use undaload_sources::SourceKind;
use undaload_sources::cuentas::Sitio;
use undaload_sources::propio::Buscador;

use super::Lienzo;
use super::bloques::{ENTRE, bloque, con_boton, superficie};
use super::familias::{self, Familia, Una, en_orden};
use super::piezas::{
    ANCHO_LISTA, DIANA, ancho_panel, cabecera_en, cuerpo, dato, estado, linea, margen,
};
use crate::canales::Canal;
use crate::chequeo::Rota;
use crate::consultor::NO_DISPONIBLES;
use crate::cuentas;
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::runtime;
use crate::state::{Respuesta, SinPreguntar, State, Tono};
use crate::vista::piezas::Dice as _;
use crate::webs::Estado;

/// Un botón de la cabecera; en estrecho, solo su icono, que con dos nombres no cabría el título.
fn arriba(
    l: &Lienzo,
    icono: &'static Icon,
    nombre: &'static str,
    clave: &'static str,
    hacer: fn(&mut State),
) -> El {
    if l.compacto {
        return IconButton::new(icono)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(rune_kit::ControlSize::Large)
            .dice(nombre)
            .on_press(hacer)
            .build(&l.k)
            .key(clave);
    }
    Button::new(crate::idioma::dicho(nombre))
        .on_press(hacer)
        .build(&l.k)
        .key(clave)
}

pub fn pantalla(s: &State, l: &Lienzo) -> El {
    let (barra_ext, mut barra) = cabecera_en(l, t!("Fuentes"), ANCHO_LISTA);
    if s.busqueda
        .as_ref()
        .is_some_and(|b| b.pendientes() == 0 && b.fallidas() > 0)
    {
        barra = barra.child(arriba(
            l,
            &icons::REPETIR,
            t!("Volver a preguntar"),
            "repetir",
            runtime::repetir,
        ));
    }
    barra = barra.child(arriba(l, &icons::MUNDO, t!("Navegar"), "navegar", |s| {
        crate::navegador::puente::abrir(s, None)
    }));
    barra = barra.child(arriba(
        l,
        &icons::MAS,
        t!("Añadir buscador"),
        "abrir-indexador",
        runtime::abrir_indexador,
    ));
    let mut lista = col().w_full().max_w(ANCHO_LISTA);
    let todas: Vec<(Familia, Una)> = en_orden().map(|(f, kind)| (f, una(s, kind))).collect();
    lista = lista.child(familias::resumen(s, l, &todas));
    let mut con_algo: Vec<El> = todas
        .iter()
        .filter(|(_, u)| u.aparte)
        .map(|(_, u)| {
            fila(
                l,
                icono_de(u.kind),
                u.kind.label(),
                con_web(l, u.kind, respuesta_de(s, u.kind), s).help(crate::idioma::dicho(
                    ayuda_fuente(u.kind, cuenta(s, u.kind)),
                )),
                fallo(s, u.kind) && en_poco(s, l),
            )
            .on_secondary_press(menus::al_pulsar(Sobre::Fuente(u.kind)))
        })
        .collect();
    // Sin nada que contar de ella, no es algo que haya que tener en cuenta.
    let red = de_ed2k(s, l);
    let (con_pega, sin_pega) = if red_con_pega(s) {
        (red, None)
    } else {
        (None, red)
    };
    con_algo.extend(con_pega);
    if !con_algo.is_empty() {
        lista = lista.child(bloque(l, t!("Para tener en cuenta"), con_algo).pt(ENTRE));
    }
    let ancho = (ancho_panel(s, l) - 2.0 * margen(l)).min(ANCHO_LISTA);
    lista = lista.child(familias::repartidas(s, l, ancho, &todas).pt(l.aire(26.0)));
    if let Some(red) = sin_pega {
        lista = lista.child(bloque(l, t!("Otras redes"), vec![red]).pt(ENTRE));
    }
    let mut suyos = Vec::new();
    let propios = &s.preferencias.indexadores;
    if propios.is_empty() {
        suyos.push(suelto(
            l,
            t!("Si usas Jackett o Prowlarr, añádelos y se preguntará también a sus fuentes"),
        ));
    }
    for indexador in propios {
        let id = indexador.id.clone();
        let respuesta = del_buscador(s, &id);
        let sin_clave = s.sin_clave.get(&id);
        let suya = fila(
            l,
            icono_de(SourceKind::Torznab),
            &indexador.nombre,
            row()
                .gap(8.0)
                .items_center()
                .justify_between()
                .children(
                    sin_clave
                        .is_none()
                        .then(|| situacion(l, SourceKind::Torznab, respuesta, s)),
                )
                .child(
                    IconButton::new(&icons::QUITAR)
                        .variant(IconButtonVariant::GhostMuted)
                        .dice_corto(t!("Quitar"), tf!("Quitar el buscador {}", indexador.nombre))
                        .on_press(move |s: &mut State| runtime::quitar_indexador(s, &id))
                        .build(&l.k),
                ),
            sin_clave.is_none() && matches!(respuesta, Some(Respuesta::Fallo(_))) && en_poco(s, l),
        );
        // El motivo va debajo: es largo y, al lado, no dejaría sitio al nombre.
        let suya = suya.on_secondary_press(menus::al_pulsar(Sobre::Buscador(indexador.id.clone())));
        suyos.push(match sin_clave {
            None => suya,
            Some(motivo) => col()
                .key(format!("sin-clave-{}", indexador.id))
                .w_full()
                .child(suya)
                .child(super::piezas::percance(
                    l,
                    "clave-sin-leer",
                    sin_su_clave(motivo),
                    [releer_clave(l, &indexador.nombre)],
                )),
        });
    }
    lista = lista
        .child(bloque(l, t!("Tus buscadores"), suyos).pt(ENTRE + 12.0))
        .child(webs(s, l).pt(ENTRE));
    lista = lista
        .child(canales(s, l).pt(ENTRE))
        .child(sin_acceso(s, l).pt(ENTRE));
    col()
        .w_full()
        .h_full()
        .child(barra_ext.child(barra))
        .child(cuerpo(l, "lista-fuentes").items_center().child(lista))
}

/// Las webs que ha añadido la persona, cada una con lo que ha contestado.
fn webs(s: &State, l: &Lienzo) -> El {
    let anadir = Button::new(t!("Añadir web"))
        .icon(&icons::MAS)
        .on_press(crate::webs::abrir)
        .build(&l.k)
        .key("anadir-web");
    let mut filas = Vec::new();
    if s.preferencias.webs.is_empty() {
        filas.push(
            suelto(
                l,
                t!("Añade una web en la que busques a menudo, o dime qué quieres encontrar y busco yo una: partituras, mapas antiguos, manuales…"),
            )
            .key("sin-webs"),
        );
    }
    for web in &s.preferencias.webs {
        let (id, otro) = (web.id.clone(), web.id.clone());
        let respuesta = del_buscador(s, &web.id);
        let fallo = matches!(respuesta, Some(Respuesta::Fallo(_)));
        filas.push(
            fila(
                l,
                icono_de(SourceKind::Propio),
                &web.nombre,
                row()
                    .gap(8.0)
                    .items_center()
                    .justify_between()
                    .min_w(0.0)
                    .shrink()
                    .child(if web.apagado {
                        dato(l, t!("Apagada"))
                    } else {
                        situacion(l, SourceKind::Propio, respuesta, s).shrink()
                    })
                    .child(
                        Switch::new(!web.apagado)
                            .flat()
                            .track_on_color(l.tk.accent_fill)
                            .on_toggle(move |s: &mut State| crate::webs::alternar(s, &id))
                            .build(&l.k)
                            .min_h(DIANA)
                            .label(crate::idioma::dicho(tf!("Buscar en {}", web.nombre))),
                    )
                    .child(
                        IconButton::new(&icons::QUITAR)
                            .variant(IconButtonVariant::GhostMuted)
                            .label(crate::idioma::dicho(tf!("Quitar la web {}", web.nombre)))
                            .on_press(move |s: &mut State| crate::webs::quitar(s, &otro))
                            .build(&l.k),
                    ),
                fallo && en_poco(s, l),
            )
            .key(format!("web-{}", web.id))
            .on_secondary_press(menus::al_pulsar(Sobre::Buscador(web.id.clone()))),
        );
        if let Some((n, suyo)) = filas.len().checked_sub(1).zip(lo_que_le_pasa(s, l, web)) {
            let suya = filas.remove(n);
            filas.push(
                col()
                    .key(format!("web-y-lo-suyo-{}", web.id))
                    .w_full()
                    .child(suya)
                    .child(suyo),
            );
        }
    }
    let buscarla = Button::new(t!("Que la busque Undine"))
        .icon(&icons::ASISTENTE)
        .variant(ButtonVariant::Ghost)
        .on_press(crate::agente::investigar::preguntar_que)
        .build(&l.k)
        .key("buscar-una-web");
    filas.push(
        row()
            .key("web-nueva")
            .py(10.0)
            .gap(8.0)
            .flex_wrap()
            .child(anadir)
            .child(buscarla)
            .child(
                Button::new(t!("Buscar más a fondo"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(crate::mas_webs::elegir)
                    .build(&l.k)
                    .key("buscar-mas-webs"),
            ),
    );
    filas.extend(super::mas_webs::en_fuentes(s, l));
    bloque(l, t!("Tus webs"), filas)
}

/// Lo que la persona tiene que decidir o saber de una de sus webs, con su botón: va debajo de su renglón.
fn lo_que_le_pasa(s: &State, l: &Lienzo, web: &Buscador) -> Option<El> {
    /// Lo que se arregló solo se dice durante una semana.
    const SE_DICE: i64 = 7 * 24 * 60 * 60;
    if web.apagado {
        return None;
    }
    let nombre = &web.nombre;
    let (dicho, boton, se_lee, hacer): (String, _, _, fn(&mut State, &str)) =
        match crate::webs::estado(s, &web.id) {
            Estado::SeMuda(nueva) => (
                {
                    let antes = crate::webs::servidor(&web.plantilla);
                    crate::webs::se_muda(antes.as_deref().unwrap_or(nombre), &nueva)
                },
                t!("Buscar allí"),
                tf!("Buscar donde está ahora {nombre}"),
                crate::webs::mudarla,
            ),
            Estado::PideEntrar | Estado::Caducada => (
                t!("Pide que entres con tu cuenta").to_owned(),
                t!("Entrar"),
                tf!("Entrar en {nombre}"),
                crate::webs::entrar,
            ),
            Estado::Arreglandose | Estado::Rota(_) => return None,
            Estado::Bien => {
                let (dicho, cuando) = crate::webs::lo_que_paso(s, &web.id)?;
                if crate::consultor::ahora() / 1_000 - cuando > SE_DICE {
                    return None;
                }
                (
                    dicho,
                    t!("Deshacer"),
                    tf!("Dejar {nombre} como estaba"),
                    crate::webs::volver,
                )
            }
        };
    let id = web.id.clone();
    let se_queda = matches!(crate::webs::estado(s, &web.id), Estado::SeMuda(_)).then(|| {
        let id = web.id.clone();
        Button::new(t!("Dejarla como está"))
            .variant(ButtonVariant::Ghost)
            .control_size(rune_kit::ControlSize::Small)
            .on_press(move |s: &mut State| crate::webs::dejarla(s, &id))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Dejar {nombre} donde está")))
            .key(format!("lo-de-{}-se-queda", web.id))
    });
    Some(
        row()
            .flex_wrap()
            .key(format!("lo-de-{}", web.id))
            .role("status")
            .w_full()
            .pl(28.0)
            .pb(10.0)
            .gap(8.0)
            .items_center()
            .child(
                dato(l, dicho)
                    .wrap()
                    .max_lines(0)
                    .grow(1.0)
                    // En una ventana estrecha los botones pasan debajo.
                    .flex_basis(250.0)
                    .min_w(0.0),
            )
            .child(
                Button::new(boton)
                    .control_size(rune_kit::ControlSize::Small)
                    .on_press(move |s: &mut State| hacer(s, &id))
                    .build(&l.k)
                    .label(crate::idioma::dicho(se_lee))
                    .key(format!("lo-de-{}-boton", web.id)),
            )
            .children(se_queda),
    )
}

/// ¿Le pasa algo a la red eD2k: ha fallado, no se le ha preguntado por algo, o aún no va?
fn red_con_pega(s: &State) -> bool {
    let red = una(s, SourceKind::Ed2k);
    let en_marcha = crate::runtime::ed2k_a_mano(s);
    red.aparte || (s.busqueda.is_none() && !en_marcha)
}

/// eD2k no es una fuente más: es una red entera, y dice siempre cómo está.
fn de_ed2k(s: &State, l: &Lienzo) -> Option<El> {
    const RED: SourceKind = SourceKind::Ed2k;
    let en_marcha = crate::runtime::ed2k_a_mano(s);
    (en_marcha || s.preferencias.ed2k).then(|| {
        fila(
            l,
            icono_de(RED),
            RED.label(),
            if s.busqueda.is_some() || en_marcha {
                situacion(l, RED, respuesta_de(s, RED), s)
                    .help(crate::idioma::dicho(cuenta(s, RED)))
            } else if !s.preferencias.sale_por_algo() {
                dato(l, t!("Arrancando"))
            } else {
                dato(l, por_que_no(SinPreguntar::PorLaVpn))
            },
            en_poco(s, l),
        )
    })
}

/// Civitai no contesta a nadie sin su cuenta.
fn falta_cuenta(s: &State, kind: SourceKind) -> bool {
    kind == SourceKind::Civitai && cuentas::nombre(s, Sitio::Civitai).is_none()
}

/// Cómo está una fuente: las que piden algo o tienen algo que contar van aparte.
fn una(s: &State, kind: SourceKind) -> Una {
    if crate::fuentes_de_serie::apagada(s, kind) {
        // Ni falla ni pide nada: está como la ha dejado la persona, en su familia.
        return Una {
            kind,
            respuesta: respuesta_de(s, kind).cloned(),
            aparte: false,
            apagada: true,
            ayuda: t!("Apagada: no se busca en ella").to_owned(),
            rota: None,
        };
    }
    let respuesta = respuesta_de(s, kind).cloned();
    let motivo = s.busqueda.as_ref().and_then(|b| {
        let motivo = b.sin_preguntar.iter().find(|(k, _)| *k == kind)?.1;
        Some(por_que_no(motivo))
    });
    let ayuda = match (&respuesta, &s.busqueda) {
        (Some(_), _) => cuenta(s, kind),
        (None, Some(_)) => motivo.unwrap_or(t!("No trata esta categoría")).to_owned(),
        (None, None) => String::new(),
    };
    Una {
        aparte: s.chequeo.rota(kind).is_some()
            || matches!(respuesta, Some(Respuesta::Fallo(_)))
            || motivo.is_some()
            || falta_cuenta(s, kind),
        apagada: false,
        rota: rota(s, kind, respuesta.as_ref()).map(Rota::frase),
        kind,
        respuesta,
        ayuda,
    }
}

/// Una frase sola en su bloque.
fn suelto(l: &Lienzo, que: &str) -> El {
    dato(l, que).max_lines(0).py(14.0)
}

/// Plegado: a la vista parecía un fallo de la app.
fn sin_acceso(s: &State, l: &Lienzo) -> El {
    let boton = Button::new(crate::idioma::dicho(if s.ver_sin_acceso {
        t!("Ocultar")
    } else {
        t!("Ver")
    }))
    .variant(ButtonVariant::Ghost)
    .control_size(rune_kit::ControlSize::Small)
    .on_press(|s: &mut State| s.ver_sin_acceso = !s.ver_sin_acceso)
    .build(&l.k)
    .label(crate::idioma::dicho(if s.ver_sin_acceso {
        t!("Ocultar los sitios sin acceso")
    } else {
        t!("Ver los sitios sin acceso")
    }))
    .key("sin-acceso");
    let mut dentro = superficie(l).child(suelto(
        l,
        t!("Son sitios que no admiten consultas automáticas"),
    ));
    let sitios = NO_DISPONIBLES.iter().filter(|_| s.ver_sin_acceso);
    for (kind, motivo) in sitios {
        let clave: Option<El> = None;
        let web = crate::consultor::web_sin_acceso(*kind).map(|web| {
            Button::new(t!("Abrir su web"))
                .variant(ButtonVariant::Ghost)
                .control_size(rune_kit::ControlSize::Small)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    crate::navegador::puente::abrir_web(s, &web, tx);
                })
                .build(&l.k)
                .label(crate::idioma::dicho(tf!(
                    "Abrir la web de {}",
                    kind.label()
                )))
                .key(format!("web-sin-acceso-{}", kind.id()))
        });
        // El motivo va debajo: es largo y, al lado, en estrecho se comía el nombre.
        dentro = dentro.child(linea(l)).child(
            col()
                .w_full()
                .py(10.0)
                .gap(2.0)
                .child(
                    row()
                        .gap(12.0)
                        .items_center()
                        .child(rune::icon(icono_de(*kind), 18.0).color(l.tk.tinta[1]))
                        .child(
                            text(kind.label())
                                .font(l.k.ty.ui)
                                .color(l.tk.tinta[0])
                                .truncate()
                                .grow(1.0)
                                .min_w(0.0),
                        )
                        .children(clave)
                        .children(web),
                )
                .child(dato(l, *motivo).max_lines(0).pl(30.0)),
        );
    }
    con_boton(l, t!("Sin acceso ahora mismo"), Some(boton), dentro)
}

fn sin_su_clave(motivo: &str) -> String {
    tf!("Sin usar hasta leer su clave: {motivo}")
}

fn releer_clave(l: &Lienzo, de: &str) -> El {
    Button::new(t!("Reintentar"))
        .on_press(runtime::releer_llavero)
        .build(&l.k)
        .label(crate::idioma::dicho(tf!(
            "Volver a leer del Llavero lo de {de}"
        )))
        .key("releer-clave")
}

/// Canales RSS: qué trae cada uno y, si falla, por qué.
fn canales(s: &State, l: &Lienzo) -> El {
    let fila = |canal: &Canal| {
        let (id, abre) = (canal.id.clone(), canal.id.clone());
        let sin_clave = s.sin_clave.get(&canal.id);
        let (dicho, mal) = match (sin_clave, s.fallos_canal.get(&canal.id)) {
            (Some(motivo), _) => (sin_su_clave(motivo), true),
            (None, Some(motivo)) => (motivo.clone(), true),
            (None, None) => (
                s.motivos_seguido
                    .get(&canal.id)
                    .map_or_else(|| que_hace(canal), |m| m.frase()),
                false,
            ),
        };
        let nota = if mal {
            estado(l, &icons::ALERTA, dicho.clone(), l.tk.warn)
        } else {
            dato(l, dicho.clone())
        };
        row()
            .key(canal.id.clone())
            .on_secondary_press(menus::al_pulsar(Sobre::Canal(canal.id.clone())))
            .w_full()
            .min_h(l.fila(52.0))
            .py(6.0)
            .gap(12.0)
            .items_center()
            .child(rune::icon(&icons::CANAL, 18.0).color(l.tk.tinta[1]))
            .child(
                col()
                    .key("abrir-canal-suyo")
                    .role("button")
                    .label(crate::idioma::dicho(tf!(
                        "Ver lo que trae el canal {} {dicho}",
                        canal.nombre
                    )))
                    .on_press(move |s: &mut State| crate::canales::dentro::abrir(s, &abre))
                    .hover_fill(l.tk.fill[0])
                    .radius(l.tk.r_ctl)
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        row()
                            .w_full()
                            .gap(6.0)
                            .items_center()
                            .child(
                                text(canal.nombre.clone())
                                    .font(l.k.ty.ui)
                                    .color(l.tk.tinta[0])
                                    .truncate()
                                    .min_w(0.0),
                            )
                            .child(rune::icon(&icons::DESPLEGAR, 12.0).color(l.tk.tinta[2])),
                    )
                    .child(nota),
            )
            .children(sin_clave.map(|_| releer_clave(l, &canal.nombre)))
            .children(
                (sin_clave.is_none() && s.fallos_canal.contains_key(&canal.id)).then(|| {
                    Button::new(t!("Reintentar"))
                        .on_press(|s: &mut State| {
                            runtime::mirar_novedades(s);
                            s.avisar(Tono::Bien, t!("Leyendo otra vez tus canales"));
                        })
                        .build(&l.k)
                        .label(crate::idioma::dicho(tf!(
                            "Leer otra vez el canal {}",
                            canal.nombre
                        )))
                        .key("reintentar-canal")
                }),
            )
            .child(
                IconButton::new(&icons::QUITAR)
                    .variant(IconButtonVariant::GhostMuted)
                    .dice_corto(t!("Quitar"), tf!("Quitar el canal {}", canal.nombre))
                    .on_press(move |s: &mut State| runtime::quitar_canal(s, &id))
                    .build(&l.k),
            )
    };
    let mut filas: Vec<El> = s.preferencias.canales.iter().map(fila).collect();
    if filas.is_empty() {
        filas.push(suelto(
            l,
            t!("Sigue un canal RSS y Undaload te avisará de lo nuevo, o lo descargará solo"),
        ));
    }
    let anadir = Button::new(t!("Añadir canal"))
        .icon(&icons::MAS)
        .on_press(|s: &mut State| runtime::abrir_canal(s))
        .build(&l.k)
        .key("abrir-canal");
    filas.push(row().py(10.0).child(anadir));
    bloque(l, t!("Tus canales RSS"), filas)
}

pub(super) fn que_hace(canal: &Canal) -> String {
    let mut partes = vec![
        if canal.en_pausa {
            t!("En pausa")
        } else if canal.bajar {
            t!("Descarga lo nuevo")
        } else {
            t!("Avisa de lo nuevo")
        }
        .to_owned(),
    ];
    if !canal.regla.contiene.is_empty() {
        partes.push(tf!("con «{}»", canal.regla.contiene));
    }
    if !canal.regla.excluye.is_empty() {
        partes.push(tf!("sin «{}»", canal.regla.excluye));
    }
    if let Some(carpeta) = canal
        .carpeta
        .as_deref()
        .and_then(std::path::Path::file_name)
    {
        partes.push(tf!("en {}", carpeta.to_string_lossy()));
    }
    partes.join(" · ")
}

pub(crate) fn respuesta_de(s: &State, kind: SourceKind) -> Option<&Respuesta> {
    s.busqueda
        .as_ref()
        .and_then(|b| b.fuentes.iter().find(|(k, _)| *k == kind))
        .map(|(_, r)| r)
}

/// Lo que ha contestado ese buscador de la persona, y no los demás.
fn del_buscador<'a>(s: &'a State, id: &str) -> Option<&'a Respuesta> {
    let b = s.busqueda.as_ref()?;
    b.buscadores.iter().find(|(de, _)| de == id).map(|(_, r)| r)
}

pub(crate) fn por_que_no(motivo: SinPreguntar) -> &'static str {
    match motivo {
        SinPreguntar::Origen => t!("No es del origen que has elegido"),
        SinPreguntar::Arrancando => t!("Aún no estaba lista"),
        SinPreguntar::NoArranca => t!("No arranca: en Ajustes dice por qué"),
        SinPreguntar::PorLaVpn => t!("Apagada: no puede ir solo por la VPN o el proxy"),
        SinPreguntar::SinInstalar => t!("Se añade sola al descargar el primer vídeo"),
        SinPreguntar::SinCuenta => t!("Pide entrar con tu cuenta"),
        SinPreguntar::Apagada => t!("Apagada"),
    }
}

/// ¿Tiene algo que contar más largo que una cuenta?
fn fallo(s: &State, kind: SourceKind) -> bool {
    falta_cuenta(s, kind)
        || rota(s, kind, respuesta_de(s, kind)).is_some()
        || matches!(respuesta_de(s, kind), Some(Respuesta::Fallo(_)))
}

/// Qué le pasa, si no lo dice ella: que hoy no conteste o pida ir a su web se cuenta con su motivo.
fn rota(s: &State, kind: SourceKind, respuesta: Option<&Respuesta>) -> Option<Rota> {
    let calla = match respuesta {
        None | Some(Respuesta::Lista(0)) => true,
        Some(Respuesta::Fallo(motivo)) => motivo == crate::consultor::NO_SE_ENTIENDE,
        Some(_) => false,
    };
    s.chequeo.rota(kind).filter(|_| calla)
}

/// La web de una fuente, cuando hace falta que vaya una persona.
fn web_de(s: &State, kind: SourceKind, respuesta: Option<&Respuesta>) -> Option<String> {
    let pide = match respuesta {
        Some(Respuesta::Fallo(motivo)) => {
            motivo == crate::consultor::COMPROBACION || !crate::consultor::es_pasajero(motivo)
        }
        _ => false,
    };
    crate::consultor::web_de_fuente(kind)
        .filter(|_| pide || falta_cuenta(s, kind) || rota(s, kind, respuesta).is_some())
}

/// Lo que contestó, y su web si pide que vaya una persona.
fn con_web(l: &Lienzo, kind: SourceKind, respuesta: Option<&Respuesta>, s: &State) -> El {
    if falta_cuenta(s, kind) {
        let web = crate::consultor::web_de_fuente(kind)
            .expect("Civitai tiene una dirección pública para abrir en el navegador");
        return row()
            .gap(8.0)
            .items_center()
            .child(dato(l, t!("Pide tu cuenta")).grow(1.0))
            .child(
                Button::new(t!("Conectar"))
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        cuentas::conectar(s, Sitio::Civitai, tx);
                    })
                    .build(&l.k)
                    .label(t!("Conectar tu cuenta de Civitai"))
                    .key("conectar-fuente-civitai"),
            )
            .child(
                Button::new(t!("Abrir su web"))
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        crate::navegador::puente::abrir_web(s, &web, tx);
                    })
                    .build(&l.k)
                    .label(t!("Abrir la web de Civitai"))
                    .key("web-civitai"),
            );
    }
    let dice = situacion(l, kind, respuesta, s);
    if crate::rechaza_tor::hay_otro_camino(s, kind) {
        return row()
            .gap(4.0)
            .items_center()
            .flex_wrap()
            .min_w(0.0)
            .shrink()
            .child(dice.shrink())
            .children(super::resultados::por_otro_lado(l, kind));
    }
    let web = web_de(s, kind, respuesta);
    let Some(web) = web else {
        return dice;
    };
    row()
        .gap(8.0)
        .items_center()
        .justify_between()
        .min_w(0.0)
        .shrink()
        .child(dice.shrink())
        .child(
            Button::new(t!("Abrir su web"))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    // En la nuestra, lo que se pulse ya vuelve solo.
                    if !s.preferencias.paginas_aqui {
                        s.avisar_de(
                            Tono::Bien,
                            t!("Abierta en tu navegador"),
                            t!("Para descargarlo aquí, copia su enlace y pégalo, o usa la extensión de Undaload"),
                        );
                    }
                    crate::navegador::puente::abrir_web(s, &web, tx);
                })
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Abrir la web de {}", kind.label())))
                .key(format!("web-{}", kind.id())),
        )
}

/// Qué ha sido de lo que mandó una fuente: «Llegaron 100: 60 en la lista, 30 repetidos…».
fn cuenta(s: &State, kind: SourceKind) -> String {
    let cuenta = s
        .busqueda
        .as_ref()
        .map(|b| *crate::embudo::de(b).de(kind))
        .unwrap_or_default();
    if cuenta.llegaron == 0 {
        return String::new();
    }
    let partes = [
        (cuenta.ensenadas, t!("en la lista")),
        (cuenta.unidas, t!("repetidos")),
        (cuenta.de_otra, t!("de otra categoría")),
        (cuenta.no_es_eso, t!("que quizá no son esto")),
        (cuenta.incumplen, t!("que no cumplen lo pedido")),
        (cuenta.adultos, t!("para adultos")),
        (cuenta.ilegibles, t!("que no se enseñan")),
    ];
    let partes: Vec<String> = partes
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, que)| format!("{} {que}", formato::cantidad(n as u64)))
        .collect();
    tf!(
        "Llegaron {}: {}",
        formato::cantidad(cuenta.llegaron as u64),
        partes.join(", ")
    )
}

fn ayuda_fuente(kind: SourceKind, cuenta: String) -> String {
    let Some(ficha) = kind.ficha() else {
        return cuenta;
    };
    let mut partes = vec![
        rotulo(ficha.uso).into_owned(),
        tf!("Idioma: {}", rotulo(ficha.idioma)),
        tf!("Licencia: {}", rotulo(ficha.licencia)),
    ];
    if !cuenta.is_empty() {
        partes.push(cuenta);
    }
    partes.join("\n")
}

fn situacion(l: &Lienzo, kind: SourceKind, respuesta: Option<&Respuesta>, s: &State) -> El {
    if let Some(rota) = rota(s, kind, respuesta) {
        return estado(l, &icons::ALERTA, con_salida(kind, &rota.frase()), l.tk.bad);
    }
    match respuesta {
        None if let Some(b) = &s.busqueda => {
            let motivo = b.sin_preguntar.iter().find(|(k, _)| *k == kind);
            dato(
                l,
                match motivo {
                    Some((_, motivo)) => por_que_no(*motivo),
                    None if matches!(kind, SourceKind::Torznab | SourceKind::Propio) => {
                        t!("Añadido después de buscar")
                    }
                    None => t!("No trata esta categoría"),
                },
            )
        }
        // «Lista» a secas se lee como «ver la lista».
        None => dato(l, t!("Preparada")),
        Some(Respuesta::Esperando) if s.entorno.infra().baja_su_indice(kind) => {
            dato(l, t!("Descargando su índice"))
        }
        Some(Respuesta::Esperando) => dato(l, t!("Preguntando")),
        Some(Respuesta::Lista(0)) => dato(l, t!("Sin resultados")),
        Some(Respuesta::Lista(1)) => estado(l, &icons::HECHO, t!("1 resultado"), l.tk.ok),
        Some(Respuesta::Lista(n)) => estado(l, &icons::HECHO, tf!("{n} resultados"), l.tk.ok),
        // Esperar no lo arregla: no se promete que vaya a volver.
        Some(Respuesta::Fallo(error)) if error == crate::consultor::BLOQUEADA_AQUI => {
            estado(l, &icons::ALERTA, error.clone(), l.tk.warn)
        }
        Some(Respuesta::Fallo(error)) if crate::consultor::es_pasajero(error) => {
            let sigue_preguntando = s
                .busqueda
                .as_ref()
                .is_some_and(|busqueda| !busqueda.rendidas.contains(&kind));
            let texto = if sigue_preguntando {
                tf!("{}; se reintenta sola", error)
            } else if crate::consultor::espera_pasajera(error).is_some() {
                error.clone()
            } else {
                tf!("{}; vuelve a probar más tarde", error)
            };
            estado(l, &icons::ALERTA, texto, l.tk.warn)
        }
        Some(Respuesta::Fallo(error)) if error == crate::rechaza_tor::RECHAZA => {
            estado(l, &icons::ALERTA, error.clone(), l.tk.warn)
        }
        Some(Respuesta::Fallo(error)) if error == crate::consultor::COMPROBACION => {
            estado(l, &icons::ALERTA, error.clone(), l.tk.warn)
        }
        Some(Respuesta::Fallo(error)) => {
            estado(l, &icons::ALERTA, con_salida(kind, error), l.tk.bad)
        }
    }
}

/// Lo que le pasa y qué hacer. Si tiene web, el paso ya es el botón de al lado; y las de la persona lo dicen ellas.
fn con_salida(kind: SourceKind, que: &str) -> String {
    if kind == SourceKind::Propio || crate::consultor::web_de_fuente(kind).is_some() {
        que.to_owned()
    } else {
        tf!("{que}; vuelve a probar más tarde")
    }
}

/// De qué clase de sitio sale: las marcas son de cada uno y no se imitan.
pub(crate) fn icono_de(kind: SourceKind) -> &'static rune::Icon {
    use SourceKind as F;
    match kind {
        F::ItchIo | F::HomebrewHub | F::MsxDev | F::Mame | F::Aventuras => &icons::JUEGO,

        F::AmbientCg | F::PolyHaven | F::Smithsonian | F::Met | F::OpenGameArt | F::LoopLoop => {
            &icons::RECURSO
        }
        F::Fdroid | F::IzzyOnDroid => &icons::MOVIL,
        F::Modrinth => &icons::JUEGO,
        F::Tiendas => &icons::BOLSA,
        F::Openface | F::HuggingFace | F::Civitai => &icons::MODELO,

        F::InternetArchive | F::DatosGob | F::WorldBank | F::Nasa | F::Gallica => {
            &icons::INSTITUCION
        }
        F::AcademicTorrents | F::Zenodo | F::OpenAlex | F::OpenAire | F::EuropePmc | F::MitOcw => {
            &icons::BIRRETE
        }
        F::Gutenberg
        | F::OpenLibrary
        | F::Wikisource
        | F::PepperCarrot
        | F::FreeProgrammingBooks
        | F::FreeTechBooks
        | F::OpenStax => &icons::LIBRO,

        F::LibriVox => &icons::AURICULARES,
        F::Kiwix | F::WikimediaCommons | F::Geofabrik => &icons::MUNDO,
        F::GitHub | F::GitLab => &icons::CODIGO,

        F::LinuxTracker | F::FossTorrents | F::Sistemas => &icons::DISCO,
        F::Homebrew | F::HomebrewCasks => &icons::PROGRAMA,

        F::PeerTube => &icons::VIDEO,

        F::Mutopia | F::Incompetech | F::Imslp => &icons::MUSICA,

        F::Torznab => &icons::SERVIDOR,

        F::Kenney | F::GoogleFonts | F::Openclipart => &icons::RECURSO,

        F::Propio => &icons::LUPA,
        F::Ed2k => &icons::RED,
    }
}

/// ¿Queda el panel tan justo que un aviso con su botón dejaría el nombre en tres letras?
fn en_poco(s: &State, l: &Lienzo) -> bool {
    ancho_panel(s, l) < l.k.text_size(640.0)
}

/// Una fuente y cómo está; si no caben a la par, `debajo`, en otro renglón.
fn fila(l: &Lienzo, icono: &'static rune::Icon, nombre: &str, valor: El, debajo: bool) -> El {
    let icono = || rune::icon(icono, 18.0).color(l.tk.tinta[1]);
    if debajo {
        return col()
            .key(format!("fuente-{nombre}"))
            .w_full()
            .py(10.0)
            .gap(4.0)
            .child(
                row().gap(10.0).items_center().child(icono()).child(
                    text(nombre.to_owned())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate(),
                ),
            )
            .child(valor.w_full());
    }
    row()
        .key(format!("fuente-{nombre}"))
        .w_full()
        .min_h(l.fila(44.0))
        .gap(12.0)
        .items_center()
        .child(icono())
        .child(
            text(nombre.to_owned())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .truncate()
                .min_w(0.0)
                .grow(1.0),
        )
        .child(valor)
}
