//! Libros, PDF, textos, tablas y fichas. Aquí se abre el archivo y, según lo que lleve dentro y no según cómo se
//! llame, sigue el visor que le toca.
//!
//! Lo lee el taller, encerrado. Lo que no sabe leer lo enseña la vista rápida de macOS, y lo que ni ella, una
//! ficha que dice lo que es y con qué se abre.

mod apuntes;
mod arbol;
pub(super) mod barra;
pub mod de_fuera;
mod de_pie;
mod ficha;
mod gusto;
pub(super) mod imprenta;
pub(crate) mod juntar;
mod largo;
pub(super) mod libro;
pub(crate) mod muestras;
mod musica;
mod pagina;
pub(super) mod papel;
pub(super) mod piezas;
mod preguntar;
mod reanclar;
mod tablas;
mod texto;
pub(crate) mod todas;
mod traducir;
pub(crate) mod traidos;

use std::path::PathBuf;

use rune::{Key, KeyEvent, Tx};
use undaload_engines::formatos;
use undaload_engines::store::Marca;
use undaload_engines::taller::lectura::Lectura;
use undaload_engines::taller::{
    self, Clase, DatosMalla, Fallo, Lanzador, Limites, ParteLarga, Taller,
};

pub use gusto::Gusto;
pub(crate) use gusto::es_oscuro;
pub(crate) use musica::{Suelta, llega, soltar_si_sobra};
/// El papel de noche, para las escenas.
pub(crate) const PAPEL_DE_NOCHE: gusto::Papel = gusto::Papel::Noche;
pub(super) use libro::{en_texto, llanas};

use super::lamina::Cuadro;
use super::mandos::Clave;
use super::pieza::Pieza;
use super::{Especie, Noticia, Partes, Pase, Visor, avisar};
use crate::errores::Sujeto;
use crate::state::{State, Tono};
use crate::vista::{Lienzo, espera_de_visor};
use apuntes::Apuntes;
use arbol::Arbol;
use ficha::{Ficha, Sabido};
use libro::{Lector, enciclopedia};
use papel::Papel;
use tablas::Tablas;
use texto::{DeVideo, Texto};
use undaload_engines::fallos::HaFallado as _;

/// Mientras se abre, o por qué no se abre.
#[derive(Debug)]
struct Abriendo {
    nombre: String,
    clave: String,
    /// Es un PDF con contraseña: se guarda abierto para dársela.
    con_clave: Option<taller::Documento>,
    va: Clave,
}

/// Lo que ha salido de abrirlo.
enum Traido {
    Leido(taller::Documento, Box<Lectura>, String),
    Pdf(taller::Documento, u32, String),
    ConClave(taller::Documento, bool),
    /// Es una imagen, un dibujo o un mapa: lo enseña el visor de las fotos.
    Imagen,
    Pieza(taller::Documento, Box<DatosMalla>),
    /// Música escrita, con su primera pista ya tocada.
    Suena(Box<musica::Tocada>),
    /// Un texto o una tabla que no cabe de una vez.
    Largo(taller::Documento, Box<ParteLarga>),
    No(Fallo, Option<Box<Sabido>>),
    /// Es un ZIP por dentro, y le falta el final.
    Cortado,
}

/// Abre el panel de la letra del libro que se lee, para las escenas.
pub(crate) fn abrir_la_letra(s: &mut State) {
    super::llegar::<Lector>(s, |v, _, _| v.ensenar_la_letra());
}

/// Con qué se arranca el taller. En las pruebas, con algo que no arranca: el programa de las pruebas no sabe
/// hacer de taller.
pub(crate) fn lanzador(puesto: Option<Lanzador>) -> std::io::Result<Lanzador> {
    if let Some(suyo) = puesto {
        return Ok(suyo);
    }
    if cfg!(test) {
        return Ok(Lanzador {
            programa: "/usr/bin/false".into(),
        });
    }
    Lanzador::este()
}

/// El de un archivo que es un ZIP por dentro y al que le falta el final.
pub(super) fn incompleto(s: &mut State, pase: &Pase) -> Box<dyn Visor> {
    Box::new(Ficha::incompleta(s, pase))
}

pub(super) fn nuevo(s: &mut State, pase: &Pase) -> Box<dyn Visor> {
    let ruta = pase.ruta().to_owned();
    let nombre = ruta
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let v = Abriendo {
        nombre: nombre.clone(),
        clave: pase.clave.clone(),
        con_clave: None,
        va: Clave::PorPoner,
    };
    let (motores, clave) = (s.entorno.motores(), pase.clave.clone());
    let puesto = s.visor.lanzador.clone();
    let programa = pase.especie == Especie::Programa;
    let suya = ruta.clone();
    let donde = pase.marca.as_ref().map(|m| m.donde.clone());
    avisar(s, move || {
        let abierto = lanzador(puesto)
            .map_err(|e| Fallo::SinTaller(e.to_string()))
            .and_then(|l| {
                let t = Taller::nuevo(l.clone(), Limites::default());
                let doc = taller::abrir(&t, &ruta)
                    .map_err(|e| Fallo::SinTaller(undaload_engines::fallos::en_frase(e)))?;
                // De un programa no se le pide nada a macOS: se mira por fuera.
                Ok((doc, (!programa).then_some((l, ruta))))
            });
        let apuntes = motores
            .store()
            .apuntes(&clave)
            .ok()
            .flatten()
            .unwrap_or_default();
        Box::new(match abierto {
            Ok((doc, macos)) => {
                let mut traido = mirar(doc, &nombre, apuntes, false, macos.as_ref());
                if let Traido::Leido(doc, lectura, datos) = &mut traido {
                    match &mut **lectura {
                        Lectura::Libro(l) => {
                            if l.idioma.is_none() {
                                l.idioma = en_que_lengua(l).map(str::to_owned);
                            }
                            let suyos =
                                reanclar::al_abrir(motores.store(), &clave, l, &nombre, datos);
                            let suyos = traidos::al_abrir(
                                motores.store(),
                                &clave,
                                l,
                                &nombre,
                                macos.as_ref().map(|(_, ruta)| ruta.as_path()),
                                suyos,
                                datos,
                            );
                            *datos = serde_json::to_string(&suyos).unwrap_or_default();
                        }
                        Lectura::Enciclopedia(e) => {
                            // Se abre por donde se dejó, si ese artículo sigue estando.
                            let quedo = donde.as_deref().and_then(enciclopedia::articulo_de);
                            if let Some(a) =
                                quedo.and_then(|ruta| doc.articulo(ruta, None).esperar().ok())
                            {
                                e.articulo = a;
                            }
                            let suya = enciclopedia::clave_de_articulo(&clave, &e.articulo.ruta);
                            let suyos = motores.store().apuntes(&suya).ok().flatten();
                            *datos = suyos.unwrap_or_default();
                        }
                        _ => {}
                    }
                }
                if let Traido::Pdf(doc, paginas, datos) = &mut traido {
                    papel::al_abrir(doc, *paginas, datos);
                }
                match traido {
                    Traido::No(..) if formatos::zip_sin_final(&suya) => Traido::Cortado,
                    traido => traido,
                }
            }
            Err(e) => Traido::No(e, None),
        })
    });
    Box::new(v)
}

/// La lengua de un libro que no lo dice, por sus palabras: con ella se elige la voz y se parten las palabras.
fn en_que_lengua(l: &taller::lectura::Libro) -> Option<&'static str> {
    /// Letras que bastan. Se cogen de la mitad: al principio van créditos y licencias, a menudo en inglés.
    const MUESTRA: usize = 12_000;
    let mitad = l.capitulos.len() / 2;
    let mut texto = String::new();
    let mut bloques = l.capitulos[mitad..].iter().flat_map(|c| &c.bloques);
    while texto.len() < MUESTRA
        && let Some(b) = bloques.next()
    {
        texto.push_str(b.texto().unwrap_or_default());
        texto.push('\n');
    }
    taller::parrafos::lengua(&texto)
}

/// Lo más grande a lo que se enseña la vista previa que un archivo lleva dentro.
const LADO_DE_PREVIA: u32 = 1400;

/// Mira qué es y lo lee. Lo que aquí no se sabe leer lo prepara macOS, si `macos` dice con qué; y de lo que ni él, se
/// cuenta lo que lleva.
fn mirar(
    doc: taller::Documento,
    nombre: &str,
    apuntes: String,
    con_clave: bool,
    macos: Option<&(Lanzador, PathBuf)>,
) -> Traido {
    let previa = |apuntes: &str| de_macos(macos?, apuntes);
    match musica::tocar(&doc, nombre) {
        Ok(Some(tocada)) => return Traido::Suena(Box::new(tocada)),
        Ok(None) => {}
        Err(e) => return lo_que_se_sabe(&doc, e),
    }
    let fallo = match doc.indice().esperar() {
        Ok(i) if i.clase == Clase::Pdf => return Traido::Pdf(doc, i.paginas, apuntes),
        Ok(i) if matches!(i.clase, Clase::Imagen | Clase::Svg) => return Traido::Imagen,
        Ok(i) if i.clase == Clase::Malla => match doc.datos_malla().esperar() {
            Ok(datos) => return Traido::Pieza(doc, Box::new(datos)),
            Err(e) => e,
        },
        Err(Fallo::ConClave) => return Traido::ConClave(doc, con_clave),
        // Un EPUB o un Word son un comprimido para quien no sabe leerlos.
        Ok(_) | Err(Fallo::Desconocido) => match doc.lectura(nombre).esperar() {
            Ok(l) if largo::lo_es(&l, nombre) => {
                return match doc.tramo(nombre, 0, None).esperar() {
                    Ok(t) if t.partes > 1 => Traido::Largo(doc, Box::new(t)),
                    _ => Traido::Leido(doc, Box::new(l), apuntes),
                };
            }
            Ok(l) => {
                // Hechas para verse: si macOS las sabe enseñar tal como son, mejor que su texto.
                let vista = mejor_vista(nombre).then(|| previa(&apuntes)).flatten();
                return vista.unwrap_or_else(|| Traido::Leido(doc, Box::new(l), apuntes));
            }
            Err(e) => {
                if matches!(e, Fallo::Desconocido | Fallo::SinSoporte)
                    && let Some(vista) = previa(&apuntes)
                {
                    return vista;
                }
                e
            }
        },
        Err(e) => e,
    };
    lo_que_se_sabe(&doc, fallo)
}

/// Por qué no se ve algo, con lo que se sabe de él.
fn lo_que_se_sabe(doc: &taller::Documento, fallo: Fallo) -> Traido {
    let sabido = Sabido {
        ficha: doc.que_lleva().esperar().ok().and_then(|l| match l {
            Lectura::Ficha(f) => Some(f),
            _ => None,
        }),
        previa: doc
            .previa(LADO_DE_PREVIA)
            .esperar()
            .ok()
            .and_then(|l| Cuadro::de(&l).ok()),
    };
    Traido::No(fallo, Some(Box::new(sabido)))
}

/// Una presentación, o una escena que por dentro es texto.
fn mejor_vista(nombre: &str) -> bool {
    let extension = nombre.rsplit('.').next().unwrap_or_default();
    ["pptx", "ppsx", "potx", "pptm", "ppsm", "potm", "usda"]
        .iter()
        .any(|e| extension.eq_ignore_ascii_case(e))
}

/// Lo que enseña la vista previa de macOS, en el visor que le toque. Lo que sale de ella se abre otra vez encerrado.
fn de_macos((l, ruta): &(Lanzador, PathBuf), apuntes: &str) -> Option<Traido> {
    let hecha = taller::segun_macos(l, ruta)
        .map_err(|e| undaload_sistema::diario::anotar("visor", e))
        .ok()?;
    // Una escena sale como un OBJ, que sin su nombre sería un texto.
    let doc = Taller::nuevo(l.clone(), Limites::default()).abrir_como(hecha, "previa.obj");
    let indice = doc.indice().esperar().ok()?;
    match indice.clase {
        Clase::Pdf => Some(Traido::Pdf(doc, indice.paginas, apuntes.to_owned())),
        Clase::Malla => {
            let mut datos = doc.datos_malla().esperar().ok()?;
            // El OBJ es cosa nuestra: de lo suyo solo se han quedado fuera los colores.
            datos.formato = t!("Escena").to_owned();
            datos.reparos = vec![t!("se ve sin sus colores ni sus texturas").to_owned()];
            Some(Traido::Pieza(doc, Box::new(datos)))
        }
        _ => None,
    }
}

impl Visor for Abriendo {
    fn agua(&self, _: &State) -> bool {
        self.con_clave.is_some()
    }

    fn pintar(&self, s: &State, l: &Lienzo, _: &Pase) -> Partes {
        if self.con_clave.is_some() {
            return Partes {
                fijos: true,
                ..Partes::de(super::mandos::pedir_clave::<Self>(
                    s,
                    l,
                    t!("Este PDF tiene contraseña"),
                    self.va,
                    Self::dar_clave,
                ))
            };
        }
        Partes::de(espera_de_visor(
            s,
            l,
            &crate::icons::grande::DOCUMENTO,
            t!("Abriendo"),
        ))
    }

    fn recibir(&mut self, s: &mut State, pase: &mut Pase, noticia: Noticia) {
        let Ok(traido) = noticia.downcast::<Traido>() else {
            return;
        };
        match *traido {
            Traido::Leido(doc, lectura, apuntes) => {
                // Un libro se llama como dice él, no como el archivo.
                if let Lectura::Libro(l) = &*lectura
                    && let Some(t) = l.titulo.as_deref().filter(|t| !t.trim().is_empty())
                {
                    pase.titulo = t.trim().chars().take(200).collect();
                }
                if let Lectura::Enciclopedia(e) = &*lectura {
                    pase.titulo.clone_from(&e.articulo.titulo);
                }
                self.seguir(s, pase, doc, *lectura, &apuntes);
            }
            Traido::Pdf(doc, paginas, notas) => {
                let mut visor = Papel::nuevo(s, pase, Some(doc), paginas, &notas);
                if let Some(pagina) = super::lo_buscado(s, pase) {
                    visor.empezar_buscando(s, pagina);
                }
                todas::ir_a_la_que_se_pide(&mut visor, s, pase.ruta());
                s.visor.relevo = Some(Box::new(visor));
            }
            Traido::ConClave(doc, mal) => {
                self.con_clave = Some(doc);
                self.va = if mal { Clave::NoEs } else { Clave::PorPoner };
            }
            Traido::Imagen => {
                // Él solo: los de al lado son documentos, y no fotos.
                pase.hermanos = vec![pase.ruta().to_owned()];
                pase.puesto = 0;
                s.visor.relevo = Some(super::imagen::nuevo(s, pase));
            }
            Traido::Suena(tocada) => {
                pase.cerrar();
                musica::sonar(s, *tocada);
            }
            Traido::Largo(doc, tramo) => {
                s.visor.relevo = largo::visor(
                    s,
                    pase,
                    largo::Origen::Archivo(doc),
                    self.nombre.clone(),
                    *tramo,
                    false,
                );
            }
            Traido::Pieza(doc, datos) => {
                s.visor.relevo = Some(Box::new(Pieza::nueva(Some(doc), *datos)));
            }
            Traido::Cortado => {
                s.visor.relevo = Some(incompleto(s, pase));
            }
            Traido::No(fallo, sabido) => {
                let visor = Ficha::de_lo_que_no(s, pase, &fallo, sabido.map(|s| *s));
                s.visor.relevo = Some(Box::new(visor));
            }
        }
    }

    fn marca(&self) -> Option<Marca> {
        None
    }
}

impl Abriendo {
    /// Deja su sitio al visor de lo que ha salido.
    fn seguir(
        &self,
        s: &mut State,
        pase: &Pase,
        doc: taller::Documento,
        lectura: Lectura,
        apuntes: &str,
    ) {
        let nombre = self.nombre.clone();
        if let Lectura::Libro(l) = &lectura
            && let Some(orden) = solo_laminas(l)
        {
            let ficha = taller::FichaComic {
                titulo: l.titulo.clone(),
                resumen: l.resumen.clone(),
                editorial: l.editorial.clone(),
                autores: l
                    .autores
                    .iter()
                    .map(|a| (t!("Autor").to_owned(), a.clone()))
                    .collect(),
                sentido: l.al_reves.then_some(taller::Sentido::Manga),
                ..taller::FichaComic::default()
            };
            s.visor.relevo = Some(super::comic::de_laminas(s, pase, orden, ficha));
            return;
        }
        let visor: Box<dyn Visor> = match lectura {
            Lectura::Libro(libro) => {
                let apuntes: Apuntes = libro::entendidos(s, apuntes);
                let mut lector = Lector::nuevo(s, pase, *libro, Some(doc), nombre, apuntes);
                lector.avisar_de_los_sueltos(s);
                todas::ir_a_la_que_se_pide(&mut lector, s, pase.ruta());
                if let Some(capitulo) = super::lo_buscado(s, pase) {
                    lector.empezar_buscando(capitulo);
                }
                Box::new(lector)
            }
            Lectura::Enciclopedia(abierta) => {
                let apuntes: Apuntes = libro::entendidos(s, apuntes);
                let doc = Some(doc);
                let mut lector = Lector::de_enciclopedia(s, pase, *abierta, doc, nombre, apuntes);
                todas::ir_a_la_que_se_pide(&mut lector, s, pase.ruta());
                Box::new(lector)
            }
            Lectura::Texto(leido) => Box::new(Texto::nuevo(s, pase, leido)),
            Lectura::Hojas(hojas) => Box::new(Tablas::nuevas(hojas)),
            Lectura::Json(json) => Box::new(Arbol::nuevo(json)),
            Lectura::Subtitulos(suyos) => Box::new(DeVideo::nuevo(suyos)),
            Lectura::Ficha(ficha) => Box::new(Ficha::nueva(s, pase, ficha, Some(doc))),
        };
        s.visor.relevo = Some(visor);
    }

    fn dar_clave(&mut self, s: &mut State) {
        if s.visor.escribe.text.is_empty() {
            self.va = Clave::Vacia;
            return;
        }
        let Some(doc) = self.con_clave.take() else {
            return;
        };
        let dicha = std::mem::take(&mut s.visor.escribe.text);
        s.visor.escribe = rune::TextEdit::default();
        let (nombre, clave, motores) =
            (self.nombre.clone(), self.clave.clone(), s.entorno.motores());
        avisar(s, move || {
            let apuntes = motores
                .store()
                .apuntes(&clave)
                .ok()
                .flatten()
                .unwrap_or_default();
            Box::new(match doc.clave(&dicha).esperar() {
                Ok(()) => mirar(doc, &nombre, apuntes, true, None),
                Err(Fallo::ConClave) => Traido::ConClave(doc, true),
                Err(e) => Traido::No(e, None),
            })
        });
    }
}

/// Las láminas de un libro que no trae otra cosa, una por página: un cómic o un álbum en EPUB. Nada si hay algo que
/// leer.
fn solo_laminas(l: &taller::lectura::Libro) -> Option<Vec<String>> {
    use taller::lectura::Bloque;
    const POCAS: usize = 4;
    /// Letras de una página que solo lleva su número o su título.
    const SUELTAS: usize = 40;
    if !l.formato.starts_with("EPUB") {
        return None;
    }
    let mut orden = Vec::new();
    let mut de_mas = 0;
    for c in &l.capitulos {
        let mut suyas = c.bloques.iter().filter_map(|b| match b {
            Bloque::Imagen { recurso, .. } => l.recursos.get(*recurso as usize),
            _ => None,
        });
        let letras: usize = c
            .bloques
            .iter()
            .filter_map(Bloque::texto)
            .map(str::len)
            .sum();
        match (suyas.next(), suyas.next()) {
            (Some(una), None) if letras <= SUELTAS => orden.push(una.nombre.clone()),
            _ => de_mas += 1,
        }
    }
    // Un aviso legal o los créditos no lo convierten en una novela.
    (orden.len() >= POCAS && de_mas * 10 <= orden.len()).then_some(orden)
}

/// Las teclas con las que se va por lo que se desplaza. Dice si es una.
pub(super) fn rodar_con_teclas(clave: &'static str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    const LINEA: f32 = 48.0;
    // Lo que tapan la cabecera y el aire de abajo.
    const TAPADO: f32 = 90.0;
    let paso: fn([f32; 2]) -> [f32; 2] = match &ev.key {
        Key::Down => |_| [0.0, LINEA],
        Key::Up => |_| [0.0, -LINEA],
        Key::Right => |_| [LINEA * 2.0, 0.0],
        Key::Left => |_| [-LINEA * 2.0, 0.0],
        Key::PageDown => |v| [0.0, (v[1] - TAPADO).max(LINEA)],
        Key::PageUp => |v| [0.0, -(v[1] - TAPADO).max(LINEA)],
        Key::Text(t) if t == " " && ev.mods.shift => |v| [0.0, -(v[1] - TAPADO).max(LINEA)],
        Key::Text(t) if t == " " => |v| [0.0, (v[1] - TAPADO).max(LINEA)],
        Key::Home => |_| [0.0, f32::NEG_INFINITY],
        Key::End => |_| [0.0, f32::INFINITY],
        _ => return false,
    };
    tx.read_scroll_offset(clave, move |_: &mut State, pos, tx: &mut Tx| {
        let Some(pos) = pos else { return };
        let [x, y] = paso(pos.viewport);
        let ir = |eje: usize, d: f32| (pos.offset[eje] + d).clamp(0.0, pos.max[eje].max(0.0));
        tx.scroll_to(clave, ir(0, x), ir(1, y));
    });
    true
}

/// Una página web o un correo. Un documento puede pedir que se abra una app o un archivo de este Mac: eso no.
fn es_direccion(web: &str) -> bool {
    let esquema = web.split_once(':').map(|(e, _)| e.to_ascii_lowercase());
    matches!(esquema.as_deref(), Some("http" | "https" | "mailto"))
}

/// Abre el enlace que se ha pulsado en un documento: una web, donde se ven las demás; un correo, en la app de correo de
/// la persona.
fn abrir_direccion(s: &mut State, tx: &mut Tx, web: &str) {
    let es_web = es_direccion(web) && !web.to_ascii_lowercase().starts_with("mailto:");
    if es_web {
        crate::navegador::puente::abrir_web(s, web, tx);
    } else if !es_direccion(web) || tx.open_url(web).ha_fallado("macOS") {
        s.avisar(
            Tono::Mal(Sujeto::llamado(web)),
            t!("No se ha podido abrir esa dirección"),
        );
    }
}

/// Guarda por dónde se va sin esperar a que se cierre, por si la app no llega a cerrarse bien.
fn apuntar_sitio(s: &mut State, clave: &str, marca: Option<Marca>) {
    let Some(marca) = marca.filter(|_| !clave.is_empty()) else {
        return;
    };
    if super::en_privado(s, clave) {
        return;
    }
    let clave = clave.to_owned();
    s.visor.marcas.insert(clave.clone(), marca.clone());
    let motores = s.entorno.motores();
    let cuando = crate::consultor::ahora();
    s.entorno.en_fila(move || {
        if let Err(e) = motores.store().guardar_lectura(&clave, &marca, cuando) {
            undaload_sistema::diario::anotar("visor", e);
        }
    });
}

/// Dónde ha dicho la persona que se guarde. Cerrar el panel no es un fallo; que no salga, sí, y se dice.
fn donde_ha_dicho(s: &mut State, elegido: rune::FileDialogResult) -> Option<PathBuf> {
    elegido.unwrap_or_else(|e| {
        crate::runtime::sin_selector(s, &e, t!("archivos"));
        None
    })
}

/// Pregunta dónde guardar algo y lo escribe fuera del hilo de la interfaz.
pub(crate) fn guardar_donde_diga(
    tx: &mut Tx,
    nombre: String,
    escribir: impl FnOnce(PathBuf) -> Result<(), String> + Send + 'static,
) {
    let opciones = rune::FileDialogOptions {
        // Una barra en el título sería otra carpeta.
        file_name: Some(nombre.replace(['/', ':'], "-")),
        ..rune::FileDialogOptions::default()
    };
    tx.save_file(opciones, move |s: &mut State, elegido, _| {
        let Some(ruta) = donde_ha_dicho(s, elegido) else {
            return;
        };
        let buzon = s.entorno.buzon();
        s.entorno.lanzar(async move {
            let (suya, de) = (ruta.clone(), Sujeto::Archivo(ruta));
            let fin = tokio::task::spawn_blocking(move || escribir(suya)).await;
            let (tono, dicho) = match fin {
                Ok(Ok(())) => (Tono::Bien, t!("Guardado").to_owned()),
                Ok(Err(e)) => (Tono::Mal(de), tf!("No se ha podido guardar: {e}")),
                Err(e) => {
                    undaload_sistema::diario::anotar("visor", e);
                    (Tono::Mal(de), t!("No se ha podido guardar").to_owned())
                }
            };
            buzon.enviar(crate::runtime::Evento::AvisoDeVisor(tono, dicho));
        });
    });
}

#[cfg(test)]
mod pruebas {
    use super::es_direccion;

    #[test]
    fn si_no_sale_el_panel_de_guardar_se_dice_y_cerrarlo_no_es_un_fallo() {
        let mut s = crate::state::State::default();
        assert_eq!(super::donde_ha_dicho(&mut s, Ok(None)), None);
        assert!(s.aviso.is_none(), "la persona lo ha cerrado");
        let apuntado = undaload_sistema::diario::recoger(|| {
            let e = rune::FileDialogError("no panel".into());
            assert_eq!(super::donde_ha_dicho(&mut s, Err(e)), None);
        });
        assert!(s.aviso.is_some_and(|a| a.texto.contains("selector")));
        assert_eq!(apuntado.len(), 1);
    }

    #[test]
    fn un_epub_de_laminas_es_un_comic_y_una_novela_con_ilustraciones_no() {
        use undaload_engines::taller::lectura::{Bloque, Capitulo, Libro, Parrafo, Recurso};
        let lamina = |n: u32, dice: &str| Capitulo {
            bloques: vec![
                Bloque::Imagen {
                    recurso: n,
                    descripcion: String::new(),
                },
                Bloque::Parrafo(Parrafo {
                    texto: dice.to_owned(),
                    ..Parrafo::default()
                }),
            ],
        };
        let libro = |dice: &str| Libro {
            formato: "EPUB 3".to_owned(),
            // Las páginas no van por orden alfabético: manda el libro.
            capitulos: [2, 0, 1, 3].map(|n| lamina(n, dice)).to_vec(),
            recursos: (0..4)
                .map(|n| Recurso {
                    nombre: format!("img/{n}.jpg"),
                    medida: None,
                })
                .collect(),
            ..Libro::default()
        };
        assert_eq!(
            super::solo_laminas(&libro("12")).expect("cómic"),
            ["img/2.jpg", "img/0.jpg", "img/1.jpg", "img/3.jpg"]
        );
        assert!(super::solo_laminas(&libro(&"En un lugar de la costa. ".repeat(9))).is_none());
        assert!(super::solo_laminas(&Libro::default()).is_none());
    }

    #[test]
    fn un_documento_no_abre_apps_ni_archivos() {
        for si in [
            "https://ejemplo.org",
            "HTTP://ejemplo.org",
            "mailto:a@ejemplo.org",
        ] {
            assert!(es_direccion(si), "{si}");
        }
        for no in [
            "file:///Applications/Utilities/Terminal.app",
            "x-apple.systempreferences:com.apple.preference",
            "javascript:alert(1)",
            "/etc/passwd",
            "",
        ] {
            assert!(!es_direccion(no), "{no}");
        }
    }
}
