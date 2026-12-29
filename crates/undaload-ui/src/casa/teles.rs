//! Lo que ven las teles de casa cuando entran a la Biblioteca. Con la misma regla que un móvil emparejado: nada de
//! adultos, ni escondido, ni sin analizar, ni de una carpeta que sea solo de este Mac.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::oneshot;
use undaload_casa::teles::{Estado, Estanteria, Foto, Pieza, Que};

use super::Suceso;
use super::movil::{Pregunta, se_da};
use crate::biblioteca::{self, Ficha, filas_por_id, lectura::Clase};
use crate::musica::{Abierta, listas};
use crate::runtime::Evento;
use crate::state::{Fila, State};

/// Las que se miran de una vez, y lo que se deja respirar a la ventana entre una tanda y otra.
const TANDA: usize = 250;
const RESPIRO: Duration = Duration::from_millis(10);

/// Una respuesta a medio hacer.
pub struct AMedias {
    fichas: Arc<Vec<Arc<Ficha>>>,
    van: usize,
    hecha: Estanteria,
    contesta: oneshot::Sender<Option<Estanteria>>,
}

/// Empieza a contar lo que hay.
pub(super) fn empezar(s: &mut State, contesta: oneshot::Sender<Option<Estanteria>>) {
    if !s.biblioteca.cargada {
        let _ = contesta.send(None);
        return;
    }
    let fichas = Arc::clone(&s.biblioteca.fichas);
    seguir(
        s,
        AMedias {
            fichas,
            van: 0,
            hecha: Estanteria::default(),
            contesta,
        },
    );
}

/// Una tanda más. Con miles, hacerlo de golpe pararía la ventana.
pub(super) fn seguir(s: &mut State, mut m: AMedias) {
    if m.contesta.is_closed() {
        return;
    }
    let filas = filas_por_id(s);
    let hasta = (m.van + TANDA).min(m.fichas.len());
    let suyas = m.fichas[m.van..hasta].iter();
    m.hecha
        .piezas
        .extend(suyas.filter_map(|f| pieza(s, &filas, f)));
    m.van = hasta;
    if hasta < m.fichas.len() {
        let buzon = s.entorno.buzon();
        s.entorno.lanzar(async move {
            tokio::time::sleep(RESPIRO).await;
            let sigue = Pregunta::SigueEstanteria(Box::new(m));
            buzon.enviar(Evento::DeCasa(Suceso::DelMovil(sigue)));
        });
        return;
    }
    m.hecha.listas = s
        .musica
        .listas
        .iter()
        .map(|l| {
            let suyas = listas::canciones_de(s, &Abierta::Lista(l.id));
            let ids = suyas.iter().filter_map(|i| s.musica.fichas.get(*i));
            (l.nombre.clone(), ids.map(|c| c.pieza.id).collect())
        })
        .collect();
    let _ = m.contesta.send(Some(m.hecha));
}

/// Cómo se le cuenta una. Nada si no es para una tele o no hay que darla.
fn pieza(s: &State, filas: &HashMap<String, Fila>, f: &Ficha) -> Option<Pieza> {
    let extension = f.e.ruta.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(
        f.l.clase,
        Clase::Peliculas | Clase::Series | Clase::Videos | Clase::Musica | Clase::Imagenes
    ) || !se_da(s, filas, f)
    {
        return None;
    }
    let mut p = Pieza {
        id: f.e.id,
        que: Que::Video,
        titulo: f.l.titulo.clone(),
        extension,
        mide: f.e.tamano,
        dura: biblioteca::dura(s, f),
        año: f.obra.as_ref().and_then(|o| o.año),
        llego: f.e.anadido,
    };
    match (f.l.clase, &f.obra, &f.parte) {
        (Clase::Peliculas, ..) => p.que = Que::Pelicula,
        (Clase::Series, Some(o), Some(parte)) => {
            p.titulo = parte.escrita();
            p.que = Que::Episodio {
                serie: o.titulo.clone(),
                temporada: parte.temporada,
                numero: parte.desde,
            };
        }
        (Clase::Imagenes, ..) => p.que = Que::Imagen,
        (Clase::Musica, ..) => como_cancion(s, f, &mut p),
        _ => {}
    }
    Some(p)
}

fn como_cancion(s: &State, f: &Ficha, p: &mut Pieza) {
    let m = &s.musica;
    let i = m.indice.en(&f.e.ruta);
    let suya = i.and_then(|i| Some((m.indice.dicho.get(i)?, m.fichas.get(i)?)));
    let Some((d, c)) = suya else {
        // Aún no se ha leído lo que dice: con su nombre ya se puede poner.
        p.que = Que::Cancion {
            artista: String::new(),
            disco: String::new(),
            puesto: (1, 0),
        };
        return;
    };
    p.titulo.clone_from(&d.titulo);
    p.dura = (d.dura >= 1.0).then_some(d.dura as u64);
    p.año = d.ano;
    let e = c.e.as_ref();
    p.que = Que::Cancion {
        artista: d.artista.clone(),
        disco: d.album.clone(),
        puesto: (
            e.and_then(|e| e.disco).unwrap_or(1),
            e.and_then(|e| e.pista).unwrap_or(0),
        ),
    };
}

/// Deja que las teles entren, o ya no. Al encenderlo vale para la red de ahora; en otra no se enciende sola.
pub fn encender(s: &mut State, si: bool) {
    if si {
        crate::estreno::en_casa(s);
        s.casa.teles_aqui = true;
    }
    super::guardar(s, |r| r.teles = si);
    super::montar(s);
}

/// Lo enciende o lo apaga según lo que diga la persona.
pub(super) fn poner_al_dia(s: &mut State) {
    let Some(teles) = s.casa.para_teles.clone() else {
        return;
    };
    let _dentro = s.entorno.asa().enter();
    if s.casa.recuerdo.teles {
        let aqui = std::mem::take(&mut s.casa.teles_aqui);
        teles.encender(s.casa.recuerdo.teles_en.clone(), aqui);
    } else {
        teles.apagar();
    }
}

/// Lo que cuenta: en qué redes está, para encenderse en ellas otro día.
pub(super) fn recibir(s: &mut State, foto: Foto) {
    if s.casa.recuerdo.teles && foto.redes != s.casa.recuerdo.teles_en && !foto.redes.is_empty() {
        let redes = foto.redes.clone();
        super::guardar(s, |r| r.teles_en = redes);
    }
    s.casa.teles = foto;
}

/// Cómo está, dicho.
pub fn como_esta(s: &State) -> String {
    if !s.casa.recuerdo.teles {
        return t!("Desde el mando de la tele, solo en tu red de casa").to_owned();
    }
    match &s.casa.teles.estado {
        Estado::Encendida => tf!("En la tele sale como «{}»", s.casa.teles.nombre),
        Estado::SinRed => t!("Este Mac no está en ninguna red de casa").to_owned(),
        Estado::OtraRed => {
            t!("Aquí no se ve: la encendiste en otra red. Apágala y enciéndela para usarla en esta")
                .to_owned()
        }
        Estado::Fallo(fallo) => tf!("Ahora no se puede: {fallo}"),
        Estado::Apagada => t!("Encendiendo").to_owned(),
    }
}

#[cfg(test)]
mod pruebas {
    use undaload_engines::store::Elemento;

    use super::*;

    fn con(cuales: &[(&str, bool)]) -> State {
        let fichas = cuales.iter().zip(1..).map(|((ruta, bajado), id)| {
            let e = Elemento {
                id,
                ruta: (*ruta).into(),
                tamano: 1_000,
                bajado: *bajado,
                // Lo que se bajó, ya analizado y limpio.
                acceso: u8::from(*bajado),
                ..Elemento::default()
            };
            let l = crate::biblioteca::Lectura::de(&e.ruta, false, &[]);
            Ficha::nueva(e, l)
        });
        let mut s = State::default();
        s.biblioteca.poner_fichas(Arc::new(fichas.collect()));
        s.biblioteca.cargada = true;
        s
    }

    fn cuenta(s: &mut State) -> Option<Estanteria> {
        let (contesta, mut dicho) = oneshot::channel();
        empezar(s, contesta);
        dicho.try_recv().expect("ha contestado")
    }

    #[test]
    fn cada_cosa_se_cuenta_como_lo_que_es_y_un_documento_no_se_cuenta() {
        let mut s = con(&[
            ("/v/Metropolis (1927).mkv", true),
            ("/v/Silo S01E03.mkv", true),
            ("/v/apuntes.pdf", true),
        ]);
        let hay = cuenta(&mut s).expect("cargada").piezas;
        let [peli, capitulo] = &hay[..] else {
            panic!("dos: {hay:?}")
        };
        assert_eq!((&peli.que, peli.año), (&Que::Pelicula, Some(1927)));
        assert_eq!(peli.extension, "mkv");
        assert_eq!(
            capitulo.que,
            Que::Episodio {
                serie: "Silo".to_owned(),
                temporada: Some(1),
                numero: 3,
            }
        );
    }

    #[test]
    fn lo_que_es_solo_de_este_mac_no_sale_en_la_tele() {
        let mut s = con(&[("/mia/Boda.mp4", false), ("/v/Metropolis (1927).mkv", true)]);
        let ids = |s: &mut State| -> Vec<i64> {
            let hay = cuenta(s).expect("cargada").piezas;
            hay.iter().map(|p| p.id).collect()
        };
        assert_eq!(ids(&mut s), [1, 2]);
        s.preferencias.biblioteca.solo_aqui.insert("/mia".into());
        assert_eq!(ids(&mut s), [2]);
    }

    #[test]
    fn sin_la_biblioteca_leida_no_se_dice_que_este_vacia() {
        let mut s = con(&[]);
        assert_eq!(cuenta(&mut s), Some(Estanteria::default()));
        s.biblioteca.cargada = false;
        assert_eq!(cuenta(&mut s), None);
    }

    #[test]
    fn se_recuerda_en_que_red_se_encendio_y_se_dice_si_es_otra() {
        let mut s = State::default();
        assert!(!s.casa.recuerdo.teles, "apagado de fábrica");
        s.casa.recuerdo.teles = true;
        let foto = |estado| Foto {
            estado,
            redes: vec!["casa".to_owned()],
            nombre: "Undaload (Mac)".to_owned(),
        };
        recibir(&mut s, foto(Estado::Encendida));
        assert_eq!(s.casa.recuerdo.teles_en, ["casa"]);
        assert_eq!(como_esta(&s), "En la tele sale como «Undaload (Mac)»");
        recibir(&mut s, foto(Estado::OtraRed));
        assert!(como_esta(&s).starts_with("Aquí no se ve"));
    }
}
