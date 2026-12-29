//! Subtítulos: cuáles son de un vídeo, los que llegan mientras se ve, su momento y su tamaño.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::sync::oneshot;
use undaload_engines::detalle::Archivo;
use undaload_engines::emision::Emision;
use undaload_engines::sueltos::{self, Vigia, lleva_el_nombre};
use undaload_reproductor::{Orden, Pista, Tipo};

use super::{Viendo, es_video, idioma, recordar, tamano};
use crate::formato;
use crate::runtime::{Evento, preferir};
use crate::state::State;

const MAX_SUBTITULOS: usize = 30;
/// Cada cuánto se mira si ha llegado o cambiado alguno.
const RONDA: Duration = Duration::from_secs(3);
/// Las dos primeras miradas van seguidas: los que ya estaban al lado se ofrecen enseguida.
const PRIMERA_RONDA: Duration = Duration::from_millis(400);
/// Lo que mueve cada pulsación los subtítulos, en segundos.
pub const PASO_RETRASO: f64 = 0.1;
/// Lo mismo con Mayúsculas.
pub const PASO_LARGO: f64 = 1.0;
const MAX_RETRASO: f64 = 600.0;
/// Tamaños que se ofrecen, en tanto por ciento.
pub const TAMANOS: std::ops::RangeInclusive<f32> = 50.0..=200.0;
/// Lo que cambia el tamaño cada pulsación.
pub const PASO_TAMANO: f32 = 10.0;

/// Unos subtítulos que vienen en su propio archivo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subtitulos {
    /// Número dentro de la descarga; no lo tienen los que se han puesto al lado.
    pub(super) indice: Option<usize>,
    pub(super) titulo: String,
    pub(super) idioma: Option<&'static str>,
    /// El archivo del que se han leído, si al reproductor no se le da ese mismo.
    pub(super) fuente: Option<PathBuf>,
    /// En qué están escritos, si no es en Unicode.
    pub(super) codificacion: Option<String>,
}

impl Subtitulos {
    /// Lo que dice de ellos su nombre. De «película.es» solo interesa «es».
    pub(super) fn de(ruta: &Path, base: &str, indice: Option<usize>) -> Self {
        let nombre = ruta.file_stem().unwrap_or_default().to_string_lossy();
        let llano = formato::llano(&nombre);
        let sin_el_del_video = llano.strip_prefix(base);
        let resto = sin_el_del_video.unwrap_or(&llano);
        let suelto = !resto.contains(|c: char| !c.is_alphanumeric());
        let idioma = sin_el_del_video
            .or(suelto.then_some(resto))
            .and_then(super::idiomas::al_final)
            .or_else(|| {
                resto
                    .split(|c: char| !c.is_alphanumeric())
                    .rev()
                    .find_map(idioma)
            });
        let sobra = nombre.chars().count().saturating_sub(resto.chars().count());
        let propio: String = nombre.chars().skip(sobra).collect();
        let propio = propio.trim_matches(|c: char| !c.is_alphanumeric());
        let automaticos = resto
            .split(|c: char| !c.is_alphanumeric())
            .any(|p| p == super::oido::AUTOMATICOS);
        Self {
            indice,
            titulo: match idioma {
                // Los ha escrito una máquina con lo que oye, y eso se dice siempre.
                _ if automaticos => t!("Automáticos").to_owned(),
                // El nombre no dice más que el idioma, que ya se enseña.
                Some(_) if propio.split(|c: char| !c.is_alphanumeric()).count() <= 2 => {
                    String::new()
                }
                _ => formato::titulo(propio),
            },
            idioma,
            fuente: None,
            codificacion: None,
        }
    }

    /// Mira en qué están escritos los de ese archivo. Lee el disco.
    pub(super) fn mirar_letras(&mut self, ruta: &Path) {
        self.codificacion = sueltos::leer(ruta, None).ok().and_then(|l| l.codificacion);
    }
}

pub(super) fn base_de(video: &Path) -> String {
    formato::llano(&video.file_stem().unwrap_or_default().to_string_lossy())
}

/// Alguna parte de la ruta, carpeta o archivo, lleva el nombre del vídeo.
fn es_suyo(ruta: &Path, base: &str) -> bool {
    ruta.components()
        .any(|c| lleva_el_nombre(&formato::llano(&c.as_os_str().to_string_lossy()), base))
}

/// Los subtítulos sueltos que son de `video`: los que llevan su nombre o están en una carpeta que
/// lo lleva. Si es el único vídeo, todos.
pub(super) fn subtitulos_de(video: &Path, archivos: &[Archivo]) -> Vec<Subtitulos> {
    let base = base_de(video);
    let unico = archivos.iter().filter(|a| es_video(&a.ruta)).count() <= 1;
    let mut lista: Vec<Subtitulos> = archivos
        .iter()
        // Los que hay que pasar a SRT salen después, cuando ya están en el disco: ver [`vigilar`].
        .filter(|a| a.elegido && sueltos::va_tal_cual(&a.ruta))
        .filter(|a| unico || es_suyo(&a.ruta, &base))
        .map(|a| Subtitulos::de(&a.ruta, &base, Some(a.indice)))
        .collect();
    lista.sort_by_key(|s| (s.idioma != Some("es"), s.idioma.is_none(), s.indice));
    lista.truncate(MAX_SUBTITULOS);
    lista
}

/// Lo que cuenta quien vigila los subtítulos.
#[derive(Debug)]
pub enum Suelto {
    /// Hay unos que no estaban. `ahora`: han llegado mientras se veía.
    Nuevo {
        /// Donde se sirven.
        emision: Box<Emision>,
        /// Cómo se llaman.
        cuales: Subtitulos,
        /// Han llegado mientras se veía.
        ahora: bool,
        /// Los ha pedido la persona: se ponen aunque haya otros, y se dice esto.
        a_mano: Option<String>,
    },
    /// Los de otro archivo, ya leídos.
    Ajeno {
        /// Donde se sirven.
        emision: Box<Emision>,
        /// Cómo se llaman.
        cuales: Subtitulos,
        /// Los acaba de elegir la persona; si no, son de otro día.
        ponerlos: bool,
    },
    /// Han cambiado los que se sirven en esta dirección.
    Cambiado(String),
}

/// Mira cada poco si llegan o cambian subtítulos junto al vídeo, hasta que se deje de ver.
pub(super) fn vigilar(s: &mut State) {
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let Some(v) = &mut s.viendo else { return };
    let Some(m) = v.material.as_ref().filter(|_| v.vigia.is_none()) else {
        return;
    };
    let Some(video) = m.emision.origen().ruta() else {
        return;
    };
    let mut direcciones: HashMap<PathBuf, String> = m
        .subtitulos
        .iter()
        .filter_map(|(e, _)| Some((e.origen().ruta()?, e.url().to_owned())))
        .collect();
    let ignorados = v
        .archivos
        .iter()
        .filter(|a| !a.elegido)
        .filter_map(|a| a.ruta.file_name().map(OsString::from))
        .collect();
    let mut vigia = Vigia::nuevo(&video, direcciones.keys().cloned().collect(), ignorados);
    let base = base_de(&video);
    let (fin, mut acabado) = oneshot::channel::<()>();
    v.vigia = Some(fin);
    let (numero, id) = (v.numero, v.id.clone());
    s.entorno.lanzar(async move {
        for ronda in 0_u64.. {
            let espera = if ronda < 2 { PRIMERA_RONDA } else { RONDA };
            tokio::select! {
                _ = &mut acabado => return,
                () = tokio::time::sleep(espera) => {}
            }
            let suya = base.clone();
            let mirada = tokio::task::spawn_blocking(move || {
                let listos: Vec<(PathBuf, Subtitulos)> = vigia
                    .mirar()
                    .into_iter()
                    .map(|ruta| {
                        let mut cuales = Subtitulos::de(&ruta, &suya, None);
                        cuales.mirar_letras(&ruta);
                        (ruta, cuales)
                    })
                    .collect();
                (vigia, listos)
            });
            let Ok((devuelto, listos)) = mirada.await else {
                return;
            };
            vigia = devuelto;
            for (ruta, cuales) in listos {
                let suelto = if let Some(url) = direcciones.get(&ruta) {
                    Suelto::Cambiado(url.clone())
                } else if let Ok(emision) = motores.emitir_sueltos(&id, &ruta).await {
                    direcciones.insert(ruta, emision.url().to_owned());
                    Suelto::Nuevo {
                        emision: Box::new(emision),
                        cuales,
                        ahora: ronda >= 2,
                        a_mano: None,
                    }
                } else {
                    continue;
                };
                buzon.enviar(Evento::Suelto(numero, suelto));
            }
        }
    });
}

impl Viendo {
    /// Hay subtítulos puestos.
    pub fn con_subtitulos(&self) -> bool {
        self.de(Tipo::Subtitulos).any(|p| p.puesta)
    }

    /// Apunta las pistas que hay. mpv pone los sueltos según terminan de leerse y, sin título, los
    /// llama como a su archivo: aquí van en su orden, con los españoles primero, y con su nombre.
    pub(super) fn poner_pistas(&mut self, pistas: Vec<Pista>) {
        self.pistas = pistas;
        let sueltos = self.material.iter().flat_map(|m| &m.subtitulos);
        let suyos: Vec<_> = sueltos.map(|(e, c)| (e.url(), &c.titulo)).collect();
        ordenar_pistas(&mut self.pistas, &suyos);
        // Del sonido de otro archivo, mpv puede decir el nombre de la dirección.
        for x in self.material.iter().flat_map(|m| &m.sonidos) {
            let suya = |p: &&mut Pista| p.origen.as_deref() == Some(x.emision.url());
            if let Some(p) = self.pistas.iter_mut().find(suya) {
                p.titulo = Some(x.titulo.clone());
            }
        }
    }

    /// `que` es la orden que el reproductor no ha podido hacer: si era poner unos subtítulos, se dice cuáles, porque sin
    /// ellos el vídeo se ve igual y parecería que no han llegado.
    pub(super) fn decir_si_eran_subtitulos(&mut self, que: &str) {
        let Some(de_quien) = que.strip_prefix("sub-add ") else {
            return;
        };
        let suyos = |(e, _): &&(Emision, Subtitulos)| {
            let resto = de_quien.strip_prefix(e.url());
            resto.is_some_and(|r| r.starts_with(": "))
        };
        let mut sueltos = self.material.iter().flat_map(|m| &m.subtitulos);
        let archivo = sueltos
            .find(suyos)
            .and_then(|(e, c)| c.fuente.clone().or_else(|| e.origen().ruta()));
        self.decir(match archivo.as_deref().and_then(Path::file_name) {
            Some(nombre) => tf!(
                "Los subtítulos «{}» no se entienden: se ve sin ellos",
                nombre.to_string_lossy()
            ),
            None => t!("Esos subtítulos no se entienden").to_owned(),
        });
    }

    pub(super) fn anadir_subtitulos(&self, url: &str, cuales: &Subtitulos, elegir: bool) {
        self.ordenar(Orden::AnadirSubtitulos {
            url: url.to_owned(),
            titulo: cuales.titulo.clone(),
            idioma: cuales.idioma.map(str::to_owned),
            elegir,
        });
    }
}

/// `suyos`: dirección y título de los sueltos, en su orden.
fn ordenar_pistas(pistas: &mut [Pista], suyos: &[(&str, &String)]) {
    let puesto = |p: &Pista| {
        let origen = p.origen.as_deref()?;
        suyos.iter().position(|(url, _)| *url == origen)
    };
    for p in pistas.iter_mut() {
        if let Some(i) = puesto(p) {
            p.titulo = Some(suyos[i].1.clone()).filter(|t| !t.is_empty());
        }
    }
    // Los del propio archivo, delante.
    pistas.sort_by_key(|p| puesto(p).map_or(0, |i| i + 1));
}

/// Han llegado o cambiado unos subtítulos.
pub fn recibir_suelto(s: &mut State, numero: u64, suelto: Suelto) {
    if let Some(clave) = super::otras::de_quien(s, numero) {
        super::otras::con(s, &clave, |s| recibir_suelto(s, numero, suelto));
        return;
    }
    let Some(v) = s.viendo.as_mut().filter(|v| v.numero == numero) else {
        return;
    };
    match suelto {
        Suelto::Nuevo {
            emision,
            cuales,
            ahora,
            a_mano,
        } => {
            // Los que se han traído ya los puso quien los trajo, y quien vigila también los ve llegar.
            let ruta = emision.origen().ruta();
            let estan = v.material.iter().flat_map(|m| &m.subtitulos);
            let misma = |(e, c): &(Emision, Subtitulos)| {
                c.fuente.clone().or_else(|| e.origen().ruta()) == ruta
            };
            if ruta.is_some() && estan.clone().any(misma) {
                return;
            }
            // Quien los deja ahí mientras lo ve es que los quiere, salvo que ya tenga otros.
            let elegir = a_mano.is_some() || ahora && !v.con_subtitulos();
            v.anadir_subtitulos(emision.url(), &cuales, elegir);
            if elegir {
                v.subtitulos_decididos = true;
                // Los traídos van con su hora: la que se hubiera puesto era de otros.
                if a_mano.is_some() && v.retraso != 0.0 {
                    v.retraso = 0.0;
                    v.ordenar(Orden::Retraso(0.0));
                }
                v.decir(a_mano.unwrap_or_else(|| t!("Subtítulos nuevos, ya puestos").to_owned()));
                v.rehacer_tele();
            }
            if let Some(m) = &mut v.material {
                m.subtitulos.push((*emision, cuales));
            }
        }
        Suelto::Ajeno {
            emision,
            cuales,
            ponerlos,
        } => super::ajenos::recibir_subtitulos(s, emision, cuales, ponerlos),
        Suelto::Cambiado(url) => {
            let Some(cuales) = v
                .material
                .iter()
                .flat_map(|m| &m.subtitulos)
                .find(|(e, _)| e.url() == url)
                .map(|(_, c)| c.clone())
            else {
                return;
            };
            let Some((id, puesta)) = v
                .de(Tipo::Subtitulos)
                .find(|p| p.origen.as_ref() == Some(&url))
                .map(|p| (p.id, p.puesta))
            else {
                return;
            };
            v.ordenar(Orden::QuitarSubtitulos(id));
            v.anadir_subtitulos(&url, &cuales, puesta);
            if puesta {
                v.decir(t!("Subtítulos recargados"));
                v.rehacer_tele();
            }
        }
    }
}

/// Pone unos que acaban de dejarse junto al vídeo, sin esperar a que los vea quien vigila.
/// Si entre tanto se ha pasado a otro vídeo, se quedan junto al suyo y no se ponen en este.
pub(super) fn poner_ya(s: &mut State, video: &Path, ruta: &Path, dicho: String) {
    let Some(v) = s
        .viendo
        .as_ref()
        .filter(|v| es_el(v.en_disco().as_deref(), video))
    else {
        return;
    };
    let cuales = Subtitulos::de(ruta, &base_de(video), None);
    let (numero, id, ruta) = (v.numero, v.id.clone(), ruta.to_owned());
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        if let Ok(emision) = motores.emitir_sueltos(&id, &ruta).await {
            let suelto = Suelto::Nuevo {
                emision: Box::new(emision),
                cuales,
                ahora: true,
                a_mano: Some(dicho),
            };
            buzon.enviar(Evento::Suelto(numero, suelto));
        }
    });
}

fn es_el(viendo: Option<&Path>, video: &Path) -> bool {
    viendo == Some(video)
}

/// Junto a un vídeo ya hay unos en ese idioma. Lee el disco.
pub(super) fn hay_en(video: &Path, codigo: &str) -> bool {
    let mut vigia = Vigia::nuevo(video, Vec::new(), Default::default());
    vigia.mirar();
    let base = base_de(video);
    vigia
        .mirar()
        .iter()
        .any(|r| Subtitulos::de(r, &base, None).idioma == Some(codigo))
}

/// «+0,4 s»: lo que se retrasan.
pub fn retraso_escrito(segundos: f64) -> String {
    let cuando = match segundos {
        s if s > 0.0 => t!("después"),
        s if s < 0.0 => t!("antes"),
        _ => return t!("a su hora").to_owned(),
    };
    format!("{} s {cuando}", formato::decimal(segundos.abs()))
}

/// Retrasa los subtítulos, o los adelanta si `segundos` es negativo. Se recuerda con el archivo.
pub fn mover_subtitulos(s: &mut State, segundos: f64) {
    let Some(v) = &mut s.viendo else { return };
    if !v.con_subtitulos() {
        v.decir(t!("No hay subtítulos puestos"));
        return;
    }
    let destino = (v.retraso + segundos).clamp(-MAX_RETRASO, MAX_RETRASO);
    // A décimas justas, y sin un cero negativo.
    v.retraso = (destino * 10.0).round() / 10.0 + 0.0;
    v.ordenar(Orden::Retraso(v.retraso));
    v.decir(tf!("Subtítulos: salen {}", retraso_escrito(v.retraso)));
    v.rehacer_tele();
    let retraso = v.retraso;
    recordar(s, |c| c.retraso = Some(retraso));
}

/// Agranda o encoge los subtítulos, en puntos porcentuales. Se recuerda con la obra, y es también el
/// que se estrena con las demás.
pub fn cambiar_tamano(s: &mut State, puntos: f32) {
    let tamano = (tamano(s) + puntos).clamp(*TAMANOS.start(), *TAMANOS.end());
    super::aspecto::hacerlos_suyos(s);
    preferir(s, |p| p.tamano_subtitulos = tamano);
    recordar(s, |c| c.tamano = Some(tamano));
    if let Some(v) = &s.viendo {
        v.ordenar(Orden::EscalaSubtitulos(f64::from(tamano) / 100.0));
    }
}

/// Lo mismo desde el teclado: dice en cuánto quedan, que en ese momento puede no haber ninguno a la vista.
pub(super) fn agrandar(s: &mut State, puntos: f32) {
    if con_subtitulos(s) {
        cambiar_tamano(s, puntos);
        let tamano = tamano(s);
        decir(s, tf!("Tamaño de los subtítulos: {tamano:.0} %"));
    }
}

/// Los sube, o los baja si `cuanto` es negativo.
pub(super) fn subir(s: &mut State, cuanto: f32) {
    if con_subtitulos(s) {
        super::aspecto::cambiar(s, true, |a| a.altura -= cuanto);
        let altura = 100.0 - s.preferencias.cine.aspecto.altura;
        decir(s, tf!("Altura de los subtítulos: {altura:.0} %"));
    }
}

/// ¿Los hay puestos? Si no, lo dice.
fn con_subtitulos(s: &mut State) -> bool {
    let Some(v) = &mut s.viendo else { return false };
    let hay = v.con_subtitulos();
    if !hay {
        v.decir(t!("No hay subtítulos puestos"));
    }
    hay
}

fn decir(s: &mut State, que: String) {
    if let Some(v) = &mut s.viendo {
        v.decir(que);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_de_un_episodio_no_se_ponen_en_el_siguiente() {
        let en = |n: u8| PathBuf::from(format!("/v/Silo/Silo.S01E0{n}.mkv"));
        assert!(es_el(Some(&en(1)), &en(1)));
        assert!(!es_el(Some(&en(2)), &en(1)), "misma carpeta, otro episodio");
        assert!(!es_el(None, &en(1)));
    }

    #[test]
    fn unos_sueltos_dicen_su_idioma_sin_confundirlo_con_el_titulo() {
        let de = |nombre: &str, video: &str| {
            Subtitulos::de(Path::new(nombre), &base_de(Path::new(video)), None).idioma
        };
        assert_eq!(de("Sintel.sv.srt", "Sintel.mkv"), Some("sv"));
        assert_eq!(de("Sintel.fi.2.srt", "Sintel.mkv"), Some("fi"));
        assert_eq!(de("swe.srt", "Sintel.mkv"), Some("sv"));
        assert_eq!(de("Dr. No.srt", "Dr. No.mkv"), None);
        assert_eq!(de("Dr. No.srt", "otra cosa.mkv"), None);
    }

    #[test]
    fn el_retraso_se_escribe_con_su_signo() {
        assert_eq!(retraso_escrito(0.4), "0,4 s después");
        assert_eq!(retraso_escrito(-1.0), "1 s antes");
        assert_eq!(retraso_escrito(0.0), "a su hora");
    }

    #[test]
    fn los_sueltos_van_en_su_orden_y_no_se_llaman_como_su_archivo() {
        let pista = |id, origen: Option<&str>, titulo: &str| Pista {
            id,
            tipo: Tipo::Subtitulos,
            titulo: Some(titulo.to_owned()),
            idioma: None,
            codec: None,
            perfil: None,
            flujo: None,
            canales: None,
            origen: origen.map(str::to_owned),
            puesta: false,
            segunda: false,
            forzada: false,
            para_sordos: false,
            para_ciegos: false,
            medida: None,
        };
        // Como los cuenta mpv: el holandés terminó de leerse antes.
        let mut pistas = [
            pista(1, None, "Forzados"),
            pista(2, Some("http://nl"), "nl.srt"),
            pista(3, Some("http://es"), "es.srt"),
        ];
        let (sin, comentarios) = (String::new(), "Comentarios".to_owned());
        ordenar_pistas(
            &mut pistas,
            &[("http://es", &sin), ("http://nl", &comentarios)],
        );
        let quedan = pistas.map(|p| (p.id, p.titulo));
        assert_eq!(
            quedan,
            [
                (1, Some("Forzados".to_owned())),
                (3, None),
                (2, Some("Comentarios".to_owned()))
            ]
        );
    }

    #[test]
    fn los_de_la_leccion_diez_no_son_de_la_uno() {
        let si = |ruta: &str| es_suyo(Path::new(ruta), "leccion 1");
        assert!(si("Curso/Lección 1.es.srt") && si("Curso/Subs/Lección 1/3_Spanish.srt"));
        assert!(!si("Curso/Lección 10.es.srt") && !si("Curso/Lección 12/es.srt"));
    }

    #[test]
    fn unos_puestos_al_lado_se_llaman_por_su_idioma() {
        let de = |ruta: &str| Subtitulos::de(Path::new(ruta), "sintel", None);
        assert_eq!(de("a/Sintel.es.srt").idioma, Some("es"));
        assert_eq!(de("a/Sintel.es.srt").titulo, "");
        assert_eq!(de("a/Sintel.Comentarios.srt").titulo, "Comentarios");
        for ruta in [
            "a/Sintel.automaticos.es.srt",
            "a/Sintel.automaticos.es.2.srt",
        ] {
            assert_eq!(
                (de(ruta).idioma, de(ruta).titulo.as_str()),
                (Some("es"), "Automáticos")
            );
        }
    }
}
