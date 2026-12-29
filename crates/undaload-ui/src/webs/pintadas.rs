//! Las webs que no enseñan nada hasta que corren sus guiones. Las corre Blood, enjaulado y sin red propia
//! ([`EnLaJaula`]): lo que pide la página pasa por las mismas comprobaciones que el navegador.
//!
//! Solo hace falta para reconocerlas, si su guion consulta una interfaz que también nos contesta. Si no, se corre en cada
//! búsqueda ([`Buscador::pintada`]). Lo que da es para leer la lista: al asistente no le llega.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use undaload_brain::agente::web::SinLeer;
use undaload_sources::net::Response;
use undaload_sources::propio::{self, Llegada, NoVale, Pregunta, Reconocida, Red};

use super::DeLaPersona;
use crate::agente::ojos::{Abiertos, EnLaJaula};
use crate::state::State;

/// Páginas que se corren para reconocer una: cada una tarda.
const SE_CORREN: usize = 8;
/// Lo que sigue abierto sin usarse.
const SE_SUELTA: Duration = Duration::from_secs(120);

/// Deja a mano con qué correr los guiones, por donde salga ahora la app. No arranca nada hasta que hace falta, y se cierra
/// solo.
pub(crate) fn preparar(s: &State) {
    let suyos = EnLaJaula::con(s, Abiertos::default()).map(Arc::new);
    let infra = s.entorno.infra.clone();
    infra.vivas().poner_ojos(suyos.clone());
    if let Some(suyos) = suyos {
        s.entorno.lanzar(async move {
            tokio::time::sleep(SE_SUELTA).await;
            infra.vivas().soltar_ojos(&suyos);
        });
    }
}

/// Trae esa página después de correr sus guiones, y lo que han consultado.
pub(crate) async fn ver(ojos: &EnLaJaula, url: &str) -> Result<(Llegada, Vec<String>), NoVale> {
    let vista = ojos.ver(url).await.map_err(|no| match no {
        SinLeer::OtraWeb(cual) => NoVale::OtraWeb(cual),
        SinLeer::NoPuede | SinLeer::Parado => NoVale::ConGuion,
    })?;
    if vista.html.len() > propio::TOPE {
        return Err(NoVale::ConGuion);
    }
    let consultas = vista.consultas.into_iter().map(|c| c.direccion).collect();
    let llega = Llegada {
        direccion: vista.direccion,
        respuesta: Response {
            status: 200,
            headers: vec![(
                "content-type".to_owned(),
                "text/html; charset=utf-8".to_owned(),
            )],
            body: vista.html.into_bytes(),
        },
    };
    Ok((llega, consultas))
}

/// La misma red, corriendo los guiones de las páginas que sin ellos se quedan vacías.
struct Pintando<'a> {
    red: &'a DeLaPersona<'a>,
    ojos: &'a EnLaJaula,
    quedan: AtomicUsize,
    consultas: Mutex<Vec<String>>,
}

impl Red for Pintando<'_> {
    async fn pedir(&self, que: Pregunta) -> Result<Llegada, NoVale> {
        let envia = que.cuerpo.is_some();
        // Primero, sin correr nada: lo que no es una página se lee tal cual, y a la que no quiere programas no se le insiste.
        let llega = self.red.pedir(que).await?;
        let queda = |q: usize| q.checked_sub(1);
        if envia || llega.respuesta.status != 200 || !propio::la_pinta_un_guion(&llega) {
            return Ok(llega);
        }
        // Sin correrla parecería que no da nada, y con eso se comprueba que las demás sí buscan.
        self.quedan
            .try_update(Ordering::AcqRel, Ordering::Acquire, queda)
            .map_err(|_| NoVale::ConGuion)?;
        let (pintada, consultas) = ver(self.ojos, &llega.direccion).await?;
        let mut todas = self
            .consultas
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        todas.extend(consultas);
        Ok(pintada)
    }

    fn pinta(&self) -> bool {
        true
    }
}

/// Reconoce una web de esas. Nada si no hay con qué, o si tampoco así.
pub(super) async fn reconocer(
    donde: &str,
    palabra: Option<&str>,
    red: &DeLaPersona<'_>,
) -> Option<Result<Reconocida, NoVale>> {
    let ojos = red.infra.vivas().ojos()?;
    let pintando = Pintando {
        red,
        ojos: &ojos,
        quedan: AtomicUsize::new(SE_CORREN),
        consultas: Mutex::default(),
    };
    let fin = propio::reconocer(donde, palabra, &pintando).await;
    let consultas = pintando
        .consultas
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    let escrita = if donde.contains("://") {
        donde.to_owned()
    } else {
        format!("https://{donde}")
    };
    let sitio = reqwest::Url::parse(&escrita).ok()?.host_str()?.to_owned();
    // Vetada por un camino, no se prueba por otro.
    if matches!(fin, Err(NoVale::Vetada)) {
        return Some(fin);
    }
    let suya = propio::por_sus_consultas(&consultas, &sitio, palabra, red).await;
    if let Some(Err(no)) = suya {
        return Some(Err(no));
    }
    if let Some(Ok(mut h)) = suya {
        h.buscador.dicha = Some(escrita);
        if let Ok(Reconocida::Buscador(leida)) = fin {
            h.buscador.nombre = leida.buscador.nombre;
        }
        return Some(Ok(Reconocida::Buscador(Box::new(h))));
    }
    match fin {
        Ok(Reconocida::Buscador(mut h)) => {
            h.buscador.pintada = matches!(h.buscador.forma, propio::Forma::Pagina(_));
            Some(Ok(Reconocida::Buscador(h)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Red real: de cada web de la lista, si se reconoce corriendo sus guiones y cómo. `UNDALOAD_BLOOD` es el programa y
    /// `UNDALOAD_FUENTES`, la lista: dirección, tabulador y qué buscar.
    #[test]
    #[ignore = "usa la red y necesita UNDALOAD_BLOOD"]
    fn en_vivo_las_que_pinta_un_guion() {
        let blood = std::env::var_os("UNDALOAD_BLOOD").expect("falta UNDALOAD_BLOOD");
        let lista = std::env::var("UNDALOAD_FUENTES").expect("falta UNDALOAD_FUENTES");
        let lista = std::fs::read_to_string(lista).expect("se lee");
        let rt = tokio::runtime::Runtime::new().expect("reloj");
        let mut s = State::default();
        s.entorno = s.entorno.con_internet();
        let camino = undaload_engines::camino::Camino::abrir(s.entorno.salida.clone(), None);
        let camino = rt.block_on(camino).expect("camino");
        let webs = Arc::new(crate::agente::ojos::por(&camino));
        crate::agente::pruebas::con_blood(&mut s, blood.into(), webs);
        let infra = s.entorno.infra.clone();
        for (direccion, palabra) in lista.lines().filter_map(|l| l.split_once('\t')) {
            infra
                .vivas()
                .poner_ojos(EnLaJaula::con(&s, Abiertos::default()).map(Arc::new));
            let antes = std::time::Instant::now();
            let fin = rt.block_on(super::super::reconocer(
                direccion,
                Some(palabra),
                None,
                true,
                &infra,
            ));
            let tarda = antes.elapsed().as_secs_f32();
            match fin {
                Ok(super::super::Hallada::Web(h)) => println!(
                    "BIEN\t{direccion}\t{}\t{}\t{}\t{} resultados\t{tarda:.1}\t{:?}",
                    if h.buscador.pintada {
                        "pintada"
                    } else {
                        "directa"
                    },
                    h.buscador.nombre,
                    h.buscador.plantilla,
                    h.cuantos,
                    h.muestra.iter().take(3).collect::<Vec<_>>()
                ),
                Ok(super::super::Hallada::Indexador(_)) => println!("BIEN\t{direccion}\tindexador"),
                Err(no) => println!("NO\t{direccion}\t{no:?}\t{tarda:.1}"),
            }
        }
        infra.vivas().poner_ojos(None);
    }
}
