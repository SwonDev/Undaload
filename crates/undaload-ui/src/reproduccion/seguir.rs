//! Por dónde se dejó cada archivo y cuál va después.

use std::path::Path;

use rune::Tx;
use undaload_engines::detalle::Archivo;
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::store::Vista;
use undaload_reproductor::{Orden, Sentido};
use undaload_sources::hit::parse_quality;

use super::elegir::{PorAbrir, de_suyo};
use super::{Fase, SUYO, Viendo, abrir_en_su_sitio, es_audio, es_video, ir_a, servidor};
use crate::continuar::{self, AUDIO_LARGO, MINIMO, Sitio, Visto};
use crate::formato;
use crate::state::State;

/// Cada cuánto se apunta por dónde va.
const CADA: f64 = 15.0;
/// Pasados estos segundos, «anterior» vuelve al principio de lo que se ve, como en la música.
const VOLVER: f64 = 3.0;

/// Lo que va después en la misma descarga.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Siguiente {
    /// Número del archivo.
    pub indice: usize,
    /// Título visible.
    pub titulo: String,
    /// Dónde está, si no viene en esta descarga.
    pub en_otra: Option<Sitio>,
    /// Lo ha puesto la persona a continuación: su número en la lista.
    pub de_la_cola: Option<u64>,
}

/// El episodio que va detrás cuando cada uno llegó en su descarga.
pub(super) fn siguiente_en_la_serie(s: &State, id: &str, ruta: &Path) -> Option<Siguiente> {
    let (sitio, titulo) = continuar::siguiente_en_otra(s, id, ruta)?;
    Some(Siguiente {
        indice: sitio.indice,
        titulo,
        en_otra: Some(sitio),
        de_la_cola: None,
    })
}

/// El episodio de antes: el de la misma descarga o, si llegó en otra, el de esa.
pub(super) fn anterior(
    s: &State,
    id: &str,
    indice: usize,
    ruta: &Path,
    archivos: &[Archivo],
) -> Option<Siguiente> {
    if !es_video(ruta) {
        return None;
    }
    junto_a(indice, archivos, Sentido::Atras).or_else(|| {
        let (sitio, titulo) = continuar::anterior_en_otra(s, id, ruta)?;
        Some(Siguiente {
            indice: sitio.indice,
            titulo,
            en_otra: Some(sitio),
            de_la_cola: None,
        })
    })
}

impl Viendo {
    /// Lo que se recuerda: el segundo, o el principio si ya estaba visto.
    pub(super) fn recuerdo(&self) -> f64 {
        let Some(dura) = self.duracion else {
            return self.tiempo;
        };
        let corta = self.de_audio && dura < AUDIO_LARGO;
        let en_creditos =
            continuar::en_los_creditos(self.tiempo, dura) || super::tramos::en_los_creditos(self);
        if corta || en_creditos {
            0.0
        } else {
            self.tiempo
        }
    }

    /// Coloca lo que se abre donde se dejó. Si `preguntar`, espera a que la persona decida.
    pub(super) fn retomar(&mut self, vista: Vista, preguntar: bool) {
        self.retraso = vista.retraso;
        if preguntar {
            self.desde = vista.segundo;
            self.ofrece = (vista.segundo >= MINIMO).then_some(vista.segundo);
            self.pausa = self.ofrece.is_some();
        }
        self.tiempo = self.desde;
        self.apuntado = self.desde;
    }

    /// Sigue donde se esté viendo: aquí o en la tele, nunca en los dos sitios.
    fn poner_en_marcha(&mut self) {
        self.pausa = false;
        if !self.sonar_fuera(true) {
            self.ordenar(Orden::Pausa(false));
        }
    }

    /// Ha avanzado lo bastante para volver a apuntarlo.
    pub(super) fn toca_apuntar(&self) -> bool {
        self.fase == Fase::Abierto && (self.tiempo - self.apuntado).abs() >= CADA
    }
}

/// Apunta por dónde va. Si `esperar`, no vuelve hasta que está en disco.
pub(super) fn apuntar(s: &mut State, esperar: bool) {
    if s.viendo.as_ref().is_some_and(|v| v.es_un_trozo) {
        return;
    }
    // La música que suene no tiene que ver con lo que se ve así.
    if s.cine.sin_apuntar && s.viendo.as_ref().is_some_and(|v| !v.de_audio) {
        return;
    }
    // Lo que ha preparado un visor se va con él: apuntado, llevaría a un archivo que ya no está.
    if let (Some(v), Some(de_paso)) = (&s.viendo, &s.visor.suena)
        && de_paso.es_suyo(&v.ruta)
    {
        return;
    }
    let Some(v) = s.viendo.as_mut().filter(|v| v.fase == Fase::Abierto) else {
        return;
    };
    v.apuntado = v.tiempo;
    if v.de_audio && v.en_linea.is_none() {
        crate::musica::apuntar_sitio(s, esperar);
    }
    if esperar {
        servidor::al_salir(s);
    } else {
        servidor::va(s);
    }
    let Some(v) = &mut s.viendo else { return };
    // En privado no queda ni qué se ha visto ni por dónde se iba, sea de una web o de este Mac.
    if v.en_privado || s.preferencias.privada {
        return;
    }
    if let Some(publicacion) = v.en_linea.as_ref().map(|e| e.publicacion.clone()) {
        let visto = Visto {
            segundo: v.segundo_que_cuenta(),
            duracion: v.duracion,
            de_audio: v.de_audio,
            acabado: v.acabado,
        };
        // A lo que se emite no se vuelve por donde se iba.
        if publicacion.directo.is_some() {
            return;
        }
        if let Some(mirada) = continuar::apuntar_publicacion(s, &publicacion, visto) {
            let almacen = s.entorno.motores().store().clone();
            escribir(s, esperar, move || {
                let _ = almacen.guardar_miradas(&[mirada]).ha_fallado("reproductor");
            });
        }
        return;
    }
    let vista = Vista {
        segundo: v.recuerdo(),
        retraso: v.retraso,
    };
    let visto = Visto {
        segundo: v.tiempo,
        duracion: v.duracion,
        de_audio: v.de_audio,
        acabado: v.acabado || super::tramos::en_los_creditos(v),
    };
    let (de_cero, ya) = (v.de_cero, esperar || v.pausa || v.acabado);
    let (id, indice, ruta) = (v.id.clone(), v.indice, v.ruta.clone());
    let antes = s.por_donde_iba.insert((id.clone(), indice), vista);
    let mirada = continuar::apuntar(s, &id, indice, &ruta, visto);
    if antes == Some(vista) && mirada.is_none() {
        return;
    }
    let envio = crate::mios::envio(s, mirada.as_slice(), de_cero, ya);
    let almacen = s.entorno.motores().store().clone();
    let orden = almacen.siguiente_orden();
    // Si no se puede escribir, vale lo que recuerda la app mientras esté abierta.
    escribir(s, esperar, move || {
        let _ = almacen
            .guardar_vista(&id, indice, vista, orden)
            .ha_fallado("reproductor");
        let _ = almacen
            .guardar_miradas(mirada.as_slice())
            .ha_fallado("reproductor");
        envio.apuntar(&almacen);
    });
}

fn escribir(s: &State, esperar: bool, guardar: impl FnOnce() + Send + 'static) {
    if esperar {
        guardar();
    } else {
        s.entorno.en_fila(guardar);
    }
}

/// La app se cierra: lo último que se vio queda apuntado.
pub fn al_salir(s: &mut State, _: &mut Tx) {
    apuntar(s, true);
    super::retratar(s, true);
    super::otras::al_salir(s);
}

/// Ya se sabe lo que dura. Si se abre por donde se iba en otro Mac y aquí es otro montaje, ese segundo no vale.
pub(super) fn al_saber_lo_que_dura(s: &mut State, dura: f64) {
    let Some(v) = &mut s.viendo else { return };
    let Some(otro) = v.de_otro.as_mut().filter(|o| !o.comprobado) else {
        return;
    };
    if otro.cuadra_con(dura) {
        otro.comprobado = true;
        if v.ofrece.is_none() {
            decir_de_donde(v);
        }
        return;
    }
    let aqui = otro.aqui.unwrap_or_default();
    v.de_otro = None;
    let preguntaba = v.ofrece.is_some();
    super::llevar(s, aqui, true);
    let Some(v) = &mut s.viendo else { return };
    if preguntaba && aqui >= MINIMO {
        v.ofrece = Some(aqui);
    } else if preguntaba {
        v.poner_en_marcha();
    }
}

/// Se sigue por donde se iba en otro Mac: se dice y, si aquí se iba por otro sitio, se puede volver.
fn decir_de_donde(v: &mut Viendo) {
    let Some(otro) = v.de_otro.take() else { return };
    let Some(aqui) = otro.aqui else {
        v.decir(tf!("Por donde ibas en {}", otro.nombre));
        return;
    };
    v.saltos.apuntar(aqui);
    v.decir(tf!(
        "Por donde ibas en {}. ⌘Z vuelve a {}",
        otro.nombre,
        crate::formato::reloj(aqui as u64)
    ));
}

/// Deja lo del otro Mac y sigue por donde se iba en este.
pub fn seguir_por_aqui(s: &mut State) {
    let Some(v) = &mut s.viendo else { return };
    let Some(aqui) = v.de_otro.take().and_then(|o| o.aqui) else {
        return;
    };
    ir_a(s, aqui, true);
    if let Some(v) = &mut s.viendo {
        v.poner_en_marcha();
    }
}

/// Sigue por donde se dejó.
pub fn seguir(s: &mut State) {
    let Some(v) = &mut s.viendo else { return };
    let Some(segundo) = v.ofrece.take() else {
        return;
    };
    decir_de_donde(v);
    if v.en_linea.is_some() {
        ir_a(s, segundo, true);
    }
    if let Some(v) = &mut s.viendo
        && v.espera_a_que_llegue().is_none()
    {
        v.poner_en_marcha();
    }
}

/// Lo empieza otra vez.
pub fn desde_el_principio(s: &mut State) {
    ir_a(s, 0.0, true);
    if let Some(v) = &mut s.viendo {
        v.de_cero = true;
        v.de_otro = None;
        v.poner_en_marcha();
    }
}

/// Abre lo que va después, si hay algo.
pub fn ver_siguiente(s: &mut State) {
    if s.viendo.as_ref().is_some_and(|v| v.tema.is_some()) {
        super::encadenar::siguiente(s);
        return;
    }
    super::detras::quedarse(s);
    pasar_al_siguiente(s, false);
}

/// Vuelve al principio o, si acaba de empezar, al episodio de antes.
pub fn ver_anterior(s: &mut State) {
    let Some(v) = &s.viendo else { return };
    match v.anterior.clone().filter(|_| v.tiempo <= VOLVER) {
        Some(anterior) => {
            super::detras::quedarse(s);
            abrir_el(s, anterior, false);
        }
        None => ir_a(s, 0.0, true),
    }
}

/// Abre lo que va después. Si va `solo`, sigue por donde se dejara sin preguntar.
pub(super) fn pasar_al_siguiente(s: &mut State, solo: bool) {
    if let Some(siguiente) = s.viendo.as_ref().and_then(|v| v.siguiente.clone()) {
        abrir_el(s, siguiente, solo);
    }
}

fn abrir_el(s: &mut State, siguiente: Siguiente, solo: bool) {
    // Lo que entra solo es la misma sesión; lo que elige la persona es otra.
    let en_privado = solo && s.viendo.as_ref().is_some_and(|v| v.en_privado);
    if siguiente.de_la_cola.is_some() {
        super::detras::abrir_el_primero(s, solo);
        return;
    }
    if let Some(sitio) = siguiente.en_otra {
        let que = PorAbrir {
            indice: Some(sitio.indice),
            en_su_sitio: true,
            de_corrido: solo,
            en_privado,
            ..PorAbrir::de(&sitio.id, false)
        };
        super::elegir::pedir(s, que);
        return;
    }
    let Some(v) = &mut s.viendo else { return };
    let (mut id, archivos) = (v.id.clone(), std::mem::take(&mut v.archivos));
    let Some(ruta) = archivos
        .iter()
        .find(|a| a.indice == siguiente.indice)
        .map(|a| a.ruta.clone())
    else {
        return;
    };
    // Lo de la persona se conoce por su ruta: el de al lado es otro.
    if id.starts_with(SUYO) {
        id = de_suyo(&ruta);
    }
    abrir_en_su_sitio(s, &id, siguiente.indice, &ruta, archivos);
    if let Some(v) = s.viendo.as_mut().filter(|v| v.id == id) {
        v.de_corrido |= solo;
        v.en_privado |= en_privado;
    }
}

/// Trozos de un nombre, con los números como números: el 10 va detrás del 9.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Trozo {
    Numero(usize, String),
    Texto(String),
}

pub(crate) fn natural(texto: &str) -> Vec<Trozo> {
    let mut trozos = Vec::new();
    let mut resto = texto;
    while let Some(primero) = resto.chars().next() {
        let cifra = primero.is_ascii_digit();
        let fin = resto
            .find(|c: char| c.is_ascii_digit() != cifra)
            .unwrap_or(resto.len());
        let (trozo, despues) = resto.split_at(fin);
        trozos.push(if cifra {
            let n = trozo.trim_start_matches('0');
            Trozo::Numero(n.len(), n.to_owned())
        } else {
            Trozo::Texto(trozo.to_owned())
        });
        resto = despues;
    }
    trozos
}

fn nombre(ruta: &Path) -> String {
    ruta.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Un trozo de prueba, que no es lo que se quiere ver.
pub(crate) fn es_muestra(ruta: &Path) -> bool {
    nombre(ruta)
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|p| p == "sample" || p == "muestra")
}

/// Lo que va detrás de `indice`: en una serie, el episodio siguiente; si los nombres no dicen
/// cuál es, el que le sigue en su carpeta.
pub(super) fn siguiente_de(indice: usize, archivos: &[Archivo]) -> Option<Siguiente> {
    junto_a(indice, archivos, Sentido::Adelante)
}

/// El que va justo detrás o justo delante.
fn junto_a(indice: usize, archivos: &[Archivo], hacia: Sentido) -> Option<Siguiente> {
    let adelante = hacia == Sentido::Adelante;
    let este = archivos.iter().find(|a| a.indice == indice)?;
    let de_video = es_video(&este.ruta);
    let de_su_clase = if de_video { es_video } else { es_audio };
    let otros = || {
        archivos
            .iter()
            .filter(|a| a.indice != indice && a.elegido && de_su_clase(&a.ruta))
            .filter(|a| !es_muestra(&a.ruta))
    };
    let episodio = |a: &Archivo| {
        let leido = parse_quality(&nombre(&a.ruta));
        Some((leido.season.unwrap_or(1), leido.episode?))
    };
    let elegido = match episodio(este).filter(|_| de_video) {
        Some(actual) => {
            let suyos = otros().filter_map(|a| Some((episodio(a)?, a)));
            if adelante {
                suyos
                    .filter(|(e, _)| *e > actual)
                    .min_by_key(|(e, a)| (*e, a.indice))
            } else {
                // De dos copias del mismo, la primera, como al ir hacia delante.
                suyos
                    .filter(|(e, _)| *e < actual)
                    .max_by_key(|(e, a)| (*e, std::cmp::Reverse(a.indice)))
            }
            .map(|(_, a)| a)
        }
        None => {
            let orden = |a: &Archivo| natural(&formato::llano(&nombre(&a.ruta)));
            let actual = orden(este);
            let suyos = otros()
                .filter(|a| a.ruta.parent() == este.ruta.parent())
                .map(|a| (orden(a), a));
            if adelante {
                suyos
                    .filter(|(o, _)| *o > actual)
                    .min_by(|(a, _), (b, _)| a.cmp(b))
            } else {
                suyos
                    .filter(|(o, _)| *o < actual)
                    .max_by(|(a, _), (b, _)| a.cmp(b))
            }
            .map(|(_, a)| a)
        }
    }?;
    Some(Siguiente {
        indice: elegido.indice,
        titulo: crate::obra::titulo(&nombre(&elegido.ruta)),
        en_otra: None,
        de_la_cola: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archivos(rutas: &[&str]) -> Vec<Archivo> {
        rutas
            .iter()
            .enumerate()
            .map(|(indice, ruta)| Archivo {
                indice,
                ruta: ruta.into(),
                tamano: 10,
                bajado: 0,
                elegido: true,
                prioritario: false,
                recuperable: None,
            })
            .collect()
    }

    #[test]
    fn de_un_video_corto_se_recuerda_por_donde_iba() {
        let mut v = Viendo::nuevo(1, "aa", 0, std::path::Path::new("Charla.mp4"));
        v.duracion = Some(100.0);
        for (tiempo, recuerdo) in [(60.0, 60.0), (92.0, 0.0)] {
            v.tiempo = tiempo;
            assert!((v.recuerdo() - recuerdo).abs() < f64::EPSILON, "{tiempo}");
        }
        v.duracion = Some(6_000.0);
        v.tiempo = 5_950.0;
        assert!(
            v.recuerdo() < f64::EPSILON,
            "de una larga, el último minuto"
        );
    }

    #[test]
    fn detras_de_un_episodio_va_el_siguiente_aunque_esten_desordenados() {
        let mut a = archivos(&[
            "Serie/Serie.S01E10.1080p.mkv",
            "Serie/Serie.S01E09.1080p.mkv",
            "Serie/Serie.S02E01.1080p.WEB.mkv",
            "Serie/Serie.S01E10.sample.mkv",
            "Serie/Serie.S01E10.1080p.srt",
        ]);
        let tras = |i, a: &[Archivo]| siguiente_de(i, a).map(|s| s.indice);
        assert_eq!(tras(1, &a), Some(0));
        assert_eq!(tras(0, &a), Some(2), "de una temporada a la otra");
        assert_eq!(tras(2, &a), None);
        let antes = |i, a: &[Archivo]| junto_a(i, a, Sentido::Atras).map(|s| s.indice);
        assert_eq!(antes(2, &a), Some(0), "de una temporada a la de antes");
        assert_eq!(antes(0, &a), Some(1));
        assert_eq!(antes(1, &a), None);
        // Uno que no se está bajando no se ofrece.
        a[0].elegido = false;
        assert_eq!(tras(1, &a), Some(2));
        assert_eq!(
            siguiente_de(1, &a).map(|s| s.titulo).as_deref(),
            Some("Serie · T2 · E1")
        );
    }

    #[test]
    fn sin_numero_de_episodio_vale_el_orden_de_la_carpeta() {
        let a = archivos(&[
            "Curso/Lección 10.mp4",
            "Curso/Lección 9.mp4",
            "Curso/Extras/Lección 11.mp4",
            "Curso/Lección 9.mp3",
        ]);
        assert_eq!(siguiente_de(1, &a).map(|s| s.indice), Some(0));
        assert_eq!(siguiente_de(0, &a), None, "otra carpeta es otra cosa");
        let antes = |i| junto_a(i, &a, Sentido::Atras).map(|s| s.indice);
        assert_eq!((antes(0), antes(1)), (Some(1), None));
        assert_eq!(siguiente_de(3, &a), None, "tras un audio no va un vídeo");
        assert_eq!(siguiente_de(9, &a), None);
    }
}
