//! Arreglar un vídeo que no se abre, sin salir del reproductor. La copia queda a su lado y se abre sola; el original no se
//! toca.
//!
//! Va con el vídeo, como los subtítulos que se sacan del sonido: al cerrarlo, se deja.

use std::path::PathBuf;

use tokio::task::AbortHandle;
use undaload_engines::fallos::{Motivo, Sirve};
use undaload_engines::remontar;
use undaload_engines::servidores::es_de_servidor;

use super::detras::Noticia;
use super::{DANADO, Fase, NO_ES_UN_VIDEO, NO_PUEDE, SIN_NADA_QUE_VER, SUYO, Viendo, elegir};
use crate::biblioteca::acciones::{Vuelta, apilar};
use crate::errores::Sujeto;
use crate::formato;
use crate::runtime::Evento;
use crate::state::{State, Tono};

/// En qué punto está el arreglo.
#[derive(Debug, Default)]
pub enum Arreglo {
    /// No se ha pedido.
    #[default]
    No,
    /// Se está haciendo.
    Va(Arreglando),
    /// Se ha intentado y ese archivo no tiene arreglo.
    Imposible,
}

/// Al soltarlo se deja, y no queda nada a medias.
#[derive(Debug)]
pub struct Arreglando {
    /// Cuánto lleva, de 0 a 1.
    pub va: f32,
    tarea: Option<AbortHandle>,
}

impl Arreglando {
    /// Uno a medias, para las escenas.
    pub(crate) fn de_muestra(va: f32) -> Self {
        Self { va, tarea: None }
    }
}

impl Drop for Arreglando {
    fn drop(&mut self) {
        if let Some(t) = &self.tarea {
            t.abort();
        }
    }
}

/// Lo que cuenta quien lo arregla.
#[derive(Debug)]
pub enum Llega {
    /// Va por esa parte.
    Va(f32),
    /// Ya está la copia: dónde, y el apunte con el que se deshace.
    Ya(Result<(PathBuf, i64), Motivo>),
}

/// Lo que falla es el archivo, y está entero en este Mac: con lo que aún se lea se puede hacer otro.
pub fn se_puede(v: &Viendo, motivo: &str) -> bool {
    let del_archivo = [*DANADO, *NO_ES_UN_VIDEO, *SIN_NADA_QUE_VER, *NO_PUEDE].contains(&motivo);
    del_archivo
        && matches!(v.arreglo, Arreglo::No)
        && v.en_linea.is_none()
        && v.disco().is_none()
        && !v.de_audio
        && !v.es_un_trozo
        && !es_de_servidor(&v.ruta)
        && super::traer::entero(v)
}

/// Hace la copia arreglada y la abre.
pub fn arreglar(s: &mut State) {
    let Some(v) = &s.viendo else { return };
    let Fase::Fallo(motivo) = &v.fase else { return };
    if !se_puede(v, motivo) {
        return;
    }
    // El archivo se abría y lo que no se entiende es la imagen: volver a montarlo daría lo mismo.
    let de_nuevo = motivo == *NO_PUEDE;
    let Some(ruta) = v.en_disco() else {
        s.avisar(
            Tono::Mal(Sujeto::puesto(s)),
            t!("No se encuentra el archivo. Vuelve a abrirlo y prueba otra vez"),
        );
        return;
    };
    let (numero, titulo) = (v.numero, tf!("Arreglar «{}»", v.titulo));
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let componentes = s.entorno.componentes().cloned();
    let tarea = s.entorno.lanzar_cortable(async move {
        let (contar, instalar) = (buzon.clone(), buzon.clone());
        let ultimo = std::sync::atomic::AtomicU32::new(0);
        let avance = move |parte: f32| {
            // De punto en punto: el conversor habla varias veces por segundo.
            let punto = (parte * 100.0) as u32;
            if ultimo.swap(punto, std::sync::atomic::Ordering::Relaxed) != punto {
                contar.enviar(Evento::Cine(Noticia::Arreglo(numero, Llega::Va(parte))));
            }
        };
        let fin = async {
            let donde = motores.donde_dejar_copia(&ruta)?;
            let hecho = remontar::arreglar(
                &ruta,
                &donde,
                de_nuevo,
                componentes.as_ref(),
                &move |c, e| instalar.enviar(Evento::Componente(c, e)),
                &avance,
            )
            .await?;
            let apuntado = motores.apuntar_hecho(&titulo, ruta, hecho.clone()).await?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>((hecho, apuntado.apunte))
        }
        .await;
        let llega = Llega::Ya(fin.map_err(Motivo::from));
        buzon.enviar(Evento::Cine(Noticia::Arreglo(numero, llega)));
    });
    if let Some(v) = &mut s.viendo {
        v.arreglo = Arreglo::Va(Arreglando {
            va: 0.0,
            tarea: Some(tarea),
        });
    }
}

/// Deja de arreglarlo.
pub fn dejar(s: &mut State) {
    if let Some(v) = &mut s.viendo {
        v.arreglo = Arreglo::No;
    }
}

pub(super) fn recibir(s: &mut State, numero: u64, llega: Llega) {
    if let Some(clave) = super::otras::de_quien(s, numero) {
        super::otras::con(s, &clave, |s| recibir(s, numero, llega));
        return;
    }
    let Some(v) = s.viendo.as_mut().filter(|v| v.numero == numero) else {
        return;
    };
    let Arreglo::Va(a) = &mut v.arreglo else {
        return;
    };
    match llega {
        // Si hay que hacer la imagen de nuevo, empieza otra vez: la barra no vuelve atrás.
        Llega::Va(parte) => a.va = a.va.max(parte),
        Llega::Ya(Ok((ruta, apunte))) => abrir_lo_arreglado(s, ruta, apunte),
        Llega::Ya(Err(motivo)) if motivo.sirve == Some(Sirve::OtraCopia) => {
            v.arreglo = Arreglo::Imposible;
            v.fase = Fase::Fallo(tf!(
                "No se puede arreglar: {}",
                formato::minuscula(&motivo.dicho)
            ));
        }
        // Lo que ha fallado no es el archivo: el disco lleno, por ejemplo. Se puede repetir.
        Llega::Ya(Err(motivo)) => {
            v.arreglo = Arreglo::No;
            let de = Sujeto::puesto(s);
            s.avisar(Tono::Mal(de), formato::mayuscula(&motivo.dicho));
        }
    }
}

/// Por donde se iba, que quien le da a arreglar ya había dicho que quería verlo.
fn abrir_lo_arreglado(s: &mut State, ruta: PathBuf, apunte: i64) {
    let Some(v) = &s.viendo else { return };
    let (id, desde, en_privado) = (v.id.clone(), v.desde, v.en_privado);
    let titulo = tf!("Arreglar «{}»", v.titulo);
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    let detalle = tf!("Queda a su lado: «{nombre}». El original no se ha tocado");
    if id.starts_with(SUYO) {
        elegir::ver_suyo(s, &ruta);
    } else {
        elegir::ver_hecho(s, &id, ruta, false);
    }
    if let Some(p) = &mut s.por_abrir {
        p.en_segundo = (desde >= 1.0).then_some(desde as u32);
        p.en_privado = en_privado;
    }
    apilar(s, Vuelta::Diario { apunte, titulo });
    s.avisar_con_vuelta(t!("Vídeo arreglado"), detalle);
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use undaload_engines::detalle::Archivo;

    use super::*;

    fn con_fallo(motivo: &str) -> State {
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("/v/Charla.mkv"));
        v.archivos = vec![Archivo {
            indice: 0,
            ruta: "/v/Charla.mkv".into(),
            tamano: 10,
            bajado: 10,
            elegido: true,
            prioritario: false,
            recuperable: None,
        }];
        v.fase = Fase::Fallo(motivo.to_owned());
        State {
            viendo: Some(v),
            ..State::default()
        }
    }

    fn puede(s: &State) -> bool {
        let v = s.viendo.as_ref().expect("abierto");
        let Fase::Fallo(motivo) = &v.fase else {
            panic!("{:?}", v.fase)
        };
        se_puede(v, motivo)
    }

    #[test]
    fn solo_se_ofrece_si_lo_que_falla_es_el_archivo_y_esta_entero() {
        for mal in [*DANADO, *NO_ES_UN_VIDEO, *SIN_NADA_QUE_VER, *NO_PUEDE] {
            let mut s = con_fallo(mal);
            assert!(puede(&s), "{mal}");
            s.viendo.as_mut().expect("abierto").archivos[0].bajado = 4;
            assert!(!puede(&s), "aún está bajando");
        }
        assert!(!puede(&con_fallo(
            "El reproductor no contesta. Prueba otra vez"
        )));
        let mut s = con_fallo(*DANADO);
        s.viendo.as_mut().expect("abierto").ruta = "/.undaload-servidores/x/M.mkv".into();
        assert!(!puede(&s), "no está en este Mac");
    }

    #[test]
    fn si_no_tiene_arreglo_se_dice_por_que_y_se_ofrece_otra() {
        let mut s = con_fallo(*DANADO);
        let va = |s: &mut State| {
            s.viendo.as_mut().expect("abierto").arreglo = Arreglo::Va(Arreglando::de_muestra(0.1));
        };
        va(&mut s);
        recibir(&mut s, 7, Llega::Va(0.4));
        recibir(&mut s, 7, Llega::Va(0.2));
        let v = s.viendo.as_ref().expect("abierto");
        assert!(
            matches!(&v.arreglo, Arreglo::Va(a) if a.va == 0.4),
            "no vuelve atrás"
        );

        recibir(&mut s, 7, Llega::Ya(Err("El disco está lleno".into())));
        assert!(puede(&s) && s.aviso.is_some(), "se puede repetir");

        va(&mut s);
        let cortado = Motivo::con(Sirve::OtraCopia, "Está cortado");
        recibir(&mut s, 7, Llega::Ya(Err(cortado)));
        let v = s.viendo.as_ref().expect("abierto");
        let Fase::Fallo(motivo) = &v.fase else {
            panic!("{:?}", v.fase)
        };
        assert_eq!(motivo, "No se puede arreglar: está cortado");
        assert!(!puede(&s) && super::super::hace_falta_otra(v, motivo).is_some());
    }

    #[test]
    fn al_dejarlo_lo_que_llegue_ya_no_cuenta() {
        let mut s = con_fallo(*DANADO);
        s.viendo.as_mut().expect("abierto").arreglo = Arreglo::Va(Arreglando::de_muestra(0.1));
        dejar(&mut s);
        recibir(&mut s, 7, Llega::Ya(Ok(("/v/otro.mkv".into(), 1))));
        assert!(puede(&s) && s.aviso.is_none() && s.por_abrir.is_none());
    }
}
