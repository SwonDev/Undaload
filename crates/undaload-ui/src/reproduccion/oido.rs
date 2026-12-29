//! Sacar los subtítulos del sonido, cuando un vídeo no trae ninguno. Los escribe macOS con lo que oye, en este Mac.
//!
//! Se guardan junto al vídeo con «automaticos» en el nombre, sin pisar nada, y en la lista también lo dicen. Va con el
//! vídeo: al cerrarlo, se deja.

use std::path::PathBuf;

use rune::{PopupAnchor, Tx};
use tokio::task::AbortHandle;
use undaload_engines::ajuste;
use undaload_engines::componentes::Componente;
use undaload_engines::lengua::en_srt;
use undaload_reproductor::Tipo;

use super::detras::Noticia;
use super::{Viendo, idioma, idioma_en_frase, nombre_de_idioma};
use crate::errores::Sujeto;
use crate::menus::{self, Hoja, Linea};
use crate::runtime::Evento;
use crate::state::{State, Tono};

/// Lo que lleva el nombre del archivo, y con lo que se reconoce después.
pub(super) const AUTOMATICOS: &str = "automaticos";

/// Se está escuchando un vídeo. Al soltarlo, se deja.
#[derive(Debug)]
pub struct Oyendo {
    /// Cuánto lleva, de 0 a 1.
    pub va: f32,
    tarea: Option<AbortHandle>,
}

impl Oyendo {
    /// Uno a medias, para las escenas.
    pub(crate) fn de_muestra(va: f32) -> Self {
        Self { va, tarea: None }
    }
}

impl Drop for Oyendo {
    fn drop(&mut self) {
        if let Some(t) = &self.tarea {
            t.abort();
        }
    }
}

/// Lo que cuenta quien escucha.
#[derive(Debug)]
pub enum Llega {
    /// Va por esa parte.
    Va(f32),
    /// Ya están junto al vídeo: cuál era y dónde se han dejado.
    Ya(Result<(PathBuf, PathBuf), String>),
}

/// Se pueden sacar: no trae ningunos, está entero en este Mac y macOS sabe escuchar en algún idioma.
pub fn se_puede(s: &State, v: &Viendo) -> bool {
    let oye = s.lengua.idiomas.as_ref().is_some_and(|i| !i.oye.is_empty());
    // En una imagen de muestra no hay archivo ni conversor.
    let conversor = v.muestra.is_some() || con_que(s).is_some();
    oye && conversor
        && super::traer::hace_falta(v)
        && super::traer::entero(v)
        && v.de(Tipo::Audio).next().is_some()
}

fn con_que(s: &State) -> Option<PathBuf> {
    let c = s.entorno.componentes()?.detectar(Componente::Conversor)?;
    Some(c.ruta)
}

/// En qué idioma se habla, si lo dice la pista que suena.
fn se_habla(v: &Viendo) -> Option<&'static str> {
    let suena = v.de(Tipo::Audio).find(|p| p.puesta)?;
    idioma(suena.idioma.as_deref()?)
}

/// El idioma del que suena no está puesto en macOS: cómo se llama.
pub fn no_lo_oye(s: &State, v: &Viendo) -> Option<String> {
    let suyo = se_habla(v)?;
    let hay = s.lengua.idiomas.as_ref()?;
    hay.el_que_oye(suyo, s.cine.idiomas.escritos())
        .is_none()
        .then(|| idioma_en_frase(suyo))
}

/// Los saca. Si no se sabe en qué idioma se habla, lo pregunta con un menú.
pub fn sacar(s: &mut State, donde: impl Into<PopupAnchor>, tx: &mut Tx) {
    const IDIOMA: &str = "habla:";
    let (Some(v), Some(hay)) = (&s.viendo, &s.lengua.idiomas) else {
        return;
    };
    let mios = s.cine.idiomas.escritos();
    if let Some(suyo) = se_habla(v).and_then(|i| hay.el_que_oye(i, mios)) {
        let suyo = suyo.to_owned();
        escuchar(s, suyo);
        return;
    }
    let mut raices: Vec<&str> = Vec::new();
    for c in &hay.oye {
        let raiz = c.split('_').next().unwrap_or(c);
        if !raices.contains(&raiz) {
            raices.push(raiz);
        }
    }
    // Los de la persona, delante.
    let puesto = |r: &str| s.cine.idiomas.a_secas().position(|m| m == r);
    raices.sort_by_key(|r| (puesto(r).unwrap_or(usize::MAX), nombre_de_idioma(r)));
    let lineas = raices.iter().filter_map(|r| {
        let suyo = hay.el_que_oye(r, mios)?;
        let nombre = tf!("Se habla en {}", idioma_en_frase(r));
        Some(Linea::nueva(format!("{IDIOMA}{suyo}"), nombre))
    });
    let (hoja, numero) = (Hoja::con_grupos(vec![lineas.collect()]), v.numero);
    menus::abrir_hoja(s, hoja, donde, tx, move |s: &mut State, elegido, _| {
        let sigue = s.viendo.as_ref().is_some_and(|v| v.numero == numero);
        if let Some(codigo) = elegido.strip_prefix(IDIOMA).filter(|_| sigue) {
            escuchar(s, codigo.to_owned());
        }
    });
}

fn escuchar(s: &mut State, codigo: String) {
    let (programa, ffmpeg) = (crate::lengua::programa(s), con_que(s));
    let buzon = s.entorno.buzon();
    let Some(v) = &s.viendo else { return };
    let (Some(programa), Some(ffmpeg), Some(video)) = (programa, ffmpeg, v.en_disco()) else {
        s.avisar(
            Tono::Mal(Sujeto::puesto(s)),
            t!("Ahora no se puede escuchar este vídeo"),
        );
        return;
    };
    let flujo = v
        .de(Tipo::Audio)
        .find(|p| p.puesta)
        .filter(|p| p.origen.is_none());
    let (flujo, numero, dura) = (flujo.and_then(|p| p.flujo), v.numero, v.duracion);
    let raiz = codigo.split('_').next().unwrap_or("und").to_owned();
    let aviso = buzon.clone();
    let tarea = s.entorno.lanzar_cortable(async move {
        let va = |t: f64| {
            if let Some(dura) = dura.filter(|d| *d > 0.0) {
                let parte = (t / dura).clamp(0.0, 1.0) as f32;
                aviso.enviar(Evento::Cine(Noticia::Oido(numero, Llega::Va(parte))));
            }
        };
        let fin = async {
            let frases = programa
                .escuchar(&ffmpeg, &video, flujo, &codigo, va)
                .await?;
            if frases.is_empty() {
                return Err(t!("No se ha oído hablar a nadie").into());
            }
            let suyo = video.clone();
            let ruta = tokio::task::spawn_blocking(move || {
                let que = format!("{AUTOMATICOS}.{raiz}");
                ajuste::guardar_al_lado(&suyo, &que, "srt", &en_srt(&frases))
            })
            .await??;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>((video, ruta))
        }
        .await;
        buzon.enviar(Evento::Cine(Noticia::Oido(
            numero,
            Llega::Ya(fin.map_err(undaload_engines::fallos::en_frase)),
        )));
    });
    if let Some(v) = &mut s.viendo {
        v.oido = Some(Oyendo {
            va: 0.0,
            tarea: Some(tarea),
        });
    }
}

/// Deja de escuchar. No queda nada a medias.
pub fn dejar(s: &mut State) {
    if let Some(v) = &mut s.viendo {
        v.oido = None;
    }
}

pub(super) fn recibir(s: &mut State, numero: u64, llega: Llega) {
    if let Some(clave) = super::otras::de_quien(s, numero) {
        super::otras::con(s, &clave, |s| recibir(s, numero, llega));
        return;
    }
    let Some(v) = s
        .viendo
        .as_mut()
        .filter(|v| v.numero == numero && v.oido.is_some())
    else {
        return;
    };
    match llega {
        Llega::Va(parte) => {
            if let Some(o) = &mut v.oido {
                o.va = o.va.max(parte);
            }
        }
        Llega::Ya(fin) => {
            v.oido = None;
            match fin {
                Ok((video, ruta)) => {
                    if s.cine.panel == Some(super::cine::Panel::Traer) {
                        s.cine.panel = None;
                    }
                    let dicho = t!("Subtítulos automáticos puestos: puede haber errores");
                    super::subtitulos::poner_ya(s, &video, &ruta, dicho.to_owned());
                }
                Err(motivo) => s.avisar(Tono::Mal(Sujeto::puesto(s)), motivo),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::escenas::pista;
    use undaload_engines::lengua::Idiomas;

    fn viendo(idioma: &str) -> State {
        let mut s = State {
            lengua: crate::lengua::DelMac::de_muestra(Idiomas {
                oye: vec!["en_US".into(), "es_ES".into()],
                traduce: Vec::new(),
            }),
            ..State::default()
        };
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Charla.mkv"));
        v.mostrar(20.0, 900.0, 0.5);
        v.pistas = vec![pista(1, Tipo::Audio, idioma, "", true)];
        s.viendo = Some(v);
        s
    }

    #[test]
    fn se_dice_si_macos_no_oye_el_idioma_del_video() {
        let s = viendo("fre");
        let v = s.viendo.as_ref().expect("abierto");
        assert_eq!(no_lo_oye(&s, v).as_deref(), Some("francés"));
        for sabe in ["spa", ""] {
            let s = viendo(sabe);
            assert_eq!(no_lo_oye(&s, s.viendo.as_ref().expect("abierto")), None);
        }
    }

    #[test]
    fn al_dejarlo_lo_que_llegue_ya_no_cuenta() {
        let mut s = viendo("spa");
        s.viendo.as_mut().expect("abierto").oido = Some(Oyendo::de_muestra(0.1));
        recibir(&mut s, 7, Llega::Va(0.4));
        recibir(&mut s, 7, Llega::Va(0.2));
        let va = |s: &State| {
            s.viendo
                .as_ref()
                .and_then(|v| v.oido.as_ref())
                .map(|o| o.va)
        };
        assert_eq!(va(&s), Some(0.4), "no vuelve atrás");
        dejar(&mut s);
        recibir(&mut s, 7, Llega::Ya(Err("algo".into())));
        assert!(va(&s).is_none() && s.aviso.is_none());
    }
}
