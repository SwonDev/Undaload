//! El vídeo de un ejemplo, en pequeño y sin sonido: al dejar el puntero sobre su tarjeta, o en su ficha.
//!
//! Lo abre el reproductor de siempre, en su proceso encerrado, y de uno en uno: en la rejilla no se
//! decodifica nada más. Si el reproductor no está instalado no se instala para esto; se ve la imagen fija.
//! El vídeo se tiene en memoria mientras se ve: no pasa por el disco.

use std::time::{Duration, Instant};

use rune::{NativeSurface, Tx};
use undaload_engines::emision::Emision;
use undaload_reproductor::{Orden, Reproductor, Suceso};

use super::Noticia as DeExplorar;
use crate::runtime::Evento;
use crate::state::State;

/// Lo que hay que dejar quieto el puntero: al pasar por encima de camino a otra no arranca nada.
const QUIETO: Duration = Duration::from_millis(350);
/// Lo más que ocupa el vídeo pequeño de un ejemplo.
const TOPE: usize = 16 * 1024 * 1024;

/// Lo que llega de fuera.
#[derive(Debug)]
pub enum Noticia {
    /// Ya se puede servir al reproductor, o no se ha podido traer.
    Traido(u64, Option<Box<Emision>>),
    /// Lo que cuenta el reproductor.
    Suceso(u64, Suceso),
}

enum Fase {
    /// El puntero acaba de llegar.
    Quieto(Instant),
    /// Trayéndolo.
    Llega,
    /// Con el reproductor en marcha.
    Abierto(Box<Abierto>),
    /// No se puede: no se insiste con este.
    No,
}

struct Abierto {
    reproductor: Reproductor,
    emision: Emision,
    /// Ya ha pintado algo.
    pinta: bool,
}

/// El que se está viendo, o a punto.
pub struct Previa {
    url: String,
    numero: u64,
    fase: Fase,
    /// La persona ha pedido oírlo.
    suena: bool,
}

/// Qué vídeo habría que estar viendo: el de debajo del puntero o, si no, el de la ficha.
fn quiere(s: &State) -> Option<String> {
    let e = &s.explorar;
    // Donde se ve la ficha de un modelo: en su muro o en lo encontrado.
    let a_la_vista = crate::vista::en_explorar(s)
        || s.ficha()
            .is_some_and(|r| super::la_del_resultado(s, r).is_some());
    if !a_la_vista || !s.oceano.en_foco.get() || s.dialogo.is_some() || crate::vista::tapada(s) {
        return None;
    }
    // Las mismas reglas que las imágenes.
    if !crate::caratulas::se_pregunta(s) {
        return None;
    }
    // Con «Reducir movimiento» y por Tor, que va despacio, solo si se pide.
    let solo = !s.oceano.quieto.get() && !s.preferencias.privada;
    let debajo = e
        .encima
        .filter(|_| solo)
        .and_then(|i| e.tarjetas.get(i)?.muestras.first()?.video.clone());
    debajo.or_else(|| {
        let a = e.ficha.as_ref().filter(|a| !a.fuera)?;
        let muestra = a.muestras().get(a.muestra)?;
        let se_mueve = (solo || a.en_movimiento) && a.se_ensena(s, a.muestra);
        se_mueve.then(|| muestra.video.clone()).flatten()
    })
}

/// La imagen del vídeo de esa dirección, si ya se mueve.
pub fn superficie<'a>(s: &'a State, url: &str) -> Option<&'a NativeSurface> {
    let p = s.explorar.previa.as_ref().filter(|p| p.url == url)?;
    match &p.fase {
        Fase::Abierto(a) if a.pinta => Some(a.reproductor.superficie()),
        _ => None,
    }
}

/// ¿Se oye el de esa dirección? Nada si aún no se mueve.
pub fn suena(s: &State, url: &str) -> Option<bool> {
    superficie(s, url)?;
    s.explorar.previa.as_ref().map(|p| p.suena)
}

/// Lo pone a sonar o lo calla. Con otro empieza callado otra vez.
pub fn alternar_sonido(s: &mut State) {
    let Some(p) = &mut s.explorar.previa else {
        return;
    };
    if let Fase::Abierto(a) = &p.fase {
        p.suena = !p.suena;
        a.reproductor
            .ordenar(Orden::Volumen(if p.suena { 100.0 } else { 0.0 }));
        a.reproductor.ordenar(Orden::Silencio(!p.suena));
    }
}

/// Lo que toca en cada vuelta de la interfaz.
pub(super) fn latir(s: &mut State, tx: &mut Tx) -> bool {
    let quiere = quiere(s);
    if s.explorar.previa.as_ref().map(|p| &p.url) != quiere.as_ref() {
        let habia = s.explorar.previa.is_some();
        // Al soltar el de antes se acaba su proceso y se va de la memoria.
        s.explorar.previa = quiere.map(|url| Previa {
            url,
            numero: s.entorno.numero(),
            fase: Fase::Quieto(Instant::now()),
            suena: false,
        });
        if s.explorar.previa.is_some() {
            tx.wake_after(QUIETO);
        }
        return habia;
    }
    let Some(p) = &mut s.explorar.previa else {
        return false;
    };
    let Fase::Quieto(desde) = p.fase else {
        return false;
    };
    let falta = QUIETO.saturating_sub(desde.elapsed());
    if !falta.is_zero() {
        tx.wake_after(falta);
        return false;
    }
    if crate::reproduccion::lanzador(s).is_none() {
        if let Some(p) = &mut s.explorar.previa {
            p.fase = Fase::No;
        }
        return false;
    }
    traer(s);
    false
}

fn traer(s: &mut State) {
    let Some(p) = &mut s.explorar.previa else {
        return;
    };
    p.fase = Fase::Llega;
    let (url, numero) = (p.url.clone(), p.numero);
    let (infra, motores, buzon) = (s.entorno.infra(), s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let traido = async {
            let bytes = infra.traer(&url, TOPE).await?;
            motores.emitir_trozo(bytes, "mp4").await.ok().map(Box::new)
        }
        .await;
        let noticia = DeExplorar::Previa(Noticia::Traido(numero, traido));
        buzon.enviar(Evento::Explorar(noticia));
    });
}

pub(super) fn recibir(s: &mut State, noticia: Noticia) {
    let numero = match &noticia {
        Noticia::Traido(n, _) | Noticia::Suceso(n, _) => *n,
    };
    let lanzador = crate::reproduccion::lanzador(s);
    let despertador = crate::reproduccion::despertador_de_la_imagen(s);
    let buzon = s.entorno.buzon();
    // Si el puntero ya está en otra, lo que llegue se suelta aquí.
    let Some(p) = s.explorar.previa.as_mut().filter(|p| p.numero == numero) else {
        return;
    };
    match noticia {
        Noticia::Traido(_, None) => p.fase = Fase::No,
        Noticia::Traido(_, Some(emision)) => {
            let contar = move |suceso| {
                let noticia = DeExplorar::Previa(Noticia::Suceso(numero, suceso));
                buzon.enviar(Evento::Explorar(noticia));
            };
            p.fase = lanzador
                .and_then(|l| Reproductor::arrancar(&l, emision.puerto(), contar, despertador).ok())
                .map_or(Fase::No, |reproductor| {
                    Fase::Abierto(Box::new(Abierto {
                        reproductor,
                        emision: *emision,
                        pinta: false,
                    }))
                });
        }
        Noticia::Suceso(_, suceso) => {
            let Fase::Abierto(abierto) = &mut p.fase else {
                return;
            };
            let Abierto {
                reproductor,
                emision,
                pinta,
                ..
            } = &mut **abierto;
            match suceso {
                Suceso::Listo => {
                    reproductor.ordenar(Orden::Silencio(true));
                    reproductor.ordenar(Orden::Abrir {
                        url: emision.url().to_owned(),
                        desde: 0.0,
                        volumen: 0.0,
                        pausa: false,
                        lista: false,
                        de_audio: false,
                    });
                }
                Suceso::Proporcion(p) if p.is_finite() && p > 0.0 => {
                    // El doble de lo que mide una tarjeta, para que se vea nítido.
                    let ancho = 680.0_f64.min(960.0 * p);
                    reproductor.ordenar(Orden::Tamano {
                        ancho: ancho.round() as u32,
                        alto: (ancho / p).round().clamp(2.0, 1_600.0) as u32,
                    });
                }
                Suceso::Cuadro(_) => *pinta = true,
                Suceso::Final(true) => {
                    reproductor.ordenar(Orden::Ir {
                        segundo: 0.0,
                        exacto: false,
                    });
                    reproductor.ordenar(Orden::Pausa(false));
                }
                Suceso::Fallo(_) | Suceso::Muerto => p.fase = Fase::No,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::escenas::ESCENAS;

    fn escena(nombre: &str) -> State {
        let mut s = State::default();
        let (_, preparar) = ESCENAS.iter().find(|(n, _)| *n == nombre).expect("escena");
        preparar(&mut s);
        s
    }

    #[test]
    fn solo_se_mueve_lo_que_esta_debajo_del_puntero() {
        let mut s = escena("explorar");
        assert_eq!(quiere(&s), None);
        let con_video = s
            .explorar
            .tarjetas
            .iter()
            .position(|t| t.muestras.first().is_some_and(|m| m.video.is_some()))
            .unwrap();
        s.explorar.encima = Some(con_video);
        assert!(quiere(&s).is_some());
        // Con «Reducir movimiento», sin el foco o con un cuadro delante, nada.
        s.oceano.quieto.set(true);
        assert_eq!(quiere(&s), None);
        s.oceano.quieto.set(false);
        s.oceano.en_foco.set(false);
        assert_eq!(quiere(&s), None);
        s.oceano.en_foco.set(true);
        // Una imagen fija no arranca nada.
        s.explorar.encima = Some(0);
        assert_eq!(quiere(&s), None);
    }

    #[test]
    fn al_irse_el_puntero_se_suelta() {
        let mut s = escena("explorar");
        s.explorar.encima = Some(3);
        latir(&mut s, &mut Tx::default());
        assert!(s.explorar.previa.is_some());
        s.explorar.encima = None;
        latir(&mut s, &mut Tx::default());
        assert!(s.explorar.previa.is_none());
    }

    #[test]
    fn sin_reproductor_se_queda_la_imagen_fija() {
        let mut s = escena("explorar");
        s.explorar.encima = Some(3);
        latir(&mut s, &mut Tx::default());
        let p = s.explorar.previa.as_mut().unwrap();
        p.fase = Fase::Quieto(Instant::now() - QUIETO * 2);
        latir(&mut s, &mut Tx::default());
        let p = s.explorar.previa.as_ref().unwrap();
        assert!(matches!(p.fase, Fase::No));
        assert!(superficie(&s, &p.url).is_none());
    }

    /// Por Tor no se trae nada que no se haya pedido, y lo de adultos no se mueve sin destaparlo.
    #[test]
    fn por_tor_y_lo_tapado_esperan_a_que_se_pida() {
        let mut s = escena("explorar");
        let con_video = |t: &Arc<undaload_sources::explorar::Tarjeta>| {
            t.muestras.first().is_some_and(|m| m.video.is_some())
        };
        let i = s.explorar.tarjetas.iter().position(con_video).unwrap();
        let mut tarjeta = Arc::unwrap_or_clone(s.explorar.tarjetas[i].clone());
        s.preferencias.privada = true;
        s.explorar.encima = Some(i);
        assert_eq!(quiere(&s), None);
        s.explorar.encima = None;
        tarjeta.muestras[0].adulta = true;
        // Lo de Civitai va destapado: ya se ha pedido al poner su cuenta.
        tarjeta.sitio = undaload_sources::cuentas::Sitio::HuggingFace;
        crate::explorar::abrir_para_escena(
            &mut s,
            Arc::new(tarjeta),
            crate::explorar::Contenido::Llega,
        );
        s.explorar.ficha.as_mut().unwrap().en_movimiento = true;
        assert_eq!(quiere(&s), None, "tapado");
        s.explorar.ficha.as_mut().unwrap().destapada = true;
        assert!(quiere(&s).is_some());
    }
}
