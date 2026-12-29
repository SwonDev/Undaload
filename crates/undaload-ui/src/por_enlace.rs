//! Mandar algo a quien no tiene Undaload: un enlace que se abre en su navegador. Lo prepara `undaload_engines::por_enlace`.

use std::path::PathBuf;
use std::time::Duration;

use undaload_compartir::filtro::Persona;
use undaload_engines::por_enlace::{self, Enlace, Marcha};

use crate::casa::{Cuadro, Suceso};
use crate::errores::Sujeto;
use crate::formato;
use crate::runtime::Evento;
use crate::state::{Dialogo, State, Tono};

/// Lo que se queda en el portapapeles: es una llave, y los historiales no lo guardan.
const COPIADO: Duration = Duration::from_secs(3600);
/// Cada cuánto se cuenta cómo va, como mucho.
const CADA: Duration = Duration::from_millis(250);

/// Un enlace dado.
#[derive(Debug)]
pub struct Dado {
    pub id: u64,
    pub titulo: String,
    pub direccion: String,
    pub marcha: Marcha,
    /// Mientras esté, vale. Nada en las escenas.
    pub(crate) vivo: Option<Enlace>,
}

/// Los que hay.
#[derive(Debug, Default)]
pub struct Enlaces {
    pub dados: Vec<Dado>,
    siguiente: u64,
    /// Uno recién hecho, que se copia solo en cuanto se pueda.
    por_copiar: Option<String>,
}

impl Enlaces {
    /// Alguien lo está mirando o bajando ahora: dormido, el Mac lo cortaría.
    pub(crate) fn con_alguien(&self) -> bool {
        let mut todos = self.dados.iter();
        todos.any(|d| matches!(d.marcha, Marcha::Mirando | Marcha::Bajando { .. }))
    }
}

/// En qué punto está el cuadro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fase {
    /// Aún no se ha hablado con nadie.
    Antes,
    Haciendo(u64),
    Copiado,
    Mal(String),
}

/// Abre el cuadro que lo explica. No sale nada hasta que se pulse.
pub(crate) fn proponer(s: &mut State, rutas: Vec<PathBuf>, bytes: Option<u64>) {
    let titulo = crate::casa::titulo_de(&rutas);
    s.abrir(Dialogo::Casa(Cuadro::PorEnlace {
        rutas,
        titulo,
        bytes,
        fase: Fase::Antes,
    }));
}

/// Lo prepara y, cuando esté, lo copia.
pub(crate) fn hacer(s: &mut State) {
    let Some(Dialogo::Casa(Cuadro::PorEnlace {
        rutas,
        titulo,
        fase,
        ..
    })) = &mut s.dialogo
    else {
        return;
    };
    if matches!(fase, Fase::Haciendo(_)) {
        return;
    }
    s.casa.enlaces.siguiente += 1;
    let id = s.casa.enlaces.siguiente;
    *fase = Fase::Haciendo(id);
    let (rutas, titulo) = (rutas.clone(), titulo.clone());
    let (salida, buzon) = (s.entorno.salida(), s.entorno.buzon());
    let estante = s.entorno.componentes().map(|c| c.estante().clone());
    s.entorno.asa().spawn(async move {
        let a_mano = tokio::task::spawn_blocking(move || {
            let lista = estante.and_then(|e| e.lista());
            let suyos = lista.map(|l| l.repetidores).unwrap_or_default();
            (Persona::de_este_mac(), suyos)
        });
        let hecho = match a_mano.await {
            Ok((persona, suyos)) => por_enlace::dar(rutas, persona, &salida, suyos).await,
            Err(e) => Err(undaload_engines::fallos::causa(&e)),
        };
        let mut marcha = match &hecho {
            Ok(dado) => Some(dado.enlace.marcha.clone()),
            Err(_) => None,
        };
        let hecho = hecho.map(|dado| Dado {
            id,
            titulo,
            direccion: dado.enlace.direccion.clone(),
            marcha: Marcha::Esperando,
            vivo: Some(dado.enlace),
        });
        buzon.enviar(Evento::DeCasa(Suceso::EnlaceHecho(id, hecho.map(Box::new))));
        while let Some(m) = &mut marcha {
            if m.changed().await.is_err() {
                break;
            }
            let ahora = m.borrow_and_update().clone();
            let acaba = ahora.acabada();
            buzon.enviar(Evento::DeCasa(Suceso::EnlaceVa(id, ahora)));
            if acaba {
                break;
            }
            tokio::time::sleep(CADA).await;
        }
    });
}

/// Ya está, o no se ha podido. Si entretanto se ha cerrado el cuadro, se tira: nadie lo tiene.
pub(crate) fn hecho(s: &mut State, id: u64, que: Result<Box<Dado>, String>) {
    let Some(Dialogo::Casa(Cuadro::PorEnlace { fase, .. })) = &mut s.dialogo else {
        return;
    };
    if *fase != Fase::Haciendo(id) {
        return;
    }
    match que {
        Ok(dado) => {
            *fase = Fase::Copiado;
            s.casa.enlaces.por_copiar = Some(dado.direccion.clone());
            s.casa.enlaces.dados.insert(0, *dado);
        }
        Err(motivo) => *fase = Fase::Mal(motivo),
    }
}

pub(crate) fn va(s: &mut State, id: u64, marcha: Marcha) {
    let todos = &mut s.casa.enlaces.dados;
    let Some(dado) = todos.iter_mut().find(|d| d.id == id) else {
        return;
    };
    let acaba = marcha.acabada() && !dado.marcha.acabada();
    dado.marcha = marcha;
    let (titulo, como) = (dado.titulo.clone(), dado.marcha.clone());
    if acaba {
        dado.vivo = None;
        match como {
            Marcha::Entregado => s.avisar(Tono::Bien, tf!("«{titulo}» ya lo tiene entero")),
            Marcha::YaNoEsta => {
                let (dicho, _) = como_va(&Marcha::YaNoEsta);
                s.avisar(Tono::Mal(Sujeto::llamado(&titulo)), dicho);
            }
            _ => {}
        }
    }
    crate::runtime::desvelar_si_toca(s);
}

/// Lo quita de la lista; si valía, deja de valer, también para quien lo esté bajando.
pub(crate) fn quitar(s: &mut State, id: u64) {
    s.casa.enlaces.dados.retain(|d| d.id != id);
    crate::runtime::desvelar_si_toca(s);
}

pub(crate) fn copiar(s: &mut State, id: u64, tx: &mut rune::Tx) {
    let mut todos = s.casa.enlaces.dados.iter();
    if let Some(dado) = todos.find(|d| d.id == id) {
        tx.copy_secret(dado.direccion.clone(), COPIADO);
        s.avisar(Tono::Bien, t!("Enlace copiado"));
    }
}

pub(crate) fn latir(s: &mut State, tx: &mut rune::Tx) {
    if let Some(direccion) = s.casa.enlaces.por_copiar.take() {
        tx.copy_secret(direccion, COPIADO);
    }
}

/// Cómo va, en una línea. Dice también si hay algo que mirar.
pub(crate) fn como_va(m: &Marcha) -> (String, bool) {
    let parte = |van: u64, total: u64| van.saturating_mul(100) / total.max(1);
    match m {
        Marcha::Esperando => (
            t!("Aún no lo ha abierto nadie. Vale un día, con Undaload abierta").to_owned(),
            false,
        ),
        Marcha::Mirando => (
            t!("Lo han abierto y aún no lo han guardado").to_owned(),
            false,
        ),
        Marcha::Bajando { van, total } => {
            let (n, pesa) = (parte(*van, *total), formato::tamano(*total));
            (tf!("Descargando: {n} % de {pesa}"), false)
        }
        Marcha::Cortado { van, total } => {
            let n = parte(*van, *total);
            (
                tf!("Se ha cortado en el {n} %. Si lo abre otra vez, sigue"),
                true,
            )
        }
        Marcha::Entregado => (
            t!("Entregado entero. El enlace ya no vale").to_owned(),
            false,
        ),
        Marcha::Caducado => (t!("Ha pasado un día: ya no vale").to_owned(), false),
        Marcha::Quitado => (
            t!("Has cambiado de conexión y ya no vale. Haz otro").to_owned(),
            true,
        ),
        Marcha::YaNoEsta => (
            t!("Ha cambiado o ya no está en su sitio. Haz otro enlace").to_owned(),
            true,
        ),
    }
}
