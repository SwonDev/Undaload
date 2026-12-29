//! De archivos hechos a mano, uno de cada formato: que se lean bien, y que rotos o mal intencionados no
//! tumben, cuelguen ni hinchen nada.

use std::io::{Cursor, Write as _};
use std::time::{Duration, Instant};

use super::*;

fn zip(archivos: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = ::zip::ZipWriter::new(Cursor::new(Vec::new()));
    let como = ::zip::write::SimpleFileOptions::default();
    for (nombre, datos) in archivos {
        z.start_file(*nombre, como).expect("empieza");
        z.write_all(datos).expect("escribe");
    }
    z.finish().expect("acaba").into_inner()
}

fn lee(b: &[u8], nombre: &str) -> Result<Lectura, Falla> {
    let sale = leer(&mut Cursor::new(b), nombre);
    // Lo que se lee bien, la ventana lo da por bueno.
    assert!(sale.as_ref().is_ok_and(Lectura::se_entiende) || sale.is_err());
    sale
}

fn libro(b: &[u8], nombre: &str) -> Libro {
    match lee(b, nombre) {
        Ok(Lectura::Libro(l)) => *l,
        otra => panic!("{nombre}: {otra:?}"),
    }
}

fn textos(l: &Libro) -> Vec<&str> {
    l.capitulos
        .iter()
        .flat_map(|c| &c.bloques)
        .filter_map(Bloque::texto)
        .collect()
}

fn parrafo(l: &Libro, s: Sitio) -> &Parrafo {
    match &l.capitulos[s.capitulo as usize].bloques[s.bloque as usize] {
        Bloque::Parrafo(p) => p,
        otro => panic!("{otro:?}"),
    }
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x40\0\0\0\x20\x08\x02\0\0\0";
const CONTENEDOR: &[u8] =
    b"<container><rootfiles><rootfile full-path=\"OEBPS/libro.opf\"/></rootfiles></container>";

fn opf(version: &str) -> String {
    format!(
        r#"<package version="{version}"><metadata><dc:title>El faro &amp; la mar</dc:title>
        <dc:creator>Ana Ría</dc:creator><dc:language>es</dc:language><meta name="cover" content="img"/>
        </metadata><manifest><item id="a" href="texto/uno.xhtml" media-type="application/xhtml+xml"/>
        <item id="b" href="texto/dos%20.xhtml" media-type="application/xhtml+xml"/>
        <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
        <item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
        <item id="css" href="e.css" media-type="text/css"/>
        <item id="img" href="img/p.png" media-type="image/png"/></manifest>
        <spine toc="ncx"><itemref idref="a"/><itemref idref="b"/><itemref idref="no"/></spine></package>"#
    )
}

const UNO: &str = r##"<html><head><title>no</title><style>p{display:none}</style></head><body>
    <h1 id="t">Capítulo   I</h1><p class="c">La <i>mar</i> en calma<a epub:type="noteref" href="dos%20.xhtml#n1">1</a>.
    </p><script>alert("<p>no</p>")</script><p>Ver <a href="../texto/dos%20.xhtml#fin">el final</a> o
    <a href="https://ejemplo.org/a?b=1">fuera</a> o <a href="javascript:alert(1)">esto</a>.</p>
    <img src="../img/p.png" alt="Un faro"/><table><tr><th>Día</th><th>Ola</th></tr><tr><td>1</td><td>2 m</td></tr></table>
    <ul><li>Uno<ol start="3"><li>Tres</li></ol></li></ul><p>a &lt; b&nbsp;&#8212; c &nada; <b>x</p></body></html>"##;
const DOS: &str = r#"<html><body><p id="fin">Fin.</p><aside epub:type="footnote" id="n1"><p>1. Una nota.</p></aside>
    <aside epub:type="footnote" id="n2"><p>2. Otra.</p></aside></body></html>"#;

fn epub_de(version: &str, mas: &[(&str, &[u8])]) -> Vec<u8> {
    let opf = opf(version);
    let nav = r#"<nav epub:type="toc"><ol><li><a href="texto/uno.xhtml">Uno</a><ol><li>
        <a href="texto/dos%20.xhtml#fin">Dos</a></li></ol></li></ol></nav>"#;
    let ncx = r#"<ncx><navMap><navPoint><navLabel><text>Uno</text></navLabel><content src="texto/uno.xhtml"/>
        <navPoint><navLabel><text>Dos</text></navLabel><content src="texto/dos%20.xhtml#fin"/></navPoint>
        </navPoint></navMap></ncx>"#;
    let mut archivos: Vec<(&str, &[u8])> = vec![
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", CONTENEDOR),
        ("OEBPS/libro.opf", opf.as_bytes()),
        ("OEBPS/texto/uno.xhtml", UNO.as_bytes()),
        ("OEBPS/texto/dos .xhtml", DOS.as_bytes()),
        ("OEBPS/toc.ncx", ncx.as_bytes()),
        ("OEBPS/e.css", b".c{text-align:center;font-weight:bold}"),
        ("OEBPS/img/p.png", PNG),
    ];
    if version == "3.0" {
        archivos.push(("OEBPS/nav.xhtml", nav.as_bytes()));
    }
    archivos.retain(|(nombre, _)| mas.iter().all(|(otro, _)| otro != nombre));
    archivos.extend_from_slice(mas);
    zip(&archivos)
}

#[test]
fn un_epub_se_lee_entero_con_sus_notas_y_sus_enlaces() {
    for (version, formato) in [("3.0", "EPUB 3"), ("2.0", "EPUB 2")] {
        let b = epub_de(version, &[]);
        let l = libro(&b, "x.epub");
        assert_eq!(l.formato, formato);
        assert_eq!(l.titulo.as_deref(), Some("El faro & la mar"));
        assert_eq!(
            (l.autores.as_slice(), l.idioma.as_deref()),
            (&["Ana Ría".to_owned()][..], Some("es"))
        );
        assert_eq!(l.capitulos.len(), 2);
        assert_eq!(l.reparos.len(), 1, "falta una pieza y se dice");
        let t = textos(&l);
        assert_eq!(t[0], "Capítulo I");
        assert_eq!(t[1], "La mar en calma1.");
        assert_eq!(t[2], "Ver el final o fuera o esto.");
        assert!(t.contains(&"a < b\u{a0}— c &nada; x"), "{t:?}");
        assert!(!t.iter().any(|t| t.contains("alert")));

        let p = parrafo(
            &l,
            Sitio {
                bloque: 1,
                ..Sitio::default()
            },
        );
        assert_eq!(p.alinea, Alinea::Centro);
        assert!(p.sin_sangria);
        assert!(
            p.tramos
                .iter()
                .any(|t| t.estilo == estilo::CURSIVA | estilo::NEGRITA)
        );
        let nota = &p.enlaces[0];
        let Destino::Dentro(sitio) = nota.destino else {
            panic!()
        };
        assert!(nota.nota);
        let suya = l.nota(sitio);
        assert_eq!(suya.len(), 1);
        assert_eq!(suya[0].texto(), Some("1. Una nota."));

        let p = parrafo(
            &l,
            Sitio {
                bloque: 2,
                ..Sitio::default()
            },
        );
        // El de «javascript:» desaparece; el de dentro y el de fuera, no.
        assert_eq!(p.enlaces.len(), 2);
        assert_eq!(
            p.enlaces[0].destino,
            Destino::Dentro(Sitio {
                capitulo: 1,
                ..Sitio::default()
            })
        );
        assert_eq!(
            p.enlaces[1].destino,
            Destino::Fuera("https://ejemplo.org/a?b=1".into())
        );

        assert_eq!(l.indice.len(), 2);
        assert_eq!((l.indice[1].titulo.as_str(), l.indice[1].nivel), ("Dos", 1));
        assert_eq!(l.portada, Some(0));
        assert_eq!(l.recursos[0].medida, Some((64, 32)));
        assert_eq!(recurso(&mut Cursor::new(&b), &l, 0).expect("imagen"), PNG);
        assert!(recurso(&mut Cursor::new(&b), &l, 9).is_err());
        let tabla = l.capitulos[0].bloques.iter().find_map(|b| match b {
            Bloque::Tabla(f) => Some(f),
            _ => None,
        });
        let tabla = tabla.expect("tabla");
        assert!(tabla[0][0].cabecera && tabla[1][1].texto == "2 m");
        let listas: Vec<_> = l.capitulos[0]
            .bloques
            .iter()
            .filter_map(|b| match b {
                Bloque::Parrafo(p) => p.marca.as_deref().map(|m| (m, p.texto.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(listas, [("•", "Uno"), ("3.", "Tres")]);
    }
}

#[test]
fn se_empieza_por_el_libro_y_no_por_su_licencia() {
    let licencia = r#"<html><body><h2>The Project Gutenberg eBook of El faro</h2><p>This ebook is for the use of
        anyone.</p><span>*** START OF THE PROJECT GUTENBERG EBOOK EL FARO ***</span><h1>El faro</h1>
        <p>En un lugar.</p></body></html>"#;
    let de_gutenberg = epub_de("3.0", &[("OEBPS/texto/uno.xhtml", licencia.as_bytes())]);
    let l = libro(&de_gutenberg, "x.epub");
    let comienzo = l.comienzo;
    assert_eq!(parrafo(&l, comienzo).texto, "El faro");
    assert!(parrafo(&l, comienzo).salto, "y empieza página");
    assert!(comienzo.bloque > 0, "la licencia sigue estando delante");

    // Lo que el libro dice de sí mismo: en un EPUB 3, su «bodymatter»; en un EPUB 2, su guía.
    let nav = r#"<nav epub:type="landmarks"><ol><li><a epub:type="cover" href="texto/uno.xhtml">Portada</a></li>
        <li><a epub:type="bodymatter" href="texto/uno.xhtml#t">Texto</a></li></ol></nav>"#;
    let uno = r#"<html><body><p>Portada</p><p>Aviso legal</p><h1 id="t">Capítulo I</h1><p>Texto.</p></body></html>"#;
    let b = epub_de(
        "3.0",
        &[
            ("OEBPS/nav.xhtml", nav.as_bytes()),
            ("OEBPS/texto/uno.xhtml", uno.as_bytes()),
        ],
    );
    let l = libro(&b, "x.epub");
    assert_eq!(parrafo(&l, l.comienzo).texto, "Capítulo I");
    let guia = |cita: &str| {
        let suyo = opf("2.0").replace(
            "</package>",
            &format!(r#"<guide><reference type="text" href="{cita}"/></guide></package>"#),
        );
        let b = epub_de(
            "2.0",
            &[
                ("OEBPS/libro.opf", suyo.as_bytes()),
                ("OEBPS/texto/uno.xhtml", uno.as_bytes()),
            ],
        );
        libro(&b, "x.epub").comienzo
    };
    assert_eq!(guia("texto/uno.xhtml#t").bloque, 2);
    // Una que señala casi al final no se cree.
    assert_eq!(guia("texto/dos%20.xhtml#fin"), Sitio::default());

    let plano = "The Project Gutenberg eBook\n\n*** START OF THIS PROJECT GUTENBERG EBOOK EL FARO ***\n\n\
                 CAPÍTULO I\n\nEn un lugar de la costa.\n\nY nada más.";
    if let Lectura::Libro(l) = lee(plano.as_bytes(), "x.txt").expect("se lee") {
        assert!(parrafo(&l, l.comienzo).texto.starts_with("CAPÍTULO I"));
    }
}

/// De las pruebas del W3C: lo que no es para leer lleva detrás qué poner en su lugar, y un DOCTYPE puede traer dentro sus
/// propias declaraciones.
#[test]
fn lo_que_no_se_sabe_leer_deja_paso_a_su_relevo() {
    let opf = r#"<package version="3.0"><metadata><dc:title>El faro</dc:title></metadata><manifest>
        <item id="datos" href="datos.json" media-type="application/json" fallback="otra"/>
        <item id="otra" href="otra.xml" media-type="application/xml" fallback="uno"/>
        <item id="uno" href="uno.xhtml" media-type="application/xhtml+xml"/>
        <item id="vuelta" href="vuelta.json" media-type="application/json" fallback="vuelta"/></manifest>
        <spine><itemref idref="datos"/><itemref idref="vuelta"/></spine></package>"#;
    let uno = "<!DOCTYPE html [ <!ENTITY a \"b\"> <!ENTITY xxe SYSTEM \"foo.xhtml\"> ] >\n<html><body><p>Bien</p></body></html>";
    let b = zip(&[
        ("mimetype", b"application/epub+zip"),
        ("META-INF/container.xml", CONTENEDOR),
        ("OEBPS/libro.opf", opf.as_bytes()),
        ("OEBPS/datos.json", b"{\"p\": \"mal\"}"),
        ("OEBPS/otra.xml", b"<mal>mal</mal>"),
        ("OEBPS/uno.xhtml", uno.as_bytes()),
        ("OEBPS/vuelta.json", b"sin relevo"),
    ]);
    // Sin nada que poner en su lugar, mejor verlo tal cual que no verlo.
    assert_eq!(textos(&libro(&b, "x.epub")), ["Bien", "sin relevo"]);
}

#[test]
fn los_de_calibre_se_leen_con_sus_datos_y_sus_imagenes() {
    let datos = "<package><metadata><dc:title>El faro</dc:title><dc:creator>Ana Ría</dc:creator></metadata></package>";
    let pagina = "<html><head><link href=\"style.css\"/></head><body><h1>Uno</h1><p class=\"c\">Hola</p>\
                  <p><img src=\"images/a.png\"/></p></body></html>";
    let b = zip(&[
        ("index.html", pagina.as_bytes()),
        ("style.css", b".c{text-align:center}"),
        ("images/a.png", PNG),
        ("metadata.opf", datos.as_bytes()),
    ]);
    let l = libro(&b, "x.htmlz");
    assert_eq!(
        (l.titulo.as_deref(), l.formato.as_str()),
        (Some("El faro"), "HTMLZ")
    );
    assert_eq!(textos(&l), ["Uno", "Hola"]);
    assert_eq!(
        recurso(&mut Cursor::new(&b), &l, 0).expect("la imagen"),
        PNG
    );
    let prosa = "En un lugar de la costa.\n\nY nada más.\n\nFin de la historia.";
    let b = zip(&[
        ("index.txt", prosa.as_bytes()),
        ("metadata.opf", datos.as_bytes()),
    ]);
    assert!(lee(&b, "x.txtz").is_ok());
}

/// Los de fuera, si están: `UNDALOAD_MUESTRAS` es la carpeta de las del proyecto EPUB 3 y las de FFmpeg.
#[test]
#[ignore = "pide muestras bajadas"]
fn las_muestras_de_fuera_se_leen() {
    let en = std::path::PathBuf::from(std::env::var("UNDALOAD_MUESTRAS").expect("la carpeta"));
    let de = |n: &str| std::fs::read(en.join(n)).expect(n);
    let l = libro(&de("math.epub"), "math.epub");
    let todo = textos(&l).join("\n");
    for trozo in ["1 ≤ i ≤ m", "√"] {
        assert!(todo.contains(trozo), "{trozo}");
    }
    for nombre in ["mo.epub", "acc.epub"] {
        assert!(!textos(&libro(&de(nombre), nombre)).is_empty(), "{nombre}");
    }
    let subs = |n: &str| match lee(&de(&format!("s/{n}")), n) {
        Ok(Lectura::Subtitulos(s)) => s,
        otra => panic!("{n}: {otra:?}"),
    };
    let s = subs("SAMI_capability_tester.smi");
    assert_eq!(s.frases[0].de, 10);
    assert_eq!(s.frases[0].a, 8800);
    assert!(
        s.frases[0]
            .texto
            .starts_with("Let the word go forth, from this time")
    );
    for (n, menos) in [
        ("SAMI_multilang_tweak_tester.smi", 20),
        ("SAMI_Demo.smi", 3),
        ("sample-sami.smi", 5),
        ("bora_1.smi", 10),
        ("ILoveStar2.smi", 5),
        ("sami-table.smi", 1),
        ("SubViewer_capability_tester.sub", 3),
        ("MicroDVD_capability_tester.sub", 2),
    ] {
        let s = subs(n);
        assert!(s.frases.len() >= menos, "{n}: {}", s.frases.len());
        assert!(
            s.frases
                .iter()
                .all(|f| f.de < f.a && !f.texto.contains('<')),
            "{n}: {s:?}"
        );
    }
}

#[test]
fn con_drm_se_dice_y_la_letra_ofuscada_no_lo_es() {
    let cifrado = |como: &str| {
        format!(
            "<encryption><enc:EncryptedData><enc:EncryptionMethod Algorithm=\"{como}\"/>\
             <ds:KeyInfo/></enc:EncryptedData></encryption>"
        )
    };
    let letra = cifrado("http://www.idpf.org/2008/embedding");
    let b = epub_de("3.0", &[("META-INF/encryption.xml", letra.as_bytes())]);
    assert!(lee(&b, "x.epub").is_ok());
    let texto = cifrado("http://www.w3.org/2001/04/xmlenc#aes256-cbc");
    let b = epub_de("3.0", &[("META-INF/encryption.xml", texto.as_bytes())]);
    assert_eq!(lee(&b, "x.epub"), Err(Falla::ConDrm));
    let b = epub_de("3.0", &[("META-INF/sinf.xml", b"<x/>")]);
    assert_eq!(lee(&b, "x.epub"), Err(Falla::ConDrm));
    let mut mobi = mobi_de(b"<p>Hola</p>", 0);
    let cabecera = u32::from_be_bytes(mobi[78..82].try_into().expect("cuatro")) as usize;
    mobi[cabecera + 13] = 2;
    assert_eq!(lee(&mobi, "x.azw"), Err(Falla::ConDrm));
    assert_eq!(lee(b"\xeaDRMION\xee\0\0\0\0", "x.kfx"), Err(Falla::ConDrm));
}

/// Un MOBI antiguo mínimo, con el texto sin comprimir y una imagen.
fn mobi_de(texto: &[u8], version: u32) -> Vec<u8> {
    const LARGO: usize = 248;
    let mut uno = vec![0_u8; 16 + LARGO];
    uno[1] = 1;
    uno[9] = 1;
    uno[16..20].copy_from_slice(b"MOBI");
    let mut pon = |i: usize, n: u32| uno[i..i + 4].copy_from_slice(&n.to_be_bytes());
    pon(20, LARGO as u32);
    pon(28, 65001);
    pon(36, if version == 0 { 6 } else { version });
    pon(84, 16 + LARGO as u32);
    pon(88, 4);
    pon(92, 10);
    pon(108, 2);
    for i in [112, 192, 244, 248, 252] {
        pon(i, u32::MAX);
    }
    uno.extend_from_slice(b"Faro");
    let trozos = [uno.as_slice(), texto, PNG];
    let mut b = vec![0_u8; 78];
    b[60..68].copy_from_slice(b"BOOKMOBI");
    b[77] = trozos.len() as u8;
    let mut desde = 78 + trozos.len() * 8;
    for t in trozos {
        b.extend_from_slice(&(desde as u32).to_be_bytes());
        b.extend_from_slice(&[0; 4]);
        desde += t.len();
    }
    for t in trozos {
        b.extend_from_slice(t);
    }
    b
}

#[test]
fn un_mobi_antiguo_va_por_bytes() {
    let texto = "<html><body><p>Índice: <a filepos=0000000095>uno</a></p><mbp:pagebreak/>\
                 <h1>Uno</h1><p>La <i>mar</i><img recindex=\"00001\"></p></body></html>";
    let hasta = texto.find("<h1>").expect("está");
    let texto = texto.replace("0000000095", &format!("{hasta:010}"));
    let b = mobi_de(texto.as_bytes(), 0);
    let l = libro(&b, "x.mobi");
    assert_eq!(
        (l.formato.as_str(), l.titulo.as_deref(), l.idioma.as_deref()),
        ("MOBI", Some("Faro"), Some("es"))
    );
    assert_eq!(l.capitulos.len(), 2);
    let p = parrafo(&l, Sitio::default());
    assert_eq!(
        p.enlaces[0].destino,
        Destino::Dentro(Sitio {
            capitulo: 1,
            ..Sitio::default()
        })
    );
    assert_eq!(textos(&l), ["Índice: uno", "Uno", "La mar"]);
    assert_eq!(l.recursos.len(), 1);
    assert_eq!(recurso(&mut Cursor::new(&b), &l, 0).expect("imagen"), PNG);
}

const FB2: &str = r##"<?xml version="1.0" encoding="utf-8"?><FictionBook><description><title-info>
    <author><first-name>Ana</first-name><last-name>Ría</last-name></author><book-title>El faro</book-title>
    <annotation><p>De un <emphasis>faro</emphasis>.</p></annotation><coverpage><image l:href="#p.png"/></coverpage>
    <lang>es</lang></title-info></description><body><section><title><p>Uno</p><p>La mar</p></title>
    <p>Hola<a l:href="#n1" type="note">[1]</a>, <strong>mar</strong>.</p><poem><stanza><v>Verso uno</v><v>verso dos</v></stanza></poem>
    <image l:href="#p.png"/></section><section><title><p>Dos</p></title><p>Fin.</p></section></body>
    <body name="notes"><section id="n1"><title><p>1</p></title><p>La nota.</p></section></body>
    <binary id="p.png" content-type="image/png">iVBORw0KGgoAAAANSUhEUgAA
    AEAAAAAgCAIAAAA=</binary></FictionBook>"##;

#[test]
fn un_fb2_se_lee_suelto_y_en_su_zip() {
    let en_zip = zip(&[("faro.fb2", FB2.as_bytes())]);
    for (b, nombre) in [(FB2.as_bytes(), "x.fb2"), (en_zip.as_slice(), "x.fb2.zip")] {
        let l = libro(b, nombre);
        assert_eq!(
            (l.titulo.as_deref(), l.autores[0].as_str()),
            (Some("El faro"), "Ana Ría")
        );
        assert_eq!(l.resumen.as_deref(), Some("De un faro."));
        assert_eq!(l.capitulos.len(), 3);
        assert_eq!(
            textos(&l)[..3],
            ["Uno\nLa mar", "Hola[1], mar.", "Verso uno\nverso dos"]
        );
        let e = &parrafo(
            &l,
            Sitio {
                bloque: 1,
                ..Sitio::default()
            },
        )
        .enlaces[0];
        let Destino::Dentro(sitio) = e.destino else {
            panic!()
        };
        assert!(e.nota);
        assert!(l.nota(sitio).iter().any(|b| b.texto() == Some("La nota.")));
        assert_eq!((l.portada, l.recursos[0].medida), (Some(0), Some((64, 32))));
        assert_eq!(recurso(&mut Cursor::new(b), &l, 0).expect("imagen"), PNG);
        assert_eq!(l.indice[0].titulo, "Uno La mar");
    }
}

#[test]
fn markdown_sale_con_su_forma() {
    let l = libro(
        "---\ntitle: \"Faros\"\n---\n# Faros\n\nLa **mar** en `calma`[^1], [ir](#la-costa) y <b>ya</b>.\n\n\
         - [x] hecho\n- [ ] por hacer\n  1. dentro\n\n> cita\n\n```rust\nfn  a() {}\n\n  b\n```\n\n\
         | a | b |\n|---|---|\n| 1 | 2 |\n\n## La costa\n\n![un faro](x.png)\n\n[^1]: Una nota.\n"
            .as_bytes(),
        "x.md",
    );
    assert_eq!(l.titulo.as_deref(), Some("Faros"));
    let clases: Vec<(Clase, &str, Option<&str>)> = l.capitulos[0]
        .bloques
        .iter()
        .filter_map(|b| match b {
            Bloque::Parrafo(p) => Some((p.clase, p.texto.as_str(), p.marca.as_deref())),
            _ => None,
        })
        .collect();
    assert_eq!(clases[0], (Clase::Titulo(1), "Faros", None));
    assert_eq!(clases[1].1, "La mar en calma1, ir y ya.");
    assert_eq!(clases[2], (Clase::Punto(0), "hecho", Some("☑")));
    assert_eq!(clases[4], (Clase::Punto(1), "dentro", Some("1.")));
    assert_eq!(clases[5], (Clase::Cita, "cita", None));
    assert_eq!(clases[6], (Clase::Tal, "fn  a() {}\n\n  b", Some("rust")));
    assert!(clases.contains(&(Clase::Nota, "Una nota.", Some("1."))));
    assert!(clases.iter().any(|c| c.1 == "[imagen: un faro]"));
    let p = parrafo(
        &l,
        Sitio {
            bloque: 1,
            ..Sitio::default()
        },
    );
    assert!(p.enlaces[0].nota && !p.enlaces[1].nota);
    let Destino::Dentro(s) = p.enlaces[1].destino else {
        panic!()
    };
    assert_eq!(parrafo(&l, s).texto, "La costa");
    assert_eq!(l.indice.len(), 2);
}

#[test]
fn un_rtf_sale_con_sus_letras_y_sin_sus_tripas() {
    let l = libro(
        b"{\\rtf1\\ansi\\ansicpg1252{\\fonttbl{\\f0 Arial;}}{\\info{\\title El faro}{\\author Ana}}\
          {\\*\\generator Uno;}\\pard\\qc La {\\b mar} en ca\\'f1a\\par\\pard \\u8212?raya \\u-10180?\\u-8433?\\par\
          {\\pict\\pngblip 89504e470d0a1a0a0000000d49484452000000400000002008020000 00}\\par\
          \\trowd\\pard\\intbl a\\cell b\\cell\\row\\pard fin\\par}",
        "x.rtf",
    );
    assert_eq!(
        (l.titulo.as_deref(), l.autores[0].as_str()),
        (Some("El faro"), "Ana")
    );
    assert_eq!(textos(&l), ["La mar en caña", "—raya 🌏", "fin"]);
    let p = parrafo(&l, Sitio::default());
    assert_eq!(p.alinea, Alinea::Centro);
    assert_eq!(
        p.tramos,
        [Tramo {
            de: 3,
            a: 6,
            estilo: estilo::NEGRITA
        }]
    );
    assert_eq!(l.recursos.len(), 1);
    assert!(
        l.capitulos[0]
            .bloques
            .iter()
            .any(|b| matches!(b, Bloque::Tabla(f) if f[0].len() == 2))
    );
}

/// Lo de la fila de abajo se corría a la izquierda, y quedaba bajo la cabecera de otra columna.
#[test]
fn una_casilla_de_varias_filas_deja_su_hueco_debajo() {
    let de = |que: &str| -> Vec<Vec<(String, u16)>> {
        let l = libro(
            &epub_de("3.0", &[("OEBPS/texto/uno.xhtml", que.as_bytes())]),
            "a.epub",
        );
        let tabla = l.capitulos[0].bloques.iter().find_map(|b| match b {
            Bloque::Tabla(f) => Some(f),
            _ => None,
        });
        let filas = tabla.expect("tabla").iter();
        filas
            .map(|f| f.iter().map(|c| (c.texto.clone(), c.ancho)).collect())
            .collect()
    };
    let una = |t: &str, ancho| (t.to_owned(), ancho);
    assert_eq!(
        de(
            "<table><tr><th rowspan='2'>Puerto</th><th colspan='2'>Mareas</th></tr>\
            <tr><th>Alta</th><th>Baja</th></tr>\
            <tr><td>Ribadeo</td><td>4,1</td><td>0,6</td></tr></table>"
        ),
        [
            vec![una("Puerto", 1), una("Mareas", 2)],
            vec![una("", 1), una("Alta", 1), una("Baja", 1)],
            vec![una("Ribadeo", 1), una("4,1", 1), una("0,6", 1)],
        ]
    );
    // En medio, dos seguidas, y una que llega hasta el final.
    assert_eq!(
        de(
            "<table><tr><td>a</td><td rowspan='2'>b</td><td rowspan='0' colspan='2'>c</td><td>d</td></tr>\
            <tr><td>e</td><td>f</td></tr><tr><td>g</td><td>h</td><td>i</td></tr></table>"
        ),
        [
            vec![una("a", 1), una("b", 1), una("c", 2), una("d", 1)],
            vec![una("e", 1), una("", 1), una("", 2), una("f", 1)],
            vec![una("g", 1), una("h", 1), una("", 2), una("i", 1)],
        ]
    );
}

/// De una página dibujada solo quedaban sus letras; de un vídeo, nada.
#[test]
fn un_dibujo_de_la_pagina_se_ve_y_de_un_video_se_dice_que_esta() {
    let b = epub_de(
        "3.0",
        &[(
            "OEBPS/texto/uno.xhtml",
            "<svg viewBox='0 0 600 800'><title>El faro</title><rect width='9' height='9'/>\
             <svg><path d='M0 0'/></svg></svg><p>Un <svg viewBox='0 0 90 90'><text>x</text></svg></p>\
             <svg viewBox='0 0 20 20'><text>icono</text></svg>\
             <video src='v.mp4'><p>Sube la marea.</p></video><audio src='a.mp3' title='Olas'/>"
                .as_bytes(),
        )],
    );
    let l = libro(&b, "a.epub");
    let Bloque::Imagen {
        recurso: cual,
        descripcion,
    } = &l.capitulos[0].bloques[0]
    else {
        panic!("{:?}", l.capitulos[0].bloques);
    };
    assert_eq!(descripcion, "El faro");
    assert_eq!(l.recursos[*cual as usize].medida, Some((600, 800)));
    let dibujo = recurso(&mut Cursor::new(&b), &l, *cual).expect("dibujo");
    let dibujo = String::from_utf8(dibujo).expect("texto");
    assert!(dibujo.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));
    assert!(dibujo.ends_with("</svg></svg>"), "{dibujo}");
    // Uno en medio de una frase, o un icono, se quedan como estaban.
    let dicen: Vec<&str> = l.capitulos[0]
        .bloques
        .iter()
        .filter_map(Bloque::texto)
        .collect();
    assert_eq!(dicen[..3], ["Un x", "icono", "Sube la marea."]);
    assert!(dicen[3].ends_with(": Olas"), "{dicen:?}");
}

/// Lo que viene en el archivo se pone en su sitio, con su foto y sus subtítulos, y no se lee lo de quien no puede verlo.
#[test]
fn un_video_y_un_sonido_del_libro_van_en_su_sitio() {
    let suyo = opf("3.0").replace(
        "</manifest>",
        "<item id='v' href='medios/faro.mp4' media-type='video/mp4'/>\
         <item id='s' href='medios/faro.vtt' media-type='text/vtt'/>\
         <item id='olas' href='medios/olas%201.mp3' media-type='audio/mpeg'/></manifest>",
    );
    let pagina = "<p>Antes.</p><video poster='../img/p.png' title='El faro'>\
        <source src='../medios/no.webm'/><source src='../medios/faro.mp4'/>\
        <track src='../medios/faro.vtt' srclang='es'/><p>No se ve.</p></video>\
        <p>En medio.</p><audio src='../medios/olas%201.mp3'/><p>Después.</p>\
        <video src='https://ejemplo.org/a.mp4'></video>";
    let b = epub_de(
        "3.0",
        &[
            ("OEBPS/libro.opf", suyo.as_bytes()),
            ("OEBPS/texto/uno.xhtml", pagina.as_bytes()),
            ("OEBPS/medios/faro.mp4", b"v"),
            ("OEBPS/medios/faro.vtt", b"WEBVTT"),
            ("OEBPS/medios/olas 1.mp3", b"a"),
        ],
    );
    let l = libro(&b, "a.epub");
    let bloques = &l.capitulos[0].bloques;
    let medios: Vec<&Medio> = bloques
        .iter()
        .filter_map(|b| match b {
            Bloque::Medio(m) => Some(&**m),
            _ => None,
        })
        .collect();
    let nombre = |n: u32| l.recursos[n as usize].nombre.as_str();
    let [faro, olas] = medios[..] else {
        panic!("{bloques:?}");
    };
    assert!(faro.video && !olas.video);
    assert_eq!(nombre(faro.recurso), "OEBPS/medios/faro.mp4");
    assert_eq!(nombre(olas.recurso), "OEBPS/medios/olas 1.mp3");
    assert_eq!((faro.nombre.as_str(), faro.foto), ("El faro", l.portada));
    assert_eq!(faro.subtitulos.len(), 1);
    assert_eq!(nombre(faro.subtitulos[0].0), "OEBPS/medios/faro.vtt");
    assert_eq!(faro.subtitulos[0].1, "es");
    let dicen: Vec<&str> = bloques.iter().filter_map(Bloque::texto).collect();
    assert_eq!(dicen[..3], ["Antes.", "En medio.", "Después."]);
    assert_eq!(
        dicen.len(),
        4,
        "del que está en una web se dice que no viene"
    );
    assert!(Lectura::Libro(Box::new(l)).se_entiende());
}

fn docx() -> Vec<u8> {
    zip(&[
        ("[Content_Types].xml", b"<Types/>"),
        ("docProps/core.xml", "<cp:coreProperties><dc:title>Informe</dc:title><dc:creator>Ana</dc:creator></cp:coreProperties>".as_bytes()),
        ("word/styles.xml", b"<w:styles><w:style w:styleId=\"T1\"><w:name w:val=\"heading 1\"/></w:style></w:styles>"),
        ("word/numbering.xml", b"<w:numbering><w:abstractNum w:abstractNumId=\"0\"><w:lvl w:ilvl=\"0\"><w:numFmt w:val=\"decimal\"/></w:lvl></w:abstractNum><w:num w:numId=\"5\"><w:abstractNumId w:val=\"0\"/></w:num></w:numbering>"),
        ("word/_rels/document.xml.rels", b"<Relationships><Relationship Id=\"r1\" Target=\"media/p.png\"/><Relationship Id=\"r2\" Target=\"https://ejemplo.org\" TargetMode=\"External\"/></Relationships>"),
        ("word/media/p.png", PNG),
        ("word/footnotes.xml", "<w:footnotes><w:footnote w:type=\"separator\" w:id=\"0\"><w:p/></w:footnote><w:footnote w:id=\"2\"><w:p><w:r><w:t>La nota.</w:t></w:r></w:p></w:footnote></w:footnotes>".as_bytes()),
        ("word/document.xml", "<w:document><w:body><w:p><w:pPr><w:pStyle w:val=\"T1\"/></w:pPr><w:r><w:t>Título</w:t></w:r></w:p>\
          <w:p><w:pPr><w:jc w:val=\"center\"/><w:rPr><w:b/></w:rPr></w:pPr><w:r><w:t xml:space=\"preserve\">La </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>mar</w:t></w:r>\
          <w:r><w:footnoteReference w:id=\"2\"/></w:r><w:hyperlink r:id=\"r2\"><w:r><w:t> web</w:t></w:r></w:hyperlink><w:del><w:r><w:delText>borrado</w:delText></w:r></w:del></w:p>\
          <w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"5\"/></w:numPr></w:pPr><w:r><w:t>uno</w:t></w:r></w:p>\
          <w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"5\"/></w:numPr></w:pPr><w:r><w:t>dos</w:t></w:r></w:p>\
          <w:p><w:r><w:drawing><a:blip r:embed=\"r1\"/></w:drawing></w:r></w:p>\
          <w:tbl><w:tr><w:tc><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>".as_bytes()),
    ])
}

#[test]
fn un_word_se_lee_con_sus_titulos_listas_y_notas() {
    let b = docx();
    let l = libro(&b, "x.docx");
    assert_eq!(
        (l.titulo.as_deref(), l.formato.as_str()),
        (Some("Informe"), "Word")
    );
    assert_eq!(
        textos(&l),
        ["Título", "La mar2 web", "uno", "dos", "La nota."]
    );
    let p = parrafo(
        &l,
        Sitio {
            bloque: 1,
            ..Sitio::default()
        },
    );
    assert_eq!(p.alinea, Alinea::Centro);
    assert!(p.enlaces[0].nota);
    assert_eq!(
        p.enlaces[1].destino,
        Destino::Fuera("https://ejemplo.org".into())
    );
    assert_eq!(
        p.tramos[0],
        Tramo {
            de: 3,
            a: 6,
            estilo: estilo::CURSIVA
        }
    );
    assert_eq!(
        parrafo(
            &l,
            Sitio {
                bloque: 3,
                ..Sitio::default()
            }
        )
        .marca
        .as_deref(),
        Some("2.")
    );
    assert_eq!((l.recursos.len(), l.indice.len()), (1, 1));
    assert_eq!(recurso(&mut Cursor::new(&b), &l, 0).expect("imagen"), PNG);
}

fn xlsx() -> Vec<u8> {
    zip(&[
        ("xl/workbook.xml", "<workbook><sheets><sheet name=\"Olas\" r:id=\"r1\"/></sheets></workbook>".as_bytes()),
        ("xl/_rels/workbook.xml.rels", b"<Relationships><Relationship Id=\"r1\" Target=\"worksheets/s1.xml\"/></Relationships>"),
        ("xl/sharedStrings.xml", "<sst><si><t>Día</t></si><si><r><t>Al</t></r><r><t>tura</t></r></si></sst>".as_bytes()),
        ("xl/styles.xml", b"<styleSheet><numFmts><numFmt numFmtId=\"170\" formatCode=\"dd/mm/yyyy\"/></numFmts><cellXfs><xf numFmtId=\"0\"/><xf numFmtId=\"170\"/></cellXfs></styleSheet>"),
        ("xl/worksheets/s1.xml", b"<worksheet><sheetData><row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"C1\" t=\"s\"><v>1</v></c></row>\
          <row r=\"2\"><c r=\"A2\" s=\"1\"><v>46379</v></c><c r=\"C2\"><v>0.30000000000000004</v></c></row>\
          <row r=\"4\"><c r=\"A4\" t=\"b\"><v>1</v></c><c r=\"B4\" t=\"inlineStr\"><is><t>x</t></is></c></row></sheetData></worksheet>"),
    ])
}

#[test]
fn un_excel_son_sus_hojas() {
    let Ok(Lectura::Hojas(h)) = lee(&xlsx(), "x.xlsx") else {
        panic!()
    };
    assert_eq!(
        (h.len(), h[0].nombre.as_str(), h[0].tabla.columnas),
        (1, "Olas", 3)
    );
    let t = &h[0].tabla;
    let filas: Vec<&Vec<String>> = (!t.cabecera.is_empty())
        .then_some(&t.cabecera)
        .into_iter()
        .chain(&t.filas)
        .collect();
    assert_eq!(filas[0], &["Día", "", "Altura"]);
    assert_eq!(filas[1], &["2026-12-23", "", "0.3"]);
    assert!(filas[2].is_empty());
    assert_eq!(filas[3], &["Verdadero", "x"]);
}

/// Con su resultado se ve el resultado. Sin él, la cuenta: en blanco parecería que no hay nada.
#[test]
fn una_formula_sin_su_resultado_se_ensena() {
    let xlsx = zip(&[
        ("xl/workbook.xml", b"<workbook><sheets><sheet name=\"H\" r:id=\"r1\"/></sheets></workbook>"),
        ("xl/_rels/workbook.xml.rels", b"<Relationships><Relationship Id=\"r1\" Target=\"worksheets/s1.xml\"/></Relationships>"),
        ("xl/worksheets/s1.xml", b"<worksheet><sheetData><row r=\"1\"><c r=\"A1\"><f>1+1</f><v>2</v></c><c r=\"B1\"><f>IF(A1&gt;1,&quot;s&quot;,A1)</f></c>\
          <c r=\"C1\"><f/></c><c r=\"D1\"><v>7</v></c></row></sheetData></worksheet>"),
    ]);
    let ods = zip(&[
        ("mimetype", b"application/vnd.oasis.opendocument.spreadsheet"),
        ("content.xml", b"<office:document-content><office:body><office:spreadsheet><table:table table:name=\"H\"><table:table-row>\
          <table:table-cell table:formula=\"of:=1+1\"><text:p>2</text:p></table:table-cell>\
          <table:table-cell table:formula=\"of:=SUM([.A1:.C1])+[Hoja2.B3]\"/><table:table-cell/>\
          <table:table-cell><text:p>7</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"),
    ]);
    for (b, nombre, cuenta) in [
        (xlsx, "x.xlsx", "=IF(A1>1,\"s\",A1)"),
        (ods, "x.ods", "=SUM(A1:C1)+Hoja2.B3"),
    ] {
        let Ok(Lectura::Hojas(h)) = lee(&b, nombre) else {
            panic!("{nombre}")
        };
        let t = &h[0].tabla;
        let filas: Vec<_> = t
            .filas
            .iter()
            .chain([&t.cabecera])
            .filter(|f| !f.is_empty())
            .collect();
        assert_eq!(filas, [&["2", cuenta, "", "7"]], "{nombre}");
    }
}

#[test]
fn una_presentacion_va_por_diapositivas() {
    let b = zip(&[
        ("ppt/presentation.xml", b"<p:presentation><p:sldIdLst><p:sldId id=\"256\" r:id=\"r2\"/><p:sldId id=\"257\" r:id=\"r1\"/></p:sldIdLst></p:presentation>"),
        ("ppt/_rels/presentation.xml.rels", b"<Relationships><Relationship Id=\"r1\" Target=\"slides/s1.xml\"/><Relationship Id=\"r2\" Target=\"slides/s2.xml\"/></Relationships>"),
        ("ppt/slides/s1.xml", b"<p:sld><p:sp><p:txBody><a:p><a:r><a:t>Segunda</a:t></a:r></a:p></p:txBody></p:sp></p:sld>"),
        ("ppt/slides/s2.xml", b"<p:sld><p:sp><p:nvPr><p:ph type=\"title\"/></p:nvPr><p:txBody><a:p><a:r><a:t>Primera</a:t></a:r></a:p></p:txBody></p:sp></p:sld>"),
    ]);
    let l = libro(&b, "x.pptx");
    assert_eq!(textos(&l), ["Primera", "Segunda"]);
    assert_eq!(l.indice[0].titulo, "1. Primera");
    assert_eq!(l.indice[1].titulo, "Diapositiva 2");
}

#[test]
fn opendocument_tambien() {
    let odt = zip(&[
        ("mimetype", b"application/vnd.oasis.opendocument.text"),
        ("content.xml", "<office:document-content><office:automatic-styles><style:style style:name=\"T1\"><style:text-properties fo:font-style=\"italic\"/></style:style></office:automatic-styles>\
          <office:body><office:text><text:h text:outline-level=\"1\">Uno</text:h><text:p>La <text:span text:style-name=\"T1\">mar</text:span><text:note><text:note-citation>1</text:note-citation><text:note-body><text:p>La nota.</text:p></text:note-body></text:note>.</text:p>\
          <text:list><text:list-item><text:p>punto</text:p></text:list-item></text:list></office:text></office:body></office:document-content>".as_bytes()),
    ]);
    let l = libro(&odt, "x.odt");
    assert_eq!(textos(&l), ["Uno", "La mar1.", "punto", "La nota."]);
    let p = parrafo(
        &l,
        Sitio {
            bloque: 1,
            ..Sitio::default()
        },
    );
    assert!(p.enlaces[0].nota && p.tramos[0].estilo == estilo::CURSIVA);
    let ods = zip(&[
        ("mimetype", b"application/vnd.oasis.opendocument.spreadsheet"),
        ("content.xml", b"<office:document-content><office:body><office:spreadsheet><table:table table:name=\"H\"><table:table-row><table:table-cell table:number-columns-repeated=\"2\"><text:p>a</text:p></table:table-cell><table:table-cell table:number-columns-repeated=\"16000\"/></table:table-row>\
          <table:table-row table:number-rows-repeated=\"1048000\"><table:table-cell table:number-columns-repeated=\"16384\"/></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"),
    ]);
    let Ok(Lectura::Hojas(h)) = lee(&ods, "x.ods") else {
        panic!()
    };
    assert_eq!(h[0].tabla.filas, [["a", "a"]]);
}

/// Los de OpenOffice de antes de 2005 no traen su «mimetype» y llaman a algunas cosas de otra manera; los de un solo
/// archivo son lo mismo sin comprimir, y antes salían como código.
#[test]
fn los_de_openoffice_antiguos_y_los_de_un_solo_archivo_tambien() {
    let antiguo = |clase: &str, cuerpo: &str| {
        let todo = format!(
            r#"<?xml version="1.0"?><!DOCTYPE office:document-content PUBLIC "-//OpenOffice.org//DTD OfficeDocument 1.0//EN" "office.dtd"><office:document-content xmlns:office="http://openoffice.org/2000/office" office:class="{clase}" office:version="1.0"><office:automatic-styles><style:style style:name="T1"><style:properties fo:font-weight="bold" fo:text-align="center"/></style:style></office:automatic-styles><office:body>{cuerpo}</office:body></office:document-content>"#
        );
        let suyos = "<office:document-meta><office:meta><dc:title>Una</dc:title></office:meta></office:document-meta>";
        zip(&[
            ("content.xml", todo.as_bytes()),
            ("meta.xml", suyos.as_bytes()),
        ])
    };
    let cuerpo = r#"<text:h text:level="2">Uno</text:h><text:p text:style-name="T1">La <text:span text:style-name="T1">mar</text:span><text:footnote><text:footnote-citation>1</text:footnote-citation><text:footnote-body><text:p>La nota.</text:p></text:footnote-body></text:footnote>.</text:p><text:unordered-list><text:list-item><text:p>punto</text:p></text:list-item></text:unordered-list>"#;
    let l = libro(&antiguo("text", cuerpo), "x.sxw");
    assert_eq!(l.titulo.as_deref(), Some("Una"));
    assert_eq!(textos(&l), ["Uno", "La mar1.", "punto", "La nota."]);
    let sitio = Sitio {
        bloque: 1,
        ..Sitio::default()
    };
    let p = parrafo(&l, sitio);
    assert_eq!(
        (p.alinea, p.tramos[0].estilo),
        (Alinea::Centro, estilo::NEGRITA)
    );

    let hoja = r#"<table:table table:name="H"><table:table-row><table:table-cell table:number-columns-repeated="2"><text:p>a</text:p></table:table-cell></table:table-row></table:table>"#;
    let paginas = r#"<draw:page><draw:text-box><text:p>Primera</text:p></draw:text-box></draw:page><draw:page><draw:text-box><text:p>Segunda</text:p></draw:text-box></draw:page>"#;
    let suelto = |tipo: &str, cuerpo: &str| {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.{tipo}"><office:meta><dc:title>Una</dc:title></office:meta><office:master-styles><text:p>del fondo</text:p></office:master-styles><office:body>{cuerpo}</office:body></office:document>"#
        )
        .into_bytes()
    };
    for (bytes, nombre) in [
        (antiguo("spreadsheet", hoja), "x.sxc"),
        (suelto("spreadsheet", hoja), "x.fods"),
    ] {
        let Ok(Lectura::Hojas(h)) = lee(&bytes, nombre) else {
            panic!("{nombre}");
        };
        assert_eq!(h[0].tabla.filas, [["a", "a"]], "{nombre}");
    }
    for (bytes, nombre) in [
        (antiguo("presentation", paginas), "x.sxi"),
        (suelto("presentation", paginas), "x.fodp"),
    ] {
        let l = libro(&bytes, nombre);
        assert_eq!(l.capitulos.len(), 2, "{nombre}");
        assert_eq!(textos(&l), ["Primera", "Segunda"], "{nombre}");
    }
    let l = libro(
        &suelto("text", "<office:text><text:p>Suelto</text:p></office:text>"),
        "x.fodt",
    );
    assert_eq!(
        (l.titulo.as_deref(), textos(&l)),
        (Some("Una"), vec!["Suelto"])
    );
    // Un XML cualquiera que hable de ellos sigue siendo un XML.
    assert!(matches!(
        lee(
            b"<?xml version=\"1.0\"?><a><office:document /></a>",
            "x.xml"
        ),
        Ok(Lectura::Texto(_))
    ));
}

#[test]
fn una_formula_de_libreoffice_se_lee_como_se_escribe() {
    let odf = zip(&[
        ("mimetype", b"application/vnd.oasis.opendocument.formula"),
        ("content.xml", b"<math:math xmlns:math=\"http://www.w3.org/1998/Math/MathML\"><math:semantics><math:mrow><math:msup><math:mi>x</math:mi><math:mn>2</math:mn></math:msup><math:mo>=</math:mo><math:mn>4</math:mn></math:mrow><math:annotation math:encoding=\"StarMath 5.0\">x^2 = 4</math:annotation></math:semantics></math:math>"),
    ]);
    let l = libro(&odf, "x.odf");
    let dice = textos(&l).concat();
    assert!(
        dice.starts_with('x') && dice.contains('2') && dice.ends_with('4'),
        "{dice}"
    );
    assert!(!dice.contains('^'), "{dice}");
}

/// Los textos van en el orden de las páginas, no en el del paquete.
#[test]
fn un_indesign_se_lee_en_el_orden_de_sus_paginas() {
    let texto = |que: &str| format!("<idPkg:Story><Story>{que}</Story></idPkg:Story>");
    let cuerpo = texto(
        r#"<ParagraphStyleRange AppliedParagraphStyle="ParagraphStyle/Título 2"><CharacterStyleRange><Content>La mar</Content><Br/></CharacterStyleRange></ParagraphStyleRange>
        <ParagraphStyleRange AppliedParagraphStyle="ParagraphStyle/$ID/NormalParagraphStyle" Justification="CenterAlign"><CharacterStyleRange FontStyle="Bold Italic"><Content>Sube &amp; baja</Content></CharacterStyleRange><CharacterStyleRange><Footnote><ParagraphStyleRange><CharacterStyleRange><Content>La nota.</Content></CharacterStyleRange></ParagraphStyleRange></Footnote><Content>.</Content><Br/></CharacterStyleRange>
        <CharacterStyleRange><Change ChangeType="DeletedText"><Content>ya no</Content></Change>
        <Table><Cell Name="0:0"><ParagraphStyleRange><CharacterStyleRange><Content>a</Content></CharacterStyleRange></ParagraphStyleRange></Cell><Cell Name="1:0"><ParagraphStyleRange><CharacterStyleRange><Content>b</Content></CharacterStyleRange></ParagraphStyleRange></Cell><Cell Name="0:1"><ParagraphStyleRange><CharacterStyleRange><Content>c</Content></CharacterStyleRange></ParagraphStyleRange></Cell></Table></CharacterStyleRange></ParagraphStyleRange>"#,
    );
    let b = zip(&[
        ("mimetype", b"application/vnd.adobe.indesign-idml-package"),
        ("designmap.xml", br#"<Document><idPkg:Story src="Stories/Story_u1.xml"/><idPkg:Story src="Stories/Story_u2.xml"/><idPkg:Story src="Stories/Story_u3.xml"/><idPkg:Spread src="Spreads/Spread_a.xml"/></Document>"#),
        ("Spreads/Spread_a.xml", br#"<Spread><TextFrame ParentStory="u2"/><TextFrame ParentStory="u1"/><TextFrame ParentStory="u2"/></Spread>"#),
        ("Stories/Story_u1.xml", texto("<Content>Al lado</Content>").as_bytes()),
        ("Stories/Story_u2.xml", cuerpo.as_bytes()),
        ("Stories/Story_u3.xml", texto("<Content>Suelto\u{2028}abajo</Content>").as_bytes()),
    ]);
    let l = libro(&b, "x.idml");
    assert_eq!(
        textos(&l),
        [
            "La mar",
            "Sube & baja1.",
            "Al lado",
            "Suelto\nabajo",
            "La nota."
        ]
    );
    assert!(
        matches!(&l.capitulos[0].bloques[2], Bloque::Tabla(f) if f.len() == 2 && f[0].len() == 2)
    );
    let en = |bloque| {
        let sitio = Sitio {
            bloque,
            ..Sitio::default()
        };
        parrafo(&l, sitio)
    };
    assert_eq!(en(0).clase, Clase::Titulo(2));
    let p = en(1);
    assert_eq!(
        (p.alinea, p.tramos[0].estilo),
        (Alinea::Centro, estilo::NEGRITA | estilo::CURSIVA)
    );
    assert!(p.enlaces[0].nota);
}

fn gguf() -> Vec<u8> {
    let mut b = b"GGUF\x03\0\0\0".to_vec();
    let texto = |b: &mut Vec<u8>, t: &str| {
        b.extend((t.len() as u64).to_le_bytes());
        b.extend(t.as_bytes());
    };
    b.extend(1_u64.to_le_bytes());
    b.extend(4_u64.to_le_bytes());
    for (clave, valor) in [
        ("general.architecture", "llama"),
        ("general.name", "Ola\u{7} 7B"),
    ] {
        texto(&mut b, clave);
        b.extend(8_u32.to_le_bytes());
        texto(&mut b, valor);
    }
    texto(&mut b, "llama.context_length");
    b.extend(4_u32.to_le_bytes());
    b.extend(131_072_u32.to_le_bytes());
    texto(&mut b, "tokenizer.ggml.tokens");
    b.extend(9_u32.to_le_bytes());
    b.extend(8_u32.to_le_bytes());
    b.extend(2_u64.to_le_bytes());
    texto(&mut b, "a");
    texto(&mut b, "b");
    texto(&mut b, "blk.0.w");
    b.extend(2_u32.to_le_bytes());
    b.extend(4096_u64.to_le_bytes());
    b.extend(4096_u64.to_le_bytes());
    b.extend(12_u32.to_le_bytes());
    b.extend(0_u64.to_le_bytes());
    b
}

const TORRENT: &[u8] = b"d8:announce20:udp://ejemplo.org:807:comment4:hola4:infod5:filesld6:lengthi1500000e4:pathl1:a5:b.mkveed6:lengthi10e4:pathl5:c.txteee4:name4:Faro12:piece lengthi262144e6:pieces0:ee";
const MIDI: &[u8] = b"MThd\0\0\0\x06\0\x01\0\x02\0\x60MTrk\0\0\0\x0c\0\xff\x51\x03\x07\xa1\x20\x60\xff\x2f\0\0MTrk\0\0\0\x10\0\xc0\x28\0\x90\x3c\x40\x60\x3c\0\0\xff\x2f\0\0\0";

#[test]
fn de_lo_que_no_se_lee_se_sabe_lo_que_es() {
    let ficha = |b: &[u8], nombre: &str| match lee(b, nombre) {
        Ok(Lectura::Ficha(f)) => f,
        otra => panic!("{nombre}: {otra:?}"),
    };
    let dato = |f: &Ficha, cual: &str| {
        f.datos
            .iter()
            .find(|d| d.nombre == cual)
            .map(|d| d.valor.clone())
            .unwrap_or_default()
    };
    let t = ficha(TORRENT, "x.torrent");
    assert_eq!((t.titulo.as_deref(), t.lista.len()), (Some("Faro"), 2));
    assert_eq!(
        (dato(&t, "Tamaño"), dato(&t, "Rastreador")),
        ("1,5 MB".into(), "udp://ejemplo.org:80".into())
    );
    assert_eq!(t.lista[0].nombre, "a/b.mkv");
    let g = ficha(&gguf(), "x.gguf");
    assert_eq!(
        (g.titulo.as_deref(), dato(&g, "Contexto")),
        (Some("Ola 7B"), "131.072".into())
    );
    assert_eq!(
        (dato(&g, "Parámetros"), dato(&g, "Precisión")),
        ("16 millones".into(), "Q4_K".into())
    );
    let cabecera = br#"{"__metadata__":{"format":"pt"},"w":{"dtype":"F16","shape":[1000,2000],"data_offsets":[0,4000000]}}"#;
    let mut s = (cabecera.len() as u64).to_le_bytes().to_vec();
    s.extend(cabecera);
    let s = ficha(&s, "x.safetensors");
    assert_eq!(
        (dato(&s, "Parámetros"), dato(&s, "format")),
        ("2 millones".into(), "pt".into())
    );
    assert_eq!(s.lista[0].valor, "1000 × 2000 · F16");
    let m = ficha(MIDI, "x.mid");
    assert_eq!(
        (dato(&m, "Notas"), dato(&m, "Dura")),
        ("1".into(), "0:00".into())
    );
    assert_eq!(m.lista[0].valor, "Cuerda · 1 nota");
    let p = ficha(
        b"<?xml version=\"1.0\"?><score-partwise><work><work-title>Mar</work-title></work><part-list><score-part><part-name>Oboe</part-name></score-part></part-list><part><measure><note><pitch/></note></measure><measure/></part></score-partwise>",
        "x.musicxml",
    );
    assert_eq!(
        (
            p.titulo.as_deref(),
            dato(&p, "Compases"),
            p.lista[0].nombre.as_str()
        ),
        (Some("Mar"), "2".into(), "Oboe")
    );
}

#[test]
fn una_partitura_comprimida_no_es_un_libro_y_un_pages_no_esta_danado() {
    let mxl = zip(&[
        ("mimetype", b"application/vnd.recordare.musicxml"),
        (
            "META-INF/container.xml",
            br#"<container><rootfiles><rootfile full-path="mar.xml"/></rootfiles></container>"#,
        ),
        (
            "mar.xml",
            b"<score-partwise><work><work-title>Mar</work-title></work></score-partwise>",
        ),
    ]);
    let Ok(Lectura::Ficha(f)) = lee(&mxl, "mar.mxl") else {
        panic!("no sale su ficha");
    };
    assert_eq!(f.titulo.as_deref(), Some("Mar"));
    // Lo que no se sabe leer no es que esté mal: lo enseña macOS.
    let pages = zip(&[
        ("Index/Document.iwa", &[0, 1, 2]),
        ("preview.jpg", &[255, 216]),
    ]);
    assert_eq!(lee(&pages, "carta.pages"), Err(Falla::NoEs));
}

#[test]
fn una_letra_del_sistema_dice_quien_es() {
    let b = std::fs::read("/System/Library/Fonts/Supplemental/Georgia.ttf").expect("Georgia");
    let Ok(Lectura::Ficha(f)) = lee(&b, "x.ttf") else {
        panic!()
    };
    assert!(
        f.letra
            && f.titulo
                .as_deref()
                .is_some_and(|t| t.starts_with("Georgia"))
    );
    let b = std::fs::read("/System/Library/Fonts/Supplemental/Charter.ttc").expect("Charter");
    assert!(matches!(lee(&b, "x.ttc"), Ok(Lectura::Ficha(f)) if f.letra));
}

/// Un azar siempre igual, para que un fallo se repita.
struct Azar(u64);
impl Azar {
    fn hasta(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

#[test]
fn cortados_y_con_bytes_cambiados_no_se_cae_nada() {
    let mut azar = Azar(0x9e37_79b9_7f4a_7c15);
    let texto = "<p>Hola <a filepos=10>x</a></p><mbp:pagebreak/><p>y</p>".repeat(3);
    let casos: Vec<(Vec<u8>, &str)> = vec![
        (epub_de("3.0", &[]), "x.epub"),
        (mobi_de(texto.as_bytes(), 0), "x.mobi"),
        (mobi_de(texto.as_bytes(), 8), "x.azw3"),
        (FB2.into(), "x.fb2"),
        (docx(), "x.docx"),
        (xlsx(), "x.xlsx"),
        (gguf(), "x.gguf"),
        (TORRENT.into(), "x.torrent"),
        (MIDI.into(), "x.mid"),
        (UNO.into(), "x.html"),
        (
            b"{\\rtf1{\\info{\\title a}}\\u8212? {\\b x}\\par{\\pict 8950}\\trowd a\\cell\\row}"
                .to_vec(),
            "x.rtf",
        ),
        (b"{\"a\":[1,2,{\"b\":\"\\u00e9\"}]}".to_vec(), "x.json"),
        (b"a;b\n\"1\n\";2".to_vec(), "x.csv"),
        (
            b"[Events]\nFormat: Start, End, Text\nDialogue: 0:0:1.0,0:0:2.0,{\\i1}x".to_vec(),
            "x.ass",
        ),
    ];
    let empezo = Instant::now();
    for (b, nombre) in &casos {
        for paso in 0..60 {
            let _ = lee(&b[..b.len() * paso / 60], nombre);
        }
        for _ in 0..400 {
            let mut roto = b.clone();
            for _ in 0..=azar.hasta(6) {
                let i = azar.hasta(roto.len());
                roto[i] = [0, 0xff, 0x80, b'<', b'{', azar.hasta(256) as u8][azar.hasta(6)];
            }
            if let Ok(Lectura::Libro(l)) = lee(&roto, nombre) {
                // Lo que se dé por bueno tiene que valer: los tramos y los sitios, dentro del texto.
                comprobar(&l);
                for i in 0..l.recursos.len().min(3) {
                    let _ = recurso(&mut Cursor::new(&roto), &l, i as u32);
                }
            }
        }
    }
    assert!(empezo.elapsed() < Duration::from_secs(60));
}

fn comprobar(l: &Libro) {
    let hay = |s: Sitio| {
        l.capitulos
            .get(s.capitulo as usize)
            .is_some_and(|c| (s.bloque as usize) < c.bloques.len())
    };
    assert!(l.indice.iter().all(|p| hay(p.sitio)));
    for p in l.capitulos.iter().flat_map(|c| &c.bloques) {
        let Bloque::Parrafo(p) = p else { continue };
        let mut va = 0;
        for t in &p.tramos {
            assert!(t.de >= va && t.a > t.de, "{p:?}");
            assert!(p.texto.get(t.de as usize..t.a as usize).is_some());
            va = t.a;
        }
        for e in &p.enlaces {
            assert!(p.texto.get(e.de as usize..e.a as usize).is_some());
            if let Destino::Dentro(s) = e.destino {
                assert!(hay(s));
                let _ = l.nota(s);
            }
        }
    }
}

/// Un párrafo de megas se llevaba gigas al pintarlo. Se parte por una frase, sin perder ni repetir una letra.
#[test]
fn un_parrafo_sin_fin_se_parte_sin_perder_nada() {
    let frase = "Una frase cualquiera, con <b>algo</b> y su final. ";
    let html = format!("<p>{}</p><p>Otro.</p>", frase.repeat(4_000));
    let Ok(Lectura::Libro(l)) = lee(html.as_bytes(), "a.html") else {
        panic!("no se lee");
    };
    let hay = textos(&l);
    assert!(hay.len() > 4 && hay.iter().all(|t| t.len() <= crate::obra::MAX_PARRAFO));
    let sin_marcas = frase.replace("<b>", "").replace("</b>", "");
    assert_eq!(
        hay[..hay.len() - 1].join(" "),
        sin_marcas.repeat(4_000).trim_end()
    );
    assert!(hay[..hay.len() - 1].iter().all(|t| t.ends_with("final.")));
    let parrafos: Vec<&Parrafo> = l.capitulos[0]
        .bloques
        .iter()
        .filter_map(|b| match b {
            Bloque::Parrafo(p) => Some(p),
            _ => None,
        })
        .collect();
    assert!(
        !parrafos[0].sin_sangria && parrafos[1].sin_sangria,
        "sigue, no empieza"
    );
    let negritas: usize = parrafos.iter().map(|p| p.tramos.len()).sum();
    assert_eq!(negritas, 4_000);
    assert!(parrafos.iter().all(|p| {
        p.tramos
            .iter()
            .all(|t| &p.texto[t.de as usize..t.a as usize] == "algo")
    }));

    // Ni un espacio en diez megas, y con letras de varios bytes.
    let html = format!("<p>{}</p>", "ñ".repeat(200_000));
    let Ok(Lectura::Libro(l)) = lee(html.as_bytes(), "a.html") else {
        panic!("no se lee");
    };
    assert_eq!(textos(&l).concat().chars().count(), 200_000);
    assert!(
        textos(&l)
            .iter()
            .all(|t| t.len() <= crate::obra::MAX_PARRAFO)
    );

    // Una página entera metida en una casilla no es una tabla.
    let html = format!(
        "<table><tr><td>{}</td><td>Al lado.</td></tr></table>",
        frase.repeat(1_000)
    );
    let Ok(Lectura::Libro(l)) = lee(html.as_bytes(), "a.html") else {
        panic!("no se lee");
    };
    assert!(
        l.capitulos[0]
            .bloques
            .iter()
            .all(|b| matches!(b, Bloque::Parrafo(_)))
    );
    assert_eq!(textos(&l).last().copied(), Some("Al lado."));
}

/// Unos kilobytes que serían gigas: una frase guardada una vez y puesta en cien mil casillas, o una casilla que dice
/// repetirse dos mil millones de veces.
#[test]
fn una_hoja_no_se_hincha_con_lo_que_repite() {
    let frase = "a".repeat(1 << 20);
    let letras = |h: &Hoja| -> usize { h.tabla.filas.iter().flatten().map(String::len).sum() };
    let casilla = r#"<c t="s"><v>0</v></c>"#.repeat(50);
    let filas: String = (0..40).map(|_| format!("<row>{casilla}</row>")).collect();
    let b = zip(&[
        (
            "xl/workbook.xml",
            br#"<workbook><sheets><sheet name="a" r:id="r1"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            br#"<Relationships><Relationship Id="r1" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        ("xl/sharedStrings.xml", format!("<sst><si><t>{frase}</t></si></sst>").as_bytes()),
        (
            "xl/worksheets/sheet1.xml",
            format!("<worksheet><sheetData>{filas}</sheetData></worksheet>").as_bytes(),
        ),
    ]);
    let ods = |celda: &str, vacias: usize| {
        let fila = |veces: &str| {
            format!(
                r#"<table:table-row{veces}>{celda}<table:table-cell table:number-columns-repeated="16384"/></table:table-row>"#
            )
        };
        let todo = format!(
            r#"<office:body><table:table table:name="a">{}{}</table:table></office:body>"#,
            fila(r#" table:number-rows-repeated="2147483647""#),
            fila("").repeat(vacias)
        );
        zip(&[
            (
                "mimetype",
                b"application/vnd.oasis.opendocument.spreadsheet".as_slice(),
            ),
            ("content.xml", todo.as_bytes()),
        ])
    };
    let repite = |texto: &str| {
        format!(
            r#"<table:table-cell table:number-columns-repeated="2147483647"><text:p>{texto}</text:p></table:table-cell>"#
        )
    };
    for (nombre, bytes) in [
        ("a.xlsx", b),
        ("a.ods", ods(&repite(&frase), 0)),
        ("b.ods", ods(&repite("hola"), 0)),
    ] {
        let Ok(Lectura::Hojas(h)) = lee(&bytes, nombre) else {
            panic!("{nombre}: no se lee");
        };
        assert!(h[0].tabla.recortada, "{nombre}: se dice que falta");
        assert!(
            letras(&h[0]) <= crate::MAX_TEXTO,
            "{nombre}: {}",
            letras(&h[0])
        );
    }
    // Una hoja corriente acaba cada fila en miles de vacías: esas no cuentan.
    let corriente = ods(
        "<table:table-cell><text:p>x</text:p></table:table-cell>",
        20_000,
    );
    let Ok(Lectura::Hojas(h)) = lee(&corriente, "c.ods") else {
        panic!("no se lee");
    };
    assert_eq!(
        h[0].tabla.filas.len() + usize::from(!h[0].tabla.cabecera.is_empty()),
        21_000
    );
}

#[test]
fn los_hechos_para_hinchar_o_colgar_se_paran() {
    let rapido = |b: &[u8], nombre: &str| {
        let empezo = Instant::now();
        let r = lee(b, nombre);
        assert!(
            empezo.elapsed() < Duration::from_secs(20),
            "{nombre}: {:?}",
            empezo.elapsed()
        );
        r
    };
    // 300 MB de ceros en 300 KB.
    let bomba = vec![b' '; 300 << 20];
    let b = zip(&[
        ("META-INF/container.xml", CONTENEDOR),
        ("OEBPS/libro.opf", &bomba),
    ]);
    assert_eq!(rapido(&b, "x.epub"), Err(Falla::Demasiado));
    drop(bomba);
    let hondo = "<div>".repeat(300_000);
    let l = rapido(format!("{hondo}Hola").as_bytes(), "x.html").expect("se lee");
    assert!(matches!(l, Lectura::Libro(l) if textos(&l) == ["Hola"]));
    let citas = ">".repeat(100_000) + " hola";
    let _ = rapido(citas.as_bytes(), "x.md");
    let _ = rapido("[".repeat(200_000).as_bytes(), "x.md");
    let _ = rapido("<a href='".repeat(100_000).as_bytes(), "x.html");
    let _ = rapido("&".repeat(1_000_000).as_bytes(), "x.html");
    let _ = rapido("<!--".repeat(200_000).as_bytes(), "x.html");
    let _ = rapido("{\\b ".repeat(200_000).as_bytes(), "x.rtf");
    let mut lista = b"d4:infod5:files".to_vec();
    lista.extend("l".repeat(100_000).bytes());
    assert_eq!(rapido(&lista, "x.torrent"), Err(Falla::Danado));
    // Un GGUF que dice traer más valores que bytes tiene el disco.
    let mut mentira = b"GGUF\x03\0\0\0".to_vec();
    mentira.extend(u64::MAX.to_le_bytes());
    mentira.extend(u64::MAX.to_le_bytes());
    assert_eq!(rapido(&mentira, "x.gguf"), Err(Falla::Danado));
    assert_eq!(rapido(b"", "x.txt"), Err(Falla::Vacio));
    assert_eq!(rapido(&[0; 4000], "x.txt"), Err(Falla::NoEs));
}
