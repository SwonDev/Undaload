//! Archivos hechos aquí mismo, con las dos maneras de repartirlos, y los de muestra de openZIM si se dice dónde están.

use super::*;
use crate::Bloque;

/// Uno en memoria.
pub(crate) struct EnMemoria(pub(crate) Vec<u8>);

impl PorSitio for EnMemoria {
    fn leer_en(&self, b: &mut [u8], pos: u64) -> io::Result<()> {
        let i = usize::try_from(pos).map_err(|_| io::ErrorKind::UnexpectedEof)?;
        let suyo = i.checked_add(b.len()).and_then(|a| self.0.get(i..a));
        b.copy_from_slice(suyo.ok_or(io::ErrorKind::UnexpectedEof)?);
        Ok(())
    }

    fn mide(&self) -> io::Result<u64> {
        Ok(self.0.len() as u64)
    }
}

/// Aquí no hay quien deshaga XZ.
pub(crate) fn sin_xz<'a>(_: Box<dyn Read + 'a>) -> io::Result<Box<dyn Read + 'a>> {
    Err(io::ErrorKind::Unsupported.into())
}

pub(crate) enum Pone<'a> {
    Esto(&'a str, &'a [u8]),
    Va(&'a str),
}

/// Escribe uno. Cada cosa: su espacio y su ruta, su título, y lo que trae o a dónde va.
pub(crate) fn hacer(nuevo: bool, cosas: &[(&str, &str, Pone<'_>)], portada: &str) -> Vec<u8> {
    let mut cosas: Vec<_> = cosas.iter().collect();
    cosas.sort_by_key(|c| c.0.as_bytes());
    let puesto = |ruta: &str| cosas.iter().position(|c| c.0 == ruta).expect("está") as u32;
    let mut tipos: Vec<&str> = Vec::new();
    for c in &cosas {
        if let Pone::Esto(tipo, _) = c.2
            && !tipos.contains(&tipo)
        {
            tipos.push(tipo);
        }
    }
    let mut b = vec![0; CABECERA];
    let en_tipos = b.len() as u64;
    for t in &tipos {
        b.extend(t.bytes());
        b.push(0);
    }
    b.push(0);
    // Todo en un grupo: el texto, comprimido o no, da igual al leerlo.
    let trozos: Vec<&[u8]> = cosas
        .iter()
        .filter_map(|c| match c.2 {
            Pone::Esto(_, b) => Some(b),
            Pone::Va(_) => None,
        })
        .collect();
    let mut sitios = Vec::new();
    let mut va = 0_u32;
    for c in &cosas {
        sitios.push(b.len() as u64);
        let tipo = match c.2 {
            Pone::Esto(tipo, _) => tipos.iter().position(|t| *t == tipo).expect("está") as u16,
            Pone::Va(_) => ES_UN_DESVIO,
        };
        b.extend(tipo.to_le_bytes());
        b.extend([0, c.0.as_bytes()[0], 0, 0, 0, 0]);
        match c.2 {
            Pone::Esto(..) => {
                b.extend(0_u32.to_le_bytes());
                b.extend(va.to_le_bytes());
                va += 1;
            }
            Pone::Va(a) => b.extend(puesto(a).to_le_bytes()),
        }
        b.extend(c.0[2..].bytes());
        b.push(0);
        b.extend(c.1.bytes());
        b.push(0);
    }
    let rutas = b.len() as u64;
    b.extend(sitios.iter().flat_map(|s| s.to_le_bytes()));
    let mut por_titulo: Vec<u32> = (0..cosas.len() as u32).collect();
    let titulo = |i: &u32| {
        let c = cosas[*i as usize];
        let suyo = if c.1.is_empty() { &c.0[2..] } else { c.1 };
        (c.0.as_bytes()[0], suyo)
    };
    por_titulo.sort_by_key(titulo);
    let titulos = b.len() as u64;
    b.extend(por_titulo.iter().flat_map(|i| i.to_le_bytes()));
    let en_grupos = b.len() as u64;
    let grupo = en_grupos + 8;
    b.extend(grupo.to_le_bytes());
    b.push(1);
    let mut corte = (trozos.len() as u32 + 1) * 4;
    b.extend(corte.to_le_bytes());
    for t in &trozos {
        corte += t.len() as u32;
        b.extend(corte.to_le_bytes());
    }
    for t in &trozos {
        b.extend(*t);
    }
    let fin = b.len() as u64;
    b.extend([0; 16]);
    let mut c = MARCA.to_vec();
    c.extend(6_u16.to_le_bytes());
    c.extend(u16::from(nuevo).to_le_bytes());
    c.extend([7; 16]);
    c.extend((cosas.len() as u32).to_le_bytes());
    c.extend(1_u32.to_le_bytes());
    for n in [rutas, titulos, en_grupos, en_tipos] {
        c.extend(n.to_le_bytes());
    }
    c.extend(puesto(portada).to_le_bytes());
    c.extend(NADIE.to_le_bytes());
    c.extend(fin.to_le_bytes());
    b[..CABECERA].copy_from_slice(&c);
    b
}

/// Un PNG de 60 por 40, o lo que de él se mira.
pub(crate) const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x3c\0\0\0\x28\x08\x02\0\0\0";

const MADRID: &str = r##"<html><head><title>x</title><style>.no{display:none}</style>
<script>fetch('https://malo.example/')</script></head><body><h1>Madrid</h1>
<table class="infobox"><tr><td colspan="2"><a href="../I/bandera.png"><img src="../I/bandera.png" alt="Bandera"></a></td></tr>
<tr><th>País</th><td><a href="Espa%C3%B1a">España</a> y <a href="https://ejemplo.org/">su web</a></td></tr></table>
<p>Está junto al <a href="./R%C3%ADo_Manzanares#Curso">Manzanares</a><sup><a href="#nota-1">[1]</a></sup>, y no en
<a href="javascript:alert(1)">otro sitio</a>. <span class="no">oculto</span></p><h2 id="Historia">Historia</h2>
<p>Larga.<img src="https://malo.example/pixel.gif"><img src="../I/no-esta.png" alt="Plano"></p>
<h2>Notas</h2><p id="nota-1">Una nota.</p></body></html>"##;

pub(crate) fn enciclopedia(nuevo: bool) -> Vec<u8> {
    let a = if nuevo { "C" } else { "A" };
    let i = if nuevo { "C/I" } else { "I" };
    let r = |espacio: &str, suya: &str| format!("{espacio}/{suya}");
    // En los nuevos, los artículos y las imágenes van en carpetas del mismo espacio.
    let art = |n: &str| {
        if nuevo { format!("C/A/{n}") } else { r(a, n) }
    };
    let html = "text/html";
    let (madrid, espana, rio) = (art("Madrid"), art("España"), art("Río_Manzanares"));
    let (mundo, villa, portada) = (art("Mundo"), art("La_villa_y_corte"), art("Portada"));
    let bandera = r(i, "bandera.png");
    let css = art("hoja.css");
    let cosas: Vec<(&str, &str, Pone<'_>)> = vec![
        (&madrid, "", Pone::Esto(html, MADRID.as_bytes())),
        (&espana, "", Pone::Esto(html, "<p>Un país.</p>".as_bytes())),
        (
            &rio,
            "Río Manzanares",
            Pone::Esto(
                html,
                "<h1>Río</h1><p>Nace.</p><h2 id='Curso'>Curso</h2><p>Baja.</p>".as_bytes(),
            ),
        ),
        (&mundo, "", Pone::Esto(html, b"<script>todo()</script>")),
        (&villa, "La villa y corte", Pone::Va(&madrid)),
        (
            &portada,
            "",
            Pone::Esto(html, "<p>Bienvenida</p>".as_bytes()),
        ),
        (&bandera, "", Pone::Esto("image/png", PNG)),
        (&css, "", Pone::Esto("text/css", b"p{}")),
        (
            "M/Title",
            "",
            Pone::Esto("text/plain", "Wikipedia de prueba".as_bytes()),
        ),
        ("M/Language", "", Pone::Esto("text/plain", b"spa")),
    ];
    hacer(nuevo, &cosas, &portada)
}

fn abrir(b: Vec<u8>) -> (EnMemoria, Zim) {
    let f = EnMemoria(b);
    let z = Zim::abrir(&f, sin_xz).expect("se abre");
    (f, z)
}

fn enlaces(l: &Libro) -> Vec<(String, Destino)> {
    let mut hay = Vec::new();
    let mut poner = |texto: &str, suyos: &[Enlace]| {
        for e in suyos {
            let dice = texto[e.de as usize..e.a as usize].to_owned();
            hay.push((dice, e.destino.clone()));
        }
    };
    for b in &l.capitulos[0].bloques {
        match b {
            Bloque::Parrafo(p) => poner(&p.texto, &p.enlaces),
            Bloque::Tabla(filas) => {
                for c in filas.iter().flatten() {
                    poner(&c.texto, &c.enlaces);
                }
            }
            _ => {}
        }
    }
    hay
}

#[test]
fn se_abre_por_la_portada_y_sus_enlaces_llevan_a_otros_articulos() {
    for nuevo in [false, true] {
        let (f, mut z) = abrir(enciclopedia(nuevo));
        let a = z.abierta(&f).expect("portada");
        assert_eq!(a.de.titulo, "Wikipedia de prueba");
        assert_eq!(a.de.idioma.as_deref(), Some("es"));
        assert_eq!(
            a.articulo.titulo,
            if nuevo { "A/Portada" } else { "Portada" }
        );
        assert!(crate::Lectura::Enciclopedia(Box::new(a.clone())).se_entiende());

        let raiz = if nuevo { "C/A" } else { "A" };
        let madrid = z
            .articulo(&f, &format!("{raiz}/La_villa_y_corte"), Some("Historia"))
            .expect("por su otro nombre");
        assert_eq!(madrid.ruta, format!("{raiz}/Madrid"));
        let suyo = |n: &str, ancla: Option<&str>| Destino::Articulo {
            ruta: format!("{raiz}/{n}"),
            ancla: ancla.map(str::to_owned),
        };
        let hay = enlaces(&madrid.libro);
        let espera = [
            ("España", suyo("España", None)),
            ("su web", Destino::Fuera("https://ejemplo.org/".into())),
            ("Manzanares", suyo("Río_Manzanares", Some("Curso"))),
        ];
        for (n, (dice, destino)) in espera.into_iter().enumerate() {
            assert_eq!(hay[n], (dice.to_owned(), destino), "{nuevo}");
        }
        assert!(matches!(&hay[3], (dice, Destino::Dentro(_)) if dice == "[1]"));
        assert_eq!(hay.len(), 4, "lo de JavaScript no es un enlace");

        // La imagen de la tabla se ve; la de fuera no se pide, y de la que falta queda lo que dice.
        let i = if nuevo { "C/I" } else { "I" };
        assert_eq!(madrid.libro.recursos.len(), 1);
        assert_eq!(madrid.libro.recursos[0].nombre, format!("{i}/bandera.png"));
        assert_eq!(madrid.libro.recursos[0].medida, Some((60, 40)));
        let bloques = &madrid.libro.capitulos[0].bloques;
        assert!(bloques.iter().any(|b| matches!(b, Bloque::Imagen { .. })));
        let texto: String = bloques.iter().filter_map(Bloque::texto).collect();
        assert!(texto.contains("Plano") && !texto.contains("oculto") && !texto.contains("fetch"));
        assert_eq!(
            z.recurso(&f, &format!("{i}/bandera.png")).as_deref(),
            Ok(PNG)
        );
        assert_eq!(
            bloques[madrid.sitio.bloque as usize].texto(),
            Some("Historia")
        );

        // Ni lo que no está, ni lo que no es una página, ni lo que solo es un programa.
        for (ruta, falla) in [
            ("NoEsta", Falla::NoEs),
            ("hoja.css", Falla::NoEs),
            ("Mundo", Falla::Vacio),
        ] {
            assert_eq!(z.articulo(&f, &format!("{raiz}/{ruta}"), None), Err(falla));
        }
        assert_eq!(z.recurso(&f, &madrid.ruta), Err(Falla::NoEs));
    }
}

/// Así es la portada que pone Kiwix cuando la enciclopedia no trae la suya: cada enlace coge una imagen y su pie.
#[test]
fn un_enlace_que_coge_varios_parrafos_los_enlaza_todos() {
    let html = "<div><a class='item' href='Oso'><figure><img src='oso.png'><figcaption>Oso</figcaption></figure></a>\n\
        <a href='Mar'>El mar<p>en calma</p></a> y nada</div>";
    let cosas = [
        ("C/Portada", "", Pone::Esto("text/html", html.as_bytes())),
        ("C/oso.png", "", Pone::Esto("image/png", PNG)),
    ];
    let (f, mut z) = abrir(hacer(true, &cosas, "C/Portada"));
    let a = z.abierta(&f).expect("portada").articulo;
    let hay: Vec<_> = enlaces(&a.libro)
        .into_iter()
        .map(|(dice, a)| match a {
            Destino::Articulo { ruta, .. } => (dice, ruta),
            otro => panic!("{otro:?}"),
        })
        .collect();
    let espera = [("Oso", "C/Oso"), ("El mar", "C/Mar"), ("en calma", "C/Mar")];
    assert_eq!(hay, espera.map(|(d, r)| (d.to_owned(), r.to_owned())));
}

#[test]
fn una_formula_corta_se_lee_en_su_renglon_y_una_grande_se_ve() {
    let html = "<p>La energía <img src='corta.svg' alt='{\\displaystyle E=mc^{2}}'> es masa.</p>\
        <p><img src='larga.svg' alt='Una matriz'></p>";
    let corta = b"<?xml version='1.0'?><svg width='9.5ex' height='2.6ex' viewBox='0 0 1 1'></svg>";
    let larga = b"<svg viewBox='0 0 200 90' xmlns='http://www.w3.org/2000/svg'></svg>";
    let svg = "image/svg+xml";
    let cosas = [
        ("C/Portada", "", Pone::Esto("text/html", html.as_bytes())),
        ("C/corta.svg", "", Pone::Esto(svg, corta.as_slice())),
        ("C/larga.svg", "", Pone::Esto(svg, larga.as_slice())),
    ];
    let (f, mut z) = abrir(hacer(true, &cosas, "C/Portada"));
    let l = z.abierta(&f).expect("portada").articulo.libro;
    assert_eq!(
        l.capitulos[0].bloques[0].texto(),
        Some("La energía E=mc^{2} es masa.")
    );
    assert_eq!(l.recursos.len(), 1);
    assert_eq!(l.recursos[0].medida, Some((200, 90)));
}

#[test]
fn se_busca_por_el_titulo_como_se_escriba() {
    let (f, mut z) = abrir(enciclopedia(false));
    let mut titulos = |que: &str| -> Vec<String> {
        let hay = z.buscar(&f, que, 10, &|| true).expect("busca");
        hay.into_iter().map(|t| t.titulo).collect()
    };
    assert_eq!(titulos("madrid"), ["Madrid"]);
    assert_eq!(titulos("  MAD "), ["Madrid"]);
    assert_eq!(titulos("rio manz"), ["Río Manzanares"], "sin tilde");
    assert_eq!(titulos("la villa"), ["La villa y corte"]);
    assert_eq!(titulos("m"), ["Mundo", "Madrid"], "los más cortos antes");
    assert!(titulos("hoja").is_empty(), "no es un artículo");
    assert!(titulos("zzz").is_empty() && titulos("  ").is_empty());
}

#[test]
fn unas_cuentas_falsas_no_tumban_nada() {
    let buena = enciclopedia(true);
    for corte in 0..buena.len() {
        let _ = Zim::abrir(&EnMemoria(buena[..corte].to_vec()), sin_xz);
    }
    let mut azar = 0x9E37_79B9_7F4A_7C15_u64;
    for vuelta in 0..20_000 {
        let mut b = buena.clone();
        for _ in 0..4 {
            azar ^= azar << 13;
            azar ^= azar >> 7;
            azar ^= azar << 17;
            // La mitad de las veces, en la cabecera, que es donde más daño hace.
            let hasta = if vuelta % 2 == 0 { CABECERA } else { b.len() };
            let i = (azar >> 20) as usize % hasta;
            b[i] = azar as u8;
        }
        let f = EnMemoria(b);
        if let Ok(mut z) = Zim::abrir(&f, sin_xz) {
            let _ = z.abierta(&f);
            let _ = z.articulo(&f, "C/A/Madrid", None);
            let _ = z.buscar(&f, "ma", 10, &|| true);
        }
    }
}

#[test]
fn un_desvio_que_vuelve_a_si_mismo_se_deja() {
    let html = "text/html";
    let cosas = [
        ("A/Ida", "", Pone::Va("A/Vuelta")),
        ("A/Vuelta", "", Pone::Va("A/Ida")),
        ("A/Portada", "", Pone::Esto(html, b"<p>Hola</p>".as_slice())),
    ];
    let (f, mut z) = abrir(hacer(false, &cosas, "A/Portada"));
    assert_eq!(z.articulo(&f, "A/Ida", None), Err(Falla::Danado));
    assert!(z.buscar(&f, "ida", 5, &|| true).expect("busca").is_empty());
}

/// Un archivo de ocho gigas con casi todo hueco: lo que se lee está más allá de los cuatro.
struct Enorme {
    detras: u64,
    b: Vec<u8>,
}

impl PorSitio for Enorme {
    fn leer_en(&self, b: &mut [u8], pos: u64) -> io::Result<()> {
        assert!(b.len() < 8 << 20, "se lee de una vez más de lo que cabe");
        for (i, donde) in b.iter_mut().enumerate() {
            let pos = pos + i as u64;
            *donde = if pos < CABECERA as u64 {
                self.b[pos as usize]
            } else {
                let suya = pos.saturating_sub(self.detras) as usize;
                *self.b.get(suya).ok_or(io::ErrorKind::UnexpectedEof)?
            };
        }
        Ok(())
    }

    fn mide(&self) -> io::Result<u64> {
        Ok(self.detras + self.b.len() as u64)
    }
}

#[test]
fn lo_de_mas_alla_de_cuatro_gigas_se_lee_igual() {
    let detras = 8_u64 << 30;
    let mut b = enciclopedia(false);
    let sumar = |b: &mut [u8], i: usize| {
        let n = u64::from_le_bytes(b[i..i + 8].try_into().expect("ocho")) + detras;
        b[i..i + 8].copy_from_slice(&n.to_le_bytes());
    };
    let (rutas, grupos) = (n64(&b, 32).expect("rutas"), n64(&b, 48).expect("grupos"));
    for i in 0..n32(&b, 24).expect("entradas") as usize {
        sumar(&mut b, rutas as usize + i * 8);
    }
    sumar(&mut b, grupos as usize);
    for i in [32, 40, 48, 56, 72] {
        sumar(&mut b, i);
    }
    let f = Enorme { detras, b };
    let mut z = Zim::abrir(&f, sin_xz).expect("se abre");
    let a = z.articulo(&f, "A/Madrid", None).expect("se lee");
    assert_eq!(a.titulo, "Madrid");
    assert_eq!(z.buscar(&f, "madrid", 3, &|| true).expect("busca").len(), 1);
}

#[test]
fn las_maneras_de_escribir_un_titulo() {
    let hay = maneras("guerra civil");
    for si in [
        "Guerra civil",
        "Guerra Civil",
        "GUERRA CIVIL",
        "Guerra cívil",
    ] {
        assert!(hay.iter().any(|m| m == si), "{si}: {hay:?}");
    }
    assert!(
        maneras("año").iter().all(|m| !m.contains('á')),
        "ya las lleva"
    );
    assert!(maneras(&"a ".repeat(200)).len() < 40);
}

/// Cada número de dentro lo ha escrito cualquiera. Con uno imposible en cualquier sitio se dice que está dañado o se lee lo
/// que se pueda, sin caerse.
#[test]
fn con_un_numero_imposible_en_cualquier_sitio_no_se_cae() {
    let sano = enciclopedia(true);
    let fin = sano.len() as u64;
    let mut leidos = 0;
    for n in [u64::MAX, u64::MAX >> 1, 0, 1, fin, fin - 1] {
        for i in 0..sano.len() - 8 {
            let mut b = sano.clone();
            b[i..i + 8].copy_from_slice(&n.to_le_bytes());
            let f = EnMemoria(b);
            let Ok(mut z) = Zim::abrir(&f, sin_xz) else {
                continue;
            };
            leidos += usize::from(z.articulo(&f, "C/A/Madrid", None).is_ok());
            let _ = z.buscar(&f, "madrid", 3, &|| true);
        }
    }
    assert!(leidos > 0, "lo que no le afecta se sigue leyendo");
}
