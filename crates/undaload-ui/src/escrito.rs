//! Lo que escribe otra gente: la descripción de un modelo, las novedades de un programa, cómo empieza un libro. Se lee
//! con el mismo cuidado que un documento y de ahí solo salen párrafos, listas, tablas y enlaces: ni código que se
//! ejecute ni imágenes que nadie ha mirado.
//!
//! Leer y traducir va siempre fuera de la ventana. Lo traducido se queda mientras la ficha siga abierta.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use undaload_engines::lengua::{MAX_TRADUCIR, NoTraduce};
use undaload_engines::taller::lectura::{self, Bloque, Clase, Destino, Lectura, Parrafo};
use undaload_sources::explorar::Escrito;

use crate::entera::argumento::Argumento;
use crate::runtime::Evento;
use crate::state::State;

/// Lo que se guarda de un texto: más no se lee en una ficha.
const BLOQUES: usize = 240;
/// Letras que se traducen de una ficha, en varias veces.
const POR_TRADUCIR: usize = 6 * MAX_TRADUCIR;

/// Un texto de fuera, leído.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Leido {
    pub bloques: Arc<[Bloque]>,
    /// Las letras que tiene.
    pub letras: usize,
}

impl Leido {
    /// Lee lo que ha escrito alguien. Tarda lo que tarde: nunca en el hilo de la ventana.
    pub fn de(escrito: &Escrito) -> Self {
        match escrito {
            Escrito::Nada => Self::default(),
            // Sin su envoltorio, un trozo de página parece un texto corriente.
            Escrito::Html(h) => {
                Self::con_nombre(&format!("<html><body>{h}</body></html>"), "escrito.html")
            }
            Escrito::Markdown(m) => Self::con_nombre(&sin_dibujos(m), "escrito.md"),
        }
    }

    /// Texto corriente, con sus párrafos separados por un renglón en blanco.
    pub fn llano(texto: &str) -> Self {
        let parrafos = texto
            .split("\n\n")
            .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" "));
        Self::nuevo(parrafos.map(|texto| {
            Bloque::Parrafo(Parrafo {
                texto,
                ..Parrafo::default()
            })
        }))
    }

    fn con_nombre(texto: &str, nombre: &str) -> Self {
        match lectura::leer(&mut Cursor::new(texto.as_bytes()), nombre) {
            Ok(Lectura::Libro(libro)) => {
                Self::nuevo(libro.capitulos.into_iter().flat_map(|c| c.bloques))
            }
            Ok(Lectura::Texto(t)) => Self::llano(&t.contenido),
            _ => Self::default(),
        }
    }

    fn nuevo(bloques: impl Iterator<Item = Bloque>) -> Self {
        let bloques: Arc<[Bloque]> = bloques
            .filter_map(limpio)
            // Una raya al principio no separa nada.
            .skip_while(|b| matches!(b, Bloque::Raya))
            .take(BLOQUES)
            .collect();
        let letras = bloques.iter().map(Bloque::letras).sum();
        Self { bloques, letras }
    }

    /// ¿No dice nada?
    pub fn vacio(&self) -> bool {
        self.bloques.is_empty()
    }

    /// Cuántos bloques caben en `letras`, sin dejar un título colgando. Todos, si lo que sobra es poco.
    pub fn los_que_caben(&self, letras: usize) -> usize {
        if self.letras <= letras + letras / 3 {
            return self.bloques.len();
        }
        let mut van = 0;
        let mut caben = 0;
        for b in &*self.bloques {
            van += b.letras().max(40);
            caben += 1;
            if van >= letras {
                break;
            }
        }
        while caben > 1 && es_titulo(&self.bloques[caben - 1]) {
            caben -= 1;
        }
        caben
    }

    /// Sus renglones, uno por párrafo, para traducirlos de una vez.
    pub(crate) fn renglones(&self) -> impl Iterator<Item = &str> {
        self.bloques
            .iter()
            .filter_map(Bloque::texto)
            .filter(|t| !t.is_empty())
    }

    /// El mismo con otras palabras: cada párrafo sigue siendo lo que era. Lo que iba en negrita o con enlace dentro de una
    /// frase se queda en texto, porque en otro idioma cae en otro sitio.
    fn con_palabras(&self, mut nuevas: impl Iterator<Item = String>) -> Self {
        Self::nuevo(self.bloques.iter().map(|b| match b {
            Bloque::Parrafo(p) if !p.texto.is_empty() => Bloque::Parrafo(Parrafo {
                texto: nuevas.next().unwrap_or_else(|| p.texto.clone()),
                tramos: Vec::new(),
                enlaces: Vec::new(),
                ..p.clone()
            }),
            otro => otro.clone(),
        }))
    }
}

/// Quita las imágenes de un texto en Markdown, y los enlaces que se quedan sin nada que pulsar: el lector pondría en su
/// lugar «[imagen: …]», y las de una ficha ya se ven en su galería.
fn sin_dibujos(marcado: &str) -> String {
    let mut sale = String::with_capacity(marcado.len());
    let mut en_codigo = false;
    for linea in marcado.split_inclusive('\n') {
        if linea.trim_start().starts_with("```") {
            en_codigo = !en_codigo;
        }
        if en_codigo || !linea.contains("![") {
            sale.push_str(linea);
            continue;
        }
        let mut limpia = String::with_capacity(linea.len());
        let mut resto = linea;
        while let Some(i) = resto.find("![") {
            let Some(fin) = donde_acaba(&resto[i + 1..]) else {
                break;
            };
            limpia.push_str(&resto[..i]);
            resto = &resto[i + 1 + fin..];
        }
        limpia.push_str(resto);
        while let Some(i) = limpia.find("[](").or_else(|| limpia.find("[][")) {
            let Some(fin) = donde_acaba(&limpia[i..]) else {
                break;
            };
            limpia.replace_range(i..i + fin, "");
        }
        sale.push_str(&limpia);
    }
    sale
}

/// Dónde acaba lo que empieza por `[texto](dirección)` o `[texto][referencia]`.
fn donde_acaba(desde: &str) -> Option<usize> {
    let texto = desde.find(']')? + 1;
    let cierra = match desde[texto..].chars().next()? {
        '(' => ')',
        '[' => ']',
        _ => return Some(texto),
    };
    Some(texto + desde[texto..].find(cierra)? + 1)
}

fn es_titulo(b: &Bloque) -> bool {
    matches!(b, Bloque::Parrafo(p) if matches!(p.clase, Clase::Titulo(_)))
}

/// Un bloque sin nada que cargue o lleve a otra parte que no sea una web.
fn limpio(b: Bloque) -> Option<Bloque> {
    match b {
        Bloque::Parrafo(mut p) => {
            // El código conserva sus espacios.
            if p.clase != Clase::Tal && p.texto.trim().is_empty() || p.texto.is_empty() {
                return None;
            }
            p.enlaces.retain(
                |e| matches!(&e.destino, Destino::Fuera(web) if web.starts_with("https://") || web.starts_with("http://")),
            );
            p.salto = false;
            Some(Bloque::Parrafo(p))
        }
        Bloque::Tabla(filas) => {
            let filas: Vec<_> = filas
                .into_iter()
                .filter(|f| f.iter().any(|c| !c.texto.trim().is_empty()))
                .collect();
            (!filas.is_empty()).then_some(Bloque::Tabla(filas))
        }
        Bloque::Raya => Some(Bloque::Raya),
        // Las imágenes de una ficha son las de su galería, que pasan por sus filtros: las que van sueltas en un texto no
        // dicen de qué son.
        Bloque::Imagen { .. } | Bloque::Medio(_) => None,
    }
}

/// Los textos de una ficha, por lo que son: «descripcion», «novedades»…
pub type Textos = HashMap<String, Leido>;

/// Lo que se ha pedido traducir de la ficha abierta.
#[derive(Debug, Default)]
pub struct Traduccion {
    /// De qué ficha.
    clave: String,
    numero: u64,
    /// Se enseña lo traducido y no lo que se escribió.
    pub puesta: bool,
    pub va: Va,
}

/// En qué ha quedado.
#[derive(Debug, Default)]
pub enum Va {
    #[default]
    Traduciendo,
    Hecha(Textos),
    No(NoTraduce),
}

/// Lo que contesta macOS.
#[derive(Debug)]
pub struct Llega {
    numero: u64,
    fin: Result<Textos, NoTraduce>,
}

/// La de esa ficha, si se ha pedido.
pub fn de_la_ficha<'a>(s: &'a State, clave: &str) -> Option<&'a Traduccion> {
    s.traduccion.as_ref().filter(|t| t.clave == clave)
}

/// Lo que hay que enseñar de un texto: el traducido, si se ha pedido y está.
pub fn el_que_se_ve<'a>(s: &'a State, clave: &str, cual: &str, suyo: &'a Leido) -> &'a Leido {
    match de_la_ficha(s, clave) {
        Some(Traduccion {
            puesta: true,
            va: Va::Hecha(textos),
            ..
        }) => textos.get(cual).unwrap_or(suyo),
        _ => suyo,
    }
}

/// ¿Hay alguno en otro idioma que el de la app? De un libro en español, su resumen puede venir en inglés.
pub fn en_otro_idioma<'a>(textos: impl IntoIterator<Item = &'a Leido>) -> bool {
    textos.into_iter().any(esta_en_otro)
}

/// Con dudas, no: el botón que no hace falta estorba.
fn esta_en_otro(texto: &Leido) -> bool {
    const BASTA: usize = 12;
    let palabras: Vec<String> = texto
        .renglones()
        .flat_map(|r| r.split(|c: char| !c.is_alphanumeric()))
        .filter(|p| !p.is_empty())
        .take(400)
        .map(str::to_lowercase)
        .collect();
    let letras: String = palabras.concat();
    let chinas = letras
        .chars()
        .filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c))
        .count();
    let japonesas = letras
        .chars()
        .filter(|c| ('\u{3040}'..='\u{30ff}').contains(c))
        .count();
    let propias = |lista: &[&str]| {
        palabras
            .iter()
            .filter(|p| lista.contains(&p.as_str()))
            .count()
    };
    let espanol = propias(&[
        "de", "la", "que", "el", "en", "y", "los", "del", "se", "las", "por", "un", "para", "con",
        "una", "su", "es", "lo", "como", "más",
    ]);
    let ingles = propias(&[
        "the", "of", "and", "to", "in", "is", "for", "with", "that", "this", "are", "on", "you",
        "it", "be", "as", "can", "or", "your", "from",
    ]);
    let asiatico = chinas + japonesas > letras.chars().count() / 4;
    match undaload_idioma::actual() {
        undaload_idioma::Idioma::Chino => palabras.len() >= BASTA && !asiatico || japonesas > 8,
        undaload_idioma::Idioma::Ingles => {
            asiatico || palabras.len() >= BASTA && ingles * 12 < palabras.len()
        }
        _ => asiatico || palabras.len() >= BASTA && espanol * 10 < palabras.len(),
    }
}

/// Traduce toda la ficha de una vez o, si ya está, cambia entre lo traducido y lo que se escribió.
pub fn alternar(s: &mut State, clave: &str, textos: Textos) {
    if let Some(t) = s.traduccion.as_mut().filter(|t| t.clave == clave) {
        match t.va {
            Va::Traduciendo => return,
            Va::Hecha(_) => {
                t.puesta = !t.puesta;
                return;
            }
            Va::No(_) => {}
        }
    }
    let numero = s.entorno.numero();
    s.traduccion = Some(Traduccion {
        clave: clave.to_owned(),
        numero,
        puesta: true,
        va: Va::Traduciendo,
    });
    let Some(programa) = crate::lengua::programa(s) else {
        return;
    };
    let a = crate::lengua::a_cual(s);
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let mut hechos = Textos::new();
        let mut fallo = None;
        for (cual, suyo) in textos {
            match traducido(&programa, &suyo, &a).await {
                Ok(nuevo) => {
                    hechos.insert(cual, nuevo);
                }
                // De dos textos, uno puede estar ya en el idioma de la app: se queda como está.
                Err(NoTraduce::Igual) => {}
                Err(no) => fallo = Some(no),
            }
        }
        let fin = match fallo {
            Some(no) if hechos.is_empty() => {
                if let NoTraduce::Fallo(motivo) = &no {
                    undaload_sistema::diario::anotar("traducir", motivo);
                }
                Err(no)
            }
            None if hechos.is_empty() => Err(NoTraduce::Igual),
            _ => Ok(hechos),
        };
        buzon.enviar(Evento::Escrito(Llega { numero, fin }));
    });
}

/// Un texto entero, por trozos que macOS acepta. El renglón es lo que separa un párrafo de otro a la ida y a la vuelta.
async fn traducido(
    programa: &undaload_engines::lengua::Lengua,
    suyo: &Leido,
    a: &str,
) -> Result<Leido, NoTraduce> {
    let mut nuevas: Vec<String> = Vec::new();
    for trozo in en_trozos(suyo.renglones()) {
        let dicho = programa.traducir(&trozo.join("\n"), a, None).await?;
        let renglones: Vec<&str> = dicho
            .texto
            .lines()
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .collect();
        if renglones.len() == trozo.len() {
            nuevas.extend(renglones.into_iter().map(str::to_owned));
        } else {
            // Ha juntado o partido alguno: de uno en uno no hay duda de cuál es cuál.
            for uno in &trozo {
                nuevas.push(match programa.traducir(uno, a, Some(&dicho.de)).await {
                    Ok(t) => t.texto.split_whitespace().collect::<Vec<_>>().join(" "),
                    Err(_) => uno.clone(),
                });
            }
        }
    }
    Ok(suyo.con_palabras(nuevas.into_iter()))
}

/// Junta renglones sin pasar de lo que se traduce de una vez. De un párrafo larguísimo se traduce el principio.
fn en_trozos<'a>(renglones: impl Iterator<Item = &'a str>) -> Vec<Vec<String>> {
    let mut trozos: Vec<Vec<String>> = Vec::new();
    let (mut van, mut total) = (0, 0);
    for r in renglones {
        let r = r.split_whitespace().collect::<Vec<_>>().join(" ");
        let r: String = r.chars().take(MAX_TRADUCIR - 1).collect();
        let mide = r.chars().count() + 1;
        total += mide;
        if total > POR_TRADUCIR {
            break;
        }
        if trozos.is_empty() || van + mide > MAX_TRADUCIR {
            trozos.push(Vec::new());
            van = 0;
        }
        van += mide;
        if let Some(ultimo) = trozos.last_mut() {
            ultimo.push(r);
        }
    }
    trozos
}

/// Llega la traducción.
pub(crate) fn recibir(s: &mut State, llega: Llega) {
    if let Some(t) = s.traduccion.as_mut().filter(|t| t.numero == llega.numero) {
        t.va = match llega.fin {
            Ok(textos) => Va::Hecha(textos),
            Err(no) => Va::No(no),
        };
    }
}

/// Se ha cerrado la ficha, o se mira otra: lo suyo no hace falta.
pub(crate) fn olvidar_salvo(s: &mut State, clave: Option<&str>) {
    let Some(suya) = s.traduccion.as_ref().map(|t| t.clave.as_str()) else {
        return;
    };
    // El argumento de lo buscado no es de ninguna ficha: dura lo que esté ahí.
    let del_argumento = s.busqueda.as_ref().is_some_and(
        |b| matches!(&b.argumento, Argumento::Dicho(c) if c.en_ingles && c.clave() == suya),
    );
    if clave != Some(suya) && !del_argumento {
        s.traduccion = None;
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn html(h: &str) -> Leido {
        Leido::de(&Escrito::Html(h.to_owned()))
    }

    #[test]
    fn se_lee_el_formato_y_nada_que_se_ejecute_o_se_cargue() {
        let l = html(
            "<h2>Uso</h2><p>Con <b>fuerza</b> 0,6 en <a href=\"https://example.org/a\">esta web</a>.</p>\
             <ul><li>uno</li><li>dos</li></ul><script>alert(1)</script><img src=\"https://example.org/x.png\">\
             <p><a href=\"javascript:alert(1)\">no</a></p>",
        );
        let textos: Vec<&str> = l.bloques.iter().filter_map(Bloque::texto).collect();
        assert_eq!(
            textos,
            ["Uso", "Con fuerza 0,6 en esta web.", "uno", "dos", "no"]
        );
        assert!(es_titulo(&l.bloques[0]));
        let Bloque::Parrafo(p) = &l.bloques[1] else {
            panic!("párrafo")
        };
        assert_eq!((p.tramos.len(), p.enlaces.len()), (1, 1));
        let Bloque::Parrafo(p) = &l.bloques[4] else {
            panic!("párrafo")
        };
        assert!(p.enlaces.is_empty(), "solo se va a una web");
    }

    #[test]
    fn un_leeme_se_lee_igual_y_lo_vacio_no_ocupa() {
        let l = Leido::de(&Escrito::Markdown(
            "---\nlicense: mit\n---\n# Faro\n\nEs **pequeño**.\n\n![x](a.png)\n".into(),
        ));
        let textos: Vec<&str> = l.bloques.iter().filter_map(Bloque::texto).collect();
        assert_eq!(textos, ["Faro", "Es pequeño."]);
        assert_eq!(
            sin_dibujos(
                "[![Va](a.svg)](https://x.org) [![Es][b]][c]\nCon ![una](u.png \"Dos\") y [web](https://x.org)\n```\n![no](n.png)\n```\n"
            ),
            " \nCon  y [web](https://x.org)\n```\n![no](n.png)\n```\n"
        );
        assert!(html("<p> </p><img src=x>").vacio());
        assert!(Leido::de(&Escrito::Nada).vacio());
    }

    #[test]
    fn plegado_no_deja_un_titulo_colgando() {
        let largo = "palabra ".repeat(40);
        let l = html(&format!(
            "<p>{largo}</p><h2>Lo siguiente</h2><p>{largo}</p><p>{largo}</p>"
        ));
        assert_eq!(l.los_que_caben(340), 1);
        assert_eq!(l.los_que_caben(100_000), l.bloques.len());
    }

    #[test]
    fn lo_traducido_conserva_la_forma() {
        let l = html("<h2>Usage</h2><p>With <b>care</b></p><ul><li>one</li></ul>");
        let nuevas = ["Uso", "Con cuidado", "uno"].map(str::to_owned);
        let t = l.con_palabras(nuevas.into_iter());
        assert!(es_titulo(&t.bloques[0]));
        let textos: Vec<&str> = t.bloques.iter().filter_map(Bloque::texto).collect();
        assert_eq!(textos, ["Uso", "Con cuidado", "uno"]);
        assert!(matches!(&t.bloques[2], Bloque::Parrafo(p) if matches!(p.clase, Clase::Punto(_))));
    }

    #[test]
    fn los_trozos_no_pasan_de_lo_que_se_traduce() {
        let uno = "a".repeat(3_000);
        let trozos = en_trozos([uno.as_str(), &uno, "corto"].into_iter());
        assert_eq!(trozos.iter().map(Vec::len).collect::<Vec<_>>(), [1, 2]);
        let muchos = vec![uno.as_str(); 40];
        let total: usize = en_trozos(muchos.into_iter())
            .iter()
            .flatten()
            .map(String::len)
            .sum();
        assert!(total <= POR_TRADUCIR);
    }

    #[test]
    fn solo_se_ofrece_traducir_lo_que_esta_en_otro_idioma() {
        let l = |t: &str| Leido::llano(t);
        undaload_idioma::con(undaload_idioma::Idioma::Espanol, || {
            assert!(en_otro_idioma([&l(
                "Set in Madrid during the second half of the nineteenth century, it tells the lives of two women"
            )]));
            assert!(!en_otro_idioma([&l(
                "Las noticias más remotas que tengo de la persona que lleva este nombre me las ha dado un amigo"
            )]));
            assert!(
                !en_otro_idioma([&l("masterpiece, best quality")]),
                "con dudas, no"
            );
            assert!(en_otro_idioma([&l(
                "魔女のコスチュームです。強さは一から始めてください"
            )]));
        });
    }
}
