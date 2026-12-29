//! La obra entera: qué es, sus temporadas (o sus discos, sus libros…) y lo demás por tipo. La misma pieza en la
//! respuesta del asistente y en «Por obra» de Buscar.
//!
//! En Buscar las temporadas se eligen arriba y los episodios de la elegida van justo debajo: por larga que sea, ninguna otra queda
//! fuera de la vista. Hasta cuatro, y con sitio, cada una dice en su pestaña qué hay; con más, o en estrecho, su número.
//!
//! En una respuesta del asistente van en renglones que se comparan de arriba abajo, con sus episodios en puntos: lleno el que se
//! puede bajar en el idioma que se mira, hueco el que falta y del color del tema el que ya se tiene. Pulsar uno baja ese episodio.

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::idioma::text;
use rune::{Align, Color, El, Spring, TextStyle, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Skeleton};
use undaload_estampas::Obra;
use undaload_sources::entera::{
    Bloque, Clase, Cuerpo, Familia, Fila, Hay, Plan, Temporada, sirve_en,
};
use undaload_sources::idioma::Lengua;

use super::bloques::{self, con_boton, superficie, titulado};
use super::piezas::{dato, estado_corto, letra_grande, linea, por_piezas, principal};
use super::resultados::fila;
use super::{Lienzo, olita, portadas};
use crate::entera::argumento::{Argumento, Contado};
use crate::entera::{self, DE_ENTRADA, Mio, ObraEntera, Paso, Tenida, Vista, con_su_año, tramos};
use crate::escrito::{self, Va};
use crate::formato;
use crate::icons;
use crate::menus::tabla::{self, Ambito};
use crate::menus::{self, Linea, Sobre};
use crate::state::{Busqueda, Resultado, State};
use crate::vista::piezas::Dice as _;

/// Con lo que se abre y se cierra el sitio del argumento: lo mismo que la lista al irse su ficha.
const SITIO: Spring = Spring::new(0.26, 0.0);
/// Con qué nombre va el argumento entre los textos que se traducen.
const DE_QUE_VA: &str = "argumento";
/// Lo que separa los renglones de la cabecera.
const ENTRE_RENGLONES: f32 = 4.0;
/// Lo más ancha que se lee bien en una columna.
pub(super) const ANCHO: f32 = 860.0;
/// Desde aquí caben dos: lo pedido, y a su lado lo demás de la obra.
const EN_DOS: f32 = 1_060.0;
/// Lo más ancha que llega a ser con dos.
const ANCHO_EN_DOS: f32 = 1_216.0;
/// El aire entre las dos, y lo que se lleva la de lo pedido.
const ENTRE_COLUMNAS: f32 = 32.0;
const LO_PEDIDO: f32 = 0.62;
/// A partir de aquí caben la portada al lado y los puntos en su columna.
pub(super) const HOLGADA: f32 = 560.0;
/// Y a partir de aquí, las temporadas en fila con lo que hay de cada una.
const ANCHA: f32 = 700.0;
/// Botones que se ven sin abrir «Más».
const BOTONES: usize = 3;
/// Lo que mide una temporada recogida: la espera mide lo mismo y nada salta al llegar.
const RENGLON: f32 = 68.0;
/// Lo que mide el de un episodio.
const DE_UN_EPISODIO: f32 = 34.0;
/// De una temporada larga, los que se enseñan cada vez que se piden más.
const TANDA: usize = 100;
/// Filas de un bloque que se ven sin pedir más.
const POCAS: usize = 5;
/// Las de cada cosa, cuando se llaman igual una novela, una película y una serie.
const UNAS_CUANTAS: usize = 3;
/// El aire de más entre lo de la serie y lo que solo sale de ella.
const AIRE_DE_LO_DEMAS: f32 = 28.0;
/// Copias que se enseñan al abrir una temporada o una fila.
const COPIAS: usize = 6;

/// Dónde se está dibujando: cambia quién lleva el botón principal.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Donde {
    /// En Buscar, a todo lo ancho.
    Buscar,
    /// En la última respuesta del asistente.
    Delante,
    /// En una respuesta de antes.
    Atras,
}

/// ¿Es la serie, y no algo que sale de ella?
fn es_de_la_serie(clase: Clase) -> bool {
    matches!(clase, Clase::Temporada(_) | Clase::SinTemporada)
}

/// Lo que se lee y, si está tapado, lo que sale en su sitio al señalar la fila. Quien la oye no lo oye sin pedirlo.
pub(super) fn hasta_senalarlo(se_lee: El, tapado: Option<El>) -> El {
    let Some(tapado) = tapado else {
        return se_lee.min_w(0.0).grow(1.0);
    };
    row()
        .min_w(0.0)
        .grow(1.0)
        .child(se_lee.min_w(0.0).grow(1.0).group_opacity(1.0, 0.0))
        .child(
            tapado
                .pin(Some(0.0), Some(0.0), Some(0.0), None)
                .a11y_hidden()
                .group_opacity(0.0, 1.0),
        )
}

/// Lo que se cuenta de una temporada, en dos renglones.
struct Dicho {
    /// «12 de 12 episodios disponibles en castellano».
    estado: String,
    /// «12,4 GB · 90 personas la comparten».
    datos: String,
}

impl Dicho {
    fn junto(&self) -> String {
        [self.estado.as_str(), &self.datos]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

#[derive(Clone)]
struct Dibujo<'a> {
    s: &'a State,
    l: &'a Lienzo,
    obra: &'a Arc<ObraEntera>,
    vista: Vista,
    mio: std::rc::Rc<Mio>,
    ancho: f32,
    /// En Buscar, y no en una respuesta del asistente.
    en_buscar: bool,
    /// La fila que baja el botón de la cabecera, con su bloque.
    propuesta: Option<(String, String)>,
}

/// Cómo se dice cada cosa que se puede hacer con una obra: en el Mac y en el móvil, igual.
struct Rotulos<'a> {
    s: &'a State,
    obra: &'a ObraEntera,
    vista: &'a Vista,
    mio: &'a Mio,
}

impl Rotulos<'_> {
    fn nombre_de(&self, paso: &Paso) -> (String, Option<&'static rune::Icon>) {
        match paso {
            Paso::BajarTemporada(n) => (self.bajar_la(*n), Some(&icons::DESCARGA)),
            Paso::BajarFila(bloque, clave) => {
                (self.bajar_fila(bloque, clave), Some(&icons::DESCARGA))
            }
            // Sigue hablando de la obra: ni la ofrece otra vez ni pasa a la siguiente.
            Paso::Abrir(tenida, nombre) => match tenida {
                Tenida::DeCamino(va) => (
                    tf!("Descargando «{nombre}» · {va} %"),
                    Some(&icons::BAJANDO),
                ),
                Tenida::Parada => (tf!("«{nombre}» se ha parado"), Some(&icons::ALERTA)),
                Tenida::Entera(_) | Tenida::EnCasa(_) => {
                    let verbo = entera::verbo_de(self.s, tenida);
                    let icono = if super::piezas::suena_o_se_ve(verbo) {
                        &icons::SEGUIR
                    } else {
                        &icons::HECHO
                    };
                    let solos = [t!("Leer"), t!("Abrir")];
                    let dicho = if super::piezas::suena_o_se_ve(verbo) || solos.contains(&verbo) {
                        tf!("{verbo} «{nombre}»")
                    } else {
                        // «Mostrar en el Finder» ya es una frase.
                        verbo.to_owned()
                    };
                    (dicho, Some(icono))
                }
            },
            Paso::Seguir(_) => (t!("Seguir la serie").to_owned(), Some(&icons::CAMPANA)),
            // «Solo en castellano» parecía contar cómo es la serie: es un filtro, y se quita con «Ver todos los idiomas».
            Paso::Solo(l) => (tf!("Ver solo {}", en_ese(*l)), None),
            Paso::Todos => (t!("Ver todos los idiomas").to_owned(), None),
            Paso::BuscarLoQueFalta => (t!("Buscar lo que falta").to_owned(), Some(&icons::LUPA)),
        }
    }

    fn bajar_la(&self, n: u32) -> String {
        let plan = self
            .temporada_numero(n)
            .and_then(|t| self.obra.plan(t, self.vista, self.mio));
        let Some(plan) = plan else {
            return tf!("Descargar la temporada {n}");
        };
        let que = match (self.tiene_algo(n), self.corrida()) {
            (true, true) => t!("Descargar lo que falta").to_owned(),
            (true, false) => tf!("Descargar lo que falta de la T{n}"),
            (false, true) => t!("Descargar la serie").to_owned(),
            (false, false) => tf!("Descargar la T{n}"),
        };
        match plan.lengua {
            // No es lo que se ha pedido: se dice antes de pulsar, no después.
            Some(l) if !self.es_lo_pedido(l) => format!("{que}{}", self.para_bajar(l)),
            Some(l) if l.se_oye_en_espanol() && self.obra.pedidas.len() != 1 => {
                format!("{que}{}", self.para_bajar(l))
            }
            _ => que,
        }
    }

    /// ¿Vale ese idioma para lo que se ha pedido? Sin pedir ninguno valen todos.
    fn es_lo_pedido(&self, l: Lengua) -> bool {
        let pedidas = &self.obra.pedidas;
        pedidas.is_empty() || pedidas.iter().any(|p| sirve_en(l, *p))
    }

    /// « en castellano», para el final de un botón. Del que no lo dice, se avisa si se ha pedido alguno.
    fn para_bajar(&self, l: Lengua) -> String {
        match l {
            Lengua::NoDice if self.obra.pedidas.is_empty() => String::new(),
            Lengua::NoDice => t!(" sin saber el idioma").to_owned(),
            _ => format!(" {}", en_ese(l)),
        }
    }

    fn bajar_fila(&self, bloque: &str, clave: &str) -> String {
        let nombre = self
            .obra
            .orden
            .bloques
            .iter()
            .filter(|b| b.clave() == bloque)
            .filter_map(|b| match &b.cuerpo {
                Cuerpo::Filas(f) => f.iter().find(|f| f.clave == clave),
                Cuerpo::Temporada(_) => None,
            })
            .map(con_su_año)
            .next()
            .unwrap_or_default();
        tf!("Descargar «{nombre}»")
    }

    fn temporada_numero(&self, n: u32) -> Option<&Temporada> {
        self.obra
            .orden
            .bloques
            .iter()
            .find_map(|b| match &b.cuerpo {
                Cuerpo::Temporada(t) if t.numero == n => Some(t),
                _ => None,
            })
    }

    fn tiene_algo(&self, n: u32) -> bool {
        [&self.mio.tengo, &self.mio.de_camino]
            .iter()
            .any(|m| m.get(&n).is_some_and(|e| !e.is_empty()))
    }

    fn corrida(&self) -> bool {
        self.obra.corrida
    }
}

/// Lo que pone el botón de un paso.
pub(crate) fn rotulo(s: &State, obra: &ObraEntera, paso: &Paso) -> String {
    let (vista, mio) = (s.enteras.de(obra.busqueda), entera::lo_mio(s, obra));
    let rotulos = Rotulos {
        s,
        obra,
        vista: &vista,
        mio: &mio,
    };
    rotulos.nombre_de(paso).0
}

/// La clave de una obra entera, que es también con la que se mide.
pub(super) fn clave(obra: &ObraEntera) -> String {
    format!("obra-{}", obra.busqueda)
}

fn de_copia(r: &Resultado) -> Sobre {
    Sobre::Resultado(Box::new(r.clone()), None)
}

/// Lo que ocupa: en Buscar, con sitio, dos columnas.
pub(super) fn ancho_de(ancho: f32, donde: Donde) -> f32 {
    if donde == Donde::Buscar && ancho >= EN_DOS {
        ancho.min(ANCHO_EN_DOS)
    } else {
        ancho.min(ANCHO)
    }
}

/// Lo que mide cada una de las dos columnas; nada si no caben.
fn columnas(ancho: f32) -> Option<(f32, f32)> {
    (ancho >= EN_DOS).then(|| {
        let una = ((ancho - ENTRE_COLUMNAS) * LO_PEDIDO).round();
        (una, ancho - ENTRE_COLUMNAS - una)
    })
}

/// La obra, en el ancho que haya.
pub(super) fn obra(s: &State, l: &Lienzo, obra: &Arc<ObraEntera>, ancho: f32, donde: Donde) -> El {
    let ancho = ancho_de(ancho, donde);
    let cabecera = Dibujo {
        s,
        l,
        obra,
        vista: if donde == Donde::Buscar {
            s.enteras.en_buscar(obra.busqueda)
        } else {
            s.enteras.de(obra.busqueda)
        },
        mio: entera::lo_mio(s, obra),
        ancho,
        en_buscar: donde == Donde::Buscar,
        propuesta: entera::pasos(s, obra)
            .into_iter()
            .next()
            .and_then(|p| match p {
                Paso::BajarFila(bloque, fila) => Some((bloque, fila)),
                _ => None,
            }),
    };
    let sola = cabecera.sola();
    // De una serie van primero sus episodios, a todo lo ancho, y debajo lo que solo sale de ella.
    let es_serie = matches!(obra.orden.familia, Familia::Serie)
        && obra
            .orden
            .bloques
            .iter()
            .any(|b| matches!(b.cuerpo, Cuerpo::Temporada(_)));
    // Con una sola cosa no hay dos columnas que llenar.
    let dos = columnas(ancho).filter(|_| sola.is_none() && !es_serie);
    // Lo pedido va siempre en la misma columna: lo que llegue después no la mueve.
    let d = Dibujo {
        ancho: dos.map_or(ancho, |(una, _)| una),
        ..cabecera.clone()
    };
    let (temporadas, demas): (Vec<&Bloque>, Vec<&Bloque>) = obra
        .orden
        .bloques
        .iter()
        .filter(|_| sola.is_none())
        .partition(|b| matches!(b.cuerpo, Cuerpo::Temporada(_)));
    let temporadas: Vec<(&Bloque, &Temporada)> = temporadas
        .into_iter()
        .filter_map(|b| match &b.cuerpo {
            Cuerpo::Temporada(t) => Some((b, t)),
            Cuerpo::Filas(_) => None,
        })
        .collect();
    let serie = (!temporadas.is_empty()).then(|| {
        let con_sitio = d.ancho >= ANCHA;
        match obra.en_tarjetas {
            _ if donde != Donde::Buscar => d.en_renglones(&temporadas),
            // Aún no consta cuántas son: su sitio, y no una forma que luego cambie por otra.
            None if con_sitio => titulado(l, t!("Temporadas"), temporadas_por_llegar(l, d.ancho)),
            _ if temporadas.len() < 2 => d.en_renglones(&temporadas),
            pocas => d.con_selector(&temporadas, con_sitio && pocas == Some(true)),
        }
    });
    let caja = col()
        .key(clave(obra))
        .role("region")
        .label(crate::idioma::dicho(tf!(
            "Todo lo de {}",
            obra.orden.titulo
        )))
        .w_full()
        .max_w(ancho)
        .gap(28.0)
        .child(cabecera.cabecera(donde))
        .children(
            sola.filter(|(bloque, f, _)| cabecera.fila_abierta(bloque, f))
                .map(|(_, f, _)| superficie(l).child(cabecera.dentro_de(f))),
        );
    // Lo de la serie manda: su OVA, su manga o su música van sin botones que compitan con el suyo y, debajo, más lejos.
    let de_serie = serie.is_some();
    let aparte = move |b: &Bloque| de_serie && !es_de_la_serie(b.clase);
    let primero_aparte = demas.iter().find(|b| aparte(b)).map(|b| b.clave());
    let hay_aparte = primero_aparte.is_some();
    let con_su_aire = move |d: &Dibujo<'_>, b: &Bloque| {
        let suyo = d.bloque(b, aparte(b));
        if dos.is_none() && primero_aparte.as_ref() == Some(&b.clave()) {
            suyo.mt(AIRE_DE_LO_DEMAS)
        } else {
            suyo
        }
    };
    let Some((una, otra)) = dos else {
        let en_dos = columnas(ancho).is_some() && hay_aparte;
        let (suyos, otros): (Vec<&Bloque>, Vec<&Bloque>) =
            demas.into_iter().partition(|b| !(en_dos && aparte(b)));
        let lo_demas = en_dos.then(|| {
            let media = Dibujo {
                ancho: ((ancho - ENTRE_COLUMNAS) / 2.0).floor(),
                ..cabecera.clone()
            };
            let columna = |cual: usize| {
                let suyos = otros.iter().enumerate().filter(|(i, _)| i % 2 == cual);
                col()
                    .w(media.ancho)
                    .gap(28.0)
                    .children(suyos.map(|(_, b)| media.bloque(b, true)))
            };
            row()
                .key("lo-demas")
                .w_full()
                .mt(AIRE_DE_LO_DEMAS)
                .gap(ENTRE_COLUMNAS)
                .items_start()
                .child(columna(0))
                .child(columna(1))
        });
        let caja = caja
            .children(serie)
            .children(suyos.into_iter().map(|b| con_su_aire(&d, b)))
            .children(lo_demas);
        return caja.children(d.menciones()).child(d.pie());
    };
    // Lo pedido, a la izquierda. Sin temporadas ni bloque de los suyos, el primero que haya.
    let familia = obra.orden.familia;
    let hay_suyo = serie.is_some() || demas.iter().any(|b| entera::de_los_suyos(b, familia));
    let (suyos, demas): (Vec<_>, Vec<_>) = demas.into_iter().enumerate().partition(|(i, b)| {
        if hay_suyo {
            entera::de_los_suyos(b, familia)
        } else {
            *i == 0
        }
    });
    let al_lado = Dibujo {
        ancho: otra,
        ..cabecera.clone()
    };
    let lo_demas = col()
        .key("lo-demas")
        .w(otra)
        .gap(28.0)
        .children(demas.into_iter().map(|(_, b)| con_su_aire(&al_lado, b)));
    let lo_demas = lo_demas.children(al_lado.menciones()).child(al_lado.pie());
    caja.child(
        row()
            .w_full()
            .gap(ENTRE_COLUMNAS)
            .items_start()
            .child(
                col()
                    .key("lo-pedido")
                    .w(una)
                    .gap(28.0)
                    .children(serie)
                    .children(suyos.into_iter().map(|(_, b)| con_su_aire(&d, b))),
            )
            .child(lo_demas),
    )
}

/// Mientras contestan: el sitio de cada cosa, del mismo tamaño que tendrá.
pub(super) fn esperando(s: &State, l: &Lienzo, titulo: &str, ancho: f32, donde: Donde) -> El {
    let entero = ancho_de(ancho, donde);
    let (portada, texto) = medidas_de_cabecera(entero);
    let ancho = columnas(entero).map_or(entero, |(una, _)| una);
    let hueco = |w: f32, h: f32| hueco(l, w, h);
    // En Buscar lo dice la cabecera, que está justo encima.
    let han = s.busqueda.as_ref().filter(|_| donde != Donde::Buscar);
    let han = han.map(|b| {
        let (ya, todas) = (b.contestadas() + b.fallidas(), b.preguntadas());
        tf!("Preguntando a las fuentes: {ya} de {todas}")
    });
    col()
        .key("obra-esperando")
        .role("status")
        .label(crate::idioma::dicho(tf!("Buscando {titulo}")))
        .w_full()
        .max_w(entero)
        .gap(28.0)
        .child(
            row()
                .w_full()
                .gap(if entero >= HOLGADA { 20.0 } else { 14.0 })
                .items_start()
                .child(hueco(portada, portada).radius(l.tk.r_card))
                .child(
                    col()
                        .min_w(0.0)
                        .grow(1.0)
                        .gap(10.0)
                        .child(titular(l, titulo, texto))
                        .children(han.map(|han| {
                            row()
                                .gap(8.0)
                                .items_center()
                                .child(olita(l))
                                .child(dato(l, han))
                        }))
                        .child(hueco(220.0_f32.min(ancho * 0.5), 12.0)),
                ),
        )
        // En Buscar, mientras no contesta nadie, el mar sube: que se busca ya lo dice él, y le pasaría por delante.
        .children((donde != Donde::Buscar).then(|| renglones_por_llegar(l, ancho).w(ancho)))
}

fn hueco(l: &Lienzo, ancho: f32, alto: f32) -> El {
    Skeleton::new().width(ancho).height(alto).build(&l.k)
}

/// El sitio de tres temporadas en renglones.
fn renglones_por_llegar(l: &Lienzo, ancho: f32) -> El {
    let hueco = |w: f32, h: f32| hueco(l, w, h);
    superficie(l).children((0..3).map(|i| {
        row()
            .h(l.k.text_size(RENGLON))
            .w_full()
            .gap(16.0)
            .items_center()
            .child(hueco(28.0, 28.0))
            .child(
                col()
                    .grow(1.0)
                    .gap(8.0)
                    .child(hueco(ancho * (0.42 - 0.06 * i as f32), 12.0))
                    .child(hueco(ancho * 0.26, 9.0)),
            )
    }))
}

/// El sitio de tres temporadas, de su mismo tamaño.
fn temporadas_por_llegar(l: &Lienzo, ancho: f32) -> El {
    let suyo = ancho_de_pestana(ancho, 3);
    row()
        .key("temporadas-por-llegar")
        .w_full()
        .gap(ENTRE_PESTANAS)
        .children((0..3).map(|_| {
            superficie(l)
                .w(suyo)
                .min_h(l.k.text_size(ALTO_DE_PESTANA))
                .justify_center()
                .gap(8.0)
                .child(hueco(l, suyo * 0.4, l.k.text_size(12.0)))
                .child(hueco(l, suyo * 0.6, l.k.text_size(10.0)))
        }))
}

/// El aire entre dos temporadas que se eligen, y lo que mide de alto la que dice qué hay.
const ENTRE_PESTANAS: f32 = 8.0;
const ALTO_DE_PESTANA: f32 = 54.0;
/// El dibujo de la elegida, con sitio y en estrecho: cabe al lado de su nombre y no baja sus episodios.
const SU_DIBUJO: [[f32; 2]; 2] = [[86.0, 48.0], [64.0, 36.0]];

fn ancho_de_pestana(ancho: f32, cuantas: usize) -> f32 {
    let n = cuantas as f32;
    ((ancho - ENTRE_PESTANAS * (n - 1.0)) / n).floor()
}

pub(super) fn medidas_de_cabecera(ancho: f32) -> (f32, f32) {
    if ancho >= HOLGADA {
        (132.0, 26.0)
    } else {
        (72.0, 21.0)
    }
}

pub(super) fn titular(l: &Lienzo, titulo: &str, cuerpo: f32) -> El {
    text(titulo.to_owned())
        .role("heading")
        .font(TextStyle::new(l.k.text_size(cuerpo), 600.0))
        .color(l.tk.tinta[0])
        .wrap_anywhere()
        .max_lines(3)
        .help_when_truncated(titulo.to_owned())
}

impl Dibujo<'_> {
    fn rotulos(&self) -> Rotulos<'_> {
        Rotulos {
            s: self.s,
            obra: self.obra,
            vista: &self.vista,
            mio: &self.mio,
        }
    }

    fn holgado(&self) -> bool {
        self.ancho >= HOLGADA
    }

    fn portada(&self, clase: Clase, de: &str, lado: [f32; 2]) -> El {
        let clave = format!("{de} {clase:?}");
        portadas::portada(
            self.s,
            self.l,
            portadas::Tema::de(crate::estampas::obra(clase.categoria(), de), &clave),
            lado,
            self.l.tk.r_card,
        )
    }

    /// La portada de un bloque se pulsa como lo primero que tiene al lado: su primera fila, o él mismo.
    fn portada_de(&self, b: Option<&Bloque>, clase: Clase, de: &str, lado: [f32; 2]) -> El {
        let portada = self.portada(clase, de, lado);
        let Some(b) = b else { return portada };
        let suya = match &b.cuerpo {
            Cuerpo::Filas(filas) => filas
                .iter()
                .find(|f| self.obra.mejor_de(f, &self.vista).is_some())
                .map(|f| format!("{}/{}", b.clave(), f.clave)),
            _ => Some(b.clave()),
        };
        let Some(clave) = suya else { return portada };
        let id = self.obra.busqueda;
        // Quien va de oído o con el teclado ya tiene la fila, que hace lo mismo.
        portada
            .on_press(move |s: &mut State| entera::alternar(s, id, &clave))
            .role("presentation")
            .a11y_hidden()
            .focusable(false)
    }

    /// De qué va la serie, en un sitio que se abre y se cierra sin saltos.
    fn argumento(&self) -> Option<El> {
        let abierto = self.obra.argumento.abierto()?;
        // El aire de arriba va dentro: cerrado no queda ni eso.
        let dentro = col().w_full().pt(ENTRE_RENGLONES).child(self.de_que_va());
        Some(
            col()
                .key("sitio-del-argumento")
                .w_full()
                .mt(-ENTRE_RENGLONES)
                .animated_height_auto(abierto, SITIO)
                .child(dentro),
        )
    }

    /// El argumento, traducido si estaba en inglés y se ha pedido.
    fn argumento_a_la_vista(&self, c: &Contado) -> String {
        if c.en_ingles
            && let Some(t) = escrito::de_la_ficha(self.s, &c.clave())
            && let (true, Va::Hecha(textos)) = (t.puesta, &t.va)
            && let Some(suyo) = textos.get(DE_QUE_VA)
        {
            return suyo.renglones().collect::<Vec<_>>().join(" ");
        }
        c.texto.clone()
    }

    /// Lo que cuenta. Su sitio está desde que se pide, y se ve que viene: al llegar no baja nada. Si no cabe, «Más» lo abre
    /// ahí mismo.
    fn de_que_va(&self) -> El {
        /// Con qué clave se apunta que está abierto.
        const ENTERO: &str = "argumento";
        let l = self.l;
        // Unas ciento diez letras por renglón: con más cuesta volver al siguiente.
        let tope = l.k.text_size(704.0);
        let contado = match &self.obra.argumento {
            Argumento::Dicho(c) => Some(formato::juntas(&self.argumento_a_la_vista(c))),
            _ => None,
        };
        let lineas = 3;
        let letra = l.k.ty.ui;
        let (lado, _) = medidas_de_cabecera(self.ancho);
        let entre = if self.holgado() { 20.0 } else { 14.0 };
        let ancho = (self.ancho - lado - entre).min(tope);
        let hueco = letra.line_height * lineas as f32;
        let cabe =
            |texto: &str| rune::text::measure(texto, &[], letra, Some(ancho)).1 <= hueco + 0.5;
        let abierto = self.vista.abiertos.contains(ENTERO);
        let caja = col().w_full().max_w(tope);
        let Some(texto) = contado else {
            // Mientras se cierra siguen ahí, quietos: ya no viene nada, y cerrados no tienen que pedir fotogramas.
            let viene = self.obra.argumento != Argumento::Vacio;
            let caja = if viene { caja.key("argumento") } else { caja };
            let renglones = (1..=lineas).map(|n| {
                let largo = if n == lineas { 0.6 } else { 1.0 };
                row().h(letra.line_height).items_center().child(if viene {
                    self::hueco(l, ancho * largo, 10.0)
                } else {
                    el().w(ancho * largo)
                        .h(10.0)
                        .radius(l.tk.r_chip)
                        .fill(l.tk.fill[1])
                })
            });
            return caja.h(hueco).a11y_hidden().children(renglones);
        };
        let caja = caja.key("argumento");
        let parrafo = |texto: String| {
            text(texto)
                .font(letra)
                .color(l.tk.tinta[1])
                .selectable(true)
                .w_full()
                .wrap()
        };
        if cabe(&texto) {
            return caja.h(hueco).child(parrafo(texto));
        }
        let id = self.obra.busqueda;
        let boton = |dicho: &'static str, entero: &'static str| {
            el().key("argumento-entero")
                .role("button")
                .label(crate::idioma::dicho(entero))
                .expanded(abierto)
                .focusable(true)
                .focus_ring(2.0, 0.0, l.tk.accent)
                .radius(l.tk.r_chip)
                .on_press(move |s: &mut State| entera::alternar(s, id, ENTERO))
                .child(
                    text(dicho)
                        .font(l.k.ty.ui_medium)
                        .color(l.tk.tinta[0])
                        .a11y_hidden(),
                )
        };
        if abierto {
            return caja
                .items_start()
                .gap(4.0)
                .child(parrafo(texto))
                .child(boton(t!("Menos"), t!("Leer menos")));
        }
        // Se corta donde aún cabe «Más» en el último renglón: abrirlo es lo único que mueve algo.
        let mas = t!("Más");
        let suyo = rune::text::measure(mas, &[], l.k.ty.ui_medium, None).0;
        caja.h(hueco)
            .child(parrafo(hasta_donde_cabe(&texto, |t| {
                cabe(&format!("{t}…  {mas}  "))
            })))
            .child(
                boton(mas, t!("Leer más"))
                    .absolute(ancho - suyo, hueco - letra.line_height)
                    .h(letra.line_height),
            )
    }

    /// Qué es, con qué nombres se la conoce, lo que se ha hecho para encontrarla y qué se puede hacer.
    fn cabecera(&self, donde: Donde) -> El {
        let (l, o) = (self.l, &self.obra.orden);
        let (lado, cuerpo) = medidas_de_cabecera(self.ancho);
        let principal_ = o.bloques.first().map_or(Clase::Otros, |b| b.clase);
        let mut que_es = if o.que_es.is_empty() {
            self.lo_encontrado()
        } else {
            o.que_es.clone()
        };
        // Como en la Biblioteca.
        let dura = o.minutos.map(|m| formato::duracion(u64::from(m) * 60));
        let nota = o.nota.map(|n| formato::sobre_diez(f32::from(n) / 10.0));
        for dato in [dura, nota].into_iter().flatten() {
            que_es = format!("{que_es} · {dato}");
        }
        if !o.generos.is_empty() {
            let generos: Vec<_> = o
                .generos
                .iter()
                .take(4)
                .map(|g| undaload_idioma::rotulo(g))
                .collect();
            que_es = format!("{que_es} · {}", generos.join(", "));
        }
        let secundario = |t: String| {
            text(formato::juntas(&t))
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .wrap()
        };
        let menor = |t: String| {
            text(formato::juntas(&t))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[2])
                .wrap()
        };
        let textos = col()
            .min_w(0.0)
            .grow(1.0)
            .gap(ENTRE_RENGLONES)
            .child(titular(
                l,
                self.mio.nombre.as_deref().unwrap_or(&o.titulo),
                cuerpo,
            ))
            .children((!que_es.is_empty()).then(|| secundario(que_es)))
            .children(
                (!o.nombres.is_empty())
                    .then(|| menor(tf!("También «{}»", o.nombres.join(t!("», «"))))),
            )
            .children(
                (!o.otras.is_empty())
                    .then(|| menor(tf!("Con el mismo nombre hay {}", o.otras.join("; ")))),
            )
            .children(self.argumento());
        let hecho = (!self.obra.hecho.is_empty()).then(|| {
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .live_region(rune::LiveRegion::Polite)
                .children(self.obra.sigue.then(|| olita(l)))
                .child(menor(self.obra.hecho.clone()).shrink().min_w(0.0))
        });
        let acciones = self.acciones(donde);
        let datos = self
            .sola()
            .map(|(bloque, f, mejor)| self.datos_de_la_sola(&bloque, f, mejor));
        if self.holgado() {
            row()
                .w_full()
                .gap(20.0)
                .items_start()
                .child(self.portada_de(o.bloques.first(), principal_, &o.titulo, [lado, lado]))
                .child(
                    textos.child(
                        col()
                            // Lo de encima puede irse, y siguen siendo los mismos.
                            .key("acciones-de-la-obra")
                            .w_full()
                            .pt(8.0)
                            .gap(12.0)
                            .child(acciones)
                            .children(datos)
                            .children(hecho),
                    ),
                )
        } else {
            col()
                .w_full()
                .gap(14.0)
                .child(
                    row()
                        .w_full()
                        .gap(14.0)
                        .items_start()
                        .child(self.portada_de(
                            o.bloques.first(),
                            principal_,
                            &o.titulo,
                            [lado, lado],
                        ))
                        .child(textos),
                )
                .child(acciones)
                .children(datos)
                .children(hecho)
        }
    }

    /// Lo único que hay, cuando ya no puede llegar nada más: con su bloque y la copia que se baja. En una lista de una
    /// sola fila se leería dos veces lo mismo.
    fn sola(&self) -> Option<(String, &Fila, &Resultado)> {
        let faltan = |b: &Busqueda| b.id == self.obra.busqueda && b.pendientes() > 0;
        if self.obra.sigue || self.s.busqueda.as_ref().is_some_and(faltan) {
            return None;
        }
        let mut unica = None;
        for b in &self.obra.orden.bloques {
            let Cuerpo::Filas(filas) = &b.cuerpo else {
                return None;
            };
            for f in filas {
                let Some(mejor) = self.obra.mejor_de(f, &self.vista) else {
                    continue;
                };
                // De otra serie no se baja una copia: su fila lleva a mirarla entera.
                if unica.is_some() || b.clase == Clase::Derivadas {
                    return None;
                }
                unica = Some((b.clave(), f, mejor));
            }
        }
        unica
    }

    /// Sus datos, debajo del botón que la baja. Al pulsarlos se ven sus copias, como en una fila.
    fn datos_de_la_sola(&self, bloque: &str, f: &Fila, mejor: &Resultado) -> El {
        let l = self.l;
        let nombre = con_su_año(f);
        let datos = self.datos_de(f, mejor, &nombre, false);
        let punta = if self.fila_abierta(bloque, f) {
            &icons::PUNTA_ARRIBA
        } else {
            &icons::PUNTA_ABAJO
        };
        let abrir = row()
            .min_h(l.k.text_size(28.0))
            .gap(6.0)
            .items_center()
            // Su letra empieza donde la del botón de arriba; el fondo al señalarla, un poco antes.
            .px(8.0)
            .mx(-8.0)
            .child(dato(l, datos.clone()).max_lines(0).shrink().min_w(0.0))
            .child(rune::icon(punta, 14.0).color(l.tk.tinta[2]));
        row().w_full().child(self.abre_la_fila(
            abrir,
            bloque,
            f,
            mejor,
            &format!("{nombre}: {datos}"),
        ))
    }

    /// Sin datos con los que contar cuántas hay, se dice lo que se ha encontrado y nada más.
    fn lo_encontrado(&self) -> String {
        let suyas: Vec<u32> = self
            .obra
            .orden
            .bloques
            .iter()
            .filter_map(|b| match b.clase {
                Clase::Temporada(n) if n > 0 && b.copias() > 0 => Some(n),
                _ => None,
            })
            .collect();
        match suyas.as_slice() {
            [] => String::new(),
            [una] if self.obra.sin_ficha => {
                tf!("Encontrada la temporada {una}. No consta cuántas hay")
            }
            [una] => tf!("Encontrada la temporada {una}"),
            varias => {
                let cuales = tramos(varias.iter().copied());
                if self.obra.sin_ficha {
                    tf!(
                        "Encontradas las temporadas {}. No consta cuántas hay",
                        cuales
                    )
                } else {
                    tf!("Encontradas las temporadas {}", cuales)
                }
            }
        }
    }

    /// Un botón principal y como mucho dos más; el resto, en «Más».
    fn acciones(&self, donde: Donde) -> El {
        let mut pasos = entera::pasos(self.s, self.obra);
        let resto = pasos.split_off(pasos.len().min(BOTONES));
        row()
            .w_full()
            .gap(8.0)
            .flex_wrap()
            .children(
                pasos
                    .into_iter()
                    .enumerate()
                    .map(|(i, paso)| self.accion(paso, i == 0 && donde != Donde::Atras)),
            )
            .children((!resto.is_empty()).then(|| self.mas_acciones(resto)))
    }

    fn mas_acciones(&self, resto: Vec<Paso>) -> El {
        let l = self.l;
        let clave = format!("mas-pasos-{}", self.obra.busqueda);
        let ancla = clave.clone();
        let obra = self.obra.clone();
        let lineas: Vec<Linea> = resto
            .iter()
            .enumerate()
            .map(|(i, p)| self.linea_de(i, p))
            .collect();
        IconButton::new(&icons::MAS_OPCIONES)
            .dice(t!("Más opciones"))
            .side(l.k.text_size(29.0))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                let hoja = tabla::repartir(&s.preferencias, Ambito::Otro, lineas.clone());
                let (obra, resto) = (obra.clone(), resto.clone());
                menus::abrir_hoja(s, hoja, &ancla, tx, move |s: &mut State, elegido, tx| {
                    let cual = elegido.split_once(':').and_then(|(_, i)| i.parse().ok());
                    if let Some(paso) = cual.and_then(|i: usize| resto.get(i)) {
                        entera::hacer(s, &obra, paso, tx);
                    }
                });
            })
            .build(&l.k)
            .key(clave)
    }

    fn linea_de(&self, i: usize, paso: &Paso) -> Linea {
        let id = match paso {
            Paso::BajarTemporada(_) | Paso::BajarFila(..) => "bajar",
            Paso::Seguir(_) => "seguir-obra",
            Paso::Solo(_) | Paso::Todos => "filtrar",
            Paso::BuscarLoQueFalta => "buscar",
            Paso::Abrir(Tenida::DeCamino(_) | Tenida::Parada, _) => "ir",
            Paso::Abrir(..) => "ver",
        };
        let (nombre, icono) = self.rotulos().nombre_de(paso);
        let linea = Linea::nueva(format!("{id}:{i}"), nombre);
        match (paso, icono) {
            // Según lo que sea se ve, se escucha o se lee.
            (Paso::Abrir(..), Some(suyo)) => linea.icono(suyo),
            _ => linea,
        }
    }

    fn accion(&self, paso: Paso, delante: bool) -> El {
        let (l, obra) = (self.l, self.obra.clone());
        let baja = matches!(
            paso,
            Paso::BajarTemporada(_)
                | Paso::BajarFila(..)
                | Paso::Abrir(Tenida::Entera(_) | Tenida::EnCasa(_), _)
        );
        let (nombre, icono) = self.rotulos().nombre_de(&paso);
        let clave = match &paso {
            Paso::BajarTemporada(_) | Paso::BajarFila(..) | Paso::Abrir(..) => "bajar",
            Paso::Seguir(_) => "seguir",
            Paso::Solo(_) | Paso::Todos => "idioma",
            Paso::BuscarLoQueFalta => "lo-que-falta",
        };
        let mut boton = Button::new(crate::idioma::dicho(nombre));
        if let Some(icono) = icono {
            boton = boton.icon(icono);
        }
        // Con una ficha al lado, el lleno es el de ella.
        if baja && delante && self.s.ficha().is_none() {
            boton = boton.skin(principal(&l.k, &l.tk));
        }
        boton
            .on_press(move |s: &mut State, tx: &mut Tx| entera::hacer(s, &obra, &paso, tx))
            .build(&l.k)
            .key(format!("paso-{}-{clave}", self.obra.busqueda))
    }

    fn titulo_de_todas(&self) -> &'static str {
        if self.rotulos().corrida() {
            t!("Serie")
        } else {
            t!("Temporadas")
        }
    }

    fn en_renglones(&self, todas: &[(&Bloque, &Temporada)]) -> El {
        // Los puntos de todas empiezan en la misma línea: los huecos se comparan de un vistazo.
        let columna = todas
            .iter()
            .map(|(_, t)| self.episodios(t).len() as f32 * CELDA)
            .fold(0.0, f32::max)
            .min((self.ancho * PARA_LOS_PUNTOS / CELDA).floor() * CELDA);
        let filas = todas.iter().map(|(b, t)| self.renglon(b, t, columna));
        col()
            .w_full()
            .gap(8.0)
            .child(bloques::bloque(self.l, self.titulo_de_todas(), filas).key("temporadas"))
            .children(
                self.con_puntos()
                    .then(|| {
                        let sitio = if self.holgado() {
                            columna
                        } else {
                            self.sitio_en_estrecho()
                        };
                        self.leyenda(todas, sitio)
                    })
                    .flatten(),
            )
    }

    /// En Buscar los episodios de la que se mira están escritos debajo.
    fn con_puntos(&self) -> bool {
        !self.en_buscar
    }

    /// Lo que queda para los puntos cuando van debajo del renglón y no a su lado.
    fn sitio_en_estrecho(&self) -> f32 {
        self.ancho - 2.0 * bloques::DENTRO - self.l.k.text_size(36.0) - 14.0
    }

    /// Una temporada en su renglón: su número, cómo está, sus episodios en puntos y su botón. Al pulsarla se abre.
    fn renglon(&self, b: &Bloque, t: &Temporada, columna: f32) -> El {
        let l = self.l;
        let lengua = self.obra.lengua_de(t, &self.vista);
        let plan = self.obra.plan(t, &self.vista, &self.mio);
        let bruto = self.dicho_de(t, lengua, plan.as_ref(), false);
        let dicho = bruto.junto();
        // A la vista, lo justo: la fila no crece por decirlo más largo. Entero se oye siempre.
        let visible = self.dicho_de(t, lengua, plan.as_ref(), true);
        // En estrecho van en dos renglones, como siempre.
        let renglones = if self.holgado() {
            [visible.junto(), String::new()]
        } else {
            [visible.estado, visible.datos]
        };
        let dato = |t: String| {
            text(t)
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                // Los renglones que haga falta: lo último es cuándo sale el siguiente.
                .wrap()
        };
        let numero = text(if self.rotulos().corrida() {
            t.emitidos.as_ref().map_or(0, Vec::len).to_string()
        } else if t.numero == 0 {
            "E".to_owned()
        } else {
            t.numero.to_string()
        })
        .font(TextStyle::new(l.k.text_size(30.0), 350.0))
        .font_features([(*b"tnum", 1)])
        .color(l.tk.tinta[0])
        // El nombre ya lo dice: al oído, el número suelto sobra.
        .a11y_hidden()
        .align(Align::Center)
        .min_w(l.k.text_size(36.0));
        let textos = col()
            .min_w(0.0)
            .grow(1.0)
            .gap(3.0)
            .child(
                text(self.titulo_de(b))
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[0])
                    .truncate(),
            )
            .child(
                col().min_w(0.0).children(
                    renglones
                        .iter()
                        .filter(|r| !r.is_empty())
                        .map(|r| dato(con_el_ultimo_entero(&formato::juntas(r)))),
                ),
            )
            .children(
                self.por_donde_va(t, lengua)
                    .filter(|_| self.en_buscar)
                    .map(|cuentas| dato(formato::juntas(&cuentas))),
            );
        let abrir = self
            .que_abre(row(), b, &dicho, false)
            .grow(1.0)
            .min_h(l.k.text_size(RENGLON))
            .py(8.0)
            .gap(14.0)
            .items_center()
            .child(numero)
            .child(textos);
        let boton = self.boton_de_temporada(t, plan.as_ref());
        let fila = row().w_full().gap(10.0).items_center().child(abrir);
        let cuerpo = if self.holgado() {
            col().w_full().child(
                // Acaba en el último punto, y no en su hueco: ese sitio es para los datos.
                fila.children(self.con_puntos().then(|| {
                    el().w(columna)
                        .mr(if caben_grandes(self.episodios(t).len(), columna) {
                            LADO - CELDA
                        } else {
                            0.0
                        })
                        .child(self.puntos(t, lengua, columna))
                }))
                // Aunque no haya botón se guarda su sitio, para que los puntos sigan en columna.
                .child(row().min_w(l.k.text_size(64.0)).justify_end().child(boton)),
            )
        } else {
            let sangria = l.k.text_size(36.0) + 14.0;
            let sitio = self.sitio_en_estrecho();
            col()
                .w_full()
                .child(fila.child(boton))
                .children(self.con_puntos().then(|| {
                    el().pl(sangria)
                        .pb(10.0)
                        .child(self.puntos(t, lengua, sitio))
                }))
        };
        let abierta = self.abierta(b);
        cuerpo
            .key(format!("temporada-{}-{}", self.obra.busqueda, b.clave()))
            .role("group")
            .label(crate::idioma::dicho(self.titulo_de(b)))
            .children(abierta.then(|| {
                let sangria = if self.holgado() {
                    l.k.text_size(36.0) + 14.0
                } else {
                    0.0
                };
                self.por_dentro(t, plan.as_ref(), sangria)
            }))
    }

    fn abierta(&self, b: &Bloque) -> bool {
        self.vista.abiertos.contains(&b.clave())
    }

    /// Lo que abre y cierra una temporada, con su nombre para quien no la ve. Con `elige` se ve en el sitio de la que hubiera, y
    /// pulsar la que ya se ve no la quita.
    fn que_abre(&self, caja: El, b: &Bloque, dicho: &str, elige: bool) -> El {
        let l = self.l;
        let (id, clave) = (self.obra.busqueda, b.clave());
        let hasta = self.hasta_donde_bajar(b);
        let en_buscar = self.en_buscar;
        let temporada = match &b.cuerpo {
            Cuerpo::Temporada(t) => Some((t.numero, self.primero_que_falta(t))),
            Cuerpo::Filas(_) => None,
        };
        let caja = if elige {
            caja.checked(self.abierta(b))
        } else {
            caja.expanded(self.abierta(b))
        };
        caja.key(format!("abrir-{id}-{clave}"))
            .role("button")
            .label(crate::idioma::dicho(format!(
                "{}: {dicho}",
                self.titulo_de(b)
            )))
            .focusable(true)
            .focus_ring(2.0, 0.0, l.tk.accent)
            .min_w(0.0)
            .radius(l.tk.r_ctl)
            .hover_fill(l.tk.fill[0])
            .on_press(move |s: &mut State, tx: &mut Tx| {
                match temporada {
                    Some(cual) if elige => entera::elegir_temporada(s, id, &clave, cual),
                    Some(cual) => entera::alternar_temporada(s, id, &clave, cual, en_buscar),
                    None => entera::alternar(s, id, &clave),
                }
                // Se abre debajo, casi siempre fuera de la vista: se lleva a ella el principio de sus episodios. Traer la
                // temporada entera, que no cabe, la dejaba por el final.
                if s.enteras.de(id).abiertos.contains(&clave)
                    && let Some(episodio) = &hasta
                {
                    tx.scroll_center_unless_visible_in(
                        super::resultados::POR_OBRA,
                        episodio.clone(),
                    );
                }
            })
    }

    /// El episodio que, puesto en medio, deja a la vista el nombre de su temporada y los primeros.
    fn hasta_donde_bajar(&self, b: &Bloque) -> Option<String> {
        /// Hasta que se mide: de arriba de la ventana al panel, y de él a su borde de abajo.
        const FUERA: f32 = 66.0;
        let Cuerpo::Temporada(t) = &b.cuerpo else {
            return None;
        };
        let l = self.l;
        // Su nombre y lo que se dice de ella; en estrecho, en más renglones.
        let encima = if self.holgado() {
            RENGLON + 26.0
        } else {
            2.0 * RENGLON + 4.0
        };
        let alto = l.sitio_por_obra.unwrap_or(l.alto - FUERA);
        let sitio = alto / 2.0 - l.cristal - l.k.text_size(encima);
        // De los que salen de entrada, aunque la ventana sea muy alta.
        let caben = (sitio / l.k.text_size(DE_UN_EPISODIO)).clamp(0.0, 20.0) as usize;
        let episodios = self.episodios(t);
        let desde = self
            .primero_que_falta(t)
            .and_then(|n| episodios.iter().position(|e| *e == n))
            .unwrap_or(0);
        // Con otros plegados arriba, su botón ocupa el sitio de uno.
        let puesto = desde + caben.saturating_sub(usize::from(desde > 0));
        let n = episodios.get(puesto).or(episodios.last())?;
        Some(format!("capitulo-{}-{}-{n}", self.obra.busqueda, t.numero))
    }

    /// Las temporadas, para elegir una, y debajo la elegida. `dichas`, si en cada una cabe lo que hay de ella.
    fn con_selector(&self, todas: &[(&Bloque, &Temporada)], dichas: bool) -> El {
        // Si llega una más de las que se esperaban, pasa a la fila de abajo.
        let ancho = dichas.then(|| ancho_de_pestana(self.ancho, todas.len().clamp(2, 4)));
        let selector = row()
            .key("temporadas")
            .role("group")
            .label(t!("Temporadas"))
            .w_full()
            .gap(ENTRE_PESTANAS)
            .flex_wrap()
            .items_stretch()
            .children(todas.iter().map(|(b, t)| self.pestana(b, t, ancho)));
        let elegida = todas.iter().find(|(b, _)| self.abierta(b));
        col()
            .w_full()
            .gap(10.0)
            .child(titulado(self.l, self.titulo_de_todas(), selector))
            .children(elegida.map(|(b, t)| self.elegida(b, t, !dichas)))
    }

    /// Una temporada de las que se eligen: con sitio, cómo se llama y qué hay; si no, su número.
    fn pestana(&self, b: &Bloque, t: &Temporada, ancho: Option<f32>) -> El {
        let l = self.l;
        let lengua = self.obra.lengua_de(t, &self.vista);
        let plan = self.obra.plan(t, &self.vista, &self.mio);
        let entero = self.dicho_de(t, lengua, plan.as_ref(), false).junto();
        let puesta = self.abierta(b);
        // De la que no hay nada también se dice, pero no llama.
        let algo = plan.is_some() || self.rotulos().tiene_algo(t.numero);
        let nombre = if ancho.is_some() || t.numero == 0 {
            self.titulo_de(b)
        } else {
            t.numero.to_string()
        };
        let caja = col()
            .px(12.0)
            .py(8.0)
            .gap(2.0)
            .justify_center()
            .child(
                text(nombre)
                    .font(l.k.ty.ui_medium)
                    .font_features([(*b"tnum", 1)])
                    .color(l.tk.tinta[if algo { 0 } else { 2 }]),
            )
            .children(ancho.map(|_| {
                let estado = self.dicho_de(t, lengua, plan.as_ref(), true).estado;
                text(formato::juntas(&estado))
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .wrap()
            }));
        let caja = self
            .que_abre(caja, b, &entero, true)
            .fill(l.tk.fill[usize::from(puesta)])
            .border(1.0, if puesta { l.tk.accent } else { l.tk.line[0] })
            .hover_fill(l.tk.fill[1]);
        match ancho {
            Some(ancho) => caja.w(ancho).min_h(l.k.text_size(ALTO_DE_PESTANA)),
            None => caja
                .items_center()
                .min_w(l.k.text_size(40.0))
                .min_h(l.k.text_size(36.0)),
        }
    }

    /// La que se ha elegido: su dibujo, cómo llega, su botón y sus episodios. `con_estado`, si arriba no se ha dicho qué hay.
    fn elegida(&self, b: &Bloque, t: &Temporada, con_estado: bool) -> El {
        let l = self.l;
        let lengua = self.obra.lengua_de(t, &self.vista);
        let plan = self.obra.plan(t, &self.vista, &self.mio);
        let dicho = self.dicho_de(t, lengua, plan.as_ref(), true);
        let renglon = |t: String| {
            text(con_el_ultimo_entero(&formato::juntas(&t)))
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .wrap()
        };
        let de = format!("{} {}", self.obra.orden.titulo, t.numero);
        let dibujo = portadas::portada(
            self.s,
            l,
            portadas::Tema::de(
                // La misma escena que la obra, a otra hora.
                Obra {
                    variacion: t.numero as u16,
                    ..crate::estampas::obra(b.clase.categoria(), &self.obra.orden.titulo)
                },
                &de,
            ),
            SU_DIBUJO[usize::from(!self.holgado())],
            l.tk.r_ctl,
        );
        let dichos: Vec<El> = [
            con_estado.then(|| renglon(dicho.estado)),
            (!dicho.datos.is_empty()).then(|| renglon(dicho.datos)),
            self.por_donde_va(t, lengua).map(renglon),
        ]
        .into_iter()
        .flatten()
        .collect();
        // En estrecho, al lado del dibujo y del botón se partiría cada renglón.
        let (al_lado, debajo) = if self.holgado() {
            (dichos, Vec::new())
        } else {
            (Vec::new(), dichos)
        };
        let nombre = text(self.titulo_de(b))
            .font(l.k.ty.ui_medium)
            .color(l.tk.tinta[0])
            .truncate();
        let arriba = row()
            .w_full()
            .gap(14.0)
            .items_center()
            // El nombre está al lado: al oído, el dibujo sobra.
            .child(
                el().key("dibujo-de-la-temporada")
                    .shrink_by(0.0)
                    .a11y_hidden()
                    .child(dibujo),
            )
            .child(
                col()
                    .min_w(0.0)
                    .grow(1.0)
                    .gap(3.0)
                    .child(nombre)
                    .children(al_lado),
            )
            .child(self.boton_de_temporada(t, plan.as_ref()));
        let cabeza = col()
            .w_full()
            .py(12.0)
            .gap(8.0)
            .child(arriba)
            .children((!debajo.is_empty()).then(|| col().w_full().gap(3.0).children(debajo)));
        superficie(l)
            .key(abierta_de(self.obra.busqueda, &b.clave()))
            .role("group")
            .label(crate::idioma::dicho(self.titulo_de(b)))
            .child(cabeza)
            .child(self.por_dentro(t, plan.as_ref(), 0.0))
    }

    /// Las que se cuentan de corrido no tienen temporadas.
    fn titulo_de(&self, b: &Bloque) -> String {
        match b.clase {
            Clase::Temporada(1) if self.rotulos().corrida() => t!("Todos los episodios").to_owned(),
            _ => b.titulo(),
        }
    }

    /// Cómo está una temporada y, aparte, cuánto ocupa, si llega bien y cuándo sale lo siguiente.
    /// `corto`, donde la frase entera ocuparía otro renglón.
    fn dicho_de(
        &self,
        t: &Temporada,
        lengua: Option<Lengua>,
        plan: Option<&Plan>,
        corto: bool,
    ) -> Dicho {
        let hay = lengua.and_then(|l| t.hay(l));
        let emitidos = self.episodios(t).len();
        // Con un episodio por salir no está completa: está al día.
        let cuanto = |h: Hay| match (h, &t.por_salir) {
            (Hay::Completa, Some(_)) => {
                if corto {
                    t!("Al día").to_owned()
                } else {
                    tf!("Al día: {}", disponibles(h, emitidos))
                }
            }
            (Hay::Completa, None) if corto && emitidos > 0 => entera::dicho(Hay::Sueltos(emitidos)),
            _ if corto => entera::dicho(h),
            _ => disponibles(h, emitidos),
        };
        let como = |h: Hay, l: Lengua| match l {
            Lengua::NoDice => tf!("{} · no dice el idioma", cuanto(h)),
            Lengua::Espanol => tf!("{} en español · no dice cuál", cuanto(h)),
            _ => format!("{} {}", cuanto(h), en_ese(l)),
        };
        let mut estado = Vec::new();
        // Se ha pedido en español y lo que hay no lo está: se dice antes que nada.
        let pedida = &self.obra.pedidas;
        let otra = self.vista.solo.is_none()
            && hay.is_some()
            && lengua.is_some_and(|l| !self.rotulos().es_lo_pedido(l));
        // Si no se sabe, tampoco que no lo esté. Cuántos hay lo cuentan sus puntos.
        let sin_saber = otra && lengua == Some(Lengua::NoDice);
        if otra && !sin_saber {
            let los_dos = pedida.contains(&Lengua::Castellano) && pedida.contains(&Lengua::Latino);
            let en_que = if los_dos {
                t!("en español").to_owned()
            } else {
                pedida
                    .get(1)
                    .or(pedida.first())
                    .map(|l| en_ese(*l))
                    .unwrap_or_default()
            };
            estado.push(tf!("Nada {en_que}"));
        }
        estado.push(match (lengua, hay) {
            _ if sin_saber => t!("No dice en qué idioma está").to_owned(),
            (Some(l), Some(h)) => como(h, l),
            (Some(l), None) if self.vista.solo.is_some() => tf!("Nada {}", en_ese(l)),
            _ if self.obra.sigue => t!("Buscándola").to_owned(),
            _ => t!("No la he encontrado").to_owned(),
        });
        let mut datos = Vec::new();
        if let Some(p) = plan {
            datos.extend(p.bytes.map(formato::tamano));
            datos.extend(if corto {
                gente_en_corto(p.quienes)
            } else {
                gente(p.quienes)
            });
        }
        if let Some(e) = &t.por_salir
            && !e.fecha.is_empty()
        {
            datos.push(tf!("el episodio {} sale el {}", e.numero, cuando(&e.fecha)));
        }
        Dicho {
            estado: estado.join(". "),
            datos: datos.join(" · "),
        }
    }

    /// Los episodios que se cuentan de una temporada: los emitidos o, si no consta, hasta el último que aparece.
    fn episodios(&self, t: &Temporada) -> Vec<u32> {
        entera::episodios_de(t, &self.mio)
    }

    /// Qué quiere decir cada punto de los que hay a la vista. Quien no ve la pantalla lo oye en cada uno.
    /// `sitio` es el ancho que tienen los puntos de cada temporada.
    fn leyenda(&self, todas: &[(&Bloque, &Temporada)], sitio: f32) -> Option<El> {
        let l = self.l;
        let hay: Vec<Punto> = todas
            .iter()
            .flat_map(|(_, t)| self.estados(t, self.obra.lengua_de(t, &self.vista)))
            .map(|(_, p)| p)
            .collect();
        let cuales = [
            (Punto::Tengo, t!("Lo tienes")),
            (Punto::DeCamino, t!("Descargando")),
            (Punto::Suelto(0), t!("Se puede descargar")),
            (Punto::SinIdioma(0, true), t!("No dice el idioma")),
            (Punto::Falta, t!("No se ha encontrado")),
        ]
        .into_iter()
        .filter(|(p, _)| hay.iter().any(|h| h.igual(*p)))
        .map(|(p, que)| {
            row()
                .gap(6.0)
                .items_center()
                .child(pintado(l, p, el().w(LADO).h(LADO).radius(LADO / 2.0)))
                .child(dato(l, que))
        });
        // Los menudos no se pulsan: no se promete en ninguna si en alguna no se puede.
        let se_pulsan = todas
            .iter()
            .all(|(_, t)| caben_grandes(self.episodios(t).len(), sitio))
            && hay
                .iter()
                .any(|p| matches!(p, Punto::Suelto(_) | Punto::SinIdioma(_, true)))
            // Del paquete que no deja elegir se baja la temporada entera.
            && hay.iter().all(|p| match p {
                Punto::EnPaquete(copia) | Punto::SinIdioma(copia, false) => {
                    self.se_puede_elegir(*copia)
                }
                _ => true,
            });
        let como = se_pulsan.then(|| dato(l, t!("Pulsa un punto y se descarga solo ese episodio")));
        (!hay.is_empty()).then(|| {
            row()
                .key("leyenda-episodios")
                .w_full()
                .px(4.0)
                .gap(14.0)
                .flex_wrap()
                .children(cuales)
                .children(como)
                .a11y_hidden()
        })
    }

    /// Cómo está cada episodio de una temporada.
    fn estados(&self, t: &Temporada, lengua: Option<Lengua>) -> Vec<(u32, Punto)> {
        let nada = BTreeSet::new();
        let tengo = self.mio.tengo.get(&t.numero).unwrap_or(&nada);
        let de_camino = self.mio.de_camino.get(&t.numero).unwrap_or(&nada);
        let hay = lengua.map(|l| t.por_episodio(l)).unwrap_or_default();
        self.episodios(t)
            .into_iter()
            .map(|n| {
                let punto = if tengo.contains(&n) {
                    Punto::Tengo
                } else if de_camino.contains(&n) {
                    Punto::DeCamino
                } else {
                    match hay.get(&n) {
                        // Con «Solo en…» puesto, lo que no dice el idioma no cuenta como lo pedido.
                        Some((copia, suelto))
                            if self.vista.solo.is_some() && lengua == Some(Lengua::NoDice) =>
                        {
                            Punto::SinIdioma(*copia, *suelto)
                        }
                        Some((copia, true)) => Punto::Suelto(*copia),
                        Some((copia, false)) => Punto::EnPaquete(*copia),
                        None => Punto::Falta,
                    }
                };
                (n, punto)
            })
            .collect()
    }

    /// De la que ya se tiene algo, cuántos hay de cada manera: «Tienes 150 · 1 descargando · 149 disponibles».
    fn por_donde_va(&self, t: &Temporada, lengua: Option<Lengua>) -> Option<String> {
        let estados = self.estados(t, lengua);
        let mio = |(_, p): &(u32, Punto)| matches!(p, Punto::Tengo | Punto::DeCamino);
        (estados.iter().any(mio) && !estados.iter().all(|(_, p)| *p == Punto::Tengo))
            .then(|| cuantos_de_cada(&estados).join(" · "))
    }

    /// Los episodios de una temporada, en puntos que se pueden pulsar. Con muchos, más menudos.
    fn puntos(&self, t: &Temporada, lengua: Option<Lengua>, sitio: f32) -> El {
        let estados = self.estados(t, lengua);
        if !caben_grandes(estados.len(), sitio) {
            return self.menudos(t, &estados, sitio);
        }
        row()
            .key(format!("episodios-{}-{}", self.obra.busqueda, t.numero))
            .role("group")
            .label(crate::idioma::dicho(dicho_de_los_puntos(&estados)))
            .focus_group()
            .w(sitio)
            .flex_wrap()
            // El primer punto, y no su hueco, va alineado con el texto.
            .ml((LADO - CELDA) / 2.0)
            .children(
                estados
                    .into_iter()
                    .map(|(n, p)| self.punto(t, n, p, lengua)),
            )
    }

    /// Qué hay de un episodio, y qué pasa al pulsarlo.
    fn se_puede_elegir(&self, copia: usize) -> bool {
        let r = self.obra.copias.get(copia);
        r.is_some_and(|r| crate::capitulo::se_puede_elegir(self.s, r))
    }

    fn dicho_del_episodio(&self, n: u32, p: Punto, lengua: Option<Lengua>) -> String {
        let peso = |copia: usize| {
            let bytes = self.obra.copias.get(copia).and_then(|r| r.hit.size);
            bytes.map(|b| format!(" · {}", formato::tamano(b)))
        };
        match p.sin_mirar_el_idioma() {
            Punto::Tengo => tf!("Episodio {n} · lo tienes"),
            Punto::DeCamino => tf!("Episodio {n} · descargando"),
            Punto::Suelto(copia) => tf!(
                "Descargar el episodio {n}{}{}",
                lengua
                    .map(|l| self.rotulos().para_bajar(l))
                    .unwrap_or_default(),
                peso(copia).unwrap_or_default()
            ),
            Punto::EnPaquete(copia) | Punto::SinIdioma(copia, _) => {
                if self.se_puede_elegir(copia) {
                    tf!("Descargar solo el episodio {n}, de un paquete")
                } else {
                    let pesa = peso(copia).unwrap_or_default();
                    tf!("El episodio {n} viene con toda la temporada{pesa}")
                }
            }
            Punto::Falta if lengua.is_some_and(|l| l != Lengua::NoDice) => tf!(
                "Episodio {n} · no lo hay {}",
                lengua.map(en_ese).unwrap_or_default()
            ),
            Punto::Falta => tf!("Episodio {n} · no lo he encontrado"),
        }
    }

    /// Lo mismo para quien no ve la pantalla: hay un «Episodio 1» por temporada, y necesita saber de cuál.
    fn al_oido(&self, t: &Temporada, n: u32, dicho: &str) -> String {
        let temporada = t.numero;
        let mut entero = if self.rotulos().corrida() {
            dicho.to_owned()
        } else {
            tf!("Temporada {temporada}. {dicho}")
        };
        if let Some(titulo) = self.titulo_a_la_vista(t, n) {
            entero = format!("{entero} · {titulo}");
        }
        entero
    }

    fn punto(&self, t: &Temporada, n: u32, p: Punto, lengua: Option<Lengua>) -> El {
        let (l, temporada) = (self.l, t.numero);
        let que = p.sin_mirar_el_idioma();
        let dicho = self.dicho_del_episodio(n, p, lengua);
        // Con la lista abierta, lo que se descarga lo dice el botón de su fila: el punto, solo cómo está. Si no, al oído
        // serían dos botones iguales.
        let clave = format!("{:?}", Clase::Temporada(temporada));
        let como_esta = match p {
            Punto::Suelto(_) | Punto::EnPaquete(_) => Some(t!("Se puede descargar")),
            Punto::SinIdioma(..) => Some(t!("No dice el idioma")),
            Punto::Tengo | Punto::DeCamino | Punto::Falta => None,
        };
        let al_oido = match como_esta.filter(|_| self.vista.abiertos.contains(&clave)) {
            Some(como) => {
                let numero = n;
                format!("{} · {como}", tf!("Episodio {numero}"))
            }
            None => dicho.clone(),
        };
        let celda = row()
            .key(format!("episodio-{}-{temporada}-{n}", self.obra.busqueda))
            .label(crate::idioma::dicho(self.al_oido(t, n, &al_oido)))
            // Al pasar por encima, primero cuál es.
            .help(crate::idioma::dicho(match self.titulo_a_la_vista(t, n) {
                Some(titulo) => format!("{n} · {titulo}\n{dicho}"),
                None => dicho,
            }))
            .w(CELDA)
            .h(l.k.text_size(22.0))
            .center()
            .child(pintado(l, p, el().w(LADO).h(LADO).radius(LADO / 2.0)));
        if !matches!(
            que,
            Punto::Suelto(_) | Punto::EnPaquete(_) | Punto::SinIdioma(..)
        ) {
            return celda.role("img");
        }
        let obra = self.obra.clone();
        celda
            .role("button")
            .focusable(true)
            .focus_ring(2.0, 0.0, l.tk.accent)
            .radius(l.tk.r_chip)
            .hover_fill(l.tk.fill[2])
            .press_scale(0.9)
            .on_press(move |s: &mut State| entera::bajar_episodio(s, &obra, temporada, n))
    }

    /// Los mismos, menudos y sin pulsarse. Si ni así caben, cada uno responde por unos cuantos seguidos. A este tamaño
    /// solo los distingue la tinta: si no están todos igual, debajo se lee cuántos hay de cada, y siempre se oye.
    fn menudos(&self, t: &Temporada, estados: &[(u32, Punto)], sitio: f32) -> El {
        const LADO: f32 = 4.0;
        const HUECO: f32 = 3.0;
        let caben = ((sitio + HUECO) / (LADO + HUECO)).floor().max(1.0) as usize * LINEAS;
        let salen = estados.len().min(caben);
        let cuentas = cuantos_de_cada(estados);
        let (temporada, dicho) = (t.numero, dicho_de_los_puntos(estados));
        let al_oido = if self.rotulos().corrida() {
            dicho.clone()
        } else {
            tf!("Temporada {temporada}. {dicho}")
        };
        let puntos = row()
            .gap(HUECO)
            .w(sitio)
            .flex_wrap()
            .a11y_hidden()
            .children((0..salen).map(|i| {
                let (_, p) = estados[i * estados.len() / salen];
                // Hueco no se vería a este tamaño: el que falta va apagado.
                let tinta = tinta_de(self.l, p).unwrap_or(self.l.tk.tinta[2].alpha(0.3));
                el().size(LADO, LADO).radius(LADO / 2.0).fill(tinta)
            }));
        col()
            .key(format!("episodios-{}-{temporada}", self.obra.busqueda))
            .role("img")
            .label(crate::idioma::dicho(al_oido))
            .help(crate::idioma::dicho(dicho.clone()))
            .w(sitio)
            .gap(5.0)
            .child(puntos)
            .children((cuentas.len() > 1).then(|| {
                text(formato::juntas(&dicho))
                    .font(self.l.k.ty.text_small)
                    .color(self.l.tk.tinta[1])
                    .wrap()
                    .a11y_hidden()
            }))
    }

    fn boton_de_temporada(&self, t: &Temporada, plan: Option<&Plan>) -> El {
        let l = self.l;
        let (n, obra) = (t.numero, self.obra.clone());
        let cuantos = |m: &undaload_sources::entera::Tengo| m.get(&n).map_or(0, BTreeSet::len);
        let Some(plan) = plan else {
            if cuantos(&self.mio.de_camino) > 0 {
                return estado_corto(l, &icons::BAJANDO, t!("Descargando"), l.tk.tinta[1])
                    .key(format!("va-{n}"));
            }
            if cuantos(&self.mio.tengo) > 0 {
                return estado_corto(l, &icons::HECHO, t!("La tienes"), l.tk.ok)
                    .key(format!("la-tienes-{n}"));
            }
            return el();
        };
        let nombre = if self.rotulos().tiene_algo(n) {
            t!("Lo que falta")
        } else {
            t!("Descargar")
        };
        let mut dicho = if self.rotulos().tiene_algo(n) {
            tf!("Descargar lo que falta de la temporada {n}")
        } else {
            tf!("Descargar la temporada {n}")
        };
        if let Some(lengua) = plan.lengua {
            dicho.push_str(&self.rotulos().para_bajar(lengua));
        }
        if let Some(bytes) = plan.bytes {
            dicho = format!("{dicho}, {}", formato::tamano(bytes));
        }
        Button::new(crate::idioma::dicho(nombre))
            .on_press(move |s: &mut State| entera::bajar_temporada(s, &obra, n))
            .build(&l.k)
            .label(crate::idioma::dicho(dicho))
            .key(format!("bajar-temporada-{}-{n}", self.obra.busqueda))
    }

    fn primero_que_falta(&self, t: &Temporada) -> Option<u32> {
        entera::primero_que_falta(t, &self.mio)
    }

    /// Su título, si consta y no hay que taparlo.
    fn titulo_a_la_vista<'t>(&self, t: &'t Temporada, n: u32) -> Option<&'t String> {
        t.titulos.get(&n).filter(|_| !self.tapado(t, n))
    }

    /// La persona no quiere leer el título de lo que no ha visto.
    fn tapado(&self, t: &Temporada, n: u32) -> bool {
        let visto = |v: &BTreeSet<u32>| v.contains(&n);
        self.s.preferencias.tapar_titulos && !self.mio.vistos.get(&t.numero).is_some_and(visto)
    }

    /// Los episodios de la temporada, uno por renglón: su número, cómo se titula, cuándo salió y su botón. De una larga,
    /// por tandas: los de antes de por donde se abrió, plegados arriba, y los últimos, a una pulsación.
    fn lista_de_episodios(&self, t: &Temporada) -> Option<El> {
        let l = self.l;
        let lengua = self.obra.lengua_de(t, &self.vista);
        let estados = self.estados(t, lengua);
        if estados.is_empty() {
            return None;
        }
        let (id, temporada) = (self.obra.busqueda, t.numero);
        let pedidas = |de: &str| {
            (0..)
                .take_while(|cual| {
                    let suya = format!("episodios-{temporada}-{de}-{cual}");
                    self.vista.abiertos.contains(&suya)
                })
                .count()
        };
        let desde = self
            .vista
            .desde
            .get(&temporada)
            .and_then(|n| estados.iter().position(|(suyo, _)| suyo == n))
            .unwrap_or(0);
        let (antes, despues) = (pedidas("antes"), pedidas("despues"));
        let empieza = match desde.saturating_sub(antes * TANDA) {
            // Por uno no se pone un botón.
            1 => 0,
            otro => otro,
        };
        let acaba = estados.len().min(desde + DE_ENTRADA + despues * TANDA);
        let los_ultimos = format!("episodios-{temporada}-ultimos");
        let con_los_ultimos = self.vista.abiertos.contains(&los_ultimos);
        let cola = if con_los_ultimos {
            acaba.max(estados.len().saturating_sub(DE_ENTRADA))
        } else {
            estados.len()
        };
        let boton = |dicho: String, clave: String| {
            Button::new(crate::idioma::dicho(dicho))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| entera::alternar(s, id, &clave))
                .build(&l.k)
        };
        let filas = |cuales: &[(u32, Punto)]| {
            col().role("list").label(t!("Episodios")).w_full().children(
                cuales
                    .iter()
                    .map(|&(n, p)| self.renglon_de_episodio(t, n, p, lengua)),
            )
        };
        let anteriores = (empieza > 0).then(|| {
            let cuantos = empieza.min(TANDA);
            boton(
                tf!("Ver {cuantos} anteriores"),
                format!("episodios-{temporada}-antes-{antes}"),
            )
            .key(format!("anteriores-{id}-{temporada}"))
        });
        let faltan = cola - acaba;
        let siguientes = (faltan > 0).then(|| {
            let sobran = faltan.min(TANDA);
            let ultimo = estados.last().map(|(n, _)| *n).unwrap_or_default();
            let mas = boton(
                tf!("Ver {sobran} más"),
                format!("episodios-{temporada}-despues-{despues}"),
            )
            .key(format!("mas-episodios-{id}-{temporada}"));
            // Si en esa tanda ya van, no hace falta otro camino.
            let al_final = (faltan > TANDA && !con_los_ultimos).then(|| {
                Button::new(t!("Ver los últimos"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        entera::alternar(s, id, &los_ultimos);
                        tx.scroll_center_unless_visible_in(
                            super::resultados::POR_OBRA,
                            format!("capitulo-{id}-{temporada}-{ultimo}"),
                        );
                    })
                    .build(&l.k)
                    .key(format!("ultimos-episodios-{id}-{temporada}"))
            });
            row()
                .w_full()
                .gap(4.0)
                .flex_wrap()
                .child(mas)
                .children(al_final)
        });
        Some(
            col()
                .key(format!("lista-de-episodios-{id}-{temporada}"))
                .w_full()
                .items_start()
                .children(anteriores)
                .child(filas(&estados[empieza..acaba]))
                .children(siguientes)
                .children((cola < estados.len()).then(|| filas(&estados[cola..]))),
        )
    }

    fn renglon_de_episodio(&self, t: &Temporada, n: u32, p: Punto, lengua: Option<Lengua>) -> El {
        let l = self.l;
        let (id, temporada) = (self.obra.busqueda, t.numero);
        let numero = n;
        let titulo = match self.titulo_a_la_vista(t, n) {
            Some(titulo) => titulo.clone(),
            None => tf!("Episodio {numero}"),
        };
        let boton = |nombre: &'static str| {
            let obra = self.obra.clone();
            let dicho = self.dicho_del_episodio(n, p, lengua);
            Button::new(nombre)
                // El que lleva fondo es el de la temporada.
                .variant(ButtonVariant::Ghost)
                .control_size(rune_kit::ControlSize::Small)
                .on_press(move |s: &mut State| entera::bajar_episodio(s, &obra, temporada, n))
                .build(&l.k)
                .label(crate::idioma::dicho(self.al_oido(t, n, &dicho)))
                .help(crate::idioma::dicho(dicho))
                .key(format!("bajar-episodio-{id}-{temporada}-{n}"))
        };
        // Uno por fila: el que se busca es el de la temporada, y estos no compiten con él.
        let coger = || {
            let obra = self.obra.clone();
            let dicho = self.dicho_del_episodio(n, p, lengua);
            IconButton::new(&icons::DESCARGA)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(rune_kit::ControlSize::Small)
                .label(crate::idioma::dicho(self.al_oido(t, n, &dicho)))
                .help(crate::idioma::dicho(dicho))
                .on_press(move |s: &mut State| entera::bajar_episodio(s, &obra, temporada, n))
                .build(&l.k)
                .key(format!("bajar-episodio-{id}-{temporada}-{n}"))
        };
        let buscando = self.s.capitulos.buscando((id, temporada, n));
        let (falta, que) = match p.sin_mirar_el_idioma() {
            Punto::Tengo => (
                false,
                estado_corto(l, &icons::HECHO, t!("Lo tienes"), l.tk.ok),
            ),
            Punto::DeCamino => (
                false,
                estado_corto(l, &icons::BAJANDO, t!("Descargando"), l.tk.tinta[1]),
            ),
            _ if buscando => (
                false,
                row()
                    .gap(6.0)
                    .items_center()
                    .child(olita(l))
                    .child(dato(l, t!("En su paquete…"))),
            ),
            Punto::Suelto(_) => (false, coger()),
            // Viene con otros: se coge solo el suyo, si se puede.
            Punto::EnPaquete(copia) | Punto::SinIdioma(copia, _) => (
                false,
                if self.se_puede_elegir(copia) {
                    coger()
                } else {
                    boton(t!("Con la temporada"))
                },
            ),
            Punto::Falta => (true, dato(l, t!("No se ha encontrado"))),
        };
        row()
            .key(format!("capitulo-{id}-{temporada}-{n}"))
            .role("listitem")
            .w_full()
            .min_h(l.k.text_size(DE_UN_EPISODIO))
            .gap(12.0)
            .items_center()
            // Sin ningún título, «Episodio 3» ya lo dice.
            .children((!t.titulos.is_empty()).then(|| {
                dato(l, n.to_string())
                    .font_features([(*b"tnum", 1)])
                    .w(l.k.text_size(if t.titulos.keys().all(|n| *n < 100) {
                        20.0
                    } else {
                        36.0
                    }))
            }))
            .hover_group()
            .child({
                let dicho = |titulo: &str| {
                    text(titulo.to_owned())
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[usize::from(falta)])
                        .truncate()
                        .help_when_truncated(titulo.to_owned())
                };
                let suyo = t.titulos.get(&n).filter(|_| self.tapado(t, n));
                hasta_senalarlo(dicho(&titulo), suyo.map(|suyo| dicho(suyo)))
            })
            // En estrecho se llevaría el sitio del título.
            .children(self.holgado().then(|| {
                dato(
                    l,
                    t.fechas.get(&n).map(|f| dia_y_año(f)).unwrap_or_default(),
                )
                .font_features([(*b"tnum", 1)])
                .align(Align::End)
                .w(l.k.text_size(88.0))
            }))
            .child(if self.holgado() {
                // Del mismo ancho en todas: si no, las fechas no irían en columna.
                row()
                    .min_w(l.k.text_size(126.0))
                    .justify_end()
                    .shrink_by(0.0)
                    .child(que)
            } else {
                que.shrink_by(0.0)
            })
    }

    /// La temporada abierta: sus episodios, con qué se completa, los demás idiomas y las copias. Con sitio, los episodios a la izquierda
    /// y lo demás a su lado.
    fn por_dentro(&self, t: &Temporada, plan: Option<&Plan>, sangria: f32) -> El {
        let l = self.l;
        let dos = columnas(self.ancho).map(|_| {
            let sitio = self.ancho - 2.0 * bloques::DENTRO - 2.0 - sangria - ENTRE_COLUMNAS;
            let una = (sitio * LO_PEDIDO).round();
            (una, sitio - una)
        });
        let al_lado = dos.map(|(_, otra)| Dibujo {
            ancho: otra + 2.0 * bloques::DENTRO + 2.0,
            ..self.clone()
        });
        let resto = al_lado.as_ref().unwrap_or(self);
        let que_baja = plan.map(|p| {
            let pares = self.contar_plan(t, p);
            col()
                .w_full()
                .children(pares.iter().map(|(que, valor)| bloques::par(l, que, valor)))
        });
        let lenguas: Vec<El> = t
            .lenguas()
            .into_iter()
            .filter(|_| self.vista.solo.is_none())
            .filter_map(|lengua| {
                let hay = t.hay(lengua)?;
                let suyo = t.plan(lengua, &BTreeSet::new());
                let datos: Vec<String> = [
                    Some(entera::dicho(hay)),
                    suyo.as_ref().and_then(|p| p.bytes).map(formato::tamano),
                    suyo.as_ref().and_then(|p| gente(p.quienes)),
                ]
                .into_iter()
                .flatten()
                .collect();
                Some(resto.lengua(t, lengua, datos.join(" · "), suyo))
            })
            .collect();
        let mut piezas: Vec<_> = t.piezas.iter().collect();
        piezas.sort_by_key(|p| std::cmp::Reverse((p.se_puede && p.quienes != Some(0), p.nota)));
        let copias = piezas
            .iter()
            .filter(|p| self.vista.solo.is_none_or(|solo| sirve_en(p.lengua, solo)))
            .filter_map(|p| self.obra.copias.get(p.copia))
            .take(COPIAS);
        let caja = col()
            .key(format!("dentro-{}", t.numero))
            .w_full()
            .pl(sangria)
            .pb(16.0)
            .gap(12.0);
        let episodios = self.lista_de_episodios(t);
        let lenguas = (lenguas.len() > 1).then(|| col().w_full().children(lenguas));
        let copias = resto.copias(copias, t.piezas.len());
        match dos {
            Some((una, otra)) if episodios.is_some() => caja.child(
                row()
                    .w_full()
                    .gap(ENTRE_COLUMNAS)
                    .items_start()
                    .child(col().w(una).children(episodios))
                    .child(
                        col()
                            .w(otra)
                            .gap(12.0)
                            .children(que_baja)
                            .children(lenguas)
                            .child(copias),
                    ),
            ),
            _ => caja
                .children(episodios)
                .children(que_baja)
                .children(lenguas)
                .child(copias),
        }
    }

    /// Un idioma de una temporada y su botón: quien quiera otro no tiene que ir a buscarlo.
    fn lengua(&self, t: &Temporada, lengua: Lengua, datos: String, plan: Option<Plan>) -> El {
        let (l, n) = (self.l, t.numero);
        let obra = self.obra.clone();
        row()
            .w_full()
            .min_h(l.k.text_size(34.0))
            .gap(12.0)
            .items_center()
            .child(
                text(lengua.palabras())
                    .font(l.k.ty.text_small_medium)
                    .color(l.tk.tinta[0])
                    .w(l.k.text_size(if self.holgado() { 170.0 } else { 116.0 }))
                    .wrap(),
            )
            .child(if self.holgado() {
                dato(l, datos).min_w(0.0).grow(1.0)
            } else {
                // Un tamaño a medias es otro: el que no cabe sigue debajo.
                por_piezas(l, datos.split(" · ").map(str::to_owned).collect())
                    .min_w(0.0)
                    .grow(1.0)
            })
            .children(plan.map(|p| {
                Button::new(t!("Descargar"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| entera::bajar(s, &obra, &p.copias))
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!(
                        "Descargar la temporada {n}{}",
                        self.rotulos().para_bajar(lengua)
                    )))
                    .key(format!("bajar-{n}-{lengua:?}"))
            }))
    }

    /// Con qué se completa la temporada, dicho en pares.
    fn contar_plan(&self, t: &Temporada, p: &Plan) -> Vec<(&'static str, String)> {
        let mut pares = vec![(
            t!("Se descarga"),
            match p.copias.len() {
                1 if p.de_mas => {
                    t!("Junto a otras temporadas, todas a la vez: aparte no está").to_owned()
                }
                1 if p.consigue.len() == 1 => t!("Un episodio suelto").to_owned(),
                1 => t!("En un paquete").to_owned(),
                n => tf!("En {n} descargas, sin repetir ningún episodio"),
            },
        )];
        if p.repite {
            pares.push((
                t!("Además"),
                t!("Lo que ya tienes viene dentro, porque lo demás no está suelto").to_owned(),
            ));
        }
        if !p.faltan.is_empty() {
            let cuales = tramos(p.faltan.iter().copied());
            let en = p
                .lengua
                .filter(|l| *l != Lengua::NoDice)
                .map(|l| format!(" {}", en_ese(l)))
                .unwrap_or_default();
            pares.push((
                t!("Falta"),
                if p.faltan.len() == 1 {
                    tf!("El episodio {cuales}{en}")
                } else {
                    tf!("Los episodios {cuales}{en}")
                },
            ));
        }
        if t.emitidos.is_none() {
            pares.push((t!("Episodios"), t!("No consta cuántos tiene").to_owned()));
        }
        pares
    }

    /// Lo demás: su portada de puntos, cómo se titula y una fila por obra.
    /// `discreto` es que sus botones no llevan fondo: el que se busca es el de la serie.
    fn bloque(&self, b: &Bloque, discreto: bool) -> El {
        let l = self.l;
        let Cuerpo::Filas(filas) = &b.cuerpo else {
            return el();
        };
        let (id, clave) = (self.obra.busqueda, b.clave());
        let entero = self.vista.abiertos.contains(&clave);
        let suyo = entera::de_los_suyos(b, self.obra.orden.familia);
        let caben = match (self.obra.orden.iguales.is_empty(), suyo) {
            // La novela, la película y la serie tienen que verse sin bajar.
            (false, _) => UNAS_CUANTAS,
            (true, true) => POCAS * 2,
            (true, false) => POCAS,
        };
        let a_la_vista: Vec<&Fila> = filas
            .iter()
            .filter(|f| self.obra.mejor_de(f, &self.vista).is_some())
            .collect();
        if a_la_vista.is_empty() {
            return el();
        }
        let sobran = a_la_vista.len().saturating_sub(caben);
        let ver_mas = (sobran > 0).then(|| {
            let abrir = clave.clone();
            {
                Button::new(crate::idioma::dicho(if entero {
                    t!("Ver menos").to_owned()
                } else {
                    tf!("Ver {sobran} más")
                }))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| entera::alternar(s, id, &abrir))
                .build(&l.k)
                .label(crate::idioma::dicho(format!(
                    "{}: {}",
                    b.titulo(),
                    if entero {
                        t!("ver menos")
                    } else {
                        t!("ver todo")
                    }
                )))
                .key(format!("mas-{id}-{clave}"))
            }
        });
        let mut lista = superficie(l)
            .role("list")
            .label(crate::idioma::dicho(b.titulo()));
        for (i, f) in a_la_vista
            .iter()
            .take(if entero { usize::MAX } else { caben })
            .enumerate()
        {
            if i > 0 {
                lista = lista.child(linea(l));
            }
            lista = lista.child(self.fila_de(&clave, f, discreto));
        }
        let nombre = b.titulo();
        let contenido = con_boton(l, (&*nombre, a_la_vista.len()), ver_mas, lista)
            .min_w(0.0)
            .grow(1.0);
        let lado = if self.holgado() { 64.0 } else { 40.0 };
        // Con un solo bloque, su portada es la de arriba. Si hay más, la del primero es la misma: es la misma obra.
        let bloques = &self.obra.orden.bloques;
        let titulo = &self.obra.orden.titulo;
        let suya = match bloques.iter().position(|x| x.clave() == b.clave()) {
            _ if bloques.len() < 2 => None,
            Some(0) => Some(titulo.clone()),
            _ => Some(format!("{titulo} {}", b.titulo())),
        };
        row()
            .key(format!("bloque-{id}-{}", b.clave()))
            .role("group")
            .label(crate::idioma::dicho(b.titulo()))
            .w_full()
            .gap(if self.holgado() { 20.0 } else { 12.0 })
            .items_start()
            .children(suya.map(|de| self.portada_de(Some(b), b.clase, &de, [lado, lado])))
            .child(contenido)
    }

    fn fila_de(&self, bloque: &str, f: &Fila, discreto: bool) -> El {
        let (l, id) = (self.l, self.obra.busqueda);
        let Some(mejor) = self.obra.mejor_de(f, &self.vista) else {
            return el();
        };
        let mut nombre = con_su_año(f);
        if let Some(n) = f.orden.filter(|n| *n > 0) {
            nombre = format!("{n}. {nombre}");
        }
        let mut datos = self.datos_de(f, mejor, &nombre, false);
        // En estrecho, en corto: entero se quedaría fuera casi siempre. Al oído, entero.
        let mut a_la_vista = if self.holgado() {
            datos.clone()
        } else {
            self.datos_de(f, mejor, &nombre, true)
        };
        // De los modelos se propone el que más gente usa de los que caben: cuál es lo dice su línea, y no su botón.
        let propuesta = self
            .propuesta
            .as_ref()
            .is_some_and(|(b, suya)| b == bloque && *suya == f.clave);
        if propuesta
            && bloque == format!("{:?}", Clase::Modelos)
            && entera::aqui(mejor, crate::explorar::equipo(self.s)) == Some(true)
        {
            for d in [&mut datos, &mut a_la_vista] {
                *d = format!("{} · {d}", t!("Recomendado"));
            }
        }
        // Con la letra grande y en estrecho, el botón va debajo: a su lado no queda sitio ni para el nombre.
        let debajo = letra_grande(l) && !self.holgado();
        let abrir = col()
            .grow(1.0)
            .min_h(l.k.text_size(48.0))
            .py(6.0)
            .gap(2.0)
            .justify_center()
            .child(
                // «Descargar» es más largo que «Bajar»: el que ya no cabe en un renglón sigue en otro, y no se corta.
                text(nombre.clone())
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[0])
                    .w_full()
                    .wrap()
                    .max_lines(if debajo { 4 } else { 2 })
                    .help_when_truncated(nombre.clone()),
            )
            .child(if self.holgado() {
                dato(l, a_la_vista).w_full()
            } else {
                por_piezas(l, a_la_vista.split(" · ").map(str::to_owned).collect())
            });
        let abre = self.abre_la_fila(abrir, bloque, f, mejor, &format!("{nombre}: {datos}"));
        let boton = self.boton_de_fila(bloque, f, mejor, &nombre, discreto);
        col()
            .key(format!("fila-{id}-{bloque}/{}", f.clave))
            .role("listitem")
            .w_full()
            .child(if debajo {
                col()
                    .w_full()
                    .pb(10.0)
                    .items_start()
                    .child(abre.w_full())
                    .child(boton)
            } else {
                row()
                    .w_full()
                    .gap(10.0)
                    .items_center()
                    .child(abre)
                    .child(boton)
            })
            .children(self.fila_abierta(bloque, f).then(|| self.dentro_de(f)))
    }

    fn fila_abierta(&self, bloque: &str, f: &Fila) -> bool {
        let clave = format!("{bloque}/{}", f.clave);
        self.vista.abiertos.contains(&clave)
    }

    /// Lo que se ve al abrir una fila: lo que trae o, si no viene en partes, sus copias.
    fn dentro_de(&self, f: &Fila) -> El {
        if !f.partes.is_empty() {
            return self.partes(f);
        }
        let copias = f
            .copias
            .iter()
            .filter_map(|i| self.obra.copias.get(*i))
            .take(COPIAS);
        col()
            .w_full()
            .pb(12.0)
            .child(self.copias(copias, f.copias.len()))
    }

    /// Lo que abre y cierra una fila, con su nombre y sus datos para quien no la ve.
    fn abre_la_fila(&self, caja: El, bloque: &str, f: &Fila, mejor: &Resultado, dicho: &str) -> El {
        let (l, id) = (self.l, self.obra.busqueda);
        let clave = format!("{bloque}/{}", f.clave);
        let caja = caja
            .key(format!("abrir-{id}-{clave}"))
            .role("button")
            .label(crate::idioma::dicho(dicho.to_owned()))
            .expanded(self.fila_abierta(bloque, f))
            .focusable(true)
            .focus_ring(2.0, 0.0, l.tk.accent)
            .min_w(0.0)
            .radius(l.tk.r_ctl)
            .hover_fill(l.tk.fill[1])
            .on_press(move |s: &mut State| entera::alternar(s, id, &clave));
        // De un disco se baja todo o una pista, y otra serie se mira entera: el menú de una copia no es el suyo.
        if f.partes.is_empty() && bloque != format!("{:?}", Clase::Derivadas) {
            caja.on_secondary_press(menus::al_pulsar(de_copia(mejor)))
        } else {
            caja
        }
    }

    /// Los datos de una fila: en qué idiomas la hay, cómo viene, cuánto ocupa y cuánta gente la comparte.
    fn datos_de(&self, f: &Fila, mejor: &Resultado, nombre: &str, corto: bool) -> String {
        let mut datos: Vec<String> = Vec::new();
        let hablan: Vec<&str> = f
            .lenguas
            .iter()
            .map(|(l, _)| *l)
            .filter(|l| !matches!(l, Lengua::NoDice | Lengua::Otra))
            .map(Lengua::palabras)
            .take(3)
            .collect();
        if !hablan.is_empty() {
            datos.push(hablan.join(", "));
        }
        // De lo que viene en partes se cuenta el conjunto: lo que ocupan todas y la que menos gente comparte.
        let partes: Vec<&Resultado> = f
            .partes
            .iter()
            .filter_map(|p| self.obra.copias.get(p.copia))
            .collect();
        let (pesa, quienes) = if partes.is_empty() {
            (mejor.hit.size, mejor.hit.seeders)
        } else {
            datos.push(cuantas_partes(es_de_trozos(f), partes.len()));
            (
                partes.iter().map(|r| r.hit.size).sum::<Option<u64>>(),
                partes.iter().filter_map(|r| r.hit.seeders).min(),
            )
        };
        datos.extend(entera_calidad(mejor));
        // De un juego con muchas versiones, cuál es la que se baja.
        datos.extend(
            crate::aqui::version(mejor)
                .filter(|v| !nombre.contains(v.as_str()))
                .map(|v| tf!("versión {v}")),
        );
        datos.extend(pesa.map(formato::tamano));
        let de_modelos = mejor.hit.category == undaload_sources::Category::Modelos;
        datos.extend(
            entera::aqui(mejor, crate::explorar::equipo(self.s))
                .map(|va| match (de_modelos, va) {
                    (true, true) => t!("cabe en este Mac"),
                    (true, false) => t!("no cabe en este Mac"),
                    (false, true) => t!("va en Mac"),
                    (false, false) => t!("no es para Mac"),
                })
                .map(str::to_owned),
        );
        datos.extend(if corto {
            gente_en_corto(quienes)
        } else {
            gente(quienes)
        });
        if partes.is_empty() && f.copias.len() > 1 {
            datos.push(tf!("{} copias", formato::cantidad(f.copias.len() as u64)));
        }
        datos.join(" · ")
    }

    /// Lo que hay dentro de lo que viene en partes: las pistas de un disco, cada una con su nombre y su botón. De los
    /// trozos de un archivo no se baja uno solo.
    fn partes(&self, f: &Fila) -> El {
        let l = self.l;
        let trozos = es_de_trozos(f);
        let renglones = f.partes.iter().filter_map(|p| {
            let r = self.obra.copias.get(p.copia)?;
            let tamano = r.hit.size.map(formato::tamano).unwrap_or_default();
            let numero = p.numero.filter(|_| !trozos).map(|n| n.to_string());
            let obra = self.obra.clone();
            let copia = p.copia;
            let boton = match self.s.descarga_de(r) {
                Some(d) if d.terminada() => {
                    Some(estado_corto(l, &icons::HECHO, t!("La tienes"), l.tk.ok))
                }
                Some(_) => Some(estado_corto(
                    l,
                    &icons::BAJANDO,
                    t!("Descargando"),
                    l.tk.tinta[1],
                )),
                None if trozos => None,
                None => Some(
                    Button::new(t!("Descargar"))
                        .control_size(rune_kit::ControlSize::Small)
                        .on_press(move |s: &mut State| entera::bajar(s, &obra, &[copia]))
                        .build(&l.k)
                        .label(crate::idioma::dicho(tf!("Descargar «{}»", p.nombre)))
                        .key(format!("bajar-parte-{}-{copia}", self.obra.busqueda)),
                ),
            };
            let renglon = row().key(format!("parte-{}-{copia}", self.obra.busqueda));
            let renglon = if trozos {
                renglon
            } else {
                renglon.on_secondary_press(menus::al_pulsar(de_copia(r)))
            };
            Some(
                renglon
                    .role("listitem")
                    .w_full()
                    .min_h(l.k.text_size(34.0))
                    .gap(12.0)
                    .items_center()
                    .child(
                        dato(l, numero.unwrap_or_default())
                            .font_features([(*b"tnum", 1)])
                            .w(l.k.text_size(20.0)),
                    )
                    .child(
                        text(p.nombre.clone())
                            .font(l.k.ty.text_small)
                            .color(l.tk.tinta[0])
                            .truncate()
                            .help_when_truncated(p.nombre.clone())
                            .min_w(0.0)
                            .grow(1.0),
                    )
                    .child(dato(l, tamano).font_features([(*b"tnum", 1)]))
                    .children(boton),
            )
        });
        col()
            .role("list")
            .label(crate::idioma::dicho(tf!("Lo que trae {}", f.nombre)))
            .w_full()
            .pb(10.0)
            .children(renglones)
    }

    fn boton_de_fila(
        &self,
        bloque: &str,
        f: &Fila,
        mejor: &Resultado,
        nombre: &str,
        discreto: bool,
    ) -> El {
        let l = self.l;
        let clase = if discreto {
            ButtonVariant::Ghost
        } else {
            ButtonVariant::default()
        };
        // Es otra serie: de ella no se baja una copia suelta, se mira entera.
        if bloque == format!("{:?}", Clase::Derivadas) {
            let suya = f.nombre.clone();
            return Button::new(t!("Ver entera"))
                .variant(clase)
                .on_press(move |s: &mut State| crate::runtime::buscar_texto(s, &suya))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Buscar {nombre} entera")))
                .key(format!("otra-serie-{}-{}", self.obra.busqueda, f.clave));
        }
        // Vale cualquiera de sus copias: con otra bajada, esta fila ya se tiene.
        let tenida = self.mio.filas.get(&(bloque.to_owned(), f.clave.clone()));
        match tenida {
            Some(Tenida::Entera(_) | Tenida::EnCasa(_)) => {
                return estado_corto(l, &icons::HECHO, t!("Lo tienes"), l.tk.ok);
            }
            Some(Tenida::DeCamino(_)) => {
                return estado_corto(l, &icons::BAJANDO, t!("Descargando"), l.tk.tinta[1]);
            }
            Some(Tenida::Parada) => {
                return estado_corto(l, &icons::PARADA, t!("Parada"), l.tk.bad);
            }
            None => {}
        }
        if !mejor.descargable() {
            let ver = mejor.clone();
            return Button::new(t!("Ver ficha"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| abrir_ficha(s, &ver))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Ver la ficha de {nombre}")));
        }
        let obra = self.obra.clone();
        let (bloque, clave) = (bloque.to_owned(), f.clave.clone());
        let tecla = format!("bajar-{}-{bloque}-{clave}", self.obra.busqueda);
        Button::new(t!("Descargar"))
            .variant(clase)
            .on_press(move |s: &mut State| entera::bajar_fila(s, &obra, &bloque, &clave))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!("Descargar {nombre}")))
            .key(tecla)
    }

    /// Las copias de lo que está abierto, con la misma fila que en la lista.
    fn copias<'r>(&self, copias: impl Iterator<Item = &'r Resultado>, todas: usize) -> El {
        let l = self.l;
        let alto = l.k.text_size(48.0);
        let ancho = (self.ancho - 2.0 * bloques::DENTRO + 24.0 - 2.0).max(0.0);
        let filas: Vec<El> = copias
            .map(|r| {
                let abrir = r.clone();
                fila(self.s, l, r, alto, ancho, true)
                    .key(format!("copia-{}-{}", self.obra.busqueda, r.clave()))
                    .on_press(move |s: &mut State| abrir_ficha(s, &abrir))
            })
            .collect();
        let quedan = todas.saturating_sub(filas.len());
        col()
            .w_full()
            .child(col().self_stretch().mx(-12.0).children(filas))
            .children((quedan > 0).then(|| {
                dato(
                    l,
                    tf!("y {} más en la lista", formato::cantidad(quedan as u64)),
                )
            }))
    }

    /// Lo que solo la nombra, al final y plegado.
    fn menciones(&self) -> Option<El> {
        let (l, id) = (self.l, self.obra.busqueda);
        let suyas = &self.obra.orden.menciones;
        if suyas.is_empty() {
            return None;
        }
        let abiertas = self.vista.menciones;
        let nombre = if suyas.len() == 1 {
            t!("1 que habla de ello o solo lo menciona").to_owned()
        } else {
            tf!(
                "{} que hablan de ello o solo lo mencionan",
                formato::cantidad(suyas.len() as u64)
            )
        };
        let copias = suyas
            .iter()
            .filter_map(|i| self.obra.copias.get(*i))
            .take(COPIAS * 2);
        // En estrecho y con la letra grande no cabe en un renglón.
        let parte = !self.holgado();
        let (boton, visto) = (Button::new(crate::idioma::dicho(nombre.clone())), nombre);
        let boton = if parte {
            boton.label_with(move |font, tinta| {
                text(visto)
                    .font(font)
                    .color(tinta)
                    .wrap()
                    .min_w(0.0)
                    .shrink()
            })
        } else {
            boton
        };
        let a_su_alto = |b: El| {
            if parte {
                b.h_fit()
                    .min_h(l.k.text_size(28.0))
                    .py(4.0)
                    .min_w(0.0)
                    .shrink()
            } else {
                b
            }
        };
        Some(
            col()
                .w_full()
                .gap(6.0)
                .child(
                    row().w_full().child(a_su_alto(
                        boton
                            .variant(ButtonVariant::Ghost)
                            .trailing_with(move |tinta| {
                                let punta = if abiertas {
                                    &icons::PUNTA_ARRIBA
                                } else {
                                    &icons::PUNTA_ABAJO
                                };
                                rune::icon(punta, 14.0).color(tinta)
                            })
                            .on_press(move |s: &mut State| entera::alternar_menciones(s, id))
                            .build(&l.k)
                            .expanded(abiertas)
                            .key(format!("menciones-{id}")),
                    )),
                )
                .children(abiertas.then(|| self.copias(copias, suyas.len()))),
        )
    }

    fn de_quien_hace_cine(&self) -> bool {
        let suya = |b: &&Busqueda| b.id == self.obra.busqueda;
        let ficha = self.s.busqueda.as_ref().filter(suya);
        ficha
            .and_then(|b| b.ficha.as_ref())
            .is_some_and(|f| f.de_cine())
    }

    /// De dónde sale lo que se cuenta, con su enlace: es lo que piden a cambio.
    fn pie(&self) -> El {
        let l = self.l;
        let Some((de, url)) = self.obra.segun.clone() else {
            return el();
        };
        let que = match self.obra.orden.familia {
            Familia::Serie => t!("Temporadas y fechas"),
            Familia::Artista if de == "MusicBrainz" => t!("Discos"),
            Familia::Autoria => t!("Libros"),
            Familia::Cine if self.de_quien_hace_cine() => t!("Películas"),
            _ => t!("Qué es"),
        };
        let enlace = |de: &'static str, url: String, clave: &str| {
            Button::new(crate::idioma::dicho(de))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    crate::navegador::puente::abrir_web(s, &url, tx);
                })
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Abrir su página en {de}")))
                // Sin fondo, su aire a los lados lo separaría de su frase.
                .ml(-6.0)
                .key(format!("{clave}-{}", self.obra.busqueda))
        };
        let argumento = match &self.obra.argumento {
            Argumento::Dicho(c) => Some((c.de(), c.url.clone())),
            _ => None,
        };
        // Va aquí, y no junto al texto: ahí empujaría lo de abajo.
        let por_traducir = match &self.obra.argumento {
            Argumento::Dicho(c) if c.en_ingles => Some(c.clone()),
            _ => None,
        };
        let traducir = por_traducir.as_ref().and_then(|c| {
            let suyo = c.clone();
            let textos = move || {
                let texto = escrito::Leido::llano(&suyo.texto);
                escrito::Textos::from([(DE_QUE_VA.to_owned(), texto)])
            };
            super::escrito::traducir(self.s, l, &c.clave(), true, false, textos)
        });
        let sin_traducir = por_traducir
            .as_ref()
            .and_then(|c| super::escrito::sin_traducir(self.s, l, &c.clave()));
        row()
            .w_full()
            .items_center()
            .flex_wrap()
            .child(dato(l, tf!("{que}: datos de")))
            .child(enlace(de, url, "segun"))
            .children(argumento.map(|(de, url)| {
                row()
                    .key("argumento-de")
                    .items_center()
                    .child(dato(l, t!("Argumento: texto de")))
                    .child(enlace(de, url, "argumento-segun"))
            }))
            .children(traducir)
            .children(sin_traducir)
    }
}

/// La clave de lo primero que hay de la obra, para llevar allí el teclado: su primera temporada o su primera fila, que al
/// pulsarla se abre. No es el botón de descargar: quien viene de la lista pulsa ↓ e Intro sin leer. Si solo hay una cosa,
/// no hay más que su botón.
pub(super) fn primero(s: &State, obra: &ObraEntera) -> Option<String> {
    let (id, vista) = (obra.busqueda, s.enteras.de(obra.busqueda));
    let mut claves = obra.orden.bloques.iter().flat_map(|b| match &b.cuerpo {
        Cuerpo::Temporada(_) => vec![(b.clave(), true)],
        Cuerpo::Filas(filas) => filas
            .iter()
            .filter(|f| obra.mejor_de(f, &vista).is_some())
            .map(|f| (format!("{}/{}", b.clave(), f.clave), false))
            .collect(),
    });
    let (clave, de_temporada) = claves.next()?;
    if de_temporada || obra.sigue || claves.next().is_some() {
        Some(format!("abrir-{id}-{clave}"))
    } else {
        Some(format!("paso-{id}-bajar"))
    }
}

/// Las palabras que caben, con puntos suspensivos detrás.
fn hasta_donde_cabe(texto: &str, cabe: impl Fn(&str) -> bool) -> String {
    let cortes: Vec<usize> = texto
        .char_indices()
        .filter(|(_, c)| c.is_whitespace())
        .map(|(i, _)| i)
        .collect();
    let caben = cortes.partition_point(|&i| cabe(&texto[..i]));
    let fin = caben.checked_sub(1).map_or(0, |i| cortes[i]);
    let dicho = texto[..fin].trim_end_matches([',', ';', ':', '.', ' ']);
    format!("{dicho}…")
}

/// ¿Son sus partes los trozos de un archivo, y no las pistas de un disco?
fn es_de_trozos(f: &Fila) -> bool {
    f.clave.starts_with(undaload_sources::entera::TROZOS)
}

/// «4 pistas», «en 3 trozos».
fn cuantas_partes(trozos: bool, n: usize) -> String {
    match (trozos, n) {
        (true, n) => tf!("en {n} trozos"),
        (false, 1) => t!("1 pista").to_owned(),
        (false, n) => tf!("{n} pistas"),
    }
}

/// La clave de lo de dentro de una temporada que va en tarjeta.
fn abierta_de(busqueda: u64, clave: &str) -> String {
    format!("abierta-{busqueda}-{clave}")
}

fn abrir_ficha(s: &mut State, r: &Resultado) {
    s.abrir_ficha(r);
}

/// «1080p», sin más: en la fila hay poco sitio.
fn entera_calidad(r: &Resultado) -> Option<String> {
    let entera = r.ficha.calidad?.palabras();
    Some(entera.rsplit(" · ").next().unwrap_or(entera).to_owned())
}

/// «en castellano», «con subtítulos en español», «en doble audio».
pub(crate) fn en_ese(l: Lengua) -> String {
    match l {
        Lengua::CastellanoYLatino => t!("en castellano y latino").to_owned(),
        Lengua::Castellano => t!("en castellano").to_owned(),
        Lengua::Latino => t!("en latino").to_owned(),
        Lengua::Espanol => t!("en español").to_owned(),
        Lengua::Subtitulada => t!("con subtítulos en español").to_owned(),
        Lengua::DobleAudio => t!("con doble audio").to_owned(),
        Lengua::Ingles => t!("en inglés").to_owned(),
        Lengua::Otra => t!("en otro idioma").to_owned(),
        Lengua::NoDice => t!("sin decir el idioma").to_owned(),
    }
}

/// El último dato no se parte entre dos renglones: «56 personas» y, debajo, «la comparten».
fn con_el_ultimo_entero(datos: &str) -> String {
    match datos.rsplit_once(" · ") {
        Some((antes, ultimo)) => format!("{antes} · {}", ultimo.replace(' ', "\u{a0}")),
        None => datos.to_owned(),
    }
}

/// Si llega bien: quién la comparte, dicho con palabras.
pub(super) fn gente(quienes: Option<u64>) -> Option<String> {
    match quienes? {
        0 => Some(t!("no la comparte nadie ahora").to_owned()),
        1 => Some(t!("1 persona la comparte").to_owned()),
        n if n < 5 => Some(tf!("solo {n} personas la comparten")),
        n => Some(tf!("{} personas la comparten", formato::cantidad(n))),
    }
}

/// «9 ene 2027», de «2027-01-09».
fn cuando(fecha: &str) -> String {
    segundos_de(fecha).map_or_else(|| fecha.to_owned(), formato::dia_sin_hora)
}

/// «2026-03-14» dicho con su año: «14 mar 2026».
fn dia_y_año(fecha: &str) -> String {
    segundos_de(fecha).map_or_else(|| fecha.to_owned(), formato::fecha_sin_hora)
}

/// De fecha civil a segundos, que es lo que entiende `formato`.
fn segundos_de(fecha: &str) -> Option<i64> {
    let partes: Vec<i64> = fecha.split('-').filter_map(|p| p.parse().ok()).collect();
    let [año, mes, dia] = partes[..] else {
        return None;
    };
    Some(formato::dias_hasta(año, mes, dia) * 86_400)
}

/// Lo que mide un punto, y el hueco que se puede pulsar a su alrededor.
const LADO: f32 = 8.0;
const CELDA: f32 = 16.0;
/// Lo que ocupan de un renglón, como mucho: con más, los datos de la temporada no caben en uno.
const PARA_LOS_PUNTOS: f32 = 0.385;
/// Líneas de puntos que se leen de un vistazo.
const LINEAS: usize = 3;

/// Cómo está un episodio, y con qué copia se consigue.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Punto {
    Tengo,
    DeCamino,
    Suelto(usize),
    /// La copia, y si viene suelto.
    SinIdioma(usize, bool),
    EnPaquete(usize),
    Falta,
}

/// ¿Caben en puntos que se pueden pulsar? Con más, van menudos.
fn caben_grandes(cuantos: usize, sitio: f32) -> bool {
    cuantos <= (sitio / CELDA).floor().max(1.0) as usize * LINEAS
}

impl Punto {
    /// El que viene suelto se baja igual aunque no diga el idioma: solo se pinta distinto.
    fn sin_mirar_el_idioma(self) -> Self {
        match self {
            Self::SinIdioma(copia, true) => Self::Suelto(copia),
            p => p,
        }
    }

    /// ¿Se pintan igual?
    fn igual(self, otro: Self) -> bool {
        let clase = |p| match p {
            Self::Tengo => 0,
            Self::DeCamino => 1,
            Self::Suelto(_) | Self::EnPaquete(_) => 2,
            Self::SinIdioma(..) => 4,
            Self::Falta => 3,
        };
        clase(self) == clase(otro)
    }
}

/// Si llega bien, donde la frase entera gastaría otro renglón: lo que tarda, que es lo que importa de cuántos la comparten. Lo mismo
/// que dice «Velocidad» en la lista.
fn gente_en_corto(quienes: Option<u64>) -> Option<String> {
    match quienes? {
        0 => gente(quienes),
        1..=4 => Some(t!("baja lento").to_owned()),
        5..=49 => None,
        _ => Some(t!("baja rápido").to_owned()),
    }
}

/// Cuántos episodios se pueden descargar. Dice «disponibles»: al lado de los puntos, la cuenta sola se toma por lo visto.
fn disponibles(hay: Hay, emitidos: usize) -> String {
    match (hay, emitidos) {
        (Hay::Completa, 1) | (Hay::Sueltos(1), _) => t!("1 episodio disponible").to_owned(),
        (Hay::Completa, 0) | (Hay::Paquete, _) => entera::dicho(hay),
        (Hay::Completa, n) => de_tantos(n, n),
        (Hay::Parte(n, de), _) => de_tantos(n, de),
        (Hay::Sueltos(n), _) => tf!("{n} episodios disponibles"),
    }
}

fn de_tantos(n: usize, de: usize) -> String {
    tf!("{n} de {de} episodios disponibles")
}

/// Lo que dicen los puntos de una temporada, para quien no los ve o los señala.
fn dicho_de_los_puntos(estados: &[(u32, Punto)]) -> String {
    let todos = estados.len();
    if todos > 1 && estados.iter().all(|(_, p)| p.igual(Punto::Suelto(0))) {
        de_tantos(todos, todos)
    } else {
        cuantos_de_cada(estados).join(" · ")
    }
}

/// Cuántos episodios hay de cada manera, en el orden de la leyenda y sin lo que no hay.
fn cuantos_de_cada(estados: &[(u32, Punto)]) -> Vec<String> {
    let hay = |p: Punto| estados.iter().filter(|(_, suyo)| suyo.igual(p)).count();
    let cuenta = |p: Punto, uno: &str, varios: &dyn Fn(usize) -> String| match hay(p) {
        0 => None,
        1 => Some(uno.to_owned()),
        n => Some(varios(n)),
    };
    [
        cuenta(Punto::Tengo, t!("Tienes 1"), &|n| tf!("Tienes {n}")),
        cuenta(Punto::DeCamino, t!("1 descargando"), &|n| {
            tf!("{n} descargando")
        }),
        cuenta(Punto::Suelto(0), t!("1 disponible"), &|n| {
            tf!("{n} disponibles")
        }),
        cuenta(Punto::SinIdioma(0, true), t!("1 no dice el idioma"), &|n| {
            tf!("{n} no dicen el idioma")
        }),
        cuenta(Punto::Falta, t!("1 sin encontrar"), &|n| {
            tf!("{n} sin encontrar")
        }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn pintado(l: &Lienzo, p: Punto, forma: El) -> El {
    match tinta_de(l, p) {
        Some(tinta) => forma.fill(tinta),
        None => forma.border(1.0, l.tk.tinta[2]),
    }
}

/// Con qué se llena un episodio. El que falta va hueco.
fn tinta_de(l: &Lienzo, p: Punto) -> Option<Color> {
    match p {
        Punto::Tengo => Some(l.tk.accent),
        Punto::DeCamino => Some(l.tk.accent.alpha(0.45)),
        Punto::Suelto(_) | Punto::EnPaquete(_) => Some(l.tk.tinta[1]),
        // Lo hay, pero no se sabe en qué idioma: ni lleno ni hueco.
        Punto::SinIdioma(..) => Some(l.tk.tinta[2].alpha(0.5)),
        Punto::Falta => None,
    }
}
