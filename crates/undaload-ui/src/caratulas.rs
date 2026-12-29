//! Todas las imágenes que ilustran algo: las de «Continuar viendo», las portadas de los juegos y las que traiga
//! cualquier otra fuente. Un solo almacén, con lo que ocupa contado en memoria y en el disco.
//!
//! De una obra vale el fotograma donde se dejó, la carátula de una ficha abierta o, si no hay ninguna, un
//! fotograma del propio archivo. De un resultado, la que da su fuente: basta con pedirla por su dirección
//! con [`Caratulas::de_fuera`] o, si es un ejemplo de un modelo, con [`Caratulas::ejemplo`]. Sin ninguna, su
//! sitio se dibuja solo.
//!
//! Las que dan las fuentes se traen de pocas en pocas y primero las que se acaban de ver: al pasar deprisa por
//! miles, las que han quedado atrás no se piden.
//!
//! Se guardan ya reducidas, con un nombre que no dice de qué son. Lo que llega de Internet se abre con
//! límites y se vuelve a escribir: del archivo original no queda nada. Y con la búsqueda privada puesta no
//! se escribe: la portada de un juego que solo se ha buscado contaría qué se buscó.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rune::{Image, ImageCache, ImageLimits, Pixels, Waker};
use undaload_engines::guardado;
use undaload_engines::hash::sha256_bytes;
use undaload_engines::servidores::es_de_servidor;
use undaload_estampas::semilla;
use undaload_reproductor::{Cuadro, Imagen, Lanzador, Orden, Reproductor, Suceso};
use undaload_sources::SourceKind;
use undaload_sources::caratulas::{self as fichas, Buscada, Sin};
use undaload_sources::publicacion::Numero;

use crate::consultor::{InfraRed, otros_nombres};
use crate::continuar::{self, Como, Identidad, Sitio, Tarjeta, identificar};
use crate::estampas::{Foto, Puntos};
use crate::runtime::Evento;
use crate::state::State;

/// Lo que mide una imagen guardada: el doble de lo que ocupa en la tarjeta.
pub const ANCHO: u32 = 480;
pub const ALTO: u32 = 270;
/// Lado mayor de las que da una fuente: el doble de una tarjeta de escaparate.
const LADO: u32 = 720;
/// Y de un ejemplo en la ficha, donde se viene a mirarlo.
const LADO_GRANDE: u32 = 1_440;
const CALIDAD: u8 = 82;
/// Lo que ocupan abiertas, en bytes; de las demás se vuelve a leer su archivo. Las que se están viendo no se
/// sueltan aunque pasen de aquí.
const EN_MEMORIA: usize = 160 << 20;
/// Lo que pueden ocupar antes de cerrar las que solo se enseñan en puntos y ya no se ven: dos pantallas largas. Su dibujo
/// sigue hecho, así que al volver a ellas no cambia nada.
const EN_PUNTOS: usize = 64 << 20;
/// Desde cuántos títulos en la Biblioteca se quedan en la mitad: con tantos, lo que ocupa ella ya es mucho.
const MUCHOS_TITULOS: usize = 2_000;
/// Lo que pueden ocupar abiertas las grandes de una ficha, mientras está delante.
const EN_UNA_FICHA: usize = 48 << 20;
/// De cuántas se recuerda algo, aunque sea que no la hay.
const SABIDAS: usize = 4_000;
/// Lo que ocupan en el disco, en bytes.
const EN_DISCO: u64 = 300 << 20;
/// Cada cuántas que llegan se mira si sobran en el disco.
const ENTRE_LIMPIEZAS: u64 = 100;
/// Las que dan las fuentes se traen de tantas en tantas. Su dirección ya se sabe: no hay que recorrer el catálogo de nadie.
const DE_FUERA_A_LA_VEZ: usize = 6;
/// Las que esperan su vez. Si hay más, las que hace más que se vieron se olvidan: al dibujarlas se vuelven a pedir.
const EN_ESPERA: usize = 64;
/// Las que caben en una pantalla: entre ellas se empieza por la de arriba.
const DE_UNA_PANTALLA: usize = 24;
/// Lo que se espera a que un archivo dé un fotograma.
const PLAZO_FOTOGRAMA: Duration = Duration::from_secs(12);
/// De lo que no se ha empezado se coge el principio: más adelante destriparía algo.
const AL_PRINCIPIO: f64 = 0.04;

/// Con qué nombre se guarda la imagen de una obra o de uno de sus episodios.
pub fn clave(obra: &str, parte: Option<Numero>) -> String {
    let parte = parte.map(Numero::clave).unwrap_or_default();
    sha256_bytes(format!("{obra}\0{parte}").as_bytes())[..32].to_owned()
}

/// En qué está la imagen de una tarjeta.
#[derive(Debug)]
enum Estado {
    Pidiendo,
    Lista(Image),
    /// Está sin abrir: queda su archivo, y se abre al volver a dibujarla.
    Soltada,
    /// No hay: se dibuja sin ella.
    Ninguna,
    /// No se ha podido preguntar; se puede volver a intentar al recuperar la red.
    SinRed,
}

/// Una imagen, lo que ocupa abierta y cuándo se dibujó por última vez.
#[derive(Debug)]
struct Suya {
    estado: Estado,
    ocupa: usize,
    dibujada: Cell<u64>,
    /// Tal como llegó, que ocupa cien veces menos que abierta.
    archivo: Option<Arc<[u8]>>,
}

/// Un vídeo de la Biblioteca: qué obra es y de qué descarga sale.
#[derive(Clone, Debug)]
struct Suelta {
    identidad: Arc<Identidad>,
    ruta: PathBuf,
    descarga: Option<String>,
    /// Se puede preguntar por su título.
    sale: bool,
}

/// Una de una fuente que ha hecho falta al dibujar.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Falta {
    url: String,
    kind: SourceKind,
    grande: bool,
    /// Se puede guardar en el disco.
    guardable: bool,
    /// Es de una página que ha abierto la persona: vale cualquier sitio público.
    abierta: bool,
    /// En qué orden se dibujó.
    vez: u64,
}

/// Los colores de una imagen, para seguirla por los lados de un hueco que no llena.
#[derive(Debug)]
enum Orilla {
    Falta(Image),
    Haciendose,
    /// Nada, si no se ha podido abrir.
    Lista(Option<Pixels>),
}

/// Las imágenes que se están enseñando.
#[derive(Default)]
pub struct Caratulas {
    cache: Option<ImageCache>,
    despertador: Option<Waker>,
    imagenes: HashMap<String, Suya>,
    /// Lo que ocupan entre todas.
    ocupan: usize,
    /// Cuántas veces se ha compuesto la ventana.
    vuelta: Cell<u64>,
    /// Las de las fuentes que han hecho falta al dibujar, por su clave.
    faltan: RefCell<HashMap<String, Falta>>,
    veces: Cell<u64>,
    /// Las de las fuentes que están de camino.
    de_camino: HashSet<String>,
    /// Las que se han vuelto a dibujar estando soltadas.
    por_abrir: RefCell<HashSet<String>>,
    /// Las que se han enseñado tal cual, y no solo en puntos, desde la última vez que se soltó: soltarlas se notaría al
    /// volver a ellas.
    en_color: RefCell<HashSet<u64>>,
    /// Las grandes de una ficha: tienen su propio tope, y al cerrarla se van.
    grandes: RefCell<HashSet<String>>,
    /// Los colores por los lados de las de una ficha, mientras dura.
    orillas: RefCell<HashMap<String, Orilla>>,
    /// Las de lo que se tiene en la Biblioteca, en el orden en que se han dibujado.
    faltan_suyas: RefCell<Vec<(String, Suelta)>>,
    /// Los vídeos de una página que no trae imagen, por su clave: se saca un fotograma suyo.
    faltan_de_paginas: RefCell<Vec<(String, String)>>,
    llegadas: u64,
    /// La Biblioteca es grande.
    con_muchos: bool,
}

impl std::fmt::Debug for Caratulas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Caratulas")
            .field("imagenes", &self.imagenes.len())
            .finish_non_exhaustive()
    }
}

impl Caratulas {
    /// Con qué se avisa a la ventana cuando una se puede dibujar o hace falta otra.
    pub(crate) fn encender(&mut self, despertador: Waker) {
        self.cache = Some(ImageCache::new(despertador.clone()));
        self.despertador = Some(despertador);
    }

    /// La ventana se vuelve a componer: lo que no se pida desde ahora ya no se ve.
    pub(crate) fn otra_vuelta(&self) {
        self.vuelta.set(self.vuelta.get() + 1);
    }

    /// La imagen con esa clave, si ya se puede enseñar.
    pub fn de(&self, clave: &str) -> Option<&Image> {
        self.se_ve_en_color(semilla(clave));
        self.abierta(clave)
    }

    /// Lo mismo, sin que se vaya a enseñar tal cual.
    pub(crate) fn abierta(&self, clave: &str) -> Option<&Image> {
        let suya = self.imagenes.get(clave)?;
        suya.dibujada.set(self.vuelta.get());
        if matches!(suya.estado, Estado::Soltada) {
            self.que_se_abra(clave);
        }
        match &suya.estado {
            Estado::Lista(imagen) if imagen.error().is_none() => Some(imagen),
            _ => None,
        }
    }

    /// Los colores de un ejemplo de una ficha, para los lados de su hueco. Se sacan una vez, fuera de la ventana.
    pub(crate) fn orillas(&self, url: &str, grande: bool) -> Option<Pixels> {
        let clave = if grande {
            clave_de_grande(url)
        } else {
            clave_de_fuera(url)
        };
        let mut orillas = self.orillas.borrow_mut();
        match orillas.get(&clave) {
            Some(Orilla::Lista(hecha)) => return hecha.clone(),
            Some(_) => return None,
            None => {}
        }
        let Estado::Lista(imagen) = &self.imagenes.get(&clave)?.estado else {
            return None;
        };
        orillas.insert(clave, Orilla::Falta(imagen.clone()));
        if let Some(despertar) = &self.despertador {
            despertar();
        }
        None
    }

    /// La imagen con esa clave, para pasarla a puntos; de una que está de camino se dice.
    pub(crate) fn foto(&self, clave: &str) -> Foto<'_> {
        let Some(suya) = self.imagenes.get(clave) else {
            return Foto::No;
        };
        suya.dibujada.set(self.vuelta.get());
        match &suya.estado {
            Estado::Lista(imagen) if imagen.error().is_none() => {
                Foto::Lista(Puntos::Imagen(imagen), semilla(clave))
            }
            Estado::Pidiendo => Foto::Espera,
            Estado::Soltada => {
                self.que_se_abra(clave);
                Foto::Soltada(semilla(clave))
            }
            _ => Foto::No,
        }
    }

    /// La de ese número se enseña tal cual, y no solo en puntos.
    pub(crate) fn se_ve_en_color(&self, numero: u64) {
        self.en_color.borrow_mut().insert(numero);
    }

    /// Al dibujar no se puede abrir: que alguien venga a por ella.
    fn que_se_abra(&self, clave: &str) {
        let nueva = self.por_abrir.borrow_mut().insert(clave.to_owned());
        if let Some(despertar) = self.despertador.as_ref().filter(|_| nueva) {
            despertar();
        }
    }

    /// Abre las soltadas que han hecho falta, unas pocas en cada fotograma: treinta de una vez se notarían al rodar, y
    /// mientras tanto se ve su dibujo.
    fn abrir_las_soltadas(&mut self) {
        const DE_UNA_VEZ: usize = 4;
        let esperan = self.por_abrir.get_mut();
        let ahora: Vec<String> = esperan.iter().take(DE_UNA_VEZ).cloned().collect();
        esperan.retain(|clave| !ahora.contains(clave));
        if let Some(despertar) = self.despertador.as_ref().filter(|_| !esperan.is_empty()) {
            despertar();
        }
        for clave in ahora {
            let Some(suya) = self.imagenes.get(&clave) else {
                continue;
            };
            let (Estado::Soltada, Some(archivo)) = (&suya.estado, suya.archivo.clone()) else {
                continue;
            };
            let vista = suya.dibujada.get();
            let (imagen, ocupa) = self.leer(archivo);
            self.poner(clave.clone(), Estado::Lista(imagen), ocupa);
            if let Some(suya) = self.imagenes.get(&clave) {
                suya.dibujada.set(vista);
            }
        }
        self.cerrar_las_de_puntos();
    }

    /// Abre todas las soltadas que se han pedido, para quien no puede esperar al siguiente fotograma.
    pub(crate) fn abrir_las_pedidas(&mut self) {
        while !self.por_abrir.get_mut().is_empty() {
            self.abrir_las_soltadas();
        }
    }

    /// Se sabe algo de ella, aunque sea que no la hay.
    pub(crate) fn conocida(&self, clave: &str) -> bool {
        self.imagenes.contains_key(clave)
    }

    /// Se pidió y no hay nada que enseñar.
    fn perdida(&self, clave: &str) -> bool {
        self.imagenes
            .get(clave)
            .is_some_and(|suya| match &suya.estado {
                Estado::Pidiendo | Estado::Soltada => false,
                Estado::Lista(imagen) => imagen.error().is_some(),
                Estado::Ninguna | Estado::SinRed => true,
            })
    }

    /// La de un vídeo de la Biblioteca; si aún no se tiene, se pide. `sale` es que se puede preguntar por su título: si
    /// la persona no ha dicho que sí, de lo que ya tenía por su cuenta su nombre no sale de este Mac, y se saca un
    /// fotograma suyo.
    pub(crate) fn de_un_video(
        &self,
        clave: &str,
        identidad: &Arc<Identidad>,
        ruta: &Path,
        descarga: Option<&str>,
        sale: bool,
    ) -> Option<&Image> {
        if self.imagenes.contains_key(clave) {
            return self.abierta(clave);
        }
        let mut faltan = self.faltan_suyas.borrow_mut();
        if !faltan.iter().any(|(c, _)| c == clave) {
            let suelta = Suelta {
                identidad: Arc::clone(identidad),
                ruta: ruta.to_owned(),
                descarga: descarga.map(str::to_owned),
                sale,
            };
            faltan.push((clave.to_owned(), suelta));
            if let Some(despertar) = &self.despertador {
                despertar();
            }
        }
        None
    }

    /// La que da una fuente en esa dirección; si aún no se tiene, se pide. Solo se traen las de los sitios que
    /// admite [`fichas::admitida`], y quien la dibuja responde de que se pueda enseñar ahí.
    pub fn de_fuera(&self, url: &str) -> Option<&Image> {
        self.mirar(SourceKind::Tiendas, url, false, true, false)
    }

    /// El icono de un programa que está en el disco. Lo guarda quien lo pide.
    pub(crate) fn de_un_programa(&mut self, png: Vec<u8>) -> Image {
        /// El mayor que lleva un icono de macOS.
        const LADO_DE_ICONO: u32 = 1_024;
        self.cache
            .get_or_insert_with(|| ImageCache::new(Arc::new(|| {})))
            .load_with_limits(png, limites(LADO_DE_ICONO))
    }

    /// La miniatura de una página que ha pegado la persona, sea de la web que sea. No deja rastro en el disco.
    pub fn de_una_pagina(&self, url: &str) -> Option<&Image> {
        self.se_ve_en_color(semilla(&clave_de_fuera(url)));
        self.mirar(SourceKind::Tiendas, url, false, false, true)
    }

    /// La de un vídeo de una página que ha pegado la persona: la suya o, si no la trae o no llega, un fotograma del propio
    /// vídeo. Tampoco deja rastro.
    pub(crate) fn de_un_video_de_pagina(
        &self,
        miniatura: Option<&str>,
        pagina: &str,
    ) -> Option<&Image> {
        if let Some(url) = miniatura {
            let suya = self.de_una_pagina(url);
            if suya.is_some() || !self.perdida(&clave_de_fuera(url)) {
                return suya;
            }
        }
        let clave = clave_de_fotograma(pagina);
        if self.imagenes.contains_key(&clave) {
            return self.de(&clave);
        }
        let mut faltan = self.faltan_de_paginas.borrow_mut();
        if !faltan.iter().any(|(c, _)| *c == clave) {
            faltan.push((clave, pagina.to_owned()));
            if let Some(despertar) = &self.despertador {
                despertar();
            }
        }
        None
    }

    /// Un ejemplo de un modelo, pequeño o `grande`. El de uno de `adultos` no deja rastro en el disco.
    pub fn ejemplo(
        &self,
        kind: SourceKind,
        url: &str,
        grande: bool,
        adultos: bool,
    ) -> Option<&Image> {
        // La grande solo se ve en una ficha: no se guarda.
        self.mirar(kind, url, grande, !adultos && !grande, false)
    }

    fn mirar(
        &self,
        kind: SourceKind,
        url: &str,
        grande: bool,
        guardable: bool,
        abierta: bool,
    ) -> Option<&Image> {
        let clave = if grande {
            clave_de_grande(url)
        } else {
            clave_de_fuera(url)
        };
        if grande && !self.grandes.borrow().contains(&clave) {
            self.grandes.borrow_mut().insert(clave.clone());
        }
        if !self.imagenes.contains_key(&clave) {
            let vez = self.veces.get() + 1;
            self.veces.set(vez);
            let falta = Falta {
                url: url.to_owned(),
                kind,
                grande,
                guardable,
                abierta,
                vez,
            };
            let nueva = self.faltan.borrow_mut().insert(clave, falta).is_none();
            // Al dibujar no se puede pedir: que alguien venga a por ella.
            if let Some(despertar) = self.despertador.as_ref().filter(|_| nueva) {
                despertar();
            }
            return None;
        }
        self.abierta(&clave)
    }

    /// Las que toca traer ahora: las que se acaban de ver, de arriba abajo, hasta llenar el cupo.
    fn por_traer(&mut self) -> Vec<(String, Falta)> {
        let faltan = self.faltan.get_mut();
        let libres = DE_FUERA_A_LA_VEZ.saturating_sub(self.de_camino.len());
        if faltan.is_empty() || libres == 0 && faltan.len() <= EN_ESPERA {
            return Vec::new();
        }
        let mut orden: Vec<(u64, String)> =
            faltan.iter().map(|(c, f)| (f.vez, c.clone())).collect();
        orden.sort_unstable_by_key(|(vez, _)| std::cmp::Reverse(*vez));
        for (_, clave) in orden.drain(EN_ESPERA.min(orden.len())..) {
            faltan.remove(&clave);
        }
        let a_la_vista = orden.len().min(DE_UNA_PANTALLA);
        orden[..a_la_vista].reverse();
        orden.truncate(libres);
        orden
            .into_iter()
            .filter_map(|(_, clave)| Some((clave.clone(), faltan.remove(&clave)?)))
            .collect()
    }

    /// La pone sin esperar a nadie, para las escenas.
    pub(crate) fn poner_de_muestra(&mut self, clave: &str, imagen: Option<&Imagen>) {
        let (estado, ocupa) = match imagen.and_then(comprimir) {
            Some(bytes) => {
                let archivo: Arc<[u8]> = bytes.into();
                let (imagen, ocupa) = self.leer(Arc::clone(&archivo));
                let _ = imagen.wait();
                self.poner(clave.to_owned(), Estado::Lista(imagen), ocupa);
                if let Some(suya) = self.imagenes.get_mut(clave) {
                    suya.archivo = Some(archivo);
                }
                return;
            }
            None => (Estado::Ninguna, 0),
        };
        self.poner(clave.to_owned(), estado, ocupa);
    }

    /// Lo mismo con el ejemplo de un modelo, en pequeño y en grande.
    pub(crate) fn poner_ejemplo_de_muestra(&mut self, url: &str, imagen: &Imagen) {
        for clave in [clave_de_fuera(url), clave_de_grande(url)] {
            self.poner_de_muestra(&clave, Some(imagen));
            let rgba: Vec<u8> = imagen
                .rgb
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|c| [c[0], c[1], c[2], 255])
                .collect();
            let (ancho, alto, suyas) = resumir(imagen.ancho, imagen.alto, &rgba);
            let suyas = Orilla::Lista(Some(Pixels::from_rgba(ancho, alto, suyas)));
            self.orillas.get_mut().insert(clave, suyas);
        }
    }

    /// La marca de carga que usan las escenas para comprobar la ficha sin pedir red.
    pub(crate) fn poner_ejemplo_cargando(&mut self, url: &str) {
        for clave in [clave_de_fuera(url), clave_de_grande(url)] {
            self.poner(clave, Estado::Pidiendo, 0);
        }
    }

    /// Una respuesta fallida de ejemplo: conserva el dibujo y no pone un aviso en la ficha.
    pub(crate) fn poner_ejemplo_fallido(&mut self, url: &str) {
        for clave in [clave_de_fuera(url), clave_de_grande(url)] {
            self.poner(clave, Estado::SinRed, 0);
        }
    }

    /// La imagen y lo que va a ocupar abierta.
    fn leer(&mut self, bytes: impl Into<Arc<[u8]>>) -> (Image, usize) {
        let bytes = bytes.into();
        let [ancho, alto] = medidas(&bytes).unwrap_or([LADO, LADO]);
        // Los mapas reducidos con los que se dibuja añaden un tercio.
        let ocupa = ancho as usize * alto as usize * 4 * 4 / 3;
        let imagen = self
            .cache
            .get_or_insert_with(|| ImageCache::new(Arc::new(|| {})))
            .load_with_limits(bytes, limites(ancho.max(alto)));
        (imagen, ocupa)
    }

    fn poner(&mut self, clave: String, estado: Estado, ocupa: usize) {
        // Se acaba de pedir porque hacía falta: cuenta como dibujada.
        let suya = Suya {
            estado,
            ocupa,
            dibujada: Cell::new(self.vuelta.get()),
            archivo: self.imagenes.get(&clave).and_then(|s| s.archivo.clone()),
        };
        self.ocupan += ocupa;
        if let Some(antes) = self.imagenes.insert(clave, suya) {
            self.ocupan -= antes.ocupa;
        }
    }

    fn quitar(&mut self, clave: &str) {
        if let Some(suya) = self.imagenes.remove(clave) {
            self.ocupan -= suya.ocupa;
        }
    }

    /// Pone la que ha llegado y, si no caben, suelta las que hace más que no se dibujan.
    fn guardar(&mut self, clave: String, estado: Estado, ocupa: usize) {
        self.poner(clave, estado, ocupa);
        if self.ocupan > EN_MEMORIA || self.imagenes.len() > SABIDAS {
            self.soltar();
        }
    }

    /// La que ha llegado, abierta, y su archivo por si se suelta.
    fn guardar_archivo(&mut self, clave: String, bytes: Vec<u8>) {
        let archivo: Arc<[u8]> = bytes.into();
        let (imagen, ocupa) = self.leer(Arc::clone(&archivo));
        self.guardar(clave.clone(), Estado::Lista(imagen), ocupa);
        if let Some(suya) = self.imagenes.get_mut(&clave) {
            suya.archivo = Some(archivo);
        }
        self.cerrar_las_de_puntos();
    }

    /// Si pasan de lo suyo, deja sin abrir las que hace más que no se dibujan. Las que se han enseñado en color se quedan.
    fn cerrar_las_de_puntos(&mut self) {
        let caben = if self.con_muchos {
            EN_PUNTOS / 2
        } else {
            EN_PUNTOS
        };
        if self.ocupan <= caben {
            return;
        }
        let (ahora, en_color) = (self.vuelta.get(), self.en_color.get_mut());
        let mut suyas: Vec<&mut Suya> = self
            .imagenes
            .iter_mut()
            .filter(|(clave, i)| {
                matches!(i.estado, Estado::Lista(_))
                    && i.archivo.is_some()
                    && i.dibujada.get() < ahora
                    && !en_color.contains(&semilla(clave))
            })
            .map(|(_, i)| i)
            .collect();
        suyas.sort_unstable_by_key(|i| i.dibujada.get());
        for i in suyas {
            // Sitio de sobra, para no tener que ordenarlas con cada una que llega.
            if self.ocupan <= caben / 8 * 7 {
                return;
            }
            i.estado = Estado::Soltada;
            self.ocupan -= std::mem::take(&mut i.ocupa);
        }
    }

    /// Deja sin abrir las que no se están viendo. Su dibujo en puntos sigue hecho: al volver a ellas no cambia nada.
    fn soltar_las_que_no_se_ven(&mut self) {
        let ahora = self.vuelta.get();
        // Aguantan esta vez, no para siempre. Las que siguen a la vista no se vuelven a apuntar si nada se recompone.
        let en_color = std::mem::take(self.en_color.get_mut());
        for (clave, i) in &mut self.imagenes {
            let (se_ve, numero) = (i.dibujada.get() >= ahora, semilla(clave));
            if se_ve && en_color.contains(&numero) {
                self.en_color.get_mut().insert(numero);
            }
            let sobra = matches!(i.estado, Estado::Lista(_))
                && i.archivo.is_some()
                && !se_ve
                && !en_color.contains(&numero);
            if sobra {
                i.estado = Estado::Soltada;
                self.ocupan -= std::mem::take(&mut i.ocupa);
            }
        }
    }

    /// De las grandes, suelta las que hace más que no se ven hasta que caben en lo suyo; con la ficha `cerrada`, todas. No
    /// están en el disco: si hacen falta, se vuelven a pedir. Las que están de camino se miran la próxima vez.
    fn soltar_las_grandes(&mut self, cerrada: bool) {
        let grandes = self.grandes.get_mut();
        if grandes.is_empty() {
            return;
        }
        let imagenes = &self.imagenes;
        let mut ocupan: usize = grandes
            .iter()
            .filter_map(|clave| imagenes.get(clave))
            .map(|i| i.ocupa)
            .sum();
        if !cerrada && ocupan <= EN_UNA_FICHA {
            return;
        }
        let ahora = self.vuelta.get();
        let mut sobran: Vec<(u64, usize, String)> = grandes
            .iter()
            .filter_map(|clave| Some((clave, imagenes.get(clave)?)))
            .filter(|(_, i)| !matches!(i.estado, Estado::Pidiendo))
            .filter(|(_, i)| cerrada || i.dibujada.get() < ahora)
            .map(|(clave, i)| (i.dibujada.get(), i.ocupa, clave.clone()))
            .collect();
        sobran.sort_unstable();
        for (_, ocupa, clave) in sobran {
            if !cerrada && ocupan <= EN_UNA_FICHA {
                break;
            }
            ocupan -= ocupa;
            self.quitar(&clave);
        }
        if cerrada {
            self.orillas.get_mut().clear();
            // Las que se iban a pedir ya no hacen falta.
            let (faltan, imagenes) = (self.faltan.get_mut(), &self.imagenes);
            self.grandes.get_mut().retain(|clave| {
                faltan.remove(clave);
                imagenes.contains_key(clave)
            });
        }
    }

    /// Hace sitio de sobra, para no tener que ordenarlas con cada una que llega.
    fn soltar(&mut self) {
        let mut suyas: Vec<(u64, String)> = self
            .imagenes
            .iter()
            // Soltar una que se ve, o que está de camino, la volvería a pedir sin fin.
            .filter(|(_, i)| {
                i.dibujada.get() < self.vuelta.get() && !matches!(i.estado, Estado::Pidiendo)
            })
            .map(|(clave, i)| (i.dibujada.get(), clave.clone()))
            .collect();
        suyas.sort_unstable();
        for (_, clave) in suyas {
            let caben = self.ocupan <= EN_MEMORIA / 8 * 7;
            let pocas = self.imagenes.len() <= SABIDAS / 8 * 7;
            if caben && pocas {
                return;
            }
            // Las que no son imagen no ocupan: si solo falta memoria, no se tocan.
            if !caben && pocas && self.imagenes[&clave].ocupa == 0 {
                continue;
            }
            self.quitar(&clave);
        }
    }
}

/// Ancho y alto que dice la cabecera de un JPEG. Los guardados los ha escrito la app.
fn medidas(jpeg: &[u8]) -> Option<[u32; 2]> {
    let mut resto = jpeg.strip_prefix(&[0xff, 0xd8])?;
    loop {
        let [0xff, marca, a, b, ..] = *resto else {
            return None;
        };
        let largo = usize::from(u16::from_be_bytes([a, b]));
        // El trozo que las lleva, en cualquiera de sus variantes.
        if matches!(marca, 0xc0..=0xcf) && !matches!(marca, 0xc4 | 0xc8 | 0xcc) {
            let [_, alto_1, alto_2, ancho_1, ancho_2, ..] = *resto.get(4..)? else {
                return None;
            };
            let numero = |a, b| u32::from(u16::from_be_bytes([a, b]));
            return Some([numero(ancho_1, ancho_2), numero(alto_1, alto_2)]);
        }
        resto = resto.get(2 + largo..)?;
    }
}

fn clave_de_grande(url: &str) -> String {
    clave(&format!("grande:{url}"), None)
}

/// Con qué nombre se guarda la que da una fuente en esa dirección.
pub(crate) fn clave_de_fuera(url: &str) -> String {
    clave(&format!("web:{url}"), None)
}

/// Y la que se saca del vídeo de una página.
fn clave_de_fotograma(pagina: &str) -> String {
    clave(&format!("fotograma:{pagina}"), None)
}

fn limites(lado: u32) -> ImageLimits {
    ImageLimits::new()
        .with_max_side(lado)
        .with_max_encoded_bytes(8 << 20)
        .with_first_frame_only(true)
}

/// La clave con la que se guarda la de un vídeo de la Biblioteca, y qué obra es.
pub(crate) fn de_la_ficha(f: &crate::biblioteca::Ficha) -> (String, Arc<Identidad>) {
    de_un_archivo(&f.e.ruta, f.e.descarga.as_deref().unwrap_or_default())
}

/// Lo mismo, sin que la Biblioteca lo conozca aún.
pub(crate) fn de_un_archivo(ruta: &Path, descarga: &str) -> (String, Arc<Identidad>) {
    let identidad = identificar(ruta);
    let mut obra = identidad.obra(descarga);
    if obra.starts_with("descarga:") {
        // Sin título que lo distinga, cada archivo de la descarga tiene su imagen.
        obra = format!("{obra}:{}", ruta.display());
    }
    (clave(&obra, identidad.parte), identidad)
}

pub(crate) fn carpeta(s: &State) -> Option<PathBuf> {
    s.entorno.junto_a_ajustes("caratulas")
}

pub(crate) fn archivo(carpeta: &Path, clave: &str) -> PathBuf {
    carpeta.join(format!("{clave}.jpg"))
}

fn comprimir(i: &Imagen) -> Option<Vec<u8>> {
    rune::encode_jpeg_rgb8(i.ancho, i.alto, &i.rgb, CALIDAD).ok()
}

pub(crate) fn escribir(carpeta: Option<&Path>, clave: &str, imagen: &Imagen) -> Option<Vec<u8>> {
    let bytes = comprimir(imagen)?;
    if let Some(carpeta) = carpeta {
        // Si no se puede guardar, se enseña igual y otro día se vuelve a buscar.
        let _ = guardado::guardar(&archivo(carpeta, clave), &bytes);
    }
    Some(bytes)
}

/// Una que ya se está enseñando, para volver a escribirla.
pub(crate) fn otra_vez(imagen: &Image) -> Option<Imagen> {
    let (ancho, alto, rgba) = puntos(imagen)?;
    let rgb = rgba.as_chunks::<4>().0.iter();
    Some(Imagen {
        ancho,
        alto,
        rgb: rgb.flat_map(|[r, g, b, _]| [*r, *g, *b]).collect(),
    })
}

/// Borra las que hace más que no se usan. Las de lo que se puede continuar se quedan: de algunas no hay otra.
pub(crate) fn limpiar(s: &State) {
    let Some(carpeta) = carpeta(s) else { return };
    let vivas: HashSet<PathBuf> = continuar::imagenes(s)
        .iter()
        .map(|clave| archivo(&carpeta, clave))
        .collect();
    s.entorno.lanzar(async move {
        let _ = tokio::task::spawn_blocking(move || barrer(&carpeta, &vivas, EN_DISCO)).await;
    });
}

pub(crate) fn barrer(carpeta: &Path, vivas: &HashSet<PathBuf>, tope: u64) {
    let mut archivos: Vec<_> = std::fs::read_dir(carpeta)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let datos = e.metadata().ok()?;
            Some((datos.modified().ok()?, datos.len(), e.path()))
        })
        .collect();
    archivos.sort_by_key(|(cuando, _, ruta)| std::cmp::Reverse((vivas.contains(ruta), *cuando)));
    let mut ocupan = 0;
    for (_, suyo, ruta) in archivos {
        ocupan += suyo;
        if ocupan > tope {
            let _ = std::fs::remove_file(ruta);
        }
    }
}

/// Lee una guardada y, si se `apunta`, le pone la fecha de hoy: se borran las que hace más que no se usan. En privado no,
/// que la fecha diría qué se ha visto.
pub(crate) fn leer_guardada(ruta: &Path, apunta: bool) -> Option<Vec<u8>> {
    let bytes = std::fs::read(ruta).ok()?;
    // Si no se puede apuntar, solo se borrará antes.
    if apunta && let Ok(suyo) = std::fs::File::options().write(true).open(ruta) {
        let _ = suyo.set_modified(std::time::SystemTime::now());
    }
    Some(bytes)
}

/// Borra la imagen de lo que ya no se recuerda.
pub(crate) fn olvidar(s: &mut State, claves: Vec<String>) {
    for clave in &claves {
        s.caratulas.quitar(clave);
    }
    let mut suyos = crate::estampas::archivos_de(s, &claves);
    if let Some(carpeta) = carpeta(s) {
        suyos.extend(claves.iter().map(|clave| archivo(&carpeta, clave)));
    }
    let buzon = s.entorno.buzon();
    s.entorno.en_fila(move || {
        crate::runtime::olvidar_archivos(&buzon, suyos, |causa| {
            tf!("No se ha podido borrar la imagen de lo que has quitado: {causa}")
        });
    });
}

/// Le pone portada a esa y a otras sesenta que se han visto después: unos cien megas abiertas.
#[cfg(test)]
pub(crate) fn llenar_de_muestra(s: &mut State, suya: &crate::biblioteca::Ficha) {
    let (ancho, alto) = (720, 450);
    let rgb = (0..ancho * alto * 3)
        .map(|n| (n / 97 % 251) as u8)
        .collect();
    let jpeg = comprimir(&Imagen { ancho, alto, rgb }).expect("jpeg");
    s.caratulas
        .guardar_archivo(de_la_ficha(suya).0, jpeg.clone());
    for i in 0..60 {
        s.caratulas.otra_vuelta();
        s.caratulas
            .guardar_archivo(format!("de muestra {i}"), jpeg.clone());
    }
}

/// Tiene portada y está cerrada.
#[cfg(test)]
pub(crate) fn cerrada(s: &State, suya: &crate::biblioteca::Ficha) -> bool {
    let hay = s.caratulas.imagenes.get(&de_la_ficha(suya).0);
    hay.is_some_and(|i| matches!(i.estado, Estado::Soltada))
}

/// Se queda con las imágenes que se están viendo.
pub(crate) fn aligerar(s: &mut State) {
    s.caratulas.soltar_las_que_no_se_ven();
}

/// Una imagen en muy pocos puntos: cada uno, la media de lo que tapa, mirando solo algunos.
fn resumir(ancho: u32, alto: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
    const A: u32 = 24;
    const MIRA: u32 = 6;
    let (w, h) = (ancho.min(A), alto.min(A));
    let mut sale = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut suma = [0_u32; 3];
            for k in 0..MIRA * MIRA {
                let en = |i: u32, n: u32, total: u32, sub: u32| {
                    ((u64::from(i * MIRA + sub) * u64::from(total)) / u64::from(n * MIRA)) as usize
                };
                let i = (en(y, h, alto, k / MIRA) * ancho as usize + en(x, w, ancho, k % MIRA)) * 4;
                for (s, c) in suma.iter_mut().zip(rgba.get(i..i + 3).unwrap_or(&[0; 3])) {
                    *s += u32::from(*c);
                }
            }
            sale.extend(suma.map(|s| (s / (MIRA * MIRA)) as u8));
            sale.push(255);
        }
    }
    (w, h, sale)
}

/// Saca los colores que han hecho falta al dibujar.
pub(crate) fn pedir_orillas(s: &mut State) {
    let orillas = s.caratulas.orillas.get_mut();
    if !orillas.values().any(|o| matches!(o, Orilla::Falta(_))) {
        return;
    }
    let mut faltan = Vec::new();
    for (clave, orilla) in orillas {
        if let Orilla::Falta(imagen) = orilla {
            faltan.push((clave.clone(), imagen.clone()));
            *orilla = Orilla::Haciendose;
        }
    }
    let buzon = s.entorno.buzon();
    s.entorno.runtime.spawn_blocking(move || {
        for (clave, imagen) in faltan {
            let hecha = puntos(&imagen).map(|(ancho, alto, rgba)| resumir(ancho, alto, &rgba));
            buzon.enviar(Evento::Orillas(clave, hecha));
        }
    });
}

/// Han llegado. Si la ficha ya se ha cerrado, no hacen falta.
pub(crate) fn recibir_orillas(s: &mut State, clave: String, hecha: Option<(u32, u32, Vec<u8>)>) {
    if let Some(suya) = s.caratulas.orillas.get_mut().get_mut(&clave) {
        *suya = Orilla::Lista(hecha.map(|(w, h, rgba)| Pixels::from_rgba(w, h, rgba)));
    }
}

/// Las imágenes grandes duran lo que la ficha en la que se ven, y con ella delante no pasan de lo suyo.
pub(crate) fn soltar_las_de_la_ficha(s: &mut State) {
    let cerrada = s.abierto.is_none() && s.explorar.ficha.is_none();
    s.caratulas.soltar_las_grandes(cerrada);
}

/// Ha vuelto la red, o ya se puede preguntar: se intenta otra vez lo que no se pudo.
pub(crate) fn volver_a_intentar(s: &mut State) {
    s.caratulas
        .imagenes
        .retain(|_, i| !matches!(i.estado, Estado::SinRed));
}

/// Guarda el fotograma que se está viendo como imagen de su obra. Con `esperar`, no vuelve hasta que está
/// en el disco: la app se cierra.
pub(crate) fn guardar_fotograma(
    s: &State,
    clave: String,
    cuadro: Cuadro,
    proporcion: Option<f64>,
    esperar: bool,
) {
    let (carpeta, buzon) = (carpeta(s), s.entorno.buzon());
    let guardar = move || {
        let imagen = cuadro.reducir(proporcion, ANCHO, ALTO)?;
        // Un fundido en negro no recuerda a nada: vale más la que hubiera.
        (!imagen.oscura())
            .then(|| escribir(carpeta.as_deref(), &clave, &imagen))?
            .map(|bytes| buzon.enviar(Evento::Caratula(clave, Ok(bytes))))
    };
    if esperar {
        guardar();
    } else {
        s.entorno.en_fila(move || {
            guardar();
        });
    }
}

/// Lo que hace falta para buscar una imagen.
struct Encargo {
    clave: String,
    de: Origen,
}

/// De dónde sale.
enum Origen {
    /// De algo que se ve.
    Obra {
        buscada: Option<Buscada>,
        /// Tiene ficha y ahora no se puede preguntar: más adelante puede que sí.
        aplazada: bool,
        /// De dónde sacar un fotograma, y en qué segundo si se sabe.
        propio: Option<(Sitio, Option<f64>)>,
    },
    /// De la dirección que da una fuente.
    DeFuera(Falta),
    /// Un fotograma del vídeo de esa página.
    DePagina(String),
    /// La que tiene un servidor de casa. No se le pide a nadie más.
    DeServidor(PathBuf),
}

/// Qué ficha tendría su carátula. Lo de adultos no se le pregunta a nadie.
fn buscada(t: &Tarjeta, identidad: Option<&Identidad>) -> Option<Buscada> {
    if t.adulta {
        return None;
    }
    if t.obra.starts_with("serie:") {
        let numero = match identidad.and_then(|i| i.parte).or_else(|| t.parte()) {
            Some(Numero::Episodios {
                temporada, desde, ..
            }) => Some((temporada, desde)),
            _ => None,
        };
        return Some(Buscada::Episodio {
            nombres: vec![t.titulo.clone()],
            numero,
        });
    }
    if t.de_audio {
        let (autor, titulo) = t.titulo.split_once(" - ")?;
        return Some(Buscada::Libro {
            titulo: titulo.trim().to_owned(),
            autor: autor.trim().to_owned(),
        });
    }
    let (llano, año) = t.obra.strip_prefix("cine:")?.rsplit_once(':')?;
    Some(Buscada::Pelicula {
        titulo: llano.to_owned(),
        año: año.parse().ok()?,
    })
}

/// La que da una fuente en esa dirección, para pasarla a puntos. Si falta y se puede traer, se pide y se espera.
pub(crate) fn foto_de_fuera<'a>(s: &'a State, url: &str) -> Foto<'a> {
    let _ = s.caratulas.de_fuera(url);
    let clave = clave_de_fuera(url);
    let vendra = s.estampas.espera() && se_pregunta(s) && !s.sin_red;
    if vendra && !s.caratulas.conocida(&clave) {
        return Foto::Espera;
    }
    s.caratulas.foto(&clave)
}

/// La imagen grande de una ficha, si ya ha llegado.
pub(crate) fn ejemplo_grande<'a>(s: &'a State, url: &str) -> Option<&'a Image> {
    s.caratulas.de(&clave_de_grande(url))
}

/// Se ha pedido esa imagen y no ha llegado, o no se puede enseñar.
pub(crate) fn ejemplo_perdido(s: &State, url: &str) -> bool {
    s.caratulas.perdida(&clave_de_grande(url))
}

/// Los píxeles de esa imagen, para verla en el visor sin pedirla otra vez.
pub(crate) fn pixeles_de_ejemplo(s: &State, url: &str) -> Option<(u32, u32, Vec<u8>)> {
    ejemplo_grande(s, url)?.pixels().to_rgba()
}

/// ¿Se piden imágenes a Internet? Van por la red elegida y, con la búsqueda privada, por Tor.
pub fn se_pregunta(s: &State) -> bool {
    s.preferencias.caratulas
}

/// Busca las imágenes de las tarjetas que se están viendo y aún no la tienen.
pub(crate) fn pedir(s: &mut State) {
    let fichas = se_pregunta(s) && !s.sin_red;
    let dibujadas = continuar::dibujadas(s);
    let encargos: Vec<Encargo> = continuar::a_la_vista(s)
        .into_iter()
        .enumerate()
        .filter(|(i, _)| dibujadas.contains(i))
        .filter(|(_, t)| !s.caratulas.imagenes.contains_key(&t.imagen))
        .map(|(_, t)| {
            if let Some(x) = t.sitio.as_ref().filter(|x| es_de_servidor(&x.ruta)) {
                return Encargo {
                    clave: t.imagen.clone(),
                    de: Origen::DeServidor(x.ruta.clone()),
                };
            }
            let identidad = t.sitio.as_ref().map(|x| identificar(&x.ruta));
            let segundo = match t.que {
                continuar::Que::AMedias { segundo, .. } => Some(segundo),
                _ => None,
            };
            let buscada = buscada(t, identidad.as_deref());
            Encargo {
                clave: t.imagen.clone(),
                de: Origen::Obra {
                    aplazada: buscada.is_some() && !fichas,
                    buscada: buscada.filter(|_| fichas),
                    propio: t
                        .sitio
                        .clone()
                        .filter(|_| t.como == Como::Lista)
                        .map(|sitio| (sitio, segundo)),
                },
            }
        })
        .collect();
    encargar(s, encargos);
}

/// Qué ficha tendría un vídeo de la Biblioteca.
fn buscada_de(i: &Identidad) -> Option<Buscada> {
    if i.es_adulta() {
        return None;
    }
    let obra = i.obra("");
    if obra.starts_with("serie:") {
        let numero = match i.parte {
            Some(Numero::Episodios {
                temporada, desde, ..
            }) => Some((temporada, desde)),
            _ => None,
        };
        return Some(Buscada::Episodio {
            nombres: vec![i.titulo.clone()],
            numero,
        });
    }
    let (llano, año) = obra.strip_prefix("cine:")?.rsplit_once(':')?;
    Some(Buscada::Pelicula {
        titulo: llano.to_owned(),
        año: año.parse().ok()?,
    })
}

/// Pide las de la Biblioteca que han hecho falta al dibujar, primero la última: es la que se está viendo. Al
/// bajar deprisa, las que ya han pasado no se piden; si se vuelve a ellas, faltarán otra vez.
pub(crate) fn pedir_de_la_biblioteca(s: &mut State) {
    /// Las que se piden de una vez.
    const TANDA: usize = 12;
    let mut faltan = s.caratulas.faltan_suyas.take();
    if faltan.is_empty() {
        return;
    }
    let pidiendo = s
        .caratulas
        .imagenes
        .values()
        .filter(|i| matches!(i.estado, Estado::Pidiendo))
        .count();
    let caben = TANDA.saturating_sub(pidiendo);
    let fichas = se_pregunta(s) && !s.sin_red;
    faltan.reverse();
    let encargos = faltan
        .into_iter()
        .take(caben)
        .map(|(clave, v)| {
            if es_de_servidor(&v.ruta) {
                return Encargo {
                    clave,
                    de: Origen::DeServidor(v.ruta),
                };
            }
            let buscada = buscada_de(&v.identidad).filter(|_| v.sale);
            // Lo que no es de ninguna descarga se sirve como al verlo.
            let suyo = || format!("{}{}", crate::reproduccion::SUYO, v.ruta.display());
            let sitio = Sitio {
                id: v.descarga.unwrap_or_else(suyo),
                ruta: v.ruta,
                indice: 0,
            };
            let propio = Some((sitio, None));
            Encargo {
                clave,
                de: Origen::Obra {
                    aplazada: buscada.is_some() && !fichas,
                    buscada: buscada.filter(|_| fichas),
                    propio,
                },
            }
        })
        .collect();
    encargar(s, encargos);
}

/// Pide las de las fuentes que han hecho falta al dibujar. Si ahora no se puede preguntar no se apunta nada: cuando
/// se pueda, al dibujarlas se vuelven a pedir.
pub(crate) fn pedir_de_fuera(s: &mut State) {
    s.caratulas.con_muchos = s.biblioteca.fichas.len() >= MUCHOS_TITULOS;
    s.caratulas.abrir_las_soltadas();
    if !se_pregunta(s) || s.sin_red {
        s.caratulas.faltan.get_mut().clear();
        return;
    }
    let encargos: Vec<Encargo> = s
        .caratulas
        .por_traer()
        .into_iter()
        .map(|(clave, falta)| Encargo {
            clave,
            de: Origen::DeFuera(falta),
        })
        .collect();
    let suyas = encargos.iter().map(|e| e.clave.clone());
    s.caratulas.de_camino.extend(suyas);
    encargar(s, encargos);
}

/// Pide un fotograma del vídeo de la página abierta, si no trae imagen. Mientras no se pueda sacar se queda apuntado, y
/// dibujarlo otra vez no despierta a nadie: quitarlo de la lista haría pedirlo en cada fotograma. Con la búsqueda privada
/// no se saca: lo trae `yt-dlp`, que no va por Tor.
pub(crate) fn pedir_de_paginas(s: &mut State) {
    if s.caratulas.faltan_de_paginas.get_mut().is_empty() {
        return;
    }
    // De la que ya no se está mirando no se saca nada, aunque al cabo se pueda.
    let abierta = s.pagina.as_ref();
    let abierta = abierta.map(|p| clave_de_fotograma(&crate::paginas::con_lo_sabido(s, &p.url)));
    let faltan = s.caratulas.faltan_de_paginas.get_mut();
    faltan.retain(|(clave, _)| Some(clave) == abierta.as_ref());
    if faltan.is_empty() || !se_pregunta(s) || s.sin_red || s.preferencias.privada {
        return;
    }
    let listo = s.entorno.motores().videos().is_some_and(|v| v.listo());
    if !listo || crate::reproduccion::lanzador_de_muestra(s).is_none() {
        return;
    }
    let faltan = s.caratulas.faltan_de_paginas.take();
    let encargos = faltan.into_iter().map(|(clave, pagina)| Encargo {
        clave,
        de: Origen::DePagina(pagina),
    });
    encargar(s, encargos.collect());
}

fn encargar(s: &mut State, encargos: Vec<Encargo>) {
    if encargos.is_empty() {
        return;
    }
    let lanzador = crate::reproduccion::lanzador_de_muestra(s);
    for encargo in encargos {
        s.caratulas
            .poner(encargo.clave.clone(), Estado::Pidiendo, 0);
        let (infra, motores, buzon) = (s.entorno.infra(), s.entorno.motores(), s.entorno.buzon());
        let (carpeta, lanzador) = (carpeta(s), lanzador.clone());
        let privada = s.preferencias.privada;
        s.entorno.lanzar(async move {
            let clave = encargo.clave.clone();
            let hallada = conseguir(encargo, carpeta, privada, lanzador, &infra, &motores).await;
            buzon.enviar(Evento::Caratula(clave, hallada));
        });
    }
}

async fn conseguir(
    encargo: Encargo,
    carpeta: Option<PathBuf>,
    privada: bool,
    lanzador: Option<Lanzador>,
    infra: &InfraRed,
    motores: &undaload_engines::manager::EngineManager,
) -> Result<Vec<u8>, Sin> {
    /// De una en una: no se recorre el catálogo de nadie ni se arrancan reproductores a la vez.
    static TURNO: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let clave = encargo.clave;
    let guardable = match &encargo.de {
        Origen::DeFuera(falta) => falta.guardable,
        Origen::DePagina(_) => false,
        Origen::Obra { .. } | Origen::DeServidor(_) => true,
    };
    let carpeta = carpeta.filter(|_| guardable);
    if let Some(carpeta) = &carpeta {
        let ruta = archivo(carpeta, &clave);
        if let Ok(Some(bytes)) =
            tokio::task::spawn_blocking(move || leer_guardada(&ruta, deja_rastro(privada))).await
        {
            return Ok(bytes);
        }
    }
    let imagen = match encargo.de {
        Origen::DeFuera(falta) => de_fuera(&falta, infra).await?,
        Origen::DePagina(pagina) => {
            let _turno = TURNO.lock().await;
            let lanzador = lanzador.ok_or(Sin::Ninguna)?;
            // Va por `yt-dlp`, sin Tor: al encender la búsqueda privada se deja, y las que esperan turno no empiezan.
            let sacar = fotograma_de_pagina(motores, lanzador, &pagina);
            let suyo = motores.cierre().mientras(sacar).await.flatten();
            suyo.ok_or(Sin::Ninguna)?
        }
        Origen::DeServidor(ruta) => {
            // Con el servidor apagado, más tarde se vuelve a probar.
            let bytes = motores.imagen_de_servidor(&ruta).await;
            let bytes = bytes.map_err(|_| Sin::Red)?;
            let imagen = tokio::task::spawn_blocking(move || reducir(&bytes, LADO)).await;
            imagen.ok().flatten().ok_or(Sin::Ninguna)?
        }
        Origen::Obra {
            buscada,
            aplazada,
            propio,
        } => {
            let _turno = TURNO.lock().await;
            let mut motivo = if aplazada { Sin::Red } else { Sin::Ninguna };
            let mut hallada = None;
            if let Some(que) = buscada {
                match de_una_ficha(que, infra).await {
                    Ok(imagen) => hallada = Some(imagen),
                    Err(e) => motivo = e,
                }
            }
            if hallada.is_none()
                && let (Some((sitio, segundo)), Some(lanzador)) = (propio, lanzador)
            {
                hallada = fotograma(motores, lanzador, &sitio, segundo).await;
            }
            hallada.ok_or(motivo)?
        }
    };
    let carpeta = carpeta.filter(|_| deja_rastro(privada));
    tokio::task::spawn_blocking(move || escribir(carpeta.as_deref(), &clave, &imagen))
        .await
        .ok()
        .flatten()
        .ok_or(Sin::Ninguna)
}

/// ¿Se guarda? En privado, nada: lo traído de Internet contaría qué se ha buscado, y un fotograma propio, qué se ha visto.
fn deja_rastro(privada: bool) -> bool {
    !privada
}

async fn de_fuera(falta: &Falta, infra: &InfraRed) -> Result<Imagen, Sin> {
    let red = infra.transporte_de_fichas(falta.kind).ok_or(Sin::Red)?;
    let bytes = if falta.abierta {
        fichas::traer_publica(red.as_ref(), &falta.url).await?
    } else {
        fichas::traer(red.as_ref(), &falta.url).await?
    };
    let lado = if falta.grande { LADO_GRANDE } else { LADO };
    tokio::task::spawn_blocking(move || reducir(&bytes, lado))
        .await
        .ok()
        .flatten()
        .ok_or(Sin::Ninguna)
}

async fn de_una_ficha(mut que: Buscada, infra: &InfraRed) -> Result<Imagen, Sin> {
    let red = infra
        .transporte_de_fichas(SourceKind::OpenLibrary)
        .ok_or(Sin::Red)?;
    let mut hallada = fichas::buscar(red.as_ref(), &que).await;
    // La ficha puede estar con su nombre original.
    if hallada == Err(Sin::Ninguna)
        && let Buscada::Episodio { nombres, .. } = &mut que
        && let Some(nombre) = nombres.first().cloned()
    {
        *nombres = otros_nombres(&nombre, infra).await.0;
        if !nombres.is_empty() {
            hallada = fichas::buscar(red.as_ref(), &que).await;
        }
    }
    let bytes = hallada?;
    tokio::task::spawn_blocking(move || componer(&bytes))
        .await
        .ok()
        .flatten()
        .ok_or(Sin::Ninguna)
}

/// Un fotograma del propio archivo, con un reproductor aparte que no suena.
async fn fotograma(
    motores: &undaload_engines::manager::EngineManager,
    lanzador: Lanzador,
    sitio: &Sitio,
    segundo: Option<f64>,
) -> Option<Imagen> {
    let emision = if sitio.ruta.is_absolute() {
        motores.emitir_hecho(&sitio.id, &sitio.ruta).await.ok()?
    } else {
        motores.emitir(&sitio.id, sitio.indice).await.ok()?
    };
    de_una_emision(&emision, lanzador, segundo, false).await
}

/// Uno del vídeo de una página, sin bajarlo entero: se pide como al verlo, y al soltarlo se deja de traer.
async fn fotograma_de_pagina(
    motores: &undaload_engines::manager::EngineManager,
    lanzador: Lanzador,
    pagina: &str,
) -> Option<Imagen> {
    /// Lo que se espera a que la página diga dónde está.
    const PLAZO: Duration = Duration::from_secs(30);
    let traida = tokio::time::timeout(PLAZO, motores.ver_publicacion(pagina))
        .await
        .ok()?
        .ok()?;
    de_una_emision(&traida.emision, lanzador, None, traida.enlinea.es_lista()).await
}

async fn de_una_emision(
    emision: &undaload_engines::emision::Emision,
    lanzador: Lanzador,
    segundo: Option<f64>,
    lista: bool,
) -> Option<Imagen> {
    let (envio, mut sucesos) = tokio::sync::mpsc::unbounded_channel();
    let puerto = emision.puerto();
    let reproductor = Reproductor::arrancar(
        &lanzador,
        puerto,
        move |suceso| {
            let _ = envio.send(suceso);
        },
        None,
    )
    .ok()?;
    let sacar = async {
        let (mut proporcion, mut colocado) = (None, segundo.is_some());
        while let Some(suceso) = sucesos.recv().await {
            match suceso {
                Suceso::Listo => {
                    reproductor.ordenar(Orden::Tamano {
                        ancho: ANCHO,
                        alto: ALTO,
                    });
                    reproductor.ordenar(Orden::Abrir {
                        url: emision.url().to_owned(),
                        desde: segundo.unwrap_or_default(),
                        volumen: 0.0,
                        pausa: true,
                        lista,
                        de_audio: false,
                    });
                }
                Suceso::Duracion(dura) if !colocado => {
                    colocado = true;
                    reproductor.ordenar(Orden::Ir {
                        segundo: dura * AL_PRINCIPIO,
                        exacto: false,
                    });
                }
                Suceso::Proporcion(p) => proporcion = Some(p),
                Suceso::Cuadro(_) => {
                    // El primero puede ser el de antes de saltar, o un fundido: se espera a uno que valga.
                    let imagen = reproductor
                        .cuadro()
                        .and_then(|c| c.reducir(proporcion, ANCHO, ALTO));
                    if let Some(imagen) = imagen.filter(|i| colocado && !i.oscura()) {
                        return Some(imagen);
                    }
                }
                Suceso::Fallo(_) | Suceso::Muerto => return None,
                _ => {}
            }
        }
        None
    };
    tokio::time::timeout(PLAZO_FOTOGRAMA, sacar)
        .await
        .ok()
        .flatten()
}

/// Abre con límites lo que ha llegado de Internet o se guardó otro día: ancho, alto y puntos.
pub(crate) fn abrir(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    /// Los carteles grandes rondan los 3.000 puntos de alto.
    const ORIGINAL: u32 = 4096;
    let cache = ImageCache::new(Arc::new(|| {}));
    puntos(&cache.load_with_limits(bytes.to_vec(), limites(ORIGINAL).with_mips(false)))
}

fn puntos(imagen: &Image) -> Option<(u32, u32, Vec<u8>)> {
    imagen.wait().ok()?;
    let (ancho, alto, rgba) = imagen.pixels().to_rgba()?;
    (ancho >= 32 && alto >= 32).then_some((ancho, alto, rgba))
}

/// La que da una fuente, con su forma: se enseña en sitios distintos y cada uno la recorta. Los autores de
/// modelos suben cuadrículas enormes: esas se abren ya encogidas.
fn reducir(bytes: &[u8], mayor: u32) -> Option<Imagen> {
    let limites = ImageLimits::new()
        .with_max_source_side(8_192)
        .with_max_encoded_bytes(16 << 20)
        .with_first_frame_only(true)
        .with_mips(false);
    let cache = ImageCache::new(Arc::new(|| {}));
    let (ancho, alto, rgba) =
        puntos(&cache.load_scaled_with_limits(bytes.to_vec(), mayor as f32, 1.0, limites))?;
    let origen = Lamina {
        ancho: ancho as usize,
        alto: alto as usize,
        rgba: &rgba,
    };
    let escala = (f64::from(mayor) / f64::from(ancho.max(alto))).min(1.0);
    let lado = |suyo: u32| ((f64::from(suyo) * escala).round() as u32).max(1);
    let (w, h) = (lado(ancho), lado(alto));
    let forma = f64::from(ancho) / f64::from(alto);
    Some(Imagen {
        ancho: w,
        alto: h,
        rgb: origen.llenar(w as usize, h as usize, forma),
    })
}

/// Deja una carátula con la forma de la tarjeta. Una apaisada la llena; un cartel va entero en el centro,
/// sobre sí mismo ampliado y borroso.
fn componer(bytes: &[u8]) -> Option<Imagen> {
    let (ancho, alto, rgba) = abrir(bytes)?;
    let origen = Lamina {
        ancho: ancho as usize,
        alto: alto as usize,
        rgba: &rgba,
    };
    let (w, h) = (ANCHO as usize, ALTO as usize);
    let forma = w as f64 / h as f64;
    let suya = f64::from(ancho) / f64::from(alto);
    if suya >= 1.25 {
        return Some(imagen_de(origen.llenar(w, h, forma)));
    }
    // Reducido a un puñado de puntos y vuelto a ampliar: un desenfoque que no cuesta nada.
    let (bw, bh) = (16, 9);
    let mancha = origen.llenar(bw, bh, forma);
    let mut rgb = ampliar(&mancha, bw, bh, w, h);
    for p in &mut rgb {
        *p = (u16::from(*p) * 5 / 9) as u8;
    }
    let ancho_cartel = ((h as f64 * suya) as usize).clamp(1, w);
    let cartel = origen.llenar(ancho_cartel, h, suya);
    let margen = (w - ancho_cartel) / 2;
    for fila in 0..h {
        let hasta = (fila * w + margen) * 3;
        let desde = fila * ancho_cartel * 3;
        rgb[hasta..hasta + ancho_cartel * 3]
            .copy_from_slice(&cartel[desde..desde + ancho_cartel * 3]);
    }
    Some(imagen_de(rgb))
}

fn imagen_de(rgb: Vec<u8>) -> Imagen {
    Imagen {
        ancho: ANCHO,
        alto: ALTO,
        rgb,
    }
}

/// Una imagen abierta, con su opacidad.
struct Lamina<'a> {
    ancho: usize,
    alto: usize,
    rgba: &'a [u8],
}

impl Lamina<'_> {
    /// Reducida a `w` por `h`, recortando por el centro lo que sobre de esa forma. Lo transparente se pone
    /// sobre negro.
    fn llenar(&self, w: usize, h: usize, forma: f64) -> Vec<u8> {
        let (sw, sh) = (self.ancho as f64, self.alto as f64);
        let (cw, ch) = if sw / sh > forma {
            (sh * forma, sh)
        } else {
            (sw, sw / forma)
        };
        let (x0, y0) = ((sw - cw) / 2.0, (sh - ch) / 2.0);
        // Se promedia todo lo que cae en cada punto: con saltos, las letras de un cartel se rompen.
        let tramo = |i: usize, n: usize, inicio: f64, largo: f64, tope: usize| {
            let a = (inicio + i as f64 * largo / n as f64) as usize;
            let b = (inicio + (i + 1) as f64 * largo / n as f64).ceil() as usize;
            a.min(tope - 1)..b.clamp(a.min(tope - 1) + 1, tope)
        };
        let mut rgb = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            let filas = tramo(y, h, y0, ch, self.alto);
            for x in 0..w {
                let columnas = tramo(x, w, x0, cw, self.ancho);
                let mut suma = [0_u64; 3];
                for fila in filas.clone() {
                    let inicio = (fila * self.ancho + columnas.start) * 4;
                    let fin = (fila * self.ancho + columnas.end) * 4;
                    for p in self.rgba[inicio..fin].as_chunks::<4>().0 {
                        for (s, c) in suma.iter_mut().zip(p) {
                            *s += u64::from(*c) * u64::from(p[3]);
                        }
                    }
                }
                let puntos = (filas.len() * columnas.len()) as u64 * 255;
                rgb.extend(suma.map(|s| (s / puntos) as u8));
            }
        }
        rgb
    }
}

/// Amplía suavizando entre puntos vecinos.
fn ampliar(rgb: &[u8], w: usize, h: usize, aw: usize, ah: usize) -> Vec<u8> {
    let ejes = |i: usize, n: usize, tope: usize| {
        let p = ((i as f32 + 0.5) * tope as f32 / n as f32 - 0.5).clamp(0.0, (tope - 1) as f32);
        let a = p as usize;
        (a, (a + 1).min(tope - 1), p - a as f32)
    };
    let mut fuera = Vec::with_capacity(aw * ah * 3);
    for y in 0..ah {
        let (y0, y1, ty) = ejes(y, ah, h);
        for x in 0..aw {
            let (x0, x1, tx) = ejes(x, aw, w);
            for c in 0..3 {
                let en = |x: usize, y: usize| f32::from(rgb[(y * w + x) * 3 + c]);
                let arriba = en(x0, y0) * (1.0 - tx) + en(x1, y0) * tx;
                let abajo = en(x0, y1) * (1.0 - tx) + en(x1, y1) * tx;
                fuera.push((arriba * (1.0 - ty) + abajo * ty) as u8);
            }
        }
    }
    fuera
}

/// Ha llegado una imagen, o se sabe que no la hay.
pub(crate) fn recibir(s: &mut State, clave: String, imagen: Result<Vec<u8>, Sin>) {
    s.caratulas.de_camino.remove(&clave);
    match imagen {
        Ok(bytes) => s.caratulas.guardar_archivo(clave, bytes),
        Err(Sin::Ninguna) => s.caratulas.guardar(clave, Estado::Ninguna, 0),
        Err(Sin::Red | Sin::Espera) => s.caratulas.guardar(clave, Estado::SinRed, 0),
    }
    s.caratulas.llegadas += 1;
    if s.caratulas.llegadas.is_multiple_of(ENTRE_LIMPIEZAS) {
        limpiar(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(ancho: u32, alto: u32, color: [u8; 4]) -> Vec<u8> {
        let rgba = color.repeat((ancho * alto) as usize);
        rune::encode_png_rgba8(ancho, alto, &rgba).expect("png")
    }

    fn punto(i: &Imagen, x: u32, y: u32) -> [u8; 3] {
        let p = ((y * i.ancho + x) * 3) as usize;
        [i.rgb[p], i.rgb[p + 1], i.rgb[p + 2]]
    }

    #[test]
    fn una_apaisada_llena_la_tarjeta_y_un_cartel_va_entero_sobre_si_mismo() {
        let ancha = componer(&png(640, 360, [200, 40, 40, 255])).expect("imagen");
        assert_eq!((ancha.ancho, ancha.alto), (ANCHO, ALTO));
        assert_eq!(punto(&ancha, 0, 0), [200, 40, 40]);

        let cartel = componer(&png(200, 300, [180, 90, 0, 255])).expect("imagen");
        assert_eq!(punto(&cartel, ANCHO / 2, ALTO / 2), [180, 90, 0]);
        let borde = punto(&cartel, 2, ALTO / 2);
        assert!(borde[0] < 120 && borde[0] > 60, "más apagado: {borde:?}");
    }

    #[test]
    fn lo_que_no_es_una_imagen_o_es_enorme_no_vale() {
        assert!(componer(b"<html>no</html>").is_none());
        assert!(
            componer(&png(8, 8, [1, 2, 3, 255])).is_none(),
            "un punto espía"
        );
        let bomba = png(5_000, 40, [0, 0, 0, 255]);
        assert!(componer(&bomba).is_none());
    }

    #[test]
    fn el_nombre_del_archivo_no_dice_de_que_es() {
        let uno = clave("serie:silo", None);
        assert_eq!(uno.len(), 32);
        assert!(uno.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(
            uno,
            clave("serie:silo", Some(Numero::Absoluto { desde: 1, hasta: 1 }))
        );
    }

    const JUEGO: &str = "https://img.itch.zone/a.png";

    /// Lo que ocupa una de 720 × 450.
    const UNA: usize = 720 * 450 * 4 * 4 / 3;

    /// Llega una que ocupa eso. Se abre siempre la misma, para no abrir diez mil.
    fn llega(c: &mut Caratulas, clave: String) {
        let imagen = c.de("molde").cloned().unwrap_or_else(|| {
            let (ancho, alto) = (720, 450);
            let rgb = vec![200; (ancho * alto * 3) as usize];
            let jpeg = comprimir(&Imagen { ancho, alto, rgb }).expect("jpeg");
            let (imagen, ocupa) = c.leer(jpeg);
            assert_eq!(ocupa, UNA);
            c.guardar("molde".to_owned(), Estado::Lista(imagen.clone()), 0);
            imagen
        });
        c.guardar(clave, Estado::Lista(imagen), UNA);
    }

    fn web(i: usize) -> String {
        format!("https://img.itch.zone/{i}.png")
    }

    /// Diez mil vistas de treinta en treinta: ni pasa de su peso ni vuelve a pedir lo que se ve.
    #[test]
    fn con_diez_mil_no_pasa_de_su_peso_ni_pide_dos_veces_lo_que_se_ve() {
        const A_LA_VEZ: usize = 30;
        let mut c = Caratulas::default();
        let mut pedidas = 0;
        for pagina in 0..10_000 / A_LA_VEZ {
            let suyas: Vec<String> = (0..A_LA_VEZ).map(|i| web(pagina * A_LA_VEZ + i)).collect();
            // Se compone, llegan y se vuelve a componer con ellas.
            c.otra_vuelta();
            assert!(suyas.iter().all(|u| c.de_fuera(u).is_none()));
            let faltan = c.faltan.take();
            pedidas += faltan.len();
            for clave in faltan.into_keys() {
                llega(&mut c, clave);
                assert!(c.ocupan <= EN_MEMORIA, "{}", c.ocupan);
            }
            c.otra_vuelta();
            assert!(suyas.iter().all(|u| c.de_fuera(u).is_some()));
            assert!(c.faltan.take().is_empty());
        }
        assert_eq!(pedidas, 10_000 / A_LA_VEZ * A_LA_VEZ);
        let suma: usize = c.imagenes.values().map(|i| i.ocupa).sum();
        assert_eq!(suma, c.ocupan);
        // Las últimas siguen: volver un poco atrás no cuesta nada.
        assert!(c.de_fuera(&web(9_960)).is_some());
    }

    #[test]
    fn se_suelta_la_que_hace_mas_que_no_se_dibuja_y_nunca_las_que_se_ven() {
        let mut c = Caratulas::default();
        let caben = EN_MEMORIA / UNA;
        for i in 0..caben {
            c.otra_vuelta();
            llega(&mut c, clave_de_fuera(&web(i)));
        }
        c.otra_vuelta();
        // La más antigua se vuelve a dibujar: ya no es la primera en irse.
        assert!(c.de_fuera(&web(0)).is_some());
        llega(&mut c, clave_de_fuera(&web(caben)));
        assert!(c.de_fuera(&web(0)).is_some());
        assert!(!c.imagenes.contains_key(&clave_de_fuera(&web(1))));
        assert!(c.ocupan <= EN_MEMORIA);
        // Si lo que se ve no cabe, se queda todo.
        c.otra_vuelta();
        for i in 0..caben * 2 {
            llega(&mut c, clave_de_fuera(&web(i)));
        }
        assert!((0..caben * 2).all(|i| c.de_fuera(&web(i)).is_some()));
        c.otra_vuelta();
        llega(&mut c, "otra".to_owned());
        assert!(c.ocupan <= EN_MEMORIA);
    }

    fn un_jpeg(i: u32, ancho: u32, alto: u32) -> Vec<u8> {
        let rgb = (0..ancho * alto * 3).map(|n| ((n / 97 + i * 31) % 251) as u8);
        let rgb = rgb.collect();
        comprimir(&Imagen { ancho, alto, rgb }).expect("jpeg")
    }

    /// Mirando muchas seguidas se cierran las que ya no se ven, y al volver a una se abre sin pedírsela a nadie. Las que se
    /// han enseñado en color siguen abiertas.
    #[test]
    fn las_de_puntos_que_no_se_ven_se_cierran_sin_esperar_a_ocultar_la_app() {
        let mut c = Caratulas::default();
        let jpeg = un_jpeg(0, 720, 450);
        let cual = |i: usize| clave_de_fuera(&web(i));
        for i in 0..90 {
            c.otra_vuelta();
            c.guardar_archivo(cual(i), jpeg.clone());
            if i < 3 {
                c.se_ve_en_color(semilla(&cual(i)));
            }
            assert!(c.ocupan <= EN_PUNTOS + UNA, "{i}: {}", c.ocupan);
        }
        let abierta = |c: &Caratulas, i: usize| c.imagenes[&cual(i)].ocupa > 0;
        assert_eq!(
            [0, 2, 3, 40, 89].map(|i| abierta(&c, i)),
            [true, true, false, false, true]
        );
        assert_eq!(c.imagenes.len(), 90, "de todas queda su archivo");
        c.otra_vuelta();
        assert!(matches!(c.foto(&cual(40)), Foto::Soltada(_)));
        c.abrir_las_soltadas();
        assert!(matches!(c.foto(&cual(40)), Foto::Lista(..)));
        assert!(c.faltan.borrow().is_empty() && c.ocupan <= EN_PUNTOS);
        // Las que se ven no se cierran, aunque pasen.
        c.otra_vuelta();
        for i in 0..90 {
            let _ = c.foto(&cual(i));
        }
        while !c.por_abrir.borrow().is_empty() {
            c.abrir_las_soltadas();
        }
        assert!((0..90).all(|i| abierta(&c, i)));
        // Con una Biblioteca grande caben la mitad.
        c.con_muchos = true;
        c.otra_vuelta();
        c.guardar_archivo("otra".to_owned(), jpeg);
        assert!(c.ocupan <= EN_PUNTOS / 2, "{}", c.ocupan);
    }

    /// Las grandes de una ficha no pasan de lo suyo mientras está abierta, y al cerrarla no queda ninguna.
    #[test]
    fn las_grandes_se_van_con_su_ficha() {
        let mut s = State::default();
        let pide = |s: &State, i: usize| {
            let _ = s
                .caratulas
                .ejemplo(SourceKind::Civitai, &web(i), true, false);
        };
        let bytes = un_jpeg(1, 1_440, 1_080);
        s.caratulas
            .guardar_archivo(clave_de_fuera(&web(0)), un_jpeg(2, 720, 450));
        let antes = s.caratulas.ocupan;
        for i in 0..20 {
            pide(&s, i);
            s.caratulas.otra_vuelta();
            s.caratulas
                .guardar_archivo(clave_de_grande(&web(i)), bytes.clone());
            s.caratulas.soltar_las_grandes(false);
            let suyas = s.caratulas.ocupan - antes;
            // La que se está viendo puede pasarse: no se suelta.
            assert!(suyas <= EN_UNA_FICHA + suyas / (i + 1), "{i}: {suyas}");
        }
        assert!(s.caratulas.conocida(&clave_de_grande(&web(19))));
        assert!(!s.caratulas.conocida(&clave_de_grande(&web(0))));
        pide(&s, 40);
        soltar_las_de_la_ficha(&mut s);
        assert_eq!(s.caratulas.ocupan, antes);
        assert!(s.caratulas.grandes.get_mut().is_empty());
        assert!(s.caratulas.por_traer().is_empty());
    }

    /// Al ocultar la app se queda con lo que se ve y con lo que se enseña en color. Lo demás vuelve sin pedírselo a nadie, y
    /// mientras tanto su dibujo de puntos es el mismo.
    #[test]
    fn soltar_una_portada_no_se_nota_al_volver_a_ella() {
        let mut s = State::default();
        for i in 0..40 {
            let clave = clave_de_fuera(&web(i));
            s.caratulas
                .guardar_archivo(clave, un_jpeg(i as u32, 720, 450));
        }
        let (entre_todas, una) = (s.caratulas.ocupan, s.caratulas.ocupan / 40);
        let numero = |s: &State, i: usize| match foto_de_fuera(s, &web(i)) {
            Foto::Lista(_, n) | Foto::Soltada(n) => n,
            otra => panic!("{i}: {otra:?}"),
        };
        let antes = numero(&s, 20);
        // Su dibujo, como lo pide la fila: sin la foto a mano tiene que seguir hecho.
        let _ = s
            .caratulas
            .abierta(&clave_de_fuera(&web(20)))
            .expect("está")
            .wait();
        let dibujada = |s: &State| {
            let obra = crate::estampas::obra(undaload_sources::Category::Games, "Un juego");
            s.estampas
                .hecha(&obra, foto_de_fuera(s, &web(20)), 56.0)
                .is_some()
        };
        assert!(dibujada(&s));
        s.caratulas.otra_vuelta();
        assert!((0..5).all(|i| s.caratulas.de_fuera(&web(i)).is_some()));
        // La portada de lo que se puede continuar se ve en color.
        s.caratulas
            .se_ve_en_color(semilla(&clave_de_fuera(&web(39))));
        aligerar(&mut s);
        assert_eq!(s.caratulas.ocupan, una * 6, "de {entre_todas}");
        // Al volver a una sigue siendo la misma, y no se pide a nadie.
        assert!(matches!(foto_de_fuera(&s, &web(20)), Foto::Soltada(_)));
        assert_eq!(numero(&s, 20), antes);
        assert!(dibujada(&s), "no se queda sin dibujo mientras se abre");
        assert!(s.caratulas.faltan.borrow().is_empty());
        pedir_de_fuera(&mut s);
        assert!(matches!(foto_de_fuera(&s, &web(20)), Foto::Lista(..)));
        assert_eq!((numero(&s, 20), s.caratulas.ocupan), (antes, una * 7));
        // La vista en color aguanta una vez. Si no se ha vuelto a ver así, la siguiente la suelta; la que sí, no.
        s.caratulas.otra_vuelta();
        assert!(matches!(foto_de_fuera(&s, &web(0)), Foto::Lista(..)));
        s.caratulas
            .se_ve_en_color(semilla(&clave_de_fuera(&web(4))));
        aligerar(&mut s);
        let sigue = |i: usize| s.caratulas.imagenes[&clave_de_fuera(&web(i))].ocupa > 0;
        assert_eq!([0, 4, 20, 39].map(sigue), [true, true, false, false]);
    }

    /// Con la app oculta se cierran, y es cuando se usa el móvil: allí tienen que seguir estando.
    #[test]
    fn una_portada_cerrada_sigue_estando_para_el_movil() {
        use crate::biblioteca::lectura::Clase;
        let mut s = State::default();
        let escena = crate::escenas::ESCENAS
            .iter()
            .find(|e| e.0 == "biblioteca-llena");
        escena.expect("está").1(&mut s);
        let mut suyas = s.biblioteca.fichas.iter();
        let f = suyas
            .rfind(|f| f.l.clase == Clase::Peliculas && !f.adulta)
            .expect("una película")
            .clone();
        let clave = de_la_ficha(&f).0;
        s.caratulas
            .guardar_archivo(clave.clone(), un_jpeg(1, 720, 450));
        s.caratulas.otra_vuelta();
        aligerar(&mut s);
        assert!(matches!(
            s.caratulas.imagenes[&clave].estado,
            Estado::Soltada
        ));
        assert!(crate::vista::tiene_portada(&s, &f, true));
        assert!(crate::vista::puntos_de(&s, &f, true).is_none());
        s.caratulas.abrir_las_pedidas();
        assert!(crate::vista::puntos_de(&s, &f, true).is_some());
    }

    /// Lo que vuelve a macOS al soltar cien, y lo que se tarda en tener otra vez las de una pantalla.
    #[test]
    #[ignore = "mide, no comprueba"]
    fn lo_que_se_devuelve_al_aligerar() {
        let ocupa = |que: &str| {
            let mb = crate::runtime::uso::Uso::ahora().memoria;
            println!("CONSUMO: {que}: {mb:.0} MB");
        };
        let hechas: Vec<Vec<u8>> = (0..100_u32)
            .map(|i| {
                if i.is_multiple_of(4) {
                    un_jpeg(i, 1_440, 960)
                } else {
                    un_jpeg(i, 720, 450)
                }
            })
            .collect();
        let mut c = Caratulas::default();
        ocupa("al empezar");
        let abiertas = |c: &Caratulas| {
            let empieza = std::time::Instant::now();
            let falta = |i: &Suya| matches!(&i.estado, Estado::Lista(i) if i.size().is_none());
            while c.imagenes.values().any(falta) && empieza.elapsed().as_secs() < 20 {
                std::thread::sleep(Duration::from_micros(200));
            }
        };
        for (i, jpeg) in hechas.into_iter().enumerate() {
            c.guardar_archivo(format!("i{i}"), jpeg);
        }
        abiertas(&c);
        ocupa("con cien abiertas");
        c.otra_vuelta();
        c.soltar_las_que_no_se_ven();
        ocupa("al soltarlas");
        let empieza = std::time::Instant::now();
        for i in 0..30 {
            assert!(matches!(c.foto(&format!("i{i}")), Foto::Soltada(_)));
        }
        let mut peor = Duration::ZERO;
        while !c.por_abrir.borrow().is_empty() {
            let uno = std::time::Instant::now();
            c.abrir_las_soltadas();
            peor = peor.max(uno.elapsed());
        }
        abiertas(&c);
        let todas = empieza.elapsed();
        println!(
            "CONSUMO: treinta otra vez: {peor:.1?} como mucho por fotograma, {todas:.1?} hasta tenerlas"
        );
    }

    #[test]
    fn de_las_que_no_hay_se_recuerdan_las_ultimas() {
        let mut c = Caratulas::default();
        for i in 0..SABIDAS * 2 {
            c.otra_vuelta();
            c.guardar(format!("n{i}"), Estado::Ninguna, 0);
        }
        assert!(c.imagenes.len() <= SABIDAS);
        assert!(c.imagenes.contains_key(&format!("n{}", SABIDAS * 2 - 1)));
    }

    #[test]
    fn la_que_falta_se_pide_una_vez_y_despierta_a_quien_la_trae() {
        let despertada = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cuenta = despertada.clone();
        let mut c = Caratulas::default();
        c.encender(Arc::new(move || {
            cuenta.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }));
        assert!(c.de_fuera(JUEGO).is_none() && c.de_fuera(JUEGO).is_none());
        assert_eq!(despertada.load(std::sync::atomic::Ordering::Relaxed), 1);
        let faltan = c.faltan.take();
        assert_eq!(
            faltan.values().map(|f| &*f.url).collect::<Vec<_>>(),
            [JUEGO]
        );
        // Si no la hay, no se insiste.
        c.guardar(clave_de_fuera(JUEGO), Estado::Ninguna, 0);
        assert!(c.de_fuera(JUEGO).is_none() && c.faltan.take().is_empty());
    }

    /// Las mismas reglas para la que da una fuente que para una carátula, y al levantarse se piden.
    #[test]
    fn apagadas_o_sin_red_no_se_pide_nada_y_despues_si() {
        for caso in ["apagadas", "sin red"] {
            let mut s = State::default();
            match caso {
                "apagadas" => s.preferencias.caratulas = false,
                _ => s.sin_red = true,
            }
            let _ = s.caratulas.de_fuera(JUEGO);
            pedir_de_fuera(&mut s);
            assert!(s.caratulas.imagenes.is_empty(), "{caso}");
            assert!(s.caratulas.de_fuera(JUEGO).is_none());
            assert_eq!(s.caratulas.faltan.borrow().len(), 1, "{caso}: se pedirá");
        }
    }

    /// El fotograma de un vídeo de una página se pide solo si no hay otra imagen, y nunca con la búsqueda privada.
    #[test]
    fn de_un_video_de_pagina_sin_imagen_se_pide_un_fotograma() {
        const PAGINA: &str = "https://v.example/uno";
        let faltan = |c: &Caratulas| c.faltan_de_paginas.borrow().len();
        let mut s = State::default();
        // Con la suya de camino se espera a ella; si no llega, uno del vídeo. Sin ninguna, directamente.
        assert!(
            s.caratulas
                .de_un_video_de_pagina(Some(JUEGO), PAGINA)
                .is_none()
        );
        assert_eq!(faltan(&s.caratulas), 0);
        s.caratulas
            .guardar(clave_de_fuera(JUEGO), Estado::Ninguna, 0);
        for miniatura in [Some(JUEGO), None] {
            let _ = s.caratulas.de_un_video_de_pagina(miniatura, PAGINA);
            assert_eq!(faltan(&s.caratulas), 1, "{miniatura:?}: una sola vez");
        }
        s.preferencias.privada = true;
        pedir_de_paginas(&mut s);
        assert_eq!(faltan(&s.caratulas), 0, "ya no se mira esa página");
        assert!(!s.caratulas.conocida(&clave_de_fotograma(PAGINA)));
        // Lo que se sabe que no da ninguno no se vuelve a pedir.
        s.caratulas
            .guardar(clave_de_fotograma(PAGINA), Estado::Ninguna, 0);
        let _ = s.caratulas.de_un_video_de_pagina(None, PAGINA);
        assert_eq!(faltan(&s.caratulas), 0);
    }

    /// Mientras no se pueda sacar, dibujarlo cien veces despierta a la app una sola.
    #[test]
    fn sin_poder_sacarlo_no_se_despierta_en_cada_fotograma() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        type Impide = fn(&mut State);
        let casos: [(&str, Impide); 4] = [
            ("en privado", |s| s.preferencias.privada = true),
            ("sin red", |s| s.sin_red = true),
            ("sin carátulas", |s| s.preferencias.caratulas = false),
            ("sin el programa que lo trae", |_| {}),
        ];
        for (caso, impide) in casos {
            let mut s = State::default();
            let (_, preparar) = crate::escenas::ESCENAS
                .iter()
                .find(|(n, _)| *n == "video")
                .expect("escena");
            preparar(&mut s);
            impide(&mut s);
            let veces = Arc::new(AtomicUsize::new(0));
            let suyas = veces.clone();
            s.caratulas.encender(Arc::new(move || {
                suyas.fetch_add(1, Ordering::Relaxed);
            }));
            let pagina = s.pagina.as_ref().expect("página").url.clone();
            let pagina = crate::paginas::con_lo_sabido(&s, &pagina);
            for _ in 0..100 {
                let _ = s.caratulas.de_un_video_de_pagina(None, &pagina);
                pedir_de_paginas(&mut s);
            }
            assert_eq!(veces.load(Ordering::Relaxed), 1, "{caso}");
            assert!(
                !s.caratulas.conocida(&clave_de_fotograma(&pagina)),
                "{caso}"
            );
            // Al cerrarla se olvida: poder después no la pide.
            s.pagina = None;
            pedir_de_paginas(&mut s);
            assert!(s.caratulas.faltan_de_paginas.get_mut().is_empty(), "{caso}");
        }
    }

    /// La portada de un libro se pide donde está, se admite y se abre.
    #[tokio::test]
    #[ignore = "usa la red: trae una portada de Gutenberg"]
    async fn en_vivo_la_portada_de_un_libro_de_gutenberg_llega() {
        let falta = Falta {
            url: undaload_sources::por_dentro::gutenberg::portada(17_013),
            kind: SourceKind::Gutenberg,
            grande: true,
            guardable: false,
            abierta: false,
            vez: 1,
        };
        let portada = de_fuera(&falta, &InfraRed::nueva()).await.expect("portada");
        println!("MEDIDA: portada de {} por {}", portada.ancho, portada.alto);
        assert!(portada.alto > portada.ancho && portada.ancho >= 150);
        let (w, h, suyas) = resumir(portada.ancho, portada.alto, &{
            portada
                .rgb
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|c| [c[0], c[1], c[2], 255])
                .collect::<Vec<u8>>()
        });
        assert_eq!(suyas.len(), (w * h * 4) as usize);
    }

    /// Lo que trabaja la ventana cuando llega una imagen grande a una ficha abierta: abrirla es cosa de otro hilo.
    #[test]
    #[ignore = "medición; con --release y el Mac libre"]
    fn medir_que_llegue_una_imagen_grande() {
        let (_, escena) = crate::escenas::ESCENAS
            .iter()
            .find(|(n, _)| *n == "resultado-civitai-entera")
            .expect("escena");
        let mut rt = rune::App::new(crate::app_spec_aislada())
            .headless_runtime((1512.0, 900.0), rune::Env::new(true, 2.0));
        escena(&mut rt.state);
        for _ in 0..20 {
            rt.frame(0.016);
        }
        let abierta = rt.state.explorar.ficha.as_ref().expect("ficha");
        let urls: Vec<String> = abierta
            .muestras()
            .iter()
            .map(|m| m.grande.clone())
            .collect();
        let mut peor = Duration::ZERO;
        let mut todos = Vec::new();
        for vez in 0..30 {
            let jpeg = un_jpeg(vez, 1_440, 1_080);
            let clave = clave_de_grande(&urls[vez as usize % 2]);
            let antes = std::time::Instant::now();
            recibir(&mut rt.state, clave, Ok(jpeg));
            rt.frame(0.016);
            let mut suyo = antes.elapsed();
            // Hasta que se ve: abrirla va aparte, y subirla a la tarjeta gráfica cae en alguno de estos.
            for _ in 0..12 {
                std::thread::sleep(Duration::from_millis(4));
                let antes = std::time::Instant::now();
                rt.frame(0.016);
                suyo = suyo.max(antes.elapsed());
            }
            peor = peor.max(suyo);
            todos.push(suyo);
        }
        todos.sort_unstable();
        println!(
            "MEDIDA\tllega una imagen de 1440\t{:.2?} por fotograma, {peor:.2?} como mucho",
            todos[15]
        );
    }

    /// En muy pocos puntos sigue teniendo cada color en su lado.
    #[test]
    fn los_lados_llevan_los_colores_de_la_imagen() {
        let (ancho, alto) = (200_u32, 90_u32);
        let rgba: Vec<u8> = (0..ancho * alto)
            .flat_map(|i| {
                if i % ancho < ancho / 2 {
                    [200, 20, 10, 255]
                } else {
                    [10, 30, 220, 255]
                }
            })
            .collect();
        let (w, h, suyas) = resumir(ancho, alto, &rgba);
        assert_eq!((w, h, suyas.len()), (24, 24, 24 * 24 * 4));
        assert_eq!(suyas[..4], [200, 20, 10, 255]);
        assert_eq!(suyas[suyas.len() - 4..], [10, 30, 220, 255]);
        // Una más pequeña que el mapa se queda como está.
        assert_eq!(resumir(2, 1, &rgba[..8]).2, rgba[..8]);
    }

    /// Con el reproductor y los programas de verdad. `UNDALOAD_PRUEBA_DATOS` los tiene o se instalan ahí;
    /// `UNDALOAD_PROGRAMA` es la app compilada, y `UNDALOAD_PAGINA`, la del vídeo.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "en vivo: lee un vídeo de Internet. UNDALOAD_PRUEBA_DATOS, UNDALOAD_PROGRAMA y UNDALOAD_PAGINA"]
    async fn en_vivo_una_pagina_da_un_fotograma_sin_bajarla() {
        use undaload_engines::componentes::GestorComponentes;
        use undaload_engines::manager::EngineManager;
        use undaload_engines::store::Store;
        let var = |nombre: &str| std::env::var_os(nombre).expect(nombre);
        let datos = PathBuf::from(var("UNDALOAD_PRUEBA_DATOS"));
        let gestor = GestorComponentes::nuevo(&datos).solo_en_carpeta(true);
        let reproductor = undaload_engines::componentes::Componente::Reproductor;
        if gestor.biblioteca_mpv().is_none() {
            gestor.reparar(reproductor, &|_, _| {}).await.expect("mpv");
        }
        let lanzador = Lanzador {
            programa: var("UNDALOAD_PROGRAMA").into(),
            biblioteca: gestor.biblioteca_mpv().expect("mpv preparado"),
            mudo: true,
            muestra: true,
        };
        let motores = EngineManager::nueva(Store::en_memoria().expect("almacén"))
            .con_videos(&datos.join("video"), gestor);
        let pagina = std::env::var("UNDALOAD_PAGINA").expect("página");
        let antes = std::time::Instant::now();
        let imagen = fotograma_de_pagina(&motores, lanzador, &pagina).await;
        println!("VIVO\t{:.1} s", antes.elapsed().as_secs_f64());
        let imagen = imagen.expect("un fotograma");
        assert!(!imagen.oscura());
        if let Some(donde) = std::env::var_os("UNDALOAD_FOTOS") {
            escribir(Some(Path::new(&donde)), "fotograma", &imagen).expect("la guarda");
        }
    }

    #[test]
    fn al_pasar_deprisa_solo_se_traen_las_que_se_ven() {
        let mut c = Caratulas::default();
        for i in 0..500 {
            assert!(
                c.ejemplo(SourceKind::Civitai, &web(i), false, false)
                    .is_none()
            );
        }
        let primeras = c.por_traer();
        assert_eq!(primeras.len(), DE_FUERA_A_LA_VEZ);
        // De las últimas que se vieron, de arriba abajo.
        assert_eq!(primeras[0].1.url, web(500 - DE_UNA_PANTALLA));
        assert!(
            c.faltan.borrow().len() < EN_ESPERA,
            "las de atrás se olvidan"
        );
        // Con el cupo lleno no sale ninguna más, y al llegar una sale otra.
        c.de_camino
            .extend(primeras.iter().map(|(clave, _)| clave.clone()));
        assert!(c.por_traer().is_empty());
        c.de_camino.remove(&primeras[0].0);
        assert_eq!(c.por_traer().len(), 1);
    }

    #[test]
    fn lo_de_adultos_y_lo_de_las_fichas_no_deja_rastro() {
        let mut c = Caratulas::default();
        c.ejemplo(SourceKind::Civitai, &web(1), false, true);
        c.ejemplo(SourceKind::Civitai, &web(2), false, false);
        c.ejemplo(SourceKind::Civitai, &web(3), true, false);
        let guardables: HashMap<String, bool> = c
            .por_traer()
            .into_iter()
            .map(|(_, f)| (f.url, f.guardable))
            .collect();
        let esperado = [(web(1), false), (web(2), true), (web(3), false)];
        assert_eq!(guardables, HashMap::from(esperado));
        // La pequeña y la grande de una misma dirección son dos.
        assert_ne!(clave_de_fuera(&web(3)), clave_de_grande(&web(3)));
    }

    /// La fecha es lo que dice cuáles se han usado, y se cambiaba también en privado.
    #[test]
    fn leer_una_en_privado_no_le_cambia_la_fecha() {
        let ruta = std::env::temp_dir().join(format!("undaload-fecha-{}.jpg", std::process::id()));
        std::fs::write(&ruta, b"jpg").expect("escribe");
        let hace = std::time::SystemTime::now() - Duration::from_secs(86_400);
        let suya = std::fs::File::options().write(true).open(&ruta);
        suya.expect("abre").set_modified(hace).expect("fecha");
        let fecha = || ruta.metadata().and_then(|m| m.modified()).expect("fecha");
        let era = fecha();
        assert_eq!(leer_guardada(&ruta, false).as_deref(), Some(&b"jpg"[..]));
        assert_eq!(fecha(), era);
        assert!(leer_guardada(&ruta, true).is_some());
        assert!(fecha() > era, "fuera de lo privado cuenta como usarla");
        std::fs::remove_file(&ruta).expect("se quita");
    }

    #[test]
    fn en_privado_no_se_escribe_ni_lo_de_internet_ni_un_fotograma_propio() {
        assert!(!deja_rastro(true) && deja_rastro(false));
    }

    #[test]
    fn mirar_juegos_no_borra_lo_que_se_puede_continuar() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-imagenes-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let hace = |minutos: u64| std::time::SystemTime::now() - Duration::from_secs(60 * minutos);
        for (nombre, minutos) in [("viva", 900), ("vieja", 90), ("nueva", 5), ("otra", 1)] {
            let ruta = archivo(&carpeta, nombre);
            std::fs::write(&ruta, [0; 100]).expect("escribe");
            let suyo = std::fs::File::options().write(true).open(&ruta);
            suyo.expect("abre")
                .set_modified(hace(minutos))
                .expect("fecha");
        }
        let vivas = HashSet::from([archivo(&carpeta, "viva")]);
        barrer(&carpeta, &vivas, 300);
        let queda = |nombre| archivo(&carpeta, nombre).exists();
        assert!(queda("viva") && queda("nueva") && queda("otra") && !queda("vieja"));
        // Leerla cuenta como usarla.
        assert!(leer_guardada(&archivo(&carpeta, "nueva"), true).is_some());
        barrer(&carpeta, &vivas, 299);
        assert!(queda("viva") && queda("nueva") && !queda("otra"));
        let _ = std::fs::remove_dir_all(carpeta);
    }

    #[test]
    fn la_de_una_fuente_conserva_su_forma_y_no_crece() {
        let mide = |ancho, alto| {
            let i = reducir(&png(ancho, alto, [9, 90, 200, 255]), LADO).expect("imagen");
            assert_eq!(punto(&i, i.ancho / 2, i.alto / 2), [9, 90, 200]);
            let jpeg = comprimir(&i).expect("jpeg");
            assert_eq!(medidas(&jpeg), Some([i.ancho, i.alto]));
            (i.ancho, i.alto)
        };
        assert_eq!(mide(96, 64), (96, 64));
        assert_eq!(mide(1_600, 1_000), (720, 450));
        assert_eq!(
            mide(832, 1_216),
            (493, 720),
            "de pie, como las de un modelo"
        );
        assert_eq!(medidas(b"\xff\xd8\xff"), None);
        let grande = reducir(&png(1_600, 1_000, [0, 0, 0, 255]), LADO_GRANDE).expect("imagen");
        assert_eq!((grande.ancho, grande.alto), (1_440, 900));
        let cuadricula = reducir(&png(6_000, 1_500, [0, 0, 0, 255]), LADO).expect("imagen");
        assert_eq!((cuadricula.ancho, cuadricula.alto), (720, 180));
        assert_eq!(punto(&cuadricula, 400, 90), [0, 0, 0]);
        assert!(reducir(&png(9_000, 40, [0, 0, 0, 255]), LADO).is_none());
    }
}
