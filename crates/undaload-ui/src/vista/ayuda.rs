//! Los dos diálogos que explican la app: la ayuda con sus atajos, y qué pasa al cerrar la ventana.

use crate::idioma::text;
use rune::{Align, Color, El, ScrollSpec, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize};

use super::Lienzo;
use super::dialogos::por_dentro;
use super::piezas::{Lado, dato, de_texto, grupo, principal};
use crate::llegar::atajos;
use crate::musica;
use crate::ordenes::{IR_A_UN_MINUTO, Menu, ORDENES};
use crate::reproduccion::mandos::MANDOS;
use crate::state::State;
use crate::teclas;
use crate::visor;

textos! { /// Lo que la app hace y no se ve a simple vista.
const COMO: [&str; 7] = [
    t!("Escribe arriba lo que buscas: se pregunta a todas las fuentes a la vez."),
    t!("«Buscar donde estás», del menú Edición, va al campo de lo que se ve: la Biblioteca, Descargas, Ajustes o lo que \
     lees. Si no lo tiene, o lo repites sin escribir nada, vas a Buscar."),
    t!("Pega con ⌘V un enlace (magnet, eD2k, un vídeo o un archivo) o suelta un .torrent en la ventana. Si estás \
     escribiendo en un campo, ⌘V pega ahí: usa «Añadir lo copiado», del menú Archivo."),
    t!("Suelta un archivo o una carpeta y elige: abrirlo, guardarlo en la Biblioteca, analizarlo o compartirlo."),
    t!("A Undine pídeselo como lo dirías: piensa en tu Mac, busca en las fuentes y no cambia nada sin que aceptes."),
    t!("Cerrar la ventana no detiene las descargas. Para salir del todo, ⌘Q."),
    t!("Para quitar Undaload de este Mac: Ajustes, «Desinstalar Undaload». Arrastrarla a la Papelera deja sus datos."),
]; }

textos! { /// Teclas que no son de ningún menú.
const TECLAS: [(&str, &str); 13] = [
    (t!("Ir al control siguiente o al anterior"), "⇥  ⇧⇥"),
    (t!("Pulsar lo que tiene el foco"), "↩  Espacio"),
    (t!("Cerrar lo abierto"), t!("Esc")),
    (t!("Recorrer las órdenes"), "↑  ↓"),
    (t!("Deshacer lo último"), "⌘Z"),
    (t!("Del buscador a lo encontrado"), "↓"),
    (t!("Traer lo último que se le dijo a Undine"), "↑"),
    (
        t!("Abrir una descarga, o lo elegido en la Biblioteca"),
        "⌘↓  ⌘O",
    ),
    (t!("Mandar a la Papelera lo elegido, o esa descarga"), "⌘⌫"),
    (t!("Ir a algo de la Biblioteca"), t!("Las letras de su nombre")),
    (t!("Vista rápida de una descarga terminada"), t!("Espacio")),
    (t!("En la Biblioteca: a Favoritos, o quitarlo"), "⌘L"),
    (t!("Elegir lo que se saca de un comprimido"), "E"),
]; }

textos! { /// Lo que se hace sobre la imagen sin teclas, y las que no se cambian.
const A_MANO: [(&str, &str); 5] = [
    (t!("Todo lo que se puede hacer con el vídeo"), t!("Botón derecho")),
    (t!("Volumen"), t!("Rueda, o dos dedos arriba y abajo")),
    (t!("Moverse por el vídeo"), t!("Dos dedos a los lados")),
    (t!("Ir al 0 %, al 10 %… hasta el 90 % del vídeo"), t!("0 a 9")),
    (t!("Pantalla completa"), t!("Doble clic, o abrir dos dedos")),
]; }

/// Lo que separa lo escrito en una fila del borde de su resalte. El resalte sobresale: lo escrito empieza donde los
/// títulos y acaba donde el cuadro.
const HOLGURA: f32 = 8.0;

/// Con ese resalte, a los dos lados de lo que mide el cuadro.
fn sobresale(l: &Lienzo, que: El) -> El {
    que.w(por_dentro(l) + 2.0 * HOLGURA).ml(-HOLGURA)
}

fn atajo(l: &Lienzo, nombre: &str, teclas: &str) -> El {
    sobresale(l, row())
        .key(format!("atajo-{nombre}-{teclas}"))
        .role("group")
        .label(crate::idioma::dicho(format!("{nombre}: {teclas}")))
        .px(HOLGURA)
        .py(4.0)
        .gap(12.0)
        .items_center()
        .child(que_hace(l, nombre))
        .child(teclas_de(l, teclas, l.tk.tinta[1]))
}

fn que_hace(l: &Lienzo, nombre: &str) -> El {
    text(nombre.to_owned())
        .font(l.k.ty.ui)
        .color(l.tk.tinta[0])
        .wrap()
        .grow(1.0)
        .min_w(0.0)
}

/// Cada tecla en su cajita; un gesto dicho con palabras, tal cual.
fn teclas_de(l: &Lienzo, teclas: &str, tinta: Color) -> El {
    const LADO: f32 = 20.0;
    let Some(maneras) = en_teclas(teclas) else {
        return text(teclas.to_owned())
            .font(l.k.ty.ui)
            .color(tinta)
            .align(Align::End)
            .wrap();
    };
    let una = |t: &String| {
        row()
            .h(l.k.text_size(LADO))
            .min_w(l.k.text_size(LADO))
            .px(5.0)
            .center()
            .radius(l.tk.r_chip)
            .fill(l.tk.fill[1])
            .border(1.0, l.tk.line[1])
            .child(text(t.clone()).font(l.k.ty.text_small).color(tinta))
    };
    row().gap(10.0).shrink_by(0.0).children(
        maneras
            .iter()
            .map(|teclas| row().gap(3.0).children(teclas.iter().map(una))),
    )
}

/// «⇧⌘N» en tres teclas y «⌘↓  ⌘O» en dos maneras. Nada si no son teclas: «Botón derecho».
fn en_teclas(teclas: &str) -> Option<Vec<Vec<String>>> {
    const DE_AGARRAR: [char; 4] = ['⌃', '⌥', '⇧', '⌘'];
    let mut maneras = Vec::new();
    for manera in teclas.split("  ").map(str::trim).filter(|m| !m.is_empty()) {
        let sueltas = manera.trim_start_matches(DE_AGARRAR);
        // Lo que queda es una tecla: un signo, o una palabra como «Espacio».
        if sueltas.contains(' ') {
            return None;
        }
        let agarradas = manera[..manera.len() - sueltas.len()].chars();
        let mut una: Vec<String> = agarradas.map(String::from).collect();
        una.extend((!sueltas.is_empty()).then(|| sueltas.to_owned()));
        maneras.push(una);
    }
    (!maneras.is_empty()).then_some(maneras)
}

/// Uno de los que se pueden cambiar: se pulsa y se escribe otro.
fn cambiable(s: &State, l: &Lienzo, id: &'static str, nombre: &str, teclas: &str) -> El {
    let grabando = atajos::esperando(s) == Some(id);
    let cambiado = atajos::cambiado(&s.preferencias, id);
    let (dicho, tinta) = if grabando {
        (t!("Pulsa las teclas"), l.tk.tinta[0])
    } else if teclas.is_empty() {
        (t!("Sin atajo"), l.tk.tinta[2])
    } else if cambiado {
        (teclas, l.tk.tinta[0])
    } else {
        (teclas, l.tk.tinta[1])
    };
    let fila = super::piezas::anillo_por_dentro(l, row())
        .key(atajos::sitio(id))
        .role("button")
        .label(crate::idioma::dicho(format!("{nombre}: {dicho}")))
        .description(t!("Pulsa para escribir otro"))
        .grow(1.0)
        .min_w(0.0)
        .px(HOLGURA)
        .py(4.0)
        .gap(12.0)
        .items_center()
        .radius(l.tk.r_chip)
        .hover_fill(l.tk.fill[1])
        .on_press(move |s: &mut State, tx: &mut Tx| {
            atajos::grabar(s, id);
            // La barra de menús suelta sus teclas mientras se graba.
            tx.request_poll();
        })
        .child(que_hace(l, nombre))
        .child(if grabando || teclas.is_empty() {
            text(dicho.to_owned()).font(l.k.ty.ui).color(tinta)
        } else {
            teclas_de(l, dicho, tinta)
        });
    let fila = if grabando {
        fila.fill(l.tk.fill[2])
    } else {
        fila
    };
    let de_serie = (cambiado && !grabando).then(|| {
        Button::new(t!("De serie"))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                atajos::de_serie(s, id);
                // Este botón se va: se sigue en su fila, que si choca es donde se escribe otro.
                tx.focus(atajos::sitio(id), tx.by_keys());
            })
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "{nombre}: volver al atajo de serie"
            )))
            .key(format!("de-serie-{id}"))
    });
    let no = s.llegar.atajos.no.as_ref().filter(|_| grabando);
    sobresale(l, col())
        .key(format!("fila-{id}"))
        .gap(4.0)
        .child(row().w_full().items_center().child(fila).children(de_serie))
        .children(grabando.then(|| {
            match no {
                Some(no) => super::llegar::ayuda_de(l, no).px(HOLGURA).pb(6.0),
                None => dato(
                    l,
                    t!("La tecla Borrar lo deja sin atajo · Escape lo deja como estaba"),
                )
                .px(HOLGURA)
                .pb(6.0),
            }
        }))
}

pub(super) fn ayuda(s: &State, l: &Lienzo) -> (&'static str, &'static str, El, El) {
    let p = &s.preferencias;
    let mut cuerpo = sobresale(l, col())
        .key("ayuda")
        .px(HOLGURA)
        .max_h((l.alto - 210.0).clamp(300.0, 580.0))
        .gap(4.0)
        .scroll(ScrollSpec::default())
        .focusable(true)
        .label(t!("Cómo se usa y atajos"))
        // Lo que se alcanza con el tabulador no se queda debajo de lo que se apaga.
        .scroll_margin(30.0)
        .mask_fade_y(0.0, 0.05);
    let todos = s.llegar.atajos.todos;
    // Lo primero, lo que se viene a mirar: los atajos. Cómo se usa va detrás.
    cuerpo = cuerpo.child(dato(l, t!("Pulsa un atajo y escribe otro.")).max_lines(0));
    cuerpo = cuerpo.child(
        row()
            .key("cambiar-atajos")
            .w_full()
            .pt(4.0)
            .gap(8.0)
            .flex_wrap()
            .items_center()
            .child(
                de_texto(
                    l,
                    if todos {
                        t!("Solo los que tienen atajo")
                    } else {
                        t!("Ver también lo que no tiene")
                    },
                    Lado::Izquierdo,
                    |b| b.on_press(|s: &mut State| s.llegar.atajos.todos = !s.llegar.atajos.todos),
                )
                .key("ver-sin-atajo"),
            )
            .children((!p.atajos.is_empty()).then(|| {
                Button::new(t!("Volver a los de serie"))
                    .control_size(ControlSize::Small)
                    .on_press(atajos::todos_de_serie)
                    .build(&l.k)
                    .key("todos-de-serie")
            })),
    );
    for menu in Menu::TODOS {
        let suyas: Vec<El> = ORDENES
            .iter()
            .filter(|o| o.menu == menu)
            .filter_map(|o| {
                let puesto = atajos::de_orden(p, o).map(atajos::visible);
                // El que se ha quedado sin el suyo sigue a la vista: aquí se le devuelve.
                let sale = todos || puesto.is_some() || atajos::cambiado(p, o.id);
                sale.then(|| {
                    let nombre = undaload_idioma::texto(o.nombre).trim_end_matches('…');
                    cambiable(s, l, o.id, nombre, &puesto.unwrap_or_default())
                })
            })
            .collect();
        if !suyas.is_empty() {
            cuerpo = cuerpo
                .child(grupo(l, menu.titulo()).pt(12.0).pb(2.0))
                .children(suyas);
        }
    }
    let del_video = MANDOS
        .iter()
        .filter(|m| todos || !m.tecla.is_empty() || atajos::cambiado(p, m.id))
        .map(|m| {
            let nombre = if m.ayuda.is_empty() {
                undaload_idioma::texto(m.nombre).trim_end_matches('…')
            } else {
                undaload_idioma::texto(m.ayuda)
            };
            if m.id == "cine-minuto" {
                return atajo(l, nombre, &atajos::visible(IR_A_UN_MINUTO));
            }
            cambiable(s, l, m.id, nombre, &atajos::sola(atajos::de_mando(p, m)))
        });
    cuerpo = cuerpo
        .child(grupo(l, t!("Mientras se ve un vídeo")).pt(12.0).pb(2.0))
        .children(del_video)
        .children(A_MANO.map(|(nombre, teclas)| atajo(l, nombre, teclas)));
    let suena = (
        t!("Mientras suena la música"),
        teclas::ayuda(&musica::TECLAS[..]),
    );
    for (donde, hay) in std::iter::once(suena).chain(visor::ayuda_de_leer()) {
        cuerpo = cuerpo.child(grupo(l, donde).pt(12.0).pb(2.0)).child(
            // Aparte: en un libro y en un cómic hay teclas que hacen lo mismo.
            col()
                .key(format!("teclas-{donde}"))
                .w_full()
                .gap(4.0)
                .children(hay.iter().map(|(nombre, teclas)| atajo(l, nombre, teclas))),
        );
    }
    cuerpo = cuerpo
        .child(grupo(l, t!("Siempre los mismos")).pt(12.0).pb(2.0))
        .children(TECLAS.map(|(nombre, teclas)| atajo(l, nombre, teclas)))
        .child(grupo(l, t!("Cómo se usa")).pt(18.0).pb(2.0))
        .children((0..COMO.len()).map(|i| {
            text(como(s, i))
                .key(format!("como-{i}"))
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .wrap()
                .pb(4.0)
        }));
    (
        t!("Ayuda de Undaload"),
        t!("Cómo se usa y lo que puedes hacer sin ratón."),
        cuerpo,
        el(),
    )
}

/// Cuál de [`COMO`] habla del asistente.
const DEL_ASISTENTE: usize = 4;

fn como(s: &State, i: usize) -> &'static str {
    if i == DEL_ASISTENTE && s.preferencias.motor_asistente_elegido {
        t!(
            "A Undine pídeselo como lo dirías: con el servidor elegido, lo que puede hacer depende del modelo."
        )
    } else {
        COMO[i]
    }
}

/// ⌘Q con algo en marcha. La pregunta, que cuenta lo que hay, la pone [`super::dialogos`].
pub(super) fn salir(l: &Lienzo, por_acabar: bool) -> (&'static str, &'static str, El, El) {
    let discreto = |nombre: &'static str, clave: &'static str, hacer: fn(&mut State, &mut Tx)| {
        Button::new(crate::idioma::dicho(nombre))
            .variant(ButtonVariant::Ghost)
            .on_press(hacer)
            .build(&l.k)
            .key(clave)
    };
    let ya = discreto(t!("Salir del todo"), "salir-del-todo", |_, tx| {
        tx.quit();
    });
    let luego = por_acabar.then(|| {
        discreto(
            t!("Al acabar, salir"),
            "al-acabar-salir",
            crate::disposicion::salir_al_acabar,
        )
    });
    let seguir = Button::new(t!("Seguir en la barra"))
        .skin(principal(&l.k, &l.tk))
        .on_press(crate::disposicion::seguir_en_la_barra)
        .build(&l.k)
        .key("seguir-en-la-barra");
    let otros = [Some(ya), luego].into_iter().flatten().collect();
    let pie = super::dialogos::pie(l, otros, seguir);
    (
        t!("Salir de Undaload"),
        t!(
            "En la barra de menús sigo sin ventana. Si sales del todo, lo que quede a medias continuará por \
         donde iba al volver a abrirme."
        ),
        el(),
        pie,
    )
}

#[cfg(test)]
mod tests {
    use super::{COMO, DEL_ASISTENTE, como, en_teclas};
    use crate::state::State;

    #[test]
    fn cada_tecla_va_en_su_caja_y_los_gestos_con_sus_palabras() {
        let de = |t: &str| {
            en_teclas(t).map(|m| m.iter().map(|x| x.join("+")).collect::<Vec<_>>().join(" "))
        };
        assert_eq!(de("⇧⌘N").as_deref(), Some("⇧+⌘+N"));
        assert_eq!(de("⌘↓  ⌘O").as_deref(), Some("⌘+↓ ⌘+O"));
        assert_eq!(de("⇥  ⇧⇥").as_deref(), Some("⇥ ⇧+⇥"));
        assert_eq!(de("Espacio").as_deref(), Some("Espacio"));
        assert_eq!(de("⌘,").as_deref(), Some("⌘+,"));
        assert_eq!(de("Botón derecho"), None);
        assert_eq!(de(""), None);
    }

    #[test]
    fn la_ayuda_nombra_el_servidor_elegido_en_vez_de_este_mac() {
        let mut s = State::default();
        let antes: Vec<_> = (0..COMO.len()).map(|i| como(&s, i)).collect();
        assert!(antes[DEL_ASISTENTE].contains("piensa en tu Mac"));
        s.preferencias.motor_asistente_elegido = true;
        let elegido = como(&s, DEL_ASISTENTE);
        assert!(elegido.contains("servidor elegido"));
        assert!(!elegido.contains("tu Mac"));
        // Al añadir una delante, tapaba la de soltar un archivo y la del asistente seguía diciendo «en tu Mac».
        for (i, dice) in antes
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != DEL_ASISTENTE)
        {
            assert_eq!(como(&s, i), *dice);
        }
    }
}
