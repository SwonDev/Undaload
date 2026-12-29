//! Un EPUB 3 que también entienden los lectores de EPUB 2: lleva los dos índices.

use std::collections::HashMap;
use std::io::{Cursor, Write as _};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::{
    Escriba, Habla, Material, TipoImagen, dia_de, las_que_salen, limpio, numero_de, senalados,
    sigue,
};
use crate::modelo::{Bloque, Destino, Enlace, Libro, Punto, Sitio, una_linea};
use crate::{Falla, Res};

const ESTILO: &str = "\
body { margin: 0; padding: 0; }
p { margin: 0; text-indent: 1.4em; }
h1, h2, h3, h4, h5, h6 { margin: 1.4em 0 0.8em; line-height: 1.2; page-break-after: avoid; break-after: avoid; }
blockquote { margin: 1em 1.6em; }
blockquote p, li p, aside p, p.seguido, p.centro, p.final, p.verso, p.lamina { text-indent: 0; }
p.centro, .centro { text-align: center; }
p.final, .final { text-align: right; }
p.verso { margin-left: 1.4em; }
p.lamina { margin: 1em 0; text-align: center; }
.salto { page-break-before: always; break-before: page; }
img { max-width: 100%; max-height: 100%; }
pre { white-space: pre-wrap; font-size: 0.85em; }
table { border-collapse: collapse; margin: 1em 0; }
td, th { border: 1px solid; padding: 0.2em 0.5em; vertical-align: top; }
hr { margin: 1.4em 30%; border: 0; border-top: 1px solid; }
aside { margin: 0.8em 0; font-size: 0.9em; }
.n1 { margin-left: 1.4em; } .n2 { margin-left: 2.8em; } .n3 { margin-left: 4.2em; }
.n4, .n5, .n6 { margin-left: 5.6em; }
.portada { margin: 0; padding: 0; text-align: center; }
";

struct Paquete(ZipWriter<Cursor<Vec<u8>>>);

impl Paquete {
    fn poner(&mut self, nombre: &str, datos: &[u8], como: CompressionMethod) -> Res<()> {
        // Sin la hora: el mismo libro da siempre el mismo archivo.
        let opciones = SimpleFileOptions::default()
            .compression_method(como)
            .last_modified_time(zip::DateTime::default());
        self.0
            .start_file(nombre, opciones)
            .map_err(|_| Falla::Demasiado)?;
        self.0.write_all(datos).map_err(|_| Falla::Demasiado)
    }

    fn texto(&mut self, nombre: &str, dicho: &str) -> Res<()> {
        self.poner(nombre, dicho.as_bytes(), CompressionMethod::Deflated)
    }
}

fn parte(capitulo: u32) -> String {
    format!("texto/p{:04}.xhtml", capitulo + 1)
}

/// A dónde se va, desde la carpeta del libro.
fn cita(s: Sitio) -> String {
    if s.bloque == 0 {
        parte(s.capitulo)
    } else {
        format!("{}#b{}", parte(s.capitulo), s.bloque)
    }
}

fn pagina(titulo: &str, idioma: &str, cuerpo: &str, estilo: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" \
         lang=\"{idioma}\" xml:lang=\"{idioma}\">\n<head><title>{titulo}</title>\
         <link rel=\"stylesheet\" type=\"text/css\" href=\"{estilo}\"/></head>\n<body>\n{cuerpo}</body>\n</html>\n"
    )
}

/// ¿Empieza ya por su portada? Entonces no hace falta otra página para ella.
fn ya_la_lleva(libro: &Libro, portada: u32) -> bool {
    let mut primeros = libro.capitulos.iter().flat_map(|c| &c.bloques).take(2);
    primeros.any(|b| matches!(b, Bloque::Imagen { recurso, .. } if *recurso == portada))
}

pub(super) fn escribir(libro: &Libro, con: &mut Material<'_>) -> Res<Vec<u8>> {
    let mut z = Paquete(ZipWriter::new(Cursor::new(Vec::new())));
    // El primero y sin comprimir: por él se reconoce un EPUB sin abrirlo.
    z.poner(
        "mimetype",
        b"application/epub+zip",
        CompressionMethod::Stored,
    )?;
    z.texto(
        "META-INF/container.xml",
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles>\
         <rootfile full-path=\"libro/libro.opf\" media-type=\"application/oebps-package+xml\"/>\
         </rootfiles></container>\n",
    )?;
    let titulo = libro
        .titulo
        .as_deref()
        .map(una_linea)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Sin título".to_owned());
    let titulo = limpio(&titulo);
    let idioma = limpio(idioma_de(libro));

    let mut manifiesto = String::new();
    let mut imagenes: HashMap<u32, String> = HashMap::new();
    let mut portada = None;
    for n in las_que_salen(libro) {
        sigue(con)?;
        let Some(bytes) = (con.imagen)(n) else {
            continue;
        };
        let Some(tipo) = TipoImagen::de(&bytes) else {
            continue;
        };
        let ruta = format!("imagenes/i{:04}.{}", n + 1, tipo.extension());
        // Una foto ya está comprimida.
        let como = if tipo == TipoImagen::Svg {
            CompressionMethod::Deflated
        } else {
            CompressionMethod::Stored
        };
        z.poner(&format!("libro/{ruta}"), &bytes, como)?;
        let suya = libro.portada == Some(n);
        manifiesto.push_str(&format!(
            "<item id=\"i{n}\" href=\"{ruta}\" media-type=\"{}\"{}/>\n",
            tipo.mime(),
            if suya {
                " properties=\"cover-image\""
            } else {
                ""
            }
        ));
        if suya {
            portada = Some((n, ruta.clone()));
        }
        imagenes.insert(n, format!("src=\"../{ruta}\""));
    }

    let senalados = senalados(libro);
    let enlace = |e: &Enlace| match &e.destino {
        Destino::Dentro(s) if (s.capitulo as usize) < libro.capitulos.len() => {
            let nota = if e.nota { " epub:type=\"noteref\"" } else { "" };
            Some(format!("<a{nota} href=\"../{}\">", cita(*s)))
        }
        Destino::Dentro(_) | Destino::Articulo { .. } => None,
        Destino::Fuera(url) => {
            let vale = ["http://", "https://", "mailto:"];
            vale.iter()
                .any(|v| url.starts_with(v))
                .then(|| format!("<a href=\"{}\">", limpio(url)))
        }
    };
    let mut espina = String::new();
    if let Some((n, ruta)) = &portada
        && !ya_la_lleva(libro, *n)
    {
        let cuerpo = format!(
            "<div class=\"portada\" epub:type=\"cover\"><img src=\"../{ruta}\" alt=\"Portada\"/></div>\n"
        );
        z.texto(
            "libro/texto/portada.xhtml",
            &pagina(&titulo, &idioma, &cuerpo, "../estilo.css"),
        )?;
        manifiesto.push_str(
            "<item id=\"portada\" href=\"texto/portada.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
        );
        espina.push_str("<itemref idref=\"portada\"/>\n");
    }
    for (c, capitulo) in (0_u32..).zip(&libro.capitulos) {
        sigue(con)?;
        let mut escriba = Escriba::nuevo(Habla::Xhtml, &senalados, &imagenes, &enlace);
        let mut cuerpo = String::new();
        for (b, bloque) in (0_u32..).zip(&capitulo.bloques) {
            escriba.bloque(&mut cuerpo, c, b, bloque);
        }
        escriba.acabar_lista(&mut cuerpo);
        z.texto(
            &format!("libro/{}", parte(c)),
            &pagina(&titulo, &idioma, &cuerpo, "../estilo.css"),
        )?;
        manifiesto.push_str(&format!(
            "<item id=\"p{c}\" href=\"{}\" media-type=\"application/xhtml+xml\"/>\n",
            parte(c)
        ));
        espina.push_str(&format!("<itemref idref=\"p{c}\"/>\n"));
    }

    z.texto("libro/estilo.css", ESTILO)?;
    let puntos = puntos_de(libro, &titulo);
    z.texto("libro/indice.xhtml", &nav(libro, &puntos, &titulo, &idioma))?;
    let numero = numero_de(libro);
    z.texto("libro/indice.ncx", &ncx(&puntos, &titulo, &numero))?;
    z.texto(
        "libro/libro.opf",
        &opf(
            libro,
            &Ficha {
                titulo: &titulo,
                idioma: &idioma,
                numero: &numero,
                portada: portada.map(|(n, _)| n),
                ahora: con.ahora,
            },
            &manifiesto,
            &espina,
        ),
    )?;
    let hecho = z.0.finish().map_err(|_| Falla::Demasiado)?;
    Ok(hecho.into_inner())
}

fn idioma_de(libro: &Libro) -> &str {
    libro
        .idioma
        .as_deref()
        .map(str::trim)
        .filter(|i| {
            (2..=20).contains(&i.len()) && i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        .unwrap_or("und")
}

struct Ficha<'a> {
    titulo: &'a str,
    idioma: &'a str,
    numero: &'a str,
    portada: Option<u32>,
    ahora: i64,
}

fn opf(libro: &Libro, f: &Ficha<'_>, manifiesto: &str, espina: &str) -> String {
    let mut datos = format!(
        "<dc:identifier id=\"numero\">urn:uuid:{}</dc:identifier>\n<dc:title>{}</dc:title>\n\
         <dc:language>{}</dc:language>\n",
        f.numero, f.titulo, f.idioma
    );
    for a in &libro.autores {
        datos.push_str(&format!(
            "<dc:creator>{}</dc:creator>\n",
            limpio(&una_linea(a))
        ));
    }
    let sueltos = [
        ("publisher", &libro.editorial),
        ("date", &libro.fecha),
        ("description", &libro.resumen),
    ];
    for (como, dicho) in sueltos {
        if let Some(dicho) = dicho.as_deref().filter(|d| !d.trim().is_empty()) {
            datos.push_str(&format!(
                "<dc:{como}>{}</dc:{como}>\n",
                limpio(dicho.trim())
            ));
        }
    }
    let (año, mes, dia) = dia_de(f.ahora);
    let segundos = f.ahora.rem_euclid(86_400);
    datos.push_str(&format!(
        "<meta property=\"dcterms:modified\">{año:04}-{mes:02}-{dia:02}T{:02}:{:02}:{:02}Z</meta>\n",
        segundos / 3600,
        segundos / 60 % 60,
        segundos % 60
    ));
    if let Some(n) = f.portada {
        // Los lectores de antes la buscan aquí.
        datos.push_str(&format!("<meta name=\"cover\" content=\"i{n}\"/>\n"));
    }
    let sentido = if libro.al_reves {
        " page-progression-direction=\"rtl\""
    } else {
        ""
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"numero\" xml:lang=\"{}\">\n\
         <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n{datos}</metadata>\n<manifest>\n\
         <item id=\"nav\" href=\"indice.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n\
         <item id=\"ncx\" href=\"indice.ncx\" media-type=\"application/x-dtbncx+xml\"/>\n\
         <item id=\"css\" href=\"estilo.css\" media-type=\"text/css\"/>\n{manifiesto}</manifest>\n\
         <spine toc=\"ncx\"{sentido}>\n{espina}</spine>\n\
         <guide><reference type=\"text\" title=\"Principio\" href=\"{}\"/></guide>\n</package>\n",
        f.idioma,
        cita(libro.comienzo)
    )
}

/// El índice con el que se va: el suyo o, si no trae, una sola línea.
fn puntos_de(libro: &Libro, titulo: &str) -> Vec<Punto> {
    let suyos: Vec<Punto> = libro
        .indice
        .iter()
        .filter(|p| (p.sitio.capitulo as usize) < libro.capitulos.len())
        .cloned()
        .collect();
    if suyos.is_empty() {
        return vec![Punto {
            titulo: titulo.to_owned(),
            nivel: 0,
            sitio: Sitio::default(),
        }];
    }
    let mut va = 0;
    suyos
        .into_iter()
        .enumerate()
        .map(|(i, mut p)| {
            // De un nivel no se baja a otro sin pasar por el de en medio.
            p.nivel = if i == 0 { 0 } else { p.nivel.min(va + 1) };
            va = p.nivel;
            p.titulo = limpio(&una_linea(&p.titulo));
            p
        })
        .collect()
}

/// Monta un árbol con lo que abre y cierra cada línea y cada grupo.
fn arbol(
    puntos: &[Punto],
    grupo: (&str, &str),
    linea: impl Fn(usize, &Punto) -> String,
    cierra: &str,
) -> String {
    let mut sale = String::from(grupo.0);
    for (i, p) in puntos.iter().enumerate() {
        if i > 0 {
            let antes = puntos[i - 1].nivel;
            if p.nivel > antes {
                sale.push_str(grupo.0);
            } else {
                sale.push_str(cierra);
                for _ in p.nivel..antes {
                    sale.push_str(grupo.1);
                    sale.push_str(cierra);
                }
            }
        }
        sale.push_str(&linea(i, p));
    }
    let ultimo = puntos.last().map_or(0, |p| p.nivel);
    sale.push_str(cierra);
    for _ in 0..ultimo {
        sale.push_str(grupo.1);
        sale.push_str(cierra);
    }
    sale.push_str(grupo.1);
    sale
}

fn nav(libro: &Libro, puntos: &[Punto], titulo: &str, idioma: &str) -> String {
    let lista = arbol(
        puntos,
        ("<ol>\n", "</ol>\n"),
        |_, p| {
            let dicho = if p.titulo.is_empty() {
                "…"
            } else {
                &p.titulo
            };
            format!("<li><a href=\"{}\">{dicho}</a>", cita(p.sitio))
        },
        "</li>\n",
    );
    let cuerpo = format!(
        "<nav epub:type=\"toc\" id=\"toc\"><h1>{}</h1>\n{lista}</nav>\n\
         <nav epub:type=\"landmarks\" hidden=\"\"><ol><li><a epub:type=\"bodymatter\" href=\"{}\">{}</a></li></ol></nav>\n",
        t!("Índice"),
        cita(libro.comienzo),
        t!("Principio"),
    );
    pagina(titulo, idioma, &cuerpo, "estilo.css")
}

fn ncx(puntos: &[Punto], titulo: &str, numero: &str) -> String {
    let mapa = arbol(
        puntos,
        ("", ""),
        |i, p| {
            format!(
                "<navPoint id=\"n{i}\" playOrder=\"{}\"><navLabel><text>{}</text></navLabel><content src=\"{}\"/>\n",
                i + 1,
                p.titulo,
                cita(p.sitio)
            )
        },
        "</navPoint>\n",
    );
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\"><head>\
         <meta name=\"dtb:uid\" content=\"urn:uuid:{numero}\"/></head>\n\
         <docTitle><text>{titulo}</text></docTitle>\n<navMap>\n{mapa}</navMap></ncx>\n"
    )
}
