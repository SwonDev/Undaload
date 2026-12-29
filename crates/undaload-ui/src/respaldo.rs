//! La copia de la Biblioteca en otro disco: se elige una vez y se pone al día sola al conectarlo. La hace
//! `undaload_engines::respaldo`; aquí, cuándo, de qué y cómo se dice.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::Tx;
use serde::{Deserialize, Serialize};
use undaload_engines::abridor::Marcha;
use undaload_engines::respaldo::{Copia, Cuando, Fin, Fuente, Lista, NoPasa, NoVale};
use undaload_engines::volumenes;

use crate::consultor::ahora as ahora_unix;
use crate::errores::Sujeto;
use crate::formato;
use crate::runtime;
use crate::state::{State, Tono};

const DIA: i64 = 24 * 3600;
/// Cada cuánto se mira si está el disco.
const RONDA: Duration = Duration::from_secs(10);
/// Con el disco siempre puesto, cada cuánto se copia.
const CADA: i64 = DIA;
/// Quitarlo y ponerlo enseguida no es motivo para volver a mirarlo todo.
const RECIENTE: i64 = 3600;
/// Los días que puede pasar sin copiarse antes de decirlo, y cada cuánto se repite.
const TARDE: i64 = 14 * DIA;
const OTRA_VEZ: i64 = 7 * DIA;
/// Lo que se guarda pase lo que pase.
const GUARDA: i64 = 30 * DIA;

/// Cómo quedó la última.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Quedo {
    #[default]
    Ninguna,
    Entera,
    SinSitio,
    AMedias,
}

/// Lo que se recuerda de ella entre los ajustes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Respaldo {
    pub id: String,
    pub donde: PathBuf,
    /// Cómo se llama su disco.
    pub disco: String,
    /// Cuándo se eligió, cuándo acabó la última entera y cuándo se avisó de que no llega.
    pub desde: i64,
    pub ultima: i64,
    pub avisado: i64,
    pub quedo: Quedo,
    /// Lo que no cupo.
    pub faltan: u64,
    /// Los que su disco no admite o no se pudieron leer.
    pub no_pasan: usize,
}

/// Lo de ahora mismo.
#[derive(Debug, Default)]
pub struct Estado {
    /// Se está copiando.
    pub marcha: Option<Arc<Marcha>>,
    /// Su disco está puesto.
    pub puesta: bool,
    mirando: bool,
    mirada: Option<Instant>,
    /// Hasta dónde se ha enseñado, para no volver a pintar lo mismo.
    parte: u32,
}

/// Elige en qué disco va, y empieza.
pub(crate) fn elegir(tx: &mut Tx) {
    runtime::elegir_carpeta(tx, |s, en| {
        let suyas = lista(s)
            .fuentes
            .into_iter()
            .map(|f| f.de)
            .collect::<Vec<_>>();
        s.entorno.en_su_hilo(
            "respaldo",
            move || {
                let carpeta = t!("Copia de la Biblioteca");
                let nombres = [carpeta, t!("Biblioteca"), t!("Versiones anteriores")];
                Copia::crear(&en, nombres, &suyas)
            },
            |s, hecha| match hecha {
                Ok(copia) => estrenar(s, &copia),
                Err(no) => s.avisar(
                    Tono::Mal(Sujeto::llamado(t!("Copia de la Biblioteca"))),
                    por_que_no(no),
                ),
            },
        );
    });
}

fn por_que_no(no: NoVale) -> &'static str {
    match no {
        NoVale::MismoDisco => {
            t!(
                "Está en el mismo disco que tu Biblioteca: si falla, perderías las dos. Elige otro disco"
            )
        }
        NoVale::Dentro => {
            t!("Esa carpeta es parte de tu Biblioteca, o la tiene dentro. Elige otra")
        }
        NoVale::NoSePuede => t!("En esa carpeta no se puede escribir"),
    }
}

/// «LaCie», de «/Volumes/LaCie/Copias».
fn disco_de(ruta: &Path) -> String {
    let suyo = ruta.strip_prefix("/Volumes").unwrap_or(ruta);
    let suyo = suyo
        .components()
        .next()
        .unwrap_or(std::path::Component::CurDir);
    suyo.as_os_str().to_string_lossy().into_owned()
}

fn estrenar(s: &mut State, copia: &Copia) {
    let nueva = Respaldo {
        id: copia.id().to_owned(),
        donde: copia.ruta().to_owned(),
        disco: disco_de(copia.ruta()),
        desde: ahora_unix(),
        ..Respaldo::default()
    };
    runtime::preferir(s, |p| p.respaldo = Some(nueva));
    s.respaldo.puesta = true;
    empezar(s, copia.clone());
}

/// Deja de hacerse. Lo copiado se queda donde está.
pub(crate) fn dejar(s: &mut State) {
    parar(s);
    s.respaldo = Estado::default();
    runtime::preferir(s, |p| p.respaldo = None);
    s.avisar(
        Tono::Bien,
        t!("Ya no se copia. Lo copiado se queda en su disco"),
    );
}

pub(crate) fn parar(s: &State) {
    if let Some(marcha) = &s.respaldo.marcha {
        marcha.parar();
    }
}

/// Ahora, sin esperar a que toque.
pub(crate) fn ya(s: &mut State) {
    buscar(s, |s, hallada| match hallada {
        Some(copia) => empezar(s, copia),
        None => s.respaldo.puesta = false,
    });
}

pub(crate) fn ver(s: &State, tx: &mut Tx) {
    let Some(r) = &s.preferencias.respaldo else {
        return;
    };
    if let Err(e) = tx.reveal_path(&r.donde) {
        undaload_sistema::diario::anotar("respaldo", e);
    }
}

fn buscar(s: &State, seguir: impl FnOnce(&mut State, Option<Copia>) + Send + 'static) {
    let Some(r) = &s.preferencias.respaldo else {
        return;
    };
    let (id, donde) = (r.id.clone(), r.donde.clone());
    s.entorno.en_su_hilo(
        "respaldo",
        move || Copia::buscar(&id, &donde, &volumenes::enchufados()),
        seguir,
    );
}

/// Las carpetas de la Biblioteca y lo suelto que se ha bajado. Lo privado no sale de la app, y lo que el análisis no ha dado
/// por bueno no se lleva a otro disco.
fn lista(s: &State) -> Lista {
    let b = &s.biblioteca;
    let mut nombres = BTreeSet::new();
    let mut fuentes: Vec<Fuente> = Vec::new();
    let mut fuera = BTreeSet::new();
    for (ruta, _) in &b.carpetas {
        let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
        let mut suyo = nombre.clone().into_owned();
        for n in 2.. {
            if nombres.insert(suyo.to_lowercase()) {
                break;
            }
            suyo = format!("{nombre} {n}");
        }
        fuentes.push(Fuente {
            de: ruta.clone(),
            a: suyo,
        });
    }
    let de_descargas = t!("Descargas");
    for f in b.fichas.iter() {
        let e = &f.e;
        if undaload_engines::servidores::es_de_servidor(&e.ruta) || e.tirado != 0 || e.falta {
            continue;
        }
        if e.privado || (e.bajado && e.acceso != crate::biblioteca::LIMPIO) {
            fuera.insert(e.ruta.clone());
        } else if !b.carpetas.iter().any(|(c, _)| e.ruta.starts_with(c)) {
            let general = b.general.as_deref();
            let dentro = general.and_then(|g| e.ruta.strip_prefix(g).ok());
            let suyo = dentro.or(e.ruta.file_name().map(Path::new));
            if let Some(suyo) = suyo.and_then(Path::to_str) {
                fuentes.push(Fuente {
                    de: e.ruta.clone(),
                    a: format!("{de_descargas}/{suyo}"),
                });
            }
        }
    }
    Lista { fuentes, fuera }
}

/// «2026-12-29 07.40».
fn escrita(unix: i64) -> String {
    let (dia, hora) = formato::dia_y_hora(unix);
    format!("{dia} {:0>5}", hora.replace(':', "."))
}

fn empezar(s: &mut State, copia: Copia) {
    if s.respaldo.marcha.is_some() || !s.biblioteca.cargada {
        return;
    }
    s.respaldo.puesta = true;
    let marcha = Arc::new(Marcha::default());
    s.respaldo.marcha = Some(marcha.clone());
    let lista = lista(s);
    let ahora = ahora_unix();
    let (dicho, desde) = (escrita(ahora), escrita(ahora - GUARDA));
    let mia = copia.clone();
    s.entorno.en_su_hilo(
        "respaldo",
        move || {
            let cuando = Cuando {
                ahora: &dicho,
                guarda_desde: &desde,
            };
            copia.hacer(&lista, cuando, &marcha)
        },
        move |s, fin| acabada(s, &mia, &fin),
    );
    runtime::desvelar_si_toca(s);
}

fn acabada(s: &mut State, copia: &Copia, fin: &Fin) {
    s.respaldo.marcha = None;
    s.respaldo.parte = 0;
    runtime::desvelar_si_toca(s);
    // Si se ha dejado de copiar o se ha elegido otra mientras, ya no cuenta.
    let suya = s
        .preferencias
        .respaldo
        .as_ref()
        .filter(|r| r.id == copia.id());
    let Some(antes) = suya.cloned() else { return };
    let ahora = ahora_unix();
    let mut r = Respaldo {
        donde: copia.ruta().to_owned(),
        disco: disco_de(copia.ruta()),
        ..antes.clone()
    };
    let primera = antes.ultima == 0;
    let disco = r.disco.clone();
    let sujeto = || Tono::Mal(Sujeto::llamado(t!("Copia de la Biblioteca")));
    match fin {
        Fin::Entera(hecho) => {
            (r.ultima, r.quedo, r.faltan) = (ahora, Quedo::Entera, 0);
            r.no_pasan = hecho.no_pasan.len();
            anotar(&hecho.no_pasan);
            decir_cuales(s, copia.ruta(), &hecho.no_pasan);
            if primera {
                s.avisar(
                    Tono::Bien,
                    tf!("Tu Biblioteca ya está copiada en «{disco}»"),
                );
            }
            // Con ella, lo que la persona ha hecho en Undaload: lo visto, las colecciones y lo corregido.
            crate::copia::guardar_callada(s, copia.ruta());
        }
        Fin::SinSitio(faltan, hecho) => {
            (r.quedo, r.faltan, r.no_pasan) = (Quedo::SinSitio, *faltan, hecho.no_pasan.len());
            decir_cuales(s, copia.ruta(), &hecho.no_pasan);
            if ahora - r.avisado > OTRA_VEZ {
                r.avisado = ahora;
                let faltan = formato::tamano(*faltan);
                s.avisar(
                    sujeto(),
                    tf!("No cabe entera en «{disco}»: faltan {faltan}. Lo demás está copiado"),
                );
            }
        }
        Fin::SeHaIdo(_) => {
            r.quedo = Quedo::AMedias;
            s.respaldo.puesta = false;
            s.avisar(
                sujeto(),
                tf!("Se ha quitado «{disco}» a mitad. Lo copiado vale, y al conectarlo sigue"),
            );
        }
        Fin::Parada(_) => r.quedo = Quedo::AMedias,
    }
    runtime::preferir(s, |p| p.respaldo = Some(r));
}

/// Cuáles, sin nombres: en el diario solo consta por qué.
fn anotar(no_pasan: &BTreeMap<String, NoPasa>) {
    let mut por = BTreeMap::new();
    for no in no_pasan.values() {
        *por.entry(*no).or_insert(0_usize) += 1;
    }
    if !por.is_empty() {
        undaload_sistema::diario::anotar("respaldo", format!("no pasan: {por:?}"));
    }
}

/// Los deja escritos en la propia copia, con su motivo, para quien quiera saber cuáles son.
fn decir_cuales(s: &State, en: &Path, no_pasan: &BTreeMap<String, NoPasa>) {
    let ruta = en.join(format!("{}.txt", t!("Lo que no se ha copiado")));
    let lineas = no_pasan
        .iter()
        .map(|(cual, no)| format!("{cual}\n    {}\n", por_que_se_queda(*no)));
    let texto: String = lineas.collect();
    s.entorno.en_su_hilo(
        "respaldo",
        move || {
            let fin = if texto.is_empty() {
                std::fs::remove_file(&ruta)
            } else {
                std::fs::write(&ruta, texto)
            };
            fin.err()
                .filter(|e| e.kind() != std::io::ErrorKind::NotFound)
        },
        |_, fallo| {
            if let Some(e) = fallo {
                undaload_sistema::diario::anotar("respaldo", e);
            }
        },
    );
}

fn por_que_se_queda(no: NoPasa) -> &'static str {
    match no {
        NoPasa::EnLaNube => t!("Está en iCloud y no en este Mac"),
        NoPasa::Enlace => t!("Es un enlace a otro sitio, o el disco no admite enlaces"),
        NoPasa::Nombre => t!("El disco no admite su nombre"),
        NoPasa::Grande => t!("El disco no admite archivos de más de 4 GB"),
        NoPasa::NoSeLee => t!("No se puede leer"),
        NoPasa::DosIguales => {
            t!("Hay otro con el mismo nombre, y el disco no distingue las mayúsculas")
        }
    }
}

/// ¿Toca copiar, si acaba de aparecer o lleva puesto un rato?
fn toca(r: &Respaldo, acaba_de_ponerse: bool, ahora: i64) -> bool {
    let hace = ahora - r.ultima;
    match r.quedo {
        // Parada a mano, con el disco puesto no vuelve a empezar sola.
        Quedo::AMedias | Quedo::Ninguna => acaba_de_ponerse || hace > CADA && r.ultima > 0,
        _ if acaba_de_ponerse => hace > RECIENTE,
        _ => hace > CADA,
    }
}

/// Cuántos días lleva sin copiarse, si ya son demasiados.
pub(crate) fn dias_sin_copiarse(r: &Respaldo, ahora: i64) -> Option<i64> {
    let hace = ahora - r.ultima.max(r.desde);
    (hace > TARDE).then_some(hace / DIA)
}

/// Una vuelta de la app. Dice si hay algo que volver a pintar.
pub(crate) fn latir(s: &mut State) -> bool {
    if s.preferencias.respaldo.is_none() {
        return false;
    }
    if let Some(marcha) = &s.respaldo.marcha {
        let parte = marcha.parte().map_or(0, |p| 1 + (p * 100.0) as u32);
        let cambia = parte != s.respaldo.parte;
        s.respaldo.parte = parte;
        return cambia;
    }
    let hace_poco = s.respaldo.mirada.is_some_and(|m| m.elapsed() < RONDA);
    if hace_poco || s.respaldo.mirando || !s.biblioteca.cargada {
        return false;
    }
    (s.respaldo.mirada, s.respaldo.mirando) = (Some(Instant::now()), true);
    buscar(s, |s, hallada| {
        s.respaldo.mirando = false;
        let Some(r) = s.preferencias.respaldo.clone() else {
            return;
        };
        let ahora = ahora_unix();
        let estaba = std::mem::replace(&mut s.respaldo.puesta, hallada.is_some());
        match hallada {
            Some(copia) if toca(&r, !estaba, ahora) => empezar(s, copia),
            Some(_) => {}
            None => avisar_si_tarda(s, &r, ahora),
        }
    });
    false
}

fn avisar_si_tarda(s: &mut State, r: &Respaldo, ahora: i64) {
    let Some(dias) = dias_sin_copiarse(r, ahora) else {
        return;
    };
    if ahora - r.avisado > OTRA_VEZ {
        runtime::preferir(s, |p| {
            if let Some(r) = &mut p.respaldo {
                r.avisado = ahora;
            }
        });
        let disco = &r.disco;
        s.avisar(
            Tono::Ojo,
            tf!("Tu Biblioteca lleva {dias} días sin copiarse. Conecta «{disco}» y se copia sola"),
        );
    }
}

/// Cómo va, en una línea. Dice también si hay algo que mirar.
pub(crate) fn como_va(s: &State, r: &Respaldo) -> (String, bool) {
    let disco = &r.disco;
    if let Some(marcha) = &s.respaldo.marcha {
        let dicho = marcha.parte().map_or_else(
            || tf!("Mirando qué hay nuevo para «{disco}»…"),
            |p| tf!("Copiando en «{disco}»: {} %", (p * 100.0) as u32),
        );
        return (dicho, false);
    }
    if let Some(dias) = dias_sin_copiarse(r, ahora_unix()) {
        return (
            tf!("Lleva {dias} días sin copiarse. Conecta «{disco}» y se copia sola"),
            true,
        );
    }
    match r.quedo {
        Quedo::Ninguna | Quedo::AMedias if s.respaldo.puesta => {
            (tf!("Se quedó a medias en «{disco}»"), true)
        }
        Quedo::Ninguna | Quedo::AMedias => {
            (tf!("Se quedó a medias. Al conectar «{disco}», sigue"), true)
        }
        Quedo::SinSitio => (
            tf!(
                "En «{disco}» no cabe lo que falta: {}",
                formato::tamano(r.faltan)
            ),
            true,
        ),
        Quedo::Entera => {
            let mut dicho = tf!("Al día en «{disco}», {}", formato::fecha_y_hora(r.ultima));
            match r.no_pasan {
                0 => {}
                1 => dicho.push_str(t!(" · uno no se puede copiar")),
                n => dicho.push_str(&tf!(" · {n} no se pueden copiar")),
            }
            (dicho, false)
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const HOY: i64 = 1_798_500_000;

    fn copiada(hace: i64) -> Respaldo {
        Respaldo {
            desde: HOY - 90 * DIA,
            ultima: HOY - hace,
            quedo: Quedo::Entera,
            ..Respaldo::default()
        }
    }

    #[test]
    fn se_copia_al_conectarlo_y_una_vez_al_dia_si_no_se_quita() {
        assert!(!toca(&copiada(60), true, HOY), "quitarlo y ponerlo");
        assert!(toca(&copiada(2 * RECIENTE), true, HOY));
        assert!(!toca(&copiada(2 * RECIENTE), false, HOY));
        assert!(toca(&copiada(CADA + 1), false, HOY));
        // La que se dejó a medias sigue al volver, y no se empeña si la ha parado la persona.
        let a_medias = Respaldo {
            quedo: Quedo::AMedias,
            ..copiada(60)
        };
        assert!(toca(&a_medias, true, HOY));
        assert!(!toca(&a_medias, false, HOY));
    }

    #[test]
    fn se_avisa_si_no_llega() {
        assert_eq!(dias_sin_copiarse(&copiada(13 * DIA), HOY), None);
        assert_eq!(dias_sin_copiarse(&copiada(16 * DIA), HOY), Some(16));
        // Elegida y sin haberse copiado nunca, cuenta desde que se eligió.
        let nunca = Respaldo {
            ultima: 0,
            quedo: Quedo::Ninguna,
            ..copiada(0)
        };
        assert_eq!(dias_sin_copiarse(&nunca, HOY), Some(90));
    }

    #[test]
    fn la_fecha_se_escribe_para_que_se_ordene_sola() {
        let dicha = escrita(HOY);
        assert_eq!(dicha.len(), 16, "{dicha}");
        assert!(escrita(HOY - GUARDA) < dicha);
        assert_eq!(disco_de(Path::new("/Volumes/LaCie/Copias/x")), "LaCie");
    }
}
