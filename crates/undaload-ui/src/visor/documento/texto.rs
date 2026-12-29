//! Texto tal cual y código, con sus números de línea y sus colores. También los subtítulos, que son texto con
//! hora. Solo se montan las líneas que se ven: da igual que sean cien que un millón.

use std::ops::Range;
use std::sync::Arc;

use crate::idioma::text;
use rune::text::TextHighlight;
use rune::tok::{Family, TextStyle};
use rune::{Align, Color, El, GrowthSpec, KeyEvent, ScrollSpec, Tx, col, el, row};
use rune_highlights::{HighlightSession, Lang};
use undaload_engines::store::Marca;
use undaload_engines::taller::lectura::{Subtitulos, Texto as Leido};

use super::barra::Busca;
use super::largo::Largo;
use super::libro::{en_texto, llanas};
use super::piezas::boton;
use crate::icons;
use crate::state::State;
use crate::visor::{Noticia, Partes, Pase, Visor, avisar, de_abierto};
use crate::vista::{CABECERA, Lienzo};

/// Una línea más larga se parte en trozos: un archivo de una sola línea también se tiene que poder leer.
const TROZO: usize = 1600;
/// Con más, colorear no compensa.
const MAX_COLOR: usize = 8 << 20;
const CLAVE: &str = "texto-tal-cual";

/// De qué va un trozo de código.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Papel {
    Orden,
    Cadena,
    Numero,
    Nota,
    Nombre,
    Tipo,
}

fn papel(token: &str) -> Option<Papel> {
    let raiz = token.split('.').next().unwrap_or(token);
    Some(match raiz {
        "keyword" | "operator" | "tag" | "boolean" => Papel::Orden,
        "string" | "character" => Papel::Cadena,
        "number" | "constant" => Papel::Numero,
        "comment" => Papel::Nota,
        "function" | "property" | "attribute" | "label" => Papel::Nombre,
        "type" | "constructor" | "namespace" | "module" | "enum" => Papel::Tipo,
        _ => return None,
    })
}

/// Una fila: su número, si empieza línea, y sus bytes.
#[derive(Clone, Debug, PartialEq)]
struct Fila {
    numero: Option<u32>,
    letras: Range<usize>,
}

fn en_filas(texto: &str) -> Vec<Fila> {
    let mut filas = Vec::new();
    let mut desde = 0;
    for (n, linea) in texto.split('\n').enumerate() {
        let fin = desde + linea.len();
        let mut de = desde;
        let mut numero = Some(n as u32 + 1);
        loop {
            let a = if fin - de > TROZO {
                texto.floor_char_boundary(de + TROZO)
            } else {
                fin
            };
            filas.push(Fila {
                numero: numero.take(),
                letras: de..a,
            });
            if a >= fin {
                break;
            }
            de = a;
        }
        desde = fin + 1;
    }
    // El salto final no es otra línea.
    if texto.ends_with('\n') {
        filas.pop();
    }
    filas
}

pub(super) struct Texto {
    leido: Arc<Leido>,
    filas: Arc<Vec<Fila>>,
    /// Los colores, en bytes de todo el texto y por orden.
    colores: Arc<Vec<(Range<usize>, Papel)>>,
    busca: Busca,
    hallazgos: Arc<Vec<Range<usize>>>,
    hallado: usize,
    /// Parte las líneas largas en vez de irse de lado.
    parte: bool,
    cuerpo: f32,
    /// La del centro de lo que se ve, y la última.
    va: usize,
    hasta: usize,
    por_llevar: Option<usize>,
    /// Es una parte de algo más largo.
    largo: Option<Largo>,
}

impl std::fmt::Debug for Texto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Texto({} filas)", self.filas.len())
    }
}

struct Coloreado(Vec<(Range<usize>, Papel)>);
struct Buscado(String, Vec<Range<usize>>);

fn colorear(texto: &str, lengua: &str) -> Vec<(Range<usize>, Papel)> {
    let Some(lengua) = Lang::from_name(lengua) else {
        return Vec::new();
    };
    let mut sesion = HighlightSession::new(lengua, texto);
    sesion.flush();
    let mut sale = Vec::new();
    let mut suyos = Vec::new();
    let mut desde = 0;
    for (n, linea) in texto.split('\n').enumerate() {
        suyos.clear();
        let _ = sesion.line_tokens_into(n, &mut suyos);
        sale.extend(
            suyos
                .iter()
                .filter_map(|(r, t)| Some((r.start + desde..r.end + desde, papel(t.name())?))),
        );
        desde += linea.len() + 1;
    }
    sale
}

impl Texto {
    pub fn nuevo(s: &mut State, pase: &Pase, leido: Leido) -> Self {
        let filas = Arc::new(en_filas(&leido.contenido));
        let va = pase
            .marca
            .as_ref()
            .and_then(|m| m.donde.parse().ok())
            .unwrap_or(0);
        let leido = Arc::new(leido);
        if let Some(lengua) = leido.lengua.clone()
            && leido.contenido.len() <= MAX_COLOR
        {
            let suyo = Arc::clone(&leido);
            avisar(s, move || {
                Box::new(Coloreado(colorear(&suyo.contenido, &lengua)))
            });
        }
        Self {
            // El código se lee por columnas; un registro o una lista, también. Lo demás se parte.
            parte: leido.lengua.is_none(),
            leido,
            filas,
            colores: Arc::default(),
            busca: Busca::default(),
            hallazgos: Arc::default(),
            hallado: 0,
            cuerpo: 13.0,
            va,
            hasta: va,
            por_llevar: Some(va),
            largo: None,
        }
    }

    /// Es una parte de un texto largo: sus líneas siguen la cuenta de las anteriores.
    pub fn parte_de(mut self, largo: Largo, buscando: bool) -> Self {
        if buscando {
            self.busca = Busca::seguida();
        }
        let antes = u32::try_from(largo.antes).unwrap_or(u32::MAX);
        for f in Arc::make_mut(&mut self.filas) {
            f.numero = f.numero.map(|n| n.saturating_add(antes));
        }
        self.largo = Some(largo);
        (self.va, self.por_llevar) = (0, None);
        self
    }

    /// Colorea en el acto, para las escenas.
    pub fn ya_coloreado(mut self) -> Self {
        if let Some(lengua) = &self.leido.lengua {
            self.colores = Arc::new(colorear(&self.leido.contenido, lengua));
        }
        self
    }

    fn fila_de(&self, byte: usize) -> usize {
        self.filas
            .partition_point(|f| f.letras.end < byte)
            .min(self.filas.len().saturating_sub(1))
    }

    fn ir(&mut self, _: &mut State, _: &mut Pase, _: &mut Tx, paso: isize) {
        let n = self.hallazgos.len();
        if n > 0 {
            self.hallado = (self.hallado as isize + paso).rem_euclid(n as isize) as usize;
            self.por_llevar = Some(self.fila_de(self.hallazgos[self.hallado].start));
        }
    }

    fn color(l: &Lienzo, p: Papel) -> Color {
        let oscuro = l.tk.dark;
        let de = |noche: [u8; 3], dia: [u8; 3]| {
            let [r, g, b] = if oscuro { noche } else { dia };
            Color::srgb_u8(r, g, b)
        };
        match p {
            Papel::Orden => l.tk.accent,
            Papel::Cadena => de([240, 190, 130], [132, 78, 6]),
            Papel::Numero => de([160, 176, 255], [62, 70, 190]),
            Papel::Nota => l.tk.tinta[2],
            Papel::Nombre => de([196, 164, 250], [112, 62, 184]),
            Papel::Tipo => de([126, 200, 255], [16, 94, 156]),
        }
    }

    fn fila(&self, l: &Lienzo, i: usize) -> El {
        let f = &self.filas[i];
        let dicho = &self.leido.contenido[f.letras.clone()];
        let estilo = TextStyle::new(self.cuerpo, 400.0)
            .family(Family::SystemMono)
            .lh((self.cuerpo * 1.55).round());
        let mut luces = Vec::new();
        let dentro = |r: &Range<usize>| {
            let (de, a) = (r.start.max(f.letras.start), r.end.min(f.letras.end));
            (de < a).then(|| de - f.letras.start..a - f.letras.start)
        };
        let desde = self.colores.partition_point(|c| c.0.end <= f.letras.start);
        for (r, p) in self.colores[desde..]
            .iter()
            .take_while(|c| c.0.start < f.letras.end)
        {
            if let Some(r) = dentro(r) {
                luces.push(
                    TextHighlight::new(r, Color::TRANSPARENT)
                        .color(Self::color(l, *p))
                        .pad(0.0),
                );
            }
        }
        let desde = self.hallazgos.partition_point(|h| h.end <= f.letras.start);
        for (n, h) in self.hallazgos[desde..]
            .iter()
            .take_while(|h| h.start < f.letras.end)
            .enumerate()
        {
            if let Some(r) = dentro(h) {
                let a = if desde + n == self.hallado {
                    0.65
                } else {
                    0.30
                };
                luces.push(
                    TextHighlight::new(
                        r,
                        Color {
                            a,
                            ..Color::srgb_u8(245, 190, 60)
                        },
                    )
                    .radius(3.0),
                );
            }
        }
        let ultima = self.filas.iter().rev().find_map(|f| f.numero).unwrap_or(0);
        let cifras = ultima.max(10).ilog10() as f32 + 1.0;
        let canal = (cifras * self.cuerpo * 0.62 + 6.0).round();
        let mut linea = rune::text(dicho.to_owned())
            .key(format!("linea-{i}"))
            .font(estilo)
            .color(l.tk.tinta[0])
            .selectable(true)
            .copy_breaks(0, 1)
            .text_highlights(luces);
        linea = if self.parte {
            linea.wrap_anywhere().grow(1.0).min_w(0.0)
        } else {
            linea.nowrap()
        };
        row()
            .key(format!("fila-{i}"))
            .w_full()
            .min_h(estilo.line_height)
            .gap(16.0)
            .items_start()
            .child(
                text(f.numero.map(|n| n.to_string()).unwrap_or_default())
                    .font(estilo)
                    .color(l.tk.tinta[2])
                    .align(Align::End)
                    .w(canal)
                    .a11y_hidden(),
            )
            .child(linea)
    }
}

impl Visor for Texto {
    fn pintar(&self, s: &State, l: &Lienzo, _: &Pase) -> Partes {
        let lienzo = l.clone();
        let alto = (self.cuerpo * 1.55).round();
        let lista = col()
            .key("lineas")
            .w_full()
            .growth(GrowthSpec::default())
            .selection_group(true)
            .virtual_rows(
                self.filas.len(),
                alto,
                |_: &State, i| format!("fila-{i}").into(),
                move |s: &State, i| de_abierto::<Self>(s).map_or_else(el, |v| v.fila(&lienzo, i)),
            )
            .on_visible_rows(|s: &mut State, filas| {
                crate::visor::llegar::<Self>(s, |v, _, _| {
                    v.va = filas.start.midpoint(filas.end);
                    v.hasta = filas.end;
                });
                false
            });
        let mut sala = col()
            .key(CLAVE)
            .w_full()
            .h_full()
            .px(if l.compacto { 10.0 } else { 24.0 })
            .pt(CABECERA + 16.0)
            // Que la última línea no se quede debajo de los mandos.
            .pb(if self.largo.is_some() { 96.0 } else { 28.0 });
        sala = if self.parte {
            sala.scroll(ScrollSpec::default())
        } else {
            sala.scroll_xy()
        };
        let lineas = self.filas.iter().rev().find_map(|f| f.numero).unwrap_or(0);
        let mut detalle = format!(
            "{} · {}",
            match (lineas, &self.largo) {
                (n, Some(largo)) => tf!(
                    "Líneas {} a {}",
                    crate::formato::cantidad(largo.antes + 1),
                    crate::formato::cantidad(u64::from(n))
                ),
                (1, None) => t!("1 línea").to_owned(),
                (n, None) => tf!("{} líneas", crate::formato::cantidad(u64::from(n))),
            },
            self.leido.codificacion
        );
        if self.leido.recortado {
            detalle.push_str(t!(" · solo el principio: es muy largo"));
        }
        let n = self.hallazgos.len();
        let cuantos = match n {
            0 if self.busca.que.trim().is_empty() => String::new(),
            0 => t!("No está").to_owned(),
            n => tf!("{} de {n}", self.hallado + 1),
        };
        let mut capas = Vec::new();
        capas.extend(self.busca.ver::<Self>(
            s,
            l,
            t!("Buscar en el texto"),
            cuantos,
            Some(Self::ir),
            |v| _ = v.busca.cerrar(),
        ));
        Partes {
            detalle: Some(detalle),
            acciones: vec![
                boton::<Self>(
                    l,
                    &icons::LUPA,
                    t!("Buscar (⌘F)"),
                    "buscar-texto",
                    self.busca.abierta,
                    |v, _, _, tx| v.busca.abrir(tx),
                ),
                boton::<Self>(
                    l,
                    &icons::PARTIR,
                    if self.parte {
                        t!("Dejar las líneas enteras (W)")
                    } else {
                        t!("Partir las líneas largas (W)")
                    },
                    "partir-lineas",
                    self.parte,
                    |v, _, _, _| v.parte = !v.parte,
                ),
                boton::<Self>(
                    l,
                    &icons::COPIAR,
                    t!("Copiar todo"),
                    "copiar-texto",
                    false,
                    |v, _, _, tx| tx.copy(v.leido.contenido.clone()),
                ),
            ],
            capas,
            abraza: true,
            capsula: self
                .largo
                .as_ref()
                .map(|largo| largo.capsula::<Self>(l, &self.busca.que)),
            fijos: true,
            ..Partes::de(sala.child(lista))
        }
    }

    fn tecla(&mut self, _: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        super::rodar_con_teclas(CLAVE, ev, tx)
            || match &ev.key {
                rune::Key::Text(t) if t.eq_ignore_ascii_case("w") => {
                    self.parte = !self.parte;
                    true
                }
                _ => false,
            }
    }

    fn orden(&mut self, s: &mut State, pase: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.is_command('f') {
            self.busca.abrir(tx);
        } else if ev.is_command('g') {
            self.ir(s, pase, tx, if ev.mods.shift { -1 } else { 1 });
        } else if ev.is_command('+') || ev.is_command('=') {
            self.cuerpo = (self.cuerpo + 1.0).min(32.0);
        } else if ev.is_command('-') {
            self.cuerpo = (self.cuerpo - 1.0).max(9.0);
        } else {
            return false;
        }
        true
    }

    fn escapar(&mut self) -> bool {
        self.busca.cerrar()
    }

    fn latir(&mut self, s: &mut State, _: &mut Pase, ahora: f64, tx: &mut Tx) -> bool {
        if let Some(i) = self.por_llevar.take()
            && i > 0
        {
            tx.scroll_center_in_instant(CLAVE, format!("fila-{i}"));
        }
        if !self.busca.toca(s, ahora, tx) {
            return false;
        }
        let (que, leido) = (self.busca.que.clone(), Arc::clone(&self.leido));
        avisar(s, move || {
            let mut hay = Vec::new();
            en_texto(&leido.contenido, &llanas(&que), &mut hay);
            Box::new(Buscado(que, hay))
        });
        true
    }

    fn recibir(&mut self, s: &mut State, pase: &mut Pase, noticia: Noticia) {
        let noticia = match &self.largo {
            Some(largo) => largo.recibir(s, pase, noticia),
            None => Some(noticia),
        };
        let Some(noticia) = noticia else { return };
        let noticia = match noticia.downcast::<Coloreado>() {
            Ok(c) => {
                self.colores = Arc::new(c.0);
                return;
            }
            Err(n) => n,
        };
        if let Ok(b) = noticia.downcast::<Buscado>()
            && b.0 == self.busca.que
        {
            let desde = self.filas.get(self.va).map_or(0, |f| f.letras.start);
            self.hallado = b.1.iter().position(|h| h.start >= desde).unwrap_or(0);
            self.por_llevar = b.1.get(self.hallado).map(|h| self.fila_de(h.start));
            self.hallazgos = Arc::new(b.1);
        }
    }

    fn marca(&self) -> Option<Marca> {
        // La línea de una parte no dice por dónde se iba en el archivo entero.
        if self.largo.is_some() {
            return None;
        }
        Some(Marca {
            parte: self.hasta.saturating_sub(1) as u32,
            de: self.filas.len() as u32,
            donde: self.va.to_string(),
        })
    }
}

// ——— Subtítulos

pub(super) struct DeVideo {
    suyos: Arc<Subtitulos>,
    /// Las que se ven, si se busca algo.
    vistas: Arc<Vec<u32>>,
    busca: Busca,
}

impl std::fmt::Debug for DeVideo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DeVideo({} frases)", self.suyos.frases.len())
    }
}

/// «1:02:03,4».
fn hora(milesimas: u64) -> String {
    let (s, d) = (milesimas / 1000, milesimas % 1000 / 100);
    format!("{}:{:02}:{:02},{d}", s / 3600, s / 60 % 60, s % 60)
}

impl DeVideo {
    pub fn nuevo(suyos: Subtitulos) -> Self {
        Self {
            vistas: Arc::new((0..suyos.frases.len() as u32).collect()),
            suyos: Arc::new(suyos),
            busca: Busca::default(),
        }
    }
}

impl Visor for DeVideo {
    fn pintar(&self, s: &State, l: &Lienzo, _: &Pase) -> Partes {
        let (suyos, vistas, lienzo) =
            (Arc::clone(&self.suyos), Arc::clone(&self.vistas), l.clone());
        let lista = col()
            .w_full()
            .max_w(760.0)
            .role("list")
            .label(t!("Subtítulos"))
            .growth(GrowthSpec::default())
            .selection_group(true)
            .virtual_rows(
                self.vistas.len(),
                44.0,
                |_: &State, i| format!("frase-{i}").into(),
                move |_: &State, i| {
                    let (f, l) = (&suyos.frases[vistas[i] as usize], &lienzo);
                    row()
                        .w_full()
                        .py(8.0)
                        .gap(20.0)
                        .items_start()
                        .child(
                            text(hora(f.de))
                                .font(l.k.ty.text_small)
                                .font_features([(*b"tnum", 1)])
                                .color(l.tk.tinta[1])
                                .w(76.0)
                                .mt(2.0),
                        )
                        .child(
                            rune::text(f.texto.clone())
                                .key(format!("dicho-{i}"))
                                .font(l.k.ty.body)
                                .color(l.tk.tinta[0])
                                .wrap()
                                .selectable(true)
                                .copy_breaks(0, 1)
                                .grow(1.0)
                                .min_w(0.0),
                        )
                },
            );
        let sala = col()
            .key("subtitulos")
            .w_full()
            .h_full()
            .items_center()
            .px(if l.compacto { 14.0 } else { 24.0 })
            .pt(CABECERA + 16.0)
            .pb(28.0)
            .scroll(ScrollSpec::default())
            .child(lista);
        let n = self.suyos.frases.len();
        let dura = self.suyos.frases.last().map_or(0, |f| f.a);
        let mut capas = Vec::new();
        capas.extend(self.busca.ver::<Self>(
            s,
            l,
            t!("Buscar una frase"),
            if self.busca.que.trim().is_empty() {
                String::new()
            } else {
                tf!("{} de {n}", self.vistas.len())
            },
            None,
            |v| _ = v.busca.cerrar(),
        ));
        Partes {
            detalle: Some(tf!(
                "{} · {} frases · hasta {}",
                self.suyos.formato,
                crate::formato::cantidad(n as u64),
                hora(dura)
            )),
            acciones: vec![boton::<Self>(
                l,
                &icons::LUPA,
                t!("Buscar (⌘F)"),
                "buscar-frase",
                self.busca.abierta,
                |v, _, _, tx| v.busca.abrir(tx),
            )],
            capas,
            fijos: true,
            ..Partes::de(sala)
        }
    }

    fn tecla(&mut self, _: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        super::rodar_con_teclas("subtitulos", ev, tx)
    }

    fn orden(&mut self, _: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let suya = ev.is_command('f');
        if suya {
            self.busca.abrir(tx);
        }
        suya
    }

    fn escapar(&mut self) -> bool {
        self.busca.cerrar()
    }

    fn latir(&mut self, s: &mut State, _: &mut Pase, ahora: f64, tx: &mut Tx) -> bool {
        let toca = self.busca.toca(s, ahora, tx);
        if toca {
            let que = llanas(&self.busca.que);
            let mut hay = Vec::new();
            self.vistas = Arc::new(
                (0..self.suyos.frases.len() as u32)
                    .filter(|i| {
                        hay.clear();
                        en_texto(&self.suyos.frases[*i as usize].texto, &que, &mut hay);
                        que.is_empty() || !hay.is_empty()
                    })
                    .collect(),
            );
        }
        toca
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_linea_enorme_se_parte_y_los_numeros_no_se_repiten() {
        let texto = format!("uno\n{}\n\ntres\n", "ñ".repeat(3000));
        let f = en_filas(&texto);
        let numeros: Vec<_> = f.iter().filter_map(|f| f.numero).collect();
        assert_eq!(numeros, [1, 2, 3, 4]);
        assert_eq!(f.len(), 4 + 6000 / TROZO);
        let junto: String = f.iter().map(|f| &texto[f.letras.clone()]).collect();
        assert_eq!(junto, texto.replace('\n', ""));
        assert_eq!(en_filas("").len(), 1);
    }

    #[test]
    fn el_codigo_sale_con_sus_colores() {
        let c = colorear(
            "fn mar() -> u32 {\n    // ñandú\n    let ola = \"azul\";\n    7\n}\n",
            "rust",
        );
        let hay = |p: Papel| c.iter().any(|x| x.1 == p);
        assert!(
            hay(Papel::Orden) && hay(Papel::Nota) && hay(Papel::Cadena) && hay(Papel::Numero),
            "{c:?}"
        );
        assert!(c.windows(2).all(|w| w[0].0.start <= w[1].0.start));
        assert!(colorear("hola", "no-existe").is_empty());
        assert_eq!(hora(3_723_456), "1:02:03,4");
    }
}
