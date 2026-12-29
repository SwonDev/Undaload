//! El visor de PDF: por dónde se va, qué se ha pedido y qué hay marcado. Lo que se ve está en `papel/vista.rs`.
//!
//! Las páginas llegan del taller como láminas al tamaño exacto en que se ven; el texto, letra a letra con su
//! sitio, y con él se busca, se selecciona, se subraya y se lee con VoiceOver.

pub(super) mod formulario;
mod texto;
mod vista;

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use rune::{Drag, GesturePhase, KeyEvent, Phase, TextEdit, Tx, WheelEvent};
use undaload_engines::store::Marca;
use undaload_engines::taller::lectura::{Bloque, Capitulo, Libro, Parrafo, Sitio};
use undaload_engines::taller::{
    self, ComoMarca, DatosPdf, MarcaPdf, Medida, PaginaPdf, Pintar, Rellenos, Sentido, Urgencia,
};

use super::apuntes::{Rotulador, cita};
use super::gusto::Gusto;
use super::libro::guardar;
use super::libro::voz::Voz;
use super::preguntar::{self, Cita, Contesta, Cubre, Material, Preguntas, Respuesta};
use super::todas::{self, Donde, Todas};
use super::traducir::{self, Traduccion};
use crate::errores::Sujeto;
use crate::state::{State, Tono};
use crate::teclas::{self, Tecla};
use crate::visor::hojear::{Hojeo, Pasar};
use crate::visor::lamina::Cuadro;
use crate::visor::regreso::Regreso;
use crate::visor::{Noticia, Pase, Visor, avisar};
use texto::{Hallazgo, Trozo, renglones, tramo_en};

const ESCALA: f32 = 2.0;
/// Páginas cuya lámina se guarda.
const LAMINAS: usize = 14;
const ZOOM: std::ops::RangeInclusive<f32> = 0.25..=8.0;
/// Hueco entre páginas.
pub(super) const ENTRE: f32 = 16.0;
/// Las miniaturas, de ancho.
pub(super) const MINI: f32 = 112.0;
const PAUSA: f64 = 0.2;

/// Páginas que se tienen leídas por delante de la voz.
const POR_DELANTE: u32 = 3;

/// Cómo se ajusta la página a la ventana.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Ajuste {
    /// Se ve entera.
    #[default]
    Entera,
    /// Llena el ancho.
    Ancho,
    /// A lo que diga el zoom: 1 es su tamaño en papel.
    Zoom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Panel {
    Indice,
    Miniaturas,
    Buscar,
    Marcas,
    Ficha,
    /// Preguntar por él.
    Preguntar,
}

impl Panel {
    pub(super) const fn clave(self) -> &'static str {
        match self {
            Self::Indice => "panel-indice-papel",
            Self::Miniaturas => "panel-minis",
            Self::Buscar => "panel-buscar-papel",
            Self::Marcas => "panel-marcas",
            Self::Ficha => "panel-ficha-papel",
            Self::Preguntar => "panel-preguntar-papel",
        }
    }
}

/// Lo que se recuerda de un PDF.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Notas {
    /// Cómo se llama y dónde estaba su archivo: para enseñarlas con las de los demás.
    pub titulo: Option<String>,
    pub ruta: Option<PathBuf>,
    pub marcas: Vec<Anotado>,
    pub senales: Vec<u32>,
    /// Lo escrito en su formulario, por el nombre de cada campo.
    #[serde(skip_serializing_if = "Rellenos::is_empty")]
    pub rellenos: Rellenos,
    pub dobles: bool,
    pub sin_margenes: bool,
    pub noche: bool,
    pub ajuste: Ajuste,
    /// Han cambiado el archivo por fuera: al abrirlo hay que ver si cada marca sigue en su sitio.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mudado: bool,
}

impl Notas {
    /// Pone cada marca donde está ahora su texto: en su página o, si han metido o quitado alguna, cerca de ella. La que no
    /// se encuentra se queda como estaba.
    fn reponer(&mut self, paginas: u32, leer: impl Fn(u32) -> Option<PaginaPdf>) {
        /// Páginas que se miran a cada lado.
        const LEJOS: i64 = 20;
        self.mudado = false;
        let mut leidas: HashMap<u32, Option<PaginaPdf>> = HashMap::new();
        // Si una ha bajado tres páginas, las siguientes también.
        let mut corre = 0;
        for m in &mut self.marcas {
            let cerca = i64::from(m.pagina) + corre;
            let hallada = (0..=LEJOS)
                .flat_map(|n| [cerca + n, cerca - n])
                .filter_map(|p| u32::try_from(p).ok().filter(|p| *p < paginas))
                .find_map(|p| {
                    let suya = leidas.entry(p).or_insert_with(|| leer(p)).as_ref()?;
                    let tramo = texto::donde_dice(suya, &m.dice, m.de..m.a)?;
                    Some((p, renglones(suya, &tramo), tramo))
                });
            if let Some((pagina, cajas, tramo)) = hallada {
                corre = i64::from(pagina) - i64::from(m.pagina);
                (m.pagina, m.de, m.a, m.cajas) = (pagina, tramo.start, tramo.end, cajas);
            }
        }
        self.marcas.sort_by_key(|m| (m.pagina, m.de));
    }
}

/// Lo que se recuerda de un PDF, al día con su archivo si ha cambiado por fuera. Se llama en un hilo de fondo.
pub(super) fn al_abrir(doc: &taller::Documento, paginas: u32, datos: &mut String) {
    let Ok(mut notas) = serde_json::from_str::<Notas>(datos) else {
        return;
    };
    if notas.mudado {
        notas.reponer(paginas, |p| doc.pagina_pdf(p, Urgencia::Ya).esperar().ok());
        *datos = serde_json::to_string(&notas).unwrap_or_default();
    }
}

/// Una marca puesta aquí. En el archivo no se escribe nada hasta que se pide una copia.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Anotado {
    pub pagina: u32,
    /// Qué letras coge.
    pub de: usize,
    pub a: usize,
    pub cajas: Vec<[f32; 4]>,
    pub como: Como,
    pub color: Rotulador,
    pub dice: String,
    pub nota: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Como {
    #[default]
    Resaltar,
    Subrayar,
    Tachar,
}

/// Una nota que el PDF ya traía, escrita con otra app.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Ajena {
    pub dice: String,
    pub quien: Option<String>,
    /// Dónde se ha pulsado, en la ventana.
    pub donde: [f32; 2],
}

/// Lo seleccionado: una página y un tramo de sus letras.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Seleccion {
    pub pagina: u32,
    /// Donde se empezó, que no se mueve.
    ancla: usize,
    pub tramo: Range<usize>,
    pub donde: [f32; 2],
    /// A qué altura de la ventana se empezó.
    pub desde: f32,
    pub acabada: bool,
}

impl Seleccion {
    /// Hasta la letra a la que ha llegado el puntero, desde donde se empezó.
    fn llevar(&mut self, hasta: usize) {
        self.tramo = if hasta >= self.ancla {
            self.ancla..hasta + 1
        } else {
            hasta..self.ancla + 1
        };
    }

    /// Con ⇧ y un clic, llega hasta ahí sin perder lo que ya había: así se elige un trozo sin arrastrar.
    fn alargar(&mut self, hasta: usize) {
        if hasta >= self.tramo.end {
            self.ancla = self.tramo.start;
        } else if hasta < self.tramo.start {
            self.ancla = self.tramo.end.saturating_sub(1);
        }
        self.llevar(hasta);
    }
}

/// Una página puesta en su sitio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Puesta {
    pub pagina: u32,
    pub x: f32,
    pub y: f32,
    pub ancho: f32,
    pub alto: f32,
}

#[derive(Debug)]
enum Hoja {
    Pedida,
    Vista(Cuadro),
    No(String),
}

pub(crate) struct Papel {
    titulo: String,
    ruta: PathBuf,
    /// Las notas de los demás libros.
    pub(super) todas: Todas,
    doc: Option<taller::Documento>,
    clave: String,
    pub(super) paginas: u32,
    /// Lo que mide cada una, en puntos; de las que aún no se sabe, como la primera.
    medidas: Vec<Option<Medida>>,
    pub(super) datos: Option<DatosPdf>,
    pub(super) notas: Notas,
    hueco: [f32; 2],
    pub(super) zoom: f32,
    /// La página en la que se está.
    pub(super) va: u32,
    /// Hasta dónde se ha bajado, dentro de lo que se desplaza.
    bajado: f32,
    /// Hay que llevar lo que se desplaza hasta aquí.
    por_llevar: Option<f32>,
    /// La última usada, al final.
    laminas: Vec<(Lamina, Hoja)>,
    minis: HashMap<u32, Hoja>,
    textos: HashMap<u32, Arc<PaginaPdf>>,
    pedidos: HashSet<u32>,
    /// Lo que queda de cada página sin sus márgenes.
    contenidos: HashMap<u32, [f32; 4]>,
    pub(super) panel: Option<Panel>,
    pub(super) regreso: Regreso,
    pub(super) seleccion: Option<Seleccion>,
    pub(super) traduccion: Option<Traduccion>,
    pub(super) preguntas: Preguntas,
    pub(super) escribiendo: Option<usize>,
    /// El campo del formulario en el que se escribe.
    escrito_en: Option<formulario::Cual>,
    /// Cuántas veces ha cambiado el formulario: una página pintada antes ya no vale.
    vez: u32,
    /// La nota de otra app que se está leyendo.
    pub(super) ajena: Option<Ajena>,
    pub(super) buscado: String,
    pub(super) hallazgos: Vec<Hallazgo>,
    pub(super) hallado: usize,
    escrito: (String, f64),
    pub(super) vuelta: Vec<u32>,
    pub(super) imprimiendo: bool,
    pub(super) arrastre: Option<f32>,
    /// El número de página que se está escribiendo.
    pub(super) ir_a: Option<TextEdit>,
    sin_guardar: Option<f64>,
    ahora: f64,
    /// La página que pasa, cuando se ve entera.
    pub(super) hojeo: Hojeo,
    /// Los párrafos de cada página, para la voz y para VoiceOver.
    trozos: HashMap<u32, Arc<Vec<Trozo>>>,
    /// Alguien lee la ventana sin verla.
    pub(super) se_oye: bool,
    /// Páginas escaneadas que ya ha leído macOS, hubiera algo o no.
    escaneadas: HashSet<u32>,
    /// La que está leyendo: de una en una, que cada una ocupa un proceso.
    leyendo: Option<u32>,
    /// macOS ya tiene listo lo que usa para leer. Si no, la primera tarda, y solo se empieza si hace falta.
    lector_listo: bool,
    pub(super) voz: Voz,
    /// Lo mismo que se ve, como lo lee la voz: un capítulo por página.
    hablado: Libro,
}

impl std::fmt::Debug for Papel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Papel")
            .field("va", &self.va)
            .field("paginas", &self.paginas)
            .finish_non_exhaustive()
    }
}

struct Medidas(usize, Vec<Option<Medida>>);
struct Datos(Option<DatosPdf>);
/// Una página pintada: cuál, con qué ancho en píxeles, cómo va y con qué vez del formulario.
type Lamina = (u32, u32, u8, u32);

struct Llegada {
    clave: Lamina,
    hoja: Result<Cuadro, String>,
}
struct Mini(u32, Option<Cuadro>);
struct DeTexto(u32, Option<PaginaPdf>);
struct Contenido(u32, Option<[f32; 4]>);
struct Impreso(Result<Vec<u8>, String>);
struct Escaneada(u32, Vec<taller::Leido>);

impl Papel {
    pub fn nuevo(
        s: &mut State,
        pase: &Pase,
        doc: Option<taller::Documento>,
        paginas: u32,
        notas: &str,
    ) -> Self {
        let va = pase.marca.as_ref().map_or(0, |m| m.parte);
        let notas = super::libro::entendidos(s, notas);
        let p = Self {
            clave: pase.clave.clone(),
            titulo: pase.titulo.clone(),
            ruta: pase.ruta().to_owned(),
            todas: Todas::default(),
            paginas: paginas.max(1),
            medidas: vec![None; paginas.max(1) as usize],
            datos: None,
            notas,
            hueco: [0.0; 2],
            zoom: 1.0,
            va: va.min(paginas.saturating_sub(1)),
            bajado: 0.0,
            por_llevar: None,
            laminas: Vec::new(),
            minis: HashMap::new(),
            textos: HashMap::new(),
            pedidos: HashSet::new(),
            contenidos: HashMap::new(),
            panel: None,
            regreso: Regreso::default(),
            seleccion: None,
            traduccion: None,
            preguntas: Preguntas::default(),
            escribiendo: None,
            escrito_en: None,
            vez: 0,
            ajena: None,
            buscado: String::new(),
            hallazgos: Vec::new(),
            hallado: 0,
            escrito: (String::new(), 0.0),
            vuelta: Vec::new(),
            imprimiendo: false,
            arrastre: None,
            ir_a: None,
            sin_guardar: None,
            ahora: 0.0,
            hojeo: Hojeo::default(),
            trozos: HashMap::new(),
            se_oye: false,
            escaneadas: HashSet::new(),
            leyendo: None,
            lector_listo: taller::preparado(),
            voz: Voz::default(),
            hablado: Libro::default(),
            doc,
        };
        p.medir_paginas(s, p.va as usize / TANDA * TANDA);
        if let Some(doc) = p.doc.clone() {
            avisar(s, move || Box::new(Datos(doc.datos_pdf().esperar().ok())));
        }
        p
    }

    /// Uno sin archivo, para las escenas: todas las páginas son la misma.
    pub(super) fn de_muestra(
        s: &mut State,
        pase: &Pase,
        (hoja, texto): (Cuadro, PaginaPdf),
        datos: DatosPdf,
        que: &str,
    ) -> Self {
        const PAGINAS: u32 = 12;
        let mut p = Self::nuevo(s, pase, None, PAGINAS, "");
        let texto = Arc::new(texto);
        for pagina in 0..PAGINAS {
            p.laminas
                .push(((pagina, 1, 0, 0), Hoja::Vista(hoja.clone())));
            p.minis.insert(pagina, Hoja::Vista(hoja.clone()));
            p.textos.insert(pagina, Arc::clone(&texto));
        }
        p.datos = Some(datos);
        let tramo = 48..164;
        let marca = |color, tramo: &Range<usize>, nota: &str| Anotado {
            pagina: 0,
            de: tramo.start,
            a: tramo.end,
            cajas: renglones(&texto, tramo),
            como: Como::Resaltar,
            color,
            dice: texto::seguido(&texto, tramo),
            nota: nota.to_owned(),
        };
        match que {
            "pasa" => {
                s.preferencias.lectura.pasar = Pasar::Curva;
                p.hojeo.a_medias(-0.36);
            }
            "minis" => p.panel = Some(Panel::Miniaturas),
            "formulario" => {
                let mut con = (*texto).clone();
                con.campos = formulario::de_muestra();
                p.textos.insert(0, Arc::new(con));
                p.notas
                    .rellenos
                    .insert("Dirección".to_owned(), "Ribeira, 3".to_owned());
            }
            "numeros" => {
                let numeros = [
                    "i", "ii", "iii", "iv", "1", "2", "3", "4", "5", "6", "7", "8",
                ];
                if let Some(d) = &mut p.datos {
                    d.numeros = numeros.map(str::to_owned).to_vec();
                }
                p.va = 3;
                p.llevar(3);
            }
            "indice" => p.panel = Some(Panel::Indice),
            "buscar" => {
                p.panel = Some(Panel::Buscar);
                "marea".clone_into(&mut s.visor.busca.text);
                "marea".clone_into(&mut p.buscado);
                p.buscar();
            }
            "marcas" => {
                p.panel = Some(Panel::Marcas);
                p.notas.marcas = vec![
                    marca(Rotulador::TODOS[0], &tramo, "Mirar en el cuaderno de 1902"),
                    marca(Rotulador::TODOS[1], &(300..360), ""),
                ];
                p.notas.senales = vec![0, 4];
            }
            "preguntar" => {
                p.panel = Some(Panel::Preguntar);
                let suyos = texto::trozos(&texto);
                let frase = suyos.get(2).map(|t| t.dice.clone()).unwrap_or_default();
                let cita = |capitulo| Cita {
                    sitio: Sitio {
                        capitulo,
                        bloque: 2,
                        byte: 0,
                    },
                    mide: frase.len() as u32,
                    frase: frase.clone(),
                };
                p.preguntas = Preguntas::de_muestra(
                    "¿Cada cuánto sube la marea?",
                    Ok(Respuesta {
                        dicho: "Sube dos veces al día: entre una pleamar y la siguiente pasan doce horas y veinticinco \
                                minutos [1]. Con luna nueva y luna llena sube más [2]."
                            .to_owned(),
                        cubre: Cubre::Todo,
                        citas: vec![cita(0), cita(4)],
                    }),
                );
            }
            "seleccion" => {
                p.seleccion = Some(Seleccion {
                    pagina: 0,
                    ancla: tramo.start,
                    tramo,
                    donde: [560.0, 260.0],
                    desde: 236.0,
                    acabada: true,
                });
            }
            _ => {}
        }
        p
    }

    /// Pregunta lo que mide una tanda de páginas.
    fn medir_paginas(&self, s: &mut State, desde: usize) {
        let Some(doc) = self.doc.clone() else { return };
        let hasta = (desde + TANDA).min(self.medidas.len());
        avisar(s, move || {
            let cuales = (desde as u32..hasta as u32).collect();
            let hay = doc.medidas(cuales, Urgencia::Pronto).esperar();
            Box::new(Medidas(desde, hay.unwrap_or_default()))
        });
    }

    /// El número que lleva impreso, si no es el de su puesto.
    fn impreso(&self, pagina: u32) -> Option<&str> {
        let suyo = self.datos.as_ref()?.numeros.get(pagina as usize)?;
        (!suyo.is_empty()).then_some(suyo)
    }

    /// ¿Lleva impresos otros números que los de su puesto?
    pub(super) fn con_numeros(&self) -> bool {
        self.datos.as_ref().is_some_and(|d| !d.numeros.is_empty())
    }

    /// Cómo se nombra una página: con el número que lleva impreso o, si no lleva otro, con el de su puesto.
    pub(super) fn numero(&self, pagina: u32) -> String {
        let suyo = self.impreso(pagina).map(str::to_owned);
        suyo.unwrap_or_else(|| (pagina + 1).to_string())
    }

    /// De qué página es un número escrito. Manda el impreso, que es el que se tiene delante o en un índice.
    fn la_escrita(&self, escrito: &str) -> Option<u32> {
        let escrito = escrito.trim();
        let impresa = |casa: &dyn Fn(&str) -> bool| {
            (0..self.paginas).find(|p| self.impreso(*p).is_some_and(casa))
        };
        impresa(&|n| n == escrito)
            .or_else(|| impresa(&|n| n.to_lowercase() == escrito.to_lowercase()))
            .or_else(|| {
                let puesto = escrito.parse::<u32>().ok()?;
                (1..=self.paginas).contains(&puesto).then(|| puesto - 1)
            })
    }

    /// Va a la página escrita.
    pub(super) fn ir_a_la_escrita(&mut self, s: &mut State) {
        let Some(escrito) = self.ir_a.take() else {
            return;
        };
        match self.la_escrita(&escrito.text) {
            Some(pagina) => self.saltar(s, pagina),
            None => s.avisar(
                Tono::Mal(Sujeto::del_visor(s)),
                tf!("Hay {} páginas", self.paginas),
            ),
        }
    }

    /// Se va a escribir a qué página ir.
    pub(super) fn escribir_pagina(&mut self, tx: &mut Tx) {
        self.ir_a = Some(TextEdit::default());
        tx.focus("ir-a-pagina-papel", false);
    }

    /// Por dónde se va, como se lee en la barra.
    pub(super) fn por_donde_va(&self, compacto: bool) -> String {
        let (suyo, n) = (self.pliego(self.va), self.paginas);
        if self.arrastre.is_none() && suyo.len() > 1 {
            let (a, b) = (suyo.start, suyo.end - 1);
            if self.impreso(a).or(self.impreso(b)).is_none() {
                return tf!("{}–{} de {}", a + 1, b + 1, n);
            }
            let (desde, hasta) = (self.numero(a), self.numero(b));
            return if compacto {
                format!("{desde}–{hasta}")
            } else {
                tf!("Páginas {desde}–{hasta}, {}–{} de {n}", a + 1, b + 1)
            };
        }
        let va = self
            .arrastre
            .map_or(self.va + 1, |v| (v.round() as u32).max(1));
        match self.impreso(va - 1) {
            Some(impreso) if compacto => tf!("{impreso}, {va} de {n}"),
            Some(impreso) => tf!("Página {impreso}, {va} de {n}"),
            None => tf!("{va:.0} de {}", n),
        }
    }

    /// Lo que mide una página, sin los márgenes si se han quitado.
    fn mide(&self, pagina: u32) -> [f32; 2] {
        let suya = |p: u32| self.medidas.get(p as usize).copied().flatten();
        let m = suya(pagina)
            .or_else(|| self.medidas.iter().copied().flatten().next())
            .map_or([595.0, 842.0], |m| [m.ancho, m.alto]);
        let [_, _, w, h] = self.zona(pagina);
        [m[0] * w, m[1] * h]
    }

    /// Qué parte de la página se enseña.
    pub(super) fn zona(&self, pagina: u32) -> [f32; 4] {
        const ENTERA: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
        if !self.notas.sin_margenes {
            return ENTERA;
        }
        self.contenidos.get(&pagina).copied().unwrap_or(ENTERA)
    }

    /// Las que van juntas con esta: con doble página, la primera va sola, como en un libro.
    pub(super) fn pliego(&self, pagina: u32) -> Range<u32> {
        if !self.notas.dobles || pagina == 0 {
            return pagina..pagina + 1;
        }
        let primera = (pagina - 1) / 2 * 2 + 1;
        primera..(primera + 2).min(self.paginas)
    }

    fn escala(&self, pagina: u32) -> f32 {
        let [ancho, alto] = self.hueco;
        let libre = [
            (ancho - if ancho < 560.0 { 20.0 } else { 64.0 }).max(80.0),
            (alto - vista::ARRIBA - vista::ABAJO).max(80.0),
        ];
        let suyas: Vec<[f32; 2]> = self.pliego(pagina).map(|p| self.mide(p)).collect();
        let w: f32 = suyas.iter().map(|m| m[0]).sum();
        let h = suyas.iter().map(|m| m[1]).fold(1.0, f32::max);
        let hueco = ENTRE * 0.25 * (suyas.len() as f32 - 1.0);
        let al_ancho = (libre[0] - hueco) / w.max(1.0);
        match self.notas.ajuste {
            Ajuste::Entera => al_ancho.min(libre[1] / h),
            Ajuste::Ancho => al_ancho,
            Ajuste::Zoom => self.zoom,
        }
        .clamp(*ZOOM.start() * 0.5, *ZOOM.end())
    }

    /// Un pliego cada fila: dónde empieza la suya y lo que mide.
    pub(super) fn filas(&self) -> Vec<(Range<u32>, f32, f32)> {
        let mut filas = Vec::new();
        let (mut pagina, mut y) = (0, 0.0);
        while pagina < self.paginas {
            let suyas = self.pliego(pagina);
            let k = self.escala(pagina);
            let alto = suyas
                .clone()
                .map(|p| self.mide(p)[1] * k)
                .fold(1.0, f32::max);
            filas.push((suyas.clone(), y, alto));
            y += alto + ENTRE;
            pagina = suyas.end;
        }
        filas
    }

    /// Las páginas de un pliego, puestas en una fila de `ancho`.
    pub(super) fn puestas(&self, suyas: &Range<u32>, ancho: f32) -> Vec<Puesta> {
        let k = self.escala(suyas.start);
        let junto = ENTRE * 0.25;
        let total: f32 = suyas
            .clone()
            .map(|p| self.mide(p)[0] * k + junto)
            .sum::<f32>()
            - junto;
        let mut x = ((ancho - total) / 2.0).max(0.0);
        suyas
            .clone()
            .map(|pagina| {
                let [w, h] = self.mide(pagina).map(|n| (n * k).round());
                let p = Puesta {
                    pagina,
                    x,
                    y: 0.0,
                    ancho: w,
                    alto: h,
                };
                x += w + junto;
                p
            })
            .collect()
    }

    pub(super) fn medir(&mut self, s: &mut State, hueco: [f32; 2]) {
        if self.hueco != hueco && hueco[0] > 1.0 {
            self.hueco = hueco;
            self.llevar(self.va);
            self.pedir(s);
        }
    }

    fn llevar(&mut self, pagina: u32) {
        let filas = self.filas();
        let y = filas
            .iter()
            .find(|f| f.0.contains(&pagina))
            .map_or(0.0, |f| f.1);
        self.por_llevar = Some(y);
    }

    /// Lo que cambia una lámina sin cambiar lo que mide.
    fn como_va(&self) -> u8 {
        u8::from(self.notas.sin_margenes) | u8::from(self.notas.noche) << 1
    }

    /// Las páginas que se ven ahora mismo, y las de al lado.
    fn a_la_vista(&self) -> (Vec<u32>, Vec<u32>) {
        let alto = self.hueco[1].max(200.0);
        let (mut vistas, mut cerca) = (Vec::new(), Vec::new());
        for (suyas, y, mide) in self.filas() {
            let (arriba, abajo) = (y - self.bajado, y + mide - self.bajado);
            if abajo > -20.0 && arriba < alto {
                vistas.extend(suyas);
            } else if abajo > -alto && arriba < alto * 2.2 {
                cerca.extend(suyas);
            }
        }
        (vistas, cerca)
    }

    /// Pide las láminas y el texto de lo que se ve, y deja preparado lo que viene.
    pub(super) fn pedir(&mut self, s: &mut State) {
        let Some(doc) = self.doc.clone() else { return };
        if self.hueco[0] < 1.0 {
            return;
        }
        let (vistas, cerca) = self.a_la_vista();
        for (pagina, urgencia) in vistas
            .iter()
            .map(|p| (*p, Urgencia::Ya))
            .chain(cerca.iter().map(|p| (*p, Urgencia::Pronto)))
        {
            if self.medidas[pagina as usize].is_none() {
                let tanda = pagina as usize / TANDA;
                // Las tandas se apuntan junto a los textos, con números que no son de ninguna página.
                if self.pedidos.insert(u32::MAX - tanda as u32) {
                    self.medir_paginas(s, tanda * TANDA);
                }
            }
            if self.notas.sin_margenes && !self.contenidos.contains_key(&pagina) {
                self.contenidos.insert(pagina, [0.0, 0.0, 1.0, 1.0]);
                let espera = doc.mirar(pagina, Sentido::Occidental, urgencia);
                avisar(s, move || {
                    Box::new(Contenido(
                        pagina,
                        espera.esperar().ok().map(|m| m.contenido),
                    ))
                });
            }
            let k = self.escala(pagina);
            let [w, h] = self.mide(pagina).map(|n| (n * k).round());
            let clave = (pagina, (w * ESCALA) as u32, self.como_va(), self.vez);
            if let Some(i) = self.laminas.iter().position(|l| l.0 == clave) {
                let suya = self.laminas.remove(i);
                self.laminas.push(suya);
            } else {
                self.laminas.push((clave, Hoja::Pedida));
                let zona = self.zona(pagina).map(f64::from);
                // A mucho zoom, una página entera no cabe en una lámina: se pide lo que quepa.
                let tope = (8192.0 / (w.max(h) * ESCALA)).min(1.0);
                let lado = |n: f32| ((n * ESCALA * tope).round() as u32).max(1);
                let que = Pintar {
                    zona,
                    ..Pintar::entera(pagina, lado(w), lado(h))
                };
                let espera = if !self.notas.rellenos.is_empty() {
                    let con = self.notas.rellenos.clone();
                    doc.pintar_relleno(que, con, self.notas.noche, urgencia)
                } else if self.notas.noche {
                    doc.pintar_de_noche(que, urgencia)
                } else {
                    doc.pintar(que, urgencia)
                };
                avisar(s, move || {
                    let hoja = espera
                        .esperar()
                        .map_err(|e| e.to_string())
                        .and_then(|l| Cuadro::de(&l));
                    Box::new(Llegada { clave, hoja })
                });
            }
            self.pedir_texto(s, &doc, pagina, urgencia);
        }
        while self.laminas.len() > LAMINAS.max(vistas.len() + cerca.len()) {
            self.laminas.remove(0);
        }
    }

    fn pedir_texto(
        &mut self,
        s: &mut State,
        doc: &taller::Documento,
        pagina: u32,
        urgencia: Urgencia,
    ) {
        if self.textos.contains_key(&pagina) || !self.pedidos.insert(pagina) {
            return;
        }
        let espera = doc.pagina_pdf(pagina, urgencia);
        avisar(s, move || Box::new(DeTexto(pagina, espera.esperar().ok())));
    }

    /// La lámina de una página: la buena, o la que haya mientras llega.
    pub(super) fn lamina(&self, pagina: u32) -> Result<Option<&Cuadro>, &str> {
        let mut hay = None;
        for ((p, ..), h) in &self.laminas {
            if *p == pagina {
                match h {
                    Hoja::Vista(c) => hay = Some(c),
                    Hoja::No(por_que) => return Err(por_que),
                    Hoja::Pedida => {}
                }
            }
        }
        Ok(hay)
    }

    pub(super) fn mini(&self, pagina: u32) -> Option<&Cuadro> {
        match self.minis.get(&pagina) {
            Some(Hoja::Vista(c)) => Some(c),
            _ => None,
        }
    }

    /// Pide las miniaturas que se están viendo.
    pub(super) fn pedir_minis(&mut self, s: &mut State, cuales: Range<usize>) {
        let Some(doc) = self.doc.clone() else { return };
        for pagina in cuales.start as u32..(cuales.end as u32).min(self.paginas) {
            if self.minis.contains_key(&pagina) {
                continue;
            }
            self.minis.insert(pagina, Hoja::Pedida);
            let [w, h] = self.mide(pagina);
            let ancho = (MINI * ESCALA) as u32;
            let alto = ((h / w.max(1.0) * MINI * ESCALA) as u32).clamp(1, 2000);
            let que = Pintar::entera(pagina, ancho, alto);
            let espera = if self.notas.rellenos.is_empty() {
                doc.pintar(que, Urgencia::DeFondo)
            } else {
                doc.pintar_relleno(que, self.notas.rellenos.clone(), false, Urgencia::DeFondo)
            };
            avisar(s, move || {
                let c = espera.esperar().ok().and_then(|l| Cuadro::de(&l).ok());
                Box::new(Mini(pagina, c))
            });
        }
    }

    pub(super) fn texto(&self, pagina: u32) -> Option<&Arc<PaginaPdf>> {
        self.textos.get(&pagina)
    }

    pub(super) fn ir(&mut self, s: &mut State, pagina: u32) {
        self.va = pagina.min(self.paginas - 1);
        self.hojeo.parar();
        self.seleccion = None;
        self.llevar(self.va);
        self.sin_guardar = Some(self.ahora);
        if let Some(y) = self.por_llevar {
            // Las láminas de donde se va se piden ya, sin esperar a llegar.
            self.bajado = y;
        }
        self.pedir(s);
    }

    pub(super) fn saltar(&mut self, s: &mut State, pagina: u32) {
        let antes = self.va;
        self.ir(s, pagina);
        if antes != self.va {
            self.vuelta.push(antes);
        }
    }

    pub(super) fn volver(&mut self, s: &mut State) {
        if let Some(p) = self.vuelta.pop() {
            self.ir(s, p);
        }
    }

    /// La primera página del pliego de al lado.
    pub(super) fn vecina(&self, adelante: bool) -> Option<u32> {
        let suyo = self.pliego(self.va);
        if adelante {
            (suyo.end < self.paginas).then_some(suyo.end)
        } else {
            let antes = suyo.start.checked_sub(1)?;
            Some(self.pliego(antes).start)
        }
    }

    pub(super) fn pasar(&mut self, s: &mut State, adelante: bool) {
        if let Some(pagina) = self.vecina(adelante) {
            self.ir(s, pagina);
        }
    }

    /// Pasa y se la ve pasar. De cerca o a lo ancho no hay hoja que volver: se va y ya está.
    pub(super) fn pasar_a_la_vista(&mut self, s: &mut State, adelante: bool) {
        let Some(pagina) = self.vecina(adelante) else {
            return;
        };
        let (lejos, velocidad) = (self.hojeo.lejos(), self.hojeo.velocidad());
        self.medir_hojeo(s);
        self.ir(s, pagina);
        if self.notas.ajuste == Ajuste::Entera {
            self.hojeo.seguir(lejos, velocidad);
            self.hojeo.entrar(if adelante { 1 } else { -1 });
        }
    }

    /// Lo que ocupa un pliego de lado a lado, ya puesto en la ventana: dónde empieza y lo que mide.
    pub(super) fn ocupa(&self, pagina: u32) -> [f32; 2] {
        let puestas = self.puestas(&self.pliego(pagina), self.hueco[0]);
        match (puestas.first(), puestas.last()) {
            (Some(a), Some(b)) => [a.x, b.x + b.ancho - a.x],
            _ => [0.0, self.hueco[0]],
        }
    }

    /// Cómo se ve pasar: solo se dobla una hoja si la de al lado mide lo mismo.
    pub(super) fn como_pasa(&self, s: &State) -> Pasar {
        if s.oceano.quieto.get() || self.se_oye {
            return Pasar::Nada;
        }
        let pasar = s.preferencias.lectura.pasar;
        let suyo = self.ocupa(self.va)[1];
        let iguales = [true, false]
            .into_iter()
            .filter_map(|adelante| self.vecina(adelante))
            .all(|p| (self.ocupa(p)[1] - suyo).abs() < suyo * 0.04);
        if pasar == Pasar::Curva && !iguales {
            Pasar::Desliza
        } else {
            pasar
        }
    }

    /// Hay dos páginas a la vista y también a los lados: solo se vuelve la de fuera.
    pub(super) fn en_doble(&self) -> bool {
        self.pliego(self.va).len() == 2
            && [true, false]
                .into_iter()
                .filter_map(|adelante| self.vecina(adelante))
                .all(|p| self.pliego(p).len() == 2)
    }

    fn medir_hojeo(&mut self, s: &State) {
        let pasar = self.como_pasa(s);
        let ancho = if pasar == Pasar::Curva {
            self.ocupa(self.va)[1]
        } else {
            self.hueco[0]
        };
        self.hojeo.medir(ancho, pasar, self.en_doble(), false);
    }

    /// Los dedos, de lado, pasan la hoja; de arriba abajo, desplazan lo que hay. Dice si el gesto es suyo.
    pub(super) fn rodar(&mut self, s: &mut State, ev: &WheelEvent, ahora: f64) -> bool {
        if self.notas.ajuste != Ajuste::Entera || !ev.precise || ev.mods.cmd {
            return false;
        }
        let de_lado = ev.dx.abs() > ev.dy.abs() || self.hojeo.lejos() != 0.0;
        match ev.phase {
            _ if ev.momentum => return self.hojeo.se_mueve(),
            GesturePhase::Began => {
                self.medir_hojeo(s);
                self.hojeo.coger();
                return self.hojeo.lejos() != 0.0;
            }
            GesturePhase::Moved if !self.hojeo.cogida() || !de_lado => return false,
            GesturePhase::Moved => {
                let hay = [self.vecina(false).is_some(), self.vecina(true).is_some()];
                self.hojeo
                    .arrastrar(ev.dx, ahora, |hacia| hay[usize::from(hacia > 0)]);
            }
            GesturePhase::Ended => {
                let suyo = self.hojeo.lejos() != 0.0;
                if ev.cancelled {
                    self.hojeo.dejar();
                } else if let Some(hacia) = self.hojeo.soltar(ahora) {
                    self.pasar_a_la_vista(s, hacia > 0);
                }
                return suyo;
            }
        }
        true
    }

    pub(super) fn bajado(&self) -> f32 {
        self.bajado
    }

    /// Los párrafos de una página, si ya se sabe lo que pone.
    pub(super) fn trozos(&self, pagina: u32) -> Option<&Arc<Vec<Trozo>>> {
        self.trozos.get(&pagina)
    }

    /// Es una foto de una página: no trae texto, y macOS aún no la ha leído.
    fn sin_leer(&self, pagina: u32) -> bool {
        let muda = |t: &Arc<PaginaPdf>| t.texto.trim().is_empty();
        self.textos.get(&pagina).is_some_and(muda) && !self.escaneadas.contains(&pagina)
    }

    /// La siguiente que hay que leer: lo que se ve, lo que viene si se está oyendo y, si se busca o se pregunta, todas.
    fn la_que_toca_leer(&self) -> Option<u32> {
        let todas = matches!(self.panel, Some(Panel::Buscar | Panel::Preguntar));
        let oye = self.se_oye || self.voz.leyendo();
        let (vistas, _) = self.a_la_vista();
        let vistas = vistas
            .into_iter()
            .filter(|_| self.lector_listo || todas || oye);
        let vienen = self.por_delante(self.va).into_iter().filter(|_| oye);
        let desde_aqui = (self.va..self.paginas).chain(0..self.va).filter(|_| todas);
        vistas
            .chain(vienen)
            .chain(desde_aqui)
            .find(|p| self.sin_leer(*p))
    }

    /// Lee la siguiente página escaneada con el reconocimiento de macOS. Desde entonces es como las demás: se busca,
    /// se selecciona, se oye y se le pregunta.
    fn leer_escaneadas(&mut self, s: &mut State) {
        if self.leyendo.is_some() {
            return;
        }
        let (Some(pagina), Some(doc)) = (self.la_que_toca_leer(), self.doc.clone()) else {
            return;
        };
        self.leyendo = Some(pagina);
        avisar(s, move || {
            let hay = crate::reproduccion::captura::renglones(&doc, pagina);
            Box::new(Escaneada(pagina, hay.unwrap_or_default()))
        });
    }

    /// Ha llegado lo que dice una página.
    fn llega_texto(&mut self, s: &mut State, pagina: u32, texto: PaginaPdf) {
        self.textos.insert(pagina, Arc::new(texto));
        if self.panel == Some(Panel::Buscar) && !self.buscado.trim().is_empty() {
            let va = self.hallazgos.get(self.hallado).cloned();
            self.buscar();
            if let Some(i) = va.and_then(|v| self.hallazgos.iter().position(|h| *h == v)) {
                self.hallado = i;
            }
        }
        self.leer_escaneadas(s);
        let (van, total) = self.leidas();
        if self.preguntas.esperando && van >= total {
            preguntar::seguir(self, s);
        }
    }

    /// Parte en párrafos las páginas que se van a oír.
    fn preparar_trozos(&mut self, cuales: &[u32]) {
        for pagina in cuales {
            if self.trozos.contains_key(pagina) {
                continue;
            }
            let Some(t) = self.textos.get(pagina) else {
                continue;
            };
            if !self.sin_leer(*pagina) {
                self.trozos.insert(*pagina, Arc::new(texto::trozos(t)));
            }
        }
    }

    /// Pone en lo que lee la voz las páginas que ya tienen sus párrafos.
    fn poner_a_la_voz(&mut self, cuales: &[u32]) {
        for pagina in cuales {
            let (Some(suyos), Some(c)) = (
                self.trozos.get(pagina),
                self.hablado.capitulos.get_mut(*pagina as usize),
            ) else {
                continue;
            };
            if c.bloques.is_empty() {
                c.bloques = suyos.iter().map(en_parrafo).collect();
            }
        }
    }

    /// Traduce lo seleccionado, encima de donde está.
    pub(super) fn traducir(&mut self, s: &mut State) {
        let (Some(dice), Some(x)) = (self.dice(), &self.seleccion) else {
            return;
        };
        // Un PDF parte los renglones donde le cabe, no donde acaba la frase.
        let seguido = dice.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut t = Traduccion::nueva(&seguido, x.donde, self.hablado.idioma.as_deref());
        t.pedir(s);
        self.traduccion = Some(t);
    }

    /// Lee en voz alta desde lo seleccionado o desde esta página; si ya lee, para.
    pub(super) fn alternar_voz(&mut self, s: &mut State) {
        if self.voz.leyendo() {
            self.voz.parar();
            return;
        }
        let pagina = self.seleccion.as_ref().map_or(self.va, |x| x.pagina);
        if self.hablado.capitulos.is_empty() {
            self.hablado.capitulos = vec![Capitulo::default(); self.paginas as usize];
        }
        let cerca = self.por_delante(pagina);
        self.preparar_trozos(&cerca);
        self.poner_a_la_voz(&cerca);
        if self.hablado.idioma.is_none() {
            self.hablado.idioma = self
                .textos
                .get(&pagina)
                .and_then(|t| texto::lengua(&t.texto))
                .map(str::to_owned);
        }
        // Se empieza por el párrafo de lo seleccionado.
        let bloque = self.seleccion.take().and_then(|x| {
            let suyos = self.trozos.get(&pagina)?;
            suyos
                .iter()
                .position(|t| t.letras(&(0..t.dice.len())).end > x.tramo.start)
        });
        let desde = Sitio {
            capitulo: pagina,
            bloque: bloque.unwrap_or(0) as u32,
            byte: 0,
        };
        let gusto: Gusto = s.preferencias.lectura.clone();
        if !self.trozos.contains_key(&pagina) {
            // Si es una foto, que se vaya leyendo: se ha pedido oírla.
            self.lector_listo = true;
            s.avisar(
                Tono::Mal(Sujeto::del_visor(s)),
                t!("Aún se está leyendo esta página. Prueba en un momento"),
            );
        } else if let Err(no) = self.voz.leer(&self.hablado, desde, &gusto) {
            s.avisar(Tono::Mal(Sujeto::del_visor(s)), no);
        }
    }

    /// Esta página y las que vienen, que la voz va a necesitar.
    fn por_delante(&self, pagina: u32) -> Vec<u32> {
        (pagina..(pagina + 1 + POR_DELANTE).min(self.paginas)).collect()
    }

    /// Sigue a la voz: prepara lo que viene y va a la página que suena. Dice si hay que volver a pintar.
    fn seguir_a_la_voz(&mut self, s: &mut State, tx: &mut Tx) -> bool {
        if !self.voz.leyendo() {
            return false;
        }
        crate::reloj::Reloj::Voz.en(tx, std::time::Duration::from_millis(60));
        if let Some(doc) = self.doc.clone() {
            for p in self.por_delante(self.va) {
                self.pedir_texto(s, &doc, p, Urgencia::Pronto);
            }
        }
        let cerca = self.por_delante(self.va);
        self.preparar_trozos(&cerca);
        self.poner_a_la_voz(&cerca);
        let gusto = s.preferencias.lectura.clone();
        let mut cambio = false;
        if let Some(sitio) = self.voz.seguir(&self.hablado, &gusto) {
            cambio = true;
            if !self.pliego(self.va).contains(&sitio.capitulo) {
                if self.vecina(true) == Some(self.pliego(sitio.capitulo).start) {
                    self.pasar_a_la_vista(s, true);
                } else {
                    self.ir(s, sitio.capitulo);
                }
            }
        }
        if let Some(no) = self.voz.tomar_fallo() {
            s.avisar(Tono::Mal(Sujeto::del_visor(s)), no);
            cambio = true;
        }
        cambio
    }

    /// Las cajas de la frase a la que se ha ido desde una respuesta, si es de esta página.
    pub(super) fn frase_senalada(&self, pagina: u32) -> Vec<[f32; 4]> {
        let senalada = self
            .preguntas
            .senalada()
            .filter(|(a, _)| a.capitulo == pagina);
        let Some(((a, mide), t)) = senalada.zip(self.textos.get(&pagina)) else {
            return Vec::new();
        };
        let suyos = self.trozos.get(&pagina).cloned();
        let suyos = suyos.unwrap_or_else(|| Arc::new(texto::trozos(t)));
        let Some(trozo) = suyos.get(a.bloque as usize) else {
            return Vec::new();
        };
        renglones(
            t,
            &trozo.letras(&(a.byte as usize..(a.byte + mide) as usize)),
        )
    }

    /// Las cajas de la palabra que suena, si es de esta página.
    pub(super) fn palabra_que_suena(&self, pagina: u32) -> Vec<[f32; 4]> {
        let Some((sitio, bytes)) = self.voz.palabra().filter(|p| p.0.capitulo == pagina) else {
            return Vec::new();
        };
        let suyos = self.trozos.get(&pagina).zip(self.textos.get(&pagina));
        suyos
            .and_then(|(trozos, t)| {
                let letras = trozos.get(sitio.bloque as usize)?.letras(&bytes);
                Some(renglones(t, &letras))
            })
            .unwrap_or_default()
    }

    /// Lo seleccionado, con su autor, su título y su página.
    pub(super) fn citar(&mut self, s: &mut State, tx: &mut Tx, titulo: &str) {
        if self.datos.as_ref().is_some_and(|d| !d.se_copia) {
            s.avisar(Tono::Mal(Sujeto::del_visor(s)), *NO_SE_COPIA);
            return;
        }
        let (Some(dice), Some(x)) = (self.dice(), &self.seleccion) else {
            return;
        };
        let suyos = self.datos.as_ref();
        let autor: Vec<String> = suyos
            .and_then(|d| d.autor.clone())
            .filter(|a| !a.trim().is_empty())
            .into_iter()
            .collect();
        let titulo = suyos
            .and_then(|d| d.titulo.as_deref())
            .filter(|t| !t.trim().is_empty())
            .unwrap_or(titulo);
        let donde = format!("p. {}", self.numero(x.pagina));
        tx.copy(cita(&dice, &autor, titulo, Some(&donde)));
        self.seleccion = None;
        s.avisar(Tono::Bien, t!("Copiado con su autor"));
    }

    /// Se ha desplazado: dice si cambia de página.
    pub(super) fn deslizar(&mut self, s: &mut State, y: f32) -> bool {
        if (self.bajado - y).abs() < 0.5 {
            return false;
        }
        self.bajado = y;
        let medio = y + self.hueco[1] * 0.4;
        let va = self
            .filas()
            .iter()
            .rev()
            .find(|f| f.1 <= medio)
            .map_or(0, |f| f.0.start);
        let cambia = !self.pliego(self.va).contains(&va);
        if cambia {
            self.va = va;
            self.sin_guardar = Some(self.ahora);
        }
        let antes = self.laminas.len();
        self.pedir(s);
        cambia || self.laminas.len() != antes
    }

    pub(super) fn abrir(&mut self, s: &mut State, tx: &mut Tx, panel: Panel) {
        self.acabar_nota(s);
        self.dejar_campo(s, None);
        self.ir_a = None;
        self.panel = (self.panel != Some(panel)).then_some(panel);
        if self.panel.is_some() {
            self.regreso.abrir_por_dentro(tx, panel.clave());
        }
        match self.panel {
            Some(Panel::Buscar) => {
                tx.focus_when_shown("busca-en-papel", false);
                self.leer_todo(s);
            }
            Some(Panel::Preguntar) => {
                s.visor.busca.focused = false;
                s.visor.escribe = TextEdit::default();
                tx.focus_when_shown("pregunta-de-libro", false);
                // Que esté leído para cuando se acabe de escribir.
                self.leer_todo(s);
            }
            _ => s.visor.busca.focused = false,
        }
    }

    /// Se abre por la página en la que sale lo que se buscaba en la Biblioteca.
    pub(super) fn empezar_buscando(&mut self, s: &mut State, pagina: u32) {
        self.panel = Some(Panel::Buscar);
        self.va = pagina.min(self.paginas - 1);
        self.llevar(self.va);
        self.leer_todo(s);
    }

    /// Para buscar hace falta el texto de todas las páginas: se piden detrás de lo que se ve.
    fn leer_todo(&mut self, s: &mut State) {
        let Some(doc) = self.doc.clone() else { return };
        for pagina in 0..self.paginas.min(MAX_BUSCADAS) {
            self.pedir_texto(s, &doc, pagina, Urgencia::DeFondo);
        }
    }

    pub(super) fn hay_texto(&self) -> bool {
        self.textos.values().any(|t| !t.texto.trim().is_empty())
    }

    /// Páginas ya leídas, y las que hay que leer.
    pub(super) fn leidas(&self) -> (usize, usize) {
        let por_leer = self.textos.keys().filter(|p| self.sin_leer(**p)).count();
        (
            self.textos.len() - por_leer,
            self.paginas.min(MAX_BUSCADAS) as usize,
        )
    }

    fn buscar(&mut self) {
        let mut paginas: Vec<_> = self.textos.iter().collect();
        paginas.sort_unstable_by_key(|(p, _)| **p);
        self.hallazgos = texto::buscar(&paginas, &self.buscado);
        self.hallado = self
            .hallazgos
            .iter()
            .position(|h| h.pagina >= self.va)
            .unwrap_or(0);
    }

    pub(super) fn otro_hallazgo(&mut self, s: &mut State, paso: isize) {
        let n = self.hallazgos.len();
        if n > 0 {
            let i = (self.hallado as isize + paso).rem_euclid(n as isize) as usize;
            self.ir_al_hallazgo(s, i);
        }
    }

    pub(super) fn ir_al_hallazgo(&mut self, s: &mut State, cual: usize) {
        if let Some(h) = self.hallazgos.get(cual) {
            let pagina = h.pagina;
            self.hallado = cual;
            if !self.pliego(self.va).contains(&pagina) {
                self.saltar(s, pagina);
            }
        }
    }

    pub(super) fn guardar(&self, s: &mut State) {
        let vacias = Notas {
            titulo: None,
            ruta: None,
            ..self.notas.clone()
        } == Notas::default();
        let suyas = Notas {
            titulo: Some(self.titulo.clone()),
            ruta: Some(self.ruta.clone()),
            ..self.notas.clone()
        };
        guardar(s, &self.clave, &suyas, vacias);
    }

    /// Cambia cómo se ve, y lo recuerda para este PDF.
    pub(super) fn cambiar(&mut self, s: &mut State, cambio: impl FnOnce(&mut Self)) {
        let va = self.va;
        cambio(self);
        self.guardar(s);
        self.ir(s, va);
    }

    pub(super) fn acercar(&mut self, s: &mut State, k: f32) {
        let ahora = self.escala(self.va);
        self.cambiar(s, |p| {
            p.zoom = (ahora * k).clamp(*ZOOM.start(), *ZOOM.end());
            p.notas.ajuste = Ajuste::Zoom;
        });
    }

    /// Mientras se mueven los dedos, la lámina de antes se estira; la buena se pide al soltar.
    pub(super) fn pellizcar(&mut self, s: &mut State, k: f32, acaba: bool) {
        self.zoom = (self.escala(self.va) * k).clamp(*ZOOM.start(), *ZOOM.end());
        self.notas.ajuste = Ajuste::Zoom;
        self.llevar(self.va);
        if acaba {
            self.guardar(s);
            self.pedir(s);
        }
    }

    pub(super) fn por_ciento(&self) -> u32 {
        (self.escala(self.va) * 100.0).round() as u32
    }

    pub(super) fn alternar_senal(&mut self, s: &mut State) {
        let va = self.va;
        match self.notas.senales.binary_search(&va) {
            Ok(i) => _ = self.notas.senales.remove(i),
            Err(i) => self.notas.senales.insert(i, va),
        }
        self.guardar(s);
    }

    /// El ratón baja, se mueve o se suelta sobre una página. `x` e `y` van de cero a uno en ella.
    pub(super) fn arrastrar(&mut self, s: &mut State, tx: &mut Tx, pagina: u32, d: &Drag) {
        let Some(texto) = self.textos.get(&pagina).cloned() else {
            return;
        };
        let [zx, zy, zw, zh] = self.zona(pagina);
        let en = |x: f32, y: f32| [zx + (x / d.w.max(1.0)) * zw, zy + (y / d.h.max(1.0)) * zh];
        match d.phase {
            Phase::Down => {
                let aqui = en(d.x, d.y);
                let letra = tramo_en(&texto, aqui);
                let habia = self.seleccion.take().filter(|x| x.pagina == pagina);
                if let (true, Some(mut x), Some(i)) = (d.press_mods().shift, habia, letra) {
                    x.alargar(i);
                    x.acabada = false;
                    self.seleccion = Some(x);
                } else if let Some(i) = letra {
                    let tramo = match d.clicks {
                        2 => texto::palabra(&texto, i),
                        3.. => texto::renglon_de(&texto, i),
                        _ => i..i,
                    };
                    self.seleccion = Some(Seleccion {
                        pagina,
                        ancla: i,
                        tramo,
                        donde: d.window_point(),
                        desde: d.window_point()[1],
                        acabada: false,
                    });
                }
            }
            Phase::Move => {
                let hasta = tramo_en(&texto, en(d.x, d.y));
                if let (Some(x), Some(hasta)) = (&mut self.seleccion, hasta)
                    && x.pagina == pagina
                    && d.clicks < 2
                {
                    x.llevar(hasta);
                }
            }
            Phase::Up => {
                if let Some(x) = &mut self.seleccion {
                    x.acabada = true;
                    x.donde = d.window_point();
                }
                if self.seleccion.as_ref().is_none_or(|x| x.tramo.is_empty()) {
                    self.seleccion = None;
                    self.pulsar(s, tx, pagina, en(d.x, d.y), d.window_point());
                }
            }
        }
    }

    /// Un clic sin arrastrar: un enlace o una marca.
    fn pulsar(
        &mut self,
        s: &mut State,
        tx: &mut Tx,
        pagina: u32,
        aqui: [f32; 2],
        en_la_ventana: [f32; 2],
    ) {
        let dentro = |c: &[f32; 4]| {
            (c[0]..c[0] + c[2]).contains(&aqui[0]) && (c[1]..c[1] + c[3]).contains(&aqui[1])
        };
        let suya = self
            .notas
            .marcas
            .iter()
            .position(|m| m.pagina == pagina && m.cajas.iter().any(dentro));
        if let Some(i) = suya {
            self.escribir_nota(s, tx, i);
            return;
        }
        let enlace = self
            .textos
            .get(&pagina)
            .and_then(|t| t.enlaces.iter().find(|e| dentro(&e.caja)).cloned());
        if let Some(e) = enlace {
            if let Some(ir) = e.ir {
                self.saltar(s, ir.pagina);
            } else if let Some(web) = e.fuera {
                super::abrir_direccion(s, tx, &web);
            } else if let Some((dice, quien)) = e.nota {
                self.ajena = Some(Ajena {
                    dice,
                    quien,
                    donde: en_la_ventana,
                });
            }
        }
    }

    pub(super) fn dice(&self) -> Option<String> {
        let x = self.seleccion.as_ref()?;
        let t = self.textos.get(&x.pagina)?;
        Some(texto::seguido(t, &x.tramo))
    }

    pub(super) fn seleccionar_pagina(&mut self) {
        if let Some(t) = self.textos.get(&self.va) {
            self.seleccion = Some(Seleccion {
                pagina: self.va,
                ancla: 0,
                tramo: 0..t.letras.len(),
                donde: [self.hueco[0] / 2.0, 140.0],
                desde: 140.0,
                acabada: true,
            });
        }
    }

    pub(super) fn copiar(&mut self, s: &mut State, tx: &mut Tx) {
        // Quien hizo el PDF puede pedir que no se copie. Se respeta y se dice.
        if self.datos.as_ref().is_some_and(|d| !d.se_copia) {
            s.avisar(Tono::Mal(Sujeto::del_visor(s)), *NO_SE_COPIA);
        } else if let Some(dice) = self.dice() {
            tx.copy(dice);
            self.seleccion = None;
        }
    }

    pub(super) fn marcar(
        &mut self,
        s: &mut State,
        tx: &mut Tx,
        como: Como,
        color: Rotulador,
        nota: bool,
    ) {
        let (Some(dice), Some(x)) = (self.dice(), self.seleccion.take()) else {
            return;
        };
        // La que se escribe va por su puesto, y los puestos van a cambiar.
        self.acabar_nota(s);
        let cajas = self
            .textos
            .get(&x.pagina)
            .map(|t| renglones(t, &x.tramo))
            .unwrap_or_default();
        let donde = self
            .notas
            .marcas
            .partition_point(|m| (m.pagina, m.de) < (x.pagina, x.tramo.start));
        self.notas.marcas.insert(
            donde,
            Anotado {
                pagina: x.pagina,
                de: x.tramo.start,
                a: x.tramo.end,
                cajas,
                como,
                color,
                dice,
                nota: String::new(),
            },
        );
        self.guardar(s);
        if nota {
            self.escribir_nota(s, tx, donde);
        }
    }

    pub(super) fn escribir_nota(&mut self, s: &mut State, tx: &mut Tx, cual: usize) {
        self.acabar_nota(s);
        self.dejar_campo(s, None);
        if let Some(m) = self.notas.marcas.get(cual) {
            // Lo que se pregunta se escribe en el mismo sitio: acabaría en la nota.
            self.panel = self.panel.filter(|p| *p != Panel::Preguntar);
            s.visor.escribe = TextEdit::new(m.nota.as_str());
            self.escribiendo = Some(cual);
            tx.focus_when_shown("nota-de-papel", false);
        }
    }

    pub(super) fn acabar_nota(&mut self, s: &mut State) {
        if let Some(m) = self
            .escribiendo
            .take()
            .and_then(|i| self.notas.marcas.get_mut(i))
            .filter(|m| m.nota != s.visor.escribe.text.trim())
        {
            m.nota = s.visor.escribe.text.trim().to_owned();
            self.guardar(s);
        }
    }

    pub(super) fn quitar(&mut self, s: &mut State, cual: usize) {
        if cual < self.notas.marcas.len() {
            if self.escribiendo != Some(cual) {
                self.acabar_nota(s);
            }
            self.notas.marcas.remove(cual);
            self.escribiendo = None;
            self.guardar(s);
        }
    }

    /// Las marcas como las escribe el taller en una copia.
    fn para_el_taller(&self) -> Vec<MarcaPdf> {
        self.notas
            .marcas
            .iter()
            .map(|m| MarcaPdf {
                pagina: m.pagina,
                cajas: m.cajas.clone(),
                como: match m.como {
                    Como::Resaltar => ComoMarca::Resaltar,
                    Como::Subrayar => ComoMarca::Subrayar,
                    Como::Tachar => ComoMarca::Tachar,
                },
                color: m.color.color().map(|n| f32::from(n) / 255.0),
                nota: m.nota.clone(),
            })
            .collect()
    }

    /// Guarda una copia con las marcas dentro, para abrirla en cualquier sitio. El original no se toca.
    pub(super) fn exportar(&self, titulo: &str, tx: &mut Tx) {
        let Some(doc) = self.doc.clone() else { return };
        let (marcas, con) = (self.para_el_taller(), self.notas.rellenos.clone());
        let nombre = if con.is_empty() {
            tf!("{titulo} con notas.pdf")
        } else {
            tf!("{titulo} relleno.pdf")
        };
        let original = (!con.is_empty()).then(|| self.ruta.clone());
        super::guardar_donde_diga(tx, nombre, move |ruta| {
            // Encima del original se perdería el formulario en blanco.
            if original.is_some_and(|o| es_el_mismo(&o, &ruta)) {
                return Err(t!("ese es el original. Ponle otro nombre a la copia").to_owned());
            }
            undaload_engines::de_paso::escribir_entero(&ruta, "notas", |destino| {
                doc.anotar_pdf(marcas, con, destino)
                    .esperar()
                    .map_err(|e| e.to_string())
            })
        });
    }

    /// Imprime sin que la app abra el PDF: el taller hace láminas y se imprimen las láminas.
    pub(super) fn imprimir(&mut self, s: &mut State) {
        let Some(doc) = self.doc.clone() else { return };
        if self.imprimiendo {
            return;
        }
        self.imprimiendo = true;
        let (paginas, con) = (self.paginas, self.notas.rellenos.clone());
        avisar(s, move || {
            Box::new(Impreso(super::imprenta::preparar(&doc, paginas, &con)))
        });
    }
}

textos! { const NO_SE_COPIA: &str = t!("Quien hizo este PDF no deja copiar su texto"); }
/// Páginas que se miden de una vez.
const TANDA: usize = 256;
/// Páginas en las que se busca.
const MAX_BUSCADAS: u32 = 5000;

/// Con el tipo puesto: sin él, lo que hace cada una tendría que decirlo.
const fn una(
    tecla: &'static str,
    que: &'static str,
    hacer: fn(&mut Papel, &mut State, &mut Tx),
) -> Tecla<Papel> {
    teclas::tecla(tecla, que, hacer)
}

textos! { /// Las de un PDF.
pub(in crate::visor) const TECLAS: Vec<Tecla<Papel>> = vec![
    una("←", t!("Pasar de página"), |v, s, _| v.pasar(s, false)),
    una("→", t!("Pasar de página"), |v, s, _| v.pasar(s, true)),
    una(" ", t!("Pasar de página"), |v, s, tx| v.a_saltos(s, tx, true)),
    una("⇧ ", "", |v, s, tx| v.a_saltos(s, tx, false)),
    una("⇞", "", |v, s, _| v.pasar(s, false)),
    una("⇟", "", |v, s, _| v.pasar(s, true)),
    una("↑", "", |v, _, tx| v.desplazar(tx, -0.14)),
    una("↓", "", |v, _, tx| v.desplazar(tx, 0.14)),
    una("↖", t!("Ir al principio o al final"), |v, s, _| {
        v.saltar(s, 0);
    }),
    una("↘", t!("Ir al principio o al final"), |v, s, _| {
        v.saltar(s, v.paginas - 1);
    }),
    una("⌘[", t!("Volver a donde estabas"), |v, s, _| v.volver(s)),
    una("T", t!("Índice"), |v, s, tx| v.abrir(s, tx, Panel::Indice)),
    una("P", t!("Todas las páginas"), |v, s, tx| {
        v.abrir(s, tx, Panel::Miniaturas);
    }),
    una("⇧P", t!("Ir a una página"), |v, _, tx| v.escribir_pagina(tx)),
    una("⌘F", t!("Buscar"), |v, s, tx| {
        if v.panel == Some(Panel::Buscar) {
            tx.focus_when_shown("busca-en-papel", false);
        } else {
            v.abrir(s, tx, Panel::Buscar);
        }
    }),
    una(
        "⌘G",
        t!("Lo siguiente encontrado, o lo de antes"),
        |v, s, _| {
            v.otro_hallazgo(s, 1);
        },
    ),
    una(
        "⇧⌘G",
        t!("Lo siguiente encontrado, o lo de antes"),
        |v, s, _| {
            v.otro_hallazgo(s, -1);
        },
    ),
    una(
        "0",
        t!("La página entera, a lo ancho o a su tamaño"),
        |v, s, _| {
            v.cambiar(s, |p| p.notas.ajuste = Ajuste::Entera);
        },
    ),
    una(
        "2",
        t!("La página entera, a lo ancho o a su tamaño"),
        |v, s, _| {
            v.cambiar(s, |p| p.notas.ajuste = Ajuste::Ancho);
        },
    ),
    una(
        "1",
        t!("La página entera, a lo ancho o a su tamaño"),
        |v, s, _| {
            v.cambiar(s, |p| {
                p.zoom = 1.0;
                p.notas.ajuste = Ajuste::Zoom;
            });
        },
    ),
    una("+", t!("Acercar o alejar"), |v, s, _| v.acercar(s, 1.2)),
    una("-", t!("Acercar o alejar"), |v, s, _| v.acercar(s, 1.0 / 1.2)),
    una("⌘+", "", |v, s, _| v.acercar(s, 1.2)),
    una("⌘=", "", |v, s, _| v.acercar(s, 1.2)),
    una("⌘-", "", |v, s, _| v.acercar(s, 1.0 / 1.2)),
    una("D", t!("Dos páginas a la vez"), |v, s, _| {
        v.cambiar(s, |p| p.notas.dobles = !p.notas.dobles);
    }),
    una("M", t!("Sin márgenes"), |v, s, _| {
        v.cambiar(s, |p| p.notas.sin_margenes = !p.notas.sin_margenes);
    }),
    una("C", t!("Papel oscuro"), |v, s, _| {
        v.cambiar(s, |p| p.notas.noche = !p.notas.noche);
    }),
    una("V", t!("Leer en voz alta"), |v, s, _| v.alternar_voz(s)),
    una(
        "B",
        t!("Dejar una señal en la página, o quitarla"),
        |v, s, _| {
            v.alternar_senal(s);
        },
    ),
    una("H", t!("Resaltar lo seleccionado"), |v, s, tx| {
        v.marcar(s, tx, Como::Resaltar, Rotulador::default(), false);
    })
    .si(|v, _| v.seleccion.is_some()),
    una("⌘A", t!("Seleccionar la página"), |v, _, _| {
        v.seleccionar_pagina();
    })
    .si(|_, tx| !tx.text_focused()),
    una("⌘C", "", |v, s, tx| v.copiar(s, tx)).si(|v, _| v.seleccion.is_some()),
    una("⌘P", t!("Imprimir"), |v, s, _| v.imprimir(s)),
    una("I", t!("Sobre este PDF"), |v, s, tx| {
        v.abrir(s, tx, Panel::Ficha);
    }),
]; }

impl Papel {
    /// Con la página entera a la vista, pasa una; más cerca, se desliza casi una pantalla.
    fn a_saltos(&mut self, s: &mut State, tx: &mut Tx, adelante: bool) {
        if self.notas.ajuste == Ajuste::Entera {
            self.pasar(s, adelante);
        } else {
            self.desplazar(tx, if adelante { 0.86 } else { -0.86 });
        }
    }
}

impl Contesta for Papel {
    fn preguntas(&mut self) -> &mut Preguntas {
        &mut self.preguntas
    }

    fn las_preguntas(&self) -> &Preguntas {
        &self.preguntas
    }

    fn material(&mut self, s: &mut State) -> Option<Material> {
        let (van, total) = self.leidas();
        if van < total {
            self.leer_todo(s);
            return None;
        }
        let (textos, trozos, paginas) = (self.textos.clone(), self.trozos.clone(), self.paginas);
        Some(Material {
            libro: Box::new(move || {
                Arc::new(en_libro(paginas, |pagina| {
                    let suyos = trozos.get(&pagina).cloned();
                    suyos.or_else(|| Some(Arc::new(texto::trozos(textos.get(&pagina)?))))
                }))
            }),
            hasta: None,
        })
    }

    fn archivo(&self) -> &std::path::Path {
        &self.ruta
    }

    fn se_lee_poco_a_poco(&self) -> bool {
        false
    }

    fn hay_algo_leido(&self) -> bool {
        true
    }

    fn cuanto_falta(&self) -> Option<String> {
        let (van, total) = self.leidas();
        (van < total).then(|| tf!("Leyéndolo: {van} de {total} páginas"))
    }

    fn donde_esta(&self, a: Sitio) -> String {
        tf!("Página {}", self.numero(a.capitulo))
    }

    fn ir_a_la_cita(&mut self, s: &mut State, a: Sitio) {
        if !self.pliego(self.va).contains(&a.capitulo) {
            self.saltar(s, a.capitulo);
        }
    }

    fn cerrar_panel(&mut self) {
        self.panel = None;
    }
}

/// Las páginas, como un libro con un capítulo por cada una.
pub(super) fn en_libro(paginas: u32, de_una: impl Fn(u32) -> Option<Arc<Vec<Trozo>>>) -> Libro {
    let capitulo = |pagina| Capitulo {
        bloques: de_una(pagina)
            .iter()
            .flat_map(|t| t.iter())
            .map(en_parrafo)
            .collect(),
    };
    Libro {
        capitulos: (0..paginas).map(capitulo).collect(),
        ..Libro::default()
    }
}

fn en_parrafo(t: &Trozo) -> Bloque {
    Bloque::Parrafo(Parrafo {
        texto: t.dice.clone(),
        ..Parrafo::default()
    })
}

impl todas::ConTodas for Papel {
    fn todas(&mut self) -> &mut Todas {
        &mut self.todas
    }

    fn clave(&self) -> &str {
        &self.clave
    }

    fn ir_a_la_nota(&mut self, s: &mut State, _: Option<&str>, donde: Donde) {
        if let Donde::Pagina(pagina) = donde {
            self.saltar(s, pagina);
        }
    }
}

impl traducir::Traduce for Papel {
    fn traduccion(&mut self) -> &mut Option<Traduccion> {
        &mut self.traduccion
    }
}

impl Visor for Papel {
    fn se_lleva(&self) -> bool {
        true
    }

    fn ofrece(&self, s: &State, _: &Pase) -> Vec<crate::menus::Linea> {
        self.lineas(s)
    }

    fn hacer(&mut self, s: &mut State, pase: &mut Pase, orden: &str, tx: &mut Tx) {
        self.del_menu(s, pase, orden, tx);
    }

    fn pintar(&self, s: &State, l: &crate::vista::Lienzo, pase: &Pase) -> crate::visor::Partes {
        self.ver(s, l, pase)
    }

    fn de_noche(&self) -> bool {
        self.notas.noche
    }

    /// Una página escaneada es una foto: su texto se copia leyéndola.
    fn a_la_vista(&self) -> Vec<(taller::Documento, u32)> {
        let Some(doc) = &self.doc else {
            return Vec::new();
        };
        let (vistas, _) = Self::a_la_vista(self);
        vistas.into_iter().map(|p| (doc.clone(), p)).collect()
    }

    fn tecla(&mut self, s: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        teclas::hacer(&TECLAS[..], self, s, ev, tx)
    }

    fn orden(&mut self, s: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        teclas::hacer(&TECLAS[..], self, s, ev, tx)
    }

    fn a_salvo(&mut self, s: &mut State) -> bool {
        let habia = self.escribiendo.is_some();
        self.acabar_nota(s);
        self.dejar_campo(s, None) || habia
    }

    fn escribe(&self) -> bool {
        self.ir_a.is_some()
    }

    fn escapar(&mut self) -> bool {
        self.ir_a.take().is_some()
            || self.traduccion.take().is_some()
            || self.ajena.take().is_some()
            || self.seleccion.take().is_some()
            || self.panel.take().is_some()
    }

    fn latir(&mut self, s: &mut State, _: &mut Pase, ahora: f64, tx: &mut Tx) -> bool {
        self.ahora = ahora;
        self.se_oye = tx.system_screen_reader();
        if self.hojeo.latir(ahora) {
            tx.wake_after(std::time::Duration::ZERO);
        }
        let mut cambio = self.hojeo.cambia();
        cambio |= self.preguntas.latir(ahora, tx);
        cambio |= self.seguir_a_la_voz(s, tx);
        self.leer_escaneadas(s);
        if self.se_oye {
            let (vistas, _) = Self::a_la_vista(self);
            let antes = self.trozos.len();
            self.preparar_trozos(&vistas);
            cambio |= self.trozos.len() != antes;
        }
        if let Some(y) = self.por_llevar.take() {
            tx.scroll_to_instant(vista::CLAVE, 0.0, y);
            self.bajado = y;
        }
        if self.panel == Some(Panel::Buscar) && s.visor.busca.text != self.buscado {
            if self.escrito.0 != s.visor.busca.text {
                self.escrito = (s.visor.busca.text.clone(), ahora);
            }
            let falta = PAUSA - (ahora - self.escrito.1);
            if falta <= 0.0 {
                self.buscado.clone_from(&self.escrito.0);
                self.buscar();
                cambio = true;
            } else {
                tx.wake_after(std::time::Duration::from_secs_f64(falta + 0.01));
            }
        }
        if let Some(desde) = self.sin_guardar {
            let falta = 2.0 - (ahora - desde);
            if falta <= 0.0 {
                self.sin_guardar = None;
                super::apuntar_sitio(s, &self.clave, self.marca());
            } else {
                tx.wake_after(std::time::Duration::from_secs_f64(falta + 0.05));
            }
        }
        cambio
    }

    fn recibir(&mut self, s: &mut State, pase: &mut Pase, noticia: Noticia) {
        let noticia = match noticia.downcast::<todas::Llega>() {
            Ok(t) => return self.todas.recibir(*t),
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<traducir::Llega>() {
            Ok(t) => {
                if let Some(suya) = &mut self.traduccion {
                    suya.recibir(*t);
                }
                return;
            }
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<preguntar::Llega>() {
            Ok(p) => return self.preguntas.recibir(*p),
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<Llegada>() {
            // La que se pidió antes de rellenar algo más llega tarde.
            Ok(l) if l.clave.3 != self.vez => return,
            Ok(l) => {
                if let Some(x) = self.laminas.iter_mut().find(|x| x.0 == l.clave) {
                    x.1 = match l.hoja {
                        Ok(c) => Hoja::Vista(c),
                        Err(e) => Hoja::No(e),
                    };
                    // La de otro tamaño ya no hace falta.
                    let clave = l.clave;
                    self.laminas.retain(|(k, _)| k.0 != clave.0 || *k == clave);
                }
                return;
            }
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<DeTexto>() {
            Ok(t) => return self.llega_texto(s, t.0, t.1.unwrap_or_default()),
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<Medidas>() {
            Ok(m) => {
                for (i, suya) in m.1.into_iter().enumerate() {
                    if let Some(x) = self.medidas.get_mut(m.0 + i) {
                        *x = suya.or(*x);
                    }
                }
                self.llevar(self.va);
                self.pedir(s);
                return;
            }
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<Mini>() {
            Ok(m) => {
                let suya = m.1.map_or(Hoja::No(String::new()), Hoja::Vista);
                self.minis.insert(m.0, suya);
                return;
            }
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<Contenido>() {
            Ok(c) => {
                if let Some(z) = c.1.filter(|z| z[2] > 0.1 && z[3] > 0.1) {
                    self.contenidos.insert(c.0, con_aire(z));
                    self.llevar(self.va);
                    self.pedir(s);
                }
                return;
            }
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<Impreso>() {
            Ok(i) => {
                self.imprimiendo = false;
                let fin =
                    i.0.and_then(|pdf| super::imprenta::mandar(pdf, &pase.titulo));
                if let Err(e) = fin {
                    s.avisar(
                        Tono::Mal(Sujeto::del_visor(s)),
                        tf!("No se ha podido imprimir: {e}"),
                    );
                }
                return;
            }
            Err(n) => n,
        };
        let noticia = match noticia.downcast::<Escaneada>() {
            Ok(e) => {
                self.leyendo = None;
                self.lector_listo = true;
                self.escaneadas.insert(e.0);
                return self.llega_texto(s, e.0, taller::como_pagina(&e.1));
            }
            Err(n) => n,
        };
        if let Ok(d) = noticia.downcast::<Datos>() {
            self.datos = d.0;
        }
    }

    fn otra_clave(&mut self, clave: &str) {
        clave.clone_into(&mut self.clave);
    }

    fn marca(&self) -> Option<Marca> {
        Some(Marca {
            // Con dos páginas a la vista, se va por la segunda.
            parte: self.pliego(self.va).end - 1,
            de: self.paginas,
            donde: self.va.to_string(),
        })
    }
}

/// ¿Llevan las dos rutas al mismo archivo?
fn es_el_mismo(una: &std::path::Path, otra: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let quien = |r: &std::path::Path| r.metadata().ok().map(|m| (m.dev(), m.ino()));
    una == otra || quien(una).is_some_and(|u| quien(otra) == Some(u))
}

/// Un poco de margen alrededor de lo escrito: a sangre se lee peor.
fn con_aire([x, y, w, h]: [f32; 4]) -> [f32; 4] {
    const AIRE: f32 = 0.018;
    let (x0, y0) = ((x - AIRE).max(0.0), (y - AIRE).max(0.0));
    let (x1, y1) = ((x + w + AIRE).min(1.0), (y + h + AIRE).min(1.0));
    [x0, y0, x1 - x0, y1 - y0]
}

impl Papel {
    fn desplazar(&self, tx: &mut Tx, pantallas: f32) {
        let alto = self.hueco[1];
        tx.read_scroll_offset(vista::CLAVE, move |_: &mut State, pos, tx: &mut Tx| {
            if let Some(pos) = pos {
                let y = (pos.offset[1] + alto * pantallas).clamp(0.0, pos.max[1]);
                tx.scroll_to(vista::CLAVE, 0.0, y);
            }
        });
    }
}

#[cfg(test)]
mod pruebas;
