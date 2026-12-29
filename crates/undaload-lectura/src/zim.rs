//! Enciclopedias sin conexión (ZIM, de openZIM): Wikipedia, Wikcionario y lo demás de Kiwix.
//!
//! Un archivo pasa de cien gigas y lleva millones de artículos, así que aquí no se carga nada de una vez: se lee por
//! su sitio lo que hace falta para el artículo que se pide, y los índices, que ya vienen ordenados, se buscan
//! partiéndolos por la mitad. De cada página sale texto con estructura, como de un libro. No se ejecuta nada de lo que
//! traiga, y lo que no esté dentro no se pide a nadie.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Read};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::css::Hojas;
use crate::html::{self, Entorno, Pieza, Piezas};
use crate::modelo::{Destino, Enlace, Libro, Recurso, Sitio, una_linea};
use crate::obra::Obra;
use crate::paquete::{descodificar, junto_a};
use crate::{Falla, Res, epub, imagen, n64, texto};

const MARCA: &[u8] = b"ZIM\x04";
const CABECERA: usize = 80;
const NADIE: u32 = u32::MAX;
const ES_UN_DESVIO: u16 = 0xFFFF;
/// Desde aquí, el tipo no es de un contenido: un enlace o algo borrado.
const NO_ES_CONTENIDO: u16 = 0xFFFD;
/// Lo que se lee de una vez de una entrada; casi todas caben.
const ENTRADA: usize = 512;
const ENTRADA_LARGA: usize = 16 << 10;
const MAX_TIPOS: usize = 64 << 10;
/// Desvíos seguidos: con más, se muerden la cola.
const MAX_DESVIOS: usize = 16;
/// Lo que ocupa como mucho un grupo sin comprimir. Los que hace Kiwix son de dos megas.
const MAX_GRUPO: u64 = 96 << 20;
/// Grupos que se guardan sin comprimir: las imágenes y los artículos de al lado suelen ir juntos.
const GUARDADOS: usize = 6;
const MAX_GUARDADO: usize = 64 << 20;
const MAX_ARTICULO: u64 = 24 << 20;
const MAX_IMAGEN: u64 = 128 << 20;
/// Imágenes de un artículo a las que se les mira la medida.
const MAX_IMAGENES: usize = 600;
/// Títulos que se miran para cada manera de escribir lo buscado.
const MIRADOS: usize = 60;
/// Vocales de la búsqueda a las que se les prueba la tilde.
const VOCALES: usize = 12;

/// Un archivo que se lee por su sitio, sin cursor.
pub trait PorSitio {
    /// Llena `b` desde `pos`.
    ///
    /// # Errors
    /// Si no hay tanto o no se deja leer.
    fn leer_en(&self, b: &mut [u8], pos: u64) -> io::Result<()>;

    /// Lo que mide.
    ///
    /// # Errors
    /// Si no se puede saber.
    fn mide(&self) -> io::Result<u64>;
}

/// Quién deshace la compresión de los archivos de antes de 2021, que aquí no se sabe.
pub type Xz = for<'a> fn(Box<dyn Read + 'a>) -> io::Result<Box<dyn Read + 'a>>;

/// ¿Es uno?
#[must_use]
pub fn lo_es(principio: &[u8]) -> bool {
    principio.starts_with(MARCA)
}

/// Lo que una enciclopedia cuenta de sí misma.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enciclopedia {
    pub titulo: String,
    pub resumen: Option<String>,
    pub autor: Option<String>,
    pub editor: Option<String>,
    /// Cuándo se hizo, como lo escribe: «2026-10-14».
    pub fecha: Option<String>,
    pub idioma: Option<String>,
    pub licencia: Option<String>,
    /// Los que se pueden buscar por su título.
    pub articulos: u32,
    /// Con qué se pide su portada.
    pub portada: String,
}

/// Una página, ya leída.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Articulo {
    /// Con qué se pide. Si se llegó por otro nombre, el suyo.
    pub ruta: String,
    pub titulo: String,
    /// Por dónde empezar, si se pidió un apartado.
    pub sitio: Sitio,
    /// Lo que trae, en un libro de un capítulo. Sus recursos se piden por su nombre, con [`Zim::recurso`].
    pub libro: Libro,
}

/// Lo que se ve al abrirla.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Abierta {
    pub de: Enciclopedia,
    pub articulo: Articulo,
}

/// Un artículo encontrado por su título.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Titulo {
    pub titulo: String,
    pub ruta: String,
}

#[derive(Clone, Copy, Debug)]
enum Que {
    Dentro { tipo: u16, grupo: u32, trozo: u32 },
    Va(u32),
    Nada,
}

#[derive(Clone, Debug)]
struct Entrada {
    espacio: u8,
    ruta: String,
    titulo: String,
    que: Que,
}

impl Entrada {
    fn entera(&self) -> String {
        format!("{}/{}", char::from(self.espacio), self.ruta)
    }
}

/// La lista de títulos: dónde está, cuántos lleva y si solo son artículos o van todos, cada uno en su espacio.
#[derive(Clone, Copy, Debug)]
struct Titulos {
    desde: u64,
    cuantos: u32,
    solo_articulos: bool,
}

struct Grupo {
    cual: u32,
    /// Dónde empieza y acaba cada trozo.
    cortes: Vec<u64>,
    bytes: Vec<u8>,
}

/// Uno abierto.
pub struct Zim {
    entradas: u32,
    grupos: u32,
    rutas: u64,
    en_grupos: u64,
    /// Donde acaba el contenido: detrás va su huella.
    fin: u64,
    tipos: Vec<String>,
    titulos: Option<Titulos>,
    /// En qué espacio van los artículos: en «C» desde 2021, y antes en «A».
    articulos: u8,
    portada: Option<u32>,
    xz: Xz,
    guardados: VecDeque<Arc<Grupo>>,
}

impl std::fmt::Debug for Zim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Zim")
            .field("entradas", &self.entradas)
            .finish_non_exhaustive()
    }
}

fn n16(b: &[u8], i: usize) -> Res<u16> {
    let s = b.get(i..i + 2).ok_or(Falla::Danado)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn n32(b: &[u8], i: usize) -> Res<u32> {
    let s = b.get(i..i + 4).ok_or(Falla::Danado)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn trozo(f: &dyn PorSitio, pos: u64, cuanto: usize) -> Res<Vec<u8>> {
    let mut b = vec![0; cuanto];
    f.leer_en(&mut b, pos)?;
    Ok(b)
}

/// Un tramo del archivo, leído seguido.
struct Tramo<'a> {
    f: &'a dyn PorSitio,
    va: u64,
    fin: u64,
}

impl Read for Tramo<'_> {
    fn read(&mut self, donde: &mut [u8]) -> io::Result<usize> {
        let cabe = (self.fin - self.va).min(donde.len() as u64) as usize;
        self.f.leer_en(&mut donde[..cabe], self.va)?;
        self.va += cabe as u64;
        Ok(cabe)
    }
}

impl Zim {
    /// Mira la cabecera y dónde está cada índice. No lee ninguno.
    ///
    /// # Errors
    /// Si no es uno, está a medias o sus cuentas no cuadran.
    pub fn abrir(f: &dyn PorSitio, xz: Xz) -> Result<Self, Falla> {
        let mide = f.mide()?;
        let b = trozo(f, 0, CABECERA)?;
        if !lo_es(&b) {
            return Err(Falla::NoEs);
        }
        let (version, menor) = (n16(&b, 4)?, n16(&b, 6)?);
        if !(5..=6).contains(&version) {
            return Err(Falla::NoEs);
        }
        let (entradas, grupos) = (n32(&b, 24)?, n32(&b, 28)?);
        let (rutas, viejos) = (n64(&b, 32)?, n64(&b, 40)?);
        let (en_grupos, tipos) = (n64(&b, 48)?, n64(&b, 56)?);
        let portada = n32(&b, 64)?;
        let fin = n64(&b, 72)?;
        let cabe = |desde: u64, cuantos: u32, ancho: u64| {
            let acaba = desde.checked_add(u64::from(cuantos) * ancho);
            acaba.is_some_and(|a| a <= fin)
        };
        // Partido en varios archivos, o a medio bajar, su huella queda más allá del final.
        if fin > mide || entradas == 0 || !cabe(rutas, entradas, 8) || !cabe(en_grupos, grupos, 8) {
            return Err(Falla::Danado);
        }
        let hasta = (fin.saturating_sub(tipos)).min(MAX_TIPOS as u64) as usize;
        let lista = trozo(f, tipos, hasta)?;
        let tipos = lista
            .split(|b| *b == 0)
            .take_while(|t| !t.is_empty())
            .map(|t| String::from_utf8_lossy(t).into_owned())
            .collect();
        let mut z = Self {
            entradas,
            grupos,
            rutas,
            en_grupos,
            fin,
            tipos,
            titulos: None,
            articulos: if version == 6 && menor >= 1 {
                b'C'
            } else {
                b'A'
            },
            portada: (portada != NADIE).then_some(portada),
            xz,
            guardados: VecDeque::new(),
        };
        z.titulos = z.lista_de_articulos(f).or_else(|| {
            cabe(viejos, entradas, 4).then_some(Titulos {
                desde: viejos,
                cuantos: entradas,
                solo_articulos: false,
            })
        });
        Ok(z)
    }

    /// La de solo artículos, que traen los nuevos. Va sin comprimir para poder leerla por partes.
    fn lista_de_articulos(&mut self, f: &dyn PorSitio) -> Option<Titulos> {
        let (_, e) = self.por_ruta(f, "X/listing/titleOrdered/v1").ok()??;
        let Que::Dentro { grupo, trozo, .. } = e.que else {
            return None;
        };
        let (desde, hasta) = self.sin_comprimir(f, grupo, trozo).ok()??;
        let cuantos = u32::try_from((hasta - desde) / 4).ok()?;
        (cuantos > 0).then_some(Titulos {
            desde,
            cuantos,
            solo_articulos: true,
        })
    }

    fn entrada(&self, f: &dyn PorSitio, cual: u32) -> Res<Entrada> {
        if cual >= self.entradas {
            return Err(Falla::Danado);
        }
        let donde = n64(&trozo(f, self.rutas + u64::from(cual) * 8, 8)?, 0)?;
        let queda = self.fin.checked_sub(donde).ok_or(Falla::Danado)?;
        for tope in [ENTRADA, ENTRADA_LARGA] {
            let b = trozo(f, donde, queda.min(tope as u64) as usize)?;
            if let Some(e) = leer_entrada(&b)? {
                return Ok(e);
            }
        }
        Err(Falla::Danado)
    }

    /// La primera de `cuantas` que no cumple `antes`, que ha de cumplirse hasta un punto y no después.
    fn partir(cuantas: u32, mut antes: impl FnMut(u32) -> Res<bool>) -> Res<u32> {
        let (mut de, mut a) = (0, cuantas);
        while de < a {
            let medio = de + (a - de) / 2;
            if antes(medio)? {
                de = medio + 1;
            } else {
                a = medio;
            }
        }
        Ok(de)
    }

    /// La entrada que se llama justo así, con su espacio delante: «C/Madrid».
    fn por_ruta(&self, f: &dyn PorSitio, ruta: &str) -> Res<Option<(u32, Entrada)>> {
        let Some((espacio, suya)) = ruta.split_once('/').filter(|(e, _)| e.len() == 1) else {
            return Ok(None);
        };
        let busca = (espacio.as_bytes()[0], suya.as_bytes());
        let i = Self::partir(self.entradas, |i| {
            let e = self.entrada(f, i)?;
            Ok((e.espacio, e.ruta.as_bytes()) < busca)
        })?;
        if i == self.entradas {
            return Ok(None);
        }
        let e = self.entrada(f, i)?;
        Ok(((e.espacio, e.ruta.as_bytes()) == busca).then_some((i, e)))
    }

    /// Sigue los desvíos hasta algo que tenga contenido.
    fn de_verdad(&self, f: &dyn PorSitio, mut e: Entrada) -> Res<Entrada> {
        for _ in 0..MAX_DESVIOS {
            match e.que {
                Que::Dentro { .. } => return Ok(e),
                Que::Va(a) => e = self.entrada(f, a)?,
                Que::Nada => return Err(Falla::NoEs),
            }
        }
        Err(Falla::Danado)
    }

    /// Dónde empieza y acaba un grupo en el archivo, sin su primer byte, y cuál es ese.
    fn grupo_en(&self, f: &dyn PorSitio, cual: u32) -> Res<(u64, u64, u8)> {
        if cual >= self.grupos {
            return Err(Falla::Danado);
        }
        let desde = n64(&trozo(f, self.en_grupos + u64::from(cual) * 8, 8)?, 0)?;
        // El último acaba donde empiece lo que venga detrás: con el final del archivo basta, nadie lee tanto.
        let hasta = if cual + 1 < self.grupos {
            n64(&trozo(f, self.en_grupos + u64::from(cual) * 8 + 8, 8)?, 0)?
        } else {
            self.fin
        };
        // Un grupo puede ir en cualquier orden: si el siguiente está antes, tampoco vale su principio.
        let hasta = if hasta > desde { hasta } else { self.fin };
        // Lo dice el archivo: sumarle uno se podría desbordar.
        if desde >= hasta.saturating_sub(1) || hasta > self.fin {
            return Err(Falla::Danado);
        }
        Ok((desde + 1, hasta, trozo(f, desde, 1)?[0]))
    }

    /// Dónde está un trozo en el propio archivo, si su grupo no va comprimido.
    fn sin_comprimir(&self, f: &dyn PorSitio, grupo: u32, cual: u32) -> Res<Option<(u64, u64)>> {
        let (desde, fin, info) = self.grupo_en(f, grupo)?;
        if info & 0x0F > 1 {
            return Ok(None);
        }
        let ancho = ancho_de(info);
        let sitio = desde + u64::from(cual) * ancho;
        if sitio + ancho * 2 > fin {
            return Err(Falla::Danado);
        }
        let b = trozo(f, sitio, ancho as usize * 2)?;
        let (de, a) = (numero(&b, 0, ancho)?, numero(&b, 1, ancho)?);
        // Los cortes van delante: el primero dice cuántos hay.
        let primero = numero(&trozo(f, desde, ancho as usize)?, 0, ancho)?;
        if de > a || (u64::from(cual) + 2) * ancho > primero || a > fin - desde {
            return Err(Falla::Danado);
        }
        Ok(Some((desde + de, desde + a)))
    }

    fn grupo(&mut self, f: &dyn PorSitio, cual: u32) -> Res<Arc<Grupo>> {
        if let Some(i) = self.guardados.iter().position(|g| g.cual == cual) {
            let suyo = self.guardados.remove(i).ok_or(Falla::Danado)?;
            self.guardados.push_front(Arc::clone(&suyo));
            return Ok(suyo);
        }
        let (desde, fin, info) = self.grupo_en(f, cual)?;
        let crudo = Tramo { f, va: desde, fin };
        let crudo = io::BufReader::with_capacity(64 << 10, crudo);
        let mut suelto: Box<dyn Read> = match info & 0x0F {
            4 => (self.xz)(Box::new(crudo))?,
            5 => {
                Box::new(ruzstd::decoding::StreamingDecoder::new(crudo).map_err(|_| Falla::Danado)?)
            }
            _ => return Err(Falla::NoEs),
        };
        let ancho = ancho_de(info);
        let mut bytes = Vec::new();
        suelto.by_ref().take(ancho).read_to_end(&mut bytes)?;
        let cabeza = numero(&bytes, 0, ancho)?;
        if cabeza < ancho * 2 || cabeza % ancho != 0 || cabeza > MAX_GRUPO {
            return Err(Falla::Danado);
        }
        suelto
            .by_ref()
            .take(cabeza - ancho)
            .read_to_end(&mut bytes)?;
        let cortes: Vec<u64> = (0..cabeza / ancho)
            .map(|i| numero(&bytes, i, ancho))
            .collect::<Res<_>>()?;
        if !cortes.is_sorted() {
            return Err(Falla::Danado);
        }
        let mide = cortes.last().copied().unwrap_or(0);
        if mide > MAX_GRUPO {
            return Err(Falla::Demasiado);
        }
        suelto.take(mide - cabeza).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != mide {
            return Err(Falla::Danado);
        }
        let suyo = Arc::new(Grupo {
            cual,
            cortes,
            bytes,
        });
        self.guardados.push_front(Arc::clone(&suyo));
        let mut suma = 0;
        let caben = self.guardados.iter().take_while(|g| {
            suma += g.bytes.len();
            suma <= MAX_GUARDADO
        });
        let caben = caben.count().clamp(1, GUARDADOS);
        self.guardados.truncate(caben);
        Ok(suyo)
    }

    /// Lo que hay en una entrada, si no pasa de `tope`; con `cabeza`, solo su principio.
    fn bytes(&mut self, f: &dyn PorSitio, e: &Entrada, tope: u64, cabeza: bool) -> Res<Vec<u8>> {
        let Que::Dentro {
            grupo, trozo: cual, ..
        } = e.que
        else {
            return Err(Falla::NoEs);
        };
        if let Some((de, a)) = self.sin_comprimir(f, grupo, cual)? {
            let mide = if cabeza { (a - de).min(tope) } else { a - de };
            if mide > tope {
                return Err(Falla::Demasiado);
            }
            return trozo(f, de, mide as usize);
        }
        let g = self.grupo(f, grupo)?;
        let i = cual as usize;
        let (Some(de), Some(a)) = (g.cortes.get(i), g.cortes.get(i + 1)) else {
            return Err(Falla::Danado);
        };
        let suyo = &g.bytes[*de as usize..*a as usize];
        if suyo.len() as u64 > tope && !cabeza {
            return Err(Falla::Demasiado);
        }
        Ok(suyo[..suyo.len().min(tope as usize)].to_vec())
    }

    fn tipo(&self, e: &Entrada) -> &str {
        match e.que {
            Que::Dentro { tipo, .. } => self.tipos.get(usize::from(tipo)).map_or("", |t| t),
            _ => "",
        }
    }

    fn dato(&mut self, f: &dyn PorSitio, cual: &str) -> Option<String> {
        const LARGO: u64 = 4096;
        let (_, e) = self.por_ruta(f, &format!("M/{cual}")).ok()??;
        let e = self.de_verdad(f, e).ok()?;
        let b = self.bytes(f, &e, LARGO, true).ok()?;
        Some(una_linea(&String::from_utf8_lossy(&b))).filter(|t| !t.is_empty())
    }

    /// Lo que cuenta de sí misma.
    #[must_use]
    pub fn ficha(&mut self, f: &dyn PorSitio) -> Enciclopedia {
        let portada = self
            .la_portada(f)
            .map_or_else(|_| String::new(), |e| e.entera());
        Enciclopedia {
            titulo: self.dato(f, "Title").unwrap_or_default(),
            resumen: self
                .dato(f, "LongDescription")
                .or_else(|| self.dato(f, "Description")),
            autor: self.dato(f, "Creator"),
            editor: self.dato(f, "Publisher"),
            fecha: self.dato(f, "Date"),
            idioma: self.dato(f, "Language").map(|l| corto(&l)),
            licencia: self.dato(f, "License"),
            articulos: self
                .contados(f)
                .unwrap_or_else(|| self.cuantos_articulos(f)),
            portada,
        }
    }

    /// Los que dice haber contado quien lo hizo: «text/html=3821;image/webp=90».
    fn contados(&mut self, f: &dyn PorSitio) -> Option<u32> {
        let dicho = self.dato(f, "Counter")?;
        let suyos = dicho.split(';').filter(|c| c.starts_with("text/html"));
        let suma = suyos
            .filter_map(|c| c.rsplit_once('=')?.1.trim().parse::<u32>().ok())
            .fold(0, u32::saturating_add);
        (suma > 0).then_some(suma)
    }

    fn cuantos_articulos(&self, f: &dyn PorSitio) -> u32 {
        match self.titulos {
            Some(t) if t.solo_articulos => t.cuantos,
            Some(t) => {
                let hasta = |espacio: u8| {
                    Self::partir(t.cuantos, |i| {
                        Ok(self.por_titulo(f, t, i)?.espacio < espacio)
                    })
                };
                match (hasta(self.articulos), hasta(self.articulos + 1)) {
                    (Ok(de), Ok(a)) => a - de,
                    _ => 0,
                }
            }
            None => 0,
        }
    }

    fn la_portada(&self, f: &dyn PorSitio) -> Res<Entrada> {
        if let Some(i) = self.portada
            && let Ok(e) = self.entrada(f, i).and_then(|e| self.de_verdad(f, e))
        {
            return Ok(e);
        }
        for ruta in ["W/mainPage", "C/index.html", "A/index.html", "A/index.htm"] {
            if let Some((_, e)) = self.por_ruta(f, ruta)? {
                return self.de_verdad(f, e);
            }
        }
        // Sin portada, el primer artículo.
        let t = self.titulos.ok_or(Falla::Vacio)?;
        let e = self.por_titulo(f, t, self.primero(f, t, "")?)?;
        self.de_verdad(f, e)
    }

    /// La portada, y si no se puede leer como un artículo, el primero que sí.
    ///
    /// # Errors
    /// Si no trae ninguno.
    pub fn abierta(&mut self, f: &dyn PorSitio) -> Result<Abierta, Falla> {
        let mut de = self.ficha(f);
        let suya = de.portada.clone();
        let articulo = match self.articulo(f, &suya, None) {
            Ok(a) => a,
            // La de algunas es un programa en JavaScript que no deja nada escrito.
            Err(e) => {
                let hay = self.primeros(f)?;
                let vale = hay
                    .iter()
                    .find_map(|t| self.articulo(f, &t.ruta, None).ok());
                vale.ok_or(e)?
            }
        };
        de.portada.clone_from(&articulo.ruta);
        if de.titulo.is_empty() {
            de.titulo.clone_from(&articulo.titulo);
        }
        Ok(Abierta { de, articulo })
    }

    fn por_titulo(&self, f: &dyn PorSitio, t: Titulos, i: u32) -> Res<Entrada> {
        let cual = n32(&trozo(f, t.desde + u64::from(i) * 4, 4)?, 0)?;
        self.entrada(f, cual)
    }

    /// El puesto del primero que no va antes que `titulo`.
    fn primero(&self, f: &dyn PorSitio, t: Titulos, titulo: &str) -> Res<u32> {
        Self::partir(t.cuantos, |i| {
            let e = self.por_titulo(f, t, i)?;
            let espacio = if t.solo_articulos {
                self.articulos
            } else {
                e.espacio
            };
            Ok((espacio, e.titulo.as_bytes()) < (self.articulos, titulo.as_bytes()))
        })
    }

    fn que_empiezan(&self, f: &dyn PorSitio, con: &str, cuantos: usize) -> Res<Vec<Entrada>> {
        let Some(t) = self.titulos else {
            return Ok(Vec::new());
        };
        let desde = self.primero(f, t, con)?;
        let mut hay = Vec::new();
        for i in (desde..t.cuantos).take(cuantos) {
            let e = self.por_titulo(f, t, i)?;
            if e.espacio != self.articulos || !e.titulo.starts_with(con) {
                break;
            }
            hay.push(e);
        }
        Ok(hay)
    }

    fn primeros(&self, f: &dyn PorSitio) -> Res<Vec<Titulo>> {
        let hay = self.que_empiezan(f, "", MIRADOS)?;
        Ok(hay
            .into_iter()
            .map(|e| Titulo {
                ruta: e.entera(),
                titulo: e.titulo,
            })
            .collect())
    }

    /// Los artículos cuyo título empieza por `texto`. Su lista distingue mayúsculas y tildes, así que se prueba con las
    /// maneras en que se suele escribir un título.
    ///
    /// # Errors
    /// Si el índice está dañado.
    pub fn buscar(
        &mut self,
        f: &dyn PorSitio,
        texto: &str,
        cuantos: usize,
        sigue: &dyn Fn() -> bool,
    ) -> Result<Vec<Titulo>, Falla> {
        let texto = una_linea(texto);
        if texto.is_empty() {
            return Ok(Vec::new());
        }
        let mut vistos = HashSet::new();
        let mut hay: Vec<(usize, Titulo)> = Vec::new();
        for (orden, manera) in maneras(&texto).iter().enumerate() {
            if !sigue() {
                break;
            }
            for e in self.que_empiezan(f, manera, MIRADOS)? {
                let titulo = e.titulo.clone();
                // Dos nombres del mismo artículo no son dos.
                let Ok(e) = self.de_verdad(f, e) else {
                    continue;
                };
                if !self.tipo(&e).starts_with("text/html") || !vistos.insert(e.entera()) {
                    continue;
                }
                let suyo = Titulo {
                    ruta: e.entera(),
                    titulo,
                };
                hay.push((orden, suyo));
            }
        }
        // El que se llama justo así, el primero; detrás, los más cortos, que son los más generales.
        hay.sort_by_cached_key(|(orden, t)| {
            let justo = t.titulo.to_lowercase() != texto.to_lowercase();
            (justo, t.titulo.chars().count(), *orden, t.titulo.clone())
        });
        Ok(hay.into_iter().take(cuantos).map(|(_, t)| t).collect())
    }

    /// Lee un artículo. Con `ancla`, dice dónde empieza ese apartado.
    ///
    /// # Errors
    /// `NoEs` si no está o no es una página; `Vacio` si no trae nada escrito.
    pub fn articulo(
        &mut self,
        f: &dyn PorSitio,
        ruta: &str,
        ancla: Option<&str>,
    ) -> Result<Articulo, Falla> {
        let (_, e) = self.por_ruta(f, ruta)?.ok_or(Falla::NoEs)?;
        let e = self.de_verdad(f, e)?;
        if !self.tipo(&e).starts_with("text/html") {
            return Err(Falla::NoEs);
        }
        let marcado = texto::descifrar_marcado(&self.bytes(f, &e, MAX_ARTICULO, false)?);
        let quien = e.entera();
        let (hojas, titulo) = cabecera(&marcado);
        let mut recursos: Vec<Recurso> = Vec::new();
        let mut puestas: HashMap<String, Option<u32>> = HashMap::new();
        let mut obra = Obra::web();
        let mut imagen = |cita: &str| {
            let Some(Destino::Articulo { ruta, .. }) = self.adonde(&quien, cita) else {
                return None;
            };
            if let Some(ya) = puestas.get(&ruta) {
                return *ya;
            }
            let puesta = self.imagen(f, &ruta, recursos.len()).map(|r| {
                recursos.push(r);
                recursos.len() as u32 - 1
            });
            puestas.insert(ruta, puesta);
            puesta
        };
        html::leer(
            &marcado,
            &mut Entorno {
                hojas: &hojas,
                imagen: &mut imagen,
                dibujo: None,
                medio: None,
            },
            &mut obra,
        );
        // Sin título propio, se llama como su dirección: «Madrid» lo es, y «es/index.html», no.
        let titulo = Some(e.titulo.clone())
            .filter(|t| !t.is_empty() && (*t != e.ruta || !e.ruta.contains(['/', '.'])))
            .or(titulo)
            .unwrap_or_else(|| e.ruta.clone());
        let mut libro = Libro {
            titulo: Some(titulo.clone()),
            formato: FORMATO.to_owned(),
            recursos,
            ..Libro::default()
        };
        let sitios = texto::un_capitulo_con(&mut libro, obra, &mut |enlace: &mut Enlace| {
            let Destino::Fuera(cita) = &enlace.destino else {
                return true;
            };
            enlace.nota = false;
            match self.adonde(&quien, cita) {
                Some(destino) => {
                    enlace.destino = destino;
                    true
                }
                None => false,
            }
        })?;
        let sitio = ancla.and_then(|a| sitios.get(a)).copied();
        Ok(Articulo {
            ruta: quien,
            titulo,
            sitio: sitio.unwrap_or_default(),
            libro,
        })
    }

    /// A dónde lleva lo que cita una página: a otra de dentro, fuera o, si no es una dirección que se abra, a nada.
    fn adonde(&self, quien: &str, cita: &str) -> Option<Destino> {
        let cita = cita.trim();
        let esquema = cita.split_once(':').map(|(e, _)| e).filter(|e| {
            !e.is_empty()
                && e.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        });
        if cita.starts_with("//") {
            return Some(Destino::Fuera(format!("https:{cita}")));
        }
        // Un artículo puede llevar dos puntos en el nombre, y entonces se cita con «./» delante.
        if let Some(e) = esquema {
            return ["http", "https", "mailto"]
                .iter()
                .any(|s| s.eq_ignore_ascii_case(e))
                .then(|| Destino::Fuera(cita.to_owned()));
        }
        let ruta = if self.articulos == b'C' {
            let (_, suya) = quien.split_once('/')?;
            format!("C/{}", junto_a(suya, cita))
        } else {
            junto_a(quien, cita)
        };
        let ancla = cita.split_once('#').map(|(_, a)| descodificar(a));
        Some(Destino::Articulo {
            ruta,
            ancla: ancla.filter(|a| !a.is_empty()),
        })
    }

    fn imagen(&mut self, f: &dyn PorSitio, ruta: &str, van: usize) -> Option<Recurso> {
        let (_, e) = self.por_ruta(f, ruta).ok()??;
        let e = self.de_verdad(f, e).ok()?;
        if !self.tipo(&e).starts_with("image/") {
            return None;
        }
        let medida = if van < MAX_IMAGENES {
            let b = self.bytes(f, &e, imagen::CABECERA as u64, true).ok()?;
            imagen::medida(&b)
        } else {
            None
        };
        // Una fórmula de dentro de un renglón se lee por su texto: en su propio párrafo lo partiría.
        let de_renglon =
            self.tipo(&e).contains("svg") && medida.is_some_and(|(_, alto)| alto < FORMULA);
        if de_renglon {
            return None;
        }
        // Las de adorno, y las que cuentan que se ha leído, no son del artículo.
        if medida.is_some_and(|(ancho, alto)| ancho < ADORNO && alto < ADORNO) {
            return None;
        }
        Some(Recurso {
            nombre: e.entera(),
            medida,
        })
    }

    /// Los bytes de una imagen de un artículo.
    ///
    /// # Errors
    /// Si no está o no es una imagen.
    pub fn recurso(&mut self, f: &dyn PorSitio, ruta: &str) -> Result<Vec<u8>, Falla> {
        let (_, e) = self.por_ruta(f, ruta)?.ok_or(Falla::NoEs)?;
        let e = self.de_verdad(f, e)?;
        if !self.tipo(&e).starts_with("image/") {
            return Err(Falla::NoEs);
        }
        self.bytes(f, &e, MAX_IMAGEN, false)
    }
}

/// Como se llama en [`Libro::formato`] un artículo.
pub const FORMATO: &str = "Enciclopedia";
/// Un dibujo más bajo que esto cabe en un renglón.
const FORMULA: u32 = 40;
/// Una imagen más pequeña que esto es un icono.
const ADORNO: u32 = 24;

fn ancho_de(info: u8) -> u64 {
    if info & 0x10 != 0 { 8 } else { 4 }
}

fn numero(b: &[u8], cual: u64, ancho: u64) -> Res<u64> {
    let i = usize::try_from(cual * ancho).map_err(|_| Falla::Danado)?;
    if ancho == 8 {
        n64(b, i)
    } else {
        n32(b, i).map(u64::from)
    }
}

/// Nada si no cabe en lo leído.
fn leer_entrada(b: &[u8]) -> Res<Option<Entrada>> {
    let tipo = n16(b, 0)?;
    let espacio = *b.get(3).ok_or(Falla::Danado)?;
    let (que, desde) = match tipo {
        ES_UN_DESVIO => (Que::Va(n32(b, 8)?), 12),
        NO_ES_CONTENIDO.. => (Que::Nada, 8),
        tipo => {
            let (grupo, trozo) = (n32(b, 8)?, n32(b, 12)?);
            (Que::Dentro { tipo, grupo, trozo }, 16)
        }
    };
    let mut textos = b.get(desde..).ok_or(Falla::Danado)?.split(|c| *c == 0);
    let (Some(ruta), Some(titulo), Some(_)) = (textos.next(), textos.next(), textos.next()) else {
        return Ok(None);
    };
    let ruta = String::from_utf8_lossy(ruta).into_owned();
    let titulo = if titulo.is_empty() {
        ruta.clone()
    } else {
        String::from_utf8_lossy(titulo).into_owned()
    };
    Ok(Some(Entrada {
        espacio,
        ruta,
        titulo,
        que,
    }))
}

/// Sus estilos de dentro y su título. Las hojas aparte no hacen falta: aquí manda la letra de quien lee.
fn cabecera(marcado: &str) -> (Hojas, Option<String>) {
    let mut hojas = Hojas::default();
    let mut titulo = None;
    let mut piezas = Piezas::de(marcado);
    while let Some(pieza) = piezas.next() {
        if let Pieza::Abre { nombre, .. } = pieza {
            let r = piezas.resto();
            let dentro = || &r[..r.find("</").unwrap_or(0)];
            match &*nombre {
                "style" => hojas.sumar(dentro()),
                "title" if titulo.is_none() => titulo = Some(epub::sin_etiquetas(dentro())),
                "body" => break,
                _ => {}
            }
        }
    }
    (hojas, titulo.filter(|t| !t.is_empty()))
}

/// «spa» es «es»: con las de tres letras, el lector no sabría partir palabras ni leer en voz alta.
fn corto(idioma: &str) -> String {
    let primero = idioma.split(',').next().unwrap_or_default().trim();
    let dos = [
        ("spa", "es"),
        ("eng", "en"),
        ("cat", "ca"),
        ("glg", "gl"),
        ("eus", "eu"),
        ("fra", "fr"),
        ("ita", "it"),
        ("por", "pt"),
        ("deu", "de"),
        ("nld", "nl"),
        ("rus", "ru"),
        ("zho", "zh"),
        ("jpn", "ja"),
        ("ara", "ar"),
    ];
    dos.iter()
        .find(|(tres, _)| *tres == primero)
        .map_or(primero, |(_, dos)| dos)
        .to_owned()
}

fn con_mayuscula(palabra: &str) -> String {
    let mut letras = palabra.chars();
    letras
        .next()
        .map(|c| c.to_uppercase().chain(letras).collect())
        .unwrap_or_default()
}

/// Con mayúscula en cada palabra, menos en las que en un nombre no la llevan: «Torre de Hércules».
fn como_nombre(bajo: &str) -> String {
    const SIN_ELLA: [&str; 18] = [
        "a", "al", "and", "con", "de", "del", "el", "en", "in", "la", "las", "los", "of", "para",
        "por", "the", "y", "e",
    ];
    let palabras = bajo.split(' ').enumerate().map(|(i, p)| {
        if i > 0 && SIN_ELLA.contains(&p) {
            p.to_owned()
        } else {
            con_mayuscula(p)
        }
    });
    palabras.collect::<Vec<_>>().join(" ")
}

/// Cómo puede estar escrito un título que alguien ha escrito así: como en una frase, con mayúscula en cada palabra, en
/// siglas y, si no lleva tildes, con una en cada vocal que pueda llevarla.
fn maneras(texto: &str) -> Vec<String> {
    let bajo = texto.to_lowercase();
    let cada_una: Vec<String> = bajo.split(' ').map(con_mayuscula).collect();
    let mut todas = vec![
        texto.to_owned(),
        con_mayuscula(texto),
        con_mayuscula(&bajo),
        como_nombre(&bajo),
        cada_una.join(" "),
        texto.to_uppercase(),
        bajo.clone(),
    ];
    if bajo.is_ascii() {
        let vocales = bajo.char_indices().filter_map(|(i, c)| {
            let con = "aeiou".find(c)?;
            Some((i, "áéíóú".chars().nth(con)?))
        });
        for (i, con_tilde) in vocales.take(VOCALES) {
            let suya = format!("{}{con_tilde}{}", &bajo[..i], &bajo[i + 1..]);
            todas.push(con_mayuscula(&suya));
            todas.push(como_nombre(&suya));
        }
    }
    let mut vistas = HashSet::new();
    todas.retain(|t| vistas.insert(t.clone()));
    todas
}

#[cfg(test)]
pub(crate) mod pruebas;
