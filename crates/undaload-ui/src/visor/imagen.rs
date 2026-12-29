//! El visor de imágenes: una carpeta entera con las flechas, de cerca hasta ver los puntos, y lo que se suele
//! hacer con una foto. Lo que se guarda, se copia o se pone de fondo es siempre una copia hecha de nuevo.

mod retocar;
mod sistema;
mod vista;

pub(crate) use sistema::poner_de_fondo;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rune::{Key, KeyEvent, Tx};
use undaload_engines::store::Marca;
use undaload_engines::taller::{Detalle, Documento, Fallo, Formato, Guardar, Pintar, Urgencia};

use super::documento::imprenta;
use super::lamina::Cuadro;
use super::mandos::FICHA_AL_LADO;
use super::mesa::{De, Gestos, Hoja, Mesa, Puesto, Tablero, de_un_toque};
use super::regreso::Regreso;
use super::{Noticia, Partes, Pase, Visor, avisar};
use crate::descarga::Que;
use crate::errores::Sujeto;
use crate::menus::Linea;
use crate::state::{State, Tono};
use crate::vista::Lienzo;
use retocar::Retocando;

/// Segundos que se ve cada una en el pase.
const PASE: f64 = 4.0;
const LETRERO: f64 = 1.6;
const DE_CADA_TOQUE: f32 = 1.25;
/// Memoria que se dedica a los cuadros de una animación.
const CUADROS: usize = 256 << 20;
/// Cuadros que se piden por delante.
const POR_DELANTE: u32 = 4;
/// Lado mayor de lo que se pone de fondo: la pantalla más grande.
const LADO_DE_COPIA: u32 = 6016;
/// Lo más que se deja en el portapapeles: es lo que admite Rune.
const PORTAPAPELES: usize = 32 << 20;
/// Lo menos que mide un recorte, en partes de la foto.
const RECORTE_MINIMO: f32 = 0.02;

const ENTERA: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

#[derive(Debug)]
pub(super) struct Imagen {
    pub(super) mesa: Mesa,
    /// Es de una ficha: está en memoria y no hay archivo que guardar, tirar o convertir.
    pub(super) solo_muestra: bool,
    va: usize,
    /// Cuartos de vuelta y espejo: solo de la que se ve, y sin tocar el archivo.
    giro: u8,
    espejo: bool,
    pub(super) detalles: HashMap<usize, Result<Detalle, String>>,
    preguntando: Option<usize>,
    /// La tira de miniaturas está a la vista.
    tira: bool,
    panel: Option<Panel>,
    regreso: Regreso,
    /// Cuándo toca la siguiente en el pase.
    pase: Option<f64>,
    comparar: Option<Comparar>,
    /// Lo que se va a recortar, en partes de lo que se ve.
    recorte: Option<[f32; 4]>,
    /// Y lo que se le cambia mientras se recorta.
    retocando: Retocando,
    guardar: Guardado,
    /// Se está escribiendo una copia.
    guardando: bool,
    anima: Option<Anima>,
    letrero: Option<(String, f64)>,
    recolocar: bool,
    ventana: [f32; 2],
    /// Una copia lista para el portapapeles.
    copiada: Option<Vec<u8>>,
    /// Una copia lista para el escritorio.
    de_fondo: Option<PathBuf>,
    /// Puesto en cola para decirlo cuando haya reloj.
    por_decir: Option<String>,
}

/// La clave del panel de guardar.
const GUARDAR: &str = "guardar-imagen";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Panel {
    Ficha,
    Guardar,
}

/// Con qué otra se compara, y por dónde va la raya que las separa, de cero a uno de la ventana.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Comparar {
    con: usize,
    raya: f32,
}

/// Cómo se guarda una copia.
#[derive(Clone, Copy, Debug)]
struct Guardado {
    formato: Formato,
    calidad: f32,
    /// Lado mayor; nada es el suyo.
    lado: Option<u32>,
}

/// Una que se mueve.
#[derive(Debug)]
struct Anima {
    tiempos: Vec<f32>,
    /// Veces que se repite; cero es siempre.
    vueltas: u32,
    van: u32,
    toca: f64,
    parada: bool,
    hechos: HashMap<u32, Cuadro>,
    pidiendo: Vec<u32>,
    /// A qué tamaño se han pedido.
    px: [u32; 2],
}

enum Suceso {
    Detalle(usize, Box<Result<Detalle, Fallo>>),
    Cuadro(usize, u32, [u32; 2], Result<Cuadro, String>),
    Guardada(PathBuf, Result<(), String>),
    Copiada(Result<Vec<u8>, String>),
    DeFondo(Result<PathBuf, String>),
    /// Lista para la impresora, con su nombre.
    ParaImprimir(String, Result<Vec<u8>, String>),
    Tirada(usize, Result<(), String>),
}

pub(super) fn nuevo(s: &mut State, pase: &Pase) -> Box<dyn Visor> {
    let hojas = pase.hermanos.iter().map(|ruta| hoja_de(ruta)).collect();
    Box::new(Imagen::con(s, hojas, pase.puesto))
}

pub(super) fn hoja_de(ruta: &Path) -> Hoja {
    let nombre = ruta.file_name().unwrap_or_default();
    Hoja {
        nombre: nombre.to_string_lossy().into_owned(),
        de: De::Archivo(ruta.to_owned()),
        numero: 0,
        medida: None,
        trazos: false,
        fallo: None,
    }
}

/// De cuánto a cuánto se agranda para que quepa entera. Si `puede` y le falta menos del 2 % para llenar la ventana,
/// la llena: una raya de cinco puntos a cada lado parece un descuido.
fn llena_o_cabe([ancho, alto]: [f32; 2], puede: bool) -> f32 {
    let (cabe, llena) = (ancho.min(alto), ancho.max(alto));
    if puede && llena < cabe * 1.02 {
        llena
    } else {
        cabe
    }
}

impl Imagen {
    pub(super) fn con(s: &State, hojas: Vec<Hoja>, va: usize) -> Self {
        Self {
            tira: hojas.len() > 1,
            mesa: Mesa::nueva(s, hojas),
            solo_muestra: false,
            va,
            giro: 0,
            espejo: false,
            detalles: HashMap::new(),
            preguntando: None,
            panel: None,
            regreso: Regreso::default(),
            pase: None,
            comparar: None,
            recorte: None,
            retocando: Retocando::default(),
            guardar: Guardado {
                formato: Formato::Jpeg,
                calidad: 0.9,
                lado: None,
            },
            guardando: false,
            anima: None,
            letrero: None,
            recolocar: true,
            ventana: [0.0; 2],
            copiada: None,
            de_fondo: None,
            por_decir: None,
        }
    }

    /// La de una ficha, que no está en el disco.
    pub(super) fn de_muestra(s: &State, hoja: Hoja, cuadro: Cuadro) -> Self {
        let mut imagen = Self::con(s, vec![hoja], 0);
        imagen.solo_muestra = true;
        imagen.mesa.poner_imagen(0, 0, cuadro);
        imagen
    }

    /// Como la quiere una escena.
    pub(super) fn muestra(&mut self, escena: super::muestras::EscenaImagen) {
        use super::muestras::EscenaImagen as E;
        match escena {
            E::Entera => {}
            E::Ficha => self.panel = Some(Panel::Ficha),
            E::Comparar => self.comparar = Some(Comparar { con: 4, raya: 0.5 }),
            E::Recortar => self.recorte = Some([0.12, 0.1, 0.6, 0.72]),
            E::Color => {
                self.recorte = Some(ENTERA);
                self.retocando.pestana = retocar::Pestana::Color;
                self.retocando.retoque.luz = 0.3;
                self.retocando.retoque.calidez = -0.15;
            }
            E::Guardar => self.panel = Some(Panel::Guardar),
        }
    }

    fn cuantas(&self) -> usize {
        self.mesa.hojas.len()
    }

    fn doc(&self) -> Option<Documento> {
        match &self.mesa.hojas.get(self.va)?.de {
            De::Abierto(doc) => Some(doc.clone()),
            _ => None,
        }
    }

    fn detalle(&self) -> Option<&Detalle> {
        self.detalles.get(&self.va)?.as_ref().ok()
    }

    /// La foto en medio de la ventana. Una más pequeña que ella no se estira: se ve a su tamaño.
    fn tablero(&self, cual: usize, giro: u8, espejo: bool) -> Tablero {
        let [vw, vh] = self.mesa.ventana();
        let d = self.mesa.densidad();
        let Some([w, h]) = self.mesa.mide(cual, ENTERA, giro) else {
            return Tablero::default();
        };
        if vw < 1.0 || vh < 1.0 {
            return Tablero::default();
        }
        let trazos = self.mesa.hojas[cual].trazos;
        let cabe = llena_o_cabe([vw / w, vh / h], self.recorte.is_none());
        let k = if trazos { cabe } else { cabe.min(1.0 / d) };
        let lado = |n: f32| ((n * k * d).round() / d).max(1.0 / d);
        let mide = [lado(w), lado(h)];
        Tablero {
            puestos: vec![Puesto {
                hoja: cual,
                donde: [0.0, 0.0, mide[0], mide[1]],
                zona: ENTERA,
                giro,
                espejo,
            }],
            mide,
        }
    }

    fn colocar(&mut self) {
        self.recolocar = false;
        self.ventana = self.mesa.ventana();
        let de = |i: Option<usize>| {
            i.filter(|i| *i < self.cuantas())
                .map_or_else(Tablero::default, |i| self.tablero(i, 0, false))
        };
        let ahora = self.tablero(self.va, self.giro, self.espejo);
        let lejanas = de(Some(self.va + 2)).puestos;
        let tableros = [de(self.va.checked_sub(1)), ahora, de(Some(self.va + 1))];
        let encima = self.comparar.and_then(|c| {
            let mide = tableros[1].mide;
            let mut otra = self.tablero(c.con, 0, false);
            let p = otra.puestos.first_mut()?;
            // Dentro del mismo sitio que la primera, para que lo mismo caiga en lo mismo.
            let k = (mide[0] / p.donde[2]).min(mide[1] / p.donde[3]);
            let (w, h) = (p.donde[2] * k, p.donde[3] * k);
            p.donde = [(mide[0] - w) / 2.0, (mide[1] - h) / 2.0, w, h];
            otra.mide = mide;
            Some((otra, c.raya))
        });
        let primera = self.mesa.ahora().puestos.is_empty();
        self.mesa.poner(tableros, lejanas, false);
        self.mesa.poner_encima(encima);
        if primera || self.recorte.is_some() {
            self.a_recortar(true);
        }
    }

    fn ir(&mut self, s: &State, pase: &mut Pase, a: usize, entra: Option<i32>) {
        if a == self.va || a >= self.cuantas() {
            return;
        }
        self.va = a;
        // El escenario sabe siempre cuál es: su título, enseñarla en el Finder, por dónde se iba.
        pase.puesto = a;
        pase.titulo = super::titulo(pase.ruta());
        self.giro = 0;
        self.espejo = false;
        self.comparar = None;
        self.sin_retocar();
        self.anima = None;
        self.mesa.cuadro = 0;
        self.colocar();
        self.mesa.encajar(false, true);
        match entra {
            Some(hacia) if !s.oceano.quieto.get() => self.mesa.entrar(hacia),
            _ => self.mesa.sin_paso(),
        }
    }

    fn avanzar(&mut self, s: &State, pase: &mut Pase, hacia: i32, entra: bool) -> bool {
        let Some(a) = self
            .va
            .checked_add_signed(hacia as isize)
            .filter(|a| *a < self.cuantas())
        else {
            return false;
        };
        self.ir(s, pase, a, entra.then_some(hacia));
        true
    }

    fn girar(&mut self, cuartos: u8) {
        // En espejo, la derecha es la izquierda.
        self.giro = (self.giro + cuartos) % 4;
        if let Some(r) = &mut self.recorte {
            *r = ENTERA;
        }
        self.colocar();
        self.a_recortar(true);
    }

    fn voltear(&mut self) {
        // Se le da la vuelta a lo que se ve: con ella tumbada, eso es girar al revés.
        self.espejo = !self.espejo;
        self.giro = (4 - self.giro) % 4;
        self.colocar();
    }

    fn decir(&mut self, tx: &Tx, que: impl Into<String>) {
        self.letrero = Some((que.into(), tx.clock() + LETRERO));
    }

    fn abrir_panel(&mut self, tx: &mut Tx, panel: Panel) {
        self.panel = (self.panel != Some(panel)).then_some(panel);
        if self.panel.is_some() {
            let clave = match panel {
                Panel::Ficha => FICHA_AL_LADO,
                Panel::Guardar => GUARDAR,
            };
            self.regreso.abrir(tx, clave);
        }
        if panel == Panel::Guardar
            && self.panel.is_some()
            && self.detalle().is_some_and(|d| d.transparente)
        {
            // JPEG la dejaría sobre blanco.
            self.guardar.formato = Formato::Png;
        }
    }

    fn alternar_pase(&mut self, tx: &Tx) {
        if self.pase.take().is_some() {
            self.decir(tx, t!("Pase parado"));
        } else if self.cuantas() > 1 {
            self.pase = Some(tx.clock() + PASE);
            self.panel = None;
            self.comparar = None;
            self.sin_retocar();
            self.ver_si_llena();
            self.decir(tx, t!("Pase de diapositivas"));
        }
    }

    fn alternar_comparar(&mut self, tx: &Tx) {
        if self.comparar.take().is_some() {
            self.recolocar = true;
            return;
        }
        let con = if self.va + 1 < self.cuantas() {
            self.va + 1
        } else if self.va > 0 {
            self.va - 1
        } else {
            self.decir(tx, t!("No hay otra con la que compararla"));
            return;
        };
        self.sin_retocar();
        self.pase = None;
        self.comparar = Some(Comparar { con, raya: 0.5 });
        self.recolocar = true;
    }

    fn alternar_recorte(&mut self, s: &State) {
        if self.recorte.is_some() {
            self.sin_retocar();
        } else {
            self.comparar = None;
            self.pase = None;
            self.panel = None;
            // Entera: quien solo quiera cambiar la luz no pierde los bordes.
            self.recorte = Some(ENTERA);
        }
        self.a_recortar(s.oceano.quieto.get());
        self.ver_si_llena();
    }

    /// Al recortar cabe entera, y al dejarlo puede volver a llenar la ventana: ver [`llena_o_cabe`].
    fn ver_si_llena(&mut self) {
        let mide = self.tablero(self.va, self.giro, self.espejo).mide;
        self.recolocar |= mide != self.mesa.ahora().mide;
    }

    /// Entera y entre los controles, para llegar a todas las asas; al acabar, como estaba.
    fn a_recortar(&mut self, de_golpe: bool) {
        if self.recorte.is_none() {
            self.mesa.encajar(false, de_golpe);
            return;
        }
        let abajo = if self.tira && self.cuantas() > 1 {
            super::mandos::CON_MINIS
        } else {
            super::mandos::SIN_MINIS
        };
        let [w, h] = self.mesa.ahora().mide;
        // En una ventana ancha el panel va a un lado; en una estrecha, debajo.
        let (debajo, al_lado) = if self.mesa.ventana()[0] < crate::vista::ANCHO_COMPACTO {
            (retocar::ALTO, 24.0)
        } else {
            (0.0, retocar::DE_LADO)
        };
        let hueco = [
            crate::vista::CABECERA + 16.0,
            al_lado,
            abajo + 40.0 + debajo,
            24.0,
        ];
        self.mesa.llevar_a([0.0, 0.0, w, h], hueco, de_golpe);
    }

    /// Mueve la raya que separa las que se comparan, en partes de la ventana.
    fn mover_raya(&mut self, cuanto: f32) {
        if let Some(c) = &mut self.comparar {
            c.raya = (c.raya + cuanto).clamp(0.0, 1.0);
            self.mesa.poner_raya(c.raya);
        }
    }

    /// Mueve un borde del recorte, o el recorte entero.
    fn mover_recorte(&mut self, asa: Asa, dx: f32, dy: f32) {
        let Some(r) = &mut self.recorte else { return };
        *r = asa.mover(*r, dx, dy);
        if asa != Asa::Dentro {
            self.a_su_proporcion(asa);
        }
    }

    /// Lleva a ese punto de la foto la esquina del recorte que tiene más cerca: recortar sin arrastrar.
    fn recortar_hasta(&mut self, [px, py]: [f32; 2]) {
        let Some([x, y, w, h]) = self.recorte else {
            return;
        };
        let lado = |p: f32, de: f32, mide: f32| {
            if (p - de).abs() <= (p - de - mide).abs() {
                (-1, p - de)
            } else {
                (1, p - de - mide)
            }
        };
        let ((a, dx), (b, dy)) = (lado(px, x, w), lado(py, y, h));
        self.mover_recorte(Asa::Borde(a, b), dx, dy);
    }

    /// Dónde está la foto que se mira, en puntos de la ventana.
    fn foto(&self) -> [f32; 4] {
        let mide = self.mesa.ahora().mide;
        let [vx, vy, vw, _] = self.mesa.visible();
        let k = self.mesa.ventana()[0] / vw;
        [-vx * k, -vy * k, mide[0] * k, mide[1] * k]
    }

    /// La parte que se guarda, como la quiere el taller: antes de girarla.
    fn zona(&self) -> [f64; 4] {
        let r = self.recorte.unwrap_or(ENTERA);
        super::mesa::sin_postura(r, self.giro, self.espejo).map(f64::from)
    }

    fn encargo(&self, formato: Formato, calidad: f32, lado: Option<u32>) -> Guardar {
        let [x, y, w, h] = self.zona();
        let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
        Guardar {
            pagina: self.mesa.hojas[self.va].numero,
            cuadro: self.anima.as_ref().map_or(0, |_| self.mesa.cuadro),
            zona: [x, y, w.min(1.0 - x), h.min(1.0 - y)],
            retoque: self.retocando.retoque,
            giro: self.giro,
            espejo: self.espejo,
            formato,
            calidad,
            lado,
        }
    }

    /// Pregunta dónde y guarda la copia.
    fn guardar_como(&mut self, pase: &Pase, tx: &mut Tx) {
        if self.guardando || self.doc().is_none() {
            return;
        }
        let base = pase
            .ruta()
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        let que = if self.recorte.is_some_and(|r| r != ENTERA) {
            t!("recorte")
        } else {
            t!("copia")
        };
        let extension = self.guardar.formato.extension();
        let opciones = rune::FileDialogOptions {
            file_name: Some(format!("{base} ({que}).{extension}")),
            ..rune::FileDialogOptions::default()
        };
        tx.save_file(
            opciones,
            |s: &mut State, respuesta, tx: &mut Tx| match respuesta {
                Ok(Some(ruta)) => {
                    super::con::<Self>(s, tx, |v, s, pase, _| v.guardar_en(s, pase, ruta));
                }
                Ok(None) => {}
                Err(e) => crate::runtime::sin_selector(s, &e, t!("archivos")),
            },
        );
    }

    fn guardar_en(&mut self, s: &mut State, pase: &Pase, ruta: PathBuf) {
        let Some(doc) = self.doc() else { return };
        // El original no se toca nunca.
        let mismo = |a: &Path, b: &Path| {
            a.canonicalize()
                .ok()
                .is_some_and(|a| Some(a) == b.canonicalize().ok())
        };
        if pase.hermanos.iter().any(|h| mismo(h, &ruta)) {
            s.avisar(
                Tono::Mal(Sujeto::archivo(&ruta)),
                t!("Ese es un original: guárdala con otro nombre"),
            );
            return;
        }
        let Guardado {
            formato,
            calidad,
            lado,
        } = self.guardar;
        let que = self.encargo(formato, calidad, lado);
        self.guardando = true;
        avisar(s, move || {
            let fin = escribir(&doc, que, &ruta);
            Box::new(Suceso::Guardada(ruta, fin))
        });
    }

    /// Deja lista una copia para el portapapeles. Es un PNG hecho aquí: a la otra app no le llega nada de lo que
    /// trajera el archivo.
    fn copiar_al_portapapeles(&mut self, s: &mut State, tx: &Tx) {
        let Some(doc) = self.doc() else {
            self.decir(tx, t!("Esta no se puede copiar"));
            return;
        };
        // Si no cabe, se copia más pequeña.
        let lados = [4096, 2048].map(|l| self.encargo(Formato::Png, 1.0, Some(l)));
        let donde = std::env::temp_dir().join(format!(
            "undaload-copia-{}-{}.png",
            std::process::id(),
            self.va
        ));
        self.decir(tx, t!("Copiando"));
        avisar(s, move || {
            let hacer = |que| {
                escribir(&doc, que, &donde)?;
                std::fs::read(&donde).map_err(|e| undaload_engines::fallos::causa(&e))
            };
            let hecha = match hacer(lados[0]) {
                Ok(datos) if datos.len() > PORTAPAPELES => hacer(lados[1]),
                hecha => hecha,
            };
            let _ = std::fs::remove_file(&donde);
            Box::new(Suceso::Copiada(hecha))
        });
    }

    /// Imprime lo que se ve: recortada, girada y con su luz.
    fn imprimir(&mut self, s: &mut State, pase: &Pase, tx: &Tx) {
        let Some(doc) = self.doc() else {
            self.decir(tx, t!("Esta no se puede imprimir"));
            return;
        };
        let Some(medida) = self.mesa.hojas[self.va].medida else {
            return;
        };
        let que = self.encargo(Formato::Png, 1.0, None);
        let titulo = pase.titulo.clone();
        self.decir(tx, t!("Preparando para imprimir"));
        avisar(s, move || {
            let pdf = imprenta::una_foto(&doc, &que, medida);
            Box::new(Suceso::ParaImprimir(titulo, pdf))
        });
    }

    fn poner_de_fondo(&mut self, s: &mut State, tx: &Tx) {
        let (Some(doc), Some(carpeta)) = (self.doc(), s.entorno.junto_a_ajustes("fondo")) else {
            self.decir(tx, t!("Aquí no se puede cambiar el escritorio"));
            return;
        };
        let que = self.encargo(Formato::Heic, 0.95, Some(LADO_DE_COPIA));
        self.decir(tx, t!("Preparando el fondo"));
        let cuando = crate::consultor::ahora();
        avisar(s, move || {
            Box::new(Suceso::DeFondo(fondo_en(&doc, que, &carpeta, cuando)))
        });
    }

    /// A la Papelera. Lo que viene de una descarga va por su camino, que sabe qué se comparte.
    fn tirar(&mut self, s: &mut State, pase: &Pase, tx: &mut Tx) {
        if let Some(id) = &pase.descarga {
            crate::entregar::hacer(s, id, Que::Quitar, tx);
            return;
        }
        let (cual, ruta) = (self.va, pase.ruta().to_owned());
        let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
        let titulo = if crate::continuar::identificar(&ruta).es_adulta() {
            t!("Mover algo de Adultos a la Papelera").to_owned()
        } else {
            tf!("Mover «{nombre}» a la Papelera")
        };
        let (motores, hilos) = (s.entorno.motores(), s.entorno.asa());
        let buzon = s.entorno.buzon();
        avisar(s, move || {
            let fin = hilos.block_on(motores.tirar(&titulo, vec![ruta]));
            buzon.enviar(crate::runtime::Evento::Biblioteca(
                crate::biblioteca::Noticia::Tirado,
            ));
            Box::new(Suceso::Tirada(
                cual,
                fin.map(drop).map_err(undaload_engines::fallos::en_frase),
            ))
        });
    }

    /// Pide lo que se sabe de la que se ve: hace falta para la ficha y para saber si se mueve.
    fn preguntar(&mut self, s: &mut State) {
        if self.detalles.contains_key(&self.va) || self.preguntando.is_some() {
            return;
        }
        let Some(doc) = self.doc() else { return };
        let cual = self.va;
        self.preguntando = Some(cual);
        let espera = doc.detalle(self.mesa.hojas[cual].numero);
        avisar(s, move || {
            Box::new(Suceso::Detalle(cual, Box::new(espera.esperar())))
        });
    }

    /// Mueve la animación. Dice si ha cambiado el cuadro.
    fn animar(&mut self, s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
        if self.anima.is_none() {
            let Some(d) = self.detalle().filter(|d| d.cuadros.len() > 1) else {
                return false;
            };
            self.anima = Some(Anima {
                tiempos: d.cuadros.clone(),
                vueltas: d.vueltas,
                van: 0,
                toca: 0.0,
                // Con «Reducir movimiento» no se mueve nada que no se pida.
                parada: s.oceano.quieto.get(),
                hechos: HashMap::new(),
                pidiendo: Vec::new(),
                px: [0; 2],
            });
        }
        let doc = self.doc();
        let px = self.mesa.pixeles();
        let (va, numero) = (self.va, self.mesa.hojas[self.va].numero);
        let cuadro = self.mesa.cuadro;
        let (Some(a), Some(doc), Some(px)) = (&mut self.anima, doc, px) else {
            return false;
        };
        if a.px != px {
            a.px = px;
            a.hechos.clear();
            a.pidiendo.clear();
        }
        let hay = a.tiempos.len() as u32;
        let caben = (CUADROS / (px[0] as usize * px[1] as usize * 4).max(1)).max(8) as u32;
        for n in 1..=POR_DELANTE.min(hay - 1) {
            let toca = (cuadro + n) % hay;
            if a.hechos.contains_key(&toca) || a.pidiendo.contains(&toca) {
                continue;
            }
            a.pidiendo.push(toca);
            let espera = doc.pintar(
                Pintar {
                    cuadro: toca,
                    ..Pintar::entera(numero, px[0], px[1])
                },
                Urgencia::Pronto,
            );
            avisar(s, move || {
                let hecho = espera
                    .esperar()
                    .map_err(|f| f.to_string())
                    .and_then(|l| Cuadro::de(&l));
                Box::new(Suceso::Cuadro(va, toca, px, hecho))
            });
        }
        if a.parada || !tx.window_visible() {
            return false;
        }
        if a.toca == 0.0 {
            a.toca = ahora + f64::from(a.tiempos[cuadro as usize]);
        }
        if ahora < a.toca {
            tx.wake_after(Duration::from_secs_f64(a.toca - ahora));
            return false;
        }
        let siguiente = (cuadro + 1) % hay;
        if siguiente == 0 {
            a.van += 1;
            if a.vueltas > 0 && a.van >= a.vueltas {
                a.parada = true;
                return true;
            }
        }
        // Si no ha llegado se espera: saltárselo se nota más.
        let Some(imagen) = a.hechos.get(&siguiente).cloned() else {
            tx.wake_after(Duration::from_millis(8));
            return false;
        };
        a.toca = ahora.max(a.toca) + f64::from(a.tiempos[siguiente as usize]);
        tx.wake_after(Duration::from_secs_f64((a.toca - ahora).max(0.0)));
        // Los que ya han pasado solo se guardan si caben todos.
        if hay > caben {
            a.hechos.remove(&cuadro);
        }
        self.mesa.cuadro = siguiente;
        self.mesa.poner_imagen(va, siguiente, imagen);
        true
    }

    fn alternar_animacion(&mut self, tx: &Tx) {
        let Some(a) = &mut self.anima else { return };
        a.parada = !a.parada;
        a.toca = 0.0;
        if a.vueltas > 0 && a.van >= a.vueltas {
            a.van = 0;
        }
        let parada = a.parada;
        self.decir(
            tx,
            if parada {
                t!("Parada")
            } else {
                t!("En marcha")
            },
        );
    }

    /// Un cuadro adelante o atrás, parándola.
    fn cuadro_a_cuadro(&mut self, hacia: i32) {
        let Some(a) = &mut self.anima else { return };
        a.parada = true;
        a.toca = 0.0;
        let hay = a.tiempos.len() as i64;
        let toca = (i64::from(self.mesa.cuadro) + i64::from(hacia)).rem_euclid(hay) as u32;
        let imagen = a.hechos.get(&toca).cloned();
        self.mesa.cuadro = toca;
        match imagen {
            Some(imagen) => self.mesa.poner_imagen(self.va, toca, imagen),
            None => self.mesa.revisar = true,
        }
    }

    fn recibir_suyo(&mut self, s: &mut State, pase: &mut Pase, suceso: Suceso) {
        match suceso {
            Suceso::Detalle(cual, detalle) => {
                self.preguntando = None;
                self.detalles
                    .insert(cual, (*detalle).map_err(|f| f.to_string()));
            }
            Suceso::Cuadro(va, cuadro, px, hecho) => {
                if va == self.va
                    && let Some(a) = self.anima.as_mut().filter(|a| a.px == px)
                {
                    a.pidiendo.retain(|c| *c != cuadro);
                    match hecho {
                        Ok(imagen) => {
                            a.hechos.insert(cuadro, imagen);
                        }
                        // Un cuadro roto para la animación donde está.
                        Err(_) => a.parada = true,
                    }
                }
            }
            Suceso::Guardada(ruta, fin) => {
                self.guardando = false;
                let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
                match fin {
                    Ok(()) => {
                        self.panel = None;
                        self.sin_retocar();
                        self.a_recortar(true);
                        self.ver_si_llena();
                        self.por_decir = Some(tf!("Guardada: {nombre}"));
                    }
                    Err(motivo) => s.avisar(
                        Tono::Mal(Sujeto::archivo(pase.ruta())),
                        tf!("No se ha guardado: {motivo}"),
                    ),
                }
            }
            Suceso::Copiada(Ok(datos)) => self.copiada = Some(datos),
            Suceso::DeFondo(Ok(ruta)) => self.de_fondo = Some(ruta),
            Suceso::ParaImprimir(titulo, Ok(pdf)) => {
                if let Err(e) = imprenta::mandar(pdf, &titulo) {
                    s.avisar(
                        Tono::Mal(Sujeto::llamado(&titulo)),
                        tf!("No se ha podido imprimir: {e}"),
                    );
                }
            }
            Suceso::ParaImprimir(_, Err(e)) => {
                s.avisar(
                    Tono::Mal(Sujeto::archivo(pase.ruta())),
                    tf!("No se ha podido imprimir: {e}"),
                );
            }
            Suceso::Copiada(Err(motivo)) | Suceso::DeFondo(Err(motivo)) => {
                s.avisar(
                    Tono::Mal(Sujeto::archivo(pase.ruta())),
                    tf!("No se ha podido: {motivo}"),
                );
            }
            Suceso::Tirada(cual, Ok(())) => self.sin(s, pase, cual),
            Suceso::Tirada(_, Err(motivo)) => {
                s.avisar(
                    Tono::Mal(Sujeto::archivo(pase.ruta())),
                    tf!("No se ha podido mover a la Papelera: {motivo}"),
                );
            }
        }
    }

    /// Una ya no está: se pasa a la que ocupa su sitio, o se cierra si era la única.
    fn sin(&mut self, s: &State, pase: &mut Pase, cual: usize) {
        if cual >= self.cuantas() {
            return;
        }
        if self.cuantas() == 1 {
            pase.cerrar();
            return;
        }
        let va = if self.va > cual || self.va + 1 == self.cuantas() {
            self.va.saturating_sub(1)
        } else {
            self.va
        };
        pase.hermanos.remove(cual);
        self.mesa.quitar(cual);
        self.detalles.clear();
        self.por_decir = Some(t!("En la Papelera").to_owned());
        // Otra ocupa su número: hay que ir a ella aunque sea el mismo.
        self.va = usize::MAX;
        self.ir(s, pase, va, None);
    }
}

/// Una asa del recorte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asa {
    Dentro,
    /// Qué bordes mueve: izquierda (-1) o derecha (1), y arriba (-1) o abajo (1).
    Borde(i8, i8),
}

impl Asa {
    fn mover(self, [x, y, w, h]: [f32; 4], dx: f32, dy: f32) -> [f32; 4] {
        let lado = |de: f32, mide: f32, d: f32, que: i8| match que {
            -1 => {
                let a = (de + d).clamp(0.0, de + mide - RECORTE_MINIMO);
                (a, de + mide - a)
            }
            1 => (de, (mide + d).clamp(RECORTE_MINIMO, 1.0 - de)),
            _ => (de, mide),
        };
        match self {
            Self::Dentro => [
                (x + dx).clamp(0.0, 1.0 - w),
                (y + dy).clamp(0.0, 1.0 - h),
                w,
                h,
            ],
            Self::Borde(a, b) => {
                let ((x, w), (y, h)) = (lado(x, w, dx, a), lado(y, h, dy, b));
                [x, y, w, h]
            }
        }
    }
}

/// Escribe una copia al lado de su sitio y la pone en él de una vez. Fuera del hilo de la interfaz.
fn escribir(doc: &Documento, que: Guardar, ruta: &Path) -> Result<(), String> {
    undaload_engines::de_paso::escribir_entero(ruta, "imagen", |archivo| {
        doc.guardar(que, archivo)
            .esperar()
            .map(drop)
            .map_err(|f| f.to_string())
    })
}

/// La copia que se queda de fondo de escritorio, y quita la de antes. Cada una con otro nombre: con el mismo,
/// macOS no se entera de que ha cambiado.
fn fondo_en(doc: &Documento, que: Guardar, carpeta: &Path, cuando: i64) -> Result<PathBuf, String> {
    std::fs::create_dir_all(carpeta).map_err(|e| undaload_engines::fallos::causa(&e))?;
    let ruta = carpeta.join(format!("escritorio-{cuando}.heic"));
    escribir(doc, que, &ruta)?;
    for otra in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
        if otra.path() != ruta {
            let _ = std::fs::remove_file(otra.path());
        }
    }
    Ok(ruta)
}

impl Visor for Imagen {
    fn agua(&self, _: &State) -> bool {
        self.mesa.con_rota()
    }

    fn pintar(&self, s: &State, l: &Lienzo, pase: &Pase) -> Partes {
        vista::pintar(self, s, l, pase)
    }

    fn de_noche(&self) -> bool {
        true
    }

    fn listo(&self) -> bool {
        !self.recolocar && !self.mesa.ahora().puestos.is_empty() && self.mesa.lista()
    }

    fn escapar(&mut self) -> bool {
        if self.panel.take().is_some() {
            return true;
        }
        if self.pase.take().is_some() {
            return true;
        }
        if self.recorte.is_some() {
            self.sin_retocar();
            self.a_recortar(false);
            return true;
        }
        if self.comparar.take().is_some() {
            self.recolocar = true;
            return true;
        }
        if self.mesa.de_cerca() {
            self.mesa.encajar(false, false);
            return true;
        }
        false
    }

    fn orden(&mut self, s: &mut State, pase: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let suya = match &ev.key {
            Key::Text(t) if ev.mods.cmd && !ev.mods.shift => t.to_lowercase(),
            _ => return false,
        };
        let hecho = match suya.as_str() {
            "z" => self.deshacer(),
            "p" if !self.solo_muestra => {
                self.imprimir(s, pase, tx);
                true
            }
            _ => false,
        };
        if hecho {
            tx.request_poll();
        }
        hecho
    }

    fn a_la_vista(&self) -> Vec<(undaload_engines::taller::Documento, u32)> {
        self.mesa.a_la_vista()
    }

    fn tecla(&mut self, s: &mut State, pase: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.solo_muestra {
            match &ev.key {
                Key::Backspace | Key::Delete | Key::Home | Key::End | Key::Enter => return false,
                Key::Text(t)
                    if !matches!(
                        t.to_lowercase().as_str(),
                        "0" | "1" | "2" | "+" | "=" | "-" | "r" | "e"
                    ) =>
                {
                    return false;
                }
                _ => {}
            }
        }
        let quieto = s.oceano.quieto.get();
        let paso = self.mesa.ventana()[1] * 0.14;
        match &ev.key {
            Key::Left | Key::Right | Key::PageUp | Key::PageDown => {
                let hacia = if matches!(ev.key, Key::Right | Key::PageDown) {
                    1
                } else {
                    -1
                };
                if self.pase.is_some() {
                    self.pase = Some(tx.clock() + PASE);
                }
                if !self.avanzar(s, pase, hacia, false) && self.cuantas() > 1 {
                    self.decir(
                        tx,
                        if hacia > 0 {
                            t!("Es la última")
                        } else {
                            t!("Es la primera")
                        },
                    );
                }
                tx.instant();
            }
            Key::Up | Key::Down if self.mesa.de_cerca() => {
                let hacia = if ev.key == Key::Down { -1.0 } else { 1.0 };
                self.mesa.mover(0.0, paso * hacia, quieto);
            }
            Key::Home => self.ir(s, pase, 0, None),
            Key::End => self.ir(s, pase, self.cuantas().saturating_sub(1), None),
            Key::Backspace | Key::Delete => self.tirar(s, pase, tx),
            Key::Enter if self.recorte.is_some() => {
                if self.panel != Some(Panel::Guardar) {
                    self.abrir_panel(tx, Panel::Guardar);
                }
            }
            Key::Text(t) => match t.to_lowercase().as_str() {
                " " if self.anima.is_some() => self.alternar_animacion(tx),
                " " => self.alternar_pase(tx),
                "0" => self.mesa.encajar(false, quieto),
                "1" => self.mesa.a_tamano(1.0, None, quieto),
                "2" => self.mesa.a_tamano(2.0, None, quieto),
                "+" | "=" => self.mesa.acercar(DE_CADA_TOQUE, None, quieto),
                "-" => self.mesa.acercar(1.0 / DE_CADA_TOQUE, None, quieto),
                "r" => self.girar(if ev.mods.shift { 3 } else { 1 }),
                "e" => self.voltear(),
                "t" => self.tira = !self.tira,
                "i" => self.abrir_panel(tx, Panel::Ficha),
                "c" => self.alternar_comparar(tx),
                "x" => self.alternar_recorte(s),
                "s" => self.abrir_panel(tx, Panel::Guardar),
                "," => self.cuadro_a_cuadro(-1),
                "." => self.cuadro_a_cuadro(1),
                _ => return false,
            },
            _ => return false,
        }
        tx.request_poll();
        true
    }

    fn ofrece(&self, _: &State, pase: &Pase) -> Vec<Linea> {
        let varias = self.cuantas() > 1;
        let al_cien =
            self.mesa.de_cerca() && self.mesa.tamano().is_some_and(|t| (t - 1.0).abs() < 0.005);
        let mut hay = vec![
            Linea::nueva("al-100", t!("Ver al 100 %")).marcada(al_cien),
            Linea::nueva("espejo", t!("Dar la vuelta")).marcada(self.espejo),
            Linea::nueva("copiar", t!("Copiar la imagen")),
            Linea::nueva("recortar", t!("Recortar y retocar")),
            Linea::nueva("fondo", t!("Poner de fondo de escritorio")),
            Linea::nueva("guardar", t!("Guardar una copia…")),
            Linea::nueva("imprimir", t!("Imprimir…")),
            Linea::nueva("ficha", t!("Información e histograma")),
            Linea::nueva("papelera", t!("Mover a la Papelera")),
        ];
        if varias {
            hay.push(
                Linea::nueva("comparar", t!("Comparar con otra")).marcada(self.comparar.is_some()),
            );
            hay.push(Linea::nueva("pase", t!("Pase de diapositivas")).marcada(self.pase.is_some()));
        }
        if pase.hermanos.len() > 1 {
            hay.push(Linea::nueva("comic", t!("Leer como cómic")));
        }
        hay
    }

    fn hacer(&mut self, s: &mut State, pase: &mut Pase, orden: &str, tx: &mut Tx) {
        match orden {
            "al-100" => self.mesa.a_tamano(1.0, None, s.oceano.quieto.get()),
            "espejo" => self.voltear(),
            "recortar" => self.alternar_recorte(s),
            "fondo" => self.poner_de_fondo(s, tx),
            "guardar" => self.abrir_panel(tx, Panel::Guardar),
            "imprimir" => self.imprimir(s, pase, tx),
            "ficha" => self.abrir_panel(tx, Panel::Ficha),
            "papelera" => self.tirar(s, pase, tx),
            "comparar" => self.alternar_comparar(tx),
            "pase" => self.alternar_pase(tx),
            _ => {}
        }
    }

    fn copiar(&mut self, s: &mut State, _: &mut Pase, tx: &mut Tx) -> bool {
        self.copiar_al_portapapeles(s, tx);
        true
    }

    fn latir(&mut self, s: &mut State, pase: &mut Pase, ahora: f64, tx: &mut Tx) -> bool {
        let mut cambio = false;
        if self.mesa.ventana() != self.ventana {
            self.recolocar = true;
        }
        if self.recolocar && self.mesa.ventana()[0] > 0.0 {
            self.colocar();
            cambio = true;
        }
        self.mesa.abrir_cerca(s, self.va);
        self.ensenar_retoque();
        self.preguntar(s);
        cambio |= self.animar(s, ahora, tx);
        cambio |= self.mesa.latir(s, ahora, tx);
        if self.tira {
            super::mandos::centrar_minis(&self.mesa, tx, self.va, s.oceano.quieto.get());
        } else {
            self.mesa.mini_centrada.set(None);
        }
        if let Some(toca) = self.pase {
            if ahora >= toca && self.mesa.lista() {
                self.pase = Some(ahora + PASE);
                if !self.avanzar(s, pase, 1, true) {
                    self.ir(s, pase, 0, Some(1));
                }
                cambio = true;
                tx.wake_after(Duration::ZERO);
            } else {
                tx.wake_after(Duration::from_secs_f64((toca - ahora).max(0.05)));
            }
        }
        if let Some(datos) = self.copiada.take() {
            let que = sistema::copiar(tx, datos);
            self.decir(tx, que);
            cambio = true;
        }
        if let Some(ruta) = self.de_fondo.take() {
            self.decir(tx, sistema::poner_de_fondo(&ruta));
            cambio = true;
        }
        if let Some(que) = self.por_decir.take() {
            self.decir(tx, que);
            cambio = true;
        }
        cambio |= super::mandos::se_va(&mut self.letrero, ahora, tx);
        cambio
    }

    fn recibir(&mut self, s: &mut State, pase: &mut Pase, noticia: Noticia) {
        match self.mesa.recibir(s, noticia) {
            Ok(medidas) => self.recolocar |= medidas,
            Err(noticia) => {
                if let Ok(suceso) = noticia.downcast::<Suceso>() {
                    self.recibir_suyo(s, pase, *suceso);
                }
            }
        }
    }

    fn marca(&self) -> Option<Marca> {
        // Cada foto se ve de una vez: no hay por dónde ir.
        None
    }
}

impl Gestos for Imagen {
    fn mesa(&mut self) -> &mut Mesa {
        &mut self.mesa
    }

    fn pasar(&mut self, s: &mut State, pase: &mut Pase, hacia: i32, _: &mut Tx) -> bool {
        self.recorte.is_none() && self.comparar.is_none() && self.avanzar(s, pase, hacia, true)
    }

    fn pulsar(&mut self, s: &mut State, _: &mut Pase, donde: [f32; 2], veces: u32, _: &mut Tx) {
        if self.panel.take().is_some() {
            return;
        }
        // Lo que se arrastra también se hace pulsando dónde: no todo el mundo puede arrastrar.
        if self.comparar.is_some() {
            let [ancho, _] = self.mesa.ventana();
            let raya = donde[0] / ancho.max(1.0);
            self.mover_raya(raya - self.comparar.as_ref().map_or(raya, |c| c.raya));
            return;
        }
        if self.recorte.is_some() && self.retocando.pestana != retocar::Pestana::Color {
            let [x, y, w, h] = self.foto();
            self.recortar_hasta([(donde[0] - x) / w, (donde[1] - y) / h]);
            return;
        }
        if veces == 2 {
            de_un_toque(&mut self.mesa, s, donde);
        }
        s.visor.alternar = true;
    }
}

#[cfg(test)]
mod tests;
