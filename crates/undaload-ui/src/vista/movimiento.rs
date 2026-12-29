//! Comprobador del movimiento: recorre un cambio fotograma a fotograma y dice qué no se leería bien.
//! Vale para cualquier transición de la app, sin saber cuál es.

use std::collections::{HashMap, HashSet};

use rune::{App, ElementInfo, Env, Runtime, Tx};

use super::vidrio;
use crate::escenas::ESCENAS;
use crate::state::State;

const ALTO: f32 = 740.0;
pub(super) const FOTOGRAMA: f64 = 1.0 / 60.0;
/// Por debajo de esta opacidad un texto no se percibe.
const SE_VE: f32 = 0.06;
/// Fotogramas en los que un cambio ya ha acabado.
const COMPLETO: usize = 12;

/// Las piezas que Rune hace viajar: mientras vuelan van por encima de toda la ventana.
const VIAJERAS: [&str; 6] = [
    "caja-portada",
    "caja-cabecera",
    "pastilla-barra",
    "consulta",
    "boton-buscar",
    "categorias",
];

/// Un texto que se lee en un fotograma.
struct Letra<'a> {
    /// Su puesto en el árbol.
    puesto: usize,
    texto: &'a str,
    /// Lo que ocupan sus letras, recortado a lo que se ve.
    tinta: [f32; 4],
}

fn corte(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (x, y) = (a[0].max(b[0]), a[1].max(b[1]));
    let (x2, y2) = (
        (a[0] + a[2]).min(b[0] + b[2]),
        (a[1] + a[3]).min(b[1] + b[3]),
    );
    [x, y, (x2 - x).max(0.0), (y2 - y).max(0.0)]
}

/// ¿Va aún de camino a su sitio?
fn viaja(e: &ElementInfo) -> bool {
    (0..4).any(|i| (e.rect[i] - e.target[i]).abs() > 1.0)
}

/// Los textos que se leen ahora mismo.
fn letras(elementos: &[ElementInfo]) -> Vec<Letra<'_>> {
    let mut letras: Vec<Letra<'_>> = elementos
        .iter()
        .enumerate()
        .filter_map(|(puesto, e)| {
            let texto = e.text.as_deref().filter(|t| !t.trim().is_empty())?;
            let [ancho, alto] = e.text_size?;
            if e.opacity * e.layer_opacity < SE_VE {
                return None;
            }
            let [x, y, w, h] = e.rect;
            // El interlineado no es tinta: dos renglones seguidos se rozan sin pisarse.
            let aire = (e.text_style.as_ref()?.line_height * 0.18).min(alto * 0.25);
            let caja = [
                x + e.inset[0],
                y + e.inset[1] + aire,
                // Lo que se recorta mide su hueco; lo demás se pinta entero aunque aún no quepa.
                if e.truncate { ancho.min(w) } else { ancho },
                (alto.min(h) - 2.0 * aire).max(1.0),
            ];
            let tinta = corte(caja, e.visible);
            (tinta[2] > 1.0 && tinta[3] > 1.0).then_some(Letra {
                puesto,
                texto,
                tinta,
            })
        })
        .collect();
    letras.sort_by(|a, b| a.tinta[1].total_cmp(&b.tinta[1]));
    letras
}

fn antepasados(elementos: &[ElementInfo], de: usize) -> impl Iterator<Item = usize> + '_ {
    std::iter::successors(elementos[de].parent, |p| elementos[*p].parent)
}

/// En qué orden se pinta: el del árbol; por delante, lo que vuela y la fila que cambia de grupo. Lo que se
/// va, que Rune enumera al final, se pinta detrás del último de sus hermanos.
fn capa(elementos: &[ElementInfo], de: usize) -> (bool, usize, usize) {
    let linaje = || std::iter::once(de).chain(antepasados(elementos, de));
    let vuela = linaje().any(|p| {
        let e = &elementos[p];
        e.key.as_deref().is_some_and(|k| {
            VIAJERAS.contains(&k) && viaja(e) || k.starts_with("renglon-") && e.backdrop_blur > 8.0
        })
    });
    if !elementos[de].exiting {
        return (vuela, de, de);
    }
    let padre = linaje().find(|p| !elementos[*p].exiting).unwrap_or(0);
    let ultimo = (padre + 1..elementos.len())
        .take_while(|h| !elementos[*h].exiting && antepasados(elementos, *h).any(|p| p == padre))
        .last();
    (vuela, ultimo.unwrap_or(padre), de)
}

/// ¿Hay entre los dos una superficie que tape al de abajo? Un vidrio tapa: lo que tiene detrás se
/// intuye, pero no se lee (`vidrio::pruebas` lo mide en los píxeles). Dentro de algo a medio fundir no
/// ve lo que hay detrás, y no tapa.
fn hay_algo_en_medio(elementos: &[ElementInfo], a: usize, b: usize, donde: [f32; 4]) -> bool {
    let (mut abajo, mut arriba) = (a, b);
    if capa(elementos, a) > capa(elementos, b) {
        (abajo, arriba) = (b, a);
    }
    let (desde, hasta) = (capa(elementos, abajo), capa(elementos, arriba));
    elementos.iter().enumerate().any(|(p, e)| {
        let opaca = e.effective_fill.is_some_and(|c| c.a * e.opacity > 0.85);
        let esmerila = e.backdrop_blur > 8.0 && e.opacity > 0.9;
        let vidrio = e.trace_name == Some(vidrio::NOMBRE) && e.opacity > vidrio::CUBRE * 0.6;
        if !(opaca || esmerila || vidrio) {
            return false;
        }
        // Un punto de margen: lo que se ve va redondeado al píxel y la pieza no.
        let [x, y, w, h] = e.rect;
        let cubierto = corte([x - 1.0, y - 1.0, w + 2.0, h + 2.0], donde);
        if cubierto[2] * cubierto[3] < 0.95 * donde[2] * donde[3] {
            return false;
        }
        let suya = capa(elementos, p);
        // Lo que vuela no va dentro de nadie.
        let entera = suya.0 || e.parent.is_none_or(|p| elementos[p].opacity > 0.95);
        // La cabecera de los resultados va antes que sus filas y se pinta después.
        let encima = suya > desde || esmerila && e.key.as_deref() == Some("cristal");
        (opaca || entera)
            && encima
            && suya < hasta
            && !antepasados(elementos, abajo).any(|x| x == p)
    })
}

/// Los pares de textos que se leen uno encima de otro.
pub(super) fn encimados(elementos: &[ElementInfo]) -> Vec<String> {
    let letras = letras(elementos);
    let mut salen = Vec::new();
    for (i, a) in letras.iter().enumerate() {
        let siguientes = letras[i + 1..].iter();
        for b in siguientes.take_while(|b| b.tinta[1] < a.tinta[1] + a.tinta[3]) {
            let comun = corte(a.tinta, b.tinta);
            if comun[2] < 2.0 || comun[3] < 1.5 {
                continue;
            }
            if !hay_algo_en_medio(elementos, a.puesto, b.puesto, comun) {
                salen.push(format!("«{}» sobre «{}»", a.texto, b.texto));
            }
        }
    }
    salen
}

/// Cuántas veces se ve cada texto casi en el mismo sitio: dos es una copia que se va y otra que llega.
/// Las palabras sueltas se repiten en cada fila y no cuentan.
/// Lo que nombra un cuadro puede leerse también detrás, en su ficha: esas dos no son la misma que va y viene.
fn cuentas(elementos: &[ElementInfo]) -> HashMap<(String, u32), usize> {
    const CERCA: f32 = 60.0;
    const CORTA: usize = 9;
    let en_un_cuadro = |de: usize| {
        antepasados(elementos, de)
            .any(|p| elementos[p].key.as_deref() == Some("dentro-del-dialogo"))
    };
    /// Dónde está, y si va dentro de un cuadro.
    type Copia = ([f32; 4], bool);
    let mut sitios: HashMap<(&str, u32), Vec<Copia>> = HashMap::new();
    for l in letras(elementos) {
        let cuerpo = elementos[l.puesto]
            .text_style
            .as_ref()
            .map_or(0.0, |e| e.size);
        if l.texto.chars().count() >= CORTA {
            let clave = (l.texto, (cuerpo * 10.0) as u32);
            let suyo = (l.tinta, en_un_cuadro(l.puesto));
            sitios.entry(clave).or_default().push(suyo);
        }
    }
    let vecinas = |(a, en_a): &Copia, (b, en_b): &Copia| {
        en_a == en_b && (a[0] - b[0]).abs() < CERCA && (a[1] - b[1]).abs() < CERCA
    };
    sitios
        .into_iter()
        .map(|((texto, cuerpo), s)| {
            let mayor = s
                .iter()
                .map(|a| s.iter().filter(|b| vecinas(a, b)).count())
                .max();
            ((texto.to_owned(), cuerpo), mayor.unwrap_or(0))
        })
        .collect()
}

/// Lo que prepara una escena, sin montarla.
pub(super) fn estado_de(nombre: &str) -> State {
    let mut s = State::default();
    let escena = ESCENAS.iter().find(|(n, _)| *n == nombre);
    escena
        .unwrap_or_else(|| panic!("no hay escena «{nombre}»"))
        .1(&mut s);
    s
}

/// La app en una escena, ya quieta.
pub(super) fn abrir(nombre: &str, ancho: f32, quieto: bool) -> Runtime<State> {
    let preparar = ESCENAS
        .iter()
        .find(|(n, _)| *n == nombre)
        .unwrap_or_else(|| panic!("no hay escena «{nombre}»"))
        .1;
    let mut rt =
        App::new(crate::app_spec_aislada()).headless_runtime((ancho, ALTO), Env::new(true, 1.0));
    preparar(&mut rt.state);
    rt.set_system_reduced_motion(quieto);
    for _ in 0..3 {
        rt.frame(FOTOGRAMA);
        rt.settle_all();
    }
    // Rune solo hace viajar lo que ya se había visto quieto.
    for _ in 0..3 {
        rt.frame(FOTOGRAMA);
    }
    rt
}

/// Hace un cambio como si lo pidiera la persona y mira `fotogramas` seguidos: lo que se encima y lo que se ve dos veces, con el
/// fotograma en que empieza.
pub(super) fn recorrer(
    rt: &mut Runtime<State>,
    fotogramas: usize,
    cambio: impl FnOnce(&mut State, &mut Tx),
) -> Vec<String> {
    mirar(rt, fotogramas, |s, tx| {
        tx.animated();
        cambio(s, tx);
    })
}

/// Lo mismo cuando llega solo, de la red o de los motores: Rune lo pone de golpe.
fn mirar(
    rt: &mut Runtime<State>,
    fotogramas: usize,
    cambio: impl FnOnce(&mut State, &mut Tx),
) -> Vec<String> {
    let antes = rt.elements();
    // Lo que ya estaba encimado en reposo no es del movimiento.
    let mut vistos: HashSet<String> = encimados(&antes).into_iter().collect();
    let antes = cuentas(&antes);
    rt.update(cambio);
    let mut salen = Vec::new();
    let mut contados = Vec::new();
    for n in 0..fotogramas {
        rt.frame(FOTOGRAMA);
        let elementos = rt.elements();
        for par in encimados(&elementos) {
            if vistos.insert(par.clone()) {
                salen.push(format!("{n:>2}: {par}"));
            }
        }
        contados.push(cuentas(&elementos));
    }
    let Some(ultimo) = contados.last().cloned() else {
        return salen;
    };
    if fotogramas < COMPLETO {
        // A medias no se sabe cuántas tenían que verse.
        return salen;
    }
    let mut dobles = HashSet::new();
    for (n, cuenta) in contados.iter().enumerate() {
        for (texto, veces) in cuenta {
            let tope = antes
                .get(texto)
                .max(ultimo.get(texto))
                .copied()
                .unwrap_or(1);
            if *veces > tope && dobles.insert(texto.clone()) {
                salen.push(format!("{n:>2}: «{}» se ve {veces} veces", texto.0));
            }
        }
    }
    salen
}

/// Cada cuántas escenas se mira una. Con `UNDALOAD_MOVIMIENTO=todo` se recorren todas, que lleva minutos.
fn salto() -> usize {
    if std::env::var_os("UNDALOAD_MOVIMIENTO").is_some() {
        1
    } else {
        5
    }
}

/// Lo que hay que hacer, y lo contrario.
type Cambio = Box<dyn FnMut(&mut State, &mut Tx)>;

/// Un camino de ida y vuelta: entero, a medias y otra vez entero. `caso` va delante de cada queja.
fn ida_y_vuelta(
    nombre: &str,
    ancho: f32,
    caso: &str,
    mut montar: impl FnMut(&mut Runtime<State>) -> (Cambio, Cambio),
) -> Vec<String> {
    let mut salen = Vec::new();
    for quieto in [false, true] {
        let mut rt = abrir(nombre, ancho, quieto);
        let (mut ir, mut volver) = montar(&mut rt);
        // Quieto no hay tramos a medias: todo llega de una vez.
        let tramos: &[(&str, usize, bool)] = if quieto {
            &[("ida", 14, true), ("vuelta", 14, false)]
        } else {
            &[
                ("ida", 26, true),
                ("vuelta", 26, false),
                ("ida a medias", 5, true),
                ("vuelta a medias", 4, false),
                ("ida otra vez", 18, true),
                ("vuelta a medias", 11, false),
                ("ida final", 18, true),
            ]
        };
        for &(tramo, fotogramas, es_ida) in tramos {
            let cambio = if es_ida { &mut ir } else { &mut volver };
            salen.extend(
                recorrer(&mut rt, fotogramas, |s, tx| cambio(s, tx))
                    .into_iter()
                    .map(|q| format!("{caso} [{nombre} {ancho} quieto={quieto}] {tramo} {q}")),
            );
        }
    }
    salen
}

mod pruebas {
    use super::*;
    use crate::explorar;
    use crate::state::Pantalla;
    use undaload_sources::explorar::Clase;

    fn exigir(salen: Vec<String>) {
        assert!(salen.is_empty(), "{}:\n{}", salen.len(), salen.join("\n"));
    }

    fn pieza<'a>(elementos: &'a [ElementInfo], clave: &str) -> Option<&'a ElementInfo> {
        elementos
            .iter()
            .rfind(|e| e.key.as_deref() == Some(clave) && !e.exiting && e.opacity > SE_VE)
    }

    /// M1: de la portada a la barra y al revés viaja la caja; lo escrito va dentro y a su tamaño.
    #[test]
    fn el_buscador_viaja_con_su_caja() {
        let buscando = abrir("buscando", 1120.0, false).state.busqueda.clone();
        assert!(buscando.is_some());
        for (ancho, cajas) in [
            (1120.0, ["caja-portada", "pastilla-barra"]),
            (1600.0, ["caja-portada", "pastilla-barra"]),
            (390.0, ["caja-portada", "caja-cabecera"]),
        ] {
            for quieto in [false, true] {
                let mut rt = abrir("inicio", ancho, quieto);
                rt.update(|s, _| s.consulta = rune::TextEdit::new("metropolis"));
                for _ in 0..3 {
                    rt.frame(FOTOGRAMA);
                }
                let mut vuelos = 0;
                let mut quejas = Vec::new();
                // Se busca, se deshace a medias, se busca otra vez y se vuelve.
                for (busca, fotogramas) in [(true, 6), (false, 5), (true, 45), (false, 45)] {
                    let vistos: HashSet<_> = encimados(&rt.elements()).into_iter().collect();
                    let suya = buscando.clone().filter(|_| busca);
                    rt.update(move |s, tx| {
                        s.busqueda = suya;
                        tx.animated();
                    });
                    for n in 0..fotogramas {
                        rt.frame(FOTOGRAMA);
                        assert_eq!(rt.state.en_portada.get().0, Some(!busca));
                        let e = rt.elements();
                        let caso = format!("{ancho} quieto={quieto} busca={busca} {n}");
                        quejas.extend(
                            encimados(&e)
                                .into_iter()
                                .filter(|p| !vistos.contains(p))
                                .map(|p| format!("{caso}: {p}")),
                        );
                        let caja = cajas.iter().find_map(|c| pieza(&e, c));
                        vuelos += usize::from(caja.is_some_and(viaja));
                        let Some(letra) = pieza(&e, "consulta") else {
                            continue;
                        };
                        let Some(caja) = caja else {
                            quejas.push(format!("{caso}: lo escrito va sin caja"));
                            continue;
                        };
                        if viaja(letra) && (caja.rect[1] - caja.target[1]).abs() < 0.2
                            || (letra.scale - 1.0).abs() > 0.02
                        {
                            quejas.push(format!("{caso}: viaja la letra, a {:.2}", letra.scale));
                        }
                        let dentro = corte(letra.visible, caja.rect);
                        if dentro[2] + 1.0 < letra.visible[2] || dentro[3] + 1.0 < letra.visible[3]
                        {
                            quejas.push(format!(
                                "{caso}: lo escrito, en {:?}, se sale de {:?}",
                                letra.visible, caja.rect
                            ));
                        }
                    }
                }
                exigir(quejas);
                assert_eq!(vuelos > 0, !quieto, "{ancho}: el viaje se conserva");
            }
        }
    }

    /// Mientras la caja cruza la cabecera de los resultados, la cabecera aún no se lee. Si se llega de otra sección, no
    /// hay caja que esperar.
    #[test]
    fn la_cabecera_sale_cuando_el_buscador_ya_ha_pasado() {
        let se_ve =
            |e: &[ElementInfo]| pieza(e, "como-se-ve").map_or(0.0, |p| p.opacity * p.layer_opacity);
        let buscando = abrir("buscando", 1120.0, false).state.busqueda.clone();
        let mut rt = abrir("inicio", 1120.0, false);
        rt.update(move |s, tx| {
            s.preferencias.por_obra = true;
            s.busqueda = buscando;
            tx.animated();
        });
        let mut cruza = 0;
        for n in 0..45 {
            rt.frame(FOTOGRAMA);
            let e = rt.elements();
            let (Some(caja), Some(orden)) = (
                pieza(&e, "pastilla-barra"),
                e.iter().rfind(|e| e.key.as_deref() == Some("como-se-ve")),
            ) else {
                continue;
            };
            let [_, y, _, alto] = caja.rect;
            let [_, suya, _, mide] = orden.target;
            if y < suya + mide && suya < y + alto {
                cruza += 1;
                let tinta = se_ve(&e);
                assert!(
                    tinta < 0.45,
                    "{n}: la caja le pasa por delante con {tinta:.2}"
                );
            }
        }
        assert!(cruza > 0, "la caja ya no pasa por ahí");
        assert!(se_ve(&rt.elements()) > 0.99, "la cabecera se queda");

        let mut rt = abrir("buscando", 1120.0, false);
        rt.update(|s, _| s.preferencias.por_obra = true);
        for destino in [Pantalla::Descargas, Pantalla::Buscar] {
            rt.update(|s, tx| {
                tx.animated();
                s.ir_a(destino);
            });
            for _ in 0..15 {
                rt.frame(FOTOGRAMA);
            }
        }
        let tinta = se_ve(&rt.elements());
        assert!(
            tinta > 0.9,
            "desde otra sección sale como siempre: {tinta:.2}"
        );
    }

    /// Lo que dice Undine no se lee encima del mar que aún baja: sale cuando acaba, y sale.
    #[test]
    fn el_bocadillo_espera_a_que_baje_el_mar() {
        for ancho in [1440.0, 1120.0, 390.0] {
            let mut rt = abrir("undine-miedo", ancho, false);
            assert!(pieza(&rt.elements(), "undine-dice").is_some(), "{ancho}");
            let mensajes = estado_de("undine-al-lado").mensajes;
            rt.update(move |s, tx| {
                tx.animated();
                s.mensajes = mensajes;
            });
            let mut bajando = 0;
            for n in 0..90 {
                rt.frame(FOTOGRAMA);
                let queda = -rt.state.oceano.falta()[1];
                if queda < 12.0 {
                    continue;
                }
                bajando += 1;
                assert!(
                    pieza(&rt.elements(), "undine-dice").is_none(),
                    "{ancho}, {n}: habla con el mar a {queda:.0} puntos de su sitio"
                );
            }
            assert!(bajando > 10, "{ancho}: el mar baja a la vista");
            assert!(
                pieza(&rt.elements(), "undine-dice").is_some(),
                "{ancho}: al acabar lo dice"
            );
        }
    }

    /// M2: con algo bajando, ni «Ahora» ni el muelle pisan lo que tienen al lado.
    #[test]
    fn el_lateral_y_el_muelle_entran_y_salen_por_turnos() {
        let mut salen = Vec::new();
        for ancho in [1600.0, 1120.0, 760.0, 390.0] {
            for destino in [Pantalla::Descargas, Pantalla::Asistente, Pantalla::Ajustes] {
                salen.extend(ida_y_vuelta(
                    "buscar-con-descargas",
                    ancho,
                    destino.titulo(),
                    |rt| {
                        let origen = rt.state.pantalla;
                        (
                            Box::new(move |s, _| s.ir_a(destino)),
                            Box::new(move |s, _| s.ir_a(origen)),
                        )
                    },
                ));
            }
            // Y al empezar o acabar de bajar, sin moverse de sitio.
            salen.extend(ida_y_vuelta(
                "buscar-con-descargas",
                ancho,
                "empieza y acaba",
                |rt| {
                    let suyas = rt.state.transferencias.clone();
                    let altas = std::mem::take(&mut rt.state.altas);
                    assert!(!suyas.is_empty() || !altas.is_empty());
                    let una = suyas.first().cloned();
                    (
                        Box::new(move |s, _| s.transferencias = una.clone().into_iter().collect()),
                        Box::new(move |s, _| {
                            if s.transferencias.len() == 1 {
                                s.transferencias.clear();
                            } else {
                                s.transferencias = suyas.clone();
                            }
                        }),
                    )
                },
            ));
        }
        exigir(salen);
    }

    /// Los botones que salen solo a veces caben en la fila: mide lo mismo con ellos que sin ellos.
    #[test]
    fn un_boton_de_mas_no_hace_crecer_la_fila() {
        for ancho in (980..=1900).step_by(230) {
            for con_ficha in [false, true] {
                let mut rt = abrir("descargas", ancho as f32, true);
                let fallida = |t: &&mut undaload_engines::Transferencia| {
                    t.estado == undaload_engines::EstadoDescarga::Error
                };
                let ts = &mut rt.state.transferencias;
                let suya = ts.iter_mut().find(fallida).expect("una fallida");
                suya.motor = undaload_engines::EngineKind::Directa;
                let id = suya.infohash.clone();
                let otra = ts[0].infohash.clone();
                rt.state.descarga_abierta = con_ficha.then_some(otra);
                let clave = format!("descarga-{id}");
                type Caso = (&'static str, &'static str, bool);
                let casos: [Caso; 3] = [
                    (
                        "Reintentar",
                        "Se ha parado sin decir por qué. Pulsa Reintentar",
                        false,
                    ),
                    (
                        "Hacer sitio",
                        "No queda espacio en el disco; seguirá sola",
                        false,
                    ),
                    (
                        "Pegar otro enlace",
                        "El servidor no deja descargar con ese enlace (error 403)",
                        true,
                    ),
                ];
                let altos = casos.map(|(boton, motivo, caducada)| {
                    let id = id.clone();
                    rt.update(move |s, tx| {
                        s.motivos.insert(id.clone(), motivo.to_owned());
                        s.caducadas.clear();
                        if caducada {
                            s.caducadas.insert(id);
                        }
                        tx.instant();
                    });
                    rt.frame(FOTOGRAMA);
                    rt.settle_all();
                    let e = rt.elements();
                    assert!(
                        e.iter().any(|e| e.text.as_deref() == Some(boton)),
                        "{ancho}: no sale «{boton}»"
                    );
                    alturas(&e, &[&clave])[&clave][1]
                });
                assert!(
                    altos.iter().all(|a| (a - altos[0]).abs() < 0.5),
                    "{ancho}, ficha {con_ficha}: {altos:?}"
                );
            }
        }
        // «Seguir», en las filas de los episodios.
        for ancho in [390.0, 1000.0, 1120.0, 1600.0] {
            let rt = abrir("resultados-serie", ancho, true);
            let e = rt.elements();
            let filas: Vec<_> = e
                .iter()
                .filter(|e| e.role == "listitem" && e.opacity > SE_VE)
                .collect();
            assert!(filas.len() > 2);
            for fila in &filas {
                assert!((fila.rect[3] - filas[0].rect[3]).abs() < 0.5, "{ancho}");
            }
        }
    }

    /// Las superficies que se ponen para viajar se quitan al llegar, sin que nadie toque nada.
    #[test]
    fn lo_que_se_pone_para_viajar_se_quita_al_llegar() {
        let desenfoque = |rt: &Runtime<State>, clave: &str| {
            let elementos = rt.elements();
            let suya = |e: &&ElementInfo| e.key.as_deref() == Some(clave) && !e.exiting;
            let esta = elementos.iter().find(suya);
            esta.unwrap_or_else(|| panic!("no está {clave}"))
                .backdrop_blur
        };
        type Cambio = fn(&mut State);
        let casos: [(&str, &str, Cambio); 2] = [
            ("inicio", "pastilla-barra", |s| {
                s.ir_a(Pantalla::Asistente);
            }),
            ("descargas", "renglon-a1", |s| {
                s.transferencias[0].estado = undaload_engines::EstadoDescarga::Pausada;
            }),
        ];
        for (nombre, clave, cambio) in casos {
            for quieto in [false, true] {
                let mut rt = abrir(nombre, 1120.0, quieto);
                rt.update(|s, tx| {
                    cambio(s);
                    tx.animated();
                });
                rt.frame(FOTOGRAMA);
                assert!(desenfoque(&rt, clave) > 8.0, "{clave}: tapa al salir");
                for _ in 0..24 {
                    rt.frame(FOTOGRAMA);
                }
                assert!(desenfoque(&rt, clave) > 8.0, "{clave}: y de camino");
                for _ in 0..30 {
                    rt.frame(FOTOGRAMA);
                }
                assert!(desenfoque(&rt, clave).abs() < 0.1, "{clave}: ya ha llegado");
            }
        }
    }

    /// Las filas de una lista por su clave, con la altura a la que se ven.
    fn alturas(elementos: &[ElementInfo], prefijos: &[&str]) -> HashMap<String, [f32; 2]> {
        elementos
            .iter()
            .filter(|e| !e.exiting && e.opacity > SE_VE)
            .filter_map(|e| {
                let clave = e.key.as_deref()?;
                prefijos
                    .iter()
                    .any(|p| clave.starts_with(p))
                    .then(|| (clave.to_owned(), [e.rect[1], e.rect[3]]))
            })
            .collect()
    }

    /// M3: se pulse la fila que se pulse, no se va de debajo del puntero en ningún fotograma.
    #[test]
    fn la_fila_pulsada_no_se_mueve_a_ningun_ancho() {
        let mut quejas = Vec::new();
        for nombre in [
            "descargas",
            "descargas-cola",
            "descargas-terminadas",
            "descargas-series",
            "resistencia-descargas",
            "red-por-elegir",
            "descargas-sin-vpn",
            "torrent-comprobando",
            "enlace-caducado",
        ] {
            for ancho in (720..=1920).step_by(24 * salto()) {
                for quieto in [false, true] {
                    let mut rt = abrir(nombre, ancho as f32, quieto);
                    rt.state.dialogo = None;
                    rt.state.descarga_abierta = None;
                    rt.state.ancho_detalle = crate::disposicion::DETALLE_MAXIMO;
                    for _ in 0..3 {
                        rt.frame(0.0);
                        rt.settle_all();
                    }
                    let filas = ["descarga-"];
                    let antes = alturas(&rt.elements(), &filas);
                    let Some(una) = rt.state.filas().first().map(|f| f.id.clone()) else {
                        continue;
                    };
                    // Se abre, se cierra a medias, se vuelve a abrir y se cierra.
                    for (abre, fotogramas) in [(true, 5), (false, 4), (true, 30), (false, 30)] {
                        let id = una.clone();
                        rt.update(move |s, tx| {
                            crate::runtime::mirar(s, abre.then_some(id));
                            tx.animated();
                        });
                        for n in 0..fotogramas {
                            rt.frame(FOTOGRAMA);
                            for (clave, [y, alto]) in alturas(&rt.elements(), &filas) {
                                let Some(&[y0, alto0]) = antes.get(&clave) else {
                                    continue;
                                };
                                if (y - y0).abs() > 0.5 || (alto - alto0).abs() > 0.5 {
                                    quejas.push(format!(
                                        "{nombre} {ancho} quieto={quieto} abre={abre} {n}: \
                                         {clave} va de {y0} a {y} y mide {alto0} y {alto}"
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }
        quejas.truncate(40);
        exigir(quejas);
    }

    #[test]
    fn entre_secciones() {
        let mut salen = Vec::new();
        for ancho in [1120.0, 760.0, 390.0] {
            for nombre in [
                "inicio",
                "resultados",
                "descargas",
                "asistente",
                "descargas-vacias",
                "buscar-con-descargas",
            ] {
                for destino in Pantalla::TODAS {
                    salen.extend(ida_y_vuelta(nombre, ancho, destino.titulo(), |rt| {
                        let origen = rt.state.pantalla;
                        (
                            Box::new(move |s, _| s.ir_a(destino)),
                            Box::new(move |s, _| s.ir_a(origen)),
                        )
                    }));
                }
            }
        }
        exigir(salen);
    }

    #[test]
    fn dialogos() {
        let mut salen = Vec::new();
        let con_dialogo = ESCENAS
            .iter()
            .filter(|(n, _)| estado_de(n).dialogo.is_some());
        for (nombre, _) in con_dialogo.step_by(salto()) {
            for ancho in [1120.0, 390.0] {
                salen.extend(ida_y_vuelta(nombre, ancho, "diálogo", |rt| {
                    let suyo = rt.state.dialogo.clone();
                    (
                        Box::new(|s, _| s.dialogo = None),
                        Box::new(move |s, _| s.dialogo = suyo.clone()),
                    )
                }));
            }
        }
        exigir(salen);
    }

    #[test]
    fn avisos() {
        let mut salen = Vec::new();
        let con_aviso = ESCENAS.iter().filter(|(n, _)| estado_de(n).aviso.is_some());
        for (nombre, _) in con_aviso.step_by(salto()) {
            for ancho in [1120.0, 390.0] {
                salen.extend(ida_y_vuelta(nombre, ancho, "aviso", |rt| {
                    let suyo = rt.state.aviso.clone();
                    (
                        Box::new(|s, _| s.aviso = None),
                        Box::new(move |s, _| s.aviso = suyo.clone()),
                    )
                }));
            }
        }
        exigir(salen);
    }

    #[test]
    fn fichas() {
        let mut salen = Vec::new();
        let fichas = ESCENAS.iter().filter_map(|(nombre, _)| {
            let s = estado_de(nombre);
            let suyas = (s.abierto.clone(), s.descarga_abierta.clone());
            (suyas.0.is_some() || suyas.1.is_some()).then_some((nombre, suyas))
        });
        for (nombre, (resultado, descarga)) in fichas.step_by(salto()) {
            // Al cerrarla, la barra de lo marcado se ensancha y sus nombres se pisan un momento. Pendiente de arreglar.
            if *nombre == "elegidas-ficha" {
                continue;
            }
            for ancho in [1120.0, 900.0, 390.0] {
                salen.extend(ida_y_vuelta(nombre, ancho, "ficha", |_| {
                    let (r, d) = (resultado.clone(), descarga.clone());
                    (
                        Box::new(|s, _| (s.abierto, s.descarga_abierta) = (None, None)),
                        Box::new(move |s, _| {
                            (s.abierto, s.descarga_abierta) = (r.clone(), d.clone());
                        }),
                    )
                }));
            }
        }
        exigir(salen);
    }

    /// Al abrir o cerrar la ficha, la barra de lo marcado se queda sin los nombres de sus botones o los recupera. En las
    /// escenas que tocan de cada cinco no siempre están estas.
    #[test]
    fn la_barra_de_lo_marcado_no_se_pisa() {
        let mut salen = Vec::new();
        for nombre in ["elegidas-ficha", "resultados-marcados"] {
            let s = estado_de(nombre);
            let suyo = s.abierto.clone();
            let suya = s.descarga_abierta.clone();
            // De los resultados no hay escena con las dos cosas: se abre el primero.
            let suyo = suyo.or_else(|| s.resultados.first().filter(|_| suya.is_none()).cloned());
            for ancho in [1120.0, 1000.0, 900.0] {
                salen.extend(ida_y_vuelta(nombre, ancho, "barra", |_| {
                    let (r, d) = (suyo.clone(), suya.clone());
                    (
                        Box::new(|s, _| (s.abierto, s.descarga_abierta) = (None, None)),
                        Box::new(move |s, _| {
                            (s.abierto, s.descarga_abierta) = (r.clone(), d.clone());
                        }),
                    )
                }));
            }
        }
        exigir(salen);
    }

    /// Las fichas que no son de un resultado ni de una descarga.
    #[test]
    fn las_demas_fichas() {
        /// Quita lo abierto y lo devuelve.
        fn de<T: Clone + 'static>(
            rt: &mut Runtime<State>,
            campo: fn(&mut State) -> &mut Option<T>,
        ) -> (Cambio, Cambio) {
            let suyo = campo(&mut rt.state).clone();
            assert!(suyo.is_some(), "no hay ninguna abierta");
            (
                Box::new(move |s, _| *campo(s) = None),
                Box::new(move |s, _| (*campo(s)).clone_from(&suyo)),
            )
        }
        type Montar = fn(&mut Runtime<State>) -> (Cambio, Cambio);
        let casos: [(&str, Montar); 6] = [
            ("biblioteca-ficha", |rt| {
                de(rt, |s| &mut s.biblioteca.abierta)
            }),
            ("biblioteca-ficha", |rt| {
                rt.update(|s, _| {
                    s.preferencias.biblioteca.vista = crate::biblioteca::Vista::Lista;
                });
                for _ in 0..3 {
                    rt.frame(FOTOGRAMA);
                    rt.settle_all();
                }
                de(rt, |s| &mut s.biblioteca.abierta)
            }),
            ("biblioteca-ficha-grupo", |rt| {
                de(rt, |s| &mut s.biblioteca.abierta)
            }),
            ("musica-una-cancion", |rt| {
                de(rt, |s| &mut s.biblioteca.abierta)
            }),
            ("compras-ficha", |rt| de(rt, |s| &mut s.compras.abierta)),
            ("carpetas-de-otro", |rt| de(rt, |s| &mut s.carpetas.abierta)),
        ];
        let mut salen = Vec::new();
        for (nombre, montar) in casos {
            for ancho in [1280.0, 1120.0] {
                salen.extend(ida_y_vuelta(nombre, ancho, "ficha", montar));
            }
        }
        exigir(salen);
    }

    /// Explorar: la ficha se abre y se cierra, llegan los modelos y se pasa a otra clase.
    #[test]
    fn explorar() {
        /// Cambia lo que se explora por lo de otra escena, y al revés.
        fn por_lo_de(nombre: &str) -> (Cambio, Cambio) {
            let otra = std::rc::Rc::new(std::cell::RefCell::new(estado_de(nombre)));
            let cambiar = move |s: &mut State, _: &mut Tx| {
                std::mem::swap(&mut s.explorar, &mut otra.borrow_mut().explorar);
            };
            (Box::new(cambiar.clone()), Box::new(cambiar))
        }
        let mut salen = Vec::new();
        for ancho in [1120.0, 900.0, 390.0] {
            for nombre in ["modelo", "modelo-chat"] {
                salen.extend(ida_y_vuelta(nombre, ancho, "ficha de un modelo", |_| {
                    let guardada = std::rc::Rc::new(std::cell::RefCell::new(None));
                    let cambiar = move |s: &mut State, _: &mut Tx| {
                        std::mem::swap(&mut s.explorar.ficha, &mut guardada.borrow_mut());
                    };
                    (Box::new(cambiar.clone()), Box::new(cambiar))
                }));
            }
            salen.extend(ida_y_vuelta("explorar", ancho, "otra clase", |_| {
                (
                    Box::new(|s, _| explorar::elegir_clase(s, Clase::Chat)),
                    Box::new(|s, _| explorar::elegir_clase(s, Clase::Todo)),
                )
            }));
        }
        salen.extend(llega("explorar-cargando", "llegan", || {
            por_lo_de("explorar")
        }));
        salen.extend(llega("explorar", "se cae uno", || {
            por_lo_de("explorar-a-medias")
        }));
        exigir(salen);
    }

    /// Lo que llega solo y se vuelve a ir, sin que nadie lo pida.
    fn llega(nombre: &str, caso: &str, montar: impl Fn() -> (Cambio, Cambio)) -> Vec<String> {
        let mut salen = Vec::new();
        for ancho in [1120.0, 390.0] {
            for quieto in [false, true] {
                let mut rt = abrir(nombre, ancho, quieto);
                let (mut ir, mut volver) = montar();
                for (tramo, cambio) in [("ida", &mut ir), ("vuelta", &mut volver)] {
                    salen.extend(
                        mirar(&mut rt, 12, |s, tx| cambio(s, tx))
                            .into_iter()
                            .map(|q| {
                                format!("{caso} [{nombre} {ancho} quieto={quieto}] {tramo} {q}")
                            }),
                    );
                }
            }
        }
        salen
    }

    /// Lo que cambia dentro de una pantalla, sin salir de ella.
    #[test]
    fn dentro_de_cada_pantalla() {
        fn en(nombre: &str, caso: &str, montar: fn(&mut State) -> (Cambio, Cambio)) -> Vec<String> {
            let mut salen = Vec::new();
            for ancho in [1120.0, 390.0] {
                salen.extend(ida_y_vuelta(nombre, ancho, caso, |rt| {
                    montar(&mut rt.state)
                }));
            }
            salen
        }
        fn alternar(f: fn(&mut State)) -> (Cambio, Cambio) {
            (Box::new(move |s, _| f(s)), Box::new(move |s, _| f(s)))
        }
        /// Lo que se ha buscado y lo que ha llegado, puesto tal como está en otra escena.
        fn resultados_de(nombre: &str) -> Cambio {
            let otra = estado_de(nombre);
            Box::new(move |s, _| {
                s.busqueda.clone_from(&otra.busqueda);
                s.resultados.clone_from(&otra.resultados);
                s.grupos.clone_from(&otra.grupos);
                s.lineas.clone_from(&otra.lineas);
            })
        }
        fn descargas_de(nombre: &str) -> Cambio {
            let otra = estado_de(nombre);
            Box::new(move |s, _| {
                s.transferencias.clone_from(&otra.transferencias);
                s.registro.clone_from(&otra.registro);
                s.verificaciones.clone_from(&otra.verificaciones);
            })
        }
        /// Cambia una conversación por otra, y al revés.
        fn mensajes_de(nombre: &str) -> (Cambio, Cambio) {
            let otra = std::rc::Rc::new(std::cell::RefCell::new(estado_de(nombre)));
            let cambiar = move |s: &mut State, _: &mut Tx| {
                let mut otra = otra.borrow_mut();
                std::mem::swap(&mut s.mensajes, &mut otra.mensajes);
                std::mem::swap(&mut s.encargos, &mut otra.encargos);
            };
            (Box::new(cambiar.clone()), Box::new(cambiar))
        }
        let mut salen = Vec::new();
        for nombre in ["resultados", "descargas", "asistente", "inicio"] {
            salen.extend(en(nombre, "lateral", |_| alternar(|s| s.lateral.toggle())));
            salen.extend(en(nombre, "soltar un archivo", |_| {
                alternar(|s| s.arrastrando = !s.arrastrando)
            }));
        }
        salen.extend(en("lateral-asomado", "asomarse", |_| {
            alternar(|s| crate::vista::marco::asomar(s, !s.asomado))
        }));
        salen.extend(en("resultados", "copias", |_| {
            alternar(|s| {
                let varias = s.grupos.iter().find(|g| g.copias.len() > 1);
                let clave = varias.expect("con copias").clave.clone();
                s.alternar_obra(&clave);
            })
        }));
        // Pulsado de verdad: es el botón quien dice que se ponga de golpe.
        for quieto in [false, true] {
            let mut rt = abrir("resultados", 1120.0, quieto);
            for boton in ["columna-Tamaño", "columna-Fecha", "columna-Más compartidos"] {
                rt.click(boton);
                for n in 0..20 {
                    rt.frame(FOTOGRAMA);
                    let pares = encimados(&rt.elements()).into_iter();
                    salen.extend(pares.map(|p| format!("{boton} quieto={quieto} {n}: {p}")));
                }
            }
        }
        salen.extend(en("resultados", "otra categoría", |_| {
            (resultados_de("buscando"), resultados_de("resultados"))
        }));
        for otra in [
            "resultados",
            "sin-resultados",
            "sin-conexion",
            "ed2k-pendiente",
        ] {
            let caso = format!("llega {otra}");
            salen.extend(llega("buscando", &caso, || {
                (resultados_de(otra), resultados_de("buscando"))
            }));
        }
        for otra in ["descargas-vacias", "descargas-terminadas", "descargas-cola"] {
            let caso = format!("quedan {otra}");
            salen.extend(llega("descargas", &caso, || {
                (descargas_de(otra), descargas_de("descargas"))
            }));
        }
        salen.extend(llega("descargas", "la primera termina", || {
            alternar(|s| {
                let t = &mut s.transferencias[0];
                t.estado = if t.estado == undaload_engines::EstadoDescarga::Completada {
                    undaload_engines::EstadoDescarga::Descargando
                } else {
                    undaload_engines::EstadoDescarga::Completada
                };
            })
        }));
        // Pausar y seguir se ve en el acto: la fila cambia de grupo.
        salen.extend(en("descargas", "pausar", |_| {
            alternar(|s| {
                let t = &mut s.transferencias[0];
                t.estado = if t.estado == undaload_engines::EstadoDescarga::Pausada {
                    undaload_engines::EstadoDescarga::Descargando
                } else {
                    undaload_engines::EstadoDescarga::Pausada
                };
            })
        }));
        salen.extend(en("descargas", "quitar una", |s| {
            let suyas = s.transferencias.clone();
            (
                Box::new(|s, _| {
                    s.transferencias.remove(1);
                }),
                Box::new(move |s, _| s.transferencias = suyas.clone()),
            )
        }));
        salen.extend(en("descargas", "quitarlas todas", |s| {
            let (suyas, altas) = (s.transferencias.clone(), std::mem::take(&mut s.altas));
            drop(altas);
            (
                Box::new(|s, _| s.transferencias.clear()),
                Box::new(move |s, _| s.transferencias = suyas.clone()),
            )
        }));
        salen.extend(en("resistencia-descargas", "un solo grupo", |_| {
            alternar(|s| {
                s.grupo = match s.grupo {
                    None => Some(crate::state::Grupo::Terminadas),
                    Some(_) => None,
                };
            })
        }));
        for plegado in [crate::state::Plegado::Torrent, crate::state::Plegado::Datos] {
            for ancho in [1120.0, 390.0] {
                salen.extend(ida_y_vuelta("torrent-control", ancho, "plegado", |_| {
                    let cambio = move |s: &mut State, _: &mut Tx| {
                        if !s.desplegados.remove(&plegado) {
                            s.desplegados.insert(plegado);
                        }
                    };
                    (Box::new(cambio), Box::new(cambio))
                }));
            }
        }
        for otra in [
            "asistente",
            "asistente-plan",
            "asistente-propone",
            "asistente-paquete-te-toca",
            "asistente-plan-hecho",
        ] {
            let caso = format!("contesta {otra}");
            for ancho in [1120.0, 390.0] {
                salen.extend(ida_y_vuelta("asistente-vacio", ancho, &caso, |_| {
                    mensajes_de(otra)
                }));
            }
        }
        salen.extend(en("asistente", "piensa", |_| {
            alternar(|s| s.pensando = !s.pensando)
        }));
        salen.extend(en("ajustes", "avanzado", |_| {
            alternar(|s| s.selectores.avanzado = Some(s.selectores.avanzado != Some(true)))
        }));
        // Al elegir Juegos sin haber buscado, el buscador sube y sale lo que hay.
        salen.extend(en("juegos", "a Juegos y vuelta", |_| {
            use undaload_sources::Category;
            (
                Box::new(|s, _| s.categoria = None),
                Box::new(|s, _| s.categoria = Some(Category::Games)),
            )
        }));
        for otra in ["juegos", "juegos-vacio", "juegos-sin-red"] {
            let caso = format!("llega {otra}");
            salen.extend(llega("juegos-cargando", &caso, || {
                let escaparate_de = |nombre: &str| -> Cambio {
                    let otra = estado_de(nombre).escaparate;
                    Box::new(move |s, _| s.escaparate.clone_from(&otra))
                };
                (escaparate_de(otra), escaparate_de("juegos-cargando"))
            }));
        }
        salen.extend(en("fuentes", "sin acceso", |_| {
            alternar(|s| s.ver_sin_acceso = !s.ver_sin_acceso)
        }));
        salen.extend(en("continuar", "vaciar", |_| {
            alternar(|s| s.continuar.vaciando = !s.continuar.vaciando)
        }));
        salen.extend(en("continuar", "quitar una", |s| {
            let suyas = s.continuar.tarjetas.clone();
            (
                Box::new(|s, _| {
                    s.continuar.tarjetas.remove(0);
                }),
                Box::new(move |s, _| s.continuar.tarjetas = suyas.clone()),
            )
        }));
        // Sin ninguna, la portada vuelve a ser la de siempre.
        salen.extend(en("continuar", "quitarlas todas", |s| {
            let suyas = s.continuar.tarjetas.clone();
            (
                Box::new(|s, _| s.continuar.tarjetas.clear()),
                Box::new(move |s, _| s.continuar.tarjetas = suyas.clone()),
            )
        }));
        salen.extend(en("conversaciones", "abrir y cerrar la lista", |_| {
            alternar(|s| s.conversaciones.a_la_vista = !s.conversaciones.a_la_vista)
        }));
        salen.extend(en("conversaciones", "borrar", |_| {
            alternar(|s| {
                s.conversaciones.borrando = match s.conversaciones.borrando {
                    None => Some("muestra-1".to_owned()),
                    Some(_) => None,
                };
            })
        }));
        // El pie del lateral.
        salen.extend(en("resultados", "modo tranquilo", |_| {
            alternar(|s| s.tranquilo = !s.tranquilo)
        }));
        salen.extend(en("ajustes", "otro icono", |_| {
            use crate::icono::{Icono, elegir};
            (
                Box::new(|s, _| elegir(s, Icono::Lisa)),
                Box::new(|s, _| elegir(s, Icono::Puntos)),
            )
        }));
        salen.extend(en("resultados", "búsqueda privada", |_| {
            alternar(|s| s.preferencias.privada = !s.preferencias.privada)
        }));
        salen.extend(llega("resultados", "una avería", || {
            alternar(|s| {
                if s.averias.pop().is_none() {
                    s.averias.push(undaload_engines::salud::Averia {
                        que: "El antivirus no arranca: mira Ajustes".to_owned(),
                        arreglada: false,
                        accion: None,
                    });
                }
            })
        }));
        salen.extend(en("resultados", "recientes", |s| {
            let suyas = s.preferencias.recientes.clone();
            (
                Box::new(|s, _| {
                    s.preferencias.recientes.remove(0);
                }),
                Box::new(move |s, _| s.preferencias.recientes = suyas.clone()),
            )
        }));
        exigir(salen);
    }

    /// Abrir y cerrar lo que se despliega, pulsando de verdad.
    #[test]
    fn desplegables() {
        let mut salen = Vec::new();
        for (nombre, boton, anchos) in [
            ("ajustes", "Límite de descarga", &[1120.0, 390.0][..]),
            ("ajustes", "Dejar de compartir", &[1120.0]),
        ] {
            for &ancho in anchos {
                let mut rt = abrir(nombre, ancho, false);
                // Van por debajo del aspecto: hay que bajar hasta ellos.
                rt.state.selectores.pedido = Some(crate::vista::ajustes::Apartado::Descargas);
                for _ in 0..30 {
                    rt.frame(FOTOGRAMA);
                }
                let se_pulsa = |rt: &Runtime<State>| {
                    let suyo = rt.find_by_role("combobox", boton).expect(boton);
                    suyo.visible[3] >= suyo.rect[3]
                };
                for _ in 0..20 {
                    if se_pulsa(&rt) {
                        break;
                    }
                    rt.wheel(ancho * 0.6, 400.0, -60.0);
                    for _ in 0..10 {
                        rt.frame(FOTOGRAMA);
                    }
                }
                for vuelta in 0..3 {
                    let vistos: HashSet<_> = encimados(&rt.elements()).into_iter().collect();
                    rt.click_by_role("combobox", boton);
                    for n in 0..24 {
                        rt.frame(FOTOGRAMA);
                        let pares = encimados(&rt.elements()).into_iter();
                        salen.extend(
                            pares
                                .filter(|p| !vistos.contains(p))
                                .map(|p| format!("{boton} {ancho} {vuelta} {n}: {p}")),
                        );
                    }
                }
            }
        }
        exigir(salen);
    }

    /// Un diálogo que da paso a otro, sin cerrarse en medio.
    #[test]
    fn de_un_dialogo_a_otro() {
        let todos: Vec<(&str, crate::state::Dialogo)> = ESCENAS
            .iter()
            .filter_map(|(nombre, _)| Some((*nombre, estado_de(nombre).dialogo.clone()?)))
            .collect();
        let mut salen = Vec::new();
        for dos in todos.windows(2).step_by(salto()) {
            let caso = format!("a {}", dos[1].0);
            let montar = || -> (Cambio, Cambio) {
                let (uno, otro) = (dos[0].1.clone(), dos[1].1.clone());
                (
                    Box::new(move |s, _| s.dialogo = Some(otro.clone())),
                    Box::new(move |s, _| s.dialogo = Some(uno.clone())),
                )
            };
            // El mismo con otros datos cambia al escribir o al llegar algo, y eso no se anima.
            let mismo = std::mem::discriminant(&dos[0].1) == std::mem::discriminant(&dos[1].1);
            salen.extend(if mismo {
                llega(dos[0].0, &caso, montar)
            } else {
                ida_y_vuelta(dos[0].0, 1120.0, &caso, |_| montar())
            });
        }
        // Los pasos que da la persona dentro de uno.
        type Paso = fn(&mut State);
        let pasos: [(&str, &str, Paso); 4] = [
            ("anadir", "más opciones", crate::nombrar::alternar_mas),
            (
                "anadir-nombres",
                "nombres de dentro",
                crate::nombrar::alternar_dentro,
            ),
            ("calidad", "ver todas", |s| {
                if let Some(crate::state::Dialogo::Asistente { todo, .. }) = &mut s.dialogo {
                    *todo = !*todo;
                }
            }),
            ("licencias", "abrir una", |s| {
                if let Some(crate::state::Dialogo::Licencias { abierta, .. }) = &mut s.dialogo {
                    *abierta = if abierta.is_some() { None } else { Some(0) };
                }
            }),
        ];
        for (nombre, caso, paso) in pasos {
            for ancho in [1120.0, 390.0] {
                salen.extend(ida_y_vuelta(nombre, ancho, caso, |_| {
                    (Box::new(move |s, _| paso(s)), Box::new(move |s, _| paso(s)))
                }));
            }
        }
        exigir(salen);
    }

    /// Cerrar un vídeo. Abrirlo, con su fundido, se mira donde se hace.
    #[test]
    fn el_video_al_cerrarse() {
        let mut salen = Vec::new();
        for (nombre, _) in ESCENAS {
            let s = estado_de(nombre);
            if s.viendo.is_none() || s.flotante.is_some() {
                continue;
            }
            for ancho in [1120.0, 390.0] {
                let mut rt = abrir(nombre, ancho, false);
                salen.extend(
                    recorrer(&mut rt, 30, |s, _| s.viendo = None)
                        .into_iter()
                        .map(|q| format!("cerrar [{nombre} {ancho} quieto=false] ida {q}")),
                );
            }
        }
        exigir(salen);
    }

    /// Estrechar y ensanchar la ventana arrastrando su borde.
    #[test]
    fn al_cambiar_de_ancho() {
        let mut salen = Vec::new();
        for nombre in [
            "resultados",
            "detalle",
            "descargas",
            "descarga-detalle",
            "inicio",
            "asistente",
        ] {
            let mut rt = abrir(nombre, 1120.0, false);
            let mut vistos = HashSet::new();
            for paso in 0..60 {
                let lejos = if paso < 30 { paso } else { 60 - paso };
                let ancho = 1120.0 - 24.0 * lejos as f32;
                rt.set_viewport((ancho, ALTO), 1.0);
                rt.frame(FOTOGRAMA);
                for par in encimados(&rt.elements()) {
                    if vistos.insert(par.clone()) {
                        salen.push(format!(
                            "ancho [{nombre} {ancho} quieto=false] ida {paso}: {par}"
                        ));
                    }
                }
            }
        }
        exigir(salen);
    }
}
