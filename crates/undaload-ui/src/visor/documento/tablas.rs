//! Tablas: CSV, TSV y hojas de cálculo. Se ordena por cualquier columna y se filtra por lo que se escriba. Solo
//! se montan las casillas que se ven.

use std::cmp::Ordering;
use std::f32::consts::FRAC_PI_2;
use std::ops::Range;
use std::sync::Arc;

use crate::idioma::text;
use rune::{
    Align, Drag, El, GrowthSpec, Key, KeyEvent, Live, Phase, ScrollSpec, Tx, col, el, icon, row,
};
use undaload_engines::store::Marca;
use undaload_engines::taller::lectura::{Hoja, Tabla, numero};

use super::barra::Busca;
use super::largo::Largo;
use super::libro::{llana, llanas};
use super::piezas::boton;
use crate::icons;
use crate::state::State;
use crate::visor::{Noticia, Partes, Pase, Visor, avisar, con, de_abierto, llegar, sin_despertar};
use crate::vista::{CABECERA, Lienzo};

const ALTO: f32 = 30.0;
const CLAVE: &str = "tabla";
const MARGEN: f32 = 12.0;
/// En cuánto se apaga la columna que no cabe.
const FUNDIDO: f32 = 40.0;
/// Alto de la casilla abierta; si trae más, se desplaza.
const CASILLA: f32 = 64.0;
/// Ancho de una columna, si las demás necesitan el sitio.
const ANCHOS: std::ops::RangeInclusive<f32> = 56.0..=320.0;

pub(super) struct Tablas {
    hojas: Arc<Vec<Hoja>>,
    va: usize,
    /// Lo que mide cada columna, y lo que mediría con todo su texto.
    anchos: Vec<[f32; 2]>,
    /// Dónde empieza cada columna, y dónde acaba la última.
    sitios: Arc<Vec<f32>>,
    /// Las que son números se arriman a la derecha.
    numeros: Vec<bool>,
    /// Qué filas se ven y en qué orden.
    vistas: Arc<Vec<u32>>,
    /// Por qué columna, y si va de mayor a menor.
    orden: Option<(usize, bool)>,
    busca: Busca,
    /// Lo que se ha ido hacia la derecha, para que la cabecera vaya con las filas.
    corre: Live<[f32; 2]>,
    /// Si quedan columnas por la izquierda y por la derecha: por ahí se apagan los rótulos.
    quedan: [bool; 2],
    /// Las columnas que se ven.
    columnas: Range<usize>,
    /// La casilla abierta: su fila y su columna.
    casilla: Option<(u32, usize)>,
    ancho: f32,
    pedido: u64,
    /// Es una parte de algo más largo.
    largo: Option<Largo>,
}

impl std::fmt::Debug for Tablas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Tablas({} hojas)", self.hojas.len())
    }
}

struct Ordenadas(u64, Vec<u32>);

/// «A», «B»… «AA»: el nombre de una columna que no lo trae.
fn letra(mut n: usize) -> String {
    let mut sale = Vec::new();
    loop {
        sale.push(b'A' + (n % 26) as u8);
        n = match n / 26 {
            0 => break,
            n => n - 1,
        };
    }
    sale.reverse();
    String::from_utf8_lossy(&sale).into_owned()
}

fn casilla(t: &Tabla, fila: u32, columna: usize) -> &str {
    t.filas
        .get(fila as usize)
        .and_then(|f| f.get(columna))
        .map_or("", String::as_str)
}

/// Lo que mide cada columna por lo que trae, lo que mediría con todo su texto y si es de números.
fn medir(t: &Tabla) -> (Vec<[f32; 2]>, Vec<bool>) {
    /// Con más letras, una casilla se lee mejor abierta.
    const LETRAS: usize = 120;
    let n = t.columnas as usize;
    let mut anchos = vec![[*ANCHOS.start(); 2]; n];
    let (mut con_numero, mut llenas) = (vec![0_u32; n], vec![0_u32; n]);
    let mirar = |i: usize, dicho: &str, anchos: &mut Vec<[f32; 2]>| {
        let letras = dicho.lines().next().unwrap_or("").chars();
        let mide = letras.take(LETRAS).count() as f32 * 7.4 + 26.0;
        let [suyo, entera] = anchos[i];
        anchos[i] = [suyo.max(mide.min(*ANCHOS.end())), entera.max(mide)];
    };
    for (i, c) in t.cabecera.iter().enumerate().take(n) {
        mirar(i, c, &mut anchos);
        anchos[i] = anchos[i].map(|a| a + 14.0);
    }
    for fila in t.filas.iter().take(300) {
        for (i, c) in fila.iter().enumerate() {
            mirar(i, c, &mut anchos);
            if !c.trim().is_empty() {
                llenas[i] += 1;
                con_numero[i] += u32::from(numero(c).is_some());
            }
        }
    }
    let numeros = (0..n)
        .map(|i| llenas[i] > 0 && con_numero[i] * 10 >= llenas[i] * 9)
        .collect();
    (anchos, numeros)
}

/// Dónde empieza cada columna en `ancho`. Lo que sobra es para las que se quedan cortas, a cada una en proporción a lo
/// que le falta.
fn repartir(anchos: &[[f32; 2]], ancho: f32) -> Vec<f32> {
    let sobra = (ancho - anchos.iter().map(|a| a[0]).sum::<f32>()).max(0.0);
    let falta: f32 = anchos.iter().map(|[suyo, entera]| entera - suyo).sum();
    let parte = if falta > 0.0 {
        (sobra / falta).min(1.0)
    } else {
        0.0
    };
    let mut va = 0.0;
    let mut sitios = vec![va];
    for [suyo, entera] in anchos {
        va += suyo + (entera - suyo) * parte;
        sitios.push(va);
    }
    sitios
}

/// Los números, por lo que valen; los textos, sin tildes ni mayúsculas; lo vacío, siempre al final.
fn comparar(a: &str, b: &str) -> Ordering {
    match (numero(a), numero(b)) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.chars().map(llana).cmp(b.chars().map(llana)),
    }
}

fn ordenar(t: &Tabla, que: &str, orden: Option<(usize, bool)>) -> Vec<u32> {
    let que: String = llanas(que).into_iter().collect();
    let mut filas: Vec<u32> = (0..t.filas.len() as u32)
        .filter(|i| {
            que.is_empty()
                || t.filas[*i as usize]
                    .iter()
                    .any(|c| c.chars().map(llana).collect::<String>().contains(&que))
        })
        .collect();
    if let Some((columna, al_reves)) = orden {
        filas.sort_by(|a, b| {
            let (a, b) = (
                casilla(t, *a, columna).trim(),
                casilla(t, *b, columna).trim(),
            );
            match (a.is_empty(), b.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) if al_reves => comparar(b, a),
                (false, false) => comparar(a, b),
            }
        });
    }
    filas
}

impl Tablas {
    pub fn nuevas(hojas: Vec<Hoja>) -> Self {
        let mut t = Self {
            hojas: Arc::new(hojas),
            va: 0,
            anchos: Vec::new(),
            sitios: Arc::default(),
            numeros: Vec::new(),
            vistas: Arc::default(),
            orden: None,
            busca: Busca::default(),
            corre: Live::new([0.0; 2]),
            quedan: [false; 2],
            columnas: 0..0,
            casilla: None,
            ancho: 1200.0,
            pedido: 0,
            largo: None,
        };
        t.abrir(0);
        t
    }

    /// Es una parte de una tabla que no cabe de una vez.
    pub fn parte_de(mut self, largo: Largo, buscando: bool) -> Self {
        if buscando {
            self.busca = Busca::seguida();
        }
        self.largo = Some(largo);
        self
    }

    fn tabla(&self) -> &Tabla {
        &self.hojas[self.va].tabla
    }

    fn abrir(&mut self, cual: usize) {
        self.va = cual;
        (self.anchos, self.numeros) = medir(self.tabla());
        self.acomodar();
        self.orden = None;
        self.casilla = None;
        self.busca = Busca {
            abierta: self.busca.abierta,
            ..Busca::default()
        };
        self.vistas = Arc::new((0..self.tabla().filas.len() as u32).collect());
        self.corre.set([0.0; 2]);
        self.columnas = 0..0;
        self.desplazar(0.0);
    }

    /// Reparte las columnas en el ancho que hay.
    fn acomodar(&mut self) {
        self.sitios = Arc::new(repartir(&self.anchos, self.ancho - 2.0 * MARGEN));
    }

    /// Lo que ocupa una fila: aunque sus columnas acaben antes, llega hasta el borde, como la raya de la cabecera.
    fn largo_de_fila(&self) -> f32 {
        self.sitios[self.sitios.len() - 1].max(self.ancho - 2.0 * MARGEN)
    }

    /// Qué columnas se ven y por qué lado quedan más. Dice si cambia algo.
    fn desplazar(&mut self, x: f32) -> bool {
        let de = self.sitios.partition_point(|s| *s <= x).saturating_sub(1);
        let a = self
            .sitios
            .partition_point(|s| *s < x + self.ancho)
            .min(self.sitios.len() - 1);
        // De dos en dos, para no volver a montar a cada paso.
        let nuevas = de.saturating_sub(2)..(a + 2).min(self.sitios.len() - 1);
        let todo = self.sitios[self.sitios.len() - 1] + 2.0 * MARGEN;
        let quedan = [x > 1.0, x + self.ancho < todo - 1.0];
        let cambia = nuevas != self.columnas || quedan != self.quedan;
        (self.columnas, self.quedan) = (nuevas, quedan);
        cambia
    }

    fn reordenar(&mut self, s: &mut State) {
        self.pedido += 1;
        let (n, hojas, va) = (self.pedido, Arc::clone(&self.hojas), self.va);
        let (que, orden) = (self.busca.que.clone(), self.orden);
        avisar(s, move || {
            Box::new(Ordenadas(n, ordenar(&hojas[va].tabla, &que, orden)))
        });
    }

    fn ordenar_por(&mut self, s: &mut State, columna: usize) {
        self.orden = match self.orden {
            Some((c, false)) if c == columna => Some((c, true)),
            Some((c, true)) if c == columna => None,
            _ => Some((columna, false)),
        };
        self.reordenar(s);
    }

    /// Ordena en el acto, para las escenas.
    pub fn ya_ordenada(mut self, columna: usize) -> Self {
        self.orden = Some((columna, true));
        self.vistas = Arc::new(ordenar(self.tabla(), "", self.orden));
        self.casilla = self.vistas.get(2).map(|f| (*f, columna));
        self
    }

    fn cabecera(&self, l: &Lienzo) -> El {
        let t = self.tabla();
        let mut fila = el()
            .w(self.largo_de_fila())
            .h(ALTO)
            .live_offset(&self.corre)
            .role("row");
        for i in self.columnas.clone() {
            let ancho = self.sitios[i + 1] - self.sitios[i];
            let nombre = t
                .cabecera
                .get(i)
                .filter(|n| !n.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| letra(i));
            let puesto = self.orden.filter(|o| o.0 == i).map(|o| o.1);
            let mut suya = row()
                .key(format!("columna-{i}"))
                .absolute(self.sitios[i], 0.0)
                .w(ancho)
                .h(ALTO)
                .px(10.0)
                .gap(4.0)
                .items_center()
                .role("columnheader")
                .label(crate::idioma::dicho(nombre.clone()))
                .sorted(puesto.map(|al_reves| !al_reves))
                .hover_fill(l.tk.fill[1])
                .focusable(true)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    con::<Self>(s, tx, |v, s, _, _| v.ordenar_por(s, i));
                });
            if self.numeros[i] {
                suya = suya.justify_end();
            }
            suya = suya.child(
                rune::text(nombre)
                    .font(l.k.ty.ui_medium)
                    .color(l.tk.tinta[0])
                    .truncate()
                    .shrink(),
            );
            if let Some(al_reves) = puesto {
                suya = suya.child(
                    icon(&icons::DESPLEGAR, 12.0)
                        .color(l.tk.accent)
                        .rotate(if al_reves { FRAC_PI_2 } else { -FRAC_PI_2 }),
                );
            }
            fila = fila.child(suya);
        }
        fila
    }

    fn fila(&self, l: &Lienzo, i: usize) -> El {
        let (t, cual) = (self.tabla(), self.vistas[i]);
        let mut fila = el()
            .w(self.largo_de_fila())
            .h(ALTO)
            .role("row")
            .row_index(i + 2);
        if i % 2 == 1 {
            fila = fila.fill(l.tk.fill[0]);
        }
        for c in self.columnas.clone() {
            let dicho = casilla(t, cual, c);
            let abierta = self.casilla == Some((cual, c));
            if dicho.is_empty() && !abierta {
                continue;
            }
            let ancho = self.sitios[c + 1] - self.sitios[c];
            let corto: String = dicho
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(120)
                .collect();
            let mut suya = row()
                .key(format!("casilla-{c}"))
                .absolute(self.sitios[c], 0.0)
                .w(ancho)
                .h(ALTO)
                .px(10.0)
                .items_center()
                .role("cell")
                .label(crate::idioma::dicho(corto.clone()))
                // Con el teclado se va de una a otra con las flechas: no es un botón más de la vuelta del tabulador.
                .on_drag(move |s: &mut State, d: &mut Drag, tx: &mut Tx| {
                    // Al soltar: quien se equivoca aún puede irse a otro lado antes.
                    let quieto = d.dx.hypot(d.dy) <= 4.0 && !d.cancelled();
                    if d.phase == Phase::Up && quieto {
                        con::<Self>(s, tx, |v, _, _, _| {
                            v.casilla = (v.casilla != Some((cual, c))).then_some((cual, c));
                        });
                    }
                })
                .child(
                    rune::text(corto)
                        .font(l.k.ty.ui)
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[0])
                        .align(if self.numeros[c] {
                            Align::End
                        } else {
                            Align::Start
                        })
                        .truncate()
                        .w_full(),
                );
            if abierta {
                suya = suya.border(1.5, l.tk.accent).radius(4.0);
            }
            fila = fila.child(suya);
        }
        fila
    }
}

impl Visor for Tablas {
    fn pintar(&self, s: &State, l: &Lienzo, _: &Pase) -> Partes {
        let t = self.tabla();
        let ancho = self.largo_de_fila();
        let lienzo = l.clone();
        let lista = col()
            .key(format!("hoja-{}", self.va))
            .w(ancho)
            .growth(GrowthSpec::default())
            .virtual_rows(
                self.vistas.len(),
                ALTO,
                |s: &State, i| {
                    let fila = de_abierto::<Self>(s).and_then(|v| v.vistas.get(i).copied());
                    format!("fila-{}", fila.unwrap_or(0)).into()
                },
                move |s: &State, i| match de_abierto::<Self>(s) {
                    Some(v) if i < v.vistas.len() => v.fila(&lienzo, i),
                    _ => el(),
                },
            )
            .virtual_row_heights(|_: &State, _| ALTO);
        let corre = self.corre.clone();
        let arriba = CABECERA + 12.0;
        // Una columna que no cabe se apaga: cortada a cuchillo parece un rótulo mal escrito.
        let se_apaga = |queda: bool| {
            if queda {
                FUNDIDO / self.ancho.max(FUNDIDO)
            } else {
                0.0
            }
        };
        let sala = el()
            .key("sala-tabla")
            .w_full()
            .h_full()
            .on_layout_tx(|s: &mut State, [_, _, ancho, _]: [f32; 4], tx: &mut Tx| {
                sin_despertar::<Self>(s, tx, |v, _, _, _| {
                    if v.ancho.to_bits() != ancho.to_bits() {
                        v.ancho = ancho;
                        v.acomodar();
                    }
                    v.desplazar(-v.corre.get()[0]);
                });
            })
            .child(
                el().key("cabecera-tabla")
                    .absolute(0.0, arriba)
                    .w_full()
                    .h(ALTO)
                    .clip_rounded(0.0)
                    .border_sides([0.0, 0.0, 1.0, 0.0], l.tk.line[1])
                    .child(
                        el().w_full()
                            .h(ALTO)
                            .px(MARGEN)
                            .mask_fade_x(se_apaga(self.quedan[0]), se_apaga(self.quedan[1]))
                            .child(self.cabecera(l)),
                    ),
            )
            .child(
                col()
                    .key(CLAVE)
                    .pin(Some(0.0), Some(arriba + ALTO), Some(0.0), Some(self.tapa()))
                    .px(MARGEN)
                    .pb(24.0)
                    .scroll_xy()
                    .scroll_edge_fade(FUNDIDO)
                    .role("table")
                    .on_scroll_offset(move |pos| {
                        corre.set([-pos.offset[0], 0.0]);
                    })
                    .on_scroll_offset_state(|s: &mut State, pos, tx: &mut Tx| {
                        let mut cambia = false;
                        sin_despertar::<Self>(s, tx, |v, _, _, _| {
                            cambia = v.desplazar(pos.offset[0]);
                        });
                        if !cambia {
                            tx.live_only();
                        }
                    })
                    .child(lista),
            );
        let (n, todas) = (self.vistas.len(), t.filas.len());
        let filas = |n: usize| match n {
            1 => t!("1 fila").to_owned(),
            n => tf!("{} filas", crate::formato::cantidad(n as u64)),
        };
        let mut detalle = if n == todas {
            tf!("{} · {} columnas", filas(n), t.columnas)
        } else {
            tf!("{} de {}", crate::formato::cantidad(n as u64), filas(todas))
        };
        if t.recortada && self.largo.is_none() {
            detalle.push_str(t!(" · trae más de lo que se enseña"));
        }
        if t.faltan {
            detalle.push_str(t!(" · falta algo: el archivo está dañado"));
        }
        let mut capas = Vec::new();
        capas.extend(self.busca.ver::<Self>(
            s,
            l,
            t!("Solo las filas que tengan…"),
            if self.busca.que.trim().is_empty() {
                String::new()
            } else {
                filas(n)
            },
            None,
            |v| _ = v.busca.cerrar(),
        ));
        let al_pie = self.al_pie(&l.en_vidrio());
        Partes {
            detalle: Some(detalle),
            acciones: vec![boton::<Self>(
                l,
                &icons::LUPA,
                t!("Filtrar (⌘F)"),
                "filtrar-tabla",
                self.busca.abierta,
                |v, _, _, tx| v.busca.abrir(tx),
            )],
            // Con una casilla abierta, manda lo que pone en ella.
            // Con solo sus partes, mide lo que lleva.
            abraza: al_pie.is_none(),
            capsula: al_pie.or_else(|| {
                let largo = self.largo.as_ref()?;
                Some(largo.capsula::<Self>(l, &self.busca.que))
            }),
            capas,
            fijos: true,
            ..Partes::de(sala)
        }
    }

    fn tecla(&mut self, _: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let (filas, columnas): (isize, isize) = match &ev.key {
            Key::Down => (1, 0),
            Key::Up => (-1, 0),
            Key::Right => (0, 1),
            Key::Left => (0, -1),
            _ => return super::rodar_con_teclas(CLAVE, ev, tx),
        };
        self.mover(tx, filas, columnas);
        true
    }

    fn orden(&mut self, _: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.is_command('f') {
            self.busca.abrir(tx);
        } else if ev.is_command('c')
            && let Some((f, c)) = self.casilla
        {
            tx.copy(casilla(self.tabla(), f, c).to_owned());
        } else {
            return false;
        }
        true
    }

    fn escapar(&mut self) -> bool {
        self.casilla.take().is_some() || self.busca.cerrar()
    }

    fn latir(&mut self, s: &mut State, _: &mut Pase, ahora: f64, tx: &mut Tx) -> bool {
        let toca = self.busca.toca(s, ahora, tx);
        if toca {
            self.reordenar(s);
        }
        toca
    }

    fn recibir(&mut self, s: &mut State, pase: &mut Pase, noticia: Noticia) {
        let noticia = match &self.largo {
            Some(largo) => largo.recibir(s, pase, noticia),
            None => Some(noticia),
        };
        let Some(noticia) = noticia else { return };
        if let Ok(o) = noticia.downcast::<Ordenadas>()
            && o.0 == self.pedido
        {
            self.vistas = Arc::new(o.1);
        }
    }

    fn marca(&self) -> Option<Marca> {
        None
    }
}

impl Tablas {
    /// Pasa a la casilla de al lado y la deja a la vista. Sin ninguna abierta, la primera.
    fn mover(&mut self, tx: &mut Tx, filas: isize, columnas: isize) {
        let (hay, anchas) = (self.vistas.len(), self.sitios.len() - 1);
        if hay == 0 || anchas == 0 {
            return;
        }
        let donde = self
            .casilla
            .and_then(|(f, c)| Some((self.vistas.iter().position(|v| *v == f)?, c)));
        let (i, c) = donde.map_or((0, 0), |(i, c)| {
            (
                i.saturating_add_signed(filas).min(hay - 1),
                c.saturating_add_signed(columnas).min(anchas - 1),
            )
        });
        self.casilla = Some((self.vistas[i], c));
        let [de, a] = [self.sitios[c], self.sitios[c + 1]];
        let arriba = i as f32 * ALTO;
        tx.read_scroll_offset(CLAVE, move |_: &mut State, pos, tx: &mut Tx| {
            let Some(pos) = pos else { return };
            // Lo justo para que se vea entera.
            let cabe = |va: f32, desde: f32, hasta: f32, hueco: f32| {
                va.min(desde).max((hasta - hueco).min(desde))
            };
            let x = cabe(pos.offset[0], de, a + 24.0, pos.viewport[0]);
            let y = cabe(pos.offset[1], arriba, arriba + ALTO, pos.viewport[1]);
            tx.scroll_to_instant(CLAVE, x, y);
        });
    }

    /// Lo que ocupa abajo la cápsula: las filas acaban encima y ninguna queda debajo.
    fn tapa(&self) -> f32 {
        // El aire de fuera y el de dentro.
        const AIRE: f32 = 48.0;
        match (
            self.casilla.is_some(),
            self.hojas.len() > 1 || self.largo.is_some(),
        ) {
            (false, false) => 0.0,
            (false, true) => AIRE + 28.0,
            (true, false) => AIRE + CASILLA,
            (true, true) => AIRE + CASILLA + 8.0 + 28.0,
        }
    }

    /// Abajo, la casilla abierta entera y, si hay varias hojas, con qué pasar de una a otra.
    fn al_pie(&self, l: &Lienzo) -> Option<El> {
        let mut pie = col().w_full().gap(8.0);
        if let Some((f, c)) = self.casilla {
            let dicho = casilla(self.tabla(), f, c).to_owned();
            pie = pie.child(
                row()
                    .w_full()
                    .gap(12.0)
                    .items_start()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .max_h(CASILLA)
                            .scroll(ScrollSpec::default())
                            .child(
                                text(if dicho.is_empty() {
                                    t!("Vacía").to_owned()
                                } else {
                                    dicho
                                })
                                .font(l.k.ty.ui)
                                .color(l.tk.tinta[0])
                                .wrap_anywhere()
                                .selectable(true)
                                .live_region(rune::LiveRegion::Polite),
                            ),
                    )
                    .child(boton::<Self>(
                        l,
                        &icons::COPIAR,
                        t!("Copiar la casilla (⌘C)"),
                        "copiar-casilla",
                        false,
                        |v, _, _, tx| {
                            if let Some((f, c)) = v.casilla {
                                tx.copy(casilla(v.tabla(), f, c).to_owned());
                            }
                        },
                    )),
            );
        }
        if self.hojas.len() > 1 {
            let mut hojas = row().gap(4.0).role("tablist");
            for (i, h) in self.hojas.iter().enumerate() {
                let puesta = i == self.va;
                hojas = hojas.child(
                    row()
                        .key(format!("pestana-{i}"))
                        .h(28.0)
                        .px(12.0)
                        .items_center()
                        .radius(l.tk.r_ctl)
                        .fill(if puesta {
                            l.tk.fill[2]
                        } else {
                            rune::Color::TRANSPARENT
                        })
                        .hover_fill(l.tk.fill[1])
                        .role("tab")
                        .a11y_selected(puesta)
                        .label(crate::idioma::dicho(h.nombre.clone()))
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            llegar::<Self>(s, |v, _, _| v.abrir(i));
                            tx.scroll_to_instant(CLAVE, 0.0, 0.0);
                        })
                        .child(
                            rune::text(h.nombre.clone())
                                .font(if puesta { l.k.ty.ui_medium } else { l.k.ty.ui })
                                .color(l.tk.tinta[0]),
                        ),
                );
            }
            pie = pie.child(row().w_full().scroll_x().child(hojas));
        } else {
            self.casilla?;
        }
        Some(pie)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn con_las_flechas_se_va_de_casilla_en_casilla_sin_salirse() {
        let mut t = Tablas::nuevas(vec![Hoja {
            nombre: String::new(),
            tabla: Tabla {
                cabecera: vec!["a".into(), "b".into()],
                filas: vec![vec!["1".into(), "2".into()], vec!["3".into(), "4".into()]],
                columnas: 2,
                recortada: false,
                faltan: false,
            },
        }]);
        let mut tx = Tx::default();
        let mut ir = |f, c| {
            t.mover(&mut tx, f, c);
            t.casilla
        };
        assert_eq!(ir(1, 0), Some((0, 0)), "la primera");
        assert_eq!(ir(-1, 0), Some((0, 0)));
        assert_eq!(ir(0, 1), Some((0, 1)));
        assert_eq!(ir(1, 0), Some((1, 1)));
        assert_eq!(ir(1, 1), Some((1, 1)));
    }

    #[test]
    fn se_ordena_por_lo_que_vale_y_se_filtra_sin_tildes() {
        let f = |c: &[&str]| c.iter().map(|c| (*c).to_owned()).collect::<Vec<_>>();
        let t = Tabla {
            cabecera: f(&["puerto", "metros"]),
            filas: vec![
                f(&["Muros", "10"]),
                f(&["Ártabro", "9,5"]),
                f(&["Noia"]),
                f(&["camariñas", "-2"]),
            ],
            columnas: 2,
            recortada: false,
            faltan: false,
        };
        assert_eq!(ordenar(&t, "", Some((1, false))), [3, 1, 0, 2]);
        assert_eq!(
            ordenar(&t, "", Some((1, true))),
            [0, 1, 3, 2],
            "lo vacío, al final"
        );
        assert_eq!(ordenar(&t, "", Some((0, false))), [1, 3, 0, 2]);
        assert_eq!(ordenar(&t, "ARTA", None), [1]);
        let (anchos, numeros) = medir(&t);
        assert_eq!(numeros, [false, true]);
        assert!(
            anchos
                .iter()
                .all(|[a, _]| ANCHOS.contains(&(a - 14.0).max(*ANCHOS.start())))
        );
        // Lo que sobra es para la que se queda corta, y ninguna mide más que su texto.
        let columnas = [[100.0, 100.0], [320.0, 520.0], [320.0, 420.0]];
        assert_eq!(repartir(&columnas, 500.0), [0.0, 100.0, 420.0, 740.0]);
        assert_eq!(repartir(&columnas, 890.0), [0.0, 100.0, 520.0, 890.0]);
        assert_eq!(repartir(&columnas, 5000.0), [0.0, 100.0, 620.0, 1040.0]);
        assert_eq!(
            (letra(0), letra(25), letra(26), letra(701), letra(702)),
            (
                "A".into(),
                "Z".into(),
                "AA".into(),
                "ZZ".into(),
                "AAA".into()
            )
        );
    }
}
