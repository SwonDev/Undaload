//! Los ajustes del asistente: con qué calidad contesta y cuánto recuerda de la conversación.

use crate::idioma::text;
use rune::{El, ScrollSpec, col, row};
use rune_kit::{Button, ButtonVariant, RadioGroup, RadioItem, TextInput};
use undaload_brain::assistant::MachineFacts;
use undaload_brain::eleccion::{self, Calidad, Motor, Opcion};

use super::Lienzo;
use super::dialogos::{Partes, campo_con_titulo, pie};
use super::marea::olita;
use super::piezas::{dato, estado, grupo};
use crate::calidad;
use crate::formato;
use crate::icons;
use crate::modelo::{Contesta, Fila, Modelo, Panorama};
use crate::state::{Dialogo, State};

pub(super) fn partes(
    s: &State,
    l: &Lienzo,
    panorama: Option<&Panorama>,
    todo: bool,
    borrar: Option<Calidad>,
) -> Partes {
    let cerrar = Button::new(t!("Cerrar"))
        .on_press(|s: &mut State| s.dialogo = None)
        .build(&l.k)
        .key("cerrar");
    let titulo = t!("Ajustes de Undine");
    let motor = motor_elegido(s, l);
    let Some(p) = panorama else {
        let mirando = if s.asistente.motor_elegido {
            dato(l, t!("Usas el servidor que has elegido"))
        } else if let Modelo::Impedido(motivo) = &s.modelo {
            text(formato::juntas(&undaload_idioma::frase(motivo)))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .wrap()
        } else {
            row()
                .gap(10.0)
                .items_center()
                .child(olita(l))
                .child(dato(l, t!("Mirando qué puede este Mac")))
        };
        return (
            titulo,
            "",
            col()
                .w_full()
                .gap(18.0)
                .child(mirando)
                .children(cuanto_piensa(s, l))
                .child(cuando_resume(s, l))
                .child(motor),
            row().w_full().justify_end().child(cerrar),
        );
    };
    let mut cuerpo = col().w_full().gap(18.0);
    cuerpo = cuerpo.child(quien_contesta(l, p));
    if p.rebajado {
        cuerpo = cuerpo.child(estado(
            l,
            &icons::ALERTA,
            t!("Va con menos de lo que tenías porque el Mac iba justo de memoria. Elige otra vez para \
             volver a probarlo."),
            l.tk.warn,
        ));
    }
    cuerpo = cuerpo
        .child(calidades(l, p, todo, borrar))
        .child(contextos(l, p, todo))
        .child(cuando_resume(s, l))
        .children(cuanto_piensa(s, l))
        .children(s.equipo.as_ref().map(|este| cada_mac(l, este)))
        .child(motor);
    // Todas las calidades no caben en una ventana baja.
    let alto = (l.alto - 260.0).max(180.0);
    let cuerpo = cuerpo.pb(14.0);
    let cuerpo = col()
        .key("ajustes-asistente")
        .w_full()
        .max_h(alto)
        .scroll(ScrollSpec::default())
        .mask_fade_y(0.0, 0.04)
        .child(cuerpo);
    let ver = Button::new(crate::idioma::dicho(if todo {
        t!("Ver menos")
    } else {
        t!("Ver todas")
    }))
    .variant(ButtonVariant::Ghost)
    .on_press(|s: &mut State| {
        if let Some(Dialogo::Asistente { todo, .. }) = &mut s.dialogo {
            *todo = !*todo;
        }
    })
    .build(&l.k)
    .label(crate::idioma::dicho(if todo {
        t!("Ver solo las tres calidades")
    } else {
        t!("Ver todas las calidades, con cifras")
    }))
    .key("ver-todas");
    let automatico = (!p.automatico).then(|| {
        Button::new(t!("Que decida Undaload"))
            .variant(ButtonVariant::Ghost)
            .on_press(calidad::automatico)
            .build(&l.k)
            .key("automatico")
    });
    (
        titulo,
        t!("Undaload ya ha elegido lo que mejor le va a este Mac. Cámbialo si quieres."),
        cuerpo,
        pie(
            l,
            [Some(ver), automatico].into_iter().flatten().collect(),
            cerrar,
        ),
    )
}

/// Selección explícita de un servidor compatible y detección limitada a puertos de este Mac.
fn motor_elegido(s: &State, l: &Lienzo) -> El {
    let direccion = TextInput::new(&s.direccion_asistente)
        .plain()
        .label(t!("Dirección del servidor"))
        .placeholder(super::piezas::ayuda("http://127.0.0.1:1234/v1"))
        .width(None)
        .on_edit(|s: &mut State| &mut s.direccion_asistente)
        .on_submit(|s: &mut State, _: &mut rune::Tx| calidad::usar_motor_elegido(s))
        .build(&l.k)
        .key("direccion-motor-asistente");
    let modelo = TextInput::new(&s.modelo_asistente)
        .plain()
        .label(t!("Modelo"))
        .placeholder(super::piezas::ayuda(t!(
            "El nombre que anuncia el servidor"
        )))
        .width(None)
        .on_edit(|s: &mut State| &mut s.modelo_asistente)
        .on_submit(|s: &mut State, _: &mut rune::Tx| calidad::usar_motor_elegido(s))
        .build(&l.k)
        .key("modelo-motor-asistente");
    let mut detectados = col().w_full().gap(8.0);
    for (i, motor) in s.motores_asistente.iter().enumerate() {
        let nombre = motor.nombre.clone();
        let base = motor.base.clone();
        let modelos = motor.modelos.clone();
        detectados = detectados.child(
            col()
                .w_full()
                .gap(5.0)
                .child(
                    text(format!("{nombre} · {}", base))
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .wrap(),
                )
                .children(modelos.iter().enumerate().map(|(n, modelo)| {
                    let base = base.clone();
                    let modelo_para_orden = modelo.id.clone();
                    Button::new(crate::idioma::dicho(tf!("Usar «{}»", modelo.nombre)))
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State| {
                            calidad::elegir_motor_detectado(
                                s,
                                base.clone(),
                                modelo_para_orden.clone(),
                            );
                        })
                        .build(&l.k)
                        .label(crate::idioma::dicho(tf!(
                            "Usar el modelo {} de {nombre}",
                            modelo.nombre
                        )))
                        .key(format!("motor-detectado-{i}-{n}"))
                })),
        );
    }
    if s.motores_asistente.is_empty() {
        let texto = if s.buscando_motores_asistente {
            t!("Buscando en puertos conocidos de este Mac…")
        } else {
            t!(
                "No se encontró un servidor local conocido. Si el motor está encendido, escribe su dirección."
            )
        };
        detectados = detectados.child(
            text(texto)
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .wrap(),
        );
    }
    let volver = s.preferencias.motor_asistente_elegido.then(|| {
        Button::new(t!("Volver al motor de Undaload"))
            .variant(ButtonVariant::Ghost)
            .on_press(calidad::usar_motor_de_undaload)
            .build(&l.k)
            .key("motor-undaload")
    });
    col()
        .w_full()
        .gap(8.0)
        .child(grupo(l, t!("Usar otro motor local o de casa")))
        .child(
            text(t!("Consulta solo puertos conocidos de este Mac al abrir estos ajustes. También puedes escribir la dirección de un equipo de casa."))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .wrap(),
        )
        .child(detectados)
        .children(crate::ya_hay::se_puede_quitar(s).map(|bytes| {
            super::asistente::quitar_lo_bajado(l, bytes)
        }))
        .child(campo_con_titulo(l, t!("Dirección del servidor"), direccion))
        .child(campo_con_titulo(l, t!("Modelo"), modelo))
        .child(
            text(t!("El servidor elegido recibe lo que escribas, el contexto de la conversación, el texto de los archivos y las páginas que le pidas leer, y la descripción de las herramientas de Undaload. Si la dirección empieza por http://, la conexión no va cifrada. A un servidor de Internet se le habla por la VPN que tengas elegida y, con la búsqueda privada puesta, por Tor. Si el modelo no admite herramientas, podrá conversar, pero no buscar ni mandar descargas o cambiar ajustes."))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .wrap(),
        )
        .child(
            Button::new(t!("Usar este servidor"))
                .disabled(
                    s.direccion_asistente.text.trim().is_empty()
                        || s.modelo_asistente.text.trim().is_empty(),
                )
                .on_press(calidad::usar_motor_elegido)
                .build(&l.k)
                .key("usar-motor-elegido"),
        )
        .children(volver)
}

/// Qué motor contesta ahora y con cuánta memoria.
fn quien_contesta(l: &Lienzo, p: &Panorama) -> El {
    textos! { const ELIGE: &str = t!("Si eliges aquí, Undaload usará siempre el suyo."); }
    let (que, detalle) = match p.contesta {
        Contesta::Gestor => (
            t!("Contesta el gestor de modelos de este Mac").to_owned(),
            tf!("Es el que ya usan otros programas, y la memoria la decide él. {ELIGE}"),
        ),
        Contesta::Propio {
            ajuste,
            memoria,
            en_su_lugar,
        } => {
            let motor = match ajuste.motor {
                Motor::Splash => t!("Splash"),
                Motor::Llama => "llama-server",
            };
            let detalle = if en_su_lugar {
                t!(
                    "Al gestor de modelos de este Mac no le cabe entero, así que lo sirvo yo: el mismo modelo y la misma \
                 calidad, leyendo más del disco. Lo suelto a los cinco minutos sin preguntas."
                )
            } else {
                t!("Es el de Undaload. Suelta la memoria al rato sin preguntas.")
            };
            (
                tf!("Contesta {motor}, con {} de memoria", en_gb(memoria)),
                detalle.to_owned(),
            )
        }
        Contesta::Nadie if p.ajeno => (
            t!("Contestará el gestor de modelos de este Mac").to_owned(),
            tf!(
                "Se carga con la primera pregunta. Si no le cabe, lo hará Undaload con menos memoria. {ELIGE}"
            ),
        ),
        Contesta::Nadie => (
            t!("Ahora no hay ningún modelo cargado").to_owned(),
            t!("Se carga con la primera pregunta.").to_owned(),
        ),
    };
    col()
        .key("quien-contesta")
        .role("status")
        .w_full()
        .gap(2.0)
        .child(text(que).font(l.k.ty.ui_medium).color(l.tk.tinta[0]).wrap())
        .child(nota(l, &detalle))
}

/// «13,3 GB».
fn en_gb(mib: u32) -> String {
    format!("{:.1} GB", f64::from(mib) / 1024.0).replace('.', ",")
}

fn nota(l: &Lienzo, que: &str) -> El {
    text(que).font(l.k.ty.ui).color(l.tk.tinta[1]).wrap()
}

/// Nombre de una calidad: el sencillo y, si se ven todas, también el técnico.
fn nombre(f: &Fila, todo: bool) -> String {
    let sigla = || {
        let q = f.opcion.ajuste.calidad.datos();
        let sigla = q.sigla.trim_start_matches("AD-");
        if q.repo.starts_with("AtomicChat/") {
            tf!("{sigla} · versión anterior")
        } else {
            sigla.to_owned()
        }
    };
    let sencillo = f.opcion.nivel.map(|n| n.nombre());
    let mut nombre = match (sencillo, todo) {
        (Some(n), false) => n.to_owned(),
        (Some(n), true) => format!("{n} · {}", sigla()),
        (None, _) => sigla(),
    };
    if f.opcion.recomendada {
        nombre.push_str(t!(" (recomendado)"));
    }
    nombre
}

fn explicacion(f: &Fila, todo: bool) -> String {
    if let Some(motivo) = &f.impide {
        return motivo.clone();
    }
    let disco = if f.en_disco && f.por_bajar == 0 {
        t!("ya está en el disco").to_owned()
    } else {
        tf!("se descargan {}", formato::tamano(f.por_bajar))
    };
    format!("{} · {disco}", calidad::que_esperar(f, todo))
}

/// Qué lleva cada Mac, con este señalado.
fn cada_mac(l: &Lienzo, este: &MachineFacts) -> El {
    let filas = eleccion::cada_mac(este).into_iter().map(|m| {
        let (peso, tinta) = if m.este {
            (l.k.ty.ui_medium, l.tk.tinta[0])
        } else {
            (l.k.ty.ui, l.tk.tinta[1])
        };
        let cual = if m.este {
            tf!("{} · este Mac", m.cual)
        } else {
            m.cual.to_owned()
        };
        let nombre = &m.ajuste.calidad.pesos().nombre;
        let lleva = match m.quiza {
            Some(grande) => tf!(
                "{}, si va bien; si no, {nombre}",
                grande.calidad.pesos().nombre
            ),
            None => format!("{nombre} · {}", formato::tamano(m.bytes)),
        };
        row()
            .key(format!("mac-{}", m.cual))
            .role("listitem")
            .w_full()
            .gap(12.0)
            .flex_wrap()
            .child(
                text(cual)
                    .font(peso)
                    .color(tinta)
                    .wrap()
                    .min_w(200.0)
                    .grow(1.0),
            )
            .child(text(lleva).font(peso).color(tinta).wrap())
    });
    col()
        .key("cada-mac")
        .w_full()
        .gap(10.0)
        .child(grupo(l, t!("Qué modelo lleva cada Mac")))
        .child(col().role("list").w_full().gap(8.0).children(filas))
}

/// Una opción con su aclaración, con aire entre líneas: la de fábrica las pega si ocupa dos.
fn opcion(l: &Lienzo, nombre: String, explicacion: String, elegida: bool) -> RadioItem {
    let textos = col()
        .gap(2.0)
        .min_w(0.0)
        .child(
            text(nombre.clone())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap(),
        )
        .child(
            text(formato::juntas(&explicacion))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .wrap(),
        );
    RadioItem::new(nombre, elegida)
        .description(explicacion)
        .content(textos)
}

fn calidades(l: &Lienzo, p: &Panorama, todo: bool, borrar: Option<Calidad>) -> El {
    let visibles: Vec<&Fila> = p
        .filas
        .iter()
        .filter(|f| {
            let suya = f.opcion.ajuste.calidad;
            // Las de antes, solo a quien las tenga.
            let todas = todo && (f.en_disco || !suya.datos().reserva);
            todas || f.opcion.nivel.is_some() || suya == p.vigente.calidad
        })
        .collect();
    let mut grupo_de = RadioGroup::new()
        .key("calidad-asistente")
        .label(t!("Calidad"))
        .hide_label()
        .gap(14.0);
    for f in &visibles {
        let elegida = f.opcion.ajuste.calidad == p.vigente.calidad;
        let fila = (*f).clone();
        grupo_de = grupo_de.item(
            opcion(l, nombre(f, todo), explicacion(f, todo), elegida)
                .key(format!("calidad-{}", f.opcion.ajuste.calidad.datos().sigla))
                .aria_disabled(f.impide.is_some() && !elegida)
                .on_select(move |s: &mut State| calidad::elegir(s, &fila)),
        );
    }
    let sobran = visibles.iter().filter_map(|f| {
        let bytes = f.borrable?;
        Some(sobra(l, f, bytes, todo, borrar))
    });
    col()
        .w_full()
        .gap(10.0)
        .child(grupo(l, t!("Calidad")))
        .child(grupo_de.build(&l.k))
        .children(sobran)
}

/// Una calidad que está en el disco sin usarse, con lo que se recupera al borrarla.
fn sobra(l: &Lienzo, f: &Fila, bytes: u64, todo: bool, borrar: Option<Calidad>) -> El {
    let calidad = f.opcion.ajuste.calidad;
    let sigla = &calidad.datos().sigla;
    let seguro = borrar == Some(calidad);
    let que = f
        .opcion
        .nivel
        .map_or_else(|| sigla.clone(), |n| n.nombre().to_owned());
    let que = if todo { sigla.clone() } else { que };
    let boton = Button::new(crate::idioma::dicho(if seguro {
        t!("Sí, borrar")
    } else {
        t!("Borrar")
    }))
    .variant(if seguro {
        ButtonVariant::Outline
    } else {
        ButtonVariant::Ghost
    })
    .on_press(move |s: &mut State| {
        if seguro {
            crate::calidad::borrar(s, calidad);
        } else if let Some(Dialogo::Asistente { borrar, .. }) = &mut s.dialogo {
            *borrar = Some(calidad);
        }
    })
    .build(&l.k)
    .label(crate::idioma::dicho(tf!(
        "Borrar la calidad {que} del disco"
    )))
    .key(format!("borrar-{sigla}"));
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            dato(
                l,
                if seguro {
                    tf!("¿Borrar «{que}»? Para volver a usarla habrá que descargarla")
                } else {
                    tf!("«{que}» ya no se usa y ocupa {}", formato::tamano(bytes))
                },
            )
            .max_lines(0)
            .grow(1.0)
            .min_w(0.0),
        )
        .child(boton)
}

/// Cuánto piensa antes de contestar. Con un modelo del que no se sabe cómo pedírselo no sale.
fn cuanto_piensa(s: &State, l: &Lienzo) -> Option<El> {
    let ahora = calidad::cuanto_piensa(s)?;
    let mut opciones = RadioGroup::new()
        .key("cuanto-piensa")
        .label(t!("Cuánto piensa antes de contestar"))
        .hide_label()
        .gap(14.0);
    for (cual, nombre, explica) in [
        ("low", t!("Poco"), t!("Contesta antes, y se equivoca más")),
        (
            "high",
            t!("Bastante"),
            t!("Lo recomendado para este modelo"),
        ),
        (
            "xhigh",
            t!("Todo lo que puede"),
            t!("Tarda más. Para encargos difíciles"),
        ),
    ] {
        opciones = opciones.item(
            opcion(l, nombre.to_owned(), explica.to_owned(), cual == ahora)
                .key(format!("piensa-{cual}"))
                .on_select(move |s: &mut State| calidad::elegir_cuanto_piensa(s, cual)),
        );
    }
    let todo = col()
        .w_full()
        .gap(10.0)
        .child(grupo(l, t!("Cuánto piensa antes de contestar")))
        .child(opciones.build(&l.k));
    Some(todo)
}

/// Cuándo se queda con un resumen de lo primero que se habló.
fn cuando_resume(s: &State, l: &Lienzo) -> El {
    let suyo = s.preferencias.resume_asistente;
    let mut opciones = RadioGroup::new()
        .key("cuando-resume")
        .label(t!("Cuándo resume lo hablado"))
        .hide_label()
        .gap(14.0);
    for tokens in calidad::CUANDO_RESUME {
        let paginas = calidad::paginas(tokens);
        let (nombre, explica) = match tokens {
            0 => (
                t!("Automático"),
                t!("Al acabar una tarea, si la charla ya es muy larga o empieza a escribir despacio").to_owned(),
            ),
            100_000 => (
                t!("Pronto"),
                tf!("Desde unas {paginas} páginas. Contesta más ligera y se queda con menos detalle"),
            ),
            _ => (
                t!("Lo más tarde que pueda"),
                tf!("Desde unas {paginas} páginas, si caben. Se queda con más detalle y contesta más despacio"),
            ),
        };
        opciones = opciones.item(
            opcion(l, nombre.to_owned(), explica, tokens == suyo)
                .key(format!("resume-{tokens}"))
                .on_select(move |s: &mut State| calidad::elegir_cuando_resume(s, tokens)),
        );
    }
    col()
        .w_full()
        .gap(10.0)
        .child(grupo(l, t!("Cuándo resume lo hablado")))
        .child(
            text(t!(
                "No se borra nada: en la conversación sigue todo tal como se dijo."
            ))
            .font(l.k.ty.body)
            .color(l.tk.tinta[1])
            .wrap(),
        )
        .child(opciones.build(&l.k))
}

fn contextos(l: &Lienzo, p: &Panorama, todo: bool) -> El {
    let serie = p.contextos.iter().find(|o| o.recomendada);
    // De entrada, tres: menos, lo recomendado y lo máximo que puede ser aquí.
    let maximo = p.contextos.iter().rev().find(|o| o.motivo.is_none());
    let maximo = maximo.map(|o| o.ajuste.contexto);
    let se_ve = |o: &Opcion| {
        let suyo = o.ajuste.contexto;
        todo || o.recomendada
            || suyo == p.vigente.contexto
            || suyo == 32 * 1024
            || Some(suyo) == maximo
    };
    let explica = |o: &Opcion| match o.motivo {
        Some(motivo) => motivo.mensaje(),
        None if o.recomendada => t!("Lo recomendado en este Mac"),
        None => serie.map_or("", |serie| calidad::coste_del_contexto(o, serie)),
    };
    let mut opciones = RadioGroup::new()
        .key("contexto-asistente")
        .label(t!("Cuánto recuerda de la conversación"))
        .hide_label()
        .gap(14.0);
    for o in p.contextos.iter().filter(|o| se_ve(o)) {
        let contexto = o.ajuste.contexto;
        let elegido = contexto == p.vigente.contexto;
        opciones = opciones.item(
            opcion(
                l,
                tf!("Unas {} páginas", calidad::paginas(contexto)),
                if todo {
                    tf!("{}K tokens · {}", contexto / 1024, explica(o))
                } else {
                    explica(o).to_owned()
                },
                elegido,
            )
            .key(format!("contexto-{contexto}"))
            .aria_disabled(o.motivo.is_some() && !elegido)
            .on_select(move |s: &mut State| calidad::elegir_contexto(s, contexto)),
        );
    }
    col()
        .w_full()
        .gap(10.0)
        .child(grupo(l, t!("Cuánto recuerda de la conversación")))
        .children(
            calidad::lo_que_lee_este_mac(p)
                .map(|dice| text(dice).font(l.k.ty.body).color(l.tk.tinta[1]).wrap()),
        )
        .child(opciones.build(&l.k))
}
