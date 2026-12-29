//! Una extensión escrita por el modelo: se pide, se prueba y, si no va, se le devuelve el fallo. A la persona solo le llega la que va.

use undaload_brain::agente::extension::{self, Escrita};
use undaload_brain::agente::recibo::Recibo;
use undaload_extensiones::Extension;
use undaload_extensiones::ensayo::Muestra;

use super::{Cuadro, Noticia, Paso, obrero};
use crate::runtime::Evento;
use crate::state::{Dialogo, State};

/// Las veces que la escribe: la primera y dos arreglos. Con más no acierta más, y se espera de más.
const VECES: usize = 3;

/// Por qué no la hay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SinElla {
    /// Lo que pide no cabe en una extensión.
    NoSePuede(String),
    /// La ha escrito y no va.
    NoVa(String),
    /// El modelo no contesta.
    SinModelo,
}

type Hecha = Result<(Extension, Vec<Muestra>), SinElla>;

/// Se pone a escribirla con esas palabras de la persona. `llamada` es a quién se le cuenta. Falso, si no hay modelo.
pub fn escribir(s: &mut State, llamada: String, pedido: String, cambia: Option<String>) -> bool {
    let Some(cerebro) = crate::agente::cerebro(s) else {
        return false;
    };
    let hay = cambia
        .as_deref()
        .and_then(|id| s.mis_extensiones.una(id))
        .map(|p| p.x.escribir());
    let idioma = match undaload_idioma::actual() {
        undaload_idioma::Idioma::Ingles => "inglés",
        undaload_idioma::Idioma::Chino => "chino simplificado",
        _ => "español de España",
    };
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let mut charla = extension::encargo(&pedido, hay.as_deref());
        let mut hecha: Hecha = Err(SinElla::SinModelo);
        for _ in 0..VECES {
            let archivo = match extension::escribir(&cerebro, &charla, idioma).await {
                Ok(Escrita::Archivo(a)) => a,
                Ok(Escrita::NoSePuede(porque)) => {
                    hecha = Err(SinElla::NoSePuede(porque));
                    break;
                }
                Err(_) => {
                    hecha = Err(SinElla::SinModelo);
                    break;
                }
            };
            match probada(archivo.clone()).await {
                Ok(bien) => {
                    hecha = Ok(bien);
                    break;
                }
                Err(fallo) => {
                    extension::no_va(&mut charla, archivo, &fallo);
                    hecha = Err(SinElla::NoVa(fallo));
                }
            }
        }
        let noticia = Noticia::Escrita {
            llamada,
            pedido,
            cambia,
            hecha: Box::new(hecha),
        };
        buzon.enviar(Evento::Extension(Box::new(noticia)));
    });
    true
}

async fn probada(archivo: String) -> Result<(Extension, Vec<Muestra>), String> {
    let hecho = tokio::task::spawn_blocking(move || {
        let x = Extension::leer(&archivo).map_err(|e| e.to_string())?;
        let muestras = obrero::ensayar(&x)?;
        Ok((x, muestras))
    });
    hecho
        .await
        .unwrap_or_else(|e| Err(undaload_engines::fallos::frase(&e)))
}

/// Ha acabado: si va, se enseña su cuadro. Al modelo solo le llega que está o por qué no, nunca lo que devuelve ella.
pub(super) fn acabada(
    s: &mut State,
    llamada: &str,
    pedido: String,
    cambia: Option<String>,
    hecha: Hecha,
) {
    // La ha parado mientras se escribía: ya no la quiere, y un cuadro de repente no se entendería.
    if !crate::directo::se_espera(s, llamada) {
        return;
    }
    let dice = match hecha {
        Ok((x, muestras)) => {
            s.mis_extensiones.cuadros += 1;
            let dice = Recibo::FaltaElla(format!(
                "It is written and it works with sample data: «{}». Its card is on their screen, with how it looks and what it may do. It is not on until they accept it there.",
                x.ficha.nombre
            ));
            let cuadro = Cuadro {
                numero: s.mis_extensiones.cuadros,
                texto: rune::TextEdit::new(x.escribir()),
                x: Some(x),
                cambia,
                paso: Paso::Lista(muestras),
                codigo: false,
                pedido: Some(pedido),
            };
            s.abrir(Dialogo::Extension(Box::new(cuadro)));
            dice
        }
        Err(SinElla::NoSePuede(porque)) => Recibo::NoHecho(format!(
            "It cannot be done with an extension: {porque}. Tell them why in plain words."
        )),
        Err(SinElla::NoVa(fallo)) => Recibo::NoHecho(format!(
            "Three tries and it still does not work ({fallo}). Nothing was put on their screen. Tell them, and ask them to say it more simply if it helps."
        )),
        Err(SinElla::SinModelo) => {
            Recibo::NoHecho("It could not be written now: the model does not answer.".to_owned())
        }
    };
    crate::directo::queda(s, llamada, &dice);
}
