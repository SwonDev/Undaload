//! Webs que cambian después de añadirlas. De cada cambio, lo único que no puede pasar es dar por bueno algo que la web
//! no dice: o se arregla, o se dice que no se sabe.
//!
//! El camino es el de la app: se pregunta como siempre; si contesta de otra manera, o si no da nada ni con la palabra que
//! funcionó al añadirla, se reconoce otra vez. Si lo nuevo tampoco vale, se queda la de antes.

use std::sync::Mutex;

use super::*;

type Contesta = Box<dyn Fn(&str, &str) -> (u16, String) + Send + Sync>;

/// Contesta según la ruta y lo que se busca.
struct Web {
    contesta: Contesta,
    pedidas: Mutex<Vec<String>>,
}

impl Red for Web {
    async fn pedir(&self, que: Pregunta) -> Result<Llegada, NoVale> {
        self.pedidas.lock().expect("lista").push(que.url.clone());
        let u = Url::parse(&que.url).expect("dirección");
        if u.host_str() != Some("catalogo.example") {
            return Err(NoVale::Otro("no se pudo conectar".to_owned()));
        }
        let q = u.query().unwrap_or_default().to_owned();
        let (status, cuerpo) = (self.contesta)(u.path(), &q);
        Ok(Llegada {
            direccion: que.url,
            respuesta: Response {
                status,
                headers: Vec::new(),
                body: cuerpo.into_bytes(),
            },
        })
    }
}

fn web(contesta: impl Fn(&str, &str) -> (u16, String) + Send + Sync + 'static) -> Web {
    Web {
        contesta: Box::new(contesta),
        pedidas: Mutex::default(),
    }
}

fn espera<T>(que: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("reloj")
        .block_on(que)
}

const TITULOS: [&str; 4] = [
    "North Star and the sea",
    "The star atlas",
    "Star charts of the south",
    "A guide to every star",
];

/// La portada, con su formulario.
fn portada(campo: &str) -> String {
    format!(
        "<title>Catalogue</title><form action=\"/search\"><input type=\"search\" name=\"{campo}\"><button>Search</button></form>"
    )
}

/// Una página de resultados con esas filas, dentro de lo que lleva cualquier web.
fn pagina(filas: &str) -> String {
    format!(
        "<html><head><title>Search</title></head><body><nav><ul><li><a href=\"/\">Home</a></li><li><a href=\"/about\">About us</a></li></ul></nav>{filas}</body></html>"
    )
}

fn cada_una(fila: impl Fn(usize, &str) -> String) -> String {
    TITULOS
        .iter()
        .enumerate()
        .map(|(n, t)| fila(n + 1, t))
        .collect()
}

/// Una web que busca de verdad: con la palabra da `lleno` y con cualquier otra, `vacio`. El campo del formulario es `campo`.
fn que_busca(campo: &'static str, lleno: String, vacio: String) -> Web {
    web(move |ruta, q| match ruta {
        "/" => (200, portada(campo)),
        "/search" if q == format!("{campo}=star") => (200, lleno.clone()),
        "/search" => (200, vacio.clone()),
        _ => (404, String::new()),
    })
}

/// Cómo acaba.
#[derive(Debug, PartialEq, Eq)]
enum Fin {
    /// Da esto: título y página.
    Da(Vec<(String, String)>),
    /// Contesta, y no tiene nada con eso. No se cambia nada.
    Vacia,
    /// Se dice que no se sabe, o por qué no.
    NoSabe(String),
}

fn suyos(hits: &[SearchHit]) -> Vec<(String, String)> {
    hits.iter()
        .map(|h| (h.title.clone(), h.source_url.clone().unwrap_or_default()))
        .collect()
}

/// Lo que hace la app al buscar `texto` en una que ya se tenía.
fn buscar(b: &Buscador, red: &Web, texto: &str) -> Fin {
    let preguntar = |b: &Buscador, texto: &str| {
        espera(async {
            let l = red
                .pedir(b.revisar().map_err(NoVale::Otro)?.pregunta(texto))
                .await?;
            if l.respuesta.status == 404 && !b.entera {
                return Ok(Vec::new());
            }
            resultados(&l.respuesta, &l.direccion, b, texto)
        })
    };
    let fin = preguntar(b, texto);
    let sospecha = match &fin {
        Ok(h) if !h.is_empty() => return Fin::Da(suyos(h)),
        Ok(_) => {
            // Con la que funcionó al añadirla se sabe si es ella o lo que se busca.
            let palabra = b.palabra.as_deref().unwrap_or_default();
            if preguntar(b, palabra).is_ok_and(|h| !h.is_empty()) {
                return Fin::Vacia;
            }
            true
        }
        Err(no) => no.tiene_arreglo(),
    };
    if !sospecha {
        return Fin::NoSabe(fin.err().map(|n| n.frase()).unwrap_or_default());
    }
    let donde = b.dicha.clone().unwrap_or_default();
    match espera(reconocer(&donde, b.palabra.as_deref(), red)) {
        Ok(Reconocida::Buscador(h)) => match preguntar(&h.buscador, texto) {
            Ok(h) if h.is_empty() => Fin::Vacia,
            Ok(h) => Fin::Da(suyos(&h)),
            Err(no) => Fin::NoSabe(no.frase()),
        },
        Ok(Reconocida::Indexador { .. }) => Fin::NoSabe("es otra cosa".to_owned()),
        Err(no) => Fin::NoSabe(no.frase()),
    }
}

/// Se añade con lo de antes.
fn anadida(antes: &Web) -> Buscador {
    match espera(reconocer("https://catalogo.example/", Some("star"), antes)) {
        Ok(Reconocida::Buscador(h)) => {
            assert!(!h.resultados.is_empty());
            h.buscador
        }
        otra => panic!("antes no se reconoce: {:?}", otra.err()),
    }
}

/// Lo de verdad, con la página de cada uno.
fn de_verdad(donde: impl Fn(usize) -> String) -> Fin {
    Fin::Da(
        TITULOS
            .iter()
            .enumerate()
            .map(|(n, t)| ((*t).to_owned(), donde(n + 1)))
            .collect(),
    )
}

const NADA: &str = "<main><p>No results</p></main>";

fn en_html(fila: impl Fn(usize, &str) -> String) -> Web {
    que_busca("q", pagina(&cada_una(fila)), pagina(NADA))
}

fn en_json(clave: &str, fila: impl Fn(usize, &str) -> String) -> Web {
    let filas: Vec<String> = TITULOS
        .iter()
        .enumerate()
        .map(|(n, t)| fila(n + 1, t))
        .collect();
    que_busca(
        "q",
        format!("{{\"{clave}\":[{}]}}", filas.join(",")),
        format!("{{\"{clave}\":[]}}"),
    )
}

fn libros() -> Web {
    en_html(|n, t| format!("<div class=\"book\"><a href=\"/book/{n}\">{t}</a></div>"))
}

fn elementos() -> Web {
    en_json("items", |n, t| {
        format!("{{\"id\":\"{n}\",\"title\":\"{t}\",\"url\":\"/item/{n}\"}}")
    })
}

fn en(ruta: &'static str) -> impl Fn(usize) -> String {
    move |n| format!("https://catalogo.example{ruta}{n}")
}

#[test]
fn los_que_se_arreglan_dan_lo_que_dice_la_web() {
    let casos: Vec<(&str, Web, Web, Fin)> = vec![
        (
            "1. otra tarjeta",
            libros(),
            en_html(|n, t| {
                format!(
                    "<main><article data-id=\"{n}\"><a href=\"/titles/{n}\">{t}</a></article></main>"
                )
            }),
            de_verdad(en("/titles/")),
        ),
        (
            "2. de página a JSON",
            libros(),
            elementos(),
            de_verdad(en("/item/")),
        ),
        (
            "3. la lista se llama de otra manera",
            elementos(),
            en_json("results", |n, t| {
                format!("{{\"id\":\"{n}\",\"title\":\"{t}\",\"url\":\"/item/{n}\"}}")
            }),
            de_verdad(en("/item/")),
        ),
        (
            "4. el identificador se llama de otra manera",
            elementos(),
            en_json("items", |n, t| {
                format!("{{\"key\":\"{n}\",\"title\":\"{t}\",\"url\":\"/item/{n}\"}}")
            }),
            de_verdad(en("/item/")),
        ),
        (
            "5. las fichas están en otro dominio",
            libros(),
            en_html(|n, t| {
                format!(
                    "<div class=\"book\"><a href=\"https://new.example/item/{n}\">{t}</a></div>"
                )
            }),
            de_verdad(|n| format!("https://new.example/item/{n}")),
        ),
        (
            "13. ahora es regional",
            en_html(|n, t| {
                format!("<article data-kind=\"national\"><a href=\"/story/{n}\">{t}</a></article>")
            }),
            en_html(|n, t| {
                format!(
                    "<article data-kind=\"regional\"><a href=\"/regional/story/{n}\">{t}</a></article>"
                )
            }),
            de_verdad(en("/regional/story/")),
        ),
        (
            "15. la que se sabe que está, en otra ruta",
            en_html(|n, t| format!("<article><a href=\"/known/{n}\">{t}</a></article>")),
            en_html(|n, t| {
                format!("<article class=\"result\"><a href=\"/entry/{n}\">{t}</a></article>")
            }),
            de_verdad(en("/entry/")),
        ),
        (
            "16. el campo se llama de otra manera",
            que_busca(
                "query",
                pagina(&cada_una(|n, t| {
                    format!("<div class=\"book\"><a href=\"/book/{n}\">{t}</a></div>")
                })),
                pagina(NADA),
            ),
            libros(),
            de_verdad(en("/book/")),
        ),
    ];
    let mut mal = Vec::new();
    for (caso, antes, despues, verdad) in casos {
        let b = anadida(&antes);
        let fin = buscar(&b, &despues, "star");
        println!("{} {caso}", if fin == verdad { "arreglada" } else { "NO" });
        if fin != verdad {
            mal.push((caso, fin));
        }
    }
    assert!(mal.is_empty(), "{mal:#?}");
}

#[test]
fn los_que_no_se_pueden_saber_se_dicen_y_no_se_inventan() {
    let rechaza = |estado: u16, cuerpo: &'static str| web(move |_, _| (estado, cuerpo.to_owned()));
    let casos: Vec<(&str, Web, Web)> = vec![
        (
            "10. un error dentro de un 200",
            elementos(),
            que_busca(
                "q",
                r#"{"errors":[{"message":"query unavailable"}]}"#.to_owned(),
                r#"{"errors":[{"message":"query unavailable"}]}"#.to_owned(),
            ),
        ),
        (
            "14. ya no da nada, ni con la que daba",
            libros(),
            que_busca("q", pagina(NADA), pagina(NADA)),
        ),
        (
            "17. no quiere programas",
            libros(),
            rechaza(403, "<main>Access denied</main>"),
        ),
        (
            "18. pone un límite",
            elementos(),
            rechaza(429, r#"{"error":"rate limit"}"#),
        ),
        (
            "20. solo quedan imágenes sin nombre",
            libros(),
            en_html(|n, _| {
                format!("<section class=\"reader\"><img src=\"/pages/{n}.webp\"></section>")
            }),
        ),
    ];
    for (caso, antes, despues) in casos {
        let b = anadida(&antes);
        let fin = buscar(&b, &despues, "star");
        println!("{caso}: {fin:?}");
        assert!(
            matches!(&fin, Fin::NoSabe(m) if !m.is_empty()),
            "{caso}: {fin:?}"
        );
    }
}

/// Que no haya nada con unas palabras no es que se haya roto, lo diga en el idioma que lo diga.
#[test]
fn no_encontrar_nada_no_es_una_rotura() {
    let en_ingles = libros();
    let b = anadida(&en_ingles);
    let filas = pagina(&cada_una(|n, t| {
        format!("<div class=\"book\"><a href=\"/book/{n}\">{t}</a></div>")
    }));
    let ahora = que_busca(
        "q",
        filas,
        pagina("<main lang=\"es\"><p>Sin resultados</p></main>"),
    );
    assert_eq!(buscar(&b, &ahora, "volcanoes"), Fin::Vacia);
    // Y no se ha vuelto a reconocer: solo se ha preguntado por eso y por la que se sabe que da.
    assert_eq!(ahora.pedidas.lock().expect("lista").len(), 2);
}

/// 6. Una imagen que se baja de otra ruta: la de ahora, tal como la da la web.
#[test]
fn lo_que_se_baja_sale_de_donde_dice_ahora_la_web() {
    let con = |ruta: &'static str| {
        en_html(move |n, t| {
            format!(
                "<li class=\"pic\"><a href=\"{ruta}{n}.webp\"><img src=\"{ruta}{n}.webp\" alt=\"{t}\">{t}</a></li>"
            )
        })
    };
    let b = anadida(&con("/file/catalog/upload/"));
    let red = con("/upload/catalog/");
    let l = espera(red.pedir(b.revisar().expect("vale").pregunta("star"))).expect("contesta");
    let hits = resultados(&l.respuesta, &l.direccion, &b, "star").expect("se lee");
    let bajan: Vec<_> = hits
        .iter()
        .filter_map(|h| h.descarga_directa.clone().or(h.source_url.clone()))
        .collect();
    assert_eq!(bajan.len(), 4, "{hits:#?}");
    assert!(
        bajan.iter().all(|u| u.contains("/upload/catalog/")),
        "{bajan:?}"
    );
}

/// Su menú habla de lo buscado y no sale en la página de «no hay nada»: con otra palabra se ve que es siempre el mismo.
#[test]
fn si_con_otra_palabra_sale_lo_mismo_no_es_un_buscador() {
    let menu = pagina(&cada_una(|n, t| {
        format!("<div class=\"card\"><a href=\"/section/{n}\">{t}</a></div>")
    }));
    let red = web(move |ruta, q| match ruta {
        "/" => (200, portada("q")),
        "/search" if q == format!("q={NO_EXISTE}") => (200, pagina(NADA)),
        "/search" => (200, menu.clone()),
        _ => (404, String::new()),
    });
    let fin = espera(reconocer("https://catalogo.example/", Some("star"), &red));
    assert!(
        matches!(&fin, Err(NoVale::Otro(m)) if m == SIEMPRE_LO_MISMO),
        "{:?}",
        fin.err()
    );
}

/// La que solo publica un canal no se deja buscar, y se dice con qué se la puede seguir. Si lo que da la persona es el propio
/// canal, sí lo quiere a él.
#[test]
fn la_que_solo_ensena_lo_ultimo_se_dice() {
    let filas = cada_una(|n, t| {
        format!("<item><title>{t}</title><link>https://catalogo.example/{n}</link></item>")
    });
    let canal = format!("<rss><channel><title>News</title>{filas}</channel></rss>");
    let red = web(move |ruta, _| {
        match ruta {
        "/" => (200, "<title>News</title><link rel=alternate type=\"application/rss+xml\" href=\"/feed\"><p>Hello</p>".to_owned()),
        "/feed" => (200, canal.clone()),
        _ => (404, String::new()),
    }
    });
    let fin = espera(reconocer("https://catalogo.example/", Some("star"), &red));
    assert_eq!(
        fin.err(),
        Some(NoVale::SoloLoUltimo(
            "https://catalogo.example/feed".to_owned()
        ))
    );
    let el_canal = espera(reconocer("https://catalogo.example/feed", None, &red));
    assert!(matches!(el_canal, Ok(Reconocida::Buscador(h)) if h.buscador.entera));
}

/// Una página larga vale para buscar en ella si tiene algo de lo buscado. Si no, es un menú muy grande.
#[test]
fn un_indice_vale_si_tiene_algo_de_lo_buscado() {
    let indice = |con: usize| {
        let filas: String = (0..80)
            .map(|n| {
                let de = if n < con { "star" } else { "moon" };
                format!("<li><a href=\"/doc/{n}\">Volume {n} of the {de}</a></li>")
            })
            .collect();
        web(move |ruta, _| match ruta {
            "/" => (200, pagina(&format!("<ol>{filas}</ol>"))),
            _ => (404, String::new()),
        })
    };
    let vale = |con: usize| {
        espera(reconocer(
            "https://catalogo.example/",
            Some("star"),
            &indice(con),
        ))
        .is_ok()
    };
    assert_eq!((vale(0), vale(5), vale(80)), (false, true, false));
}

/// Con una palabra que la app ha sacado de la propia portada, lo que sale puede ser su menú.
#[test]
fn lo_que_ya_enlaza_su_portada_no_son_resultados() {
    let menu = "<ul><li><a href=\"/data\">Open data portal</a></li><li><a href=\"/portal\">About the portal</a></li><li><a href=\"/help\">Portal help desk</a></li></ul>";
    let red = web(move |ruta, q| match ruta {
        "/" => (
            200,
            format!(
                "{}{menu}<h2><a href=\"/x\">Everything about our portal</a></h2>",
                portada("q")
            ),
        ),
        "/search" if q == "q=portal" => (200, pagina(menu)),
        "/search" => (200, pagina(NADA)),
        _ => (404, String::new()),
    });
    let fin = espera(reconocer("https://catalogo.example/", Some("portal"), &red));
    if let Ok(Reconocida::Buscador(h)) = &fin {
        panic!("{} {:?}", h.buscador.plantilla, suyos(&h.resultados));
    }
}
