//! Los cuadros de la Biblioteca: otro nombre, colecciones, etiquetas, qué hacer con lo que se suelta, vaciar
//! la Papelera y cómo quedarían las carpetas.

use crate::idioma::text;
use rune::{Align, El, GrowthSpec, ScrollSpec, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, Checkbox, TextInput};
use undaload_engines::manager::Parecido;

use super::ficha_pulsable;
use crate::biblioteca;
use crate::biblioteca::acciones::{self, Cuadro};
use crate::biblioteca::enteros::{self, Roto};
use crate::biblioteca::organizar::{self, Plan, Propuesta};
use crate::biblioteca::patron::Hueco;
use crate::formato;
use crate::icons;
use crate::state::{Dialogo, State};
use crate::visor::Con;
use crate::vista::Lienzo;
use crate::vista::dialogos::{Partes, botones, con_tope, hueco};
use crate::vista::piezas::{DIANA, ayuda, casilla, dato, linea, peligro, principal};

pub(in crate::vista) fn partes(s: &State, l: &Lienzo, cuadro: &Cuadro) -> Partes {
    match cuadro {
        Cuadro::Nombre { id, fallo, .. } => nombre(s, l, *id, fallo.as_deref()),
        Cuadro::Rotos {
            rotos,
            bien,
            sin_saber,
        } => no_enteros(l, rotos, *bien, sin_saber),
        Cuadro::Nombres { ids, patron } => nombres(s, l, ids, &patron.text),
        Cuadro::ACual { ids, nueva } => a_cual(s, l, ids, &nueva.text),
        Cuadro::NombreDeColeccion { id, .. } => de_coleccion(s, l, id.is_some()),
        Cuadro::Etiquetas { puestas, .. } => etiquetas(s, l, puestas),
        Cuadro::Traer { rutas, carpetas } => traer(l, rutas, *carpetas),
        Cuadro::Soltado {
            rutas,
            abrir,
            guardar,
            compartir,
            juego,
        } => soltado(l, rutas, *abrir, juego.is_some(), *guardar, *compartir),
        Cuadro::Faltan { vieja, hay } => faltan(l, vieja, hay),
        Cuadro::Vaciar { apuntes, bytes } => vaciar(s, l, apuntes, *bytes),
        Cuadro::Obra(c) => super::obra::corregir(s, l, c),
        Cuadro::Suyo(c) => super::suyos::corregir(s, l, c),
        Cuadro::Organizar(plan) => ordenar(s, l, plan),
        Cuadro::Vistos => super::vistos::partes(s, l),
        Cuadro::Servidor(e) => super::servidor::partes(l, e),
        Cuadro::Certificado { cual, .. } => super::servidor::certificado(l, cual),
    }
}

/// El texto que se está escribiendo en el cuadro.
fn escrito(s: &mut State) -> &mut rune::TextEdit {
    match &mut s.dialogo {
        Some(Dialogo::Biblioteca(
            Cuadro::Nombre { texto, .. }
            | Cuadro::Nombres { patron: texto, .. }
            | Cuadro::NombreDeColeccion { texto, .. }
            | Cuadro::ACual { nueva: texto, .. }
            | Cuadro::Etiquetas { nueva: texto, .. },
        )) => texto,
        // El campo solo está con su cuadro delante.
        _ => &mut s.biblioteca.buscar,
    }
}

fn campo(
    s: &State,
    l: &Lienzo,
    clave: &'static str,
    nombre: &str,
    dentro: &str,
    hacer: fn(&mut State),
) -> El {
    let texto = match &s.dialogo {
        Some(Dialogo::Biblioteca(
            Cuadro::Nombre { texto, .. }
            | Cuadro::Nombres { patron: texto, .. }
            | Cuadro::NombreDeColeccion { texto, .. }
            | Cuadro::ACual { nueva: texto, .. }
            | Cuadro::Etiquetas { nueva: texto, .. },
        )) => texto,
        _ => &s.biblioteca.buscar,
    };
    let campo = TextInput::new(texto)
        .plain()
        .label(crate::idioma::dicho(nombre.to_owned()))
        .placeholder(ayuda(dentro))
        .width(None)
        .on_edit(escrito)
        .on_submit(move |s: &mut State, _: &mut Tx| hacer(s))
        .build(&l.k)
        .key(clave);
    hueco(l, campo)
}

fn aceptar(l: &Lienzo, nombre: &str, hacer: fn(&mut State)) -> El {
    Button::new(crate::idioma::dicho(nombre.to_owned()))
        .skin(principal(&l.k, &l.tk))
        .on_press(hacer)
        .build(&l.k)
        .key("aceptar-biblioteca")
}

fn nombre(s: &State, l: &Lienzo, id: i64, fallo: Option<&str>) -> Partes {
    let extension = s
        .biblioteca
        .ficha(id)
        .and_then(|f| f.e.ruta.extension())
        .map(|e| tf!("Sigue siendo un archivo «.{}».", e.to_string_lossy()));
    (
        t!("Cambiar el nombre"),
        t!("Cambia en el disco. Si se comparte, se sigue compartiendo igual."),
        col()
            .w_full()
            .gap(8.0)
            .child(campo(
                s,
                l,
                "nombre-biblioteca",
                t!("Nombre"),
                t!("Nombre"),
                acciones::renombrar,
            ))
            .children(extension.map(|e| dato(l, e).color(l.tk.tinta[2])))
            .children(fallo.map(|f| {
                text(f.to_owned())
                    .role("alert")
                    .font(l.k.ty.text_small)
                    .color(l.tk.bad)
                    .wrap()
            })),
        botones(l, aceptar(l, t!("Cambiar"), acciones::renombrar)),
    )
}

/// Los que no están enteros: qué le pasa a cada uno y, si tiene arreglo aquí, cuál.
fn no_enteros(l: &Lienzo, rotos: &[Roto], bien: usize, sin_saber: &str) -> Partes {
    let uno = |(i, r): (usize, &Roto)| {
        let arreglar = r.arreglo.map(|a| {
            Button::new(a.nombre())
                .control_size(rune_kit::ControlSize::Small)
                .on_press(move |s: &mut State| enteros::arreglar(s, i))
                .build(&l.k)
                .label(crate::idioma::dicho(format!("{} {}", a.nombre(), r.cual)))
                .key(format!("arreglar-{i}"))
        });
        let dicho = col()
            .min_w(0.0)
            .gap(2.0)
            .child(
                text(r.cual.clone())
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[0])
                    .wrap_anywhere()
                    .max_lines(2),
            )
            .child(
                dato(
                    l,
                    formato::mayuscula(&undaload_idioma::frase(&r.que_le_pasa)),
                )
                .color(l.tk.warn)
                .max_lines(3),
            );
        let fila = if l.compacto {
            col()
                .child(dicho.w_full())
                .children(arreglar.map(|b| row().w_full().justify_end().child(b)))
        } else {
            row()
                .items_center()
                .child(dicho.grow(1.0))
                .children(arreglar)
        };
        fila.key(format!("roto-{i}"))
            .role("listitem")
            .w_full()
            .py(8.0)
            .gap(10.0)
    };
    let mut resto: Vec<String> = Vec::new();
    match bien {
        0 => {}
        1 => resto.push(t!("Otro está bien").to_owned()),
        n => resto.push(tf!("Otros {} están bien", formato::cantidad(n as u64))),
    }
    resto.extend((!sin_saber.is_empty()).then(|| sin_saber.to_owned()));
    let titulo = if rotos.len() == 1 {
        t!("Hay uno que no está entero")
    } else {
        t!("Hay algunos que no están enteros")
    };
    (
        titulo,
        t!(
            "Lo que se arregle queda en una copia a su lado. Para tenerlo bien del todo hay que descargarlo otra vez."
        ),
        col()
            .w_full()
            .gap(10.0)
            .child(
                con_tope(l, col().w_full(), 320.0)
                    .key("rotos")
                    .role("list")
                    .label(titulo)
                    .children(rotos.iter().enumerate().map(uno)),
            )
            .children((!resto.is_empty()).then(|| dato(l, resto.join(". ")).max_lines(2))),
        crate::vista::dialogos::con_salida(l, t!("Cerrar"), None),
    )
}

/// Los que se enseñan de cómo quedarían. Con más, se dice cuántos faltan: son todos de lo mismo.
const DE_MUESTRA: usize = 60;

/// Un patrón para todos, y cómo quedaría cada uno mientras se escribe.
fn nombres(s: &State, l: &Lienzo, ids: &[i64], patron: &str) -> Partes {
    let quedan = acciones::como_quedarian(s, ids, patron);
    let cambian = quedan.as_ref().map_or(0, |todos| {
        todos.iter().filter(|(antes, nuevo)| antes != nuevo).count()
    });
    let huecos = row()
        .key("huecos")
        .role("group")
        .label(t!("Añadir al nombre"))
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .children(Hueco::TODOS.map(|hueco| {
            let escrito = hueco.escrito();
            ficha_pulsable(l, hueco.nombre(), false)
                .key(format!("hueco-{escrito}"))
                .on_press(move |s: &mut State| acciones::poner_hueco(s, escrito))
        }));
    let muestra = match &quedan {
        Err(no) => text(no.dicho())
            .key("patron-no-vale")
            .role("alert")
            .font(l.k.ty.text_small)
            .color(l.tk.bad)
            .wrap(),
        Ok(todos) => {
            let mas = todos.len().saturating_sub(DE_MUESTRA);
            let uno = |(i, (antes, nuevo)): (usize, &(String, String))| {
                let igual = antes == nuevo;
                col()
                    .key(format!("queda-{i}"))
                    .role("listitem")
                    .label(crate::idioma::dicho(tf!("«{antes}» pasa a «{nuevo}»")))
                    .w_full()
                    .py(5.0)
                    .gap(1.0)
                    .child(
                        text(nuevo.clone())
                            .font(l.k.ty.ui)
                            .color(l.tk.tinta[usize::from(igual)])
                            .truncate(),
                    )
                    .children((!igual).then(|| dato(l, antes.clone()).truncate()))
            };
            con_tope(l, col().w_full(), 240.0)
                .key("como-quedarian")
                .role("list")
                .label(t!("Cómo quedarían"))
                .children(todos.iter().take(DE_MUESTRA).enumerate().map(uno))
                .children(
                    (mas > 0)
                        .then(|| dato(l, tf!("Y {} más", formato::cantidad(mas as u64))).py(5.0)),
                )
        }
    };
    let boton = match cambian {
        0 => t!("Cambiar").to_owned(),
        1 => t!("Cambiar 1 nombre").to_owned(),
        n => tf!("Cambiar {} nombres", formato::cantidad(n as u64)),
    };
    (
        t!("Cambiar los nombres"),
        t!(
            "Corrige el primero, con su número, y los demás salen de él. O usa los huecos. Los subtítulos de un vídeo cambian \
             con él, y se puede deshacer."
        ),
        col()
            .w_full()
            .gap(10.0)
            .child(campo(
                s,
                l,
                "patron-de-nombres",
                t!("Nombre para todos"),
                Hueco::Nombre.escrito(),
                acciones::renombrar_varios,
            ))
            .child(huecos)
            .child(linea(l))
            .child(muestra),
        botones(
            l,
            Button::new(crate::idioma::dicho(boton))
                .skin(principal(&l.k, &l.tk))
                .disabled(cambian == 0)
                .on_press(acciones::renombrar_varios)
                .build(&l.k)
                .key("aceptar-biblioteca"),
        ),
    )
}

fn a_la_nueva(s: &mut State) {
    if let Some(Dialogo::Biblioteca(Cuadro::ACual { ids, nueva })) = s.dialogo.take() {
        acciones::crear_coleccion(s, &nueva.text, ids);
    }
}

fn a_cual(s: &State, l: &Lienzo, ids: &[i64], nueva: &str) -> Partes {
    let hay = &s.biblioteca.colecciones;
    // Está a mano aunque aún no se haya hecho; después, es una más de la lista.
    let de_ver = ids.iter().all(|id| {
        let f = s.biblioteca.ficha(*id);
        f.is_some_and(|f| f.l.clase == biblioteca::Clase::Videos && !f.adulta)
    });
    let quiero_ver = (de_ver && crate::por_ver::suya(s).is_none()).then(|| {
        let suyos = ids.to_vec();
        Button::new(t!("Quiero ver"))
            .icon(&icons::OJO)
            .on_press(move |s: &mut State| {
                s.dialogo = None;
                crate::por_ver::meter(s, &suyos);
            })
            .build(&l.k)
            .label(t!("Añadir a «Quiero ver»"))
            .key("a-quiero-ver")
    });
    let lista = con_tope(l, col().w_full(), 240.0)
        .gap(2.0)
        .children(hay.iter().map(|c| {
            let ya = ids.iter().all(|id| c.elementos.contains(id));
            let (id, suyos) = (c.id, ids.to_vec());
            row()
                .key(format!("a-coleccion-{id}"))
                .role("button")
                .label(crate::idioma::dicho(if ya {
                    tf!("Añadir a {}: Ya está", c.nombre)
                } else {
                    let n = biblioteca::a_la_vista_en(&s.biblioteca, c);
                    tf!("Añadir a {}, {}", c.nombre, formato::cantidad(n as u64))
                }))
                .w_full()
                .h(l.k.text_size(34.0))
                .px(10.0)
                .gap(10.0)
                .items_center()
                .radius(l.tk.r_ctl)
                .hover_fill(l.tk.fill[1])
                .on_press(move |s: &mut State| {
                    s.dialogo = None;
                    acciones::a_la_coleccion(s, id, &suyos);
                })
                .child(icon(&icons::COLECCION, 16.0).color(l.tk.tinta[1]))
                .child(
                    text(c.nombre.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(dato(
                    l,
                    if ya {
                        t!("Ya está").to_owned()
                    } else {
                        formato::cantidad(c.elementos.len() as u64)
                    },
                ))
        }));
    let crear = Button::new(t!("Crear"))
        .skin(principal(&l.k, &l.tk))
        .disabled(nueva.trim().is_empty())
        .on_press(a_la_nueva)
        .build(&l.k)
        .key("aceptar-biblioteca");
    (
        t!("Añadir a una colección"),
        t!("Una colección junta cosas sin moverlas de su carpeta."),
        col()
            .w_full()
            .gap(12.0)
            .children(quiero_ver)
            .children((!hay.is_empty()).then_some(lista))
            .child(campo(
                s,
                l,
                "coleccion-nueva",
                t!("Colección nueva"),
                t!("Una nueva: «Para el viaje»"),
                a_la_nueva,
            )),
        botones(l, crear),
    )
}

fn de_coleccion(s: &State, l: &Lienzo, ya: bool) -> Partes {
    (
        if ya {
            t!("Cambiar el nombre de la colección")
        } else {
            t!("Colección nueva")
        },
        t!("Junta lo que quieras, sea de la clase que sea. Los archivos no se mueven."),
        campo(
            s,
            l,
            "nombre-biblioteca",
            t!("Nombre de la colección"),
            t!("Para el viaje"),
            acciones::nombrar_coleccion,
        ),
        botones(
            l,
            aceptar(
                l,
                if ya { t!("Cambiar") } else { t!("Crear") },
                acciones::nombrar_coleccion,
            ),
        ),
    )
}

fn etiquetas(s: &State, l: &Lienzo, puestas: &std::collections::BTreeSet<String>) -> Partes {
    let mut todas = acciones::etiquetas_en_uso(s);
    for p in puestas {
        if !todas.contains(p) {
            todas.push(p.clone());
        }
    }
    let fichas = todas.into_iter().map(|t| {
        let puesta = puestas.contains(&t);
        let suya = t.clone();
        ficha_pulsable(l, &t, puesta)
            .key(format!("etiqueta-{t}"))
            .on_press(move |s: &mut State| {
                if let Some(Dialogo::Biblioteca(Cuadro::Etiquetas { puestas, .. })) = &mut s.dialogo
                    && !puestas.remove(&suya)
                {
                    puestas.insert(suya.clone());
                }
            })
    });
    (
        t!("Etiquetas"),
        t!("Son las del Finder: se ven también allí y en cualquier app."),
        col()
            .w_full()
            .gap(12.0)
            .child(row().w_full().gap(6.0).flex_wrap().children(fichas))
            .child(campo(
                s,
                l,
                "etiqueta-nueva",
                t!("Etiqueta nueva"),
                t!("Añadir otra"),
                acciones::etiquetar,
            )),
        botones(l, aceptar(l, t!("Guardar"), acciones::etiquetar)),
    )
}

/// Cómo se llaman, en una frase que cabe.
fn nombres_de(l: &Lienzo, rutas: &[std::path::PathBuf]) -> El {
    let nombres: Vec<String> = rutas
        .iter()
        .take(3)
        .map(|r| {
            r.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let mut dicho = nombres.join(", ");
    if rutas.len() > 3 {
        dicho.push_str(&tf!(" y {} más", rutas.len() - 3));
    }
    text(dicho)
        .font(l.k.ty.ui_medium)
        .color(l.tk.tinta[0])
        .wrap_anywhere()
        .max_lines(2)
        .pb(4.0)
}

/// Una de las cosas que se pueden hacer, con lo que pasa si se elige.
fn opcion(
    l: &Lienzo,
    clave: &'static str,
    icono: &'static rune::Icon,
    titulo: &str,
    que: &str,
    hacer: fn(&mut State, &mut Tx),
) -> El {
    row()
        .key(clave)
        .role("button")
        .label(crate::idioma::dicho(format!("{titulo}. {que}")))
        .w_full()
        .padding(12.0)
        .gap(12.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .border(1.0, l.tk.line[1])
        .hover_fill(l.tk.fill[1])
        .press_scale(0.99)
        .on_press(hacer)
        .child(icon(icono, 18.0).color(l.tk.accent))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(titulo.to_owned())
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0]),
                )
                .child(dato(l, que.to_owned()).max_lines(0)),
        )
}

/// Las del cuadro que hay delante, que se cierra.
fn rutas_del_cuadro(s: &mut State) -> Vec<std::path::PathBuf> {
    match s.dialogo.take() {
        Some(Dialogo::Biblioteca(Cuadro::Traer { rutas, .. } | Cuadro::Soltado { rutas, .. })) => {
            rutas
        }
        _ => Vec::new(),
    }
}

fn solo_cancelar(l: &Lienzo) -> El {
    row().w_full().justify_end().child(
        Button::new(t!("Cancelar"))
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| s.dialogo = None)
            .build(&l.k)
            .key("cancelar"),
    )
}

/// Lo soltado en la ventana: abrirlo, guardarlo o compartirlo.
fn soltado(
    l: &Lienzo,
    rutas: &[std::path::PathBuf],
    abrir: Option<Con>,
    juego: bool,
    guardar: bool,
    compartir: bool,
) -> Partes {
    let mut cuerpo = col().w_full().gap(8.0).child(nombres_de(l, rutas));
    if let Some(con) = abrir {
        let que = match con {
            Con::Reproductor(_) | Con::Visor => t!("Aquí mismo. El archivo se queda donde está."),
            Con::VistaRapida => t!("Con la vista rápida del Mac. El archivo se queda donde está."),
            Con::App | Con::Finder => t!("Con su app. El archivo se queda donde está."),
        };
        cuerpo = cuerpo.child(opcion(
            l,
            "soltado-abrir",
            &icons::SEGUIR,
            t!("Abrir"),
            que,
            |s, tx| {
                if let [ruta] = &rutas_del_cuadro(s)[..] {
                    crate::llegar::abrir::una(s, ruta, tx);
                }
            },
        ));
    }
    // De una carpeta no hay «Abrir»: si es un juego, en su sitio va esto.
    if juego {
        cuerpo = cuerpo.child(opcion(
            l,
            "soltado-jugar",
            &icons::SEGUIR,
            t!("Jugar"),
            t!("Con ScummVM. Tu carpeta se queda donde está."),
            |s, _| {
                if let Some(Dialogo::Biblioteca(Cuadro::Soltado {
                    juego: Some(carpeta),
                    ..
                })) = s.dialogo.take()
                {
                    crate::jugar::de_una_carpeta(s, carpeta);
                }
            },
        ));
    }
    if guardar {
        cuerpo = cuerpo.child(opcion(
            l,
            "soltado-guardar",
            &icons::CARPETA,
            t!("Guardar en la Biblioteca"),
            t!("Para tenerlo con lo demás. Ahora eliges cómo."),
            |s, _| {
                let rutas = rutas_del_cuadro(s);
                acciones::traer(s, &rutas);
            },
        ));
    }
    if let [una] = rutas {
        cuerpo = cuerpo.child(opcion(
            l,
            "soltado-analizar",
            &icons::SALUD,
            t!("Analizar"),
            t!("Se busca malware. Solo se mira: no se mueve nada."),
            |s, _| {
                if let [ruta] = &rutas_del_cuadro(s)[..] {
                    crate::llegar::examen::pedir(s, ruta.clone());
                }
            },
        ));
        if undaload_sistema::es_app(una) {
            cuerpo = cuerpo.child(opcion(
                l,
                "soltado-quitar",
                &icons::PAPELERA,
                t!("Quitarla del todo"),
                t!("La app y lo que ha guardado. Ves cada cosa antes."),
                |s, _| {
                    if let [ruta] = &rutas_del_cuadro(s)[..] {
                        crate::llegar::apps::preguntar_por(s, ruta);
                    }
                },
            ));
        }
    }
    if compartir {
        cuerpo = cuerpo.child(opcion(
            l,
            "soltado-compartir",
            &icons::COMPARTIR,
            t!("Compartir"),
            t!("Eliges con quién antes de que salga nada."),
            |s, _| {
                if let [ruta] = &rutas_del_cuadro(s)[..] {
                    crate::runtime::proponer_compartir(s, ruta.clone());
                }
            },
        ));
    } else {
        cuerpo = cuerpo.child(
            dato(
                l,
                t!("Para compartir varias cosas a la vez, mételas antes en una carpeta."),
            )
            .max_lines(0),
        );
    }
    (t!("¿Qué hago con esto?"), "", cuerpo, solo_cancelar(l))
}

fn traer(l: &Lienzo, rutas: &[std::path::PathBuf], carpetas: bool) -> Partes {
    let mut cuerpo = col().w_full().gap(8.0).child(nombres_de(l, rutas));
    if carpetas {
        cuerpo = cuerpo.child(opcion(
            l,
            "traer-dejar",
            &icons::CARPETA,
            t!("Dejarlo donde está"),
            t!("Se ve aquí y sigue en su carpeta. No ocupa nada."),
            |s, _| {
                let rutas = rutas_del_cuadro(s);
                acciones::anadir_carpetas(s, rutas);
            },
        ));
    }
    cuerpo = cuerpo
        .child(opcion(
            l,
            "traer-copiar",
            &icons::COPIAR,
            t!("Copiarlo a Undaload"),
            t!("El original se queda igual. En el mismo disco, la copia no ocupa espacio de más."),
            |s, _| {
                let rutas = rutas_del_cuadro(s);
                acciones::traer_a_undaload(s, &rutas, false);
            },
        ))
        .child(opcion(
            l,
            "traer-mover",
            &icons::ENVIAR,
            t!("Moverlo a Undaload"),
            t!("Pasa a la carpeta de Undaload, con lo demás de su clase."),
            |s, _| {
                let rutas = rutas_del_cuadro(s);
                acciones::traer_a_undaload(s, &rutas, true);
            },
        ));
    (t!("¿Qué hago con esto?"), "", cuerpo, solo_cancelar(l))
}

fn faltan(l: &Lienzo, vieja: &std::path::Path, hay: &Parecido) -> Partes {
    let n = |n: usize| formato::cantidad(n as u64);
    let (antes, ahora) = (vieja.to_owned(), hay.carpeta.clone());
    (
        t!("Falta algo"),
        t!(
            "Puede que hayas elegido otra, o que lo hayas borrado. Si la usas, lo que falta dejará de verse en la \
         Biblioteca."
        ),
        text(tf!(
            "Están {} de {} archivos",
            n(hay.estan),
            n(hay.estan + hay.faltan)
        ))
        .font(l.k.ty.ui_medium)
        .color(l.tk.tinta[0]),
        botones(
            l,
            Button::new(t!("Usar esta carpeta"))
                .skin(principal(&l.k, &l.tk))
                .on_press(move |s: &mut State| {
                    s.dialogo = None;
                    acciones::pasar_carpeta(s, antes.clone(), ahora.clone());
                })
                .build(&l.k)
                .key("usar-esta-carpeta"),
        ),
    )
}

fn vaciar(s: &State, l: &Lienzo, apuntes: &[i64], bytes: u64) -> Partes {
    let n = s
        .biblioteca
        .papelera
        .iter()
        .filter(|p| apuntes.contains(&p.apunte))
        .count();
    let cuantos = match n {
        1 => t!("1 archivo").to_owned(),
        n => tf!("{} archivos", formato::cantidad(n as u64)),
    };
    (
        t!("¿Borrar para siempre?"),
        t!(
            "Esto no se puede deshacer. Solo se borra lo que tiraste desde Undaload: lo demás de tu Papelera \
         sigue en ella."
        ),
        text(tf!("{cuantos} · se liberan {}", formato::tamano(bytes)))
            .font(l.k.ty.ui_medium)
            .color(l.tk.tinta[0]),
        botones(
            l,
            Button::new(t!("Borrar"))
                .skin(peligro(&l.k))
                .on_press(acciones::vaciar)
                .build(&l.k)
                .key("vaciar-ya"),
        ),
    )
}

/// Una ruta desde su carpeta, sin la carpeta.
fn desde(p: &Propuesta, ruta: &std::path::Path) -> String {
    ruta.strip_prefix(&p.base)
        .unwrap_or(ruta)
        .display()
        .to_string()
}

fn ordenar(s: &State, l: &Lienzo, plan: &Plan) -> Partes {
    let n = plan.elegidas();
    let reglas = row()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .children(organizar::Estilo::TODOS.map(|e| {
            ficha_pulsable(l, e.ejemplo(), plan.estilo == e)
                .key(format!("estilo-{e:?}"))
                .on_press(move |s: &mut State| {
                    biblioteca::gustar(s, |g| g.estilo = e);
                    organizar::cambiar(s, |p| p.estilo = e);
                })
        }))
        .child(
            ficha_pulsable(l, t!("Dejar su ficha al lado"), plan.con_fichas)
                .key("regla-fichas")
                .on_press(|s: &mut State| organizar::cambiar(s, |p| p.con_fichas = !p.con_fichas)),
        )
        .child(
            ficha_pulsable(l, t!("Solo lo de esta semana"), plan.solo_nuevo)
                .key("regla-nuevo")
                .on_press(|s: &mut State| organizar::cambiar(s, |p| p.solo_nuevo = !p.solo_nuevo)),
        );
    let cuerpo = if plan.leyendo {
        row()
            .key("ordenar-leyendo")
            .w_full()
            .h(220.0)
            .gap(12.0)
            .center()
            .role("status")
            .child(crate::vista::marea::olita(l))
            .child(dato(l, t!("Mirando qué es cada cosa")))
    } else if plan.propuestas.is_empty() {
        col().key("ordenar-nada").w_full().h(140.0).center().child(
            text(t!("Todo está ya en su sitio"))
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0]),
        )
    } else {
        lista_de_propuestas(l, plan)
    };
    let mut notas = Vec::new();
    let nota = |n: usize, uno: &str, varios: &str| match n {
        1 => format!("1 {uno}"),
        n => format!("{} {varios}", formato::cantidad(n as u64)),
    };
    if plan.en_su_sitio > 0 && !plan.propuestas.is_empty() {
        notas.push(nota(
            plan.en_su_sitio,
            t!("ya estaba en su sitio o no se sabe lo bastante para moverlo"),
            t!("ya estaban en su sitio o no se sabe lo bastante para moverlos"),
        ));
    }
    for (por_que, n) in &plan.se_quedan {
        notas.push(format!(
            "{}: {por_que}",
            nota(*n, t!("se queda"), t!("se quedan"))
        ));
    }
    if plan.chocan() > 0 {
        notas.push(nota(
            plan.chocan(),
            t!("se llamaría igual que otro: llevará un número"),
            t!("se llamarían igual que otro: llevarán un número"),
        ));
    }
    let fichas = plan.con_cuantas_fichas();
    if plan.con_fichas && !plan.leyendo {
        notas.push(match fichas {
            0 => t!("De ninguna se sabe aún lo bastante para escribir su ficha").to_owned(),
            1 => t!("Y 1 ficha .nfo, que leen Plex, Jellyfin, Kodi e Infuse").to_owned(),
            n => tf!(
                "Y {} fichas .nfo, que leen Plex, Jellyfin, Kodi e Infuse",
                formato::cantidad(n as u64)
            ),
        });
    }
    let siempre = s.preferencias.biblioteca.ordenar_lo_que_llega;
    let pie = casilla(siempre, t!("Ordenar también lo que vaya llegando"))
        .on_toggle(|s: &mut State| {
            biblioteca::gustar(s, |g| g.ordenar_lo_que_llega = !g.ordenar_lo_que_llega);
        })
        .build(&l.k)
        .min_h(DIANA)
        .key("ordenar-lo-que-llega");
    let accion = match n {
        0 if fichas > 0 => t!("Escribir las fichas").to_owned(),
        1 => t!("Ordenar 1").to_owned(),
        n => tf!("Ordenar {}", formato::cantidad(n as u64)),
    };
    (
        t!("Cada cosa en su carpeta"),
        t!("Así quedarían. No se toca nada hasta que lo digas, y se deshace de una vez."),
        col()
            .w_full()
            .gap(14.0)
            .child(reglas)
            .child(cuerpo)
            .children((!notas.is_empty() && !plan.leyendo).then(|| {
                col().w_full().gap(2.0).children(
                    notas
                        .into_iter()
                        .map(|n| dato(l, format!("{n}.")).max_lines(0)),
                )
            }))
            .child(pie),
        botones(
            l,
            Button::new(crate::idioma::dicho(accion))
                .skin(principal(&l.k, &l.tk))
                .disabled(n == 0 && fichas == 0 || plan.leyendo)
                .on_press(organizar::aplicar)
                .build(&l.k)
                .key("aplicar-orden"),
        ),
    )
}

fn lista_de_propuestas(l: &Lienzo, plan: &Plan) -> El {
    let hay = std::rc::Rc::new(plan.propuestas.clone());
    let (claves, lienzo) = (std::rc::Rc::clone(&hay), l.clone());
    let alto = l.k.text_size(54.0);
    let visible = (hay.len() as f32 * alto).min(if l.alto < 640.0 { 200.0 } else { 300.0 });
    col()
        .key("propuestas")
        .role("list")
        .label(t!("Cómo quedarían"))
        .w_full()
        .h(visible)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .key("lineas-propuestas")
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    hay.len(),
                    alto,
                    move |_: &State, i| format!("propuesta-{i}-{}", claves[i].de.display()).into(),
                    move |_: &State, i| propuesta(&lienzo, &hay[i], i, alto),
                ),
        )
}

fn propuesta(l: &Lienzo, p: &Propuesta, i: usize, alto: f32) -> El {
    let (de, a) = (desde(p, &p.de), desde(p, &p.a));
    let apagado = if p.quitada { 0.45 } else { 1.0 };
    let codigo = |que: String, color, tachada: bool| {
        let hasta = que.len();
        let t = text(que)
            .font(l.k.ty.text_small)
            .color(color)
            .align(Align::Start)
            .truncate_head();
        if tachada { t.strike(0, hasta, None) } else { t }
    };
    row()
        .key(format!("propuesta-{i}-{}", p.de.display()))
        .role("listitem")
        .w_full()
        .h(alto)
        .gap(10.0)
        .items_center()
        .children((i > 0).then(|| el().absolute(0.0, 0.0).w_full().inert().child(linea(l))))
        .child(
            Checkbox::new(!p.quitada)
                .label(crate::idioma::dicho(tf!("Mover {de} a {a}")))
                // Se lee al lado, antes y después.
                .label_with(|_, _| el())
                .on_toggle(move |s: &mut State| organizar::alternar(s, i))
                .build(&l.k)
                .min_h(DIANA)
                .key("va"),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .opacity(apagado)
                .inert()
                .child(codigo(de, l.tk.tinta[2], !p.quitada))
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .items_center()
                        .child(icon(&icons::DESPLEGAR, 11.0).color(l.tk.accent))
                        .child(codigo(a, l.tk.tinta[0], false).grow(1.0).min_w(0.0))
                        .children(
                            p.choca
                                .then(|| dato(l, t!("con un número")).color(l.tk.warn)),
                        ),
                ),
        )
}
