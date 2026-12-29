//! La mesa: donde se dejan las páginas o las fotos que se miran. Sabe acercarse, moverse y pasar de unas a
//! otras; pide al taller cada cosa al tamaño justo en que se va a ver, y ya las que vienen.
//!
//! No sabe qué son: el lector de cómics y el visor de imágenes le dicen qué va dónde.

mod camara;
mod foco;
mod pintar;

use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;

use rune::{Live, Pixels, Tx};
use undaload_engines::taller::{
    self, Cancelador, Documento, Fallo, Limites, Medida, Pintar, Retoque, Taller, Urgencia,
};

use super::hojear::{Hojeo, Pasar};
use super::lamina::{self, Cuadro};
use super::{Noticia, avisar};
use crate::state::State;
use camara::{Camara, Encuadre};
use foco::Foco;
pub(super) use pintar::{Extras, Gestos, Rotulos, de_un_toque, pintar};
pub(crate) use pintar::{Filtro, LUZ};

/// Entre una página y la siguiente cuando la cámara va de una a otra.
const ENTRE_PAGINAS: f32 = 48.0;
/// Lado mayor de una miniatura, en píxeles.
const MINI: f32 = 144.0;
/// Miniaturas que se piden a la vez.
const MINIS_A_LA_VEZ: usize = 6;
/// Miniaturas que se guardan.
const MINIS: usize = 400;
/// Lo que se añade alrededor de lo que se ve de cerca, para que moverse un poco no lo deje al aire.
const ALREDEDOR: f32 = 0.2;
/// Más de cerca ya no hay nada nuevo que pedir en un dibujo por trazos: es el lado que admite el taller.
const LADO_MAXIMO: f32 = 8192.0;

/// Una página o una foto.
#[derive(Clone, Debug)]
pub(crate) struct Hoja {
    pub nombre: String,
    pub de: De,
    /// Cuál es dentro de su archivo.
    pub numero: u32,
    /// Lo que mide, ya de pie.
    pub medida: Option<[f32; 2]>,
    /// Son trazos: de cerca se ven igual de bien.
    pub trazos: bool,
    pub fallo: Option<String>,
}

/// De dónde sale.
#[derive(Clone, Debug)]
pub(crate) enum De {
    /// Aún sin abrir.
    Archivo(PathBuf),
    /// Abriéndose.
    Pendiente,
    Abierto(Documento),
    /// De ningún sitio: es de las escenas.
    Nada,
}

/// Una hoja en su sitio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Puesto {
    pub hoja: usize,
    /// `[x, y, ancho, alto]`, en puntos, sin acercarse.
    pub donde: [f32; 4],
    /// Qué parte de la hoja: `[x, y, ancho, alto]` de cero a uno, antes de girarla.
    pub zona: [f32; 4],
    /// Cuartos de vuelta, en el sentido del reloj.
    pub giro: u8,
    /// De lado a lado, antes de girar.
    pub espejo: bool,
}

/// Lo que se ve de una vez.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Tablero {
    pub puestos: Vec<Puesto>,
    pub mide: [f32; 2],
}

/// Algo que ya ha llegado.
#[derive(Debug)]
struct Puesta {
    hoja: usize,
    cuadro: u32,
    zona: [f32; 4],
    retoque: Retoque,
    imagen: Cuadro,
}

/// Algo que se ha pedido.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pedido {
    hoja: usize,
    cuadro: u32,
    zona: [f32; 4],
    px: [u32; 2],
    retoque: Retoque,
    urgencia: Urgencia,
}

impl Pedido {
    fn es(&self, otro: &Self) -> bool {
        (self.hoja, self.cuadro, self.px) == (otro.hoja, otro.cuadro, otro.px)
            && self.zona == otro.zona
            && self.retoque == otro.retoque
    }
}

struct Pidiendo {
    id: u64,
    que: Pedido,
    cancelador: Cancelador,
}

impl std::fmt::Debug for Pidiendo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.que.fmt(f)
    }
}

/// Lo que cuentan los trabajos de fondo.
enum Suceso {
    Abierta(usize, Result<(Documento, bool), String>),
    Pintada(u64, Result<Cuadro, Fallo>),
    Medidas(Vec<usize>, Result<Vec<Option<Medida>>, Fallo>),
    Mini(usize, Option<Pixels>),
    /// Una hoja con todos sus puntos, para la lupa.
    Entera(usize, Option<Cuadro>),
}

/// Dónde cae en el tablero algo que está en esa parte de su página.
pub(super) fn en_el_tablero(p: &Puesto, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
    // Dentro de la zona que se enseña.
    let mut z = [
        (x - p.zona[0]) / p.zona[2],
        (y - p.zona[1]) / p.zona[3],
        w / p.zona[2],
        h / p.zona[3],
    ];
    for _ in 0..p.giro % 4 {
        z = [1.0 - z[1] - z[3], z[0], z[3], z[2]];
    }
    let [px, py, pw, ph] = p.donde;
    [px + z[0] * pw, py + z[1] * ph, z[2] * pw, z[3] * ph]
}

/// Desde dónde se miraba una página, y su ancho.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DesdeDonde(Encuadre, f32);

#[derive(Debug)]
pub(crate) struct Mesa {
    taller: Option<Taller>,
    pub hojas: Vec<Hoja>,
    camara: Camara,
    /// Lo de antes, lo que se mira y lo que viene.
    tableros: [Tablero; 3],
    /// Otras que conviene ir teniendo.
    lejanas: Vec<Puesto>,
    /// Lo que se ve encima, desde esa parte de la ventana hacia la derecha: para comparar.
    encima: Option<(Tablero, f32)>,
    /// Lo que viene entra por la izquierda.
    al_reves: bool,
    /// Cuadro que toca de la hoja que se mira, si se mueve.
    pub cuadro: u32,
    puestas: Vec<Puesta>,
    pidiendo: Vec<Pidiendo>,
    /// Lo que hace el color: brillo, contraste, noche.
    pub filtro: Option<Filtro>,
    /// Lo que se le cambia a una de ellas, hecho por el taller: es lo mismo que se guardará.
    pub retoque: (usize, Retoque),
    /// La luz sobre una viñeta.
    foco: Foco,
    /// La lupa: si está puesta, y las hojas con todos sus puntos.
    lupa: bool,
    enteras: Vec<(usize, Option<Cuadro>)>,
    /// Ha cambiado lo que hay debajo de la lupa.
    recien_puesta: bool,
    /// Dónde está el puntero, en la ventana.
    puntero: [f32; 2],
    /// Dónde va la lupa y dónde lo que se ve por ella.
    cristal: Live<[f32; 2]>,
    por_el_cristal: Live<[f32; 2]>,
    /// Se montó con la cámara de camino entre dos páginas.
    de_camino: Cell<bool>,
    minis: HashMap<usize, Option<Pixels>>,
    minis_pidiendo: Vec<usize>,
    /// Miniaturas que se están viendo.
    pub minis_a_la_vista: Cell<(usize, usize)>,
    /// La que está en el centro de la tira; nada mientras la tira no se ve.
    pub mini_centrada: Cell<Option<usize>>,
    ventana: Cell<[f32; 2]>,
    /// Por dónde iba lo que se mira cuando se montó por última vez.
    pintado_en: Cell<f32>,
    /// La página que pasa.
    hojeo: Hojeo,
    /// Cómo se quiere ver pasar.
    pasar: Pasar,
    /// «Reducir movimiento», o un lector de pantalla en marcha.
    quieto: bool,
    /// Lo que llevan movido los dedos cuando no arrastran nada, y si ya han pasado.
    rueda: f32,
    ha_pasado: bool,
    /// Lo que se ve por lo transparente.
    damero: std::cell::OnceCell<Pixels>,
    /// Píxeles por punto.
    densidad: f32,
    ultimo: u64,
    antes: Option<f64>,
    /// Hay que volver a mirar qué se pide.
    pub revisar: bool,
}

impl Mesa {
    pub fn nueva(s: &State, hojas: Vec<Hoja>) -> Self {
        // Sin saber qué programa es este no hay taller, y cada hoja dirá que no se puede leer.
        let lanzador = s.visor.lanzador.clone();
        let lanzador = lanzador.or_else(|| taller::Lanzador::este().ok());
        Self {
            taller: lanzador.map(|l| Taller::nuevo(l, Limites::default())),
            hojas,
            camara: Camara::nueva(),
            tableros: Default::default(),
            lejanas: Vec::new(),
            encima: None,
            al_reves: false,
            cuadro: 0,
            puestas: Vec::new(),
            pidiendo: Vec::new(),
            filtro: None,
            retoque: (0, Retoque::default()),
            foco: Foco::default(),
            lupa: false,
            enteras: Vec::new(),
            recien_puesta: false,
            puntero: [0.0; 2],
            cristal: Live::new([0.0; 2]),
            por_el_cristal: Live::new([0.0; 2]),
            de_camino: Cell::new(false),
            minis: HashMap::new(),
            minis_pidiendo: Vec::new(),
            minis_a_la_vista: Cell::new((0, 0)),
            mini_centrada: Cell::new(None),
            ventana: Cell::new([0.0; 2]),
            pintado_en: Cell::new(0.0),
            hojeo: Hojeo::default(),
            pasar: Pasar::Desliza,
            quieto: s.oceano.quieto.get(),
            rueda: 0.0,
            ha_pasado: false,
            damero: std::cell::OnceCell::new(),
            densidad: 2.0,
            ultimo: 0,
            antes: None,
            revisar: true,
        }
    }

    pub fn taller(&self) -> Option<&Taller> {
        self.taller.as_ref()
    }

    /// Lo que mide la ventana, según lo último que se pintó.
    pub fn ventana(&self) -> [f32; 2] {
        self.ventana.get()
    }

    /// Píxeles por punto de esta pantalla.
    pub fn densidad(&self) -> f32 {
        self.densidad
    }

    /// Las hojas que se están mirando, abiertas: su archivo y cuál es dentro de él.
    pub fn a_la_vista(&self) -> Vec<(Documento, u32)> {
        let puestos = &self.tableros[1].puestos;
        let hojas = puestos.iter().filter_map(|p| self.hojas.get(p.hoja));
        hojas
            .filter_map(|h| match &h.de {
                De::Abierto(doc) => Some((doc.clone(), h.numero)),
                _ => None,
            })
            .collect()
    }

    /// ¿Se está viendo alguna que no se ha podido leer? Lleva el mar al pie, que entonces se mueve.
    pub fn con_rota(&self) -> bool {
        let ve = self.camara.visible();
        self.ahora().puestos.iter().any(|p| {
            let a_la_vista = p.donde[1] < ve[1] + ve[3] && p.donde[1] + p.donde[3] > ve[1];
            a_la_vista && self.hojas.get(p.hoja).is_some_and(|h| h.fallo.is_some())
        })
    }

    pub fn ahora(&self) -> &Tablero {
        &self.tableros[1]
    }

    /// Qué va en cada sitio. No mueve la cámara si lo que se mira mide lo mismo.
    pub fn poner(&mut self, tableros: [Tablero; 3], lejanas: Vec<Puesto>, al_reves: bool) {
        let (ventana, mide) = (self.ventana.get(), tableros[1].mide);
        if self.camara.ventana() != ventana || self.tableros[1].mide != mide {
            self.camara.medir(ventana, mide);
        }
        self.tableros = tableros;
        self.lejanas = lejanas;
        self.al_reves = al_reves;
        self.revisar = true;
        self.recien_puesta = true;
        self.medir_hojeo();
    }

    /// Lo que se compara con lo de debajo, y desde dónde.
    pub fn poner_encima(&mut self, encima: Option<(Tablero, f32)>) {
        self.encima = encima;
        self.revisar = true;
    }

    pub fn poner_raya(&mut self, raya: f32) {
        if let Some((_, donde)) = &mut self.encima {
            *donde = raya;
        }
    }

    /// Los píxeles en los que se ve entera la que se mira.
    pub fn pixeles(&self) -> Option<[u32; 2]> {
        let p = self.tableros[1].puestos.first()?;
        Some(self.base(p, 0, Urgencia::Ya)?.px)
    }

    /// Una hoja ya no está: las de detrás ocupan su número.
    pub fn quitar(&mut self, cual: usize) {
        self.hojas.remove(cual);
        for p in self.pidiendo.drain(..) {
            p.cancelador.cancelar();
        }
        self.puestas.clear();
        self.minis.clear();
        self.minis_pidiendo.clear();
        self.tableros = Default::default();
        self.lejanas.clear();
    }

    /// Abre los archivos de una hoja y de las de al lado: hasta entonces no se sabe lo que miden.
    pub fn abrir_cerca(&mut self, s: &mut State, cual: usize) {
        for i in [
            Some(cual),
            cual.checked_add(1),
            cual.checked_sub(1),
            cual.checked_add(2),
        ] {
            if let Some(i) = i.filter(|i| *i < self.hojas.len()) {
                self.abierto(s, i);
            }
        }
    }

    pub fn encajar(&mut self, arriba: bool, de_golpe: bool) {
        self.camara.encajar(arriba, de_golpe);
        self.revisar = true;
    }

    /// Lo que se mira ahora entra desde el lado del que venga: `hacia` es 1 si es lo siguiente.
    pub fn entrar(&mut self, hacia: i32) {
        self.medir_hojeo();
        self.hojeo.entrar(hacia);
    }

    pub fn sin_paso(&mut self) {
        self.hojeo.parar();
    }

    /// Alumbra una parte de lo que se mira y deja lo demás a oscuras.
    pub fn enfocar(&mut self, donde: Option<[f32; 4]>, de_golpe: bool) {
        self.foco.poner(donde, de_golpe);
    }

    /// Desde dónde se mira ahora, para seguir desde ahí en otra página.
    pub fn desde_donde(&self) -> DesdeDonde {
        DesdeDonde(self.camara.ahora(), self.tableros[1].mide[0])
    }

    /// Se ha pasado a la página de al lado sin cortar: la cámara sale de donde estaba y las dos van seguidas.
    pub fn cruzar(&mut self, desde: DesdeDonde, hacia: i32) {
        let DesdeDonde(mut antes, ancho) = desde;
        let a_la_derecha = (hacia > 0) != self.al_reves;
        let dx = if a_la_derecha {
            -(ancho + ENTRE_PAGINAS)
        } else {
            self.tableros[1].mide[0] + ENTRE_PAGINAS
        };
        antes.centro[0] += dx;
        self.camara.venir_de(antes);
        self.foco.trasladar(dx);
    }

    /// Con una hoja a medio pasar, para las escenas.
    pub fn a_medias(&mut self, parte: f32) {
        self.hojeo.a_medias(parte);
    }

    /// Con la lupa puesta en un sitio, para las escenas.
    pub fn lupa_en(&mut self, donde: [f32; 2]) {
        self.puntero = donde;
        self.poner_lupa(true);
    }

    pub fn enfocando(&self) -> bool {
        self.foco.se_mueve()
    }

    pub fn poner_pasar(&mut self, pasar: Pasar) {
        if std::mem::replace(&mut self.pasar, pasar) != pasar {
            self.medir_hojeo();
        }
    }

    pub fn con_lupa(&self) -> bool {
        self.lupa
    }

    /// Pone o quita la lupa. Con ella se ven todos los puntos que tiene la página.
    pub fn poner_lupa(&mut self, puesta: bool) {
        self.lupa = puesta;
        if !puesta {
            self.enteras.clear();
        }
        self.mover_lupa(self.puntero);
    }

    fn mover_lupa(&mut self, puntero: [f32; 2]) {
        self.puntero = puntero;
        let (e, ventana) = (self.camara.ahora(), self.ventana.get());
        self.cristal.set(puntero.map(|n| n - pintar::LUPA / 2.0));
        // El punto de la página que hay debajo del puntero queda en el centro del cristal.
        self.por_el_cristal.set([0, 1].map(|i| {
            let en_la_pagina = e.centro[i] + (puntero[i] - ventana[i] / 2.0) / e.zoom;
            pintar::LUPA / 2.0 - en_la_pagina * e.zoom * pintar::AUMENTO
        }));
    }

    /// Pide con todos sus puntos las páginas que se miran.
    fn pedir_enteras(&mut self, s: &mut State) {
        if !self.lupa {
            return;
        }
        let puestos = self.tableros[1].puestos.clone();
        if puestos.len() > 2 {
            return;
        }
        self.enteras
            .retain(|(cual, _)| puestos.iter().any(|p| p.hoja == *cual));
        for p in &puestos {
            if self.enteras.iter().any(|(cual, _)| *cual == p.hoja) {
                continue;
            }
            let Some(base) = self.base(p, self.cuadro, Urgencia::Ya) else {
                continue;
            };
            let Some(hoja) = self.hojas.get(p.hoja) else {
                continue;
            };
            let (De::Abierto(doc), Some(medida)) = (&hoja.de, hoja.medida) else {
                continue;
            };
            let suyos = if hoja.trazos {
                f32::INFINITY
            } else {
                p.zona[2] * medida[0] / base.px[0] as f32
            };
            let mayor = LADO_MAXIMO / base.px[0].max(base.px[1]) as f32;
            let k = pintar::AUMENTO.min(suyos).min(mayor);
            let cual = p.hoja;
            // Si lo que ya se ve es todo lo que tiene, no hay más que pedir.
            self.enteras.push((cual, None));
            if k <= 1.02 {
                continue;
            }
            let espera = doc.pintar(
                Pintar {
                    pagina: hoja.numero,
                    cuadro: self.cuadro,
                    zona: dentro(p.zona),
                    ancho: (base.px[0] as f32 * k) as u32,
                    alto: (base.px[1] as f32 * k) as u32,
                    retoque: base.retoque,
                },
                Urgencia::Ya,
            );
            avisar(s, move || {
                let hecha = espera.esperar().ok().and_then(|l| Cuadro::de(&l).ok());
                Box::new(Suceso::Entera(cual, hecha))
            });
        }
    }

    /// Cómo se ve pasar de verdad: solo se dobla una hoja si la de debajo ocupa lo mismo.
    fn como_pasa(&self) -> Pasar {
        if self.quieto {
            return Pasar::Nada;
        }
        if self.pasar != Pasar::Curva {
            return self.pasar;
        }
        let ancho = self.tableros[1].mide[0];
        let iguales = [&self.tableros[0], &self.tableros[2]]
            .into_iter()
            .filter(|t| !t.puestos.is_empty())
            .all(|t| (t.mide[0] - ancho).abs() < ancho * 0.04);
        if iguales {
            Pasar::Curva
        } else {
            Pasar::Desliza
        }
    }

    /// Se ven dos páginas antes y después: solo se vuelve la de fuera.
    fn en_doble(&self) -> bool {
        let dos = |t: &Tablero| {
            t.puestos.len() == 2 && (t.puestos[0].donde[2] * 2.0 - t.mide[0]).abs() < 4.0
        };
        dos(&self.tableros[1])
            && [&self.tableros[0], &self.tableros[2]]
                .into_iter()
                .all(|t| t.puestos.is_empty() || dos(t))
    }

    fn medir_hojeo(&mut self) {
        let pasa = self.como_pasa();
        let ancho = if pasa == Pasar::Curva {
            self.tableros[1].mide[0]
        } else {
            self.ventana.get()[0]
        };
        let doble = self.en_doble();
        self.hojeo.medir(ancho, pasa, doble, self.al_reves);
    }

    /// Veces que se ve ampliada una hoja sobre su tamaño, a un punto suyo por píxel: 1 es el 100 %. Nada si no se ha
    /// podido leer: su medida es la del hueco que ocupa.
    pub fn tamano(&self) -> Option<f32> {
        let p = self.tableros[1].puestos.first()?;
        let hoja = self.hojas.get(p.hoja).filter(|h| h.fallo.is_none())?;
        let medida = hoja.medida?;
        let lado = if p.giro % 2 == 1 {
            p.donde[3]
        } else {
            p.donde[2]
        };
        let entero = lado / p.zona[2] / medida[0];
        Some(entero * self.camara.destino.zoom * self.densidad)
    }

    /// La pone a ese tamaño, sobre `punto` de la ventana o su centro.
    pub fn a_tamano(&mut self, veces: f32, punto: Option<[f32; 2]>, de_golpe: bool) {
        let Some(ahora) = self.tamano() else { return };
        let punto = punto.unwrap_or_else(|| self.ventana.get().map(|n| n / 2.0));
        self.camara.acercar(veces / ahora, punto, de_golpe);
        self.revisar = true;
    }

    /// Acerca o aleja tantas veces.
    pub fn acercar(&mut self, veces: f32, punto: Option<[f32; 2]>, de_golpe: bool) {
        let punto = punto.unwrap_or_else(|| self.ventana.get().map(|n| n / 2.0));
        self.camara.acercar(veces, punto, de_golpe);
        self.revisar = true;
    }

    fn en_su_sitio(&self) -> bool {
        !self.camara.se_mueve() && !self.foco.se_mueve() && !self.hojeo.se_mueve()
    }

    #[cfg(test)]
    pub fn parada(&self) -> bool {
        self.en_su_sitio()
    }

    /// Está más cerca de lo que hace falta para verla entera.
    pub fn de_cerca(&self) -> bool {
        self.camara.destino.zoom > 1.01
    }

    pub fn mover(&mut self, dx: f32, dy: f32, de_golpe: bool) -> [f32; 2] {
        self.revisar = true;
        self.camara.mover(dx, dy, de_golpe)
    }

    /// Lleva a la vista una parte de lo que hay, dejando sitio a los controles.
    pub fn llevar_a(&mut self, que: [f32; 4], hueco: [f32; 4], de_golpe: bool) {
        self.camara.llevar_a(que, hueco, de_golpe);
        self.revisar = true;
    }

    pub fn llevar_arriba(&mut self, y: f32, de_golpe: bool) {
        self.camara.llevar_arriba(y, de_golpe);
        self.revisar = true;
    }

    /// Lo que se ve: `[x, y, ancho, alto]` del tablero.
    pub fn visible(&self) -> [f32; 4] {
        self.camara.visible()
    }

    /// Lo que mide una hoja al verla: girada y recortada.
    pub fn mide(&self, hoja: usize, zona: [f32; 4], giro: u8) -> Option<[f32; 2]> {
        let [w, h] = self.hojas.get(hoja)?.medida?;
        let (w, h) = (w * zona[2], h * zona[3]);
        Some(if giro % 2 == 1 { [h, w] } else { [w, h] })
    }

    /// Ya se puede ver algo de lo que se mira.
    pub fn lista(&self) -> bool {
        let puestos = &self.tableros[1].puestos;
        !puestos.is_empty() && puestos.iter().all(|p| self.tiene(p.hoja))
    }

    fn tiene(&self, hoja: usize) -> bool {
        self.puestas.iter().any(|p| p.hoja == hoja)
            || self.hojas.get(hoja).is_some_and(|h| h.fallo.is_some())
    }

    /// Una vuelta: mueve la cámara y pide lo que falte. Dice si hay que volver a pintar.
    pub fn latir(&mut self, s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
        let densidad = tx.scale();
        if (densidad - self.densidad).abs() > 0.01 {
            self.densidad = densidad;
            self.revisar = true;
        }
        let dt = self.antes.map_or(0.0, |antes| (ahora - antes) as f32);
        self.antes = None;
        if self.camara.se_mueve() || self.foco.se_mueve() {
            if s.oceano.quieto.get() {
                self.camara.saltar();
                self.foco.saltar();
            }
            self.foco.avanzar(dt);
            if self.camara.avanzar(dt) | self.foco.se_mueve() {
                self.antes = Some(ahora);
                tx.wake_after(std::time::Duration::ZERO);
            } else {
                self.revisar = true;
            }
            if self.lupa {
                self.mover_lupa(self.puntero);
            }
        }
        // Con VoiceOver la página cambia sin más: lo que se está oyendo no puede irse de su sitio.
        let quieto = s.oceano.quieto.get() || tx.system_screen_reader();
        if std::mem::replace(&mut self.quieto, quieto) != quieto {
            self.medir_hojeo();
        }
        if self.hojeo.latir(ahora) {
            tx.wake_after(std::time::Duration::ZERO);
        }
        // Mientras se mueve se estira lo que hay: pedir a cada paso solo serviría para cancelarlo.
        let mut cambio = self.hojeo.cambia();
        // Las de al lado solo se montan mientras la cámara va de una a otra.
        cambio |= self.de_camino.get() != self.camara.se_mueve();
        self.pedir_enteras(s);
        // Hasta que hay algo colocado no se sabe qué sobra.
        if std::mem::take(&mut self.recien_puesta) && self.lupa {
            self.mover_lupa(self.puntero);
        }
        if self.revisar && self.en_su_sitio() && !self.tableros[1].puestos.is_empty() {
            self.revisar = false;
            cambio |= self.planear(s);
        }
        self.pedir_minis(s);
        // En una tira larga solo está montado lo de alrededor.
        let ve = self.camara.visible();
        cambio | ((ve[1] - self.pintado_en.get()).abs() > ve[3] * 0.6)
    }

    /// Decide qué se pide, qué ya no hace falta y qué se suelta.
    fn planear(&mut self, s: &mut State) -> bool {
        let quiere = self.quiere();
        self.pidiendo.retain(|p| {
            let sigue = quiere.iter().any(|q| q.es(&p.que));
            if !sigue {
                p.cancelador.cancelar();
            }
            sigue
        });
        let antes = self.puestas.len();
        let hojas: Vec<usize> = quiere.iter().map(|q| q.hoja).collect();
        // De lo que se mira, lo que hay vale hasta que llegue lo suyo; lo demás se suelta.
        self.puestas.retain(|p| hojas.contains(&p.hoja));
        for q in quiere {
            self.pedir(s, q);
        }
        self.puestas.len() != antes
    }

    fn quiere(&self) -> Vec<Pedido> {
        let mut quiere = Vec::new();
        let ve = self.camara.visible();
        // En una tira larga, solo lo de esta pantalla y las de al lado.
        let cerca = |p: &&Puesto, pantallas: f32| {
            let margen = ve[3] * pantallas;
            p.donde[1] < ve[1] + ve[3] + margen && p.donde[1] + p.donde[3] > ve[1] - margen
        };
        let [antes, ahora, despues] = &self.tableros;
        for p in ahora.puestos.iter().filter(|p| cerca(p, 0.0)) {
            quiere.extend(self.base(p, self.cuadro, Urgencia::Ya));
            if self.de_cerca() {
                quiere.extend(self.trozo(p, ve));
            }
        }
        for p in self.encima.iter().flat_map(|(t, _)| &t.puestos) {
            quiere.extend(self.base(p, 0, Urgencia::Ya));
            if self.de_cerca() {
                quiere.extend(self.trozo(p, ve));
            }
        }
        let vecinas = ahora.puestos.iter().filter(|p| cerca(p, 1.5));
        for p in vecinas
            .chain(&despues.puestos)
            .chain(&antes.puestos)
            .chain(&self.lejanas)
        {
            if let Some(q) = self.base(p, 0, Urgencia::Pronto)
                && !quiere.iter().any(|x| x.es(&q))
            {
                quiere.push(q);
            }
        }
        quiere
    }

    fn retoque_de(&self, hoja: usize) -> Retoque {
        let (cual, r) = self.retoque;
        if cual == hoja { r } else { Retoque::default() }
    }

    /// Hay algo pedido de esa hoja.
    pub fn pidiendo_de(&self, hoja: usize) -> bool {
        self.pidiendo.iter().any(|p| p.que.hoja == hoja)
    }

    /// Lo que se ve de una hoja sin acercarse, punto por punto.
    fn base(&self, p: &Puesto, cuadro: u32, urgencia: Urgencia) -> Option<Pedido> {
        self.hojas.get(p.hoja)?;
        let (w, h) = (p.donde[2] * self.densidad, p.donde[3] * self.densidad);
        let (w, h) = if p.giro % 2 == 1 { (h, w) } else { (w, h) };
        // Una página larguísima no cabe a lo alto: se pide más pequeña y de cerca se afina.
        let k = (LADO_MAXIMO / w.max(h)).min(1.0);
        Some(Pedido {
            hoja: p.hoja,
            cuadro,
            zona: p.zona,
            px: [w, h].map(|n| (n * k).round().max(1.0) as u32),
            retoque: self.retoque_de(p.hoja),
            urgencia,
        })
    }

    /// Lo que se ve de una hoja al acercarse, si de cerca tiene más que enseñar.
    fn trozo(&self, p: &Puesto, [vx, vy, vw, vh]: [f32; 4]) -> Option<Pedido> {
        let hoja = self.hojas.get(p.hoja)?;
        let medida = hoja.medida?;
        let [x, y, w, h] = p.donde;
        let (aw, ah) = (vw * ALREDEDOR, vh * ALREDEDOR);
        let (x0, x1) = ((vx - aw).max(x), (vx + vw + aw).min(x + w));
        let (y0, y1) = ((vy - ah).max(y), (vy + vh + ah).min(y + h));
        if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
            return None;
        }
        let ve = [(x0 - x) / w, (y0 - y) / h, (x1 - x0) / w, (y1 - y0) / h];
        let [zx, zy, zw, zh] = sin_postura(ve, p.giro, p.espejo);
        let zona = [
            p.zona[0] + zx * p.zona[2],
            p.zona[1] + zy * p.zona[3],
            zw * p.zona[2],
            zh * p.zona[3],
        ];
        let k = self.camara.destino.zoom * self.densidad;
        let (pw, ph) = ((x1 - x0) * k, (y1 - y0) * k);
        let (pw, ph) = if p.giro % 2 == 1 { (ph, pw) } else { (pw, ph) };
        // Más puntos de los que tiene no los hay: a partir de ahí se amplía al pintar.
        let suyos = if hoja.trazos {
            1.0
        } else {
            (zona[2] * medida[0] / pw).max(1.0 / 4096.0)
        };
        let k = suyos.min(1.0).min(LADO_MAXIMO / pw.max(ph));
        let base = self.base(p, 0, Urgencia::Ya)?;
        let mejora = pw * k / zona[2] > base.px[0] as f32 / p.zona[2] * 1.02;
        mejora.then(|| Pedido {
            hoja: p.hoja,
            cuadro: self.cuadro,
            zona,
            px: [pw, ph].map(|n| (n * k).round().max(1.0) as u32),
            retoque: base.retoque,
            urgencia: Urgencia::Ya,
        })
    }

    fn pedir(&mut self, s: &mut State, q: Pedido) {
        let hay = self.puestas.iter().any(|p| {
            (p.hoja, p.cuadro, p.imagen.mide) == (q.hoja, q.cuadro, q.px)
                && p.zona == q.zona
                && p.retoque == q.retoque
        });
        if hay || self.pidiendo.iter().any(|p| p.que.es(&q)) {
            return;
        }
        let Some(doc) = self.abierto(s, q.hoja) else {
            return;
        };
        let Some(hoja) = self.hojas.get(q.hoja).filter(|h| h.fallo.is_none()) else {
            return;
        };
        let que = Pintar {
            pagina: hoja.numero,
            cuadro: q.cuadro,
            zona: dentro(q.zona),
            ancho: q.px[0],
            alto: q.px[1],
            retoque: q.retoque,
        };
        let espera = doc.pintar(que, q.urgencia);
        self.ultimo += 1;
        let id = self.ultimo;
        self.pidiendo.push(Pidiendo {
            id,
            que: q,
            cancelador: espera.cancelador(),
        });
        avisar(s, move || {
            let hecho = espera
                .esperar()
                .and_then(|l| Cuadro::de(&l).map_err(|_| Fallo::Demasiado));
            Box::new(Suceso::Pintada(id, hecho))
        });
    }

    /// El archivo de una hoja, si ya está abierto. Si no, lo va abriendo: el disco puede estar dormido.
    fn abierto(&mut self, s: &mut State, cual: usize) -> Option<Documento> {
        let hoja = self.hojas.get_mut(cual)?;
        match &hoja.de {
            De::Abierto(doc) => return Some(doc.clone()),
            De::Pendiente | De::Nada => return None,
            De::Archivo(_) => {}
        }
        let De::Archivo(ruta) = std::mem::replace(&mut hoja.de, De::Pendiente) else {
            return None;
        };
        let Some(taller) = self.taller.clone() else {
            hoja.fallo = Some(t!("no se puede leer desde aquí").to_owned());
            return None;
        };
        avisar(s, move || {
            let abierta = taller::abrir(&taller, &ruta)
                .map_err(undaload_engines::fallos::en_frase)
                .and_then(|doc| {
                    let indice = doc.indice().esperar().map_err(|f| f.to_string())?;
                    Ok((doc, indice.clase == taller::Clase::Svg))
                });
            Box::new(Suceso::Abierta(cual, abierta))
        });
        None
    }

    /// Pregunta lo que miden unas hojas del mismo archivo.
    pub fn medir(&mut self, s: &mut State, cuales: Vec<usize>, urgencia: Urgencia) {
        let Some(De::Abierto(doc)) = cuales
            .first()
            .and_then(|c| self.hojas.get(*c))
            .map(|h| &h.de)
        else {
            return;
        };
        let numeros = cuales.iter().map(|c| self.hojas[*c].numero).collect();
        let espera = doc.medidas(numeros, urgencia);
        avisar(s, move || {
            Box::new(Suceso::Medidas(cuales, espera.esperar()))
        });
    }

    /// Se queda con lo que era para ella. Lo demás lo devuelve. Dentro, si han cambiado las medidas: hay que
    /// volver a colocar.
    pub fn recibir(&mut self, s: &mut State, noticia: Noticia) -> Result<bool, Noticia> {
        let suceso = *noticia.downcast::<Suceso>()?;
        Ok(match suceso {
            Suceso::Abierta(cual, Ok((doc, trazos))) => {
                if let Some(h) = self.hojas.get_mut(cual) {
                    h.de = De::Abierto(doc);
                    h.trazos = trazos;
                }
                self.medir(s, vec![cual], Urgencia::Ya);
                self.revisar = true;
                false
            }
            Suceso::Abierta(cual, Err(motivo)) => {
                self.falla(cual, motivo);
                true
            }
            Suceso::Medidas(cuales, Ok(medidas)) => {
                for (cual, medida) in cuales.into_iter().zip(medidas) {
                    match (medida, self.hojas.get_mut(cual)) {
                        (Some(m), Some(h)) => h.medida = Some([m.ancho.max(1.0), m.alto.max(1.0)]),
                        (None, _) => self.falla(cual, Fallo::Danado.to_string()),
                        (_, None) => {}
                    }
                }
                self.revisar = true;
                true
            }
            Suceso::Medidas(_, Err(Fallo::Cancelado)) => false,
            Suceso::Medidas(cuales, Err(fallo)) => {
                for cual in cuales {
                    self.falla(cual, fallo.to_string());
                }
                true
            }
            Suceso::Pintada(id, hecho) => {
                let Some(i) = self.pidiendo.iter().position(|p| p.id == id) else {
                    return Ok(false);
                };
                let q = self.pidiendo.remove(i).que;
                match hecho {
                    Ok(imagen) => self.llega(q, imagen),
                    Err(Fallo::Cancelado) => {}
                    // Lo de cerca que no sale se queda como estaba.
                    Err(_) if self.puestas.iter().any(|p| p.hoja == q.hoja) => {}
                    Err(fallo) => self.falla(q.hoja, fallo.to_string()),
                }
                false
            }
            Suceso::Entera(cual, hecha) => {
                if let Some(suya) = self.enteras.iter_mut().find(|(c, _)| *c == cual) {
                    suya.1 = hecha;
                }
                false
            }
            Suceso::Mini(cual, mini) => {
                self.minis_pidiendo.retain(|c| *c != cual);
                self.minis.insert(cual, mini);
                false
            }
        })
    }

    pub(super) fn falla(&mut self, cual: usize, motivo: String) {
        if let Some(h) = self.hojas.get_mut(cual) {
            h.fallo = Some(motivo);
            // Su sitio se queda: el resto no se descoloca. De una foto sola se ve a su tamaño, y ahí se tiene que leer.
            h.medida.get_or_insert([800.0, 1200.0]);
        }
    }

    fn llega(&mut self, q: Pedido, imagen: Cuadro) {
        let entera = |zona: &[f32; 4]| zona[2] * zona[3];
        // Sustituye a lo que enseñaba lo mismo o menos; lo que cubre más se queda debajo.
        self.puestas.retain(|p| {
            let el_mismo = p.cuadro == q.cuadro && p.retoque == q.retoque;
            p.hoja != q.hoja || entera(&p.zona) > entera(&q.zona) * 1.001 && el_mismo
        });
        self.puestas.push(Puesta {
            hoja: q.hoja,
            cuadro: q.cuadro,
            zona: q.zona,
            retoque: q.retoque,
            imagen,
        });
    }

    /// Pone una imagen sin pasar por el taller: las escenas y los cuadros de una animación.
    pub fn poner_imagen(&mut self, hoja: usize, cuadro: u32, imagen: Cuadro) {
        let q = Pedido {
            hoja,
            cuadro,
            zona: [0.0, 0.0, 1.0, 1.0],
            px: imagen.mide,
            retoque: Retoque::default(),
            urgencia: Urgencia::Ya,
        };
        self.llega(q, imagen);
    }

    pub fn poner_mini(&mut self, hoja: usize, mini: Pixels) {
        self.minis.insert(hoja, Some(mini));
    }

    pub fn mini(&self, hoja: usize) -> Option<&Pixels> {
        self.minis.get(&hoja)?.as_ref()
    }

    /// Pide las miniaturas que se están viendo y no se tienen, de unas pocas en unas pocas.
    fn pedir_minis(&mut self, s: &mut State) {
        let (desde, hasta) = self.minis_a_la_vista.get();
        if desde >= hasta {
            return;
        }
        if self.minis.len() > MINIS {
            let lejos = |c: usize| c + MINIS / 4 < desde || c > hasta + MINIS / 4;
            self.minis.retain(|c, _| !lejos(*c));
        }
        for cual in desde..hasta.min(self.hojas.len()) {
            if self.minis_pidiendo.len() >= MINIS_A_LA_VEZ {
                return;
            }
            if self.minis.contains_key(&cual) || self.minis_pidiendo.contains(&cual) {
                continue;
            }
            let Some(doc) = self.abierto(s, cual) else {
                continue;
            };
            let hoja = &self.hojas[cual];
            let Some([w, h]) = hoja.medida.filter(|_| hoja.fallo.is_none()) else {
                continue;
            };
            let k = MINI / w.max(h);
            let px = [w, h].map(|n| (n * k).round().max(1.0) as u32);
            let espera = doc.pintar(Pintar::entera(hoja.numero, px[0], px[1]), Urgencia::DeFondo);
            self.minis_pidiendo.push(cual);
            avisar(s, move || {
                let mini = espera.esperar().ok().and_then(|l| lamina::mini(&l));
                Box::new(Suceso::Mini(cual, mini))
            });
        }
    }
}

/// Deshace en un trozo el giro y el espejo con los que se ve: da el de la hoja tal como está guardada.
pub(super) fn sin_postura([x, y, w, h]: [f32; 4], giro: u8, espejo: bool) -> [f32; 4] {
    let mut z = [x, y, w, h];
    for _ in 0..giro % 4 {
        // Un cuarto de vuelta hacia atrás.
        z = [z[1], 1.0 - z[0] - z[2], z[3], z[2]];
    }
    if espejo {
        z[0] = 1.0 - z[0] - z[2];
    }
    z
}

/// La misma zona sin que el redondeo la saque de la hoja.
fn dentro([x, y, w, h]: [f32; 4]) -> [f64; 4] {
    let (x, y) = (
        f64::from(x).clamp(0.0, 0.999_999),
        f64::from(y).clamp(0.0, 0.999_999),
    );
    [
        x,
        y,
        f64::from(w).min(1.0 - x).max(1e-5),
        f64::from(h).min(1.0 - y).max(1e-5),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesa(medida: [f32; 2], donde: [f32; 4], giro: u8) -> Mesa {
        let mut m = Mesa::nueva(
            &State::default(),
            vec![Hoja {
                nombre: "a".to_owned(),
                de: De::Nada,
                numero: 0,
                medida: Some(medida),
                trazos: false,
                fallo: None,
            }],
        );
        m.ventana.set([1000.0, 800.0]);
        let puesto = Puesto {
            hoja: 0,
            donde,
            zona: [0.0, 0.0, 1.0, 1.0],
            giro,
            espejo: false,
        };
        let tablero = Tablero {
            puestos: vec![puesto],
            mide: [donde[2], donde[3]],
        };
        m.poner(
            [Tablero::default(), tablero, Tablero::default()],
            Vec::new(),
            false,
        );
        m.encajar(false, true);
        m
    }

    /// Decía «24650 %» de una página que no se podía leer.
    #[test]
    fn la_que_no_se_puede_leer_no_dice_a_que_tamano_se_ve() {
        let mut m = mesa([2.0, 3.0], [0.0, 0.0, 493.0, 739.5], 0);
        m.falla(0, "no se puede leer desde aquí".to_owned());
        assert_eq!(m.tamano(), None);
        // Pedirle un tamaño tampoco la mueve.
        let antes = m.camara.destino.zoom;
        m.a_tamano(1.0, None, true);
        assert_eq!(m.camara.destino.zoom.to_bits(), antes.to_bits());
    }

    #[test]
    fn se_pide_justo_lo_que_se_ve() {
        let mut m = mesa([4000.0, 3200.0], [0.0, 0.0, 1000.0, 800.0], 0);
        let quiere = m.quiere();
        assert_eq!((quiere.len(), quiere[0].px), (1, [2000, 1600]));
        assert_eq!(m.tamano(), Some(0.5));
        // Al 100 % se pide además el trozo que se ve, a un punto por píxel.
        m.a_tamano(1.0, None, true);
        let quiere = m.quiere();
        let trozo = quiere[1];
        assert!(
            (trozo.px[0] as f32 / trozo.zona[2] - 4000.0).abs() < 4.0,
            "{trozo:?}"
        );
        assert!(trozo.zona[0] > 0.0 && trozo.zona[2] < 1.0);
        // De más cerca no hay más puntos: se pide lo mismo, no más grande.
        m.a_tamano(8.0, None, true);
        let trozo = m.quiere()[1];
        assert!(
            (trozo.px[0] as f32 / trozo.zona[2] - 4000.0).abs() < 20.0,
            "{trozo:?}"
        );
    }

    #[test]
    fn una_foto_pequena_no_pide_mas_de_cerca() {
        let mut m = mesa([500.0, 400.0], [0.0, 0.0, 1000.0, 800.0], 0);
        m.acercar(6.0, None, true);
        assert_eq!(m.quiere().len(), 1);
    }

    #[test]
    fn girada_se_pide_el_trozo_que_toca() {
        // Tumbada, y se mira arriba a la derecha: de pie es arriba a la izquierda.
        let m = {
            let mut m = mesa([3200.0, 4000.0], [0.0, 0.0, 1000.0, 800.0], 1);
            m.a_tamano(2.0, Some([1000.0, 0.0]), true);
            m
        };
        let trozo = m.quiere()[1];
        assert!(trozo.zona[0] < 0.01 && trozo.zona[1] < 0.01, "{trozo:?}");
        assert_eq!(
            sin_postura([0.75, 0.0, 0.25, 0.5], 1, false),
            [0.0, 0.0, 0.5, 0.25]
        );
        assert_eq!(
            sin_postura([0.0, 0.0, 0.25, 0.5], 2, false),
            [0.75, 0.5, 0.25, 0.5]
        );
        assert_eq!(
            sin_postura([0.0, 0.0, 0.25, 0.5], 0, true),
            [0.75, 0.0, 0.25, 0.5]
        );
    }

    #[test]
    fn lo_que_llega_sustituye_a_lo_que_ensenaba_lo_mismo() {
        let mut m = mesa([400.0, 320.0], [0.0, 0.0, 1000.0, 800.0], 0);
        let imagen = |n| Cuadro::inventado(n, n, vec![0; (n * n * 4) as usize]);
        m.poner_imagen(0, 0, imagen(2));
        m.poner_imagen(0, 0, imagen(4));
        assert_eq!(m.puestas.len(), 1);
        let trozo = Pedido {
            hoja: 0,
            cuadro: 0,
            zona: [0.0, 0.0, 0.5, 0.5],
            px: [8, 8],
            retoque: Retoque::default(),
            urgencia: Urgencia::Ya,
        };
        m.llega(trozo, imagen(8));
        assert_eq!(m.puestas.len(), 2, "la entera se queda debajo del trozo");
        m.poner_imagen(0, 0, imagen(16));
        assert_eq!(
            m.puestas.len(),
            1,
            "al cambiar de tamaño, el trozo de antes sobra"
        );
    }
}
