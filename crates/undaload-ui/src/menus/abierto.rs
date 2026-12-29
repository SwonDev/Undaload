//! Un menú abierto: qué se ve, qué está señalado y qué hace cada tecla y cada movimiento del puntero.
//!
//! Se porta como los de macOS: se recorre con las flechas y escribiendo las primeras letras, Escape cierra uno,
//! ir en diagonal hacia lo que se ha abierto al lado no lo cierra, y vale apretar, arrastrar y soltar.

use std::cell::{Cell, RefCell};

use rune::{Key, KeyEvent, PopupMenuRequest, TextStyle, Tx};
use rune_kit::headless::menu_aim::{
    AimMoveIntent, MenuAimConfig, evaluate_aim_move, resolve_submenu_side,
};

use super::{Hoja, Linea};

/// Entre el menú y el borde de donde se ve.
const BORDE: f32 = 8.0;
/// De dentro del menú a sus líneas.
pub(crate) const AIRE: f32 = 6.0;
/// Lo que ocupa la raya entre dos partes.
pub(crate) const RAYA: f32 = 11.0;
const ALTO: f32 = 28.0;
/// Con su porqué debajo.
const ALTO_CON_PORQUE: f32 = 42.0;
const ALTO_CABECERA: f32 = 54.0;
const ANCHO: (f32, f32) = (208.0, 340.0);
/// Lo que se monta un menú sobre el que lo abre.
const SOLAPE: f32 = 4.0;
/// Pasado este rato, lo que se escriba empieza otra palabra.
const PALABRA: f64 = 1.0;
/// Apretar y soltar antes de esto, sin moverse, es un clic: el menú se queda abierto.
const CLIC: f64 = 0.35;
const QUIETO: f32 = 4.0;

/// Con qué letra se mide y se pinta.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Letra {
    pub linea: TextStyle,
    /// La del nombre de lo elegido.
    pub fuerte: TextStyle,
    pub porque: TextStyle,
    pub escala: f32,
}

/// Por dónde va uno de los que se ven.
#[derive(Clone, Copy, Debug, Default)]
struct Nivel {
    /// La línea señalada.
    en: Option<usize>,
    /// Lo que se ha bajado, si no cabe entero.
    corre: f32,
}

/// Dónde se pinta un menú.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Caja {
    /// Dónde está: izquierda, arriba, ancho y alto.
    pub sitio: [f32; 4],
    /// De cada línea, a qué altura de lo de dentro empieza y cuánto mide.
    pub lineas: Vec<[f32; 2]>,
    /// Lo que mide lo de dentro.
    pub todo: f32,
    pub corre: f32,
}

impl Caja {
    fn tiene(&self, [x, y]: [f32; 2]) -> bool {
        let [cx, cy, w, h] = self.sitio;
        (cx..cx + w).contains(&x) && (cy..cy + h).contains(&y)
    }

    fn linea_en(&self, [x, y]: [f32; 2]) -> Option<usize> {
        if !self.tiene([x, y]) {
            return None;
        }
        let dentro = y - self.sitio[1] + self.corre;
        self.lineas
            .iter()
            .position(|[de, alto]| (*de..de + alto).contains(&dentro))
    }
}

/// Lo que pide una tecla o soltar el botón.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pide {
    Nada,
    Elegir(String),
    Cerrar,
}

#[derive(Debug)]
pub(crate) struct Abierto {
    pub hoja: Hoja,
    pedido: Option<PopupMenuRequest>,
    /// Donde se ha pulsado, o el rectángulo del botón del que cuelga.
    ancla: [f32; 4],
    /// El de abajo primero; cada uno es lo que abre la línea señalada del anterior.
    niveles: Vec<Nivel>,
    /// Hasta cuál se ha llegado: con el puntero se señala sin entrar.
    dentro: usize,
    escrito: (String, f64),
    puntero: Option<[f32; 2]>,
    /// La línea a la que se pasará si el puntero no sigue hacia lo abierto, y cuándo.
    luego: Option<(usize, Option<usize>, f64)>,
    abierto_en: f64,
    /// Se abrió con el botón apretado, y dónde: al soltarlo se elige.
    apretado: Option<[f32; 2]>,
    /// Lo que se pintó en el último fotograma: es lo que se pulsa.
    pub cajas: RefCell<Vec<Caja>>,
    /// Se está pintando en su propia ventana, y no en la de la app.
    pub fuera: Cell<bool>,
    /// La ventana en la que se ha pedido.
    pub ventana: Option<String>,
    /// En una escena no lo ha pedido nadie: lo elegido se le hace a esto.
    pub muestra: Option<super::Sobre>,
    /// La suya, si no cabe en ella.
    pub suelto: Option<super::fuera::Suelto>,
}

impl Abierto {
    pub fn nuevo(hoja: Hoja, pedido: PopupMenuRequest, tx: &Tx) -> Self {
        let p = pedido.point();
        // El botón de más opciones manda dónde se cuelga; el puntero, donde se ha pulsado.
        let ancla = pedido.anchor_rect().unwrap_or([p.x, p.y, 0.0, 0.0]);
        let mut nuevo = Self::en(hoja, Some(pedido), ancla, tx.clock());
        nuevo.ventana = tx.window_key().map(str::to_owned);
        nuevo
    }

    /// Uno sin nadie que espere respuesta: el de las escenas.
    pub fn de_muestra(hoja: Hoja, [x, y]: [f32; 2], por: &[&str]) -> Self {
        let mut a = Self::en(hoja, None, [x, y, 0.0, 0.0], 0.0);
        for (n, nombre) in por.iter().enumerate() {
            let hojas = a.hojas();
            let suya = hojas
                .get(n)
                .and_then(|h| h.lineas().position(|l| l.nombre == *nombre));
            a.senalar(n, suya);
        }
        a
    }

    fn en(hoja: Hoja, pedido: Option<PopupMenuRequest>, ancla: [f32; 4], ahora: f64) -> Self {
        Self {
            hoja,
            pedido,
            ancla,
            niveles: vec![Nivel::default()],
            dentro: 0,
            escrito: (String::new(), 0.0),
            puntero: None,
            luego: None,
            abierto_en: ahora,
            apretado: None,
            cajas: RefCell::default(),
            fuera: Cell::new(false),
            ventana: None,
            muestra: None,
            suelto: None,
        }
    }

    /// ¿Sigue esperando respuesta? Rune lo cierra solo al cambiar de app o si se va lo que lo abrió.
    pub fn sigue(&self) -> bool {
        self.pedido.as_ref().is_none_or(PopupMenuRequest::is_open)
    }

    /// Se ha abierto apretando, y el botón sigue abajo.
    pub fn apretar(&mut self, donde: [f32; 2]) {
        self.apretado = Some(donde);
    }

    pub fn ancla(&self) -> [f32; 4] {
        self.ancla
    }

    /// Lo que se ve empieza en otro sitio.
    pub fn correr(&mut self, [dx, dy]: [f32; 2]) {
        self.ancla[0] += dx;
        self.ancla[1] += dy;
        if let Some([x, y]) = &mut self.apretado {
            *x += dx;
            *y += dy;
        }
    }

    /// Con el teclado se empieza en la primera.
    pub fn empezar(&mut self) {
        self.niveles[0].en = primera(&self.hoja);
    }

    /// Los que se ven, de fuera adentro.
    pub fn hojas(&self) -> Vec<&Hoja> {
        let mut todas = vec![&self.hoja];
        for nivel in &self.niveles[..self.niveles.len() - 1] {
            let ultima: &Hoja = todas[todas.len() - 1];
            let Some(dentro) = nivel.en.and_then(|i| linea(ultima, i)?.dentro.as_ref()) else {
                break;
            };
            todas.push(dentro);
        }
        todas
    }

    pub fn senalada(&self, nivel: usize) -> Option<usize> {
        self.niveles.get(nivel).and_then(|n| n.en)
    }

    /// En cuál está el teclado.
    pub fn activo(&self) -> usize {
        self.dentro
    }

    // -----------------------------------------------------------------------------------------------------------
    // Dónde va cada cosa

    /// Dónde se pinta cada uno dentro de `marco`: izquierda, arriba, ancho y alto de lo que se ve.
    pub fn colocar(&self, marco: [f32; 4], letra: &Letra) -> Vec<Caja> {
        let mut cajas: Vec<Caja> = Vec::new();
        for (i, hoja) in self.hojas().into_iter().enumerate() {
            let (ancho, lineas, todo) = medir(hoja, letra, marco[2] - 2.0 * BORDE);
            let alto = todo.min(marco[3] - 2.0 * BORDE);
            let [x, y] = match cajas.last() {
                None => junto_al_ancla(self.ancla, [ancho, alto], marco),
                Some(de) => {
                    let suya = self.niveles[i - 1].en.map_or([0.0; 2], |n| de.lineas[n]);
                    al_lado(de, suya, [ancho, alto], marco)
                }
            };
            let corre = self.niveles[i].corre.clamp(0.0, (todo - alto).max(0.0));
            cajas.push(Caja {
                sitio: [x, y, ancho, alto],
                lineas,
                todo,
                corre,
            });
        }
        cajas
    }

    /// ¿Cabe entero, sin bajar, en algo de ese tamaño?
    pub fn cabe_en(&self, [ancho, alto]: [f32; 2], letra: &Letra) -> bool {
        let (w, _, h) = medir(&self.hoja, letra, f32::INFINITY);
        w + 2.0 * BORDE <= ancho && h + 2.0 * BORDE <= alto
    }

    // -----------------------------------------------------------------------------------------------------------
    // El puntero

    /// El puntero se ha movido a `p`. Devuelve cuándo hay que volver a mirar, si va hacia lo que está abierto.
    pub fn mover(&mut self, p: [f32; 2], ahora: f64) -> Option<f64> {
        let antes = self.puntero.replace(p);
        if antes == Some(p) {
            return self.luego.map(|(.., hasta)| hasta);
        }
        let cajas = self.cajas.borrow().clone();
        // El de más adentro va encima.
        let Some((n, caja)) = cajas.iter().enumerate().rev().find(|(_, c)| c.tiene(p)) else {
            // Fuera de todos solo se apaga lo señalado en el último.
            self.luego = None;
            if let Some(ultimo) = self.niveles.last_mut() {
                ultimo.en = None;
            }
            self.dentro = self.niveles.len() - 1;
            return None;
        };
        let nueva = caja.linea_en(p);
        if self.niveles[n].en == nueva && self.niveles.len() <= n + 2 {
            self.luego = None;
            self.dentro = n;
            // De vuelta en la que lo abrió, en lo de al lado no queda nada señalado.
            if let Some(al_lado) = self.niveles.get_mut(n + 1) {
                al_lado.en = None;
            }
            return None;
        }
        // Con algo abierto al lado, ir hacia ello pasa por encima de otras líneas: no cuentan.
        if let (Some(abierta), Some(antes)) = (cajas.get(n + 1), antes) {
            let lado = resolve_submenu_side(Some(caja.sitio), antes, abierta.sitio);
            let va = evaluate_aim_move(antes, p, abierta.sitio, lado, &MenuAimConfig::DEFAULT);
            if va != AimMoveIntent::Away {
                let hasta = ahora + MenuAimConfig::DEFAULT.rest_timeout.as_secs_f64();
                self.luego = Some((n, nueva, hasta));
                return Some(hasta);
            }
        }
        self.luego = None;
        self.senalar(n, nueva);
        None
    }

    /// El puntero se ha parado de camino: se queda donde está.
    pub fn latir(&mut self, ahora: f64) -> bool {
        match self.luego {
            Some((n, nueva, hasta)) if ahora >= hasta => {
                self.luego = None;
                self.senalar(n, nueva);
                true
            }
            _ => false,
        }
    }

    /// Señala una línea y abre lo que tenga dentro.
    fn senalar(&mut self, n: usize, cual: Option<usize>) {
        self.niveles.truncate(n + 1);
        let cual = cual.filter(|i| {
            self.hojas()
                .get(n)
                .and_then(|h| linea(h, *i))
                .is_some_and(Linea::se_puede)
        });
        self.niveles[n].en = cual;
        self.dentro = n;
        if self.linea_en(n).is_some_and(|l| l.dentro.is_some()) {
            self.niveles.push(Nivel::default());
        }
    }

    fn linea_en(&self, n: usize) -> Option<&Linea> {
        let hoja = *self.hojas().get(n)?;
        linea(hoja, self.niveles[n].en?)
    }

    /// Se pulsa en `p`, o se suelta ahí el botón con el que se abrió.
    pub fn pulsar(&mut self, p: [f32; 2]) -> Pide {
        let cajas = self.cajas.borrow().clone();
        let Some((n, caja)) = cajas.iter().enumerate().rev().find(|(_, c)| c.tiene(p)) else {
            return Pide::Cerrar;
        };
        let cual = caja.linea_en(p);
        if self.niveles[n].en != cual || cual.is_none() {
            self.luego = None;
            self.senalar(n, cual);
        }
        self.dicha(n)
    }

    /// Se suelta el botón que lo abrió. Si no se ha movido, era un clic y se queda abierto.
    pub fn soltar(&mut self, p: [f32; 2], ahora: f64) -> Pide {
        let Some(desde) = self.apretado.take() else {
            return Pide::Nada;
        };
        let quieto = (p[0] - desde[0]).hypot(p[1] - desde[1]) < QUIETO;
        if quieto || ahora - self.abierto_en < CLIC && self.niveles[0].en.is_none() {
            return Pide::Nada;
        }
        self.pulsar(p)
    }

    /// La rueda sobre uno que no cabe entero.
    pub fn rodar(&mut self, n: usize, cuanto: f32) {
        let cajas = self.cajas.borrow();
        if let (Some(caja), Some(nivel)) = (cajas.get(n), self.niveles.get_mut(n)) {
            let tope = (caja.todo - caja.sitio[3]).max(0.0);
            nivel.corre = (caja.corre - cuanto).clamp(0.0, tope);
        }
    }

    /// Se ha elegido una línea sin decir dónde: la pulsa VoiceOver, o quien no usa el puntero.
    pub fn elegir_la(&mut self, n: usize, i: usize) -> Pide {
        self.luego = None;
        self.niveles.truncate(n + 1);
        if n < self.niveles.len() {
            self.senalar(n, Some(i));
        }
        self.dicha(n)
    }

    /// Lo que hace la línea señalada de ese.
    fn dicha(&self, n: usize) -> Pide {
        match self.linea_en(n) {
            Some(l) if l.se_puede() && l.dentro.is_none() => Pide::Elegir(l.id.clone()),
            _ => Pide::Nada,
        }
    }

    // -----------------------------------------------------------------------------------------------------------
    // El teclado

    /// Todas las teclas son suyas mientras está abierto.
    pub fn tecla(&mut self, ev: &KeyEvent, ahora: f64) -> Pide {
        self.luego = None;
        let n = self.dentro;
        match &ev.key {
            Key::Down | Key::Tab if !(ev.key == Key::Tab && ev.mods.shift) => self.pasar(1),
            Key::Up | Key::Tab => self.pasar(-1),
            Key::Home | Key::PageUp => self.ir(primera),
            Key::End | Key::PageDown => self.ir(ultima),
            Key::Right => self.entrar(),
            Key::Left if n > 0 => self.salir(),
            Key::Escape if n > 0 => self.salir(),
            Key::Escape => return Pide::Cerrar,
            Key::Enter => return self.aceptar(),
            Key::Text(t) if t == " " && !self.escribiendo(ahora) => return self.aceptar(),
            Key::Text(t) if !ev.mods.cmd && !ev.mods.ctrl => self.escribir(t, ahora),
            _ => {}
        }
        Pide::Nada
    }

    fn aceptar(&mut self) -> Pide {
        match self.linea_en(self.dentro) {
            Some(l) if l.dentro.is_some() => {
                self.entrar();
                Pide::Nada
            }
            Some(l) => Pide::Elegir(l.id.clone()),
            None => Pide::Nada,
        }
    }

    fn entrar(&mut self) {
        let n = self.dentro;
        if self.linea_en(n).is_none_or(|l| l.dentro.is_none()) {
            return;
        }
        if self.niveles.len() == n + 1 {
            self.niveles.push(Nivel::default());
        }
        self.dentro = n + 1;
        self.ir(primera);
    }

    fn salir(&mut self) {
        self.dentro -= 1;
        self.niveles.truncate(self.dentro + 1);
    }

    fn ir(&mut self, a: impl Fn(&Hoja) -> Option<usize>) {
        let cual = self.hojas().get(self.dentro).and_then(|h| a(h));
        self.poner(cual);
    }

    /// Con las flechas se señala sin abrir lo que tenga dentro, y se ve.
    fn poner(&mut self, cual: Option<usize>) {
        let n = self.dentro;
        self.niveles.truncate(n + 1);
        self.niveles[n].en = cual;
        let cajas = self.cajas.borrow();
        if let (Some(i), Some(caja)) = (cual, cajas.get(n))
            && let Some([de, alto]) = caja.lineas.get(i)
        {
            let ve = caja.sitio[3];
            let corre = caja.corre;
            self.niveles[n].corre = corre.clamp(
                (de + alto + AIRE - ve).max(0.0),
                (de - AIRE).max(0.0).max(de + alto + AIRE - ve),
            );
        }
    }

    fn pasar(&mut self, paso: isize) {
        let hojas = self.hojas();
        let Some(hoja) = hojas.get(self.dentro) else {
            return;
        };
        let pueden: Vec<usize> = que_pueden(hoja).collect();
        if pueden.is_empty() {
            return;
        }
        let va = self.niveles[self.dentro].en;
        let puesto = va.and_then(|i| pueden.iter().position(|x| *x == i));
        let nuevo = match puesto {
            Some(i) => (i as isize + paso).rem_euclid(pueden.len() as isize) as usize,
            None if paso > 0 => 0,
            None => pueden.len() - 1,
        };
        self.poner(Some(pueden[nuevo]));
    }

    fn escribiendo(&self, ahora: f64) -> bool {
        !self.escrito.0.is_empty() && ahora - self.escrito.1 < PALABRA
    }

    /// Lleva a la primera que empieza por lo escrito, o a la que iría detrás por orden alfabético, como en macOS.
    fn escribir(&mut self, letras: &str, ahora: f64) {
        if !self.escribiendo(ahora) {
            self.escrito.0.clear();
        }
        self.escrito.0.push_str(&llana(letras));
        self.escrito.1 = ahora;
        let hojas = self.hojas();
        let Some(hoja) = hojas.get(self.dentro) else {
            return;
        };
        let nombres: Vec<(usize, String)> = hoja
            .lineas()
            .enumerate()
            .filter(|(_, l)| l.se_puede())
            .map(|(i, l)| (i, llana(&l.nombre)))
            .collect();
        let dicho = &self.escrito.0;
        let casa = nombres.iter().find(|(_, n)| n.starts_with(dicho));
        let sigue = || {
            let detras = nombres.iter().filter(|(_, n)| n > dicho);
            detras.min_by(|a, b| a.1.cmp(&b.1))
        };
        if let Some(i) = casa.or_else(sigue).map(|(i, _)| *i) {
            self.poner(Some(i));
        }
    }
}

/// Sin tildes ni mayúsculas.
fn llana(texto: &str) -> String {
    crate::formato::llano(texto)
}

pub(crate) fn linea(hoja: &Hoja, i: usize) -> Option<&Linea> {
    hoja.lineas().nth(i)
}

fn que_pueden(hoja: &Hoja) -> impl DoubleEndedIterator<Item = usize> + '_ {
    let pueden: Vec<usize> = hoja
        .lineas()
        .enumerate()
        .filter(|(_, l)| l.se_puede())
        .map(|(i, _)| i)
        .collect();
    pueden.into_iter()
}

fn primera(hoja: &Hoja) -> Option<usize> {
    que_pueden(hoja).next()
}

fn ultima(hoja: &Hoja) -> Option<usize> {
    que_pueden(hoja).next_back()
}

/// Lo ancho que es, dónde cae cada línea y lo que mide entero.
fn medir(hoja: &Hoja, letra: &Letra, tope: f32) -> (f32, Vec<[f32; 2]>, f32) {
    let ancho_de = |texto: &str, letra: TextStyle| rune::text::measure(texto, &[], letra, None).0;
    let e = letra.escala;
    let mut ancho = 0.0_f32;
    let mut y = AIRE;
    if hoja.cabecera.is_some() {
        y += ALTO_CABECERA * e + RAYA;
    }
    let mut lineas = Vec::new();
    for (g, grupo) in hoja.grupos.iter().enumerate() {
        if g > 0 {
            y += RAYA;
        }
        for l in grupo {
            let porque = l.no.as_deref().unwrap_or_default();
            let alto = if porque.is_empty() {
                ALTO
            } else {
                ALTO_CON_PORQUE
            } * e;
            lineas.push([y, alto]);
            y += alto;
            // Dibujo, marca y márgenes; a la derecha, la tecla o la punta.
            let mut suyo = ancho_de(&l.nombre, letra.linea) + 50.0 * e;
            suyo += match (&l.dentro, l.marcada) {
                (Some(_), _) | (_, Some(true)) => 30.0 * e,
                _ if !l.tecla.is_empty() => ancho_de(&l.tecla, letra.linea) + 26.0 * e,
                _ => 0.0,
            };
            ancho = ancho
                .max(suyo)
                .max(ancho_de(porque, letra.porque) + 50.0 * e);
        }
    }
    if let Some(c) = &hoja.cabecera {
        let suyo = ancho_de(&c.titulo, letra.fuerte).max(ancho_de(&c.que_es, letra.porque));
        // La miniatura, con sus márgenes.
        ancho = ancho.max(suyo + 76.0 * e);
    }
    let ancho = (ancho + 2.0 * AIRE).clamp(ANCHO.0 * e, ANCHO.1 * e);
    (ancho.min(tope).ceil(), lineas, (y + AIRE).ceil())
}

/// Debajo y a la derecha del ancla; si no cabe, al otro lado, y si tampoco, donde quepa.
fn junto_al_ancla([ax, ay, aw, ah]: [f32; 4], [w, h]: [f32; 2], marco: [f32; 4]) -> [f32; 2] {
    let [mx, my, mw, mh] = marco;
    let (izquierda, derecha) = (mx + BORDE, mx + mw - BORDE);
    let (arriba, abajo) = (my + BORDE, my + mh - BORDE);
    // De un botón cuelga con aire; del puntero, pegado.
    let aire = if ah > 0.0 { 4.0 } else { 0.0 };
    let x = if ax + w <= derecha { ax } else { ax + aw - w };
    let y = if ay + ah + aire + h <= abajo {
        ay + ah + aire
    } else {
        ay - aire - h
    };
    let y = if y < arriba { abajo - h } else { y };
    [
        x.clamp(izquierda, (derecha - w).max(izquierda)).round(),
        y.clamp(arriba, (abajo - h).max(arriba)).round(),
    ]
}

/// Al lado de la línea que lo abre, a la derecha o, si no cabe, a la izquierda.
fn al_lado(de: &Caja, [linea, alto]: [f32; 2], [w, h]: [f32; 2], marco: [f32; 4]) -> [f32; 2] {
    let [mx, my, mw, mh] = marco;
    let [dx, dy, dw, _] = de.sitio;
    let (izquierda, derecha) = (mx + BORDE, mx + mw - BORDE);
    let (arriba, abajo) = (my + BORDE, my + mh - BORDE);
    let a_la_derecha = dx + dw - SOLAPE;
    let a_la_izquierda = dx - w + SOLAPE;
    let x = if a_la_derecha + w <= derecha {
        a_la_derecha
    } else if a_la_izquierda >= izquierda {
        a_la_izquierda
    } else {
        // En estrecho se monta sobre el otro, dejando ver de dónde sale.
        derecha - w
    };
    let suya = dy + linea - de.corre;
    let encima = x < dx + dw - SOLAPE && x + w > dx + SOLAPE;
    // Encima del otro, debajo de su línea: se sigue leyendo de dónde sale.
    let y = if encima { suya + alto } else { suya - AIRE };
    [
        x.max(izquierda).round(),
        y.clamp(arriba, (abajo - h).max(arriba)).round(),
    ]
}

#[cfg(test)]
mod tests;
