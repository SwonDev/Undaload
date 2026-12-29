use undaload_engines::biblioteca::{Hondo, mirar_carpeta, mirar_descarga};
use undaload_engines::store::Elemento;

use super::*;
use crate::biblioteca::calculo::Preparado;
use crate::biblioteca::lectura::Lectura;
use crate::biblioteca::obras::{self, Saber};

const MB: u64 = 1 << 20;

/// Una carpeta de descargas de verdad, que se borra al acabar.
struct Disco(PathBuf);

impl Drop for Disco {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Disco {
    fn nuevo(que: &str) -> Self {
        let raiz =
            std::env::temp_dir().join(format!("undaload-junto-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        std::fs::create_dir_all(&raiz).expect("se crea");
        Self(raiz)
    }

    /// Deja archivos del tamaño que se dice, sin ocupar de verdad.
    fn con(self, archivos: &[(&str, u64)]) -> Self {
        for (nombre, mide) in archivos {
            let ruta = self.0.join(nombre);
            std::fs::create_dir_all(ruta.parent().expect("tiene")).expect("se crea");
            let a = std::fs::File::create(&ruta).expect("se crea");
            a.set_len(*mide).expect("se alarga");
        }
        self
    }

    fn contexto(&self, nombres: &[(&str, &str)]) -> Contexto {
        let nombres = nombres
            .iter()
            .map(|(d, n)| ((*d).to_owned(), (*n).to_owned()));
        Contexto {
            nombres: nombres.collect(),
            raices: vec![self.0.clone()],
            elegidos: HashSet::new(),
        }
    }

    /// Lo que se enseña de una descarga que ha dejado ahí esas cosas, como lo ve la Biblioteca.
    fn bajado(&self, nombre: &str, rutas: &[&str]) -> Vec<Ficha> {
        self.llegado("d1", nombre, rutas)
    }

    fn llegado(&self, id: &str, nombre: &str, rutas: &[&str]) -> Vec<Ficha> {
        let rutas: Vec<PathBuf> = rutas.iter().map(|r| self.0.join(r)).collect();
        let vistos = mirar_descarga(&rutas);
        let fichas = self.fichas(vistos, Some(id));
        unidas(juntar(fichas, &self.contexto(&[(id, nombre)])))
    }

    /// Lo mismo de una carpeta de la persona; `bajado`, si lo bajó la app y ya no está en la lista.
    fn suyo(&self, bajado: bool) -> Vec<Ficha> {
        let vistos = mirar_carpeta(&self.0, &HashSet::new(), Hondo::Todo).expect("se lee");
        let mut fichas = self.fichas(vistos, None);
        fichas.iter_mut().for_each(|f| f.e.bajado = bajado);
        unidas(juntar(fichas, &self.contexto(&[])))
    }

    fn fichas(
        &self,
        vistos: Vec<undaload_engines::biblioteca::Visto>,
        descarga: Option<&str>,
    ) -> Vec<Ficha> {
        let mut fichas: Vec<Ficha> = (1..)
            .zip(vistos)
            .map(|(id, v)| {
                let l = Lectura::de(&v.ruta, v.paquete, std::slice::from_ref(&self.0));
                let e = Elemento {
                    id,
                    ruta: v.ruta,
                    paquete: v.paquete,
                    tamano: v.tamano,
                    bajado: descarga.is_some(),
                    descarga: descarga.map(str::to_owned),
                    ..Elemento::default()
                };
                Ficha::nueva(e, l)
            })
            .collect();
        fichas.sort_by(|a, b| a.e.ruta.cmp(&b.e.ruta));
        fichas
    }
}

fn unidas(mut fichas: Vec<Ficha>) -> Vec<Ficha> {
    obras::unir(&mut fichas, &Saber::default());
    fichas
}

fn titulos(fichas: &[Ficha]) -> Vec<&str> {
    fichas.iter().map(|f| f.l.titulo.as_str()).collect()
}

fn cuantas(fichas: &[Ficha]) -> usize {
    Preparado::de(fichas.to_vec()).cuentas.todo
}

/// Lo que saldría en «También venía» con una obra abierta.
fn venia(de: &Disco, fichas: &[Ficha], cuales: &[usize]) -> Vec<String> {
    let obras: Vec<Obra> = cuales
        .iter()
        .map(|i| Obra {
            ruta: fichas[*i].e.ruta.clone(),
            junto: fichas[*i].junto.clone(),
        })
        .collect();
    let con_ficha: HashSet<&Path> = fichas.iter().map(|f| f.e.ruta.as_path()).collect();
    lo_que_venia(&obras, &con_ficha)
        .into_iter()
        .map(|x| {
            x.ruta
                .strip_prefix(&de.0)
                .expect("es suya")
                .display()
                .to_string()
        })
        .collect()
}

const SINTEL: &str = "www.UIndex.org    -    Sintel.2010.1080p.WEB.H264-CLASSiCALHD";

/// Tal como la dejó una descarga de verdad: película, capturas, publicidad y nuestro recibo.
fn sintel(que: &str) -> Disco {
    let d = |n: &str| format!("{SINTEL}/{n}");
    let recibo = format!("{SINTEL}.recibo.txt");
    Disco::nuevo(que).con(&[
        (&d("classicalhd-sintel.2010.1080p.web.h264.mkv"), 577 * MB),
        (&d("classicalhd-sintel.2010.1080p.web.h264.nfo"), 4_000),
        (&d("classicalhd-sintel.2010.1080p.web.h264.es.srt"), 30_000),
        (&d("Screens/01.png"), 2 * MB),
        (&d("Screens/02.png"), 2 * MB),
        (&d("Screens/03.png"), 2 * MB),
        (&d("Screens/04.png"), MB),
        (&d("Sample/classicalhd-sintel.2010.sample.mkv"), 20 * MB),
        (&d("Subs/English.srt"), 30_000),
        (&d("Torrent Downloaded From UIndex.org.txt"), 129),
        (&d("Visit us.url"), 90),
        (&recibo, 1_000),
    ])
}

#[test]
fn una_pelicula_bajada_es_una_tarjeta_con_su_titulo() {
    let d = sintel("sintel");
    let hay = d.bajado(SINTEL, &[SINTEL]);
    assert_eq!(titulos(&hay), ["Sintel (2010)"]);
    assert_eq!(hay[0].l.clase, Clase::Peliculas);
    assert_eq!(cuantas(&hay), 1, "se cuentan obras, y no archivos");
    let con = venia(&d, &hay, &[0]);
    for parte in [
        "Screens/01.png",
        "Sample/",
        "Subs/English.srt",
        ".nfo",
        ".es.srt",
        "UIndex.org.txt",
        ".url",
    ] {
        assert!(
            con.iter().any(|c| c.contains(parte)),
            "falta {parte}: {con:?}"
        );
    }
    assert_eq!(con.len(), 10);
    // Lo que se marcó cuando se llamaba de otra manera no se pierde.
    let antes = obras::clave_de_antes(&hay[0]).expect("se llamaba de otra manera");
    assert_eq!(antes, "cine:classicalhd sintel:2010");
}

#[test]
fn al_quitarla_de_la_lista_sigue_siendo_una_y_el_recibo_no_sale() {
    let d = sintel("sin-lista");
    let hay = d.suyo(true);
    assert_eq!(titulos(&hay), ["Sintel (2010)"]);
    assert_eq!(venia(&d, &hay, &[0]).len(), 10);
    // También si la película ya no está donde estaba: el recibo lo dice por dentro.
    let solo = Disco::nuevo("recibo").con(&[("Otra cosa.recibo.txt", 10)]);
    std::fs::write(
        solo.0.join("Sintel.recibo.txt"),
        "Recibo de Undaload\n\nQué: Sintel",
    )
    .expect("se escribe");
    assert_eq!(
        titulos(&solo.suyo(false)),
        ["Otra cosa.recibo"],
        "el de la persona sí"
    );
}

#[test]
fn con_la_pelicula_se_va_lo_suyo_a_la_papelera() {
    let d = sintel("papelera");
    let hay = d.bajado(SINTEL, &[SINTEL]);
    let mut b = Biblioteca::default();
    let id = hay[0].e.id;
    b.poner_fichas(Arc::new(hay));
    let van = se_van_con(&b, &[id]);
    assert!(van.iter().any(|r| r.ends_with("Screens/01.png")), "{van:?}");
    assert!(van.iter().all(|r| r.starts_with(d.0.join(SINTEL))));
    assert!(se_van_con(&b, &[]).is_empty());
}

#[test]
fn un_paquete_con_varias_peliculas_sigue_siendo_varias() {
    let nombre = "Blender.Open.Movies.1080p";
    let d = |n: &str| format!("{nombre}/{n}");
    let disco = Disco::nuevo("paquete").con(&[
        (
            &d("Elephants.Dream.2006.1080p/Elephants.Dream.2006.1080p.mkv"),
            400 * MB,
        ),
        (&d("Elephants.Dream.2006.1080p/Screens/a.png"), MB),
        (
            &d("Tears.of.Steel.2012.1080p/Tears.of.Steel.2012.1080p.mkv"),
            700 * MB,
        ),
        (&d("Tears.of.Steel.2012.1080p/Screens/b.png"), MB),
        (&d("Léeme.txt"), 100),
    ]);
    let hay = disco.bajado(nombre, &[nombre]);
    assert_eq!(
        titulos(&hay),
        ["Elephants Dream (2006)", "Tears of Steel (2012)"]
    );
    assert_eq!(cuantas(&hay), 2);
    // Cada una, con sus capturas; lo de todas, con la mayor.
    let de = |i| venia(&disco, &hay, &[i]);
    assert_eq!(de(0), [d("Elephants.Dream.2006.1080p/Screens/a.png")]);
    assert_eq!(de(1).len(), 2);
}

#[test]
fn un_disco_trae_sus_caratulas_y_dos_en_uno_son_dos() {
    let nombre = "Kevin MacLeod - Classical (2014) [FLAC]";
    let d = |n: &str| format!("{nombre}/{n}");
    let disco = Disco::nuevo("disco").con(&[
        (&d("CD1/01 - Uno.flac"), 30 * MB),
        (&d("CD1/02 - Dos.flac"), 30 * MB),
        (&d("CD2/01 - Tres.flac"), 30 * MB),
        (&d("Scans/front.jpg"), 2 * MB),
        (&d("Scans/back.jpg"), 2 * MB),
        (&d("Scans/booklet.pdf"), 3 * MB),
        (&d("Classical.log"), 2_000),
        (&d("Classical.cue"), 2_000),
    ]);
    let hay = disco.bajado(nombre, &[nombre]);
    assert_eq!(hay.len(), 3, "{:?}", titulos(&hay));
    assert_eq!(cuantas(&hay), 1, "dos CD de un disco son un disco");
    assert_eq!(venia(&disco, &hay, &[0, 1, 2]).len(), 5);

    let nombre = "Kevin MacLeod - Dos discos [FLAC]";
    let d = |n: &str| format!("{nombre}/{n}");
    let disco = Disco::nuevo("dos-discos").con(&[
        (&d("2008 - Primero/01 - Uno.flac"), 30 * MB),
        (&d("2008 - Primero/cover.jpg"), MB),
        (&d("2008 - Primero/02 - Dos.flac"), 30 * MB),
        (&d("2011 - Segundo/01 - Tres.flac"), 30 * MB),
        (&d("2011 - Segundo/02 - Cuatro.flac"), 30 * MB),
        (&d("2011 - Segundo/Artwork/front.jpg"), MB),
    ]);
    let hay = disco.bajado(nombre, &[nombre]);
    assert_eq!((hay.len(), cuantas(&hay)), (4, 2), "{:?}", titulos(&hay));
    assert_eq!(
        venia(&disco, &hay, &[0, 1]),
        [d("2008 - Primero/cover.jpg")]
    );
    assert_eq!(
        venia(&disco, &hay, &[2, 3]),
        [d("2011 - Segundo/Artwork/front.jpg")]
    );
}

#[test]
fn lo_que_se_queria_no_se_esconde() {
    // Una colección de fotos con un vídeo corto y un texto sigue siendo de fotos.
    let nombre = "Fotos de la NASA";
    let fotos: Vec<String> = (0..40).map(|i| format!("{nombre}/{i:02}.jpg")).collect();
    let mut archivos: Vec<(&str, u64)> = fotos.iter().map(|f| (f.as_str(), 5 * MB)).collect();
    let (clip, texto) = (format!("{nombre}/clip.mp4"), format!("{nombre}/info.txt"));
    archivos.extend([(clip.as_str(), 30 * MB), (texto.as_str(), 300)]);
    let hay = Disco::nuevo("fotos").con(&archivos);
    let hay = hay.bajado(nombre, &[nombre]);
    assert_eq!(hay.len(), 41, "las fotos y el vídeo");
    // Un curso con sus apuntes, y un texto suelto.
    let d = |n: &str| format!("Curso de dibujo/{n}");
    let curso = Disco::nuevo("curso").con(&[
        (&d("Clase 1.mp4"), 300 * MB),
        (&d("Apuntes 1.pdf"), 9 * MB),
        (&d("Apuntes 2.pdf"), 9 * MB),
        (&d("Apuntes 3.pdf"), 9 * MB),
        (&d("Apuntes 4.pdf"), 9 * MB),
    ]);
    assert_eq!(
        curso.bajado("Curso de dibujo", &["Curso de dibujo"]).len(),
        5
    );
    let texto = Disco::nuevo("texto").con(&[("Manifiesto.txt", 9_000)]);
    assert_eq!(texto.bajado("Manifiesto.txt", &["Manifiesto.txt"]).len(), 1);
}

#[test]
fn en_las_carpetas_de_la_persona_solo_se_junta_lo_que_consta() {
    let disco = Disco::nuevo("persona").con(&[
        ("Viaje/Paseo en barca.mp4", 900 * MB),
        ("Viaje/Capturas/pantalla.png", MB),
        ("Viaje/Notas del viaje.txt", 2_000),
        ("Sintel (2010)/sintel.mkv", 600 * MB),
        ("Sintel (2010)/Screens/01.png", MB),
        ("Sintel (2010)/Lo que pienso de ella.txt", 2_000),
        ("Sintel (2010)/Downloaded from un sitio.txt", 100),
    ]);
    let hay = disco.suyo(false);
    let mut nombres = titulos(&hay);
    nombres.sort_unstable();
    assert_eq!(
        nombres,
        [
            "Lo que pienso de ella",
            "Notas del viaje",
            "Paseo en barca",
            "Sintel (2010)",
            "pantalla"
        ]
    );

    // Lo que la persona ha marcado o ha puesto en una colección sigue a la vista.
    let d = sintel("favorito");
    let vistos = mirar_descarga(&[d.0.join(SINTEL)]);
    let mut fichas = d.fichas(vistos, Some("d1"));
    let captura = |f: &Ficha, n: &str| f.e.ruta.ends_with(n);
    let en_coleccion = fichas
        .iter()
        .find(|f| captura(f, "02.png"))
        .expect("está")
        .e
        .id;
    fichas
        .iter_mut()
        .find(|f| captura(f, "01.png"))
        .expect("está")
        .e
        .favorito = true;
    let mut con = d.contexto(&[("d1", SINTEL)]);
    con.elegidos.insert(en_coleccion);
    assert_eq!(juntar(fichas, &con).len(), 3);
}

/// Quien manda una carpeta manda cosas suyas: sus notas no son el folleto de nadie.
#[test]
fn lo_que_manda_otra_persona_no_se_esconde() {
    let de = Disco::nuevo("mandado").con(&[
        ("Viaje/nota.txt", 1_000),
        ("Viaje/mapa.pdf", 2_000),
        ("Viaje/programa.dmg", 5 * MB),
        ("Viaje/vuelta.mp4", 90 * MB),
    ]);
    for id in ["casa:7", "carpeta-7"] {
        let fichas = de.llegado(id, "Viaje", &["Viaje"]);
        assert_eq!(cuantas(&fichas), 4, "{id}: {:?}", titulos(&fichas));
    }
}

#[test]
fn los_extras_trailers_y_escenas_van_delante_y_con_su_clase() {
    let disco = Disco::nuevo("extras").con(&[
        ("Peli (2024)/Peli.2024.1080p.mkv", 900 * MB),
        ("Peli (2024)/00.nfo", 500),
        ("Peli (2024)/00.srt", 1_000),
        ("Peli (2024)/Screens/01.png", MB),
        ("Peli (2024)/Trailers/peli.trailer.mkv", 30 * MB),
        ("Peli (2024)/Deleted Scenes/escena.01.mkv", 15 * MB),
        ("Peli (2024)/Detrás de cámaras/rodaje.mkv", 45 * MB),
        ("Peli (2024)/Sample/peli.sample.mkv", 12 * MB),
    ]);
    assert!(es_de_dentro("Deleted Scenes"));
    assert!(es_de_dentro("Detrás de cámaras"));
    let hay = disco.bajado("Peli (2024)", &["Peli (2024)"]);
    assert_eq!(cuantas(&hay), 1);
    let obras = [Obra {
        ruta: hay[0].e.ruta.clone(),
        junto: hay[0].junto.clone(),
    }];
    let con_ficha: HashSet<&Path> = hay.iter().map(|f| f.e.ruta.as_path()).collect();
    let sueltos = lo_que_venia(&obras, &con_ficha);
    let primeros: Vec<Option<&str>> = sueltos.iter().take(4).map(Suelto::clase).collect();
    assert_eq!(
        primeros,
        [
            Some("Escena"),
            Some("Extra"),
            Some("Muestra"),
            Some("Tráiler")
        ]
    );
    assert!(sueltos.iter().take(4).all(Suelto::es_reproducible));
    assert!(!sueltos[4].es_reproducible());
}
