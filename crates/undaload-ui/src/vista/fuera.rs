//! Undaload fuera de su ventana, en Ajustes: Spotlight, Atajos, el widget y los navegadores.

use crate::errores::Sujeto;
use crate::idioma::text;
use rune::{El, Tx, col, row};
use rune_kit::{Button, ButtonVariant};

use super::Lienzo;
use super::ajustes::{Ajuste, Apartado, Grupo, Mando, fila, fila_con_mas, interruptor};
use super::dialogos::{Partes, con_salida};
use super::piezas::principal;
use crate::fuera::navegadores::Familia;
use crate::fuera::{self, navegadores};
use crate::runtime;
use crate::state::{Dialogo, State, Tono};
use undaload_engines::fallos::HaFallado as _;

/// Sus dos grupos, en «En el Mac».
pub(super) fn en_ajustes(s: &State, l: &Lienzo) -> Vec<Grupo> {
    let de = Apartado::Mac;
    let mut grupos = vec![Grupo::nuevo(
        de,
        t!("Spotlight, Atajos y widgets"),
        del_sistema(s, l),
    )];
    if !s.fuera.navegadores.is_empty() {
        grupos.push(Grupo::nuevo(
            de,
            t!("Desde el navegador"),
            navegadores_de(s, l),
        ));
    }
    grupos
}

fn del_sistema(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    textos! { const NOMBRE: &str = t!("Tu Biblioteca en Spotlight"); }
    let mut filas = vec![
        fila_con_mas(
            s,
            l,
            *NOMBRE,
            t!("Lo que tienes, con su portada"),
            t!("Lo que pides con la búsqueda privada no sale nunca. Lo de adultos, solo si lo enciendes en «Privacidad»."),
            interruptor(l, *NOMBRE, s.preferencias.en_spotlight, |s| {
                runtime::preferir(s, |p| p.en_spotlight = !p.en_spotlight);
            }),
        )
        .tambien(t!("buscador del mac")),
    ];
    let dudosos = s.fuera.dudosos;
    if s.preferencias.en_spotlight && dudosos > 0 {
        let nombre = match dudosos {
            1 => t!("Un archivo de antes no sale").to_owned(),
            n => tf!("{n} archivos de antes no salen"),
        };
        filas.push(
            fila(
                l,
                &nombre,
                t!("No consta si se descargaron con la búsqueda privada: antes no se apuntaba"),
                Button::new(t!("Que salgan"))
                    .on_press(fuera::aclarar)
                    .build(&l.k)
                    .label(t!(
                        "Que salgan también en Spotlight, en Atajos y en el widget"
                    ))
                    .key("aclarar-dudosos"),
            )
            .tambien("spotlight"),
        );
    }
    filas.push(
        fila_con_mas(
            s,
            l,
            t!("Atajos y Siri"),
            t!("Buscar, añadir un enlace, pausar o abrir algo tuyo"),
            t!("También seguir, dejar algo para esta noche y saber qué se está descargando. Siri lo hace con el nombre que le pongas al atajo."),
            Button::new(t!("Abrir Atajos"))
                .on_press(|s: &mut State, tx: &mut Tx| {
                    if tx.open_path("/System/Applications/Shortcuts.app").ha_fallado("macOS") {
                        s.avisar(Tono::Mal(Sujeto::LaApp), t!("No se pudo abrir Atajos"));
                    }
                })
                .build(&l.k)
                .key("abrir-atajos"),
        )
        .tambien("automatizar"),
    );
    filas.push(
        fila_con_mas(
            s,
            l,
            t!("Widget y Centro de control"),
            t!("Cuánto falta, qué sale hoy, el modo tranquilo y la búsqueda privada"),
            t!("En el escritorio, botón derecho y «Editar widgets»; en el Centro de control, «Editar controles». Busca Undaload."),
            row(),
        )
        .tambien("escritorio"),
    );
    filas
}

fn navegadores_de(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    s.fuera
        .navegadores
        .iter()
        .map(|n| {
            let (id, nombre) = (n.cual.id, n.cual.nombre);
            let pasos = |rotulo: &'static str| {
                Button::new(crate::idioma::dicho(rotulo))
                    .on_press(move |s: &mut State| abrir_pasos(s, id))
                    .build(&l.k)
            };
            let (nota, control): (_, Mando) = match (n.cual.familia, n.conectado) {
                (Familia::Safari, _) => (
                    t!("La extensión va dentro de la app: se enciende en los Ajustes de Safari"),
                    pasos(t!("Cómo se enciende"))
                        .label(t!("Cómo se enciende en Safari"))
                        .key("pasos-safari")
                        .into(),
                ),
                (_, true) => (
                    t!("Conectado. Si falta añadir la extensión, sigue los pasos"),
                    Mando::ancho(
                        row()
                            .gap(8.0)
                            .child(
                                pasos(t!("Ver los pasos"))
                                    .label(crate::idioma::dicho(tf!("Ver los pasos para {nombre}")))
                                    .key(format!("pasos-{id}")),
                            )
                            .child(
                                Button::new(t!("Desconectar"))
                                    .variant(ButtonVariant::Ghost)
                                    .on_press(move |s: &mut State| {
                                        navegadores::desconectar(s, id);
                                    })
                                    .build(&l.k)
                                    .label(crate::idioma::dicho(tf!("Desconectar {nombre}")))
                                    .key(format!("desconectar-{id}")),
                            ),
                    ),
                ),
                (Familia::Firefox, false) => (
                    t!("«Descargar con Undaload» en enlaces y vídeos. Al cerrar Firefox hay que añadirla otra vez: solo deja fijas las que firma Mozilla"),
                    conectar(l, id, nombre).into(),
                ),
                (Familia::Chromium, false) => (
                    t!("«Descargar con Undaload» en enlaces, magnets, torrents y vídeos"),
                    conectar(l, id, nombre).into(),
                ),
            };
            fila(l, nombre, nota, control).tambien(t!("extensión complemento navegador"))
        })
        .collect()
}

fn conectar(l: &Lienzo, id: &'static str, nombre: &str) -> El {
    Button::new(t!("Conectar"))
        .on_press(move |s: &mut State| {
            navegadores::conectar(s, id, abrir_pasos);
        })
        .build(&l.k)
        .label(crate::idioma::dicho(tf!("Conectar {nombre}")))
        .key(format!("conectar-{id}"))
}

fn abrir_pasos(s: &mut State, id: &'static str) {
    s.abrir(Dialogo::Navegador { id });
}

/// Los pasos que quedan por hacer en el navegador.
pub(super) fn cuadro(l: &Lienzo, id: &'static str) -> Option<Partes> {
    let cual = navegadores::CONOCIDOS.iter().find(|c| c.id == id)?;
    let pasos = cual.pasos().iter().enumerate().map(|(i, paso)| {
        row()
            .w_full()
            .gap(12.0)
            .items_start()
            .child(
                text(format!("{}", i + 1))
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.accent)
                    .w(12.0),
            )
            .child(
                text(undaload_idioma::texto(paso))
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[1])
                    .wrap()
                    .min_w(0.0)
                    .grow(1.0),
            )
    });
    let copiar = (!cual.pagina.is_empty()).then(|| {
        row().child(
            Button::new(t!("Copiar la dirección"))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    tx.copy(cual.pagina.to_owned());
                    s.avisar_de(Tono::Bien, t!("Copiada"), cual.pagina);
                })
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Copiar {}", cual.pagina)))
                .key("copiar-pagina"),
        )
    });
    let cuerpo = col().w_full().gap(14.0).children(pasos).children(copiar).child(
        text(t!("La extensión no mira las páginas por su cuenta, ni manda cookies ni contraseñas. Solo habla con la app de este Mac, y nada se descarga sin que lo digas."))
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[2])
            .wrap(),
    );
    let ultimo = if cual.familia == Familia::Safari {
        Button::new(t!("Abrir Ajustes de Safari"))
    } else {
        Button::new(t!("Ver la carpeta"))
    }
    .skin(principal(&l.k, &l.tk))
    .on_press(move |s: &mut State| {
        navegadores::ensenar(s, id);
    })
    .build(&l.k)
    .key("ensenar-extension");
    let pie = con_salida(l, t!("Cerrar"), ultimo);
    // El título de Safari ya dice cuál es.
    let (titulo, nombre) = match cual.familia {
        Familia::Safari => (t!("Encender la extensión en Safari"), ""),
        _ => (t!("Añadir la extensión a tu navegador"), cual.nombre),
    };
    Some((titulo, nombre, cuerpo, pie))
}
