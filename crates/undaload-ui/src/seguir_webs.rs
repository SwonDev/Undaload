//! Lo que se sigue sin ser de nadie con ficha: una lista o un canal de cualquier web de vídeos, y una
//! búsqueda. Se guarda y se avisa como lo de una persona.

use std::collections::HashMap;
use std::sync::Arc;

use undaload_engines::manager::EngineManager;
use undaload_engines::video::{Lista, MAX_LISTA};
use undaload_sources::Category;
use undaload_sources::autoria::Obra;
use undaload_sources::rank::Cobertura;

use crate::consultor::{self, InfraRed};
use crate::personas::{self, Persona};
use crate::state::{Resultado, State};

/// Lo nuevo de un canal va delante: con estos sobra.
const DE_UN_CANAL: usize = 60;
/// Copias que se recuerdan de una búsqueda en cada vuelta.
const DE_UNA_BUSQUEDA: usize = 300;

/// Qué se sigue, leído de su identificador.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seguido {
    /// Un canal: lo nuevo está al principio.
    Canal(String),
    /// Una lista: lo nuevo puede estar en cualquier sitio, y suele ser el final.
    Lista(String),
    /// Una búsqueda, en una categoría o en todo.
    Busqueda {
        categoria: Option<Category>,
        texto: String,
    },
    /// Una película que se quiere ver y aún no está bien.
    Pelicula { titulo: String, año: Option<u16> },
}

impl Seguido {
    /// El que dice un identificador; nada si es de otra clase.
    #[must_use]
    pub fn leer(id: &str) -> Option<Self> {
        let (de, resto) = id.split_once(':')?;
        match de {
            "lc" => Some(Self::Canal(resto.to_owned())),
            "li" => Some(Self::Lista(resto.to_owned())),
            "bq" => {
                let (categoria, texto) = resto.split_once('|')?;
                Some(Self::Busqueda {
                    categoria: Category::ALL.into_iter().find(|c| c.id() == categoria),
                    texto: texto.to_owned(),
                })
            }
            "pv" => {
                let (año, titulo) = resto.split_once('|')?;
                Some(Self::Pelicula {
                    titulo: titulo.to_owned(),
                    año: año.parse().ok(),
                })
            }
            _ => None,
        }
    }

    /// Con qué se guarda.
    #[must_use]
    pub fn id(&self) -> String {
        match self {
            Self::Canal(url) => format!("lc:{url}"),
            Self::Lista(url) => format!("li:{url}"),
            Self::Busqueda { categoria, texto } => {
                format!("bq:{}|{texto}", categoria.map_or("todo", |c| c.id()))
            }
            Self::Pelicula { titulo, año } => {
                format!(
                    "pv:{}|{titulo}",
                    año.map(|a| a.to_string()).unwrap_or_default()
                )
            }
        }
    }

    /// ¿Se puede seguir? Lo que llega de un archivo ajeno puede traer cualquier cosa.
    #[must_use]
    pub fn vale(&self) -> bool {
        match self {
            Self::Canal(url) | Self::Lista(url) => crate::runtime::es_direccion_web(url),
            Self::Busqueda { categoria, texto } => {
                !texto.trim().is_empty()
                    && !undaload_sources::rank::consulta_vetada(texto, *categoria)
            }
            Self::Pelicula { titulo, .. } => {
                !titulo.trim().is_empty()
                    && !undaload_sources::rank::consulta_vetada(titulo, Some(Category::Movies))
            }
        }
    }

    /// Todo lo que hay ahora: lo que no estuviera la última vez es lo nuevo. De una búsqueda deja además en
    /// `copias` cada resultado, por el identificador de su obra.
    pub(crate) async fn lo_que_hay(
        &self,
        motores: &EngineManager,
        infra: &Arc<InfraRed>,
        copias: &mut HashMap<String, Resultado>,
    ) -> Result<Vec<Obra>, String> {
        let (url, cuantos) = match self {
            // De una película no hay una lista: la mira [`crate::quiero`].
            Self::Pelicula { .. } => return Ok(Vec::new()),
            Self::Canal(url) => (url, DE_UN_CANAL),
            Self::Lista(url) => (url, MAX_LISTA),
            Self::Busqueda { categoria, texto } => {
                let halladas = buscar(texto, *categoria, infra).await?;
                return Ok(halladas
                    .into_iter()
                    .map(|r| {
                        let obra = Obra {
                            id: r.clave(),
                            titulo: r.hit.title.clone(),
                            fecha: String::new(),
                            url: None,
                        };
                        copias.insert(obra.id.clone(), r);
                        obra
                    })
                    .collect());
            }
        };
        let mirar = async |motores: &EngineManager| {
            let videos = motores
                .videos()
                .ok_or(t!("Aquí no se pueden descargar vídeos"))?;
            videos
                .primeros(url, cuantos)
                .await
                .map_err(undaload_engines::fallos::en_frase)
        };
        // En privado se mira por Tor, también si se enciende a mitad.
        let elementos = match motores.cierre().mientras(mirar(motores)).await {
            Some(elementos) => elementos?,
            None => mirar(&motores.por_tor(true)).await?,
        };
        Ok(elementos
            .into_iter()
            .filter(|e| !e.cerrado)
            .map(|e| Obra {
                id: e.url.clone(),
                titulo: e.titulo,
                fecha: String::new(),
                url: Some(e.url),
            })
            .collect())
    }
}

/// Los resultados que llevan todo lo buscado. Falla si no contesta nadie: si no, al volver la red parecería
/// nuevo todo.
async fn buscar(
    texto: &str,
    categoria: Option<Category>,
    infra: &Arc<InfraRed>,
) -> Result<Vec<Resultado>, String> {
    let mut tareas = tokio::task::JoinSet::new();
    // Lo de las plataformas de vídeo se sigue por su canal.
    let fuentes = consultor::fuentes_para(categoria);
    for kind in fuentes.into_iter().filter(|k| !k.es_plataforma()) {
        let (texto, infra) = (texto.to_owned(), infra.clone());
        tareas.spawn(async move { consultor::consultar(kind, &texto, categoria, &infra).await });
    }
    let (mut halladas, mut contesta) = (Vec::new(), false);
    while let Some(fin) = tareas.join_next().await {
        if let Ok(Ok(mas)) = fin {
            contesta = true;
            halladas.extend(mas);
        }
    }
    if !contesta {
        return Err(t!("No contesta ninguna fuente").to_owned());
    }
    let claves = consultor::claves(texto, &[], categoria);
    halladas.retain(|r| consultor::cobertura(r, &claves) == Cobertura::Toda);
    // Las que más gente comparte, primero: son las que se ofrecen.
    halladas.sort_by_key(|r| std::cmp::Reverse(r.hit.seeders));
    let mut vistas = std::collections::HashSet::new();
    halladas.retain(|r| vistas.insert(r.clave()));
    halladas.truncate(DE_UNA_BUSQUEDA);
    Ok(halladas)
}

/// Sigue la lista o el canal que se está bajando: lo que vaya saliendo se baja solo.
pub(crate) fn seguir_lista(s: &mut State, url: &str, lista: &Lista) {
    let suyo = if lista.canal {
        Seguido::Canal(url.to_owned())
    } else {
        Seguido::Lista(url.to_owned())
    };
    let id = suyo.id();
    if s.preferencias.personas.iter().any(|p| p.id == id) {
        crate::runtime::preferir(s, |p| {
            if let Some(persona) = p.personas.iter_mut().find(|p| p.id == id) {
                persona.bajar = true;
            }
        });
        return;
    }
    personas::seguir_a(
        s,
        Persona {
            id,
            nombre: lista.titulo.clone(),
            // En español, como lo que dan las fuentes: se traduce al enseñarlo.
            dato: if lista.canal { "Canal" } else { "Lista" }.to_owned(),
            desde: consultor::ahora(),
            bajar: true,
        },
    );
}

/// La búsqueda que se está viendo, si se puede seguir y no se sigue ya.
#[must_use]
pub fn por_seguir(s: &State) -> Option<Seguido> {
    // Si ya se ha dicho en qué ha quedado, no hay que esperar a la fuente que nunca contesta.
    let acabada = |b: &&crate::state::Busqueda| b.pendientes() == 0 || b.dictamen.is_some();
    let b = s.busqueda.as_ref().filter(acabada)?;
    let suya = Seguido::Busqueda {
        categoria: b.categoria,
        texto: b.texto.trim().to_owned(),
    };
    let id = suya.id();
    // Lo que se busca en privado no se deja apuntado.
    (suya.vale() && !s.preferencias.privada && !s.preferencias.personas.iter().any(|p| p.id == id))
        .then_some(suya)
}

/// Sigue la búsqueda que se está viendo.
pub fn seguir_busqueda(s: &mut State) {
    let Some(suya) = por_seguir(s) else { return };
    let Seguido::Busqueda { categoria, texto } = &suya else {
        return;
    };
    let persona = Persona {
        id: suya.id(),
        nombre: texto.clone(),
        dato: undaload_idioma::con(undaload_idioma::Idioma::Espanol, || match categoria {
            Some(c) => tf!("Búsqueda en {}", c.label()),
            None => t!("Búsqueda").to_owned(),
        }),
        desde: consultor::ahora(),
        bajar: false,
    };
    personas::seguir_a(s, persona);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Red real: lo que se sigue se mira por la conexión normal con la búsqueda privada apagada, y por Tor con ella puesta.
    /// Escribe a qué hora empieza cada cosa, para comparar con lo que apunte quien mire las conexiones de fuera.
    #[test]
    #[ignore = "usa la red, baja yt-dlp y arranca Tor"]
    fn en_vivo_lo_que_se_sigue_se_mira_por_tor() {
        use crate::runtime::{self, Entorno};
        use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
        use undaload_sources::EstadoTor;
        const CANAL: &str = "https://www.youtube.com/@BlenderOfficial/videos";
        const GENTE: &str = "https://soundcloud.com/nasa";
        let hora = |que: &str| {
            let desde = SystemTime::now().duration_since(UNIX_EPOCH).expect("hora");
            println!("{} {que}", desde.as_secs_f64());
        };
        let base = std::env::temp_dir().join(format!("undaload-seguido-{}", std::process::id()));
        let mut s = State {
            entorno: Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno"),
            ..State::default()
        };
        runtime::conectar(&mut s, Arc::new(|| ()));
        let mirar = |s: &State, url: &str| {
            let (motores, infra) = (s.entorno.motores(), s.entorno.infra());
            let suyo = Seguido::Canal(url.to_owned());
            let hay = async { suyo.lo_que_hay(&motores, &infra, &mut HashMap::new()).await };
            s.entorno.asa().block_on(hay)
        };
        hora("instala");
        let motores = s.entorno.motores();
        let videos = motores.videos().expect("hay vídeos");
        let _ = s.entorno.asa().block_on(videos.mirar(CANAL));
        assert!(videos.listo(), "no se ha instalado");
        for url in [CANAL, GENTE] {
            hora(&format!("normal {url}"));
            println!("  {:?}", mirar(&s, url).map(|o| o.len()));
        }
        hora("enciende");
        runtime::alternar_privada(&mut s);
        let limite = Instant::now() + Duration::from_secs(120);
        while s.tor != EstadoTor::Lista {
            assert!(Instant::now() < limite, "Tor no entra: {:?}", s.tor);
            std::thread::sleep(Duration::from_millis(50));
            runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
        }
        for url in [CANAL, GENTE] {
            hora(&format!("privado {url}"));
            println!("  {:?}", mirar(&s, url).map(|o| o.len()));
        }
        hora("fin");
        drop(s);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn lo_seguido_se_guarda_y_se_lee_igual_y_lo_raro_no_vale() {
        for suyo in [
            Seguido::Canal("https://www.youtube.com/@BlenderOfficial".into()),
            Seguido::Lista("https://v.example/lista?id=1:2|3".into()),
            Seguido::Busqueda {
                categoria: Some(Category::Libros),
                texto: "Ursula K. Le Guin | cuentos".into(),
            },
            Seguido::Busqueda {
                categoria: None,
                texto: "ubuntu 26.10".into(),
            },
        ] {
            assert_eq!(Seguido::leer(&suyo.id()), Some(suyo.clone()));
            assert!(suyo.vale(), "{suyo:?}");
        }
        assert_eq!(Seguido::leer("yt:UC123"), None);
        assert!(!Seguido::Canal("file:///etc/passwd".into()).vale());
        let vacia = Seguido::Busqueda {
            categoria: None,
            texto: "  ".into(),
        };
        assert!(!vacia.vale());
    }

    #[test]
    fn seguir_una_lista_ya_seguida_solo_le_dice_que_baje() {
        let mut s = State::default();
        let lista = Lista {
            titulo: "Blender".into(),
            canal: true,
            ..Lista::default()
        };
        for _ in 0..2 {
            seguir_lista(&mut s, "https://v.example/c", &lista);
        }
        let seguidas = &s.preferencias.personas;
        assert_eq!(seguidas.len(), 1);
        assert!(seguidas[0].bajar && seguidas[0].vale());
        let id = seguidas[0].id.clone();
        assert!(personas::se_baja_solo(&id));
        personas::alternar_bajar(&mut s, &id);
        assert!(!s.preferencias.personas[0].bajar);
    }
}
