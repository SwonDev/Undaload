//! Las miniaturas de lo que se tiene: la foto, la primera página del cómic o del PDF. Las abre el taller, un
//! proceso encerrado, y solo las de lo que se está viendo; con diez mil no se abre ninguna de más.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use rune::{Pixels, Waker};
use undaload_engines::biblioteca::nfo::{self, De};
use undaload_engines::taller::{self, Lamina, Lanzador, Limites, Pintar, Taller, Urgencia};
use undaload_estampas::semilla;

use super::{Clase, Ficha, Noticia};
use crate::estampas::{Foto, Puntos};
use crate::runtime::Evento;
use crate::state::State;

/// Lado mayor, en píxeles: una portada de la rejilla en una pantalla de Mac.
const LADO: f32 = 480.0;
/// Las que se abren a la vez.
const A_LA_VEZ: usize = 4;
/// Las que esperan. Al bajar deprisa, las que ya han pasado no hacen falta.
const EN_ESPERA: usize = 40;
/// Las que se guardan: unos 90 MB.
const GUARDADAS: usize = 120;

/// De dónde sale.
#[derive(Clone, Copy, Debug)]
enum Donde {
    /// Del propio archivo.
    Dentro,
    /// De una imagen que hay junto a él.
    AlLado(De),
}

/// La de un archivo tal como está: si cambia, es otra.
type Clave = (i64, i64);

#[derive(Debug)]
enum Estado {
    Pidiendo,
    Lista(Pixels),
    /// No se puede leer: se queda con su dibujo.
    Ninguna,
}

#[derive(Default)]
pub struct Miniaturas {
    despertador: Option<Waker>,
    hechas: HashMap<Clave, (Estado, Cell<u64>)>,
    faltan: RefCell<Vec<(Clave, PathBuf, Donde)>>,
    /// Cuántas veces se ha compuesto la ventana.
    vuelta: Cell<u64>,
    /// Con qué programa se abre el taller. Las pruebas ponen el suyo.
    pub lanzador: Option<Lanzador>,
}

impl std::fmt::Debug for Miniaturas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Miniaturas")
            .field("hechas", &self.hechas.len())
            .finish_non_exhaustive()
    }
}

impl Miniaturas {
    /// Con qué se avisa a la ventana, y con qué se abren.
    pub(crate) fn encender(&mut self, despertador: Waker, lanzador: Option<Lanzador>) {
        self.despertador = Some(despertador);
        self.lanzador = lanzador;
    }

    /// La de un archivo, si ya está; si no, la pide. Quien la dibuja responde de que se pueda abrir: está
    /// aquí, no en la nube, y el análisis la da por limpia.
    pub fn de(&self, f: &Ficha) -> Option<&Pixels> {
        if !tiene(f) {
            return None;
        }
        let clave = (f.e.id, f.e.modificado);
        if let Some((estado, vista)) = self.hechas.get(&clave) {
            vista.set(self.vuelta.get());
            return match estado {
                Estado::Lista(imagen) => Some(imagen),
                _ => None,
            };
        }
        let mut faltan = self.faltan.borrow_mut();
        if self.lanzador.is_some() && !faltan.iter().any(|(c, ..)| *c == clave) {
            let donde = match f.l.clase {
                Clase::Peliculas => Donde::AlLado(De::Pelicula),
                Clase::Series => Donde::AlLado(De::Serie),
                _ => Donde::Dentro,
            };
            faltan.push((clave, f.e.ruta.clone(), donde));
            // Al dibujar no se puede pedir: que alguien venga a por ella.
            if let Some(despertar) = &self.despertador {
                despertar();
            }
        }
        None
    }

    /// La de un archivo, para pasarla a puntos; de una que se está abriendo se dice.
    pub(crate) fn foto(&self, f: &Ficha) -> Foto<'_> {
        if let Some(imagen) = self.de(f) {
            let numero = semilla(&format!("{}:{}", f.e.id, f.e.modificado));
            return Foto::Lista(Puntos::Sueltos(imagen), numero);
        }
        let hecha = self.hechas.get(&(f.e.id, f.e.modificado));
        match hecha {
            None if self.lanzador.is_some() && tiene(f) => Foto::Espera,
            Some((Estado::Pidiendo, _)) => Foto::Espera,
            _ => Foto::No,
        }
    }

    /// La ventana se vuelve a componer: lo que no se pida desde ahora ya no se ve.
    pub(crate) fn otra_vuelta(&self) {
        self.vuelta.set(self.vuelta.get() + 1);
    }

    fn guardar(&mut self, clave: Clave, estado: Estado) {
        self.hechas
            .insert(clave, (estado, Cell::new(self.vuelta.get())));
        if self.hechas.len() <= GUARDADAS {
            return;
        }
        let mut suyas: Vec<(u64, Clave)> = self
            .hechas
            .iter()
            // Soltar una que se ve, o que está de camino, la volvería a pedir sin fin.
            .filter(|(_, (e, v))| !matches!(e, Estado::Pidiendo) && v.get() < self.vuelta.get())
            .map(|(c, (_, v))| (v.get(), *c))
            .collect();
        suyas.sort_unstable();
        for (_, c) in suyas.into_iter().take(GUARDADAS / 8) {
            self.hechas.remove(&c);
        }
    }

    /// La pone sin esperar a nadie, para las escenas.
    pub(crate) fn poner_de_muestra(&mut self, f: &Ficha, imagen: Pixels) {
        self.guardar((f.e.id, f.e.modificado), Estado::Lista(imagen));
    }
}

/// ¿Es de lo que el taller sabe abrir?
pub(crate) fn tiene(f: &Ficha) -> bool {
    let pdf =
        f.e.ruta
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("pdf"));
    let epub =
        f.e.ruta
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("epub"));
    match f.l.clase {
        Clase::Imagenes | Clase::Comics => !f.e.paquete,
        Clase::Documentos => pdf,
        Clase::Libros => pdf || epub && !f.e.paquete,
        // La carátula que otro programa haya dejado al lado.
        Clase::Peliculas | Clase::Series => true,
        _ => false,
    }
}

/// Encarga las que se han echado en falta, empezando por la última: es la que se está viendo.
pub(crate) fn pedir(s: &mut State) {
    let m = &mut s.biblioteca.miniaturas;
    let Some(lanzador) = m.lanzador.clone() else {
        return;
    };
    let faltan = m.faltan.get_mut();
    let sobran = faltan.len().saturating_sub(EN_ESPERA);
    faltan.drain(..sobran);
    loop {
        let pidiendo = m
            .hechas
            .values()
            .filter(|(e, _)| matches!(e, Estado::Pidiendo))
            .count();
        if pidiendo >= A_LA_VEZ {
            return;
        }
        let Some((clave, ruta, donde)) = m.faltan.get_mut().pop() else {
            return;
        };
        m.guardar(clave, Estado::Pidiendo);
        let (buzon, lanzador) = (s.entorno.buzon(), lanzador.clone());
        s.entorno.runtime.spawn_blocking(move || {
            let suya = match donde {
                Donde::Dentro => Some(ruta),
                Donde::AlLado(de) => nfo::caratula(&ruta, de),
            };
            let hecha = suya
                .and_then(|r| abrir(lanzador, &r, LADO))
                .and_then(|l| Some((l.mide(), l.rgba()?)));
            buzon.enviar(Evento::Biblioteca(Noticia::Miniatura(clave, hecha)));
        });
    }
}

pub(super) fn recibir(s: &mut State, clave: Clave, hecha: Option<((u32, u32), Vec<u8>)>) {
    let estado = hecha.map_or(Estado::Ninguna, |((ancho, alto), puntos)| {
        Estado::Lista(Pixels::from_rgba(ancho, alto, puntos))
    });
    s.biblioteca.miniaturas.guardar(clave, estado);
    pedir(s);
}

/// Abre un archivo y pinta su portada, entera y con `lado` píxeles en su lado mayor.
pub(crate) fn abrir(lanzador: Lanzador, ruta: &Path, lado: f32) -> Option<Lamina> {
    /// Uno para todas, aparte del de los visores: lo que lo tumbe no se lleva lo que se está leyendo.
    static TALLER: OnceLock<Taller> = OnceLock::new();
    let taller = TALLER.get_or_init(|| {
        let limites = Limites {
            de_fondo: true,
            ..Limites::default()
        };
        Taller::nuevo(lanzador, limites)
    });
    let doc = taller::abrir(taller, ruta).ok()?;
    let indice = doc.indice().esperar().ok()?;
    let pagina = match indice.clase {
        taller::Clase::Comprimido => {
            let paginas = indice.entradas.iter().filter(|e| es_pagina(&e.nombre));
            let de_libro = ruta
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("epub"));
            if de_libro {
                cubierta(paginas.map(|e| (e.numero, e.nombre.as_str(), e.tamano)))?
            } else {
                paginas
                    .min_by_key(|e| crate::reproduccion::natural(&e.nombre))?
                    .numero
            }
        }
        _ => 0,
    };
    let medidas = doc
        .medidas(vec![pagina], Urgencia::DeFondo)
        .esperar()
        .ok()?;
    let m = medidas.into_iter().next()??;
    let escala = lado / m.ancho.max(m.alto);
    let lado = |suyo: f32| (suyo * escala).round().max(1.0) as u32;
    // Una imagen pequeña se ve mejor a su tamaño que ampliada dos veces.
    let que = Pintar::entera(pagina, lado(m.ancho), lado(m.alto));
    doc.pintar(que, Urgencia::DeFondo).esperar().ok()
}

/// La cubierta de un libro: la que se llama así o, si ninguna lo dice, la imagen que más ocupa.
fn cubierta<'a>(imagenes: impl Iterator<Item = (u32, &'a str, u64)>) -> Option<u32> {
    imagenes
        .max_by_key(|(_, nombre, tamano)| {
            let llano = crate::formato::llano(nombre);
            let dicha = ["cover", "portada", "cubierta"]
                .iter()
                .any(|p| llano.rsplit('/').next().is_some_and(|n| n.contains(p)));
            (dicha, *tamano)
        })
        .map(|(n, ..)| n)
}

/// ¿Es una página, y no la basura que dejan otros programas?
fn es_pagina(nombre: &str) -> bool {
    let oculta = nombre
        .split('/')
        .any(|p| p.starts_with('.') || p == "__MACOSX");
    !oculta && crate::visor::Especie::de(Path::new(nombre)) == crate::visor::Especie::Imagen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_cubierta_de_un_libro_es_la_que_lo_dice_o_la_mayor() {
        let con = [
            (1, "OEBPS/img/mapa.png", 900),
            (2, "OEBPS/img/Cover.jpg", 300),
            (3, "cover/pie.png", 5_000),
        ];
        assert_eq!(cubierta(con.into_iter()), Some(2));
        assert_eq!(
            cubierta([con[0], con[2]].into_iter()),
            Some(3),
            "la carpeta no cuenta"
        );
        assert_eq!(cubierta(std::iter::empty()), None);
    }

    #[test]
    fn la_portada_es_la_primera_pagina_de_verdad() {
        let nombres = [
            "b/10.jpg",
            "b/2.jpg",
            "__MACOSX/b/1.jpg",
            "b/.0.jpg",
            "b/leeme.txt",
        ];
        let primera = nombres
            .iter()
            .filter(|n| es_pagina(n))
            .min_by_key(|n| crate::reproduccion::natural(n));
        assert_eq!(primera, Some(&"b/2.jpg"));
    }

    /// En una pantalla enorme se ven más de las que se guardan: ninguna de esas se suelta.
    #[test]
    fn las_que_se_ven_no_se_sueltan_aunque_no_quepan() {
        let mut m = Miniaturas::default();
        m.otra_vuelta();
        for i in 0..GUARDADAS as i64 * 2 {
            m.guardar((i, 0), Estado::Ninguna);
        }
        assert_eq!(m.hechas.len(), GUARDADAS * 2);
        m.otra_vuelta();
        m.guardar((-1, 0), Estado::Ninguna);
        assert!(m.hechas.len() < GUARDADAS * 2 && m.hechas.contains_key(&(-1, 0)));
    }

    #[test]
    fn no_se_guardan_sin_fin_y_se_va_la_que_hace_mas_que_no_se_ve() {
        let mut m = Miniaturas::default();
        for i in 0..=GUARDADAS as i64 {
            m.vuelta.set(i as u64);
            m.guardar((i, 0), Estado::Ninguna);
        }
        assert!(m.hechas.len() <= GUARDADAS);
        assert!(!m.hechas.contains_key(&(0, 0)));
        assert!(m.hechas.contains_key(&(GUARDADAS as i64, 0)));
    }
}
