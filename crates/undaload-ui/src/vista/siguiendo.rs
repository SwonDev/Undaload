//! Lo que se sigue, por días: qué sale y cuándo, y qué falta de cada serie. La misma pieza en el lateral y, donde no lo
//! hay, en Descargas. Y las copias que no se eligieron de un episodio, plegadas en él.

use crate::idioma::text;
use rune::{El, Tx, col, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize};

use super::Lienzo;
use super::marea::{Mar, olita};
use super::piezas::dato;
use super::portadas::{Tema, portada};
use crate::biblioteca::averiguar;
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::motivo::Salida;
use crate::novedades;
use crate::proximos::{self, Seguida};
use crate::seguidos::NoElegida;
use crate::state::State;

/// Las que se enseñan en el lateral sin tener nada que decir.
const CALLADAS: usize = 4;
const PORTADA: [f32; 2] = [26.0, 37.0];

/// Dónde se pinta: en el lateral manda la tinta de la ventana.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sitio {
    Lateral,
    Panel,
}

/// ¿Sale pronto o le falta algo?
fn dice_algo(x: &Seguida, hoy: &str) -> bool {
    x.faltan.is_some()
        || x.sale
            .as_ref()
            .is_some_and(|sale| proximos::que_dia(&sale.fecha, hoy).is_some())
}

/// Las del lateral: todas las que dicen algo y, si sobra sitio, las primeras de las demás.
pub(super) fn del_lateral(s: &State, l: &Lienzo) -> Vec<El> {
    let hoy = averiguar::hoy();
    let todas = proximos::seguidas(s);
    let dicen = todas.iter().filter(|x| dice_algo(x, &hoy)).count();
    let mut caben = CALLADAS.saturating_sub(dicen);
    let suyas = todas.iter().filter(|x| {
        dice_algo(x, &hoy) || {
            let cabe = caben > 0;
            caben = caben.saturating_sub(1);
            cabe
        }
    });
    por_dias(s, l, suyas, &hoy, Sitio::Lateral)
}

/// Donde no hay lateral: cuántas dicen algo, y sus filas. Nada si no hay ninguna.
pub(super) fn sin_lateral(s: &State, l: &Lienzo) -> Option<(usize, Vec<El>)> {
    if !l.compacto && !s.preferencias.lateral_cerrado {
        return None;
    }
    let hoy = averiguar::hoy();
    let todas = proximos::seguidas(s);
    let suyas: Vec<&Seguida> = todas.iter().filter(|x| dice_algo(x, &hoy)).collect();
    let cuantas = suyas.len();
    (cuantas > 0).then(|| {
        let filas = por_dias(s, l, suyas.into_iter(), &hoy, Sitio::Panel);
        (cuantas, filas)
    })
}

/// El agua que cabe en Descargas cuando no hay más que lo que se sigue: nunca por detrás de una serie.
pub(super) fn mar(s: &State, l: &Lienzo) -> Mar {
    /// Las cabeceras y el aire de debajo de la última.
    const LO_DEMAS: f32 = 146.0;
    /// Las crestas se quedan por debajo del nivel.
    const CRESTA: f32 = 0.9;
    if !l.compacto && !s.preferencias.lateral_cerrado {
        return Mar::Calma;
    }
    let hoy = averiguar::hoy();
    let todas = proximos::seguidas(s);
    let suyas: Vec<&Seguida> = todas.iter().filter(|x| dice_algo(x, &hoy)).collect();
    if suyas.is_empty() {
        return Mar::Calma;
    }
    let mut dias: Vec<_> = suyas
        .iter()
        .map(|x| {
            let sale = x.sale.as_ref()?;
            proximos::que_dia(&sale.fecha, &hoy)
        })
        .collect();
    dias.dedup();
    let faltan = suyas.iter().filter(|x| x.faltan.is_some()).count();
    let alto = suyas.len() as f32 * 50.0 + dias.len() as f32 * 28.0 + faltan as f32 * 28.0;
    let libre = l.alto - LO_DEMAS - l.k.text_size(alto);
    [Mar::Calma, Mar::Orilla, Mar::Remanso]
        .into_iter()
        .find(|mar| libre >= mar.nivel() * CRESTA)
        .unwrap_or(Mar::Bajamar)
}

/// Las filas, con el día delante de la primera que sale en él.
fn por_dias<'a>(
    s: &State,
    l: &Lienzo,
    suyas: impl Iterator<Item = &'a Seguida>,
    hoy: &str,
    donde: Sitio,
) -> Vec<El> {
    let mut sale = Vec::new();
    let mut va = None;
    for x in suyas {
        let dia = x
            .sale
            .as_ref()
            .and_then(|y| proximos::que_dia(&y.fecha, hoy));
        if dia != va {
            if let Some(dia) = dia {
                sale.push(letrero(l, dia, donde));
            } else if va.is_some() {
                // Las que no salen esta semana van aparte, sin prometer nada.
                sale.push(letrero(l, t!("Sin fecha cercana"), donde));
            }
            va = dia;
        }
        sale.push(una(s, l, x, donde));
    }
    sale
}

fn letrero(l: &Lienzo, dia: &'static str, donde: Sitio) -> El {
    let lado = if donde == Sitio::Lateral { 10.0 } else { 0.0 };
    text(dia)
        .key(format!("dia-{dia}"))
        .role("heading")
        .font(l.k.ty.text_small)
        .color(if donde == Sitio::Lateral {
            l.tk.tinta_ventana()
        } else {
            l.tk.tinta[1]
        })
        .px(lado)
        .pt(6.0)
        .pb(2.0)
}

/// Una serie: su portada, qué sale o por qué no hay nada, y lo que falta.
fn una(s: &State, l: &Lienzo, x: &Seguida, donde: Sitio) -> El {
    let serie = x.nombre.as_str();
    let nuevos = s
        .novedades
        .iter()
        .filter(|r| novedades::es_de(r, serie))
        .count();
    let motivo = s.motivos_seguido.get(serie);
    let salida = motivo.and_then(|m| m.salida());
    let cuando = x.sale.as_ref().map(|y| {
        let cual = format!("T{} · E{}", y.temporada, y.episodio);
        let hoy = averiguar::hoy();
        match proximos::que_dia(&y.fecha, &hoy) {
            Some(_) => cual,
            None => format!("{cual} · {}", proximos::fecha_corta(&y.fecha, &hoy)),
        }
    });
    // Un fallo que tiene arreglo se dice aunque se sepa la fecha.
    let debajo = match (motivo, &cuando) {
        (Some(m), _) if salida.is_some() && nuevos == 0 => Some(m.frase()),
        (_, Some(c)) => Some(c.clone()),
        (m, None) => m.map(|m| m.frase()),
    };
    let mut leido = serie.to_owned();
    if let Some(d) = &debajo {
        leido = format!("{leido} {d}");
    }
    if let (Some(salida), 0) = (salida, nuevos) {
        leido = format!("{leido}. {}", salida.nombre());
    }
    match nuevos {
        0 => {}
        1 => leido.push_str(t!(", 1 episodio nuevo")),
        n => leido.push_str(&tf!(", {n} episodios nuevos")),
    }
    let (tinta, suave) = match donde {
        Sitio::Lateral => (l.tk.tinta_ventana(), l.tk.tinta_ventana()),
        Sitio::Panel => (l.tk.tinta[0], l.tk.tinta[1]),
    };
    let suya = match donde {
        // En el lateral, el icono, alineado con los demás: se ve desde la portada, que no cambia.
        Sitio::Lateral => icon(&icons::SERIE, 16.0).color(tinta),
        Sitio::Panel => x
            .archivo
            .and_then(|id| super::biblioteca::miniatura_de(s, l, id, PORTADA))
            .unwrap_or_else(|| {
                let obra = crate::estampas::obra(undaload_sources::Category::Tv, serie);
                // Con su nombre: «portada-propia» es la de las listas.
                portada(s, l, Tema::de(obra, serie), PORTADA, l.tk.r_chip).key("portada-de-serie")
            }),
    };
    let buscar = serie.to_owned();
    let mut fila = super::marco::enlace(l, format!("serie-{serie}"), leido)
        .on_press(move |s: &mut State| {
            if nuevos > 0 {
                novedades::ensenar(s, &buscar);
            } else {
                salida.unwrap_or(Salida::Buscar).ir(s, &buscar);
            }
        })
        .on_secondary_press(menus::al_pulsar(Sobre::Serie(serie.to_owned())))
        .child(suya.a11y_hidden())
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(serie.to_owned())
                        .font(l.k.ty.ui)
                        .color(tinta)
                        .truncate(),
                )
                .children(debajo.map(|d| {
                    // Entero: un porqué cortado no explica nada.
                    text(d)
                        .font(l.k.ty.text_small)
                        .font_features([(*b"tnum", 1)])
                        .color(suave)
                        .opacity(if donde == Sitio::Lateral {
                            l.tk.velo(0.7)
                        } else {
                            1.0
                        })
                        .wrap()
                })),
        );
    if donde == Sitio::Panel {
        fila = fila.ml(-10.0);
    }
    if nuevos > 0 {
        let color = match donde {
            Sitio::Lateral => l.tk.en_ventana(l.tk.accent),
            Sitio::Panel => l.tk.accent,
        };
        fila = fila.child(
            text(nuevos.to_string())
                .font(l.k.ty.text_small_medium)
                .color(color),
        );
    }
    col()
        .key(format!("seguida-{serie}"))
        .w_full()
        .child(fila)
        .children(lo_que_falta(s, l, x, donde))
}

/// «Te faltan 3 de la T2»: al pulsarlo se buscan y se bajan.
fn lo_que_falta(s: &State, l: &Lienzo, x: &Seguida, donde: Sitio) -> Option<El> {
    let faltan = x
        .faltan
        .as_ref()
        .filter(|_| crate::cobertura::se_vigilan_series(s))?;
    let serie = x.nombre.clone();
    let lado = PORTADA[0] + 10.0 + if donde == Sitio::Lateral { 10.0 } else { 0.0 };
    let dentro = if s.faltan.se_busca(&serie) {
        let dicho = match faltan.episodios.len() {
            1 => t!("Buscándolo").to_owned(),
            n => tf!("Buscando los {n}"),
        };
        row()
            .key("buscando-lo-que-falta")
            .role("status")
            .min_h(l.fila(24.0))
            .gap(8.0)
            .items_center()
            .child(olita(l))
            .child(
                text(dicho)
                    .font(l.k.ty.text_small)
                    .color(match donde {
                        Sitio::Lateral => l.tk.tinta_ventana(),
                        Sitio::Panel => l.tk.tinta[1],
                    })
                    .wrap(),
            )
    } else {
        let dicho = faltan.dicho();
        let etiqueta = tf!("{serie}. {dicho}. Buscarlos y descargarlos");
        Button::new(crate::idioma::dicho(dicho))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut State| crate::faltan::traer(s, &serie))
            .build(&l.k)
            .key("lo-que-falta")
            .label(crate::idioma::dicho(etiqueta))
            .help(t!("Buscarlos y descargarlos con tus gustos"))
            // El texto del botón empieza donde el nombre, y no su borde.
            .ml(-12.0)
    };
    Some(row().w_full().pl(lado).pb(4.0).child(dentro))
}

/// Las copias que no se eligieron, plegadas: cuántas son y, al abrirlo, el porqué de cada una.
pub(super) fn no_elegidas(
    s: &State,
    l: &Lienzo,
    clave: String,
    suyas: &[NoElegida],
    elegida: bool,
) -> Option<El> {
    let dicho = match (suyas.len(), elegida) {
        (0, _) => return None,
        (1, true) => t!("La otra copia que había").to_owned(),
        (n, true) => tf!("Las otras {n} copias que había"),
        (1, false) => t!("Había una copia, y no se descargó").to_owned(),
        (n, false) => tf!("Había {n} copias, y no se descargó ninguna"),
    };
    let abierto = s.porques.contains(&clave);
    let suya = clave.clone();
    let cabecera = row()
        .key("porque")
        .role("button")
        .label(crate::idioma::dicho(dicho.clone()))
        .expanded(abierto)
        .focusable(true)
        .focus_ring(2.0, 0.0, l.tk.accent)
        .min_h(l.fila(26.0))
        .px(6.0)
        .gap(6.0)
        .items_center()
        .radius(l.tk.r_ctl)
        .hover_fill(l.tk.fill[1])
        .on_press(move |s: &mut State, _: &mut Tx| {
            if !s.porques.remove(&suya) {
                s.porques.insert(suya.clone());
            }
        })
        .child(
            icon(&icons::DESPLEGAR, 10.0)
                .color(l.tk.tinta[2])
                .rotate(if abierto {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.0
                }),
        )
        .child(dato(l, dicho));
    let lista = abierto.then(|| {
        col()
            .w_full()
            .pl(22.0)
            .pb(6.0)
            .gap(8.0)
            .role("list")
            .label(t!("Copias que no se eligieron"))
            .children(suyas.iter().map(|n| una_copia(l, n)))
    });
    Some(
        col()
            .key(format!("porques-{clave}"))
            .w_full()
            .items_start()
            .child(cabecera)
            .children(lista),
    )
}

fn una_copia(l: &Lienzo, n: &NoElegida) -> El {
    let mut detras = vec![n.fuente.clone()];
    detras.extend(n.tamano.map(formato::tamano));
    col()
        .w_full()
        .min_w(0.0)
        .role("listitem")
        .child(
            text(n.porque.frase())
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    dato(l, n.titulo.clone())
                        .truncate()
                        .help_when_truncated(n.titulo.clone())
                        .min_w(0.0)
                        .shrink(),
                )
                .child(dato(l, detras.join(" · ")).font_features([(*b"tnum", 1)])),
        )
}
