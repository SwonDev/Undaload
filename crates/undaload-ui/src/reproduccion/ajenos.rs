//! Unos subtítulos o un sonido de otro archivo: se sueltan sobre el vídeo o se eligen al final de su lista.
//!
//! Se recuerdan con la obra, cada uno con el vídeo al que se le puso: los del primer episodio no son del segundo.
//! No se copian ni se cambian. Los subtítulos se leen aquí y al reproductor le llegan ya en Unicode, así que si salen
//! con letras raras basta con decir en qué están escritos.

use std::path::{Path, PathBuf};

use rune::{PopupAnchor, Tx};
use serde::{Deserialize, Serialize};
use undaload_engines::emision::Emision;
use undaload_engines::formatos::{self, Familia};
use undaload_engines::sueltos::{self, es_de_subtitulos};
use undaload_reproductor::{Orden, Tipo};

use super::como::{Senas, Subtitulado};
use super::detras::Noticia;
use super::subtitulos::{Subtitulos, Suelto, base_de};
use super::{Fase, Viendo, de_la_obra, en_la_ventana, recordar};
use crate::errores::Sujeto;
use crate::menus::{self, Hoja, Linea};
use crate::runtime::{Evento, sin_selector};
use crate::state::{State, Tono};

/// Vídeos de una obra de los que se recuerda algo.
const MAX_VIDEOS: usize = 200;
/// Subtítulos de otro sitio que se recuerdan de cada uno.
const MAX_DE_UNO: usize = 8;

/// Lo que se le ha puesto a un vídeo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct DeOtro {
    /// Cómo se llama el archivo del vídeo.
    video: String,
    subtitulos: Vec<Ajeno>,
    sonido: Option<PathBuf>,
}

/// Unos subtítulos, y en qué están escritos si ha habido que decirlo.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Ajeno {
    ruta: PathBuf,
    codificacion: Option<String>,
}

/// Un sonido de otro archivo, ya servido.
#[derive(Debug)]
pub(super) struct Sonido {
    pub(super) emision: Emision,
    pub(super) titulo: String,
}

/// Lo que llega de leer un sonido.
#[derive(Debug)]
pub struct Llega {
    ruta: PathBuf,
    sonido: Result<Emision, String>,
    /// Lo ha puesto la persona ahora, y no viene de otro día.
    a_mano: bool,
}

/// Se le puede poner algo a lo que se ve.
pub fn se_puede(v: &Viendo) -> bool {
    v.fase == Fase::Abierto && !v.es_musica() && v.enviable() && v.tele.is_none()
}

fn nombre_del_video(v: &Viendo) -> String {
    let nombre = v.ruta.file_name().unwrap_or_default();
    nombre.to_string_lossy().into_owned()
}

fn es_de_sonido(ruta: &Path) -> bool {
    formatos::de(ruta).is_some_and(|f| f.familia == Familia::Musica)
}

/// Lo que se ha soltado encima del vídeo es para él. Dice si lo era.
pub fn soltar(s: &mut State, rutas: &[PathBuf]) -> bool {
    let suyo = |r: &PathBuf| es_de_subtitulos(r) || es_de_sonido(r);
    if rutas.is_empty() || !rutas.iter().all(suyo) || !en_la_ventana(s).is_some_and(se_puede) {
        return false;
    }
    s.arrastrando = false;
    poner(s, rutas);
    true
}

/// Lo mismo, en la ventana flotante o en otra.
pub(crate) fn soltar_fuera(s: &mut State, rutas: &[PathBuf]) {
    if s.viendo.as_ref().is_some_and(se_puede) {
        poner(s, rutas);
    }
}

fn poner(s: &mut State, rutas: &[PathBuf]) {
    s.cine.tocado();
    // De varios subtítulos se pone el primero, y los demás quedan en la lista.
    let mut puestos = false;
    for ruta in rutas {
        if es_de_subtitulos(ruta) {
            leer_subtitulos(
                s,
                ruta.clone(),
                None,
                !std::mem::replace(&mut puestos, true),
            );
        } else if es_de_sonido(ruta) {
            leer_sonido(s, ruta.clone(), true);
        }
    }
}

/// Pide un archivo con el selector del sistema: de subtítulos o de sonido.
pub fn elegir(s: &mut State, tipo: Tipo, tx: &mut Tx) {
    let Some(v) = &mut s.viendo else { return };
    v.lista = None;
    let numero = v.numero;
    let (nombre, extensiones): (_, Vec<String>) = if tipo == Tipo::Audio {
        let suenan =
            formatos::extensiones().filter(|suya| es_de_sonido(Path::new(&format!("a.{suya}"))));
        (t!("Sonido"), suenan.map(str::to_owned).collect())
    } else {
        let suyas = sueltos::EXTENSIONES;
        (t!("Subtítulos"), suyas.map(str::to_owned).to_vec())
    };
    let opciones = rune::FileDialogOptions {
        filters: vec![(nombre.to_owned(), extensiones)],
        confirm_label: Some(t!("Elegir").to_owned()),
        ..rune::FileDialogOptions::default()
    };
    tx.open_file(
        opciones,
        move |s: &mut State, respuesta, _: &mut Tx| match respuesta {
            Ok(Some(ruta)) => en_su_sitio(s, numero, |s| poner(s, &[ruta])),
            Ok(None) => {}
            Err(e) => sin_selector(s, &e, t!("archivos")),
        },
    );
}

/// Hace algo con el vídeo de ese número, esté en la ventana que esté. Si ya no se ve, nada.
fn en_su_sitio(s: &mut State, numero: u64, hacer: impl FnOnce(&mut State)) {
    if let Some(clave) = super::otras::de_quien(s, numero) {
        super::otras::con(s, &clave, hacer);
    } else if s.viendo.as_ref().is_some_and(|v| v.numero == numero) {
        hacer(s);
    }
}

/// Lee unos subtítulos y los añade. `ponerlos`: los acaba de elegir la persona.
fn leer_subtitulos(s: &mut State, ruta: PathBuf, codificacion: Option<String>, ponerlos: bool) {
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let Some(v) = &s.viendo else { return };
    let (numero, base) = (v.numero, base_de(&v.ruta));
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    let nombre = nombre.into_owned();
    s.entorno.lanzar(async move {
        let suya = ruta.clone();
        let leidos =
            tokio::task::spawn_blocking(move || sueltos::leer(&suya, codificacion.as_deref()))
                .await
                .map_err(Into::into)
                .and_then(|x| x);
        let suelto = async {
            let leidos = leidos?;
            let mut cuales = Subtitulos::de(&ruta, &base, None);
            cuales.codificacion.clone_from(&leidos.codificacion);
            cuales.fuente = Some(ruta.clone());
            let emision = Box::new(motores.emitir_leidos(leidos).await?);
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(Suelto::Ajeno {
                emision,
                cuales,
                ponerlos,
            })
        }
        .await;
        match suelto {
            Ok(suelto) => buzon.enviar(Evento::Suelto(numero, suelto)),
            // De los de otro día que ya no están no hay nada que decir.
            Err(e) if ponerlos => buzon.enviar(Evento::Cine(Noticia::NoSePone(
                numero,
                tf!(
                    "No se pueden poner los subtítulos «{nombre}»: {}",
                    crate::formato::minuscula(&undaload_engines::fallos::en_frase(e))
                ),
            ))),
            Err(_) => {}
        }
    });
}

fn leer_sonido(s: &mut State, ruta: PathBuf, a_mano: bool) {
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let Some(v) = &s.viendo else { return };
    let numero = v.numero;
    s.entorno.lanzar(async move {
        let sonido = motores.emitir_sonido(&ruta).await;
        let sonido = sonido.map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(Evento::Cine(Noticia::Sonido(
            numero,
            Box::new(Llega {
                ruta,
                sonido,
                a_mano,
            }),
        )));
    });
}

/// No se han podido leer.
pub(super) fn no_se_pone(s: &mut State, numero: u64, motivo: String) {
    en_su_sitio(s, numero, |s| {
        s.avisar(Tono::Mal(Sujeto::puesto(s)), motivo)
    });
}

/// Ya se puede oír el sonido de otro archivo.
pub(super) fn recibir_sonido(s: &mut State, numero: u64, llega: Llega) {
    en_su_sitio(s, numero, |s| {
        let emision = match llega.sonido {
            Ok(emision) => emision,
            Err(motivo) if llega.a_mano => return s.avisar(Tono::Mal(Sujeto::puesto(s)), motivo),
            Err(_) => return,
        };
        let titulo =
            crate::formato::titulo(&llega.ruta.file_stem().unwrap_or_default().to_string_lossy());
        let quedo = matches!(&de_la_obra(s).sonido, Some(era) if era.sueltos());
        let Some(v) = &mut s.viendo else { return };
        let elegir = llega.a_mano || quedo;
        v.ordenar(Orden::AnadirSonido {
            url: emision.url().to_owned(),
            titulo: titulo.clone(),
            elegir,
        });
        v.sonido_decidido |= elegir;
        if llega.a_mano {
            v.decir(tf!("Sonido: {titulo}"));
        }
        if let Some(m) = &mut v.material {
            m.sonidos.push(Sonido {
                emision,
                titulo: titulo.clone(),
            });
        }
        if llega.a_mano {
            recordar(s, |c| {
                c.sonido = Some(Senas::de_otro_archivo(None, &titulo))
            });
            apuntar(s, |x| x.sonido = Some(llega.ruta));
        }
    });
}

/// Unos subtítulos ya leídos: entran en la lista, o en el sitio de los mismos leídos de otra manera.
pub(super) fn recibir_subtitulos(
    s: &mut State,
    emision: Box<Emision>,
    cuales: Subtitulos,
    ponerlos: bool,
) {
    let Some(v) = &mut s.viendo else { return };
    let Some(ruta) = cuales.fuente.clone() else {
        return;
    };
    let mut poner = ponerlos;
    let hay = v.material.as_mut().and_then(|m| {
        let i = m.subtitulos.iter().position(|(e, c)| {
            c.fuente.as_ref() == Some(&ruta) || e.origen().ruta().as_ref() == Some(&ruta)
        })?;
        Some(m.subtitulos.remove(i))
    });
    if let Some((antes, _)) = &hay {
        let suya = |p: &&undaload_reproductor::Pista| p.origen.as_deref() == Some(antes.url());
        if let Some((id, puesta)) = v.de(Tipo::Subtitulos).find(suya).map(|p| (p.id, p.puesta)) {
            v.ordenar(Orden::QuitarSubtitulos(id));
            poner |= puesta;
        }
    }
    v.anadir_subtitulos(emision.url(), &cuales, poner);
    if poner {
        v.subtitulos_decididos = true;
    }
    if ponerlos {
        // Van con su hora: la que se hubiera puesto era de otros. Los mismos con otras letras la conservan.
        if hay.is_none() && v.retraso != 0.0 {
            v.retraso = 0.0;
            v.ordenar(Orden::Retraso(0.0));
        }
        v.decir(match (&hay, &cuales.codificacion) {
            (Some(_), Some(c)) => tf!("Subtítulos leídos como {}", nombre_de_letras(c)),
            _ => t!("Subtítulos puestos").to_owned(),
        });
    }
    v.rehacer_tele();
    let suyas = Senas::de_otro_archivo(cuales.idioma, &cuales.titulo);
    let codificacion = cuales.codificacion.clone().filter(|_| hay.is_some());
    if let Some(m) = &mut v.material {
        m.subtitulos.push((*emision, cuales));
    }
    if ponerlos {
        recordar(s, |c| c.subtitulos = Some(Subtitulado::Con(suyas)));
        apuntar(s, |x| {
            x.subtitulos.retain(|a| a.ruta != ruta);
            x.subtitulos.push(Ajeno { ruta, codificacion });
            let sobran = x.subtitulos.len().saturating_sub(MAX_DE_UNO);
            x.subtitulos.drain(..sobran);
        });
    }
}

/// Cambia lo que se recuerda de este vídeo.
fn apuntar(s: &mut State, cambio: impl FnOnce(&mut DeOtro)) {
    let Some(v) = &s.viendo else { return };
    let video = nombre_del_video(v);
    recordar(s, |c| {
        let mut suyo = match c.de_otro.iter().position(|x| x.video == video) {
            Some(i) => c.de_otro.remove(i),
            None => DeOtro {
                video,
                ..DeOtro::default()
            },
        };
        cambio(&mut suyo);
        // El último, al final: si hay demasiados se olvida el que hace más que no se toca.
        c.de_otro.push(suyo);
        let sobran = c.de_otro.len().saturating_sub(MAX_VIDEOS);
        c.de_otro.drain(..sobran);
    });
}

/// Trae lo que se le puso otro día a lo que se acaba de abrir.
pub(super) fn al_abrir(s: &mut State) {
    let Some(v) = s.viendo.as_ref().filter(|v| se_puede(v)) else {
        return;
    };
    let video = nombre_del_video(v);
    let suyo = de_la_obra(s).de_otro.into_iter().find(|x| x.video == video);
    let Some(suyo) = suyo else { return };
    for a in suyo.subtitulos {
        leer_subtitulos(s, a.ruta, a.codificacion, false);
    }
    if let Some(ruta) = suyo.sonido {
        leer_sonido(s, ruta, false);
    }
}

textos! { /// En qué pueden estar escritos, por dónde se usa.
const LETRAS: [(&str, &str); 16] = [
    ("windows-1252", t!("Europa occidental")),
    ("windows-1250", t!("Europa central")),
    ("windows-1251", t!("Cirílico (Windows)")),
    ("koi8-r", t!("Cirílico (KOI8-R)")),
    ("windows-1253", t!("Griego")),
    ("windows-1254", t!("Turco")),
    ("windows-1257", t!("Báltico")),
    ("windows-1255", t!("Hebreo")),
    ("windows-1256", t!("Árabe")),
    ("gb18030", t!("Chino simplificado")),
    ("big5", t!("Chino tradicional")),
    ("shift_jis", t!("Japonés (Shift JIS)")),
    ("euc-jp", t!("Japonés (EUC)")),
    ("euc-kr", t!("Coreano")),
    ("windows-1258", t!("Vietnamita")),
    ("windows-874", t!("Tailandés")),
]; }

fn nombre_de_letras(codificacion: &str) -> String {
    let suya = LETRAS
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(codificacion));
    suya.map_or_else(
        || codificacion.to_owned(),
        |(_, nombre)| undaload_idioma::texto(nombre).to_owned(),
    )
}

/// Los que hay puestos no están en Unicode: su archivo y en qué se han leído.
pub fn mal_escritos(v: &Viendo) -> Option<(PathBuf, String)> {
    let puesta = v.de(Tipo::Subtitulos).find(|p| p.puesta)?;
    let url = puesta.origen.as_deref()?;
    // En una imagen de muestra no hay archivo del que leerlos.
    if v.muestra.is_some() {
        return Some((PathBuf::new(), "windows-1251".to_owned()));
    }
    let (e, c) = v
        .material
        .as_ref()?
        .subtitulos
        .iter()
        .find(|(e, _)| e.url() == url)?;
    let ruta = c.fuente.clone().or_else(|| e.origen().ruta())?;
    Some((ruta, c.codificacion.clone()?))
}

/// El menú para decir en qué están escritos los que hay puestos.
pub fn elegir_letras(s: &mut State, donde: impl Into<PopupAnchor>, tx: &mut Tx) {
    const LETRA: &str = "letras:";
    let Some(v) = &mut s.viendo else { return };
    v.lista = None;
    let numero = v.numero;
    let Some((ruta, actual)) = mal_escritos(v) else {
        return;
    };
    // GBK es parte de GB18030, y así lo llama quien lo adivina.
    let actual = if actual.eq_ignore_ascii_case("gbk") {
        "gb18030".to_owned()
    } else {
        actual
    };
    let una = |(codigo, nombre): &(&'static str, &'static str)| {
        Linea::nueva(format!("{LETRA}{codigo}"), undaload_idioma::texto(nombre))
            .marcada(actual.eq_ignore_ascii_case(codigo))
    };
    let hoja = Hoja::con_grupos(vec![LETRAS.iter().map(una).collect()]);
    menus::abrir_hoja(s, hoja, donde, tx, move |s: &mut State, elegida, _| {
        if let Some(codigo) = elegida.strip_prefix(LETRA) {
            let (ruta, codigo) = (ruta.clone(), codigo.to_owned());
            en_su_sitio(s, numero, |s| leer_subtitulos(s, ruta, Some(codigo), true));
        }
    });
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use super::super::Material;
    use super::*;
    use crate::escenas::pista;

    /// Un episodio abierto, servido de verdad, con sus subtítulos de dentro.
    fn viendo(s: &mut State, base: &Path, video: &str) -> Rc<RefCell<Vec<Orden>>> {
        let ruta = base.join(video);
        std::fs::write(&ruta, "un vídeo").expect("escribe");
        let motores = s.entorno.motores();
        let numero = s.entorno.numero();
        let (enviar, recibir) = std::sync::mpsc::channel();
        s.entorno.lanzar(async move {
            let _ = enviar.send(motores.emitir_archivo(&ruta).await);
        });
        let emision = recibir.recv().expect("contesta").expect("se sirve");
        let mut v = Viendo::nuevo(numero, video, 0, &base.join(video));
        v.mostrar(20.0, 900.0, 0.5);
        v.pistas = vec![
            pista(1, Tipo::Imagen, "", "", true),
            pista(1, Tipo::Audio, "eng", "", true),
            pista(1, Tipo::Subtitulos, "eng", "", true),
        ];
        v.material = Some(Material {
            emision,
            enlinea: None,
            sonido_en_linea: None,
            subtitulos: Vec::new(),
            sonidos: Vec::new(),
            vista: Default::default(),
            disco: None,
            dolby: false,
        });
        let ordenes = v.de_prueba();
        s.viendo = Some(v);
        ordenes
    }

    fn hasta(s: &mut State, que: impl Fn(&State) -> bool) {
        let limite = Instant::now() + Duration::from_secs(20);
        while !que(s) {
            assert!(Instant::now() < limite, "no llega");
            match s.entorno.siguiente_evento() {
                Some(evento) => crate::runtime::aplicar(s, evento),
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    fn cuantos(s: &State) -> (usize, usize) {
        let m = s.viendo.as_ref().and_then(|v| v.material.as_ref());
        m.map_or((0, 0), |m| (m.subtitulos.len(), m.sonidos.len()))
    }

    #[test]
    fn lo_de_otro_archivo_se_recuerda_con_su_video_y_no_con_el_siguiente() {
        let base = std::env::temp_dir().join(format!("undaload-ajenos-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        let (srt, doblaje) = (base.join("ruso.srt"), base.join("Doblaje.mp3"));
        // «Привет, как дела» en windows-1251.
        let ruso = b"1\n00:00:01,000 --> 00:00:02,000\n\xcf\xf0\xe8\xe2\xe5\xf2, \xea\xe0\xea \xe4\xe5\xeb\xe0\n";
        std::fs::write(&srt, ruso).expect("escribe");
        std::fs::write(&doblaje, "un sonido").expect("escribe");
        let mut s = State::default();
        let uno = "Silo.S01E01.mkv";
        let ordenes = viendo(&mut s, &base, uno);

        // Un vídeo o un torrent siguen siendo lo que eran.
        assert!(!soltar(&mut s, &[base.join("otro.mkv")]));
        assert!(!soltar(&mut s, &[srt.clone(), base.join("x.torrent")]));
        assert!(soltar(&mut s, &[srt.clone(), doblaje.clone()]));
        hasta(&mut s, |s| cuantos(s) == (1, 1));
        let puestos = |o: &Orden| {
            matches!(o, Orden::AnadirSubtitulos { elegir: true, .. })
                || matches!(o, Orden::AnadirSonido { elegir: true, .. })
        };
        assert_eq!(ordenes.borrow().iter().filter(|o| puestos(o)).count(), 2);
        let v = s.viendo.as_ref().expect("abierto");
        let suyos = &v.material.as_ref().expect("servido").subtitulos[0].1;
        assert_eq!(suyos.codificacion.as_deref(), Some("windows-1251"));

        // Leídos en otra cosa ocupan el sitio de los de antes.
        leer_subtitulos(&mut s, srt.clone(), Some("koi8-r".into()), true);
        hasta(&mut s, |s| {
            let v = s.viendo.as_ref().expect("abierto");
            let m = v.material.as_ref().expect("servido");
            m.subtitulos[0].1.codificacion.as_deref() == Some("koi8-r")
        });
        assert_eq!(cuantos(&s), (1, 1));

        // En el episodio siguiente no hay nada; al volver al primero, todo como se dejó.
        let ordenes = viendo(&mut s, &base, "Silo.S01E02.mkv");
        al_abrir(&mut s);
        std::thread::sleep(Duration::from_millis(100));
        while let Some(evento) = s.entorno.siguiente_evento() {
            crate::runtime::aplicar(&mut s, evento);
        }
        assert_eq!(cuantos(&s), (0, 0));
        assert!(!ordenes.borrow().iter().any(puestos));
        let ordenes = viendo(&mut s, &base, uno);
        al_abrir(&mut s);
        hasta(&mut s, |s| cuantos(s) == (1, 1));
        let v = s.viendo.as_ref().expect("abierto");
        let suyos = &v.material.as_ref().expect("servido").subtitulos[0].1;
        assert_eq!(suyos.codificacion.as_deref(), Some("koi8-r"));
        let suena = |o: &Orden| matches!(o, Orden::AnadirSonido { elegir: true, .. });
        assert!(
            ordenes.borrow().iter().any(suena),
            "el sonido que se eligió"
        );
        std::fs::remove_dir_all(&base).expect("limpia");
    }

    /// Los lee la app y no el reproductor: el vídeo sigue, y se dice cuáles son los que faltan.
    #[test]
    fn si_el_reproductor_no_puede_con_unos_subtitulos_se_dice_cuales() {
        use undaload_reproductor::Suceso;
        let base = std::env::temp_dir().join(format!("undaload-rotos-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        let srt = base.join("ruso.srt");
        std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,000\nHola\n").expect("escribe");
        let mut s = State::default();
        viendo(&mut s, &base, "Sintel.mkv");
        assert!(soltar(&mut s, &[srt]));
        hasta(&mut s, |s| cuantos(s) == (1, 0));
        let v = s.viendo.as_ref().expect("abierto");
        let numero = v.numero;
        let url = v.material.as_ref().expect("servido").subtitulos[0]
            .0
            .url()
            .to_owned();
        let mut dice = |que: String| {
            s.viendo.as_mut().expect("abierto").letrero = None;
            super::super::recibir_suceso(&mut s, numero, Suceso::SinHacer(que));
            let letrero = s.viendo.as_ref().expect("abierto").letrero.clone();
            letrero.map(|(que, _)| que)
        };
        assert_eq!(
            dice(format!("sub-add {url}: loading failed")).as_deref(),
            Some("Los subtítulos «ruso.srt» no se entienden: se ve sin ellos")
        );
        // De los demás no se culpa a este.
        assert_eq!(
            dice(format!("sub-add {url}2: loading failed")).as_deref(),
            Some("Esos subtítulos no se entienden")
        );
        assert_eq!(dice("seek 10.000: error".to_owned()), None);
        std::fs::remove_dir_all(&base).expect("limpia");
    }

    #[test]
    fn lo_que_no_son_subtitulos_se_dice() {
        let base = std::env::temp_dir().join(format!("undaload-no-son-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        let carta = base.join("carta.srt");
        std::fs::write(&carta, "Querida Ana:").expect("escribe");
        let mut s = State::default();
        viendo(&mut s, &base, "Sintel.mkv");
        assert!(soltar(&mut s, &[carta]));
        hasta(&mut s, |s| s.aviso.is_some());
        assert_eq!(cuantos(&s), (0, 0));
        std::fs::remove_dir_all(&base).expect("limpia");
    }
}
