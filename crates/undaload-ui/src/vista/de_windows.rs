//! El cuadro de un juego de Windows: lo que se pregunta, por dónde va y cómo ha quedado.

use std::path::Path;

use crate::errores::Sujeto;
use crate::idioma::text;
use rune::{El, LiveRegion, col, el, row};
use rune_kit::{Button, ButtonVariant};
use undaload_brain::acciones::Panel;
use undaload_engines::windows::Firmante;
use undaload_engines::windows::arreglos::{Apunte, Fue, Sintoma};
use undaload_engines::windows::intentos::Receta;
use undaload_engines::windows::mast;
use undaload_engines::windows::recorrido::{Duda, Fin, Medidas, Motivo, Respuesta};
use undaload_sources::Category;

use super::dialogos::{Partes, botones, cerrar_y_ya, con_salida, pie};
use super::juegos::{avance, parrafo};
use super::piezas::{DIANA, casilla, estado, principal};
use super::portadas::{self, Tema};
use super::{Lienzo, descargas};
use crate::de_windows::{self, DeLaPersona, Estado, Fase, Guardado, Partida, Pregunta, Quedo};
use crate::estampas;
use crate::formato;
use crate::icons;
use crate::programas;
use crate::red::{PorFuera, por_fuera};
use crate::state::{State, Tono};

/// Lo que cambia el cuadro entero.
pub(super) fn cara(s: &State, id: &str) -> String {
    de_windows::partida_de(s, id).map_or_else(String::new, |p| match &p.fase {
        _ if p.cerrando => "cerrando".to_owned(),
        _ if se_elige(p) => "que-le-pasa".to_owned(),
        _ if p.se_dice() => "como-ha-quedado".to_owned(),
        Fase::Pregunta(p) => format!("{p:?}"),
        Fase::Acabado(_) => "acabado".to_owned(),
        Fase::SinArreglo(_) => "sin-arreglo".to_owned(),
        Fase::Abierto { .. } => "abierto".to_owned(),
        Fase::Paso(_) | Fase::PoniendoMast => "paso".to_owned(),
    })
}

/// El juego está quieto o abierto, y no preparándose.
fn se_puede_hablar(p: &Partida) -> bool {
    matches!(
        p.fase,
        Fase::Abierto { .. } | Fase::Acabado(_) | Fase::SinArreglo(_)
    )
}

fn se_elige(p: &Partida) -> bool {
    p.eligiendo && se_puede_hablar(p)
}

pub(super) fn partes(s: &State, l: &Lienzo, id: &str) -> Option<Partes> {
    let p = de_windows::partida_de(s, id)?;
    Some(match &p.fase {
        _ if p.cerrando => cerrando(s, l, id, p),
        _ if se_elige(p) => que_le_pasa(s, l, id, p),
        _ if p.se_dice() => como_ha_quedado(s, l, id, p),
        Fase::SinArreglo(que) => sin_arreglo(s, l, id, p, *que),
        Fase::Pregunta(que) => pregunta(s, l, id, p, que),
        Fase::Paso(_) | Fase::PoniendoMast => en_ello(s, l, id, p),
        Fase::Abierto { pinta } => abierto(s, l, id, p, *pinta),
        Fase::Acabado(fin) => acabado(s, l, id, p, fin),
    })
}

/// Lo alta que es su portada.
const PORTADA: f32 = 48.0;

/// Su portada, la misma de su fila de Descargas, y su nombre.
fn nombre(s: &State, l: &Lienzo, id: &str, p: &Partida) -> El {
    let portada = s.fila_por_id(id).map_or_else(
        || {
            // De uno ya puesto puede no quedar la descarga.
            let obra = estampas::obra(Category::Games, &p.titulo);
            let medidas = [descargas::ancho_de_que_es(PORTADA), PORTADA];
            portadas::portada(s, l, Tema::de(obra, id), medidas, l.tk.r_chip)
        },
        |f| descargas::que_es(s, l, &f, PORTADA),
    );
    let titulo = text(p.titulo.clone())
        .font(l.k.ty.ui_medium)
        .color(l.tk.tinta[0])
        .wrap_anywhere()
        .max_lines(2);
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(el().key("de-que-juego").child(portada))
        .child(col().grow(1.0).min_w(0.0).child(titulo))
}

fn cuerpo(s: &State, l: &Lienzo, id: &str, p: &Partida) -> El {
    col().w_full().gap(12.0).child(nombre(s, l, id, p))
}

fn contesta(l: &Lienzo, id: &str, dicho: &'static str, que: Respuesta, manda: bool) -> El {
    let suyo = id.to_owned();
    let clave = format!("contesta-{que:?}");
    let boton = Button::new(dicho).on_press(move |s: &mut State| {
        de_windows::contestar(s, &suyo, que.clone(), &DeLaPersona::al_pulsar());
    });
    let boton = if manda {
        boton.skin(principal(&l.k, &l.tk))
    } else {
        boton.variant(ButtonVariant::Ghost)
    };
    boton.build(&l.k).key(clave)
}

fn si_o_no(l: &Lienzo, id: &str, no: &'static str, si: &'static str) -> El {
    pie(
        l,
        vec![contesta(l, id, no, Respuesta::No, false)],
        contesta(l, id, si, Respuesta::Si, true),
    )
}

fn pregunta(s: &State, l: &Lienzo, id: &str, p: &Partida, que: &Pregunta) -> Partes {
    let cuerpo = cuerpo(s, l, id, p);
    match que {
        Pregunta::HayParaMac(nombre) => (
            t!("Lo hay para Mac"),
            t!("Va mejor y no hace falta nada más."),
            cuerpo.child(parrafo(
                l,
                &tf!(
                    "{nombre} tiene versión para Mac. Undaload te la busca, o sigues con la de Windows, que puede ir o no."
                ),
            )),
            si_o_no(l, id, t!("Seguir con la de Windows"), t!("Buscar la de Mac")),
        ),
        Pregunta::PonerMast => (
            t!("Falta el programa que lo abre"),
            t!("Se llama Mast, es gratis y va aparte de Undaload."),
            cuerpo
                .child(parrafo(
                    l,
                    &tf!(
                        "Se descarga de su publicación oficial, unos {}, y se comprueba quién lo firma antes de ponerlo en Aplicaciones.",
                        formato::tamano(mast::BYTES)
                    ),
                ))
                .child(parrafo(
                    l,
                    t!("Es libre y muy nuevo: hay juegos que van bien y otros que no arrancan. Si este no va, se te dirá."),
                )),
            si_o_no(l, id, t!("Ahora no"), t!("Ponerlo y seguir")),
        ),
        Pregunta::Duda(d) => duda(s, l, id, cuerpo, d),
    }
}

fn duda(s: &State, l: &Lienzo, id: &str, cuerpo: El, d: &Duda) -> Partes {
    match d {
        Duda::Firma { programa, firmante } => {
            let (bien, dicho) = quien_firma(programa, firmante);
            (
                t!("¿Te fías de este programa?"),
                t!("Es de fuera, y esto solo lo puedes decir tú."),
                cuerpo
                    .child(if bien {
                        estado(l, &icons::HECHO, dicho, l.tk.ok)
                    } else {
                        estado(l, &icons::ALERTA, dicho, l.tk.warn)
                    })
                    .children(programas::de_donde(s, id).map(|t| parrafo(l, &t)))
                    .child(parrafo(
                        l,
                        t!("Se abre encerrado en su carpeta: no llega a tus archivos, a tus claves ni a Internet."),
                    )),
                si_o_no(l, id, t!("No abrirlo"), t!("Abrirlo")),
            )
        }
        Duda::Cual(lista) => (
            t!("¿Cuál es el juego?"),
            t!("Trae varios programas y no está claro."),
            cuerpo.child(
                col()
                    .key("cual-es")
                    .role("list")
                    .label(t!("Programas que trae"))
                    .w_full()
                    .gap(6.0)
                    .children(
                        lista
                            .iter()
                            .enumerate()
                            .map(|(i, r)| uno_de_varios(l, id, i, r)),
                    ),
            ),
            botones(l, None),
        ),
        Duda::SinConexion => (
            t!("Solo a solas y sin conexión"),
            t!("Lo eliges tú, y vale solo para este juego."),
            cuerpo
                .child(parrafo(
                    l,
                    t!("Su protección contra trampas necesita Windows y aquí no carga. Se puede abrir sin ella, con la red cerrada, para jugar a solas."),
                ))
                .child(parrafo(
                    l,
                    t!("No podrás jugar con otros. Si pide entrar en una cuenta para arrancar, no podrá ser."),
                )),
            si_o_no(l, id, t!("No abrirlo"), t!("Abrirlo a solas")),
        ),
        Duda::Poner(c) => (
            t!("Le falta una pieza de Microsoft"),
            t!("Se pone una vez y vale para los demás juegos."),
            cuerpo.child(parrafo(
                l,
                &tf!(
                    "Pide {}. Son {} de la web de Microsoft; al ponerlo aceptas su licencia. Va en la carpeta de los juegos y no cambia nada más de tu Mac.",
                    c.nombre(),
                    formato::tamano(c.bytes())
                ),
            )),
            si_o_no(l, id, t!("Ahora no"), t!("Ponerlo")),
        ),
        Duda::InternetParaInstalar => (
            t!("No se ha instalado sin Internet"),
            t!("De fábrica va con la red cerrada."),
            cuerpo
                .child(parrafo(
                    l,
                    t!("Puede que su instalador descargue el juego al instalarlo. Si le dejas salir a Internet, será solo mientras se instala, y seguirá sin llegar a tus archivos."),
                ))
                .children(por_fuera(s).map(|de| {
                    parrafo(
                        l,
                        match de {
                            PorFuera::DeLaVpn => {
                                t!("Va por la conexión del Mac, no por la VPN que elegiste.")
                            }
                            PorFuera::DelProxy => {
                                t!("Va por la conexión del Mac, no por el proxy que elegiste.")
                            }
                        },
                    )
                })),
            si_o_no(l, id, t!("Dejarlo"), t!("Dejar que se conecte")),
        ),
    }
}

fn quien_firma(programa: &str, f: &Firmante) -> (bool, String) {
    match f {
        Firmante::De(quien) => (true, tf!("«{programa}» lo firma {quien}")),
        Firmante::Nadie => (
            false,
            tf!("Nadie firma «{programa}»: no se puede saber quién lo hizo"),
        ),
        Firmante::Mala => (
            false,
            tf!("La firma de «{programa}» no cuadra: alguien lo ha cambiado después de firmarlo"),
        ),
        Firmante::NoSeSabe => (false, tf!("No se ha podido saber quién firma «{programa}»")),
    }
}

fn uno_de_varios(l: &Lienzo, id: &str, i: usize, ruta: &Path) -> El {
    let suyo = id.to_owned();
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    let donde = ruta.parent().unwrap_or(ruta).display().to_string();
    row()
        .key(format!("cual-{i}"))
        .role("listitem")
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(nombre.clone().into_owned())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .wrap_anywhere(),
                )
                .child(
                    text(formato::partible(&donde))
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[2])
                        .wrap_anywhere(),
                ),
        )
        .child(
            Button::new(t!("Este"))
                .on_press(move |s: &mut State| {
                    let que = Respuesta::Este(i);
                    de_windows::contestar(s, &suyo, que, &DeLaPersona::al_pulsar());
                })
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Abrir {nombre}"))),
        )
}

fn parar(l: &Lienzo, id: &str, dicho: &'static str) -> El {
    let suyo = id.to_owned();
    Button::new(dicho)
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut State| de_windows::parar_juego(s, &suyo))
        .build(&l.k)
        .key("parar-juego")
}

/// Quita el cuadro, y lo que está en marcha sigue.
fn quitar_el_cuadro(l: &Lienzo, dicho: &'static str) -> El {
    Button::new(dicho)
        .on_press(|s: &mut State| s.dialogo = None)
        .build(&l.k)
        .key("cancelar")
}

fn cerrando(s: &State, l: &Lienzo, id: &str, p: &Partida) -> Partes {
    (
        t!("Cerrando el juego"),
        t!("Puede tardar unos segundos."),
        cuerpo(s, l, id, p).children(de_windows::marcha(s, id).map(|m| avance(s, l, &m))),
        cerrar_y_ya(l),
    )
}

fn en_ello(s: &State, l: &Lienzo, id: &str, p: &Partida) -> Partes {
    let cuerpo = cuerpo(s, l, id, p).children(de_windows::marcha(s, id).map(|m| avance(s, l, &m)));
    (
        t!("Preparando el juego"),
        t!("Puedes cerrar este cuadro: sigue solo, y si hay que preguntarte algo te avisa."),
        cuerpo,
        pie(
            l,
            vec![parar(l, id, t!("Dejarlo"))],
            quitar_el_cuadro(l, t!("Cerrar")),
        ),
    )
}

/// La pregunta que solo contesta quien está jugando.
fn va_bien(l: &Lienzo, id: &str) -> El {
    let (si, no) = (id.to_owned(), id.to_owned());
    col()
        .key("va-bien")
        .w_full()
        .gap(8.0)
        .child(
            text(t!("¿Se ve, se oye y responde?"))
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(
                    Button::new(t!("Va bien"))
                        .on_press(move |s: &mut State| {
                            de_windows::juego_funciona(s, &si, true, &DeLaPersona::al_pulsar());
                        })
                        .build(&l.k)
                        .key("va-bien-si"),
                )
                .child(
                    Button::new(t!("No va bien"))
                        .on_press(move |s: &mut State| {
                            de_windows::juego_funciona(s, &no, false, &DeLaPersona::al_pulsar());
                        })
                        .build(&l.k)
                        .key("va-bien-no"),
                ),
        )
}

/// Lo que se ha medido y le dice algo a quien juega. Nada si no hay nada que decir.
fn lo_medido(l: &Lienzo, m: &Medidas) -> Option<El> {
    let imagen = match (m.negra, m.quieta) {
        (Some(true), _) => Some(t!("La imagen está negra").to_owned()),
        (_, Some(true)) => Some(t!("La imagen no se mueve").to_owned()),
        _ => None,
    };
    // Un menú quieto no pinta nada: «0» parecería un fallo.
    let ritmo = m
        .fotogramas
        .filter(|f| *f >= 1.0)
        .map(|f| tf!("Va a {f:.0} imágenes por segundo"));
    let hay: Vec<String> = imagen.into_iter().chain(ritmo).collect();
    (!hay.is_empty()).then(|| parrafo(l, &hay.join(". ")))
}

/// Qué le pasa: con eso se sabe por dónde empezar.
fn que_le_pasa(s: &State, l: &Lienzo, id: &str, p: &Partida) -> Partes {
    let mirar = de_windows::guardado(s, id).is_some_and(|(_, g)| g.mirar);
    let (suyo, otro) = (id.to_owned(), id.to_owned());
    let botones = Sintoma::TODOS.into_iter().map(|que| {
        let suyo = suyo.clone();
        Button::new(de_windows::dicho_de_sintoma(que))
            .on_press(move |s: &mut State| de_windows::reparar_juego(s, &suyo, que))
            .build(&l.k)
            .key(format!("le-pasa-{}", que.clave()))
    });
    let abierto = matches!(p.fase, Fase::Abierto { .. });
    let cuerpo = cuerpo(s, l, id, p)
        .child(
            row()
                .key("que-le-pasa")
                .role("group")
                .label(t!("Qué le pasa"))
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .children(botones),
        )
        .children(abierto.then(|| {
            parrafo(
                l,
                t!("Al elegir, el juego se cierra y se abre otra vez. Guarda antes la partida."),
            )
        }))
        .child(
            casilla(mirar, t!("Dejar que Undaload mida su ventana"))
                .description(t!(
                    "Solo la del juego y solo mientras se arregla: si está negra o quieta. La imagen no sale de tu Mac y se borra"
                ))
                .on_toggle(move |s: &mut State| {
                    de_windows::dejar_mirar(s, &otro, !mirar, &DeLaPersona::al_pulsar());
                })
                .build(&l.k).min_h(DIANA)
                .key("dejar-mirar"),
        );
    (
        t!("¿Qué le pasa al juego?"),
        t!("Se prueba una cosa cada vez, y luego dices cómo ha quedado."),
        cuerpo,
        cerrar_y_ya(l),
    )
}

fn como_ha_quedado(s: &State, l: &Lienzo, id: &str, p: &Partida) -> Partes {
    let cambio = p.prueba.as_ref().map(de_windows::dicho_de_cambio);
    let que = p.sintoma.map(de_windows::dicho_de_sintoma);
    let boton = |clave: &'static str, dicho: &'static str, quedo: Quedo| {
        let suyo = id.to_owned();
        Button::new(dicho)
            .on_press(move |s: &mut State| {
                de_windows::como_ha_quedado(s, &suyo, quedo, &DeLaPersona::al_pulsar());
            })
            .build(&l.k)
            .key(clave)
    };
    let cuerpo = cuerpo(s, l, id, p)
        .children(que.map(|q| parrafo(l, &tf!("Le pasaba esto: {q}"))))
        .children(cambio.map(|c| {
            estado(l, &icons::HECHO, tf!("Abierto {c}"), l.tk.tinta[1])
                .live_region(LiveRegion::Polite)
        }))
        .children(lo_medido(l, &p.medidas))
        .children((p.sintoma == Some(Sintoma::Lento)).then(|| {
            parrafo(
                l,
                t!("Con cada cambio, la primera vez va a tirones mientras prepara los gráficos. Juega un rato antes de decidir."),
            )
        }))
        .child(
            row()
                .key("como-ha-quedado")
                .role("group")
                .label(t!("Cómo ha quedado"))
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(boton("quedo-bien", t!("Ya va bien"), Quedo::Bien))
                .child(boton("quedo-mejor", t!("Mejor, no del todo"), Quedo::Mejor))
                .child(boton("quedo-igual", t!("Igual o peor"), Quedo::Igual)),
        )
        .children(probado_antes(s, l, id));
    let suyo = id.to_owned();
    let atras = Button::new(t!("Dejarlo como estaba"))
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut State| de_windows::volver_atras(s, &suyo))
        .build(&l.k)
        .key("volver-atras");
    (
        t!("¿Cómo ha quedado?"),
        t!("Solo tú puedes darlo por arreglado. Si no lo está, se prueba lo siguiente."),
        cuerpo,
        pie(l, vec![atras], quitar_el_cuadro(l, t!("Cerrar"))),
    )
}

/// Lo que ya se ha probado para esto, sin lo que está puesto ahora.
fn probado_antes(s: &State, l: &Lienzo, id: &str) -> Option<El> {
    let (_, g) = de_windows::guardado(s, id)?;
    let hechos: Vec<&Apunte> = g
        .apuntes
        .iter()
        .filter(|a| a.fue != Fue::SinDecir)
        .collect();
    (!hechos.is_empty()).then(|| {
        col()
            .key("probado-antes")
            .role("list")
            .label(t!("Lo que se ha probado"))
            .w_full()
            .gap(4.0)
            .child(encabezado(l))
            .children(hechos.into_iter().enumerate().map(|(i, a)| {
                let cambio = formato::mayuscula(&de_windows::dicho_de_cambio(&a.cambio));
                let fue = match a.fue {
                    Fue::NoArranca => t!("no arrancó"),
                    Fue::Igual | Fue::SinDecir => t!("igual"),
                    Fue::Mejor => t!("mejor"),
                    Fue::Bien => t!("bien"),
                };
                row()
                    .role("listitem")
                    .w_full()
                    .child(renglon(l, &format!("{}. {cambio}: {fue}", i + 1)))
            }))
    })
}

/// Una línea de una lista, que se parte si no cabe.
fn renglon(l: &Lienzo, dicho: &str) -> El {
    parrafo(l, dicho).min_w(0.0).grow(1.0)
}

fn encabezado(l: &Lienzo) -> El {
    text(t!("Lo que se ha probado"))
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[1])
}

fn sin_arreglo(s: &State, l: &Lienzo, id: &str, p: &Partida, que: Sintoma) -> Partes {
    let mejoro = de_windows::guardado(s, id)
        .is_some_and(|(_, g)| g.apuntes.iter().any(|a| a.fue == Fue::Mejor));
    let queda = if mejoro {
        t!("Se queda con lo que mejor iba. Puedes seguir jugando así.")
    } else {
        t!("Se queda como estaba al principio.")
    };
    let cuerpo = cuerpo(s, l, id, p)
        .child(
            estado(
                l,
                &icons::ALERTA,
                de_windows::dicho_de_sintoma(que),
                l.tk.warn,
            )
            .live_region(LiveRegion::Polite),
        )
        .children(probado_antes(s, l, id))
        .child(parrafo(l, queda))
        .child(otras_salidas(l));
    (
        t!("No se ha podido arreglar"),
        t!("Se ha probado todo lo que se sabe para eso."),
        cuerpo,
        con_salida(l, t!("Cerrar"), otra_vez(l, id, t!("Jugar así"))),
    )
}

fn ya_lo_dijo(s: &State, id: &str) -> bool {
    de_windows::guardado(s, id).is_some_and(|(_, g)| g.estado == Estado::Funciona)
}

fn abierto(s: &State, l: &Lienzo, id: &str, p: &Partida, pinta: bool) -> Partes {
    let dicho = if pinta {
        t!("Está abierto y pinta en su ventana")
    } else {
        t!("Está abierto y tiene ventana. Desde aquí no se sabe si pinta algo")
    };
    let cuerpo = cuerpo(s, l, id, p)
        .child(estado(l, &icons::HECHO, dicho, l.tk.tinta[1]).live_region(LiveRegion::Polite))
        .child(if ya_lo_dijo(s, id) {
            parrafo(l, t!("Funciona: lo has dicho tú"))
        } else {
            va_bien(l, id)
        })
        .children(lo_medido(l, &p.medidas))
        .child(parrafo(
            l,
            t!("Al cerrar el juego desde aquí se pierde lo que no se haya guardado."),
        ));
    (
        t!("Juego abierto"),
        t!("Que arranque no quiere decir que vaya bien: eso lo dices tú."),
        cuerpo,
        pie(
            l,
            vec![parar(l, id, t!("Cerrar el juego"))],
            quitar_el_cuadro(l, t!("Seguir jugando")),
        ),
    )
}

fn otra_vez(l: &Lienzo, id: &str, dicho: &'static str) -> El {
    let suyo = id.to_owned();
    Button::new(dicho)
        .skin(principal(&l.k, &l.tk))
        .on_press(move |s: &mut State| de_windows::jugar(s, &suyo))
        .build(&l.k)
        .key("jugar-otra-vez")
}

fn acabado(s: &State, l: &Lienzo, id: &str, p: &Partida, fin: &Fin) -> Partes {
    let motivo = de_windows::por_que_no(fin)
        .map(|m| estado(l, &icons::ALERTA, m, l.tk.warn).live_region(LiveRegion::Polite));
    let cuerpo = cuerpo(s, l, id, p).children(motivo);
    match fin {
        Fin::Cerrado { caida, .. } => {
            let guardado = de_windows::guardado(s, id).map(|(_, g)| g);
            let cuerpo = cuerpo
                .children((!ya_lo_dijo(s, id)).then(|| va_bien(l, id)))
                .children(
                    guardado
                        .filter(|g| !g.puesto.sin_conexion)
                        .map(|g| internet(s, l, id, g)),
                );
            (
                if *caida {
                    t!("El juego se ha cerrado solo")
                } else {
                    t!("Has cerrado el juego")
                },
                "",
                cuerpo,
                con_salida(l, t!("Cerrar"), otra_vez(l, id, t!("Jugar otra vez"))),
            )
        }
        Fin::NoHayManera { probadas, .. } => (
            t!("No hay manera de que vaya"),
            t!("Se ha probado lo que se sabe. No es culpa tuya ni del archivo."),
            cuerpo
                .child(lo_probado(l, probadas))
                .child(otras_salidas(l)),
            con_salida(l, t!("Cerrar"), buscar_otra(l, p)),
        ),
        Fin::Imposible(m) => (
            no_puede_ser(m),
            t!("Lo que se descargó sigue donde estaba."),
            // Lo que falla por la red o por el disco se arregla repitiendo; lo demás, no.
            if matches!(
                m,
                Motivo::Otro(_) | Motivo::Sitio { .. } | Motivo::NoSeInstala
            ) {
                cuerpo
            } else {
                cuerpo.child(if sin_remedio(m) {
                    parrafo(l, t!("Lo que queda es mirar si hay versión para Mac."))
                } else {
                    otras_salidas(l)
                })
            },
            con_salida(
                l,
                t!("Cerrar"),
                if matches!(
                    m,
                    Motivo::Otro(_) | Motivo::Sitio { .. } | Motivo::NoSeInstala
                ) {
                    otra_vez(l, id, t!("Volver a intentarlo"))
                } else if matches!(m, Motivo::Macos { .. }) {
                    Button::new(t!("Actualizar macOS"))
                        .skin(principal(&l.k, &l.tk))
                        .on_press(actualizar_macos)
                        .build(&l.k)
                        .key("actualizar-macos")
                } else {
                    buscar_otra(l, p)
                },
            ),
        ),
        Fin::ConEsoNo(_) | Fin::Dejado => (t!("Dejado"), "", cuerpo, cerrar_y_ya(l)),
    }
}

/// Lleva a donde macOS se pone al día: eso lo decide la persona.
pub(super) fn actualizar_macos(s: &mut State) {
    if !crate::sistema::abrir_panel(Panel::Actualizacion) {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("No se han podido abrir los Ajustes del Sistema"),
        );
    }
}

/// No lo abre ni CrossOver, ni lo abrirá un Mast mejor.
fn sin_remedio(m: &Motivo) -> bool {
    matches!(
        m,
        Motivo::Proteccion(_) | Motivo::DeAntes | Motivo::Controlador
    )
}

/// Lo que no tiene arreglo se dice de entrada; lo que se arregla repitiendo, no lo parece.
fn no_puede_ser(m: &Motivo) -> &'static str {
    match m {
        _ if sin_remedio(m) => t!("Este juego no se puede abrir en un Mac"),
        Motivo::Macos { .. } => t!("Hace falta un macOS más nuevo"),
        Motivo::Memoria { .. } | Motivo::Falta(_) => {
            t!("Este juego no se puede abrir en este Mac")
        }
        _ => t!("No se ha podido abrir"),
    }
}

fn internet(s: &State, l: &Lienzo, id: &str, g: &Guardado) -> El {
    let suyo = id.to_owned();
    let fuera = por_fuera(s);
    let si = g.sale_a_internet(fuera.is_some());
    casilla(si, t!("Dejarle salir a Internet"))
        .description(match fuera {
            None => t!("Para jugar con otros o entrar en una cuenta. Vale desde la próxima vez"),
            Some(PorFuera::DeLaVpn) => t!(
                "Para jugar con otros o entrar en una cuenta. Vale desde la próxima vez. Va por la conexión del Mac, no por la VPN que elegiste"
            ),
            Some(PorFuera::DelProxy) => t!(
                "Para jugar con otros o entrar en una cuenta. Vale desde la próxima vez. Va por la conexión del Mac, no por el proxy que elegiste"
            ),
        })
        .on_toggle(move |s: &mut State| {
            de_windows::dejar_internet(s, &suyo, !si, &DeLaPersona::al_pulsar());
        })
        .build(&l.k)
        .min_h(DIANA)
        .key("con-internet")
}

/// Con qué se ha abierto cada vez.
fn lo_probado(l: &Lienzo, probadas: &[Receta]) -> El {
    // Se dice qué se hizo y no cómo se llama por dentro. Hay dos maneras de dibujar además de la suya.
    let mut dibujos = Vec::new();
    let dichos: Vec<String> = probadas
        .iter()
        .map(|r| {
            let mut con: Vec<String> = Vec::new();
            if let Some(g) = r.grafico {
                if !dibujos.contains(&g) {
                    dibujos.push(g);
                }
                con.push(if dibujos.first() == Some(&g) {
                    t!("otra manera de dibujar").to_owned()
                } else {
                    t!("una tercera manera de dibujar").to_owned()
                });
            }
            if !r.componentes.is_empty() {
                con.push(t!("piezas que le faltaban").to_owned());
            }
            con.extend(r.version.iter().map(|v| tf!("la versión {v} de Mast")));
            if con.is_empty() {
                return t!("Tal como viene").to_owned();
            }
            let con: Vec<&str> = con.iter().map(String::as_str).collect();
            tf!("Con {}", formato::enumerar(&con))
        })
        .collect();
    col()
        .key("lo-probado")
        .role("list")
        .label(t!("Lo que se ha probado"))
        .w_full()
        .gap(4.0)
        .child(encabezado(l))
        .children(dichos.iter().enumerate().map(|(i, dicho)| {
            row()
                .role("listitem")
                .w_full()
                .child(renglon(l, &format!("{}. {dicho}", i + 1)))
        }))
}

fn otras_salidas(l: &Lienzo) -> El {
    parrafo(
        l,
        t!(
            "Otras salidas: buscar si hay versión para Mac, o CrossOver, que es de pago, tiene prueba gratis y abre otros. Mast también mejora: puede que más adelante vaya."
        ),
    )
}

fn buscar_otra(l: &Lienzo, p: &Partida) -> El {
    let titulo = p.titulo.clone();
    Button::new(t!("Buscar para Mac"))
        .skin(principal(&l.k, &l.tk))
        .on_press(move |s: &mut State| {
            s.dialogo = None;
            crate::que_es::buscar_programa(s, &titulo);
        })
        .build(&l.k)
        .key("buscar-para-mac")
}
