//! La tarjeta de un encargo: qué se va a hacer antes de decir que sí, por dónde va mientras se hace y
//! qué apetece después.

use crate::idioma::text;
use rune::{El, Icon, Tx, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Progress};
use undaload_brain::acciones::{Aparato, Costumbres, Faena};
use undaload_manos::guia::Motivo;
use undaload_manos::instalador::PAQUETE;
use undaload_manos::permiso::Permiso;

use super::Lienzo;
use super::marea::olita;
use super::piezas::{DIANA, casilla, dato, estado, principal};
use crate::encargo::{self, Encargo, Estado, Marcha, Paso, Que};
use crate::formato;
use crate::icons;
use crate::manejo::{self, Guiado};
use crate::runtime;
use crate::state::State;

/// Lado del hueco del estado de cada paso.
const SENAL: f32 = 28.0;

/// Lo que hace un paso, dicho antes de hacerlo. Con el nombre solo si no es el de toda la tarjeta.
fn frase(s: &State, e: &Encargo, n: usize, con_nombre: bool) -> String {
    let p = &e.pasos[n];
    let cual = if con_nombre {
        tf!(" «{}»", s.titulo_de(&p.id, &p.nombre))
    } else {
        String::new()
    };
    match &p.que {
        Que::Bajar => tf!("Descargar{cual}"),
        Que::Analizar => tf!("Analizar{cual} en busca de malware"),
        Que::Hacer(que) => match que {
            Faena::Instalar if p.nombre.to_lowercase().ends_with(".pkg") => {
                tf!("Instalar{cual} con el Instalador de macOS")
            }
            Faena::Instalar => tf!("Instalar{cual} en Aplicaciones"),
            Faena::Abrir => tf!("Abrir{cual}"),
            Faena::Ver => tf!("Ver{cual}"),
            Faena::EnviarATele => tf!("Ver{cual} en la tele"),
            Faena::Descomprimir => tf!("Descomprimir{cual}"),
            Faena::Montar => tf!("Montar{cual}, solo para leer"),
            Faena::Ordenar => tf!("Ordenar{cual} en una carpeta nueva"),
            Faena::Convertir(Some(Aparato::Movil)) => {
                tf!("Convertir{cual} para el móvil")
            }
            Faena::Convertir(Some(Aparato::Mac)) => {
                tf!("Convertir{cual} para el Mac")
            }
            Faena::Convertir(_) => tf!("Convertir{cual} para la tele"),
            Faena::Renombrar(nombre) if encargo::deja_copia(s, e, n) => {
                tf!("Crear copia{cual} con otro nombre: «{nombre}»")
            }
            Faena::Renombrar(nombre) => tf!("Llamar{cual} «{nombre}»"),
            Faena::Papelera => tf!("Mandar{cual} a la Papelera"),
        },
    }
}

/// Los pasos de un plan, para contarlo cuando ya no esté.
pub fn pasos_escritos(s: &State, e: &Encargo) -> Vec<String> {
    (0..e.pasos.len()).map(|n| frase(s, e, n, true)).collect()
}

/// Lo que hará el botón que acepta un plan.
pub(crate) fn verbo(e: &Encargo) -> String {
    if e.a_elegir {
        return t!("A la Papelera").to_owned();
    }
    let de = |que: &Que| match que {
        Que::Bajar => t!("Descargar"),
        Que::Analizar => t!("Analizar"),
        Que::Hacer(faena) => match faena {
            Faena::Ver => t!("Ver"; "un vídeo"),
            Faena::EnviarATele => t!("Ver en la tele"),
            Faena::Instalar => t!("Instalar"),
            Faena::Abrir => t!("Abrir"),
            Faena::Descomprimir => t!("Descomprimir"),
            Faena::Montar => t!("Abrir la imagen"),
            Faena::Ordenar => t!("Ordenar"),
            Faena::Convertir(_) => t!("Convertir"),
            Faena::Renombrar(_) => t!("Cambiar el nombre"),
            Faena::Papelera => t!("Mandar a la Papelera"),
        },
    };
    // Analizar se hace siempre y no es lo que se pide.
    let pasos: Vec<&str> = e
        .pasos
        .iter()
        .filter(|p| p.incluido && p.que != Que::Analizar)
        .map(|p| de(&p.que))
        .collect();
    unir(&pasos)
}

/// El rótulo de un botón con esos pasos.
fn unir(pasos: &[&str]) -> String {
    match pasos {
        [] => t!("Analizar").to_owned(),
        [uno] => (*uno).to_owned(),
        [uno, otro] => {
            let mut letras = otro.chars();
            let otro: String = letras.next().map_or_else(String::new, |primera| {
                primera.to_lowercase().chain(letras).collect()
            });
            // Delante de «i» la conjunción es «e».
            let y = if otro.starts_with('i') { "e" } else { "y" };
            format!("{uno} {y} {otro}")
        }
        varios => tf!("Hacer los {} pasos", varios.len()),
    }
}

/// Lo que conviene saber antes de decir que sí.
pub(crate) fn aviso(s: &State, e: &Encargo) -> Option<&'static str> {
    let hace = |que: &dyn Fn(&Faena) -> bool| {
        e.pasos
            .iter()
            .any(|p| matches!(&p.que, Que::Hacer(q) if que(q)))
    };
    if e.a_elegir {
        return Some(t!("El sitio se libera al vaciar la Papelera."));
    }
    if hace(&|q| *q == Faena::Instalar) {
        return Some(t!(
            "Si Apple no la ha revisado, o si sustituye a otra que ya tengas, te pregunto antes de \
             instalarla."
        ));
    }
    if e.pasos.len() > 1 && hace(&|q| *q == Faena::Papelera) {
        return Some(t!("Antes de tirar nada te lo vuelvo a preguntar."));
    }
    if hace(&|q| matches!(q, Faena::Ordenar | Faena::Convertir(_))) {
        return Some(t!("El original se queda como está."));
    }
    let copia = |n: usize| {
        let que = &e.pasos[n].que;
        matches!(que, Que::Hacer(Faena::Renombrar(_))) && encargo::deja_copia(s, e, n)
    };
    if (0..e.pasos.len()).any(copia) {
        return Some(t!(
            "En eD2k se comparte por su nombre: la original se queda como está y la copia no ocupa más."
        ));
    }
    None
}

/// Cómo va lo que se está bajando, con lo que ya sabe la lista.
pub(crate) fn bajada(s: &State, p: &Paso) -> Option<(f32, String)> {
    let f = s.fila_por_id(&p.id)?;
    let mut partes = vec![tf!("{} %", f.progreso.floor() as u32)];
    partes.extend(f.velocidad.filter(|v| *v > 0).map(formato::velocidad));
    partes.extend(f.restante.map(|t| tf!("quedan {}", formato::duracion(t))));
    // Si está atascada, se dice por qué en vez de dejar la barra quieta.
    if let Some(motivo) = s.motivos.get(&p.id) {
        partes = vec![motivo.clone()];
    }
    Some((
        (f.progreso / 100.0).clamp(0.0, 1.0) as f32,
        partes.join(" · "),
    ))
}

fn senal(l: &Lienzo, n: usize, p: &Paso) -> El {
    let hueco = el().w(SENAL).h(20.0).center();
    let con = |icono: &'static Icon, color| hueco.clone().child(icon(icono, 16.0).color(color));
    match p.marcha {
        Marcha::EnMarcha => hueco.child(olita(l)),
        Marcha::Hecho => con(&icons::HECHO, l.tk.ok),
        Marcha::Fallido => con(&icons::ALERTA, l.tk.warn),
        Marcha::Pregunta => con(&icons::ALERTA, l.tk.warn),
        Marcha::Omitido => con(&icons::MENOS, l.tk.tinta[2]),
        Marcha::Espera => hueco.child(
            text(n.to_string())
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[2]),
        ),
    }
}

fn como_va(p: &Paso) -> &'static str {
    match p.marcha {
        Marcha::Espera => t!("pendiente"),
        Marcha::EnMarcha => t!("en marcha"),
        Marcha::Pregunta => t!("espera tu respuesta"),
        Marcha::Hecho => t!("hecho"),
        Marcha::Fallido => t!("no se pudo"),
        Marcha::Omitido => t!("no se hará"),
    }
}

fn paso(s: &State, l: &Lienzo, e: &Encargo, n: usize, p: &Paso, con_nombre: bool) -> El {
    let frase = frase(s, e, n, con_nombre);
    let en_ello = p.marcha == Marcha::EnMarcha;
    let bajada = (en_ello && p.que == Que::Bajar)
        .then(|| bajada(s, p))
        .flatten();
    let (avance, nota) = match bajada {
        Some((avance, nota)) => (Some(avance), nota),
        None => (p.avance, p.nota.clone()),
    };
    let apagado =
        matches!(p.marcha, Marcha::Espera | Marcha::Omitido) && e.estado != Estado::Propuesto;
    let color = if apagado {
        l.tk.tinta[2]
    } else {
        l.tk.tinta[0]
    };
    row()
        .key(format!("paso-{}-{n}", e.id))
        .role("listitem")
        .label(crate::idioma::dicho(format!("{frase}: {}", como_va(p))))
        .w_full()
        .gap(8.0)
        .items_start()
        .child(senal(l, n + 1, p))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(text(frase.clone()).font(l.k.ty.ui).color(color).wrap())
                .children((!nota.is_empty()).then(|| {
                    text(nota)
                        .font(l.k.ty.text_small)
                        .font_features([(*b"tnum", 1)])
                        .color(if p.marcha == Marcha::Fallido {
                            l.tk.warn
                        } else {
                            l.tk.tinta[1]
                        })
                        .wrap()
                }))
                .children(avance.filter(|_| en_ello).map(|avance| {
                    Progress::new(Some(avance))
                        .height(4.0)
                        .color(l.tk.accent)
                        .build(&l.k)
                        .label(crate::idioma::dicho(tf!("Progreso de {frase}")))
                        .w_full()
                        .mt(2.0)
                })),
        )
}

/// Una de las que se pueden tirar para hacer sitio.
fn candidata(s: &State, l: &Lienzo, e: &Encargo, n: usize, p: &Paso) -> El {
    let (id, nombre) = (e.id, s.titulo_de(&p.id, &p.nombre));
    row()
        .key(format!("candidata-{id}-{n}"))
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            casilla(p.incluido, nombre)
                .on_toggle(move |s: &mut State| encargo::marcar(s, id, n))
                .build(&l.k)
                .min_h(DIANA)
                .key(format!("marcar-{id}-{n}"))
                .grow(1.0)
                .min_w(0.0),
        )
        .child(dato(l, p.nota.clone()).font_features([(*b"tnum", 1)]))
}

/// La tarjeta entera.
pub fn tarjeta(s: &State, l: &Lienzo, e: &Encargo) -> El {
    // Si todo es de lo mismo, su nombre va una vez, arriba.
    let nombre = e.pasos.first().map_or("", |p| p.nombre.as_str());
    let de_uno = !e.a_elegir && e.pasos.iter().all(|p| p.nombre == nombre);
    let titulo = match (e.a_elegir, de_uno) {
        (true, _) => t!("Lo que más ocupa").to_owned(),
        (_, true) => e
            .pasos
            .first()
            .map_or_else(String::new, |p| s.titulo_de(&p.id, nombre)),
        _ => t!("Todo seguido").to_owned(),
    };
    let eligiendo = e.a_elegir && matches!(e.estado, Estado::Propuesto | Estado::Descartado);
    let pasos = e.pasos.iter().enumerate().map(|(n, p)| {
        if eligiendo {
            candidata(s, l, e, n, p)
        } else {
            paso(s, l, e, n, p, !de_uno)
        }
    });
    col()
        .key(format!("encargo-{}", e.id))
        .w_full()
        .px(18.0)
        .py(14.0)
        .gap(12.0)
        .radius(l.tk.r_card)
        .fill(l.tk.fill[0])
        .border(1.0, l.tk.line[0])
        .child(
            text(titulo)
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap(),
        )
        .child(
            col()
                .key("pasos")
                .role("list")
                .label(t!("Pasos"; "de un encargo"))
                .w_full()
                .gap(10.0)
                .children(pasos),
        )
        .children(pie(s, l, e))
}

/// Los botones y lo que conviene saber, según por dónde vaya.
fn pie(s: &State, l: &Lienzo, e: &Encargo) -> Option<El> {
    let id = e.id;
    let nota = |texto: &str| {
        text(texto.to_owned())
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .wrap()
            .min_w(160.0)
            .grow(1_000.0)
    };
    let fila = row().w_full().gap(8.0).items_center().flex_wrap();
    // Los dos botones bajan de línea juntos, y entonces se quedan a la derecha. Al lado del texto, casi
    // todo el hueco es para él.
    let par = |no: El, si: El| row().gap(8.0).grow(1.0).justify_end().child(no).child(si);
    Some(match e.estado {
        Estado::Propuesto => {
            let si = verbo(e);
            fila.child(aviso(s, e).map_or_else(el, nota)).child(par(
                Button::new(t!("No"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| encargo::descartar(s, id))
                    .build(&l.k)
                    .label(t!("No hacer nada de esto"))
                    .key(format!("encargo-no-{id}")),
                Button::new(crate::idioma::dicho(si))
                    .skin(principal(&l.k, &l.tk))
                    .disabled(!e.con_algo())
                    .on_press(move |s: &mut State| encargo::aceptar(s, id))
                    .build(&l.k)
                    .key(format!("encargo-si-{id}")),
            ))
        }
        Estado::EnMarcha if e.guiado.is_some() => {
            let junto = matches!(e.guiado, Some(Guiado::Elegir))
                && crate::agente::encargarse::se_pregunta_junto(s, e.id);
            if junto {
                return Some(fila.child(nota(t!(
                    "Falta tu permiso: te lo pido una sola vez, con lo demás que quede"
                ))));
            }
            return e
                .guiado
                .as_ref()
                .map(|g| guiado(l, e, g, manejo::como_se_da(s)));
        }
        Estado::EnMarcha => {
            let pregunta = e
                .actual()
                .map(|n| &e.pasos[n])
                .filter(|p| p.marcha == Marcha::Pregunta && p.que == Que::Hacer(Faena::Papelera));
            if let Some(p) = pregunta {
                fila.child(nota(&tf!(
                    "¿Mando «{}» a la Papelera?",
                    s.titulo_de(&p.id, &p.nombre)
                )))
                .child(par(
                    Button::new(t!("Dejarla"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State| encargo::parar(s, id))
                        .build(&l.k)
                        .key(format!("encargo-dejar-{id}")),
                    Button::new(t!("A la Papelera"))
                        .skin(super::piezas::peligro(&l.k))
                        .on_press(move |s: &mut State| encargo::confirmar(s, id))
                        .build(&l.k)
                        .key(format!("encargo-confirmar-{id}")),
                ))
            } else {
                let dicho = if e.parando {
                    t!("Paro en cuanto acabe este paso: a medias no se puede dejar.")
                } else {
                    t!(
                        "Puedes seguir a lo tuyo. Si cierras Undaload, lo que falte habrá que pedirlo otra \
                     vez."
                    )
                };
                fila.child(nota(dicho)).child(
                    Button::new(t!("Parar"))
                        .disabled(e.parando)
                        .on_press(move |s: &mut State| encargo::parar(s, id))
                        .build(&l.k)
                        .key(format!("encargo-parar-{id}")),
                )
            }
        }
        Estado::Parado => fila.child(dato(l, t!("Parado. Lo que ya estaba hecho se queda."))),
        Estado::Descartado => fila.child(dato(l, t!("Descartado"))),
        Estado::Hecho | Estado::Fallido => {
            let siguientes = encargo::siguientes(s, e);
            if siguientes.is_empty() {
                return None;
            }
            fila.children(siguientes.into_iter().enumerate().map(|(n, que)| {
                Button::new(crate::idioma::dicho(que.nombre()))
                    .control_size(ControlSize::Small)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        encargo::seguir_con(s, id, &que, tx);
                    })
                    .build(&l.k)
                    .key(format!("encargo-luego-{id}-{n}"))
            }))
        }
    })
}

/// Un paquete del Instalador: quién sigue los pasos y por dónde van.
fn guiado(l: &Lienzo, e: &Encargo, g: &Guiado, como: &Permiso) -> El {
    let id = e.id;
    let nota = |texto: String| {
        text(texto)
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .wrap()
            .w_full()
    };
    // El «no» va siempre junto al «sí», también cuando no caben los tres en un renglón.
    let botones = |otro: El, no: El, si: El| {
        row()
            .w_full()
            .gap(8.0)
            .flex_wrap()
            .justify_end()
            .child(otro)
            .child(row().gap(8.0).child(no).child(si))
    };
    let a_mano = || {
        Button::new(t!("Los sigo yo"))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| manejo::a_mano(s, id))
            .build(&l.k)
            .key(format!("encargo-a-mano-{id}"))
    };
    let parar = |nombre: &str| {
        Button::new(crate::idioma::dicho(nombre))
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| encargo::parar(s, id))
            .build(&l.k)
            .key(format!("encargo-parar-{id}"))
    };
    let caja = col().w_full().gap(10.0);
    match g {
        Guiado::Elegir => caja
            .child(nota(tf!(
                "Es un paquete del Instalador de macOS, firmado por {} y revisado por Apple. Puede \
                 cambiar cosas del sistema y no se deshace con un clic. Si me dejas, sigo los pasos y \
                 pulso «Instalar»; la licencia y la contraseña son cosa tuya.",
                e.autor().unwrap_or(t!("su autor"))
            )))
            .child(botones(
                a_mano(),
                parar(t!("No instalar")),
                Button::new(t!("Hazlo tú"))
                    .skin(principal(&l.k, &l.tk))
                    .on_press(move |s: &mut State| manejo::dejar(s, id))
                    .build(&l.k)
                    .label(t!("Que Undine siga los pasos"))
                    .key(format!("encargo-guiar-{id}")),
            )),
        Guiado::SinPermiso => caja
            .child(nota(
                manejo::falta_para_el_instalador(como),
            ))
            .child(botones(
                a_mano(),
                parar(t!("No instalar")),
                Button::new(t!("Dar el permiso"))
                    .skin(principal(&l.k, &l.tk))
                    .on_press(|_: &mut State| manejo::pedir_permiso(PAQUETE))
                    .build(&l.k)
                    .key(format!("encargo-permiso-{id}")),
            )),
        Guiado::AMano => caja
            .child(nota(
                t!("El Instalador está abierto: sigue tú los pasos. Cuando lo cierres miro si se ha \
                 instalado.")
                    .to_owned(),
            ))
            .child(row().w_full().justify_end().child(parar(t!("No esperar")))),
        Guiado::Siguiendo(g) => {
            let hecho = g.a_la_vista().iter().enumerate().map(|(n, que)| {
                estado(l, &icons::HECHO, *que, l.tk.tinta[1]).key(format!("mano-{n}"))
            });
            let toca = g.te_toca.map(|motivo| {
                estado(l, &icons::ALERTA, manejo::te_toca(motivo), l.tk.warn)
                    .role("status")
                    .key("te-toca")
            });
            caja.child(
                col()
                    .key("mano")
                    .role("log")
                    .label(t!("Lo que hago en el Instalador"))
                    .w_full()
                    .pl(SENAL + 8.0)
                    .gap(6.0)
                    .children(hecho)
                    .children(toca),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .flex_wrap()
                    .child(
                        text(if g.te_toca.is_some() {
                            t!("Espero aquí a que termines.")
                        } else if g.con_escape() {
                            t!("Sigo los pasos en el Instalador. Escape también lo para.")
                        } else {
                            t!("Sigo los pasos en el Instalador.")
                        })
                            .font(l.k.ty.text_small)
                            .color(l.tk.tinta[1])
                            .wrap()
                            .min_w(160.0)
                            .grow(1_000.0),
                    )
                    .child(
                        row()
                            .gap(8.0)
                            .grow(1.0)
                            .justify_end()
                            .child(
                                Button::new(t!("Parar"))
                                    .on_press(move |s: &mut State| encargo::parar(s, id))
                                    .build(&l.k)
                                    .key(format!("encargo-parar-{id}")),
                            )
                            .children((g.te_toca == Some(Motivo::SinPermiso)).then(|| {
                                Button::new(t!("Dar el permiso"))
                                    .skin(principal(&l.k, &l.tk))
                                    .on_press(|_: &mut State| manejo::pedir_permiso(PAQUETE))
                                    .build(&l.k)
                                    .key(format!("encargo-permiso-{id}"))
                            })),
                    ),
            )
        }
    }
}

/// Lo que se recuerda de la persona, con su forma de olvidarlo.
pub fn costumbres(l: &Lienzo, c: &Costumbres) -> El {
    type Olvidar = fn(&mut Costumbres);
    let mut hay: Vec<(String, &'static str, Olvidar)> = Vec::new();
    if let Some(idioma) = &c.idioma {
        hay.push((
            tf!(
                "Películas, series y libros, {}",
                crate::consultor::en_que_idioma(idioma)
            ),
            "idioma",
            |c| c.idioma = None,
        ));
    }
    if let Some(lineas) = c.calidad {
        hay.push((tf!("Películas y series, en {lineas}p"), "calidad", |c| {
            c.calidad = None;
        }));
    }
    if let Some(aparato) = c.aparato {
        let cual = match aparato {
            Aparato::Tele => t!("la tele"),
            Aparato::Movil => t!("el móvil"),
            Aparato::Mac => t!("el Mac"),
        };
        hay.push((tf!("Al convertir vídeos, para {cual}"), "aparato", |c| {
            c.aparato = None;
        }));
    }
    if hay.is_empty() {
        return dato(l, t!("Ya no recuerdo nada."));
    }
    col()
        .w_full()
        .gap(6.0)
        .children(hay.into_iter().map(|(que, clave, olvidar)| {
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(
                    text(que.clone())
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .wrap()
                        .min_w(0.0)
                        .grow(1.0),
                )
                .child(
                    Button::new(t!("Olvidar"))
                        .control_size(ControlSize::Small)
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State| {
                            runtime::preferir(s, |p| olvidar(&mut p.costumbres));
                        })
                        .build(&l.k)
                        .label(crate::idioma::dicho(tf!("Olvidar: {que}")))
                        .key(format!("olvidar-{clave}")),
                )
        }))
}

#[cfg(test)]
mod tests {
    use super::unir;

    #[test]
    fn el_boton_de_un_plan_dice_lo_que_hara() {
        assert_eq!(unir(&[]), "Analizar");
        assert_eq!(unir(&["Instalar"]), "Instalar");
        assert_eq!(unir(&["Descargar", "Instalar"]), "Descargar e instalar");
        assert_eq!(
            unir(&["Descargar", "Mandar a la Papelera"]),
            "Descargar y mandar a la Papelera"
        );
        assert_eq!(unir(&["Descargar", "Ordenar", "Ver"]), "Hacer los 3 pasos");
    }
}
