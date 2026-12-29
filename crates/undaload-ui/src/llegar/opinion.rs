//! Otra opinión sobre un archivo. Solo si se pide, solo la huella y con la clave de la persona, que está en el
//! Llavero. Se dice siempre a quién se pregunta.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rune::Tx;
use undaload_engines::fallos::Diciendo as _;
use undaload_sources::cuentas::Sitio;
use undaload_sources::net::HttpTransport as _;
use undaload_sources::opinion::{self, Opinion};

use super::Noticia;
use crate::cuentas;
use crate::errores::Sujeto;
use crate::runtime::Evento;
use crate::state::{Dialogo, State, Tono};

const PLAZO: Duration = Duration::from_secs(20);

/// En qué punto está la de un archivo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paso {
    Preguntando,
    /// Lo que ha contestado, y la huella por la que se ha preguntado.
    Hecha(Opinion, String),
    Fallo(String),
}

#[derive(Debug, Default)]
pub struct Opiniones {
    pub de: HashMap<PathBuf, Paso>,
    /// Lo que se iba a preguntar cuando faltaba la clave, y el cuadro en el que se estaba.
    al_conectar: Option<(PathBuf, Option<String>, Box<Dialogo>)>,
}

/// Pide otra opinión. `huella`, si ya se sabe.
pub fn pedir(s: &mut State, ruta: PathBuf, huella: Option<String>, tx: &mut Tx) {
    if s.preferencias.privada {
        s.avisar(Tono::Mal(Sujeto::LaApp), *cuentas::CALLADAS);
        return;
    }
    if !cuentas::lista(s, Sitio::VirusTotal) {
        let vuelta = s.dialogo.clone();
        cuentas::conectar(s, Sitio::VirusTotal, tx);
        s.llegar.opiniones.al_conectar = vuelta.map(|v| (ruta, huella, Box::new(v)));
        return;
    }
    preguntar(s, ruta, huella);
}

fn preguntar(s: &mut State, ruta: PathBuf, huella: Option<String>) {
    if s.llegar.opiniones.de.get(&ruta) == Some(&Paso::Preguntando) {
        return;
    }
    let Some(clave) = s.entorno.cuentas().clave_de(Sitio::VirusTotal) else {
        s.llegar.opiniones.de.insert(
            ruta,
            Paso::Fallo(
                t!("Aún no se ha podido leer tu clave del Llavero. Prueba otra vez").to_owned(),
            ),
        );
        return;
    };
    s.llegar
        .opiniones
        .de
        .insert(ruta.clone(), Paso::Preguntando);
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let fin = async {
            let huella = match huella {
                Some(huella) => huella,
                None => huella_de(ruta.clone()).await?,
            };
            let pregunta = opinion::pregunta(&huella, &clave)
                .ok_or(t!("No se ha podido leer el archivo para preguntar por él"))?;
            let red = infra.directa(PLAZO, Some(4 * 1024 * 1024));
            let r = red
                .get_no_redirect(pregunta)
                .await
                .diciendo("otra opinión", t!("No se pudo conectar con VirusTotal"))?;
            Ok((opinion::leer(r.status, &r.body_text())?, huella))
        }
        .await;
        let paso = match fin {
            Ok((suya, huella)) => Paso::Hecha(suya, huella),
            Err(e) => Paso::Fallo(e),
        };
        buzon.enviar(Evento::Llegar(Noticia::Opinion(ruta, paso)));
    });
}

/// Se calcula aquí, leyendo el archivo entero: es lo único que sale.
async fn huella_de(ruta: PathBuf) -> Result<String, String> {
    tokio::task::spawn_blocking(move || undaload_engines::hash::sha256_archivo(&ruta))
        .await
        .map_err(|e| undaload_engines::fallos::causa(&e))?
        .map_err(undaload_engines::fallos::en_frase)
}

/// Ya hay clave: se vuelve a donde se estaba y se pregunta lo que se iba a preguntar.
pub(crate) fn al_conectar(s: &mut State) {
    if let Some((ruta, huella, vuelta)) = s.llegar.opiniones.al_conectar.take() {
        s.abrir(*vuelta);
        preguntar(s, ruta, huella);
    }
}

/// Se cerró sin conectar: lo que se iba a preguntar ya no se pregunta. Se vuelve a donde se estaba.
pub(super) fn latir(s: &mut State) -> bool {
    let conectando = matches!(
        s.dialogo,
        Some(Dialogo::Cuenta {
            sitio: Sitio::VirusTotal,
            ..
        })
    );
    if s.dialogo.is_some() && conectando || s.llegar.opiniones.al_conectar.is_none() {
        return false;
    }
    if let Some((_, _, vuelta)) = s.llegar.opiniones.al_conectar.take()
        && s.dialogo.is_none()
    {
        s.abrir(*vuelta);
    }
    true
}

pub fn de<'a>(s: &'a State, ruta: &Path) -> Option<&'a Paso> {
    s.llegar.opiniones.de.get(ruta)
}

/// Lo que ha dicho, para la persona. Nunca «está limpio».
pub fn dicha(o: Opinion) -> String {
    match o {
        Opinion::NoLaConoce => {
            t!("VirusTotal no conoce este archivo. No quiere decir que esté limpio: nadie se lo ha enseñado").to_owned()
        }
        Opinion::Conocida {
            malos: 0,
            raros: 0,
            miraron,
            cuando,
        } => tf!(
            "Ninguno de los {miraron} antivirus de VirusTotal lo da por malo{}",
            desde(cuando)
        ),
        Opinion::Conocida {
            malos,
            raros,
            miraron,
            cuando,
        } => {
            let suma = malos + raros;
            let verbo = if suma == 1 { t!("lo ve malo") } else { t!("lo ven malo") };
            tf!(
                "{suma} de los {miraron} antivirus de VirusTotal {verbo}{}{}",
                if malos == 0 { t!(", sin asegurarlo") } else { "" },
                desde(cuando)
            )
        }
    }
}

fn desde(cuando: Option<i64>) -> String {
    cuando.map_or_else(String::new, |c| {
        tf!(". Se miró el {}", crate::formato::fecha(c))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUTA: &str = "/x/raro.exe";

    #[test]
    fn sin_clave_se_pide_y_en_privado_no_se_pregunta() {
        let mut s = State::default();
        s.preferencias.privada = true;
        let mut tx = Tx::default();
        pedir(&mut s, RUTA.into(), None, &mut tx);
        assert!(s.dialogo.is_none() && s.llegar.opiniones.de.is_empty());
        assert!(
            s.aviso
                .as_ref()
                .is_some_and(|a| a.texto.contains("búsqueda privada"))
        );

        s.preferencias.privada = false;
        s.dialogo = Some(Dialogo::Llegar(super::super::Cuadro::Analizar));
        pedir(&mut s, RUTA.into(), None, &mut tx);
        assert!(matches!(
            s.dialogo,
            Some(Dialogo::Cuenta {
                sitio: Sitio::VirusTotal,
                ..
            })
        ));
        assert!(
            s.llegar.opiniones.de.is_empty(),
            "aún no se ha preguntado nada"
        );
        // Cerrarlo es no preguntar, y se vuelve a donde se estaba.
        s.dialogo = None;
        assert!(latir(&mut s));
        assert!(matches!(
            s.dialogo,
            Some(Dialogo::Llegar(super::super::Cuadro::Analizar))
        ));
        assert!(s.llegar.opiniones.de.is_empty());
    }

    #[test]
    fn no_conocerlo_no_es_estar_limpio() {
        assert!(dicha(Opinion::NoLaConoce).contains("No quiere decir que esté limpio"));
        let c = |malos, raros| Opinion::Conocida {
            malos,
            raros,
            miraron: 70,
            cuando: None,
        };
        assert!(dicha(c(0, 0)).starts_with("Ninguno de los 70"));
        assert!(dicha(c(61, 1)).starts_with("62 de los 70"));
        assert!(dicha(c(0, 1)).contains("sin asegurarlo"));
    }
}
