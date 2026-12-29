//! Buscar en las carpetas que un servidor enseña tal cual («Index of /pub»), que no tienen buscador.
//!
//! Se abren de una en una, primero las que nombran lo buscado, y con tope: no se recorre el servidor entero. Lo ya
//! abierto se guarda un rato en quien llama.

use std::collections::{HashSet, VecDeque};

use tokio::time::Instant;

use super::plantilla::Pregunta;
use super::reconocer::{NoVale, Red};
use super::{lleva, pagina::Pagina, que_es, repartir, texto_de};
use crate::adaptadores::comunes;
use crate::category::Category;
use crate::hit::SearchHit;
use crate::source::SourceKind;

/// Carpetas que se abren en una búsqueda.
pub const MAX_ABIERTAS: usize = 16;
/// Pisos que se baja desde la que dijo la persona.
const MAX_HONDO: usize = 5;
const MAX_POR_VER: usize = 5_000;

/// Algo de una carpeta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entrada {
    pub nombre: String,
    pub url: String,
    pub carpeta: bool,
    pub tamano: Option<u64>,
}

/// Lo que se recuerda de una búsqueda a otra.
pub trait Memoria: Sync {
    fn tiene(&self, carpeta: &str) -> Option<Vec<Entrada>>;
    fn guarda(&self, carpeta: &str, entradas: &[Entrada]);
}

/// ¿Lleva dentro un «..»? También escrito con porcentajes, que quien lee la dirección no ve y el servidor sí obedece.
#[must_use]
pub fn sube_de_carpeta(direccion: &str) -> bool {
    let mut ruta = direccion
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_owned();
    for _ in 0..3 {
        if ruta.split(['/', '\\']).any(|t| t == "..") {
            return true;
        }
        let otra = crate::magnet::decodificar(&ruta);
        if otra == ruta {
            return false;
        }
        ruta = otra;
    }
    // Escrito tantas veces encima de sí mismo no lo está nada honrado.
    true
}

/// Un archivo como resultado. `dentro_de` es el camino desde la raíz, para saber de qué es un «01.flac».
pub(super) fn resultado(e: &Entrada, dentro_de: &str, carpeta: &str) -> Option<SearchHit> {
    // Un léeme en HTML o la hoja de estilo de la lista no son lo que se busca.
    que_es(&e.url)?;
    let titulo = if dentro_de.is_empty() {
        e.nombre.clone()
    } else {
        format!("{dentro_de} / {}", e.nombre)
    };
    let titulo = titulo.chars().take(super::pagina::MAX_TITULO).collect();
    let mut h = comunes::resultado(SourceKind::Propio, Category::Otros, titulo);
    repartir(&mut h, std::slice::from_ref(&e.url));
    h.source_url = Some(carpeta.to_owned());
    h.size = e.tamano;
    Some(h)
}

/// Una carpeta, para enseñar qué hay cuando no hay archivos a la vista.
pub(super) fn de_carpeta(e: &Entrada) -> Option<SearchHit> {
    let mut h = comunes::resultado(SourceKind::Propio, Category::Otros, e.nombre.clone());
    h.source_url = Some(e.url.clone());
    (e.carpeta && super::de_fuera(&e.url)).then_some(h)
}

/// Busca `texto` desde `raiz`. Pasado `hasta`, solo se mira lo que ya se tenía.
///
/// # Errors
/// Si no se puede abrir ni la primera.
pub async fn buscar(
    raiz: &str,
    texto: &str,
    hasta: Instant,
    red: &impl Red,
    memoria: &impl Memoria,
) -> Result<Vec<SearchHit>, NoVale> {
    let palabras = crate::rank::palabras_clave(texto);
    let mut por_ver = VecDeque::from([(raiz.to_owned(), String::new(), 0_usize)]);
    let mut vistas = HashSet::from([raiz.to_owned()]);
    let (mut hits, mut abiertas) = (Vec::new(), 0);
    while let Some((carpeta, camino, hondo)) = por_ver.pop_front() {
        let entradas = match memoria.tiene(&carpeta) {
            Some(e) => e,
            None if abiertas > 0 && (abiertas >= MAX_ABIERTAS || Instant::now() >= hasta) => {
                continue;
            }
            None => {
                abiertas += 1;
                match abrir(&carpeta, red).await {
                    Ok(e) => {
                        memoria.guarda(&carpeta, &e);
                        e
                    }
                    Err(motivo) if carpeta == raiz => return Err(motivo),
                    // Una que no deja entrar no para a las demás.
                    Err(_) => continue,
                }
            }
        };
        for e in entradas.iter().filter(|e| !sube_de_carpeta(&e.url)) {
            let entero = [&*camino, &*e.nombre]
                .into_iter()
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(" / ");
            let suya = lleva(&entero.replace(['_', '-', '.'], " "), &palabras);
            if !e.carpeta {
                if suya && hits.len() < super::pagina::MAX_FILAS {
                    let solo = lleva(&e.nombre.replace(['_', '-', '.'], " "), &palabras);
                    hits.extend(resultado(e, if solo { "" } else { &camino }, &carpeta));
                }
            } else if hondo < MAX_HONDO
                && por_ver.len() < MAX_POR_VER
                && vistas.insert(e.url.clone())
            {
                let sitio = (e.url.clone(), entero, hondo + 1);
                if suya {
                    por_ver.push_front(sitio);
                } else {
                    por_ver.push_back(sitio);
                }
            }
        }
    }
    hits.retain(crate::veto::se_admite);
    Ok(hits)
}

async fn abrir(carpeta: &str, red: &impl Red) -> Result<Vec<Entrada>, NoVale> {
    if let Some(entradas) = red.carpeta(carpeta).await {
        return entradas;
    }
    let llega = red.pedir(Pregunta::a(carpeta)).await?;
    super::reconocer::servible(&llega.respuesta)?;
    // Una carpeta que lleva a otra parte ya no es de las suyas.
    if !llega.direccion.starts_with(carpeta) {
        return Err(NoVale::Otro(
            "Esa carpeta ya no está donde estaba".to_owned(),
        ));
    }
    Pagina::leer(&texto_de(&llega.respuesta), &llega.direccion)
        .filter(Pagina::es_carpeta)
        .map(|p| p.carpeta())
        .ok_or_else(|| NoVale::Otro("Ese servidor ya no enseña sus carpetas".to_owned()))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::super::reconocer::Llegada;
    use super::*;
    use crate::net::Response;

    #[test]
    fn por_mucho_que_se_escriba_de_otra_manera_no_se_sube_de_carpeta() {
        for si in [
            "ftp://192.168.1.5/pub/%2e%2e%2fprivado/",
            "/pub/..%2Fprivado",
            "/pub/%252e%252e%252fprivado",
            "/pub/%2e%2e%5cprivado",
            "/pub/../x?a=1",
        ] {
            assert!(sube_de_carpeta(si), "{si}");
        }
        for no in [
            "https://a.org/pub/a%20b.pdf",
            "https://a.org/pub/100%25/x..y/...",
            "https://a.org/pub/?atras=../x",
            "/pub/2..3/",
        ] {
            assert!(!sube_de_carpeta(no), "{no}");
        }
    }

    struct Servidor(HashMap<String, String>, Mutex<Vec<String>>);

    impl Red for Servidor {
        async fn pedir(&self, que: Pregunta) -> Result<Llegada, NoVale> {
            self.1.lock().expect("lista").push(que.url.clone());
            let cuerpo = self.0.get(&que.url).cloned();
            Ok(Llegada {
                respuesta: Response {
                    status: if cuerpo.is_some() { 200 } else { 404 },
                    headers: Vec::new(),
                    body: cuerpo.unwrap_or_default().into_bytes(),
                },
                direccion: que.url,
            })
        }
    }

    #[derive(Default)]
    struct Recuerda(Mutex<HashMap<String, Vec<Entrada>>>);

    impl Memoria for Recuerda {
        fn tiene(&self, carpeta: &str) -> Option<Vec<Entrada>> {
            self.0.lock().expect("mapa").get(carpeta).cloned()
        }
        fn guarda(&self, carpeta: &str, entradas: &[Entrada]) {
            let mut suyas = self.0.lock().expect("mapa");
            suyas.insert(carpeta.to_owned(), entradas.to_vec());
        }
    }

    fn de_sobra() -> Instant {
        Instant::now() + std::time::Duration::from_secs(60)
    }

    fn lista(cosas: &[&str]) -> String {
        let filas: String = cosas
            .iter()
            .map(|c| format!("<a href=\"{c}\">{c}</a> 1.5M\n"))
            .collect();
        format!("<title>Index of /</title><pre><a href=\"../\">../</a>\n{filas}</pre>")
    }

    fn busca(red: &Servidor, memoria: &Recuerda, texto: &str) -> Vec<SearchHit> {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("reloj")
            .block_on(buscar("https://a.org/", texto, de_sobra(), red, memoria))
            .expect("busca")
    }

    #[test]
    fn se_abre_antes_lo_que_nombra_lo_buscado_y_lo_abierto_no_se_pide_otra_vez() {
        let mut paginas = HashMap::new();
        let mut raiz: Vec<String> = (0..60).map(|n| format!("otra{n}/")).collect();
        raiz.push("faros_del_norte/".to_owned());
        let refs: Vec<&str> = raiz.iter().map(String::as_str).collect();
        paginas.insert("https://a.org/".to_owned(), lista(&refs));
        paginas.insert(
            "https://a.org/faros_del_norte/".to_owned(),
            lista(&[
                "01.flac",
                "leeme.html",
                "../../fuera.flac",
                "https://malo.example/x.flac",
            ]),
        );
        let red = Servidor(paginas, Mutex::default());
        let memoria = Recuerda::default();
        let hits = busca(&red, &memoria, "faros norte");
        let [uno] = &hits[..] else { panic!("{hits:?}") };
        assert_eq!(uno.title, "faros_del_norte / 01.flac");
        assert_eq!(uno.size, Some(1_572_864));
        let pedidas = red.1.lock().expect("lista").clone();
        assert_eq!(pedidas[1], "https://a.org/faros_del_norte/");
        assert!(pedidas.len() <= MAX_ABIERTAS, "{}", pedidas.len());
        assert!(pedidas.iter().all(|p| p.starts_with("https://a.org/")));

        red.1.lock().expect("lista").clear();
        assert_eq!(busca(&red, &memoria, "faros norte").len(), 1);
        let otra_vez = red.1.lock().expect("lista").clone();
        assert!(
            !otra_vez.contains(&"https://a.org/".to_owned()),
            "{otra_vez:?}"
        );
    }

    #[test]
    fn unas_carpetas_que_se_llevan_a_si_mismas_se_acaban() {
        struct SinFin;
        impl Red for SinFin {
            async fn pedir(&self, que: Pregunta) -> Result<Llegada, NoVale> {
                Ok(Llegada {
                    direccion: que.url,
                    respuesta: Response {
                        status: 200,
                        headers: Vec::new(),
                        body: lista(&["a/", "b/"]).into_bytes(),
                    },
                })
            }
        }
        let fin = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("reloj")
            .block_on(buscar(
                "https://a.org/",
                "faros",
                de_sobra(),
                &SinFin,
                &Recuerda::default(),
            ));
        assert_eq!(fin.map(|h| h.len()), Ok(0));
    }
}
