//! Un JSON desplegado en líneas, que se pliega por cualquier sitio.

use std::collections::HashSet;
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

use rune::text::TextHighlight;
use rune::tok::{Family, TextStyle};
use rune::{Color, El, GrowthSpec, Key, KeyEvent, ScrollSpec, Span, Tx, col, el, icon, rich, row};
use undaload_engines::store::Marca;
use undaload_engines::taller::lectura::{Json, Nudo, Valor};

use super::barra::Busca;
use super::libro::{en_texto, llanas};
use super::piezas::boton;
use crate::icons;
use crate::state::State;
use crate::visor::{Partes, Pase, Visor, con, de_abierto};
use crate::vista::{CABECERA, Lienzo};

const ALTO: f32 = 24.0;
const CLAVE: &str = "arbol-json";
/// Con más líneas, lo hondo empieza plegado.
const DESPLEGADO: usize = 400;
/// Letras de un texto que se enseñan en su línea.
const CORTO: usize = 300;

pub(super) struct Arbol {
    json: Arc<Json>,
    de_quien: Vec<(u32, u32)>,
    plegados: HashSet<u32>,
    /// Las líneas que se ven.
    vistas: Arc<Vec<u32>>,
    /// Cuántas quedan con todo plegado.
    lo_menos: usize,
    elegido: usize,
    busca: Busca,
    hallazgos: Vec<u32>,
    hallado: usize,
    por_llevar: Option<usize>,
}

impl std::fmt::Debug for Arbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Arbol({} líneas)", self.json.nudos.len())
    }
}

fn lo_que_se_ve(json: &Json, plegados: &HashSet<u32>) -> Vec<u32> {
    let mut hay = Vec::new();
    let mut i = 0;
    while let Some(n) = json.nudos.get(i) {
        hay.push(i as u32);
        i += 1;
        if plegados.contains(&(i as u32 - 1)) {
            i += n.debajo as usize;
        }
    }
    hay
}

/// De quién cuelga cada línea y qué puesto tiene entre las suyas. La primera, de ella misma.
fn parentesco(json: &Json) -> Vec<(u32, u32)> {
    let mut suyos: Vec<(u32, u32)> = Vec::with_capacity(json.nudos.len());
    // Los que siguen abiertos, con cuántas llevan.
    let mut abiertos: Vec<(u32, u16, u32)> = Vec::new();
    for (i, n) in json.nudos.iter().enumerate() {
        while abiertos.last().is_some_and(|a| a.1 >= n.hondo) {
            abiertos.pop();
        }
        suyos.push(match abiertos.last_mut() {
            Some(padre) => {
                padre.2 += 1;
                (padre.0, padre.2 - 1)
            }
            None => (i as u32, 0),
        });
        abiertos.push((i as u32, n.hondo, 0));
    }
    suyos
}

/// «datos.puertos[2].nombre».
fn ruta(json: &Json, de_quien: &[(u32, u32)], cual: usize) -> String {
    let mut partes = Vec::new();
    let mut hijo = cual;
    while de_quien[hijo].0 as usize != hijo {
        partes.push(match &json.nudos[hijo].clave {
            Some(c) if c.chars().all(|c| c.is_alphanumeric() || c == '_') && !c.is_empty() => {
                format!(".{c}")
            }
            Some(c) => format!("[{c:?}]"),
            None => format!("[{}]", de_quien[hijo].1),
        });
        hijo = de_quien[hijo].0 as usize;
    }
    let junta: String = partes.into_iter().rev().collect();
    junta.trim_start_matches('.').to_owned()
}

/// Lo que vale, como texto.
fn dicho(n: &Nudo) -> String {
    match &n.valor {
        Valor::Texto(t) => t.clone(),
        Valor::Numero(t) => t.clone(),
        Valor::Logico(si) => si.to_string(),
        Valor::Nulo => "null".to_owned(),
        Valor::Lista(1) => t!("1 cosa").to_owned(),
        Valor::Lista(n) => tf!("{n} cosas"),
        Valor::Objeto(1) => t!("1 campo").to_owned(),
        Valor::Objeto(n) => tf!("{n} campos"),
    }
}

impl Arbol {
    pub fn nuevo(json: Json) -> Self {
        let hondo_desde = if json.nudos.len() > DESPLEGADO {
            2
        } else {
            u16::MAX
        };
        let plegados = json
            .nudos
            .iter()
            .enumerate()
            .filter(|(_, n)| n.debajo > 0 && n.hondo >= hondo_desde)
            .map(|(i, _)| i as u32)
            .collect();
        Self {
            vistas: Arc::new(lo_que_se_ve(&json, &plegados)),
            de_quien: parentesco(&json),
            // La primera, y lo que cuelga de ella.
            lo_menos: json.nudos.iter().filter(|n| n.hondo < 2).count(),
            json: Arc::new(json),
            plegados,
            elegido: 0,
            busca: Busca::default(),
            hallazgos: Vec::new(),
            hallado: 0,
            por_llevar: None,
        }
    }

    fn replegar(&mut self) {
        let suyo = self.vistas.get(self.elegido).copied();
        self.vistas = Arc::new(lo_que_se_ve(&self.json, &self.plegados));
        if let Some(suyo) = suyo {
            self.elegido = self
                .vistas
                .partition_point(|v| *v < suyo)
                .min(self.vistas.len() - 1);
        }
    }

    fn alternar(&mut self, linea: usize) {
        self.elegido = linea;
        let Some(cual) = self.vistas.get(linea).copied() else {
            return;
        };
        if self.json.nudos[cual as usize].debajo > 0 {
            if !self.plegados.remove(&cual) {
                self.plegados.insert(cual);
            }
            self.replegar();
        }
    }

    fn todo(&mut self, abrir: bool) {
        self.plegados = if abrir {
            HashSet::new()
        } else {
            self.json
                .nudos
                .iter()
                .enumerate()
                .filter(|(_, n)| n.debajo > 0 && n.hondo > 0)
                .map(|(i, _)| i as u32)
                .collect()
        };
        self.replegar();
    }

    fn ir(&mut self, _: &mut State, _: &mut Pase, _: &mut Tx, paso: isize) {
        let n = self.hallazgos.len();
        if n == 0 {
            return;
        }
        self.hallado = (self.hallado as isize + paso).rem_euclid(n as isize) as usize;
        self.ensenar(self.hallazgos[self.hallado]);
    }

    /// Despliega lo que haga falta para que se vea una línea.
    fn ensenar(&mut self, cual: u32) {
        let mut hondo = self.json.nudos[cual as usize].hondo;
        for p in (0..cual).rev() {
            let n = &self.json.nudos[p as usize];
            if n.hondo < hondo {
                self.plegados.remove(&p);
                hondo = n.hondo;
            }
            if hondo == 0 {
                break;
            }
        }
        self.replegar();
        self.elegido = self.vistas.partition_point(|v| *v < cual);
        self.por_llevar = Some(self.elegido);
    }

    fn linea(&self, l: &Lienzo, i: usize) -> El {
        let cual = self.vistas[i];
        let n = &self.json.nudos[cual as usize];
        let plegado = self.plegados.contains(&cual);
        let estilo = TextStyle::new(12.5, 400.0)
            .family(Family::SystemMono)
            .lh(ALTO);
        let mut todo = String::new();
        let mut tramos = Vec::new();
        let mut pintar = |dicho: &str, color: Color, todo: &mut String| {
            let mut s = Span::new(todo.len(), todo.len() + dicho.len());
            s.color = Some(color);
            tramos.push(s);
            todo.push_str(dicho);
        };
        if let Some(c) = &n.clave {
            pintar(c, l.tk.accent, &mut todo);
            pintar(": ", l.tk.tinta[2], &mut todo);
        }
        let de = |noche: [u8; 3], dia: [u8; 3]| {
            let [r, g, b] = if l.tk.dark { noche } else { dia };
            Color::srgb_u8(r, g, b)
        };
        let valor = dicho(n);
        let mut corto: String = valor
            .replace(['\n', '\r', '\t'], " ")
            .chars()
            .take(CORTO)
            .collect();
        if valor.chars().count() > CORTO {
            corto.push('…');
        }
        let (valor, color) = match &n.valor {
            Valor::Texto(_) => (format!("\"{corto}\""), de([240, 190, 130], [132, 78, 6])),
            Valor::Numero(_) => (corto, de([160, 176, 255], [62, 70, 190])),
            Valor::Logico(_) | Valor::Nulo => (corto, de([196, 164, 250], [112, 62, 184])),
            Valor::Lista(_) => (format!("[ {corto} ]"), l.tk.tinta[1]),
            Valor::Objeto(_) => (format!("{{ {corto} }}"), l.tk.tinta[1]),
        };
        pintar(&valor, color, &mut todo);
        let mut luces = Vec::new();
        if !self.busca.que.trim().is_empty() {
            let mut hay = Vec::new();
            en_texto(&todo, &llanas(&self.busca.que), &mut hay);
            luces.extend(hay.into_iter().map(|r| {
                let este = self.hallazgos.get(self.hallado) == Some(&cual);
                let a = if este { 0.6 } else { 0.28 };
                TextHighlight::new(
                    r,
                    Color {
                        a,
                        ..Color::srgb_u8(245, 190, 60)
                    },
                )
                .radius(3.0)
            }));
        }
        let mut fila = row()
            .key(format!("nudo-{cual}"))
            .w_full()
            .h(ALTO)
            .pl(8.0 + f32::from(n.hondo.min(40)) * 16.0)
            .pr(10.0)
            .gap(4.0)
            .items_center()
            .radius(5.0)
            .role("treeitem")
            .level(u32::from(n.hondo) + 1)
            // Dos líneas pueden decir lo mismo: el sitio las distingue.
            .label(crate::idioma::dicho(
                match ruta(&self.json, &self.de_quien, cual as usize) {
                    r if r.is_empty() => todo.clone(),
                    r => format!("{todo}, {r}"),
                },
            ))
            .hover_fill(l.tk.fill[1]);
        fila = fila
            .focusable(true)
            .on_focus_change(move |s: &mut State, llega, tx: &mut Tx| {
                if llega {
                    crate::visor::sin_despertar::<Self>(s, tx, |v, _, _, _| v.elegido = i);
                }
            })
            .on_press(move |s: &mut State, tx: &mut Tx| {
                let con_teclado = tx.focus_visible();
                con::<Self>(s, tx, |v, _, _, tx| {
                    v.alternar(i);
                    // Un valor suelto no se abre: con Intro se copia; con el ratón, solo se elige.
                    let nudo = &v.json.nudos[cual as usize];
                    if nudo.debajo == 0 && con_teclado {
                        tx.copy(dicho(nudo));
                    }
                });
            });
        if n.debajo > 0 {
            fila = fila.expanded(!plegado);
        }
        if self.elegido == i {
            fila = fila.fill(l.tk.fill[2]);
        }
        fila.child(row().w(14.0).children((n.debajo > 0).then(|| {
            icon(&icons::DESPLEGAR, 12.0)
                .color(l.tk.tinta[1])
                .rotate(if plegado { 0.0 } else { FRAC_PI_2 })
        })))
        .child(
            rich(todo, tramos)
                .font(estilo)
                .nowrap()
                .text_highlights(luces),
        )
    }
}

impl Visor for Arbol {
    fn pintar(&self, s: &State, l: &Lienzo, _: &Pase) -> Partes {
        let lienzo = l.clone();
        let lista = col()
            .w_full()
            .role("tree")
            .label("JSON")
            .growth(GrowthSpec::default())
            .virtual_rows(
                self.vistas.len(),
                ALTO,
                |s: &State, i| {
                    let n = de_abierto::<Self>(s).and_then(|v| v.vistas.get(i).copied());
                    format!("nudo-{}", n.unwrap_or(0)).into()
                },
                move |s: &State, i| match de_abierto::<Self>(s) {
                    Some(v) if i < v.vistas.len() => v.linea(&lienzo, i),
                    _ => el(),
                },
            )
            .virtual_row_heights(|_: &State, _| ALTO);
        let sala = col()
            .key(CLAVE)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .px(if l.compacto { 6.0 } else { 20.0 })
            .pt(CABECERA + 16.0)
            .pb(16.0)
            .scroll(ScrollSpec::default())
            .child(lista);
        let n = self.json.nudos.len();
        let mut detalle = tf!("{} valores", crate::formato::cantidad(n as u64));
        if self.json.recortado {
            detalle.push_str(t!(" · solo el principio: es muy largo"));
        }
        let cuantos = match self.hallazgos.len() {
            0 if self.busca.que.trim().is_empty() => String::new(),
            0 => t!("No está").to_owned(),
            n => tf!("{} de {n}", self.hallado + 1),
        };
        let mut capas = Vec::new();
        capas.extend(self.busca.ver::<Self>(
            s,
            l,
            t!("Un nombre o un valor"),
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
                    "buscar-json",
                    self.busca.abierta,
                    |v, _, _, tx| v.busca.abrir(tx),
                ),
                boton::<Self>(
                    l,
                    &icons::MENOS,
                    t!("Plegar todo"),
                    "plegar-json",
                    false,
                    |v, _, _, _| v.todo(false),
                )
                .disabled(self.vistas.len() == self.lo_menos),
                boton::<Self>(
                    l,
                    &icons::MAS,
                    t!("Desplegar todo"),
                    "desplegar-json",
                    false,
                    |v, _, _, _| v.todo(true),
                )
                .disabled(self.plegados.is_empty()),
            ],
            capsula: Some(self.al_pie(&l.en_vidrio())),
            capas,
            fijos: true,
            // La cápsula no tapa ninguna línea.
            ..Partes::de(col().w_full().h_full().pb(80.0).child(sala))
        }
    }

    fn tecla(&mut self, _: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let n = self.vistas.len();
        match &ev.key {
            Key::Down => self.elegido = (self.elegido + 1).min(n - 1),
            Key::Up => self.elegido = self.elegido.saturating_sub(1),
            Key::Home => self.elegido = 0,
            Key::End => self.elegido = n - 1,
            Key::Left | Key::Right => {
                let cual = self.vistas[self.elegido];
                let suyo = &self.json.nudos[cual as usize];
                let plegado = self.plegados.contains(&cual);
                let abre = ev.key == Key::Right;
                if suyo.debajo > 0 && plegado == abre {
                    self.alternar(self.elegido);
                } else if !abre {
                    // Desde dentro, sale a quien lo lleva.
                    let hondo = suyo.hondo;
                    let padre = self.vistas[..self.elegido]
                        .iter()
                        .rposition(|v| self.json.nudos[*v as usize].hondo < hondo);
                    self.elegido = padre.unwrap_or(self.elegido);
                }
            }
            Key::Enter => self.alternar(self.elegido),
            _ => return super::rodar_con_teclas(CLAVE, ev, tx),
        }
        let suya = format!("nudo-{}", self.vistas[self.elegido]);
        tx.scroll_into_view_in(CLAVE, suya.clone());
        tx.focus_when_shown(suya, true);
        true
    }

    fn orden(&mut self, s: &mut State, pase: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.is_command('f') {
            self.busca.abrir(tx);
        } else if ev.is_command('g') {
            self.ir(s, pase, tx, if ev.mods.shift { -1 } else { 1 });
        } else if ev.is_command('c') && !tx.text_focused() {
            tx.copy(dicho(&self.json.nudos[self.vistas[self.elegido] as usize]));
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
            && let Some(cual) = self.vistas.get(i)
        {
            tx.scroll_center_in_instant(CLAVE, format!("nudo-{cual}"));
        }
        if !self.busca.toca(s, ahora, tx) {
            return false;
        }
        let que = llanas(&self.busca.que);
        let mut hay = Vec::new();
        self.hallazgos = if que.is_empty() {
            Vec::new()
        } else {
            (0..self.json.nudos.len() as u32)
                .filter(|i| {
                    let n = &self.json.nudos[*i as usize];
                    hay.clear();
                    if let Some(c) = &n.clave {
                        en_texto(c, &que, &mut hay);
                    }
                    if n.debajo == 0 && hay.is_empty() {
                        en_texto(&dicho(n), &que, &mut hay);
                    }
                    !hay.is_empty()
                })
                .collect()
        };
        self.hallado = 0;
        if let Some(h) = self.hallazgos.first().copied() {
            self.ensenar(h);
            tx.request_poll();
        }
        true
    }

    fn marca(&self) -> Option<Marca> {
        None
    }
}

impl Arbol {
    /// Dónde está lo elegido, para copiarlo.
    fn al_pie(&self, l: &Lienzo) -> El {
        let cual = self.vistas[self.elegido] as usize;
        let ruta = ruta(&self.json, &self.de_quien, cual);
        let dicha = if ruta.is_empty() {
            t!("Todo").to_owned()
        } else {
            ruta
        };
        row()
            .w_full()
            .gap(10.0)
            .items_center()
            .child(
                rune::text(dicha.clone())
                    .font(
                        TextStyle::new(12.0, 400.0)
                            .family(Family::SystemMono)
                            .lh(18.0),
                    )
                    .label(crate::idioma::dicho(format!(
                        "{dicha}: {}",
                        dicho(&self.json.nudos[cual])
                    )))
                    .live_region(rune::LiveRegion::Polite)
                    .color(l.tk.tinta[0])
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                rune_kit::Button::new(t!("Copiar la ruta"))
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        con::<Self>(s, tx, |v, _, _, tx| {
                            tx.copy(self::ruta(
                                &v.json,
                                &v.de_quien,
                                v.vistas[v.elegido] as usize,
                            ));
                        });
                    })
                    .build(&l.k)
                    .key("copiar-ruta"),
            )
            .child(
                rune_kit::Button::new(t!("Copiar el valor"))
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        con::<Self>(s, tx, |v, _, _, tx| {
                            tx.copy(dicho(&v.json.nudos[v.vistas[v.elegido] as usize]));
                        });
                    })
                    .build(&l.k)
                    .key("copiar-valor"),
            )
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn arbol() -> Arbol {
        // {"puertos": [{"nombre": "Muros"}, {"nombre": "Noia"}], "a b": 1}
        let n = |hondo, clave: Option<&str>, valor, debajo| Nudo {
            hondo,
            clave: clave.map(str::to_owned),
            valor,
            debajo,
        };
        Arbol::nuevo(Json {
            nudos: vec![
                n(0, None, Valor::Objeto(2), 6),
                n(1, Some("puertos"), Valor::Lista(2), 4),
                n(2, None, Valor::Objeto(1), 1),
                n(3, Some("nombre"), Valor::Texto("Muros".into()), 0),
                n(2, None, Valor::Objeto(1), 1),
                n(3, Some("nombre"), Valor::Texto("Noia".into()), 0),
                n(1, Some("a b"), Valor::Numero("1".into()), 0),
            ],
            recortado: false,
        })
    }

    #[test]
    fn se_pliega_se_despliega_y_se_sabe_donde_se_esta() {
        let mut a = arbol();
        assert_eq!(a.vistas.len(), 7);
        a.alternar(1);
        assert_eq!(*a.vistas, [0, 1, 6]);
        assert_eq!(ruta(&a.json, &a.de_quien, 5), "puertos[1].nombre");
        assert_eq!(ruta(&a.json, &a.de_quien, 6), "[\"a b\"]");
        assert_eq!(ruta(&a.json, &a.de_quien, 0), "");
        // Lo que se busca se despliega solo.
        a.ensenar(5);
        assert_eq!(a.vistas[a.elegido], 5);
        a.todo(false);
        assert_eq!(*a.vistas, [0, 1, 6]);
        a.todo(true);
        assert_eq!(a.vistas.len(), 7);
    }
}
