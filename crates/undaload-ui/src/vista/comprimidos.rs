//! Los cuadros de los comprimidos y la fila que junta los trozos de uno.

use crate::idioma::text;
use rune::{El, LiveRegion, TextEdit, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize, TextInput};
use undaload_engines::crear::Clase;

use super::Lienzo;
use super::descargas::{Parecidas, QUE_ES, ancho_de_que_es, boton, fila_descarga};
use super::dialogos::{Partes, botones, campo_con_titulo, hueco};
use super::marea::olita;
use super::piezas::{DIANA, ayuda, casilla, dato, estado, principal};
use crate::biblioteca::acciones;
use crate::comprimidos::{self, Juntas, Pedido, TAMANOS};
use crate::descarga;
use crate::icons;
use crate::state::{Dialogo, Fila, State};

/// El cuadro para escribir una contraseña.
pub(super) fn clave(
    l: &Lienzo,
    nombre: El,
    clave: &TextEdit,
    recordar: bool,
    probando: bool,
    fallo: Option<&str>,
) -> Partes {
    let campo = TextInput::new(clave)
        .plain()
        .label(t!("Contraseña del comprimido"))
        .placeholder(ayuda(t!("Escríbela o pégala")))
        .width(None)
        .on_edit(|s: &mut State| match &mut s.dialogo {
            Some(Dialogo::ClaveDeComprimido { clave, .. }) => clave,
            _ => &mut s.consulta,
        })
        .on_submit(|s: &mut State, _: &mut Tx| comprimidos::probar(s))
        .build(&l.k)
        .key("clave-comprimido");
    let dice = match fallo {
        _ if probando => row()
            .gap(10.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, t!("Probándola").to_owned())),
        Some(motivo) => {
            estado(l, &icons::ALERTA, motivo.to_owned(), l.tk.bad).live_region(LiveRegion::Polite)
        }
        None => dato(
            l,
            t!("Vale también para sus demás trozos. Suele estar en la página de la que salió."),
        )
        .max_lines(0),
    };
    let cuerpo = col()
        .w_full()
        .gap(14.0)
        .child(nombre)
        .child(hueco(l, campo))
        .child(dice)
        .child(
            casilla(
                recordar,
                t!("Recordarla en el Llavero para lo demás del mismo sitio"),
            )
            .on_toggle(|s: &mut State| {
                if let Some(Dialogo::ClaveDeComprimido { recordar, .. }) = &mut s.dialogo {
                    *recordar = !*recordar;
                }
            })
            .build(&l.k)
            .min_h(DIANA)
            .key("recordar-clave"),
        );
    let pie = botones(
        l,
        Button::new(t!("Abrir"))
            .skin(principal(&l.k, &l.tk))
            .disabled(probando || clave.text.is_empty())
            .on_press(comprimidos::probar)
            .build(&l.k)
            .key("probar-clave"),
    );
    (
        t!("Lleva contraseña"),
        t!("Con ella se analiza lo que trae y, si está bien, se descomprime."),
        cuerpo,
        pie,
    )
}

/// Unas cuantas opciones de las que se elige una.
fn elegir(
    l: &Lienzo,
    titulo: &'static str,
    clave: &'static str,
    nombres: impl Iterator<Item = &'static str>,
    puesta: usize,
    elige: fn(&mut Pedido, usize),
) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(dato(l, titulo.to_owned()))
        .child(
            row()
                .w_full()
                .gap(6.0)
                .flex_wrap()
                .role("group")
                .label(crate::idioma::dicho(titulo))
                .children(nombres.enumerate().map(|(i, nombre)| {
                    Button::new(crate::idioma::dicho(nombre))
                        .variant(if i == puesta {
                            ButtonVariant::Neutral
                        } else {
                            ButtonVariant::Ghost
                        })
                        .control_size(ControlSize::Small)
                        .pressed(i == puesta)
                        .on_press(move |s: &mut State| {
                            if let Some(Dialogo::Comprimir(p)) = &mut s.dialogo {
                                elige(p, i);
                                p.fallo = None;
                            }
                        })
                        .build(&l.k)
                        .key(format!("{clave}-{i}"))
                })),
        )
}

/// El cuadro para hacer un comprimido.
pub(super) fn comprimir(l: &Lienzo, p: &Pedido) -> Partes {
    let nombre = TextInput::new(&p.nombre)
        .plain()
        .label(t!("Nombre"))
        .placeholder(ayuda(t!("Cómo se llamará")))
        .width(None)
        .on_edit(|s: &mut State| match &mut s.dialogo {
            Some(Dialogo::Comprimir(p)) => &mut p.nombre,
            _ => &mut s.consulta,
        })
        .on_submit(|s: &mut State, _: &mut Tx| acciones::comprimir(s))
        .build(&l.k)
        .key("nombre-comprimido");
    let clave = TextInput::new(&p.clave)
        .plain()
        .label(t!("Contraseña, si quieres"))
        .placeholder(ayuda(t!("Sin contraseña")))
        .width(None)
        .on_edit(|s: &mut State| match &mut s.dialogo {
            Some(Dialogo::Comprimir(p)) => &mut p.clave,
            _ => &mut s.consulta,
        })
        .on_submit(|s: &mut State, _: &mut Tx| acciones::comprimir(s))
        .build(&l.k)
        .key("clave-nueva");
    let dicho = match (&p.fallo, p.clave.text.is_empty()) {
        (Some(no), _) => {
            estado(l, &icons::ALERTA, no.clone(), l.tk.bad).live_region(LiveRegion::Polite)
        }
        (None, false) => dato(
            l,
            t!("Apúntala: sin ella no se puede recuperar lo que lleve dentro"),
        )
        .max_lines(0),
        (None, true) => dato(
            l,
            match p.clase {
                _ if p.trozo > 0 => {
                    t!("Para abrirlo hacen falta todos los trozos y un programa como 7-Zip o Keka")
                }
                Clase::Zip => t!("Lo abre cualquiera sin instalar nada"),
                Clase::SieteZ => {
                    t!("Ocupa menos. En Windows de antes hace falta un programa para abrirlo")
                }
            },
        )
        .max_lines(0),
    };
    let cuerpo = col()
        .w_full()
        .gap(16.0)
        .child(campo_con_titulo(l, t!("Nombre"), nombre))
        .child(elegir(
            l,
            t!("Formato"),
            "formato",
            ["ZIP", "7z"].into_iter(),
            usize::from(p.clase == Clase::SieteZ),
            |p, i| p.clase = if i == 0 { Clase::Zip } else { Clase::SieteZ },
        ))
        .child(elegir(
            l,
            t!("En trozos de"),
            "trozo",
            TAMANOS.iter().map(|(n, _)| *n),
            p.trozo,
            |p, i| p.trozo = i,
        ))
        .child(campo_con_titulo(l, t!("Contraseña, si quieres"), clave))
        .child(dicho);
    let pie = botones(
        l,
        Button::new(t!("Comprimir"))
            .skin(principal(&l.k, &l.tk))
            .disabled(p.nombre.text.trim().is_empty())
            .on_press(acciones::comprimir)
            .build(&l.k)
            .key("hacer-comprimido"),
    );
    (
        t!("Comprimir"),
        t!("Queda al lado de los originales, que no cambian."),
        cuerpo,
        pie,
    )
}

/// Un archivo suelto que está dañado: salvar lo que salga.
pub(super) fn danado(l: &Lienzo, cual: &str) -> Partes {
    let cuerpo = text(cual.to_owned())
        .font(l.k.ty.ui_medium)
        .color(l.tk.tinta[0])
        .wrap_anywhere()
        .max_lines(3);
    let pie = botones(
        l,
        Button::new(t!("Salvar lo que se pueda"))
            .skin(principal(&l.k, &l.tk))
            .on_press(|s: &mut State| {
                if let Some(Dialogo::Danado { ruta, cual }) = s.dialogo.take() {
                    acciones::descomprimir(s, cual, ruta, true);
                }
            })
            .build(&l.k)
            .key("salvar"),
    );
    (
        t!("Está dañado"),
        t!(
            "No sale entero. Lo que esté bien se puede salvar, y lo que salga roto lo dirá su nombre."
        ),
        cuerpo,
        pie,
    )
}

/// La pausa de lo que se está descomprimiendo. Arreglar no sabe esperar a la mitad.
pub(super) fn pausa(s: &State, l: &Lienzo, f: &Fila, cual: &str) -> Option<El> {
    let obra = s.comprimidos.en_marcha.get(&f.id)?;
    if obra.que != comprimidos::Faena::Sacar {
        return None;
    }
    let (icono, que) = if obra.marcha.en_pausa() {
        (&icons::SEGUIR, t!("Seguir descomprimiendo"))
    } else {
        (&icons::PAUSAR, t!("Dejar en pausa"))
    };
    let id = f.id.clone();
    Some(
        boton(icono, &format!("{que} {cual}"))
            .on_press(move |s: &mut State| comprimidos::alternar_pausa(s, &id))
            .build(&l.k)
            .key("pausar-comprimido"),
    )
}

/// La equis de lo que está en marcha: lo deja. Va donde la de quitar, que mientras tanto está en el menú.
pub(super) fn dejarlo(s: &State, l: &Lienzo, f: &Fila, cual: &str) -> Option<El> {
    s.comprimidos.en_marcha.get(&f.id)?;
    let id = f.id.clone();
    Some(
        boton(&icons::QUITAR, &tf!("Dejar de trabajar con {cual}"))
            .on_press(move |s: &mut State| comprimidos::parar(s, &id))
            .build(&l.k)
            .key("parar-comprimido"),
    )
}

/// La fila de un comprimido partido: manda el primero de sus trozos, y los demás se ven si se piden.
pub(super) fn conjunto(
    s: &State,
    l: &Lienzo,
    filas: &[Fila],
    parecidas: &Parecidas,
    j: &Juntas,
) -> El {
    let abierto = s.comprimidos.desplegados.contains(&j.nombre);
    let clave = j.nombre.clone();
    let mut dentro = col().w_full();
    if abierto {
        dentro = dentro.children(j.filas.iter().map(|i| {
            row().w_full().child(el().w(20.0).shrink()).child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(fila_descarga(s, l, filas, parecidas, &filas[*i])),
            )
        }));
    } else {
        dentro = dentro.child(fila_descarga(s, l, filas, parecidas, &junta(filas, j)));
    }
    let boton = Button::new(crate::idioma::dicho(comprimidos::resumen(filas, j)))
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .icon(if abierto {
            &icons::PUNTA_ABAJO
        } else {
            &icons::DESPLEGAR
        })
        .on_press(move |s: &mut State| {
            let suyos = &mut s.comprimidos.desplegados;
            if !suyos.remove(&clave) {
                suyos.insert(clave.clone());
            }
        })
        .build(&l.k)
        .label(crate::idioma::dicho(format!(
            "{} {}: {}",
            if abierto {
                t!("Juntar los trozos de")
            } else {
                t!("Ver los trozos de")
            },
            j.nombre,
            comprimidos::resumen(filas, j)
        )))
        .expanded(abierto)
        .key(format!("trozos-{}", j.nombre));
    let caja = col().key(format!("conjunto-{}", j.nombre)).w_full();
    if !abierto {
        // Debajo del nombre, en la columna de lo que se dice de ella.
        let aparta = if l.compacto {
            0.0
        } else {
            ancho_de_que_es(QUE_ES) + 16.0
        };
        return caja.child(dentro).child(
            row()
                .w_full()
                .ml(aparta - 10.0)
                .pb(10.0)
                .mt(-6.0)
                .child(boton),
        );
    }
    caja.child(
        row()
            .w_full()
            .pt(12.0)
            .gap(8.0)
            .items_center()
            .child(
                text(j.nombre.clone())
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[0])
                    .truncate()
                    .min_w(0.0),
            )
            .child(boton),
    )
    .child(dentro)
}

/// Todos los trozos como si fueran una descarga: la que manda, con lo que suman entre todos.
pub(super) fn junta(filas: &[Fila], j: &Juntas) -> Fila {
    let suyas = || j.filas.iter().map(|i| &filas[*i]);
    // La que aún no ha acabado cuenta cómo va; con todas, la primera, que es por la que se abre.
    let manda = suyas().find(|f| !f.terminada()).unwrap_or(&filas[j.cabeza]);
    let total: u64 = suyas().filter_map(|f| f.tamano).sum();
    let hecho: f64 = suyas()
        .map(|f| f.tamano.unwrap_or(0) as f64 * f.progreso / 100.0)
        .sum();
    let suma = |de: fn(&Fila) -> Option<u64>| {
        let hay: Vec<u64> = suyas().filter_map(de).collect();
        (!hay.is_empty()).then(|| hay.iter().sum())
    };
    Fila {
        nombre: j.nombre.clone(),
        con_su_nombre: true,
        tamano: (total > 0).then_some(total),
        progreso: if manda.terminada() || total == 0 {
            manda.progreso
        } else {
            (hecho / total as f64 * 100.0).min(99.9)
        },
        velocidad: suma(|f| f.velocidad),
        subida: suma(|f| f.subida),
        subido: suma(|f| f.subido),
        ..manda.clone()
    }
}

/// Lo primero que se ofrece para salir de un atasco, con palabras.
pub(super) fn salida(opciones: &[descarga::Opcion]) -> Option<descarga::Que> {
    use descarga::Que;
    [Que::Clave, Que::Trozo, Que::Salvar]
        .into_iter()
        .filter(|q| descarga::ofrece(opciones, *q).is_some())
        .min_by_key(|q| match q {
            Que::Clave => 0,
            // De una dañada se ofrece antes salvarla que buscar otra.
            Que::Salvar => 1,
            _ => 2,
        })
}
