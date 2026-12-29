//! Qué se ve de una descarga: si trae vídeo o audio, y cuál de sus archivos se abre.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use undaload_engines::detalle::Archivo;
use undaload_engines::servidores::es_de_servidor;
use undaload_engines::store::Vista;
use undaload_engines::{EngineKind, EstadoDescarga};

use super::seguir::{es_muestra, natural, siguiente_de};
use super::{abrir, abrir_en_su_sitio, es_audio, es_video};
use crate::errores::Sujeto;
use crate::formato;
use crate::runtime::Evento;
use crate::state::{Dialogo, Fila, Luego, State, Tono};

/// Un vídeo se ve y un audio se escucha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clase {
    /// Se puede llevar a la tele.
    Video,
    /// Solo suena.
    Audio,
}

impl Clase {
    /// La de un archivo, si se puede abrir aquí.
    pub fn de(ruta: &Path) -> Option<Self> {
        if es_video(ruta) || undaload_engines::disco::es_de_video(ruta) {
            Some(Self::Video)
        } else if es_audio(ruta) {
            Some(Self::Audio)
        } else {
            None
        }
    }

    /// La de lo que más ocupa, que es lo que da nombre a la descarga: una película con su banda
    /// sonora se ve, y un disco con un videoclip se escucha.
    pub fn que_manda<'a>(
        archivos: impl IntoIterator<Item = (usize, &'a Path, u64)>,
    ) -> Option<Self> {
        archivos
            .into_iter()
            .filter_map(|(_, ruta, tamano)| Some((tamano, Self::de(ruta)?)))
            .max_by_key(|(tamano, _)| *tamano)
            .map(|(_, clase)| clase)
    }

    /// Lo que pone el botón.
    pub fn verbo(self) -> &'static str {
        match self {
            Self::Video => t!("Ver"; "un vídeo"),
            Self::Audio => t!("Escuchar"),
        }
    }
}

/// Una descarga que se ha pedido ver, mientras se mira qué trae.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PorAbrir {
    /// Descarga.
    pub id: String,
    /// Es para la tele.
    pub en_tele: bool,
    /// El archivo, si se ha elegido uno.
    pub indice: Option<usize>,
    /// Va detrás de lo que se está viendo: se abre donde esté, a pantalla completa o en pequeño.
    pub en_su_sitio: bool,
    /// Ya se ha dicho que siga por donde iba: no se vuelve a preguntar.
    pub de_corrido: bool,
    /// Sigue solo a algo que se abrió en privado: tampoco se apunta.
    pub en_privado: bool,
    /// El archivo, si se sabe dónde está y no su número.
    pub ruta: Option<PathBuf>,
    /// En su propia ventana, sin tocar lo que se esté viendo.
    pub en_otra: bool,
    /// En qué segundo empieza, esté por donde esté.
    pub en_segundo: Option<u32>,
}

impl PorAbrir {
    /// El que toque de esa descarga.
    pub fn de(id: &str, en_tele: bool) -> Self {
        Self {
            id: id.to_owned(),
            en_tele,
            indice: None,
            en_su_sitio: false,
            de_corrido: false,
            en_privado: false,
            ruta: None,
            en_otra: false,
            en_segundo: None,
        }
    }
}

/// El archivo que abre «Ver» cuando la descarga trae varios: el último que se estaba viendo; si ya
/// se vio entero, el que le sigue; y si no, el primero de los grandes. Así una serie empieza por su
/// primer capítulo y una película no abre por un tráiler.
fn cual(archivos: &[Archivo], ultima: Option<(usize, Vista)>) -> Option<&Archivo> {
    let por_indice = |i: usize| archivos.iter().find(|a| a.indice == i && a.elegido);
    if let Some((i, vista)) = ultima
        && let Some(visto) = por_indice(i)
        && let Some(clase) = Clase::de(&visto.ruta)
    {
        if vista.segundo > 0.0 {
            return Some(visto);
        }
        // Un disco se vuelve a oír desde el principio.
        if clase == Clase::Video
            && let Some(siguiente) = siguiente_de(i, archivos)
        {
            return por_indice(siguiente.indice);
        }
    }
    let manda = Clase::que_manda(sirven(archivos))?;
    let suyos = || {
        archivos
            .iter()
            .filter(|a| a.elegido && Clase::de(&a.ruta) == Some(manda))
    };
    let mayor = suyos().map(|a| a.tamano).max()?;
    suyos().filter(|a| a.tamano >= mayor / 2).min_by_key(|a| {
        let ruta = a.ruta.to_string_lossy();
        (es_muestra(&a.ruta), natural(&formato::llano(&ruta)))
    })
}

fn sirven(archivos: &[Archivo]) -> impl Iterator<Item = (usize, &Path, u64)> {
    archivos
        .iter()
        .filter(|a| a.elegido)
        .map(|a| (a.indice, a.ruta.as_path(), a.tamano))
}

/// Si se puede ver u oír ya desde aquí.
pub fn que_ver(s: &State, f: &Fila) -> Option<Clase> {
    if !crate::descarga::se_puede_ver(s, f) {
        return None;
    }
    // Lo que baja de una web se llama de otra forma en el disco hasta que está entero.
    let clase = |r: &str| Clase::de(Path::new(r));
    let suya = || {
        let ruta = f.ruta.as_deref().and_then(clase);
        let por_su_nombre = !f.terminada() && f.motor != EngineKind::Rqbit;
        ruta.or_else(|| clase(&f.nombre).filter(|_| por_su_nombre))
    };
    s.para_ver.get(&f.id).copied().or_else(suya)
}

/// Abre lo que toca de una descarga sin salir de donde se esté, aquí o para la tele.
pub fn ver_descarga(s: &mut State, id: &str, en_tele: bool) {
    let Some(f) = s.filas().into_iter().find(|f| f.id == id) else {
        return;
    };
    crate::sin_ver::visto(s, id);
    s.por_abrir = Some(PorAbrir::de(id, en_tele));
    pedir_archivos(s, f);
}

/// Abre un archivo concreto. Lo que ha hecho la app a partir de la descarga se reconoce por su ruta, que
/// es entera: su número cambia al volver a listarlo.
pub fn ver_archivo(s: &mut State, id: &str, indice: usize, ruta: PathBuf) {
    let fila = s.fila_por_id(id);
    if indice >= HECHOS {
        if fila.is_some_and(|f| va_en_su_carpeta(&f, &ruta)) {
            ver_de_descarga(s, id, &ruta);
        } else {
            ver_hecho(s, id, ruta, false);
        }
        return;
    }
    let Some(f) = fila else {
        return;
    };
    s.por_abrir = Some(PorAbrir {
        indice: Some(indice),
        ..PorAbrir::de(id, false)
    });
    pedir_archivos(s, f);
}

/// Abre un archivo de una descarga del que se sabe dónde está en el disco.
pub fn ver_de_descarga(s: &mut State, id: &str, ruta: &Path) {
    let Some(f) = s.fila_por_id(id) else {
        return;
    };
    s.por_abrir = Some(PorAbrir {
        ruta: Some(ruta.to_owned()),
        ..PorAbrir::de(id, false)
    });
    pedir_archivos(s, f);
}

/// Con qué empieza el identificador de un archivo de la persona, que no es de ninguna descarga. Detrás va
/// su ruta.
pub use undaload_engines::store::SUYO;

/// El identificador con el que se ve un archivo de la persona.
pub(super) fn de_suyo(ruta: &Path) -> String {
    format!("{SUYO}{}", ruta.display())
}

/// Abre un vídeo o un audio de la persona. Detrás va lo que haya a su lado.
pub fn ver_suyo(s: &mut State, ruta: &Path) {
    pedir(
        s,
        PorAbrir {
            ruta: Some(ruta.to_owned()),
            ..PorAbrir::de(&de_suyo(ruta), false)
        },
    );
}

/// Lo mismo, y sigue por donde iba sin preguntar.
pub fn seguir_suyo(s: &mut State, ruta: &Path) {
    ver_suyo(s, ruta);
    if let Some(p) = &mut s.por_abrir {
        p.de_corrido = true;
    }
}

/// Abre un vídeo en ese segundo, sin preguntar por dónde iba. Si es el que se está viendo, va allí.
pub fn ver_en_segundo(s: &mut State, descarga: Option<&str>, ruta: &Path, segundo: u32) {
    let id = match descarga {
        Some(id) if s.fila_por_id(id).is_some() => id.to_owned(),
        _ => de_suyo(ruta),
    };
    let abierto =
        |v: &super::Viendo| v.fase == super::Fase::Abierto && v.id == id && v.ruta == ruta;
    if s.viendo.as_ref().is_some_and(abierto) {
        if s.flotante.is_some() {
            super::volver(s);
        }
        super::ir_a(s, f64::from(segundo), true);
        return;
    }
    pedir(
        s,
        PorAbrir {
            ruta: Some(ruta.to_owned()),
            en_segundo: Some(segundo),
            ..PorAbrir::de(&id, false)
        },
    );
}

/// Abre un vídeo en su propia ventana, a la vez que lo que se esté viendo. Sin descarga, es de la persona.
pub fn ver_en_otra(s: &mut State, descarga: Option<&str>, ruta: Option<&Path>) {
    let id = match (descarga, ruta) {
        (Some(id), _) => id.to_owned(),
        (None, Some(ruta)) => de_suyo(ruta),
        (None, None) => return,
    };
    pedir(
        s,
        PorAbrir {
            ruta: ruta.map(Path::to_owned),
            en_otra: true,
            ..PorAbrir::de(&id, false)
        },
    );
}

/// Pide lo que haga falta para abrir algo, sea de una descarga o de la persona. Dice si sigue estando en la lista.
pub(super) fn pedir(s: &mut State, que: PorAbrir) -> bool {
    let (id, ruta) = (que.id.clone(), que.ruta.clone());
    let suya = ruta.filter(|_| id.starts_with(SUYO));
    if let Some(ruta) = suya {
        s.por_abrir = Some(que);
        mirar_al_lado(s, id, ruta);
        return true;
    }
    let Some(f) = s.fila_por_id(&id) else {
        return false;
    };
    s.por_abrir = Some(que);
    pedir_archivos(s, f);
    true
}

fn mirar_al_lado(s: &State, id: String, ruta: PathBuf) {
    let buzon = s.entorno.buzon();
    if es_de_servidor(&ruta) {
        let motores = s.entorno.motores();
        s.entorno.lanzar(async move {
            let suyos = tokio::task::spawn_blocking(move || motores.al_lado_en_el_servidor(&ruta));
            let suyos = suyos.await.ok().and_then(Result::ok).unwrap_or_default();
            let mut archivos = numerados(suyos);
            // Siempre el mismo número: con él se recuerda por dónde se iba, aunque lleguen más.
            for a in &mut archivos {
                a.indice = indice_en_su_carpeta(&a.ruta);
            }
            buzon.enviar(Evento::Archivos(id, Ok(archivos)));
        });
        return;
    }
    s.entorno.lanzar(async move {
        let archivos = tokio::task::spawn_blocking(move || {
            let carpeta = ruta.parent().map(Path::to_owned);
            let mut al_lado = crate::visor::recorrer(carpeta.as_slice(), 0);
            al_lado.retain(|(r, _)| Clase::de(r).is_some());
            // Se ha pedido ese, aunque macOS no deje mirar su carpeta, esté oculto o sea un enlace.
            if !al_lado.iter().any(|(r, _)| *r == ruta)
                && let Ok(datos) = ruta.metadata()
                && datos.is_file()
            {
                al_lado.push((ruta, datos));
            }
            al_lado.sort_by(|(a, _), (b, _)| a.cmp(b));
            numerados(al_lado.into_iter().map(|(r, datos)| (r, datos.len())))
        })
        .await
        .unwrap_or_default();
        buzon.enviar(Evento::Archivos(id, Ok(archivos)));
    });
}

/// Como [`ver_archivo`], y sigue por donde iba sin preguntar.
pub fn seguir_archivo(s: &mut State, id: &str, indice: usize, ruta: PathBuf) {
    ver_archivo(s, id, indice, ruta);
    if let Some(p) = &mut s.por_abrir {
        p.de_corrido = true;
        return;
    }
    // De lo que es un solo archivo ya se está abriendo.
    if let Some(v) = s.viendo.as_mut().filter(|v| v.id == id) {
        v.de_corrido = true;
    }
}

/// ¿Es uno de los de una carpeta que no es un torrent?
fn va_en_su_carpeta(f: &Fila, ruta: &Path) -> bool {
    let suya = f.ruta.as_deref().map(Path::new);
    f.motor != EngineKind::Rqbit && suya.is_some_and(|c| c != ruta && ruta.starts_with(c))
}

/// Los de una carpeta que no es un torrent, como la que manda otro aparato de casa: todos los que caben en un envío.
/// Si la persona ha metido más, el que se busca está. Cada uno lleva siempre el mismo número, aunque luego haya más.
fn dentro_de(carpeta: &Path, buscado: Option<&Path>) -> Vec<Archivo> {
    let mut rutas = rutas_en(carpeta, undaload_casa::MAX_ARCHIVOS);
    if let Some(b) = buscado.filter(|b| b.starts_with(carpeta))
        && !rutas.iter().any(|(r, _)| r == b)
        && let Ok(datos) = b.symlink_metadata()
        && datos.is_file()
    {
        rutas.push((b.to_owned(), datos.len()));
    }
    let mut suyos = numerados(rutas);
    for a in &mut suyos {
        a.indice = indice_en_su_carpeta(&a.ruta);
    }
    suyos
}

fn pedir_archivos(s: &mut State, f: Fila) {
    let id = f.id;
    if f.motor != EngineKind::Rqbit {
        let sin_clase =
            |r: &PathBuf| f.estado == EstadoDescarga::Completada && Clase::de(r).is_none();
        let puede_ser_carpeta = f.ruta.as_ref().map(PathBuf::from).filter(sin_clase);
        // Casi todo lo demás es un solo archivo, y ya se sabe cuál.
        let suelto = Archivo {
            indice: 0,
            ruta: match f.ruta.filter(|r| Clase::de(Path::new(r)).is_some()) {
                Some(ruta) => ruta.into(),
                None => f.nombre.into(),
            },
            tamano: f.tamano.unwrap_or_default(),
            bajado: f.tamano.unwrap_or_default(),
            elegido: true,
            prioritario: false,
            recuperable: None,
        };
        let Some(carpeta) = puede_ser_carpeta else {
            recibir_archivos(s, &id, Ok(vec![suelto]));
            return;
        };
        let buzon = s.entorno.buzon();
        let buscado = s.por_abrir.as_ref().and_then(|p| p.ruta.clone());
        s.entorno.lanzar(async move {
            let mirar = move || {
                let es = carpeta.is_dir();
                es.then(|| dentro_de(&carpeta, buscado.as_deref()))
            };
            let dentro = tokio::task::spawn_blocking(mirar).await.ok().flatten();
            let archivos = dentro.unwrap_or_else(|| vec![suelto]);
            buzon.enviar(Evento::Archivos(id, Ok(archivos)));
        });
        return;
    }
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let archivos = motores
            .detalle(&id)
            .await
            .map(|d| d.archivos)
            .or_else(|e| motores.archivos_en_el_disco(&id).map_err(|_| e))
            .map_err(|e| undaload_engines::fallos::frase(e.as_ref()));
        buzon.enviar(Evento::Archivos(id, archivos));
    });
}

/// Desde aquí se numeran los archivos que ha hecho la app a partir de una descarga: así no se confunde
/// por dónde se dejó cada uno con los de la propia descarga.
const HECHOS: usize = 1 << 32;
const MAX_HECHOS: usize = 5_000;

/// El número de un archivo del que solo se sabe la ruta. Es siempre el mismo, para que se recuerde por dónde
/// se iba.
pub(super) fn indice_de_ruta(ruta: &Path) -> usize {
    numero_de(ruta, 8)
}

/// Lo mismo para los de una carpeta, que se listan juntos. Más largo: con ocho cifras, entre veinte mil sería fácil que
/// dos llevaran el mismo y se abriera el que no es.
pub(crate) fn indice_en_su_carpeta(ruta: &Path) -> usize {
    numero_de(ruta, 13)
}

fn numero_de(ruta: &Path, cifras: usize) -> usize {
    let huella = undaload_engines::hash::sha256_bytes(ruta.as_os_str().as_encoded_bytes());
    let corta = usize::from_str_radix(&huella[..cifras], 16).unwrap_or_default();
    HECHOS + MAX_HECHOS + corta
}

/// Dónde están los archivos hechos por la app, por su número.
pub(super) fn rutas_de_hechos(archivos: &[Archivo]) -> HashMap<usize, PathBuf> {
    archivos
        .iter()
        .filter(|a| a.indice >= HECHOS)
        .map(|a| (a.indice, a.ruta.clone()))
        .collect()
}

/// Abre lo que la app ha sacado de una descarga: un vídeo convertido o una carpeta ordenada.
pub fn ver_hecho(s: &mut State, id: &str, ruta: PathBuf, en_tele: bool) {
    s.por_abrir = Some(PorAbrir::de(id, en_tele));
    let (buzon, id) = (s.entorno.buzon(), id.to_owned());
    s.entorno.lanzar(async move {
        let archivos = tokio::task::spawn_blocking(move || hechos_en(&ruta))
            .await
            .unwrap_or_default();
        buzon.enviar(Evento::Archivos(id, Ok(archivos)));
    });
}

fn hechos_en(raiz: &Path) -> Vec<Archivo> {
    numerados(rutas_en(raiz, MAX_HECHOS))
}

/// Los archivos que hay en una carpeta y por debajo, por orden, con lo que ocupan. Con más de `tope`, los primeros que
/// salgan. Un archivo suelto es él.
fn rutas_en(raiz: &Path, tope: usize) -> Vec<(PathBuf, u64)> {
    let mut rutas = Vec::new();
    let mut carpetas = Vec::new();
    // Los enlaces no se siguen: pueden llevar fuera, o dar vueltas.
    let mut mirar = |ruta: PathBuf, carpetas: &mut Vec<PathBuf>| {
        match ruta.symlink_metadata() {
            Ok(d) if d.is_dir() && carpetas.len() < tope => carpetas.push(ruta),
            Ok(d) if d.is_file() => rutas.push((ruta, d.len())),
            _ => {}
        }
        rutas.len() < tope
    };
    let mut caben = mirar(raiz.to_owned(), &mut carpetas);
    while caben && let Some(carpeta) = carpetas.pop() {
        let mut dentro = std::fs::read_dir(carpeta).into_iter().flatten().flatten();
        caben = dentro.all(|e| mirar(e.path(), &mut carpetas));
    }
    rutas.sort();
    rutas
}

/// Lo que no viene en ninguna descarga, con números que no se confunden con los de una.
fn numerados(rutas: impl IntoIterator<Item = (PathBuf, u64)>) -> Vec<Archivo> {
    rutas
        .into_iter()
        .enumerate()
        .map(|(n, (ruta, tamano))| Archivo {
            indice: HECHOS + n,
            ruta,
            tamano,
            bajado: tamano,
            elegido: true,
            prioritario: false,
            recuperable: None,
        })
        .collect()
}

/// Ha llegado lo que trae la descarga que se pidió ver. Si entre tanto se pidió otra, no
/// vale. Dice si se ha abierto algo.
pub(crate) fn recibir_archivos(
    s: &mut State,
    id: &str,
    archivos: Result<Vec<Archivo>, String>,
) -> bool {
    let Some(PorAbrir {
        en_tele,
        indice,
        en_su_sitio,
        de_corrido,
        en_privado,
        ruta: buscada,
        en_otra,
        en_segundo,
        ..
    }) = s.por_abrir.take_if(|p| p.id == id)
    else {
        return false;
    };
    let archivos = match archivos {
        Ok(archivos) => archivos,
        Err(motivo) => {
            s.avisar(Tono::Mal(Sujeto::descarga(id)), motivo);
            return false;
        }
    };
    let ultima = s.entorno.motores().store().ultima_vista(id).ok().flatten();
    let pedido = indice.and_then(|i| archivos.iter().find(|a| a.indice == i && a.elegido));
    // El motor da la ruta desde la carpeta de la descarga; la que se busca es entera.
    let la_buscada = |b: &PathBuf| archivos.iter().find(|a| a.elegido && b.ends_with(&a.ruta));
    if let Some(b) = &buscada
        && la_buscada(b).is_none()
    {
        let descarga = (!id.starts_with(SUYO)).then_some(id);
        crate::movido::decir(s, descarga, b);
        return false;
    }
    let Some((indice, ruta)) = pedido
        .or_else(|| buscada.as_ref().and_then(la_buscada))
        .or_else(|| cual(&archivos, ultima))
        .map(|a| (a.indice, a.ruta.clone()))
    else {
        s.avisar(
            Tono::Mal(Sujeto::descarga(id)),
            t!("Ahí no hay ningún vídeo ni audio que abrir"),
        );
        return false;
    };
    if en_otra {
        return super::abrir_en_otra(s, id, indice, &ruta, archivos);
    }
    if en_su_sitio && s.viendo.is_some() {
        abrir_en_su_sitio(s, id, indice, &ruta, archivos);
    } else {
        abrir(s, id, indice, &ruta, archivos);
    }
    // Lo que se estuviera viendo sigue mientras se pregunta por esta.
    let suyo = s.cuadros_mut().find_map(|d| match d {
        Dialogo::SinGarantias {
            id: de,
            luego: Luego::Ver { en_tele, .. },
            ..
        } if de == id => Some(en_tele),
        _ => None,
    });
    if let Some(tele) = suyo {
        *tele = en_tele;
        return true;
    }
    let Some(v) = s.viendo.as_mut().filter(|v| v.id == id) else {
        return false;
    };
    // Lo que sigue a algo que se veía en una tele ya viene pedido para ella.
    v.a_la_tele |= en_tele;
    v.de_corrido = de_corrido;
    v.en_privado |= en_privado;
    if let Some(seg) = en_segundo {
        v.desde = f64::from(seg);
        v.reanuda = true;
    }
    v.pedida = s.tele_dicha.take().filter(|_| en_tele);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_engines::EstadoDescarga;

    fn archivo(indice: usize, ruta: &str, tamano: u64) -> Archivo {
        Archivo {
            indice,
            ruta: ruta.into(),
            tamano,
            bajado: 0,
            elegido: true,
            prioritario: false,
            recuperable: None,
        }
    }

    fn en(segundo: f64) -> Vista {
        Vista {
            segundo,
            retraso: 0.0,
        }
    }

    #[test]
    fn de_una_pelicula_se_abre_ella_y_de_una_serie_el_capitulo_que_toca() {
        let pelicula = [
            archivo(0, "Extras/Avance.mkv", 40),
            archivo(1, "Película.sample.mkv", 5),
            archivo(2, "Película.mkv", 900),
            archivo(3, "Banda sonora/01.flac", 30),
        ];
        assert_eq!(cual(&pelicula, None).map(|a| a.indice), Some(2));

        let mut serie = vec![
            archivo(0, "Serie.S01E10.mkv", 100),
            archivo(1, "Serie.S01E02.mkv", 90),
            archivo(2, "Serie.S01E01.mkv", 80),
        ];
        let toca = |s: &[Archivo], ultima| cual(s, ultima).map(|a| a.indice);
        assert_eq!(toca(&serie, None), Some(2), "el primero, no el mayor");
        assert_eq!(toca(&serie, Some((1, en(300.0)))), Some(1), "a medias");
        assert_eq!(toca(&serie, Some((1, en(0.0)))), Some(0), "ya visto");
        assert_eq!(toca(&serie, Some((0, en(0.0)))), Some(2), "era el último");
        serie[2].elegido = false;
        assert_eq!(toca(&serie, None), Some(1), "ese no se baja");
    }

    #[test]
    fn un_disco_se_escucha_desde_el_principio() {
        let disco = [
            archivo(0, "10 Fin.flac", 60),
            archivo(1, "2 Dos.flac", 50),
            archivo(2, "1 Uno.flac", 55),
            archivo(3, "Videoclip.mp4", 20),
        ];
        assert_eq!(Clase::que_manda(sirven(&disco)), Some(Clase::Audio));
        assert_eq!(cual(&disco, None).map(|a| a.indice), Some(2));
        assert_eq!(cual(&disco, Some((1, en(0.0)))).map(|a| a.indice), Some(2));
        assert_eq!(cual(&[archivo(0, "leeme.txt", 1)], None), None);
    }

    fn con(id: &str, motor: EngineKind, estado: EstadoDescarga, progreso: f64) -> State {
        let bajada = undaload_engines::Transferencia {
            infohash: id.into(),
            nombre: "Faena".into(),
            progreso,
            estado,
            tamano: Some(40_000_000),
            motor,
            velocidad: None,
            restante: None,
            ruta: Some("/tmp/Faena.mkv".into()),
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        };
        State {
            transferencias: vec![bajada],
            ..State::default()
        }
    }

    fn carpeta_con(nombre: &str, cuantos: usize) -> PathBuf {
        let c = std::env::temp_dir().join(format!("undaload-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&c);
        std::fs::create_dir_all(&c).unwrap();
        let c = c.canonicalize().unwrap();
        for i in 0..cuantos {
            std::fs::write(c.join(format!("IMG_{i:05}.mp4")), b"v").unwrap();
        }
        c
    }

    #[test]
    fn de_una_carpeta_con_de_sobra_salen_los_que_caben() {
        let c = carpeta_con("de-sobra", 7);
        std::fs::create_dir(c.join("dentro")).unwrap();
        std::fs::write(c.join("dentro/otro.mp4"), b"v").unwrap();
        std::os::unix::fs::symlink("/", c.join("fuera")).unwrap();
        assert_eq!(rutas_en(&c, 5).len(), 5, "todos seguidos y sin carpetas");
        let todas = rutas_en(&c, 100);
        assert_eq!(todas.len(), 8, "{todas:?}");
        assert!(todas.is_sorted() && todas.iter().all(|(r, n)| r.starts_with(&c) && *n == 1));
        assert_eq!(
            rutas_en(&c.join("dentro/otro.mp4"), 5).len(),
            1,
            "un archivo suelto"
        );
        assert!(rutas_en(&c.join("no está"), 5).is_empty());
        let _ = std::fs::remove_dir_all(c);
    }

    /// Lo más que llega de una vez, en una carpeta sin nada más. Se abre cualquiera, y también uno que se haya metido
    /// después y ya no quepa en la lista.
    #[test]
    fn con_veinte_mil_en_la_carpeta_se_abre_cualquiera() {
        let tope = undaload_casa::MAX_ARCHIVOS;
        let c = carpeta_con("veinte-mil", tope);
        let mut s = con(
            "casa:7",
            EngineKind::Directa,
            EstadoDescarga::Completada,
            100.0,
        );
        s.transferencias[0].ruta = Some(c.clone());
        let abrir_y_ver = |s: &mut State, ruta: &Path| {
            let reloj = std::time::Instant::now();
            ver_de_descarga(s, "casa:7", ruta);
            loop {
                if let Some(Evento::Archivos(id, archivos)) = s.entorno.siguiente_evento() {
                    let listado = reloj.elapsed();
                    let reloj = std::time::Instant::now();
                    recibir_archivos(s, &id, archivos);
                    println!("listar {listado:?}, abrir {:?}", reloj.elapsed());
                    break;
                }
                assert!(reloj.elapsed().as_secs() < 60, "no contesta");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let v = s.viendo.as_ref();
            let v = v.unwrap_or_else(|| panic!("{ruta:?}: {:?}", s.aviso));
            assert_eq!(v.ruta, ruta);
            // Por su número se sirve: no puede haber otro con el mismo.
            assert_eq!(
                v.archivos.iter().filter(|a| a.indice == v.indice).count(),
                1
            );
            v.archivos.len()
        };
        for i in [0, 9_999, tope - 1] {
            let ruta = c.join(format!("IMG_{i:05}.mp4"));
            assert_eq!(abrir_y_ver(&mut s, &ruta), tope);
        }
        let numeros: std::collections::HashSet<usize> = s
            .viendo
            .as_ref()
            .unwrap()
            .archivos
            .iter()
            .map(|a| a.indice)
            .collect();
        assert_eq!(numeros.len(), tope);
        std::fs::write(c.join("La que sobra.mp4"), b"v").unwrap();
        let listadas = dentro_de(&c, None);
        assert_eq!(listadas.len(), tope);
        let hay: std::collections::HashSet<&Path> =
            listadas.iter().map(|a| a.ruta.as_path()).collect();
        let fuera = std::fs::read_dir(&c).unwrap().map(|e| e.unwrap().path());
        let fuera = fuera
            .into_iter()
            .find(|r| !hay.contains(r.as_path()))
            .unwrap();
        assert_eq!(abrir_y_ver(&mut s, &fuera), tope + 1);
        let _ = std::fs::remove_dir_all(c);
    }

    #[test]
    fn se_ofrece_ver_lo_que_de_verdad_se_puede_abrir() {
        use EngineKind::{Amule, Directa, Rqbit};
        use EstadoDescarga::{Completada, Descargando, EnCola, Error, Pausada};
        let hay = |motor, estado, progreso| {
            let s = con("aa", motor, estado, progreso);
            que_ver(&s, &s.filas()[0])
        };
        for (motor, estado, progreso, se_ve) in [
            (Rqbit, Descargando, 3.0, true),
            (Rqbit, Pausada, 60.0, false),
            (Rqbit, Pausada, 100.0, true),
            (Rqbit, EnCola, 0.0, false),
            (Rqbit, Error, 50.0, false),
            (Directa, Descargando, 50.0, true),
            (Directa, Descargando, 0.0, false),
            (Directa, Pausada, 50.0, false),
            (Amule, Descargando, 50.0, true),
            (Amule, Descargando, 0.0, false),
            (EngineKind::Video, Descargando, 50.0, false),
            (Directa, Completada, 100.0, true),
            (Amule, Completada, 100.0, true),
        ] {
            let esperado = se_ve.then_some(Clase::Video);
            assert_eq!(
                hay(motor, estado, progreso),
                esperado,
                "{motor:?} {estado:?}"
            );
        }

        // Lo que solo está en el registro, con su motor parado: el archivo sigue en el disco.
        for motor in [Rqbit, Amule] {
            let mut s = con("aa", motor, Completada, 100.0);
            let t = s.transferencias.remove(0);
            s.registro = vec![undaload_engines::store::Descarga {
                infohash: t.infohash,
                nombre: t.nombre,
                motor,
                estado: Completada,
                progreso: 100.0,
                tamano: t.tamano,
                ruta: t.ruta.map(|r| r.display().to_string()),
            }];
            assert_eq!(que_ver(&s, &s.filas()[0]), Some(Clase::Video), "{motor:?}");
        }

        let mut s = con("aa", Rqbit, Completada, 100.0);
        // Lo que dice el motor manda sobre la extensión de la carpeta.
        s.para_ver.insert("aa".into(), Clase::Audio);
        assert_eq!(que_ver(&s, &s.filas()[0]), Some(Clase::Audio));
        let malo = undaload_engines::verificacion::Resumen {
            aislados: vec!["Faena.mkv".into()],
            ..Default::default()
        };
        let veredicto = crate::state::Verificacion::Hecha(malo);
        s.verificaciones.insert("aa".into(), veredicto);
        assert_eq!(que_ver(&s, &s.filas()[0]), None);
    }

    /// Con una puesta se pide otra, que el análisis no da por buena, en la tele.
    #[test]
    fn preguntar_por_una_no_toca_la_que_se_esta_viendo() {
        let mut s = con("aa", EngineKind::Directa, EstadoDescarga::Completada, 100.0);
        let mut otra = s.transferencias[0].clone();
        otra.infohash = "bb".into();
        s.transferencias.push(otra);
        for id in ["aa", "bb"] {
            let limpia = crate::state::Verificacion::Hecha(Default::default());
            s.verificaciones.insert(id.into(), limpia);
        }
        let dudosa = crate::state::Verificacion::Fallo("sin antivirus".into());
        s.verificaciones.insert("bb".into(), dudosa);
        ver_descarga(&mut s, "aa", false);
        ver_descarga(&mut s, "bb", true);
        let v = s.viendo.as_ref().expect("la primera sigue");
        assert!(v.id == "aa" && !v.a_la_tele);
        let Some(Dialogo::SinGarantias { id, luego, .. }) = s.dialogo.take() else {
            panic!("no pregunta");
        };
        assert!(matches!(luego, Luego::Ver { en_tele: true, .. }));
        super::super::ver_a_sabiendas(&mut s, id, luego);
        let v = s.viendo.as_ref().expect("la segunda");
        assert!(v.id == "bb" && v.a_la_tele);
    }

    #[test]
    fn solo_se_abre_lo_ultimo_que_se_pidio() {
        let mut s = con("aa", EngineKind::Rqbit, EstadoDescarga::Descargando, 5.0);
        ver_descarga(&mut s, "aa", true);
        s.por_abrir = Some(PorAbrir::de("bb", false));
        recibir_archivos(&mut s, "aa", Ok(vec![archivo(0, "a.mkv", 1)]));
        assert!(s.viendo.is_none(), "ya se había pedido otra");
        let trae = vec![archivo(0, "leeme.txt", 1), archivo(4, "b.mkv", 9)];
        recibir_archivos(&mut s, "bb", Ok(trae));
        assert_eq!(s.viendo.as_ref().map(|v| v.indice), Some(4));
        assert!(s.por_abrir.is_none());

        s.viendo = None;
        s.por_abrir = Some(PorAbrir::de("aa", true));
        recibir_archivos(&mut s, "aa", Ok(vec![archivo(0, "leeme.txt", 1)]));
        assert!(s.viendo.is_none() && s.aviso.is_some());
        s.por_abrir = Some(PorAbrir::de("aa", true));
        recibir_archivos(&mut s, "aa", Ok(vec![archivo(0, "a.mkv", 1)]));
        assert!(s.viendo.as_ref().is_some_and(|v| v.a_la_tele));
    }
}
