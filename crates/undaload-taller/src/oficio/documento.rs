//! Algo abierto: qué es, y cómo se le pide cada cosa.

use std::fs::File;
use std::os::unix::fs::FileExt as _;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rune_objc::core_graphics::CGContext;
use rune_objc::runtime::CGRect;
use undaload_lectura::djvu::{self, Djvu};
use undaload_lectura::escribir::Envase;
use undaload_lectura::malla::{self, Malla};
use undaload_lectura::postscript;
use undaload_lectura::zim::{self, PorSitio, Zim};
use undaload_lectura::{Falla, Lectura, Partes};
use undaload_melodia as melodia;

use super::comprimido::{self, Comprimido, Tope};
use super::envoltura;
use super::imagen::Fuente;
use super::lamina::Superficie;
use super::mapa::{Mapa, contexto, sitio};
use super::papel::Papel;
use super::pdf::Pdf;
use super::svg::{self, Svg};
use super::{Paro, Segundo};
use super::{analisis, ficha, guardar, imagen, lectura, midi, muestra, musica, pasar, word};
use super::{firmas, numeros};
use crate::mensajes::{
    Clase, DatosMalla, Detalle, Fallo, Formato, Guardar, Indice, LADO_MAXIMO, MAX_MEDIDAS,
    MAX_PAGINAS, Medida, Mirada, Obra, PUNTOS_LAMINA, Pintar, Que, Rellenos, Retoque,
};

/// Lo que se mira de un archivo para saber qué es.
const PRINCIPIO: usize = 4096;
/// Lo que se lee de una página para saber lo que mide. Casi todas lo dicen antes.
const PARA_MEDIR: usize = 256 << 10;
/// Lo que ocupa como mucho un tipo de letra: los chinos pasan de cien megas.
const LETRA_MAXIMA: u64 = 256 << 20;

/// A partir de aquí, a macOS solo se le da lo que ya parece una imagen: para decir que un registro de gigas no lo es se
/// lo leería entero, en memoria.
const SIN_MIRAR: u64 = 64 << 20;
/// Un libro escaneado entero.
const DJVU_MAXIMO: u64 = 1 << 30;
/// Los puntos de una pieza, en su archivo aparte.
const VECINO_MAXIMO: u64 = 512 << 20;
/// Entre todos los archivos de sonidos de una música.
const VECINOS_MAXIMO: u64 = 128 << 20;
/// Un documento de Word con sus fotos.
const WORD_MAXIMO: u64 = 256 << 20;

enum Cosa {
    Imagen {
        archivo: Arc<File>,
        /// El RAW de cámara que dice ser.
        raw: Option<&'static str>,
        /// Solo de las que se mueven: sacar un cuadro necesita los de antes, y esta los recuerda.
        animada: Mutex<Option<Fuente>>,
    },
    Svg(Mutex<Svg>),
    Pdf(Mutex<Pdf>),
    Comprimido(Comprimido),
    /// Una imagen que ya se ha sacado de otra cosa.
    Bytes(Vec<u8>),
    Malla(Box<Malla>),
    Djvu(Mutex<Djvu>),
    Otro,
}

/// Lo último que se ha decodificado, para acercarse a una página sin volver a empezar.
struct Decodificado {
    pagina: u32,
    cuadro: u32,
    /// Qué parte de su tamaño tiene.
    escala: f64,
    mapa: Arc<Mapa>,
}

pub(super) struct Documento {
    /// Tal cual, para leerlo por trozos.
    archivo: Arc<File>,
    /// Lo que está a su lado y le hace falta, con su nombre.
    vecinos: Vec<(File, String)>,
    cosa: Cosa,
    decodificado: Mutex<Vec<Decodificado>>,
    /// Bytes que puede ocupar una imagen decodificada.
    presupuesto: usize,
    leido: Mutex<Option<Arc<Lectura>>>,
    /// Dónde empieza cada parte de un texto largo.
    partes: Mutex<Option<Partes>>,
    /// Una enciclopedia abierta, con lo último que se ha leído de ella.
    zim: Mutex<Option<Zim>>,
    papel: Mutex<Option<Papel>>,
    clave: String,
}

fn suyo<T>(cerrojo: &Mutex<T>) -> MutexGuard<'_, T> {
    cerrojo.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn entero(archivo: &File, tope: u64) -> Result<Vec<u8>, Fallo> {
    let tamano = archivo.metadata().map_err(|_| Fallo::Danado)?.len();
    if tamano > tope {
        return Err(Fallo::Demasiado);
    }
    let mut bytes = vec![0; tamano as usize];
    archivo
        .read_exact_at(&mut bytes, 0)
        .map_err(|_| Fallo::Danado)?;
    Ok(bytes)
}

/// A macOS le basta con que empiece por «BM» para decir que es un BMP roto, y así empieza cualquier texto sobre BMW. En
/// uno de verdad, detrás va lo que mide su cabecera.
fn es_texto_con_bm(principio: &[u8]) -> bool {
    principio.starts_with(b"BM")
        && principio
            .get(14..18)
            .is_none_or(|n| !(12..=124).contains(&u32::from_le_bytes([n[0], n[1], n[2], n[3]])))
}

/// Da la vuelta a la luz y deja el tono: lo blanco se vuelve papel de noche, lo negro, tinta clara, y un rojo
/// sigue siendo rojo.
fn de_noche(puntos: &mut [u8]) {
    /// Los mismos que usa el lector de libros, en azul, verde y rojo.
    const PAPEL: [i32; 3] = [23, 20, 14];
    const TINTA: [i32; 3] = [221, 222, 214];
    for p in puntos.as_chunks_mut::<4>().0 {
        let c = [p[0], p[1], p[2]].map(i32::from);
        let junto = c[0].max(c[1]).max(c[2]) + c[0].min(c[1]).min(c[2]);
        for i in 0..3 {
            let v = (255 - junto + c[i]).clamp(0, 255);
            p[i] = (PAPEL[i] + (TINTA[i] - PAPEL[i]) * v / 255) as u8;
        }
    }
}

fn de_hoja(hoja: &Superficie) -> Obra {
    let (ancho, alto) = hoja.mide();
    Obra::Lamina {
        numero: hoja.numero(),
        ancho,
        alto,
        transparente: hoja.transparente,
    }
}

impl Documento {
    pub fn abrir(
        archivo: File,
        segundo: Segundo,
        presupuesto: usize,
        clave: &str,
        nombre: &str,
    ) -> Result<Self, Fallo> {
        let mut archivo = Arc::new(archivo);
        let (mut prestado, vecinos) = match segundo {
            Segundo::Nada => (None, Vec::new()),
            Segundo::Prestado(a) => (Some(a), Vec::new()),
            Segundo::Vecinos(suyos) => (None, suyos),
        };
        let mut principio = vec![0; PRINCIPIO];
        let hay = archivo
            .read_at(&mut principio, 0)
            .map_err(|_| Fallo::Danado)?;
        principio.truncate(hay);
        let cosa = if zim::lo_es(&principio) {
            Cosa::Otro
        } else if principio.windows(5).take(1024).any(|v| v == b"%PDF-") {
            Cosa::Pdf(Mutex::new(Pdf::abrir(&archivo, clave)?))
        } else if postscript::lo_es(&principio)
            && let Some(sitio) = prestado.take()
        {
            // Desde aquí el documento es el PDF que sale, y lo demás no tiene que saber que era otra cosa.
            if let Some(pdf) = lectura::de_postscript(&archivo, sitio)? {
                archivo = Arc::new(pdf);
                Cosa::Pdf(Mutex::new(Pdf::abrir(&archivo, "")?))
            } else {
                Cosa::Otro
            }
        } else if lectura::es_xps(&archivo, &principio, nombre)
            && let Some(sitio) = prestado.take()
        {
            archivo = Arc::new(lectura::de_xps(&archivo, sitio, presupuesto)?);
            Cosa::Pdf(Mutex::new(Pdf::abrir(&archivo, "")?))
        } else if undaload_lectura::dibujos::se_llama(nombre)
            && let Some(sitio) = prestado.take()
        {
            archivo = Arc::new(lectura::de_dibujos(&archivo, sitio, nombre)?);
            Cosa::Pdf(Mutex::new(Pdf::abrir(&archivo, "")?))
        } else if let Some(suya) = Self::de_lectura(&archivo, &principio, nombre, vecinos.first())?
        {
            suya
        } else if let Some(seguido) = comprimido::lo_es(&principio) {
            Cosa::Comprimido(Comprimido::nuevo(Arc::clone(&archivo), seguido, prestado))
        } else if svg::lo_es(&principio) {
            Cosa::Svg(Mutex::new(Svg::abrir(&entero(
                &archivo,
                svg::TAMANO_MAXIMO,
            )?)?))
        } else if es_texto_con_bm(&principio)
            || archivo.metadata().map_err(|_| Fallo::Danado)?.len() > SIN_MIRAR
                && !Fuente::lo_es(&principio)
        {
            Cosa::Otro
        } else {
            let raw = imagen::raw_de(nombre);
            match Fuente::de_archivo(&archivo, raw) {
                Ok(fuente) => {
                    fuente.cabecera(0)?;
                    Cosa::Imagen {
                        archivo: Arc::clone(&archivo),
                        raw,
                        animada: Mutex::new((fuente.cuadros() > 1).then_some(fuente)),
                    }
                }
                // Lo que macOS conoce solo por el nombre, o a medias, quizá se sepa abrir aquí.
                Err(e) => match lectura::traducir(&archivo, &principio, nombre)? {
                    Some(bytes) => Cosa::Bytes(bytes),
                    None if e == Fallo::Desconocido => Cosa::Otro,
                    None => return Err(e),
                },
            }
        };
        Ok(Self {
            archivo,
            vecinos,
            cosa,
            decodificado: Mutex::default(),
            presupuesto,
            leido: Mutex::default(),
            partes: Mutex::default(),
            zim: Mutex::default(),
            papel: Mutex::default(),
            clave: clave.to_owned(),
        })
    }

    /// Lo que abre `undaload-lectura` y se ve como una imagen, un PDF o una pieza: mallas, DjVu y mapas.
    fn de_lectura(
        archivo: &Arc<File>,
        principio: &[u8],
        nombre: &str,
        vecino: Option<&(File, String)>,
    ) -> Result<Option<Cosa>, Fallo> {
        let tamano = archivo.metadata().map_err(|_| Fallo::Danado)?.len();
        if malla::lo_es(principio, tamano, nombre) {
            // De un texto que solo lo parece se enseña el texto.
            let vecino = match vecino {
                Some((a, como)) => entero(a, VECINO_MAXIMO).ok().map(|b| (como.clone(), b)),
                None => None,
            };
            return match lectura::malla(archivo, nombre, vecino) {
                Ok(m) => Ok(Some(Cosa::Malla(Box::new(m)))),
                Err(Fallo::Desconocido) => Ok(None),
                Err(e) => Err(e),
            };
        }
        if djvu::lo_es(principio) {
            let suyo = Djvu::abrir(&entero(archivo, DJVU_MAXIMO)?);
            return Ok(Some(Cosa::Djvu(Mutex::new(
                suyo.map_err(lectura::en_claro)?,
            ))));
        }
        // Un dibujo de Krita es, por fuera, un ZIP.
        if undaload_lectura::con_dibujo_entero(principio, "")
            && let Some(bytes) = lectura::traducir(archivo, principio, nombre)?
        {
            return Ok(Some(Cosa::Bytes(bytes)));
        }
        // Un dibujo comprimido es, por fuera, como cualquier otro comprimido.
        if nombre.to_ascii_lowercase().ends_with(".svgz")
            && let Some(bytes) = lectura::traducir(archivo, principio, nombre)?
        {
            return Ok(Some(Cosa::Svg(Mutex::new(Svg::abrir(&bytes)?))));
        }
        let de_windows = undaload_lectura::es_de_windows(principio);
        match lectura::dibujar(archivo, nombre) {
            Ok(svg) => Ok(Some(Cosa::Svg(Mutex::new(Svg::abrir(svg.as_bytes())?)))),
            // De un dibujo de Windows con órdenes que no se saben seguir, macOS diría que está roto.
            Err(Fallo::Danado | Fallo::Vacio) if de_windows => Err(Fallo::Desconocido),
            // Un mapa roto o vacío sigue siendo un texto que se puede leer.
            Err(_) => Ok(None),
        }
    }

    /// Hace lo que se pide. `destino` es donde se escribe una copia.
    pub fn hacer(
        &self,
        que: &Que,
        destino: Option<&File>,
        paro: &Paro,
    ) -> Result<(Obra, Vec<u8>, Option<Superficie>), Fallo> {
        let mut detras = Vec::new();
        let mut hoja = None;
        let obra = match que {
            Que::Indice => Obra::Indice(self.indice(paro)?),
            Que::Medidas(paginas) => {
                if paginas.len() > MAX_MEDIDAS {
                    return Err(Fallo::Demasiado);
                }
                Obra::Medidas(self.medidas(paginas, paro)?)
            }
            Que::Pintar(p) => {
                let suya = self.pintar(p, paro)?;
                let obra = de_hoja(&suya);
                hoja = Some(suya);
                obra
            }
            Que::Lectura { nombre } => {
                let leido = self.lectura(nombre, paro)?;
                detras = serde_json::to_vec(&*leido).map_err(|_| Fallo::Demasiado)?;
                Obra::Lectura
            }
            Que::Articulo { ruta, ancla } => {
                let suyo = self.con_zim(paro, |z, f| z.articulo(f, ruta, ancla.as_deref()))?;
                detras = serde_json::to_vec(&suyo).map_err(|_| Fallo::Demasiado)?;
                Obra::Articulo
            }
            Que::Titulos { texto, cuantos } => {
                let sigue = || paro.seguir().is_ok();
                let hay =
                    self.con_zim(paro, |z, f| z.buscar(f, texto, *cuantos as usize, &sigue))?;
                detras = serde_json::to_vec(&hay).map_err(|_| Fallo::Demasiado)?;
                Obra::Titulos
            }
            Que::LaminaDeArticulo { ruta, pintar } => {
                let bytes = self.con_zim(paro, |z, f| z.recurso(f, ruta))?;
                let suya = Self::pintar_bytes(&bytes, pintar, paro, self.presupuesto)?;
                let obra = de_hoja(&suya);
                hoja = Some(suya);
                obra
            }
            Que::LaminaDeLibro {
                nombre,
                cual,
                pintar,
            } => {
                let leido = self.lectura(nombre, paro)?;
                let bytes = lectura::lamina(&self.archivo, &leido, *cual, paro)?;
                let suya = Self::pintar_bytes(&bytes, pintar, paro, self.presupuesto)?;
                let obra = de_hoja(&suya);
                hoja = Some(suya);
                obra
            }
            Que::Muestra(m) => {
                if u64::from(m.ancho) * u64::from(m.alto) > PUNTOS_LAMINA {
                    return Err(Fallo::Demasiado);
                }
                let suya = muestra::pintar(&entero(&self.archivo, LETRA_MAXIMA)?, m)?;
                let obra = de_hoja(&suya);
                hoja = Some(suya);
                obra
            }
            Que::DatosMalla => {
                let m = self.malla()?;
                Obra::DatosMalla(Box::new(DatosMalla {
                    formato: m.formato.to_owned(),
                    triangulos: m.triangulos() as u64,
                    puntos: m.vertices() as u64,
                    mide: m.mide,
                    unidad: m.unidad.map(str::to_owned),
                    reparos: m.reparos.clone(),
                }))
            }
            Que::PintarMalla(v) => {
                if !v.se_entiende() || u64::from(v.ancho) * u64::from(v.alto) > PUNTOS_LAMINA {
                    return Err(Fallo::Demasiado);
                }
                let m = self.malla()?;
                let mut suya = Superficie::nueva(v.ancho, v.alto)?;
                let fila = v.ancho as usize * 4;
                let mut puntos = vec![0; fila * v.alto as usize];
                if !malla::pintar(m, v, &mut puntos, &|| paro.seguir().is_ok()) {
                    return Err(paro.seguir().err().unwrap_or(Fallo::Demasiado));
                }
                suya.escribir(|donde, paso| {
                    for (d, p) in donde.chunks_mut(paso).zip(puntos.chunks(fila)) {
                        d[..fila].copy_from_slice(p);
                    }
                    Ok(())
                })?;
                suya.transparente = true;
                let obra = de_hoja(&suya);
                hoja = Some(suya);
                obra
            }
            Que::ParteLarga { nombre, cual, con } => {
                let mut partes = suyo(&self.partes);
                let suyas = match partes.take() {
                    Some(ya) => ya,
                    None => lectura::partes(&self.archivo, paro)?,
                };
                let hecho =
                    lectura::tramo(&self.archivo, &suyas, nombre, *cual, con.as_deref(), paro);
                *partes = Some(suyas);
                detras = serde_json::to_vec(&hecho?).map_err(|_| Fallo::Demasiado)?;
                Obra::ParteLarga
            }
            Que::Cartel { nombre } => {
                // Antes de leerlo entero se mira si lo es.
                let mut cabeza = vec![0; PRINCIPIO];
                let hay = self
                    .archivo
                    .read_at(&mut cabeza, 0)
                    .map_err(|_| Fallo::Danado)?;
                if melodia::que_es(&cabeza[..hay], nombre).is_none() {
                    return Err(Fallo::Desconocido);
                }
                let b = entero(&self.archivo, melodia::MAX_ARCHIVO)?;
                Obra::Cartel(Box::new(
                    melodia::mirar(&b, nombre).map_err(midi::en_claro)?,
                ))
            }
            Que::Tocar { nombre, cual } => {
                let destino = destino.ok_or(Fallo::NoSeGuarda)?;
                let b = entero(&self.archivo, melodia::MAX_ARCHIVO)?;
                let mut queda = VECINOS_MAXIMO;
                let mut suyos = Vec::with_capacity(self.vecinos.len());
                for (a, como) in &self.vecinos {
                    let v = entero(a, melodia::MAX_ARCHIVO.min(queda))?;
                    queda -= v.len() as u64;
                    suyos.push((como.as_str(), v));
                }
                let suyos: Vec<_> = suyos.iter().map(|(como, b)| (*como, &b[..])).collect();
                Obra::Tocado {
                    segundos: midi::tocar(&b, nombre, &suyos, *cual as usize, destino, paro)?,
                }
            }
            Que::LoDeDentro => {
                let ficha = Lectura::Ficha(lectura::que_lleva(&self.archivo, paro));
                detras = serde_json::to_vec(&ficha).map_err(|_| Fallo::Demasiado)?;
                Obra::Lectura
            }
            Que::Previa { lado } => {
                let bytes = lectura::previa(&self.archivo, paro)?.ok_or(Fallo::NoEsta)?;
                let medida = Fuente::de_bytes(&bytes)?.cabecera(0)?.medida();
                let mayor = medida.ancho.max(medida.alto).max(1.0);
                // No se agranda: borrosa no enseña más.
                let escala = ((*lado).clamp(1, LADO_MAXIMO) as f32 / mayor).min(1.0);
                let lado = |n: f32| (n * escala).round().max(1.0) as u32;
                let que = Pintar::entera(0, lado(medida.ancho), lado(medida.alto));
                let suya = Self::pintar_bytes(&bytes, &que, paro, self.presupuesto)?;
                let obra = de_hoja(&suya);
                hoja = Some(suya);
                obra
            }
            Que::Clave(clave) => {
                // Un PDF no se abre sin ella: si se ha llegado hasta aquí, ha valido.
                if let Cosa::Comprimido(c) = &self.cosa {
                    c.probar(clave, paro)?;
                }
                Obra::Abierto
            }
            Que::DatosPdf => Obra::DatosPdf(Box::new(match &self.cosa {
                Cosa::Djvu(d) => lectura::datos_de_djvu(&suyo(d)),
                cosa => {
                    let mut datos = self.con_papel(|p| p.datos(paro))?;
                    if let Cosa::Pdf(p) = cosa {
                        datos.numeros = numeros::de(&suyo(p));
                        datos.firmado = firmas::hay(&suyo(p));
                    }
                    datos
                }
            })),
            Que::PaginaPdf(cual) => {
                let pagina = match &self.cosa {
                    Cosa::Djvu(d) => lectura::pagina_de_djvu(&suyo(d), *cual)?,
                    _ => self.con_papel(|p| p.pagina(*cual, paro))?,
                };
                detras = serde_json::to_vec(&pagina).map_err(|_| Fallo::Demasiado)?;
                Obra::PaginaPdf
            }
            Que::AnotarPdf(marcas, con) => {
                let destino = destino.ok_or(Fallo::NoSeGuarda)?;
                // Se abre otro: las marcas son de la copia.
                Papel::abrir(&self.archivo, &self.clave)?.anotar(marcas, con, destino, paro)?;
                Obra::Abierto
            }
            Que::PintarRelleno { pintar, con, noche } => {
                let mut suya = self.pintar_con(pintar, Some(con), paro)?;
                if *noche {
                    suya.escribir(|puntos, _| {
                        de_noche(puntos);
                        Ok(())
                    })?;
                }
                let obra = de_hoja(&suya);
                hoja = Some(suya);
                obra
            }
            Que::PintarDeNoche(p) => {
                let mut suya = self.pintar(p, paro)?;
                suya.escribir(|puntos, _| {
                    de_noche(puntos);
                    Ok(())
                })?;
                let obra = de_hoja(&suya);
                hoja = Some(suya);
                obra
            }
            Que::Mirar { pagina, sentido } => {
                let mapa = self.de_lado(*pagina, analisis::LADO, paro)?;
                paro.seguir()?;
                Obra::Mirada(Mirada {
                    contenido: analisis::contenido(&mapa),
                    vinetas: analisis::vinetas(&mapa, *sentido),
                })
            }
            Que::Detalle { pagina } => Obra::Detalle(Box::new(self.detalle(*pagina, paro)?)),
            Que::Leer { entrada, maximo } => {
                let datos = self.comprimido()?.leer(*entrada, Tope::Entero, paro)?;
                if datos.len() as u64 > *maximo {
                    return Err(Fallo::Demasiado);
                }
                detras = Arc::unwrap_or_clone(datos);
                Obra::Bytes
            }
            Que::FichaComic { entrada } => {
                let tope = Tope::Principio(ficha::TAMANO_MAXIMO);
                let datos = self.comprimido()?.leer(*entrada, tope, paro)?;
                Obra::FichaComic(Box::new(ficha::leer(&datos)?))
            }
            Que::Guardar(g) => {
                let destino = destino.ok_or(Fallo::NoSeGuarda)?;
                let (ancho, alto) = self.guardar(g, destino, paro)?;
                Obra::Guardado { ancho, alto }
            }
            Que::Cancion => Obra::Cancion(Box::new(musica::leer(&self.archivo)?)),
            Que::Caratula { lado } => {
                let suya = musica::caratula(&self.archivo, *lado, paro, self.presupuesto)?;
                let (ancho, alto) = suya.mide();
                let obra = Obra::Lamina {
                    numero: suya.numero(),
                    ancho,
                    alto,
                    transparente: suya.transparente,
                };
                hoja = Some(suya);
                obra
            }
            Que::PasarLibro { nombre, en } => {
                let destino = destino.ok_or(Fallo::NoSeGuarda)?;
                Obra::Pasado {
                    bytes: self.pasar(nombre, *en, destino, paro)?,
                }
            }
            Que::Desenvolver { cual, maximo } => {
                let destino = destino.ok_or(Fallo::NoSeGuarda)?;
                Obra::Desenvuelto {
                    bytes: envoltura::quitar(*cual, &self.archivo, *maximo, destino, paro)?,
                }
            }
            Que::Etiquetar(cambios) => {
                let destino = destino.ok_or(Fallo::NoSeGuarda)?;
                Obra::Cancion(Box::new(musica::escribir(destino, cambios)?))
            }
        };
        Ok((obra, detras, hoja))
    }

    fn malla(&self) -> Result<&Malla, Fallo> {
        match &self.cosa {
            Cosa::Malla(m) => Ok(m),
            _ => Err(Fallo::NoEsta),
        }
    }

    fn comprimido(&self) -> Result<&Comprimido, Fallo> {
        match &self.cosa {
            Cosa::Comprimido(c) => Ok(c),
            _ => Err(Fallo::NoEsta),
        }
    }

    fn indice(&self, paro: &Paro) -> Result<Indice, Fallo> {
        let (clase, paginas, entradas) = match &self.cosa {
            Cosa::Imagen { animada, .. } => {
                let cuadros = suyo(animada).as_ref().map_or(1, Fuente::cuadros);
                (Clase::Imagen, cuadros as u32, Vec::new())
            }
            Cosa::Svg(_) => (Clase::Svg, 1, Vec::new()),
            Cosa::Pdf(p) => (Clase::Pdf, suyo(p).paginas(), Vec::new()),
            Cosa::Comprimido(c) => (Clase::Comprimido, 0, c.entradas(paro)?),
            Cosa::Djvu(d) => (Clase::Pdf, suyo(d).paginas().min(MAX_PAGINAS), Vec::new()),
            Cosa::Malla(_) => (Clase::Malla, 1, Vec::new()),
            Cosa::Bytes(b) => {
                let cuadros = Fuente::de_bytes(b).map_or(1, |f| f.cuadros());
                (Clase::Imagen, cuadros as u32, Vec::new())
            }
            Cosa::Otro => (Clase::Otro, 0, Vec::new()),
        };
        Ok(Indice {
            clase,
            paginas,
            entradas,
        })
    }

    /// Lo que mide cada una. De la que no se puede leer, nada: las demás valen.
    fn medidas(&self, paginas: &[u32], paro: &Paro) -> Result<Vec<Option<Medida>>, Fallo> {
        let mut hay = Vec::with_capacity(paginas.len());
        for pagina in paginas {
            paro.seguir()?;
            hay.push(match self.medida(*pagina, paro) {
                Ok(m) => Some(m),
                Err(Fallo::Cancelado) => return Err(Fallo::Cancelado),
                Err(_) => None,
            });
        }
        Ok(hay)
    }

    fn medida(&self, pagina: u32, paro: &Paro) -> Result<Medida, Fallo> {
        match &self.cosa {
            Cosa::Pdf(p) => suyo(p).medida(pagina),
            Cosa::Svg(s) => Ok(suyo(s).medida()),
            Cosa::Djvu(d) => {
                let (ancho, alto) = suyo(d).medida(pagina).map_err(lectura::en_claro)?;
                Ok(Medida { ancho, alto })
            }
            Cosa::Malla(_) => Err(Fallo::NoEsta),
            Cosa::Imagen { .. } | Cosa::Bytes(_) | Cosa::Otro => {
                self.con_fuente(pagina, paro, |f| f.cabecera(0).map(|c| c.medida()))
            }
            Cosa::Comprimido(c) => {
                let principio = c.leer(pagina, Tope::Principio(PARA_MEDIR), paro)?;
                if svg::lo_es(&principio[..principio.len().min(PRINCIPIO)]) {
                    let entero = c.leer(pagina, Tope::Entero, paro)?;
                    return Ok(Svg::abrir(&entero)?.medida());
                }
                if let Some(medida) = Fuente::medir_principio(&principio) {
                    return Ok(medida);
                }
                self.con_fuente(pagina, paro, |f| f.cabecera(0).map(|c| c.medida()))
            }
        }
    }

    /// Trabaja con la imagen de una página.
    fn con_fuente<T>(
        &self,
        pagina: u32,
        paro: &Paro,
        hacer: impl FnOnce(&Fuente) -> Result<T, Fallo>,
    ) -> Result<T, Fallo> {
        match &self.cosa {
            Cosa::Imagen {
                archivo,
                raw,
                animada,
            } => {
                if pagina != 0 {
                    return Err(Fallo::NoEsta);
                }
                let animada = suyo(animada);
                match &*animada {
                    Some(fuente) => hacer(fuente),
                    None => {
                        drop(animada);
                        hacer(&Fuente::de_archivo(archivo, *raw)?)
                    }
                }
            }
            Cosa::Comprimido(c) => {
                let bytes = c.leer(pagina, Tope::Entero, paro)?;
                paro.seguir()?;
                hacer(&Fuente::de_bytes(&bytes)?)
            }
            Cosa::Bytes(bytes) => hacer(&Fuente::de_bytes(bytes)?),
            Cosa::Svg(_) | Cosa::Pdf(_) | Cosa::Djvu(_) | Cosa::Malla(_) => Err(Fallo::NoEsta),
            Cosa::Otro => Err(Fallo::Desconocido),
        }
    }

    /// Los trazos de una página, si lo son.
    fn con_trazos<T>(
        &self,
        pagina: u32,
        paro: &Paro,
        hacer: impl FnOnce(&Svg) -> T,
    ) -> Result<Option<T>, Fallo> {
        match &self.cosa {
            Cosa::Svg(_) if pagina != 0 => Err(Fallo::NoEsta),
            Cosa::Svg(s) => Ok(Some(hacer(&suyo(s)))),
            Cosa::Comprimido(c) => {
                // Lo ya decodificado seguro que no lo es, y así no se vuelve a leer.
                if suyo(&self.decodificado).iter().any(|d| d.pagina == pagina) {
                    return Ok(None);
                }
                let bytes = c.leer(pagina, Tope::Entero, paro)?;
                if svg::lo_es(&bytes[..bytes.len().min(PRINCIPIO)]) {
                    Ok(Some(hacer(&Svg::abrir(&bytes)?)))
                } else {
                    Ok(None)
                }
            }
            Cosa::Bytes(bytes) if svg::lo_es(&bytes[..bytes.len().min(PRINCIPIO)]) => {
                Ok(Some(hacer(&Svg::abrir(bytes)?)))
            }
            _ => Ok(None),
        }
    }

    /// La imagen de una página decodificada con al menos `escala` de su tamaño, si cabe.
    fn mapa(
        &self,
        pagina: u32,
        cuadro: u32,
        escala: impl FnOnce(Medida) -> f64,
        paro: &Paro,
    ) -> Result<Arc<Mapa>, Fallo> {
        if let Cosa::Djvu(d) = &self.cosa {
            return self.mapa_de_djvu(d, pagina, escala, paro);
        }
        self.con_fuente(pagina, paro, |fuente| {
            if cuadro as usize >= fuente.cuadros() {
                return Err(Fallo::NoEsta);
            }
            let medida = fuente.cabecera(cuadro as usize)?.medida();
            let pedida = escala(medida).clamp(f64::MIN_POSITIVE, 1.0);
            {
                let mut hay = suyo(&self.decodificado);
                let vale = |d: &Decodificado| {
                    d.pagina == pagina && d.cuadro == cuadro && d.escala >= pedida * 0.999
                };
                if let Some(i) = hay.iter().position(vale) {
                    let suyo = hay.remove(i);
                    let mapa = Arc::clone(&suyo.mapa);
                    hay.push(suyo);
                    return Ok(mapa);
                }
            }
            paro.seguir()?;
            let mapa =
                Arc::new(fuente.decodificar(cuadro as usize, pedida, self.presupuesto / 4)?);
            // Si no cabía entera, es lo mejor que hay: pedirla otra vez no la mejora.
            let suya = mapa.ancho as f64 / f64::from(medida.ancho);
            let mut hay = suyo(&self.decodificado);
            hay.retain(|d| d.pagina != pagina || d.cuadro != cuadro);
            hay.push(Decodificado {
                pagina,
                cuadro,
                escala: suya.max(pedida),
                mapa: Arc::clone(&mapa),
            });
            while hay.len() > 1
                && hay.iter().map(|d| d.mapa.bytes()).sum::<usize>() > self.presupuesto
            {
                hay.remove(0);
            }
            Ok(mapa)
        })
    }

    /// Una página de un DjVu, con los puntos que hagan falta y no más de los que tiene.
    fn mapa_de_djvu(
        &self,
        d: &Mutex<Djvu>,
        pagina: u32,
        escala: impl FnOnce(Medida) -> f64,
        paro: &Paro,
    ) -> Result<Arc<Mapa>, Fallo> {
        let medida = self.medida(pagina, paro)?;
        let d = suyo(d);
        let (ancho, _) = d.puntos(pagina).map_err(lectura::en_claro)?;
        let suya = f64::from(medida.ancho) / f64::from(ancho);
        let pedida = (escala(medida) * suya).clamp(0.02, 1.0);
        {
            let hay = suyo(&self.decodificado);
            let vale = |x: &&Decodificado| x.pagina == pagina && x.escala >= pedida * 0.999;
            if let Some(ya) = hay.iter().find(vale) {
                return Ok(Arc::clone(&ya.mapa));
            }
        }
        paro.seguir()?;
        let (ancho, alto, mut puntos) = d.pintar(pagina, pedida).map_err(lectura::en_claro)?;
        if puntos.len() < ancho * alto * 4 {
            return Err(Fallo::Danado);
        }
        // El sistema los quiere en azul, verde y rojo.
        for p in puntos.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        let mapa = Arc::new(Mapa {
            ancho,
            alto,
            puntos,
            transparente: false,
        });
        let mut hay = suyo(&self.decodificado);
        hay.retain(|x| x.pagina != pagina);
        hay.push(Decodificado {
            pagina,
            cuadro: 0,
            escala: pedida,
            mapa: Arc::clone(&mapa),
        });
        while hay.len() > 1 && hay.iter().map(|x| x.mapa.bytes()).sum::<usize>() > self.presupuesto
        {
            hay.remove(0);
        }
        Ok(mapa)
    }

    /// Pinta una imagen que ha sacado otro oficio: la lámina de un libro, la carátula de un disco.
    pub(super) fn pintar_bytes(
        bytes: &[u8],
        p: &Pintar,
        paro: &Paro,
        presupuesto: usize,
    ) -> Result<Superficie, Fallo> {
        let nada = File::open("/dev/null").map_err(|_| Fallo::Danado)?;
        let suelto = Self {
            // Las fórmulas de una enciclopedia son dibujos por trazos.
            cosa: if svg::lo_es(bytes) {
                Cosa::Svg(Mutex::new(Svg::abrir(bytes)?))
            } else {
                Cosa::Bytes(bytes.to_vec())
            },
            ..Self::crudo(nada, presupuesto)
        };
        suelto.pintar(p, paro)
    }

    /// Un archivo del que no se sabe nada.
    pub fn crudo(archivo: File, presupuesto: usize) -> Self {
        Self {
            archivo: Arc::new(archivo),
            vecinos: Vec::new(),
            cosa: Cosa::Otro,
            decodificado: Mutex::default(),
            presupuesto,
            leido: Mutex::default(),
            partes: Mutex::default(),
            zim: Mutex::default(),
            papel: Mutex::default(),
            clave: String::new(),
        }
    }

    /// Lo que se ha leído de un libro o de un documento. La primera vez lo lee.
    fn lectura(&self, nombre: &str, paro: &Paro) -> Result<Arc<Lectura>, Fallo> {
        let mut leido = suyo(&self.leido);
        if let Some(ya) = &*leido {
            return Ok(Arc::clone(ya));
        }
        let mut marca = [0; 4];
        let de_zim = self.archivo.read_exact_at(&mut marca, 0).is_ok() && zim::lo_es(&marca);
        if de_zim {
            let suya = self.con_zim(paro, |z, f| z.abierta(f))?;
            let suya = Arc::new(Lectura::Enciclopedia(Box::new(suya)));
            *leido = Some(Arc::clone(&suya));
            return Ok(suya);
        }
        let nuevo = match lectura::leer(&self.archivo, nombre, paro) {
            Err(Fallo::Desconocido) if lectura::es_word(&self.archivo, paro) => {
                word::leer(&entero(&self.archivo, WORD_MAXIMO)?)
            }
            otro => otro,
        };
        let nuevo = Arc::new(nuevo?);
        *leido = Some(Arc::clone(&nuevo));
        Ok(nuevo)
    }

    /// Hace algo con la enciclopedia, que se queda abierta con lo último que se ha leído de ella.
    fn con_zim<T>(
        &self,
        paro: &Paro,
        hacer: impl FnOnce(&mut Zim, &dyn PorSitio) -> Result<T, Falla>,
    ) -> Result<T, Fallo> {
        let f = lectura::PorTrozos::de(&self.archivo, paro);
        let mut abierta = suyo(&self.zim);
        let mut suya = match abierta.take() {
            Some(ya) => ya,
            None => Zim::abrir(&f, lectura::de_xz).map_err(|e| lectura::fallo(e, paro))?,
        };
        let hecho = hacer(&mut suya, &f);
        *abierta = Some(suya);
        hecho.map_err(|e| match e {
            // No es que no se sepa leer: es que no está.
            Falla::NoEs => Fallo::NoEsta,
            e => lectura::fallo(e, paro),
        })
    }

    /// Escribe el libro en otro formato y dice lo que ocupa.
    fn pasar(&self, nombre: &str, en: Envase, destino: &File, paro: &Paro) -> Result<u64, Fallo> {
        let de_paginas = match &self.cosa {
            Cosa::Pdf(p) => Some(suyo(p).paginas()),
            Cosa::Djvu(d) => Some(suyo(d).paginas().min(MAX_PAGINAS)),
            _ => None,
        };
        let bytes = if let Some(cuantas) = de_paginas {
            let portada = self
                .de_lado(0, pasar::LADO, paro)
                .and_then(|m| guardar::en_jpeg(&m))
                .ok();
            let datos = match &self.cosa {
                Cosa::Djvu(d) => lectura::datos_de_djvu(&suyo(d)),
                _ => self.con_papel(|p| p.datos(paro))?,
            };
            pasar::de_un_pdf(cuantas, datos, portada, en, paro, &|n| match &self.cosa {
                Cosa::Djvu(d) => lectura::pagina_de_djvu(&suyo(d), n),
                _ => self.con_papel(|p| p.pagina(n, paro)),
            })?
        } else if en == Envase::Kepub
            && let Ok(hecho) = lectura::para_kobo(&self.archivo, paro)
        {
            hecho
        } else {
            let leido = self.lectura(nombre, paro)?;
            pasar::de_un_libro(&leido, en, paro, &|n| {
                let bytes = lectura::lamina(&self.archivo, &leido, n, paro).ok()?;
                if en.admite(&bytes) {
                    return Some(bytes);
                }
                let suelta = Self {
                    cosa: Cosa::Bytes(bytes),
                    ..Self::crudo(File::open("/dev/null").ok()?, self.presupuesto)
                };
                let mapa = suelta.de_lado(0, pasar::LADO, paro).ok()?;
                guardar::en_jpeg(&mapa).ok()
            })?
        };
        pasar::escribir(&bytes, destino)?;
        Ok(bytes.len() as u64)
    }

    /// Una página de un PDF, con sus notas si las lleva.
    fn pintar_pdf(
        &self,
        pdf: &Mutex<Pdf>,
        pagina: u32,
        con: Option<&Rellenos>,
        c: &CGContext,
        donde: CGRect,
    ) -> Result<(), Fallo> {
        // De una vez: entre rellenarla y pintarla no puede entrar otra con otras cosas.
        let pintar = |p: &Papel| {
            if let Some(con) = con {
                p.rellenar(pagina, con)?;
            }
            p.pintar(pagina, c, donde)
        };
        let con_notas = suyo(pdf).con_notas(pagina);
        if con_notas && self.con_papel(pintar).is_ok() {
            return Ok(());
        }
        suyo(pdf).pintar(pagina, c, donde)
    }

    /// Trabaja con lo que hay escrito en un PDF.
    fn con_papel<T>(&self, hacer: impl FnOnce(&Papel) -> Result<T, Fallo>) -> Result<T, Fallo> {
        if !matches!(self.cosa, Cosa::Pdf(_)) {
            return Err(Fallo::NoEsta);
        }
        let mut papel = suyo(&self.papel);
        let abierto = match papel.take() {
            Some(p) => p,
            None => Papel::abrir(&self.archivo, &self.clave)?,
        };
        hacer(papel.insert(abierto))
    }

    fn pintar(&self, p: &Pintar, paro: &Paro) -> Result<Superficie, Fallo> {
        self.pintar_con(p, None, paro)
    }

    /// Como [`Self::pintar`], con eso en el formulario si es un PDF.
    fn pintar_con(
        &self,
        p: &Pintar,
        con: Option<&Rellenos>,
        paro: &Paro,
    ) -> Result<Superficie, Fallo> {
        let [x, y, w, h] = p.zona;
        let bien = p.zona.iter().all(|n| n.is_finite())
            && (0.0..1.0).contains(&x)
            && (0.0..1.0).contains(&y)
            && w > 1e-6
            && h > 1e-6
            && x + w <= 1.0 + 1e-6
            && y + h <= 1.0 + 1e-6;
        let cabe = (1..=LADO_MAXIMO).contains(&p.ancho)
            && (1..=LADO_MAXIMO).contains(&p.alto)
            && u64::from(p.ancho) * u64::from(p.alto) <= PUNTOS_LAMINA;
        if !bien || !cabe {
            return Err(Fallo::Demasiado);
        }
        let (ancho, alto) = (p.ancho as usize, p.alto as usize);
        let donde = sitio(p.zona, ancho, alto);
        let mut hoja = Superficie::nueva(p.ancho, p.alto)?;
        if let Cosa::Pdf(pdf) = &self.cosa {
            paro.seguir()?;
            hoja.escribir(|puntos, paso| {
                let c = contexto(puntos, ancho, alto, paso)?;
                self.pintar_pdf(pdf, p.pagina, con, &c, donde)
            })?;
            return Ok(hoja);
        }
        let trazos = self.con_trazos(p.pagina, paro, |svg| {
            hoja.escribir(|puntos, paso| {
                svg.pintar(&*contexto(puntos, ancho, alto, paso)?, donde);
                Ok(())
            })
        })?;
        if let Some(pintado) = trazos {
            pintado?;
            hoja.transparente = true;
        } else {
            let escala = |m: Medida| {
                (f64::from(p.ancho) / (w * f64::from(m.ancho)))
                    .max(f64::from(p.alto) / (h * f64::from(m.alto)))
            };
            let mapa = self.mapa(p.pagina, p.cuadro, escala, paro)?;
            paro.seguir()?;
            hoja.escribir(|puntos, paso| {
                mapa.pintar_retocada(puntos, [ancho, alto], paso, donde, &p.retoque)
            })?;
            hoja.transparente = mapa.transparente;
        }
        if hoja.transparente {
            hoja.separar_opacidad()?;
        }
        Ok(hoja)
    }

    /// Una página entera, con su lado mayor en `lado` puntos como mucho.
    fn de_lado(&self, pagina: u32, lado: f64, paro: &Paro) -> Result<Mapa, Fallo> {
        let medida = self.medida(pagina, paro)?;
        let trazos = matches!(self.cosa, Cosa::Pdf(_) | Cosa::Svg(_) | Cosa::Djvu(_));
        let escala = lado / f64::from(medida.ancho.max(medida.alto));
        // Un dibujo por trazos no tiene un tamaño suyo del que pasar.
        let escala = if trazos { escala } else { escala.min(1.0) };
        let entera = [0.0, 0.0, 1.0, 1.0];
        self.pagina_a(pagina, 0, entera, &Retoque::default(), medida, escala, paro)
    }

    /// Una zona de una página a `escala` de su tamaño, en memoria de este proceso.
    #[expect(
        clippy::too_many_arguments,
        reason = "cada uno es una cosa, y solo se llama desde dos sitios"
    )]
    fn pagina_a(
        &self,
        pagina: u32,
        cuadro: u32,
        zona: [f64; 4],
        retoque: &Retoque,
        medida: Medida,
        escala: f64,
        paro: &Paro,
    ) -> Result<Mapa, Fallo> {
        let lado = |n: f32, parte: f64| (f64::from(n) * parte * escala).round().max(1.0) as usize;
        let (ancho, alto) = (lado(medida.ancho, zona[2]), lado(medida.alto, zona[3]));
        if ancho.saturating_mul(alto).saturating_mul(4) > self.presupuesto {
            return Err(Fallo::Demasiado);
        }
        let mut puntos = vec![0; ancho * alto * 4];
        let mut transparente = false;
        if let Cosa::Pdf(pdf) = &self.cosa {
            let c = contexto(&mut puntos, ancho, alto, ancho * 4)?;
            self.pintar_pdf(pdf, pagina, None, &c, sitio(zona, ancho, alto))?;
        } else {
            let pintado = self.con_trazos(pagina, paro, |svg| {
                contexto(&mut puntos, ancho, alto, ancho * 4)
                    .map(|c| svg.pintar(&c, sitio(zona, ancho, alto)))
            })?;
            match pintado {
                Some(pintado) => {
                    pintado?;
                    transparente = true;
                }
                None => {
                    let mapa = self.mapa(pagina, cuadro, |_| escala, paro)?;
                    return mapa.trozo(zona, ancho, alto, retoque);
                }
            }
        }
        Ok(Mapa {
            ancho,
            alto,
            puntos,
            transparente,
        })
    }

    fn detalle(&self, pagina: u32, paro: &Paro) -> Result<Detalle, Fallo> {
        let medida = self.medida(pagina, paro)?;
        let sin_mas = |formato: &str, transparente| Detalle {
            medida,
            formato: formato.to_owned(),
            perfil: None,
            bits: None,
            transparente,
            resolucion: None,
            cuadros: Vec::new(),
            vueltas: 0,
            toma: Default::default(),
            histograma: Default::default(),
        };
        let mut detalle = match &self.cosa {
            Cosa::Pdf(_) => sin_mas("com.adobe.pdf", false),
            _ => match self.con_trazos(pagina, paro, |_| ())? {
                Some(()) => sin_mas("public.svg-image", true),
                None => self.con_fuente(pagina, paro, |f| f.detalle(0))?,
            },
        };
        paro.seguir()?;
        detalle.histograma = analisis::histograma(&self.de_lado(pagina, 512.0, paro)?);
        Ok(detalle)
    }

    fn guardar(&self, g: &Guardar, destino: &File, paro: &Paro) -> Result<(u32, u32), Fallo> {
        /// Un PDF o un dibujo no tienen píxeles: se les dan los de una pantalla buena.
        const TRAZOS: f64 = 3.0;
        let [x, y, w, h] = g.zona;
        let bien = g.zona.iter().all(|n| (0.0..=1.0).contains(n)) && w > 0.0 && h > 0.0;
        if !bien || x + w > 1.0 + 1e-6 || y + h > 1.0 + 1e-6 {
            return Err(Fallo::NoSeGuarda);
        }
        let medida = self.medida(g.pagina, paro)?;
        let base = match &self.cosa {
            Cosa::Pdf(_) | Cosa::Svg(_) => TRAZOS,
            _ => 1.0,
        };
        // Más pequeña se decodifica ya más pequeña.
        let mayor = (f64::from(medida.ancho) * w).max(f64::from(medida.alto) * h) * base;
        let escala = g.lado.map_or(1.0, |l| f64::from(l) / mayor).min(1.0) * base;
        let mapa = self.pagina_a(g.pagina, g.cuadro, g.zona, &g.retoque, medida, escala, paro)?;
        paro.seguir()?;
        if g.formato == Formato::Avif && mapa.ancho.max(mapa.alto) > 16_384 {
            return Err(Fallo::NoSeGuarda);
        }
        guardar::guardar(&mapa, g, destino)
    }
}
