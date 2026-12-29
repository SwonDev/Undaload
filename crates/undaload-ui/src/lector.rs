//! Leer y buscar en la web sin depender de nadie: lo usan la conversación y las fichas.
//!
//! Lo normal es pedir la página y leer lo que dice, como cualquiera. Si no enseña nada sin correr sus guiones, se corre aparte, en la jaula.
//! Sin sesión, sin cookies, solo a direcciones públicas, y en privado por Tor o no se sale: eso lo decide la red de la app.

use std::sync::Arc;
use std::time::Duration;

use undaload_brain::agente::web::SinLeer;
use undaload_navega::direccion::Buscador;
use undaload_sources::buscador::{Directo, juntar};
use undaload_sources::firecrawl;
use undaload_sources::leida::{self, Leida};
use undaload_sources::net::{Response, SourceError, TransportError};
use undaload_sources::propio::{Sale, enlaces_de, lo_que_sale};

use crate::agente::ojos::{Abiertos, EnLaJaula};
use crate::consultor::InfraRed;
use crate::corte::{Paso, Rodeo};
use crate::directo::Clase;
use crate::navegador::libro::vetada;
use crate::runtime::{Buzon, Evento};
use crate::state::State;
use crate::visor::documento::de_fuera::{self, DeUnaWeb};

/// Lo que sale de una búsqueda.
const SALEN: usize = 16;
/// Letras de un documento.
const DE_UN_DOCUMENTO: usize = 36_000;
/// Lo que se espera a un buscador, y a una web antes de probar de la otra manera.
const UN_BUSCADOR: Duration = Duration::from_secs(8);
const UNA_WEB: Duration = Duration::from_secs(20);
/// Y si el operador la corta, por Tor, que va más despacio.
const POR_TOR: Duration = Duration::from_secs(40);
/// Webs que pueden mandar a otra, una detrás de otra.
const SALTOS: usize = 3;

/// Por qué no ha salido nada.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SinBuscar {
    /// Todos piden demostrar que se es una persona. No se salta.
    PidePersona,
    Nada,
}

/// Con qué se lee una web. Lo normal es pedirla y leer lo que dice, como hace cualquiera; si no enseña nada sin correr sus guiones, se
/// corre aparte, en la jaula.
pub(crate) struct Lector {
    infra: Arc<InfraRed>,
    jaula: Option<EnLaJaula>,
    lanzador: Option<undaload_engines::taller::Lanzador>,
    /// El buscador que tiene puesto la persona.
    suyo: Buscador,
    buzon: Buzon,
    /// La persona ha encendido Firecrawl, y no está en privado.
    con_firecrawl: bool,
}

/// Lo que ha salido de una dirección.
#[derive(Debug)]
pub(crate) struct Pagina {
    /// Adónde se ha llegado, después de lo que haya redirigido.
    pub direccion: String,
    /// Su título, su texto en Markdown y, si lo dice, de quién es y de cuándo.
    pub leida: Leida,
    pub enlaces: Vec<(String, String)>,
}

impl Lector {
    /// El de Undine, con Firecrawl si la persona lo ha encendido. La jaula se guarda, para leer varias sin volver a abrirla. En privado todo va por Tor o no sale nada: lo decide la red de la app, no quien
    /// llama.
    pub(crate) fn con(s: &State, abiertos: &Abiertos) -> Self {
        Self {
            infra: s.entorno.infra.clone(),
            jaula: EnLaJaula::con(s, abiertos.clone()),
            lanzador: s.visor.lanzador.clone(),
            suyo: crate::agente::investigar::su_buscador(s),
            buzon: s.entorno.buzon(),
            con_firecrawl: s.preferencias.firecrawl && !s.preferencias.privada,
        }
    }

    /// Lo que sale al buscar eso, lo mejor delante: dirección, título y lo que cuenta cada una. `idioma`, el de las palabras: «es».
    ///
    /// # Errors
    /// Si no sale nada, o si los buscadores piden demostrar que se es una persona.
    pub(crate) async fn buscar(&self, que: &str, idioma: &str) -> Result<Vec<Sale>, SinBuscar> {
        if undaload_sources::rank::consulta_vetada(que, None) {
            return Err(SinBuscar::Nada);
        }
        // Se pregunta a todos a la vez, y ninguno hace falta.
        let [a, b, c, d] = Directo::TODOS.map(|d| self.a_uno(d, que, idioma));
        let (a, b, c, d) = tokio::join!(a, b, c, d);
        let mut listas = vec![a, b, c, d];
        // De un buscador general ha venido poco: a los que solo contestan a un navegador, con el lector que corre la página.
        let general =
            |l: &[(bool, Vec<Sale>)]| l.iter().any(|(directo, v)| !directo && v.len() > 2);
        let mut robot = false;
        if !general(&listas) {
            let otros = [
                self.suyo,
                Buscador::Startpage,
                Buscador::Brave,
                Buscador::DuckDuckGo,
            ];
            let mut por_orden: Vec<Buscador> = Vec::new();
            for b in otros {
                if b != Buscador::Google && !por_orden.contains(&b) {
                    por_orden.push(b);
                }
            }
            for buscador in por_orden {
                let Some(v) = self.corrida(&buscador.buscar(que)).await else {
                    continue;
                };
                match lo_que_sale(&v.html, &v.direccion, &v.leida.texto, SALEN) {
                    Ok(hay) => listas.push((false, hay)),
                    Err(_) => robot = true,
                }
                if general(&listas) {
                    break;
                }
            }
        }
        if !general(&listas) && self.con_firecrawl {
            let pide = firecrawl::busca(que, idioma);
            let r = self.a_firecrawl(&firecrawl::donde_se_busca(), &pide).await;
            listas.push((false, r.map(|r| firecrawl::salen(&r)).unwrap_or_default()));
        }
        let mut salen = juntar(que, listas, SALEN);
        salen.retain(|x| !vetada(&x.direccion, &x.titulo));
        match (salen.is_empty(), robot) {
            (false, _) => Ok(salen),
            (true, true) => Err(SinBuscar::PidePersona),
            (true, false) => Err(SinBuscar::Nada),
        }
    }

    /// La pide, sin sesión ni cuentas de nadie. Solo a direcciones públicas, y adónde ha llegado.
    async fn pedir(&self, url: &str) -> Result<(String, Response), SourceError> {
        if let Some(rodeo) = self.infra.cortadas().recordada(url)
            && let Some(cliente) = self.infra.cliente_rodeando(origen(url), &rodeo, POR_TOR)
        {
            return cliente.preguntar_publico(url, None, None).await;
        }
        let cliente = self.infra.cliente_de_web(origen(url));
        cliente.preguntar_publico(url, None, None).await
    }

    /// No se ha llegado a ella. Si es que la corta el operador, y la persona ha dicho que sí, por Tor.
    async fn si_la_cortan(&self, url: &str) -> Option<(String, Response)> {
        let Paso::PorTor(rodeo) = self.infra.cortadas().tras_fallar(url).await else {
            return None;
        };
        let r = self.rodeando(url, &rodeo).await?;
        let sitio = undaload_navega::direccion::sitio(url).unwrap_or_default();
        self.buzon.enviar(Evento::AbiertaPorTor(sitio));
        Some(r)
    }

    async fn rodeando(&self, url: &str, rodeo: &Rodeo) -> Option<(String, Response)> {
        let cliente = self.infra.cliente_rodeando(origen(url), rodeo, POR_TOR)?;
        let pedida = cliente.preguntar_publico(url, None, None);
        tokio::time::timeout(POR_TOR, pedida).await.ok()?.ok()
    }

    /// Lo que contesta Firecrawl. Nada, si no contesta o se ha llegado a su tope del día: se sigue sin él.
    async fn a_firecrawl(&self, donde: &str, pide: &str) -> Option<Vec<u8>> {
        let cliente = self.infra.cliente_de_web(firecrawl::ORIGEN.to_owned());
        let r = tokio::time::timeout(UNA_WEB, cliente.mandar_json(donde, pide)).await;
        let r = r.ok()?.ok()?;
        (r.status == 200).then_some(r.body)
    }

    /// Lo que da uno de los que contestan directamente. `true`, si solo sabe de lo suyo.
    async fn a_uno(&self, d: Directo, que: &str, idioma: &str) -> (bool, Vec<Sale>) {
        let pide = d.pregunta(que, idioma);
        let r = tokio::time::timeout(UN_BUSCADOR, self.pedir(&pide)).await;
        let hay = match r {
            Ok(Ok((donde, r))) => d.leer(&String::from_utf8_lossy(&r.body), &donde),
            _ => Vec::new(),
        };
        (d != Directo::DuckDuckGo, hay)
    }

    async fn corrida(&self, url: &str) -> Option<undaload_ojos::Vista> {
        let mut va = url.to_owned();
        for _ in 0..SALTOS {
            match self.jaula.as_ref()?.ver(&va).await {
                Ok(v) => return Some(v),
                Err(SinLeer::OtraWeb(otra)) => va = otra,
                Err(SinLeer::NoPuede | SinLeer::Parado) => return None,
            }
        }
        None
    }

    /// Qué hay en esa dirección, por lo que dice quien la sirve. Si no contesta, una página: así no se descarga nada a ciegas.
    pub(crate) async fn que_es(&self, url: &str) -> Clase {
        let cliente = self.infra.cliente_de_web(origen(url));
        let cabeceras = tokio::time::timeout(UN_BUSCADOR, cliente.head_publico(url)).await;
        let r = match cabeceras {
            Ok(Ok(r)) if r.status == 200 => r,
            // Los hay que no contestan a eso.
            _ => match tokio::time::timeout(UNA_WEB, self.pedir(url)).await {
                Ok(Ok((_, r))) => r,
                Ok(Err(SourceError::Transport(TransportError::ResponseTooLarge { .. }))) => {
                    return Clase::Archivo;
                }
                _ => return Clase::Pagina,
            },
        };
        let tipo = r.header("content-type").unwrap_or_default().to_lowercase();
        let es_de = |cuales: &[&str]| cuales.iter().any(|c| tipo.contains(c));
        if es_de(&[
            "pdf",
            "epub",
            "mobipocket",
            "msword",
            "officedocument",
            "opendocument",
            "djvu",
            "rtf",
        ]) {
            Clase::Documento
        } else if tipo.is_empty() || es_de(&["html", "xml", "text/plain", "json", "javascript"]) {
            Clase::Pagina
        } else {
            Clase::Archivo
        }
    }

    /// Lee esa página. De un documento largo, `busca` dice qué trozos hacen falta; vacío, el principio.
    ///
    /// # Errors
    /// Por qué no, en inglés y para el modelo.
    pub(crate) async fn leer(&self, url: &str, busca: &str) -> Result<Pagina, String> {
        const NO: &str =
            "That page could not be read: try another one, or open it for them with ir_a_web.";
        let donde = leida::donde_se_lee(url);
        let donde = donde.as_deref().unwrap_or(url);
        let mut pedida = tokio::time::timeout(UNA_WEB, self.pedir(donde)).await;
        if matches!(pedida, Err(_) | Ok(Err(SourceError::Transport(_))))
            && let Some(r) = self.si_la_cortan(donde).await
        {
            pedida = Ok(Ok(r));
        }
        let mut poco = None;
        // Lo que pide que lo abra una persona no se le pasa a nadie para que lo abra por ella.
        let hay_control = matches!(pedida, Ok(Err(SourceError::Challenge)));
        if let Ok(Ok((direccion, r))) = pedida {
            if let Some(leida) = leida::de_una_respuesta(&r, &direccion) {
                let html = undaload_sources::propio::texto_de(&r);
                let enlaces = enlaces_de(&html, &direccion);
                let pagina = Pagina {
                    direccion,
                    leida,
                    enlaces,
                };
                if !pagina.leida.hay_que_correrla {
                    return Ok(pagina);
                }
                poco = Some(pagina);
            } else {
                // Un PDF u otro documento: lo abre el lector de documentos, encerrado.
                let suyo = DeUnaWeb {
                    direccion: direccion.clone(),
                    tipo: r.header("content-type").map(str::to_owned),
                    disposicion: r.header("content-disposition").map(str::to_owned),
                    cuerpo: r.body,
                };
                let sacado = de_fuera::de_una_web(
                    suyo,
                    busca.to_owned(),
                    Some(DE_UN_DOCUMENTO),
                    self.lanzador.clone(),
                );
                let sacado = sacado.await.map_err(|_| NO.to_owned())?;
                return Ok(Pagina {
                    direccion,
                    leida: Leida {
                        texto: sacado.seguido(DE_UN_DOCUMENTO),
                        ..Leida::default()
                    },
                    enlaces: Vec::new(),
                });
            }
        }
        if let Some(v) = self.corrida(url).await {
            if es_un_control(&v.leida.titulo) {
                return Err("That web asks to prove that one is a person, and only they can do that: try another page, or open it for them with ir_a_web.".to_owned());
            }
            let leida = leida::leer("text/html", &v.html, &v.direccion);
            let leida = leida.filter(|l| !l.hay_que_correrla);
            return Ok(Pagina {
                enlaces: enlaces_de(&v.html, &v.direccion),
                leida: leida.unwrap_or(Leida {
                    titulo: v.leida.titulo,
                    texto: v.leida.texto,
                    ..Leida::default()
                }),
                direccion: v.direccion,
            });
        }
        if let Some(poco) = poco {
            return Ok(poco);
        }
        if self.con_firecrawl
            && !hay_control
            && let Some(r) = self
                .a_firecrawl(&firecrawl::donde_se_lee(), &firecrawl::lee(url))
                .await
            && let Some(leida) = firecrawl::leida(&r)
        {
            return Ok(Pagina {
                direccion: url.to_owned(),
                enlaces: Vec::new(),
                leida,
            });
        }
        Err(NO.to_owned())
    }
}

fn origen(url: &str) -> String {
    reqwest::Url::parse(url)
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_default()
}

/// En lugar de la página sale una comprobación. No se salta.
fn es_un_control(titulo: &str) -> bool {
    [
        "Just a moment",
        "Attention Required",
        "Client Challenge",
        "Un momento",
        "Access denied",
    ]
    .iter()
    .any(|t| titulo.starts_with(t))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fmt::Write as _;

    use super::*;

    /// Dos preguntas que contesta cualquiera, sin nada de nadie.
    const PREGUNTAS: [(&str, &str); 2] = [
        ("horario museo del prado", "es"),
        ("rust book ownership", "en"),
    ];

    /// Cuál ha dejado de contestar, y desde cuándo.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "en vivo: pregunta a los buscadores"]
    async fn en_vivo_vigilar_los_buscadores() {
        let de = |v: &str| std::env::var(v).unwrap_or_else(|_| panic!("falta {v}"));
        let (hoy, donde) = (de("UNDALOAD_HOY"), de("UNDALOAD_VIGILANCIA"));
        let antes = std::fs::read_to_string(&donde).unwrap_or_default();
        let antes: BTreeMap<&str, (&str, &str)> = antes
            .lines()
            .filter_map(|l| {
                let mut campos = l.split('\t');
                Some((campos.next()?, (campos.next()?, campos.next()?)))
            })
            .collect();
        let lector = Lector::con(&State::default(), &Abiertos::default());
        let mut vistos: Vec<(String, &str)> = Vec::new();
        for d in Directo::TODOS {
            let mut da = 0;
            for (que, idioma) in PREGUNTAS {
                da += usize::from(!lector.a_uno(d, que, idioma).await.1.is_empty());
                tokio::time::sleep(Duration::from_secs(4)).await;
            }
            vistos.push((d.nombre().to_owned(), como_va(da, false)));
        }
        for b in Buscador::TODOS {
            // Google no se usa: pide una persona a todos los programas.
            if b == Buscador::Google {
                continue;
            }
            let (mut da, mut robot) = (0, false);
            for (que, _) in PREGUNTAS {
                if let Some(v) = lector.corrida(&b.buscar(que)).await {
                    match lo_que_sale(&v.html, &v.direccion, &v.leida.texto, SALEN) {
                        Ok(hay) => da += usize::from(!hay.is_empty()),
                        Err(_) => robot = true,
                    }
                }
                tokio::time::sleep(Duration::from_secs(4)).await;
            }
            vistos.push((
                format!("{} (corriendo la página)", b.nombre()),
                como_va(da, robot),
            ));
        }
        let mut tabla = String::new();
        let mut peor = Vec::new();
        for (nombre, va) in &vistos {
            let suyo = antes.get(nombre.as_str());
            let desde = suyo
                .filter(|(estado, _)| estado == va)
                .map_or(hoy.as_str(), |s| s.1);
            let _ = writeln!(tabla, "{nombre}\t{va}\t{desde}");
            if *va != CONTESTA && suyo.is_none_or(|(estado, _)| *estado == CONTESTA) {
                peor.push(format!("{nombre}: {va}"));
            }
        }
        print!("{tabla}");
        std::fs::write(&donde, &tabla).expect("se guarda");
        assert!(peor.is_empty(), "han dejado de contestar: {peor:?}");
    }

    const CONTESTA: &str = "contesta";

    fn como_va(da: usize, robot: bool) -> &'static str {
        match da {
            n if n == PREGUNTAS.len() => CONTESTA,
            0 if robot => "pide una persona",
            0 => "no contesta",
            _ => "a veces",
        }
    }
}
