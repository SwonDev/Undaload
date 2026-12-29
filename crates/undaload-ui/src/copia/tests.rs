use super::*;

use crate::runtime::Entorno;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use undaload_sources::cuentas::{Clave, Sitio};

fn carpeta(nombre: &str) -> PathBuf {
    let c = std::env::temp_dir().join(format!("undaload-ui-copia-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&c);
    std::fs::create_dir_all(&c).expect("carpeta");
    c.canonicalize().expect("ruta")
}

fn mac(base: &Path) -> State {
    con_entorno(Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno"))
}

/// Como al abrir la app: lo que se sigue tiene su archivo desde el principio.
fn con_entorno(entorno: Entorno) -> State {
    let mut s = State {
        entorno,
        ..State::default()
    };
    crate::musica::podcast::empezar(&mut s);
    s
}

/// Para que una copia grande acabe sin optimizar y con el Mac ocupado.
const DE_SOBRA: Duration = Duration::from_secs(300);

fn hasta(s: &mut State, que: &str, listo: &dyn Fn(&State) -> bool) {
    hasta_en(s, que, Duration::from_secs(30), listo);
}

fn hasta_en(s: &mut State, que: &str, tope: Duration, listo: &dyn Fn(&State) -> bool) {
    let limite = Instant::now() + tope;
    while !listo(s) {
        let dicho = s.aviso.as_ref().map(|a| &a.texto);
        assert!(Instant::now() < limite, "{que}: {dicho:?}");
        std::thread::sleep(Duration::from_millis(10));
        crate::runtime::poll(s, 0.0, &mut rune::Tx::default());
    }
}

fn dicho(s: &State, trozo: &str) -> bool {
    s.aviso.as_ref().is_some_and(|a| a.texto.contains(trozo))
}

/// Un Mac con de todo, con secretos de mentira donde los puede haber.
fn con_cosas(base: &Path) -> State {
    let mut s = mac(base);
    runtime::preferir(&mut s, |p| {
        p.bajada_kib = 512;
        p.elegir_sonidos(!p.sonidos, p.habla_undine());
        p.costumbres.idioma = Some("es".to_owned());
        p.costumbres.calidad = Some(1080);
        p.tema = "claro".to_owned();
        p.series = vec!["Silo".to_owned()];
        p.recientes = vec!["Sintel".to_owned()];
        p.indexadores = vec![Indexador {
            id: "indexador-de-alli".to_owned(),
            nombre: "El mío".to_owned(),
            base: "https://ejemplo.org/torznab".to_owned(),
            apagado: false,
        }];
        p.canales = vec![Canal {
            id: "canal-1".to_owned(),
            nombre: "Novedades".to_owned(),
            carpeta: Some("/Library/LaunchAgents".into()),
            ..Canal::default()
        }];
        p.nunca = vec![".nfo".to_owned()];
        p.a_la_vez = Cuantas::OFRECIDAS[2];
        p.compartiendo_a_la_vez = 5;
        p.con_candado = true;
        p.otras.insert("secreto".to_owned(), "NO-DEBE-IR".into());
        p.cuentas
            .insert("huggingface".to_owned(), "NO-DEBE-IR".to_owned());
        // Ni la clave, que está en el Llavero, ni de qué web es.
        p.claves = vec![crate::claves::Guardada {
            id: "NO-DEBE-IR-1".to_owned(),
            para: crate::claves::Para::Web {
                origen: "https://NO-DEBE-IR.example".to_owned(),
            },
        }];
    });
    let clave = Clave::nueva("hf_NO-DEBE-IR").expect("clave");
    s.entorno.cuentas().poner(Sitio::HuggingFace, clave);
    s.avisos.vistos.apuntar("silo s01e01".to_owned());
    s
}

#[test]
fn se_guarda_se_ve_antes_y_se_trae_sin_perder_lo_de_aqui() {
    let base = carpeta("ida");
    let mut alli = con_cosas(&base.join("alli"));
    let archivo = base.join(format!("mia.{EXTENSION}"));
    guardar_en(&mut alli, archivo.clone(), false, false, false);
    hasta(&mut alli, "guardar", &|s| dicho(s, "Copia guardada"));
    let texto = std::fs::read_to_string(&archivo).expect("copia");
    assert!(
        !texto.contains("NO-DEBE-IR"),
        "solo va lo que está en la lista"
    );

    let mut aqui = mac(&base.join("aqui"));
    runtime::preferir(&mut aqui, |p| {
        p.costumbres.calidad = Some(2160);
        p.series = vec!["Dark".to_owned()];
        p.recientes = vec!["Big Buck Bunny".to_owned()];
    });
    abrir(&mut aqui, archivo.clone());
    hasta(&mut aqui, "leer", &|s| {
        matches!(s.dialogo, Some(Dialogo::TraerCopia(_)))
    });
    let Some(Dialogo::TraerCopia(traer)) = &aqui.dialogo else {
        unreachable!("abierto");
    };
    let cambios: Vec<String> = traer
        .cambios(&aqui.preferencias)
        .into_iter()
        .map(|(frase, _)| frase)
        .collect();
    let cambios = cambios.join("\n");
    assert!(
        cambios.contains("Límite de descarga: sin límite → 512 KB/s"),
        "{cambios}"
    );
    assert!(cambios.contains("1 canal esperará en Ajustes"), "{cambios}");
    assert!(
        cambios.contains("1 serie más; lo nuevo puede descargarse solo"),
        "{cambios}"
    );
    // Nada ha cambiado todavía.
    assert_eq!(aqui.preferencias.bajada_kib, 0);
    // Sin las búsquedas.
    let busquedas = Parte::TODAS.iter().position(|p| *p == Parte::Busquedas);
    alternar(&mut aqui, busquedas.expect("parte"));
    aplicar(&mut aqui);
    hasta(&mut aqui, "traer", &|s| dicho(s, "Copia traída"));
    let p = &aqui.preferencias;
    assert_eq!((p.bajada_kib, p.tema.as_str()), (512, "claro"));
    assert_eq!(p.sonidos, !Preferencias::default().sonidos);
    assert_eq!(p.costumbres.idioma.as_deref(), Some("es"));
    assert_eq!(p.costumbres.calidad, Some(2160), "lo de este Mac manda");
    assert_eq!(p.series, ["Dark", "Silo"]);
    assert_eq!(p.recientes, ["Big Buck Bunny"]);
    assert_eq!(p.indexadores.len(), 1);
    assert_ne!(
        p.indexadores[0].id, "indexador-de-alli",
        "no hereda la clave de nadie"
    );
    assert!(p.canales.is_empty());
    assert_eq!(p.canales_por_terminar[0].nombre, "Novedades");
    assert_eq!(
        p.canales_por_terminar[0].carpeta, None,
        "un archivo de fuera no dice dónde se guarda nada"
    );
    assert_eq!(
        (p.nunca.as_slice(), p.a_la_vez),
        (&[".nfo".to_owned()][..], Cuantas::OFRECIDAS[2])
    );
    assert_eq!(p.compartiendo_a_la_vez, 5);
    assert!(!p.con_candado, "el candado se pone y se quita en cada Mac");
    assert!(aqui.avisos.vistos.contiene("silo s01e01"));
    // Lo de antes quedó guardado y se puede traer igual.
    let antes = std::fs::read_dir(base.join("aqui/datos"))
        .expect("datos")
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("antes-de-traer-"))
        })
        .expect("copia de antes");
    let antes = leer_archivo(&antes).expect("copia de antes");
    assert_eq!(antes.series, ["Dark"]);
    drop((alli, aqui));
    let _ = std::fs::remove_dir_all(&base);
}

/// De punta a punta con un torrent y una VPN que aquí no está: entra en pausa, todo queda esperando
/// a que se elija red y eD2k no se enciende.
#[test]
fn con_una_vpn_que_no_esta_aqui_lo_traido_espera() {
    let base = carpeta("vpn");
    let mut alli = mac(&base.join("alli"));
    let muestra = crate::escenas::torrent_de_muestra("Serie.S01.1080p.WEB-GRUPO");
    let mirado = undaload_engines::manager::TorrentMirado::leer(muestra).expect("torrent");
    let id = mirado.infohash.clone();
    let motores = alli.entorno.motores();
    alli.entorno
        .asa()
        .block_on(motores.agregar_mirado(mirado, None, Some("Mi serie")))
        .expect("alta");
    runtime::preferir(&mut alli, |p| {
        p.interfaz = "utun_que_no_existe".to_owned();
        p.vigilar = true;
        p.vigilada = base.join("no-existe-aqui");
    });
    let archivo = base.join(format!("mia.{EXTENSION}"));
    guardar_en(&mut alli, archivo.clone(), false, false, false);
    hasta(&mut alli, "guardar", &|s| dicho(s, "con 1 torrents"));

    let mut aqui = mac(&base.join("aqui"));
    crate::runtime::recibir_archivos(&mut aqui, std::slice::from_ref(&archivo));
    hasta(&mut aqui, "leer", &|s| {
        matches!(s.dialogo, Some(Dialogo::TraerCopia(_)))
    });
    let Some(Dialogo::TraerCopia(traer)) = &aqui.dialogo else {
        unreachable!("abierto");
    };
    assert_eq!(traer.torrents[0].nombre, "Mi serie");
    let dicen: Vec<String> = traer
        .cambios(&aqui.preferencias)
        .into_iter()
        .map(|(frase, _)| frase)
        .collect();
    let dicen = dicen.join("\n");
    assert!(
        dicen.contains("nada se descargará hasta que elijas"),
        "{dicen}"
    );
    assert!(dicen.contains("no se apunta"), "{dicen}");
    assert!(
        !dicen.contains("Vigilar una carpeta"),
        "lo que no se hará: {dicen}"
    );
    aplicar(&mut aqui);
    hasta(&mut aqui, "traer", &|s| dicho(s, "Copia traída"));
    let p = &aqui.preferencias;
    assert_eq!(p.interfaz, RED_POR_ELEGIR);
    assert!(!p.vigilar);
    assert!(aqui.amule.is_none());
    let ficha = aqui.entorno.motores().store().obtener(&id).expect("leer");
    let ficha = ficha.expect("está en la lista");
    assert_eq!(ficha.estado, undaload_engines::EstadoDescarga::Pausada);
    assert_eq!(ficha.nombre, "Mi serie");
    drop((alli, aqui));
    let _ = std::fs::remove_dir_all(&base);
}

/// Lo que un archivo hostil podría pedir: que un torrent acabe donde el sistema lo ejecuta solo o
/// donde hay claves.
#[test]
fn ningun_destino_del_archivo_llega_a_lo_oculto_ni_a_library() {
    let base = carpeta("hostil-destino");
    let descargas = base.join("bajadas");
    std::fs::create_dir_all(&descargas).expect("descargas");
    let casa = PathBuf::from(std::env::var_os("HOME").expect("casa"));
    let en_casa = |r: &str| casa.join(r).display().to_string();
    let torrent = |carpeta: String, propia| TorrentGuardado {
        carpeta,
        propia,
        ..TorrentGuardado::default()
    };
    let copia = Copia {
        torrents: vec![
            torrent(en_casa("Library"), true),
            torrent(en_casa(".ssh"), true),
            torrent(en_casa("library/LaunchAgents"), false),
            torrent(en_casa("Movies/.oculto"), true),
            torrent("/Volumes/Macintosh HD/private/etc".to_owned(), false),
            torrent(en_casa("Library/Obra"), true),
        ],
        ..Copia::default()
    };
    let traer = Traer::preparar(copia, descargas.clone(), Vec::new());
    for t in &traer.copia.torrents {
        let destino = traer.destino(t);
        assert!(
            destino.starts_with(&descargas),
            "{} → {destino:?}",
            t.carpeta
        );
    }
    // Uno normal dentro de la carpeta personal, sin existir todavía, se respeta si se empareja.
    assert!(traer.aceptable(&casa.join("Movies/Cine")));
    assert!(!traer.aceptable(&casa));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn terminar_un_canal_no_borra_los_demas() {
    let pendiente = |id: &str, nombre: &str| Canal {
        id: id.to_owned(),
        nombre: nombre.to_owned(),
        ..Canal::default()
    };
    let mut s = State::default();
    s.preferencias.canales_por_terminar = vec![pendiente("p-1", "Uno"), pendiente("p-2", "Dos")];
    let lleva = |s: &State| match &s.dialogo {
        Some(Dialogo::Canal { pendiente, .. }) => pendiente.clone(),
        _ => unreachable!("el diálogo del canal"),
    };
    runtime::terminar_canal(&mut s, 1);
    assert_eq!(lleva(&s).as_deref(), Some("p-2"));
    // Uno añadido a mano, con la misma regla vacía, no lleva ninguno y no quita nada.
    runtime::abrir_canal(&mut s);
    assert_eq!(lleva(&s), None);
    runtime::quitar_pendiente(&mut s.preferencias, None);
    assert_eq!(s.preferencias.canales_por_terminar.len(), 2);
    runtime::quitar_pendiente(&mut s.preferencias, Some("p-2"));
    let quedan = &s.preferencias.canales_por_terminar;
    assert_eq!(quedan.len(), 1);
    assert_eq!(quedan[0].nombre, "Uno");
}

/// Una copia de antes no lo dice: no puede volver a enseñar lo que aquí se ha elegido no ver.
#[test]
fn donde_se_ve_lo_de_adultos_viaja_y_una_copia_de_antes_no_lo_cambia() {
    use crate::adultos::Adultos::{ConLoDemas, NoEnsenarlo};
    for (trae, queda) in [(None, NoEnsenarlo), (Some(ConLoDemas), ConLoDemas)] {
        let mut copia = Copia::default();
        copia.ajustes.adultos = trae;
        let mut p = Preferencias {
            adultos: NoEnsenarlo,
            ..Preferencias::default()
        };
        Traer::preparar(copia, std::env::temp_dir(), Vec::new()).juntar(&mut p);
        assert_eq!(p.adultos, queda);
    }
}

/// Con el puerto del otro Mac, el router solo abriría uno de los dos. Al traer la de este mismo Mac, o una de antes que no
/// dice de cuál es, vuelve el que había: puede tener su regla puesta a mano.
#[test]
fn el_puerto_no_viaja_a_otro_mac() {
    let este = este_equipo();
    assert_eq!(este.len(), 32);
    for (equipo, queda) in [("otro", 22_222), (este.as_str(), 33_333), ("", 33_333)] {
        let mut copia = Copia {
            equipo: equipo.to_owned(),
            ..Copia::default()
        };
        copia.ajustes.puerto = 33_333;
        copia.ajustes.ratio = 3.0;
        let mut p = Preferencias {
            puerto: 22_222,
            ..Preferencias::default()
        };
        Traer::preparar(copia, std::env::temp_dir(), Vec::new()).juntar(&mut p);
        assert_eq!((p.puerto, p.ratio), (queda, 3.0), "{equipo}");
    }
}

/// La VPN de este Mac manda sobre la de la copia.
#[test]
fn la_vpn_de_este_mac_no_se_sustituye() {
    let base = carpeta("vpn-propia");
    let mut copia = Copia::default();
    copia.ajustes.interfaz = "utun9".to_owned();
    copia.ajustes.barra = true;
    let traer = Traer::preparar(copia, base.clone(), Vec::new());
    let mut p = Preferencias {
        interfaz: "utun4".to_owned(),
        ..Preferencias::default()
    };
    traer.juntar(&mut p);
    assert_eq!(p.interfaz, "utun4");
    assert!(p.barra);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn una_carpeta_del_archivo_nunca_se_usa_sin_que_la_elijan() {
    let base = carpeta("carpetas");
    let descargas = base.join("bajadas");
    std::fs::create_dir_all(&descargas).expect("descargas");
    let torrent = |carpeta: &str, propia: bool| TorrentGuardado {
        carpeta: carpeta.to_owned(),
        propia,
        ..TorrentGuardado::default()
    };
    let copia = Copia {
        descargas: "/Users/otra/Downloads/Undaload".into(),
        torrents: vec![
            torrent("/Users/otra/Downloads/Undaload/Video", false),
            torrent("/Users/otra/Library/LaunchAgents", false),
            torrent("/Volumes/Cine/Obra", true),
            torrent("/Users/otra/Downloads/Undaload/../../x", false),
        ],
        ..Copia::default()
    };
    let traer = Traer::preparar(copia, descargas.clone(), Vec::new());
    let destinos: Vec<PathBuf> = traer
        .copia
        .torrents
        .iter()
        .map(|t| traer.destino(t))
        .collect();
    assert_eq!(
        destinos,
        [
            descargas.join("Video"),
            descargas.clone(),
            descargas.join("Obra"),
            descargas.clone(),
        ]
    );
    assert!(
        traer.carpetas.iter().all(|(_, aqui)| aqui.is_none()),
        "lo de fuera espera a que se elija"
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// Una regla lleva sola lo que baje: la de un archivo ajeno solo vale si su carpeta es de fiar.
#[test]
fn las_reglas_viajan_y_ninguna_lleva_a_library() {
    use crate::reglas::{Cuando, Regla};
    let base = carpeta("reglas");
    let descargas = base.join("bajadas");
    std::fs::create_dir_all(&descargas).expect("descargas");
    let casa = PathBuf::from(std::env::var_os("HOME").expect("casa"));
    let regla = |serie: &str, carpeta: PathBuf| Regla {
        cuando: Cuando::Serie(serie.to_owned()),
        carpeta,
        idioma: Some("es".to_owned()),
        limite: crate::reglas::Limite::default(),
    };
    let alli = PathBuf::from("/Users/otra/Downloads/Undaload");
    let reglas = vec![
        regla("Silo", alli.join("Silo")),
        regla("Dark", alli.join("Dark")),
        regla("Mala", casa.join("Library/LaunchAgents")),
        regla("Otra", PathBuf::from("/Volumes/No existe/Otra")),
        regla(&"x".repeat(300), alli.join("Larga")),
    ];
    let destinos = reglas.iter().map(|r| r.carpeta.clone()).collect();
    let copia = Copia {
        descargas: alli,
        ajustes: Ajustes {
            reglas,
            destinos,
            ..Ajustes::default()
        },
        ..Copia::default()
    };
    let traer = Traer::preparar(copia, descargas.clone(), Vec::new());
    let mut aqui = Preferencias::default();
    // De la misma serie manda la de este Mac.
    aqui.reglas.todas = vec![regla("dark", descargas.join("La mía"))];
    let dicen: Vec<String> = traer.cambios(&aqui).into_iter().map(|(f, _)| f).collect();
    assert!(
        dicen.contains(&"Regla nueva: Lo de «Silo», a «Silo» y en castellano".to_owned()),
        "{dicen:?}"
    );
    traer.juntar(&mut aqui);
    let carpetas: Vec<_> = aqui
        .reglas
        .todas
        .iter()
        .map(|r| r.carpeta.clone())
        .collect();
    assert_eq!(carpetas, [descargas.join("La mía"), descargas.join("Silo")]);
    assert!(aqui.destinos.contains(&descargas.join("Silo")));
    let _ = std::fs::remove_dir_all(&base);
}

/// Lo de adultos no va en la copia si no se marca, y con el candado echado no se puede marcar sin abrirlo.
#[test]
fn lo_de_adultos_no_viaja_si_no_se_marca() {
    let base = carpeta("adultos");
    let mut s = mac(&base.join("alli"));
    let motores = s.entorno.motores();
    for (nombre, visible) in [
        ("Serie.S01.1080p.WEB-GRUPO", None),
        ("Tarde.XXX.1080p-GRUPO", Some("Tarde XXX")),
    ] {
        let muestra = crate::escenas::torrent_de_muestra(nombre);
        let mirado = undaload_engines::manager::TorrentMirado::leer(muestra).expect("torrent");
        let asa = s.entorno.asa();
        asa.block_on(motores.agregar_mirado(mirado, None, visible))
            .expect("alta");
    }
    s.registro = motores.store().listar().expect("lista");
    let suyo = s.registro.iter().find(|d| d.nombre.contains("XXX"));
    let huella = suyo.expect("el de adultos").infohash.clone();
    let vista = undaload_engines::manager::VistaGuardada {
        infohash: huella.clone(),
        indice: 0,
        segundo: 60.0,
        retraso: 0.0,
    };
    motores.traer_vistas(&[vista]).expect("por dónde iba");
    // Lo que se sigue y lo que se ha jugado también lleva nombre.
    runtime::preferir(&mut s, |p| {
        p.series = ["Faros", "Tarde XXX dos"].map(str::to_owned).into();
        let jugado = crate::tiempo_jugado::Registro::default();
        p.tiempo_jugado
            .insert("windows:Tarde XXX tres".to_owned(), jugado);
    });
    for (con, cuantos) in [(false, 1), (true, 2)] {
        s.aviso = None;
        let archivo = base.join(format!("{con}.{EXTENSION}"));
        guardar_en(&mut s, archivo.clone(), false, con, false);
        hasta(&mut s, "guardar", &|s| {
            dicho(s, &format!("con {cuantos} torrents"))
        });
        assert_eq!(dicho(&s, "de adultos se han quedado fuera"), !con);
        let texto = std::fs::read_to_string(&archivo).expect("copia");
        assert_eq!(texto.contains("Tarde XXX"), con);
        assert!(texto.contains("Faros"));
        assert_eq!(texto.contains(&huella), con, "tampoco por dónde iba");
    }
    preguntar_guardar(&mut s);
    let marcada = |s: &State| {
        matches!(
            s.dialogo,
            Some(Dialogo::GuardarCopia {
                con_adultos: true,
                ..
            })
        )
    };
    assert!(!marcada(&s), "de fábrica, no");
    s.preferencias.con_candado = true;
    alternar_adultos(&mut s);
    assert!(!marcada(&s));
    s.preferencias.con_candado = false;
    alternar_adultos(&mut s);
    assert!(marcada(&s));
    drop(s);
    let _ = std::fs::remove_dir_all(&base);
}

/// Lo que la persona ha hecho en un Mac, con sus archivos en `base`.
fn con_lo_suyo(base: &Path) -> State {
    use undaload_engines::store::{Apuntada, Coleccion, Marca, Raiz, Visto};
    let mut s = mac(base);
    let libros = base.join("Libros");
    std::fs::create_dir_all(&libros).expect("libros");
    std::fs::write(libros.join("pazos.epub"), "un libro").expect("libro");
    let store = s.entorno.motores().store().clone();
    let suyo = libros.join("pazos.epub");
    mirar(&store, &libros, &suyo);
    let e = store.elementos().expect("índice").remove(0);
    store.poner_favoritos(&[e.id], true, 5).expect("favorito");
    let raiz = Raiz {
        ruta: libros,
        aviso: None,
    };
    store.poner_raiz(&raiz, 1).expect("carpeta");
    let ver = Coleccion {
        id: store.crear_coleccion("Quiero ver").expect("colección"),
        nombre: "Quiero ver".to_owned(),
        elementos: vec![e.id],
        regla: None,
    };
    store.guardar_coleccion(&ver).expect("colección");
    let clave = crate::visor::clave_de(&suyo, e.tamano, e.modificado);
    let marca = Marca {
        parte: 2,
        de: 8,
        donde: "2:0".to_owned(),
    };
    store.guardar_lectura(&clave, &marca, 9).expect("lectura");
    store
        .guardar_apuntes(&clave, Some(r#"{"titulo":"Los pazos","traidos":true}"#), 9)
        .expect("apuntes");
    let silo = Apuntada {
        clave: "serie:silo".to_owned(),
        estrellas: Some(5),
        ..Apuntada::default()
    };
    store.guardar_obras(&[silo]).expect("estrellas");
    let visto = |titulo: &str, adulto| Visto {
        visto: true,
        cuando: 7,
        titulo: titulo.to_owned(),
        adulto,
        ..Visto::default()
    };
    store
        .guardar_vistos(&[
            ("serie:silo#1.3".to_owned(), Some(visto("Silo", false))),
            ("cine:tarde".to_owned(), Some(visto("Tarde", true))),
        ])
        .expect("vistos");
    s.musica.podcast.seguidos = [
        ("Faros", "https://ejemplo.org/faros.xml"),
        ("Mío", "https://ejemplo.org/mio.xml?token=NO-DEBE-IR"),
    ]
    .map(|(titulo, url)| crate::musica::podcast::Seguido {
        titulo: titulo.to_owned(),
        url: url.to_owned(),
        ..Default::default()
    })
    .into();
    runtime::preferir(&mut s, |p| {
        p.quiero_ver = Some(ver.id);
        p.por_ver = vec!["Dune".to_owned()];
        p.atajos.insert("buscar".to_owned(), "cmd-j".to_owned());
        p.adultos_fuera = true;
    });
    s
}

/// Como lo apunta la Biblioteca al mirar una carpeta.
fn mirar(store: &undaload_engines::store::Store, carpeta: &Path, archivo: &Path) {
    use std::os::unix::fs::MetadataExt as _;
    let datos = archivo.metadata().expect("archivo");
    let visto = undaload_engines::biblioteca::Visto {
        ruta: archivo.to_owned(),
        tamano: datos.len(),
        modificado: datos.mtime(),
        inodo: datos.ino(),
        ..Default::default()
    };
    let ambito = undaload_engines::store::Ambito::Carpeta(carpeta);
    store.poner_vistos(&ambito, &[visto], 10).expect("índice");
}

/// Una conversación guardada, con el nombre de su archivo.
fn charla(base: &Path, id: &str, dichos: &[&str]) {
    let mensajes: Vec<_> = dichos
        .iter()
        .map(|d| serde_json::json!({ "quien": "Persona", "texto": d, "eco": null }))
        .collect();
    let toda = serde_json::json!({
        "version": 1, "nombre": null, "tocada": 100, "mensajes": mensajes
    });
    let carpeta = base.join("datos").join(crate::conversaciones::CARPETA);
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    std::fs::write(carpeta.join(format!("{id}.json")), toda.to_string()).expect("conversación");
}

fn abierta(s: &mut State, archivo: &Path) -> Traer {
    s.dialogo = None;
    abrir(s, archivo.to_owned());
    hasta_en(s, "leer", DE_SOBRA, &|s| {
        matches!(s.dialogo, Some(Dialogo::TraerCopia(_)))
    });
    let Some(Dialogo::TraerCopia(traer)) = &s.dialogo else {
        unreachable!("abierto");
    };
    Traer::clone(traer)
}

fn traida(s: &mut State) {
    s.aviso = None;
    aplicar(s);
    hasta_en(s, "traer", DE_SOBRA, &|s| dicho(s, "Copia traída"));
}

fn frases(t: &Traer, s: &State) -> String {
    let cambios = t.cambios(&s.preferencias).into_iter();
    cambios.map(|(f, _)| f).collect::<Vec<_>>().join("\n")
}

/// Quien estrena Mac y borra el viejo no pierde nada: va todo, traerlo dos veces no cambia nada y lo de un archivo que
/// aún no está espera a que aparezca.
#[test]
fn lo_que_la_persona_ha_hecho_va_entero_y_se_suma() {
    let base = carpeta("suyo");
    let mut alli = con_lo_suyo(&base.join("alli"));
    charla(&base.join("alli"), "1-1-1", &["hola", "adiós"]);
    let archivo = base.join(format!("mia.{EXTENSION}"));
    guardar_en(&mut alli, archivo.clone(), false, false, true);
    hasta(&mut alli, "guardar", &|s| dicho(s, "Copia guardada"));
    assert!(dicho(&alli, "1 pódcast con tu clave"));
    assert!(dicho(&alli, "lo de adultos se ha quedado fuera"));
    let texto = std::fs::read_to_string(&archivo).expect("copia");
    assert!(!texto.contains("NO-DEBE-IR") && !texto.contains("Tarde"));

    let mut aqui = mac(&base.join("aqui"));
    // Lleva dicho menos: lo que sigue es de la misma.
    charla(&base.join("aqui"), "1-1-1", &["hola"]);
    let traer = abierta(&mut aqui, &archivo);
    assert!(!traer.lleva(Parte::Conversaciones), "solo si se elige");
    let dice = frases(&traer, &aqui);
    for esperado in [
        "Favoritos: 1 más",
        "Colecciones nuevas: 1",
        "Estrellas y datos corregidos: 1",
        "Lo que ya has visto o leído: 1",
        "Subrayados, notas y marcas de 1 libro",
        "Pódcast y emisoras: 1 más",
        "Hay 1 archivo que aún no está aquí",
        "Cambia: tus atajos de teclado",
    ] {
        assert!(dice.contains(esperado), "{esperado}: {dice}");
    }
    assert!(!dice.contains("Conversaciones"), "{dice}");
    let store = aqui.entorno.motores().store().clone();
    assert!(
        store.elementos().expect("lee").is_empty(),
        "solo se ha mirado"
    );

    let charlas = Parte::TODAS
        .iter()
        .position(|p| *p == Parte::Conversaciones);
    alternar(&mut aqui, charlas.expect("parte"));
    traida(&mut aqui);
    let p = &aqui.preferencias;
    assert_eq!(p.por_ver, ["Dune"]);
    assert_eq!(p.atajos["buscar"], "cmd-j");
    assert!(!p.adultos_fuera, "eso se decide en cada Mac");
    let grupos = store.colecciones().expect("lee");
    assert_eq!((grupos.len(), p.quiero_ver), (1, Some(grupos[0].id)));
    assert_eq!(aqui.musica.podcast.seguidos.len(), 1);
    assert_eq!(store.obras().expect("lee")[0].estrellas, Some(5));
    assert_eq!(aqui.vistos.todos().count(), 1, "se ve sin reabrir");
    let guardada = base.join("aqui/datos/conversaciones/1-1-1.json");
    let guardada = std::fs::read_to_string(guardada).expect("conversación");
    assert!(guardada.contains("adiós"));

    // Otra vez no añade nada.
    let antes = store.lo_suyo().expect("lee");
    let traer = abierta(&mut aqui, &archivo);
    let dice = frases(&traer, &aqui);
    assert!(!dice.contains(" más") && !dice.contains("nuevas"), "{dice}");
    traida(&mut aqui);
    assert_eq!(store.lo_suyo().expect("lee"), antes);
    assert_eq!(aqui.musica.podcast.seguidos.len(), 1);

    // El libro llega a otra carpeta, y copiado hoy. En el otro Mac no está este disco.
    std::fs::remove_dir_all(base.join("alli/Libros")).expect("lo de allí");
    let nueva = base.join("aqui/Mis libros");
    std::fs::create_dir_all(&nueva).expect("carpeta");
    let libro = nueva.join("pazos.epub");
    std::fs::write(&libro, "un libro").expect("libro");
    let ayer = std::time::SystemTime::now() - Duration::from_secs(90_000);
    let abierto = std::fs::File::options().write(true).open(&libro);
    abierto.expect("libro").set_modified(ayer).expect("fecha");
    mirar(&store, &nueva, &libro);
    let e = store.elementos().expect("lee").remove(0);
    assert!(e.favorito && !e.falta && e.ruta == libro);
    let clave = crate::visor::clave_de(&libro, e.tamano, e.modificado);
    assert_eq!(store.lecturas().expect("lee")[&clave].parte, 2);
    assert!(store.apuntes(&clave).expect("lee").is_some());
    drop((alli, aqui));
    let _ = std::fs::remove_dir_all(&base);
}

/// Lo que no se marca no se trae, y lo de aquí no se toca.
#[test]
fn se_trae_solo_lo_marcado() {
    let base = carpeta("marcado");
    let mut alli = con_lo_suyo(&base.join("alli"));
    let archivo = base.join(format!("mia.{EXTENSION}"));
    guardar_en(&mut alli, archivo.clone(), false, false, false);
    hasta(&mut alli, "guardar", &|s| dicho(s, "Copia guardada"));
    let mut aqui = mac(&base.join("aqui"));
    let traer = abierta(&mut aqui, &archivo);
    assert!(!traer.trae(Parte::Conversaciones), "no venían");
    for (i, parte) in Parte::TODAS.into_iter().enumerate() {
        if traer.lleva(parte) && parte != Parte::Lectura {
            alternar(&mut aqui, i);
        }
    }
    traida(&mut aqui);
    let suyo = aqui.entorno.motores().store().lo_suyo().expect("lee");
    assert_eq!(suyo.apuntes.len(), 1);
    assert!(suyo.colecciones.is_empty() && suyo.obras.is_empty() && suyo.vistos.is_empty());
    assert!(suyo.archivos.iter().all(|x| x.favorito.is_none()));
    assert!(aqui.musica.podcast.seguidos.is_empty());
    assert!(aqui.preferencias.por_ver.is_empty() && aqui.preferencias.atajos.is_empty());
    drop((alli, aqui));
    let _ = std::fs::remove_dir_all(&base);
}

/// Las de antes no traen lo que la persona había hecho: siguen entrando, y no se ofrece lo que no llevan.
#[test]
fn una_copia_de_la_version_anterior_sigue_entrando() {
    let vieja = serde_json::json!({
        "formato": FORMATO, "version": 1, "descargas": "/Users/otra/Downloads/Undaload",
        "ajustes": { "bajada_kib": 256 }, "series": ["Silo"],
    });
    let copia = leer(vieja.to_string().as_bytes()).expect("se lee");
    let traer = Traer::preparar(copia, std::env::temp_dir(), Vec::new());
    let traidas: Vec<Parte> = Parte::TODAS
        .into_iter()
        .filter(|p| traer.trae(*p))
        .collect();
    assert!(!traidas.contains(&Parte::Biblioteca) && traidas.contains(&Parte::Series));
    let mut p = Preferencias::default();
    p.atajos.insert("buscar".to_owned(), "cmd-j".to_owned());
    traer.juntar(&mut p);
    assert_eq!((p.bajada_kib, p.series.len(), p.atajos.len()), (256, 1, 1));
}

/// Con otra carpeta personal y otra de descargas, cada ruta va a la suya, y ninguna se sale.
#[test]
fn las_rutas_del_otro_mac_son_las_de_aqui() {
    let casa = PathBuf::from(std::env::var_os("HOME").expect("casa"));
    let descargas = casa.join("Bajadas");
    let copia = Copia {
        casa: "/Users/otra".into(),
        descargas: "/Users/otra/Downloads/Undaload".into(),
        ..Copia::default()
    };
    let mut traer = Traer::preparar(copia, descargas.clone(), Vec::new());
    traer.carpetas = vec![("/Volumes/Cine".into(), Some("/Volumes/Nuevo".into()))];
    let mut suyo = Personal::default();
    suyo.base.archivos = [
        "/Users/otra/Downloads/Undaload/Video/a.mkv",
        "/Users/otra/Libros/b.epub",
        "/Volumes/Cine/c.mkv",
        "/Volumes/Otro/d.mkv",
        "/Users/otra/../e.mkv",
    ]
    .map(|r| undaload_engines::store::Archivo {
        ruta: r.into(),
        ..Default::default()
    })
    .into();
    traer.copia = Arc::new(Copia {
        suyo,
        ..Copia::clone(&traer.copia)
    });
    let rutas: Vec<PathBuf> = (traer.lo_marcado().archivos.into_iter())
        .map(|x| x.ruta)
        .collect();
    assert_eq!(
        rutas,
        [
            descargas.join("Video/a.mkv"),
            casa.join("Libros/b.epub"),
            "/Volumes/Nuevo/c.mkv".into(),
            "/Volumes/Otro/d.mkv".into(),
            "/Users/otra/../e.mkv".into(),
        ]
    );
}

/// El cuadro nombra todo lo que va y todo lo que se queda.
#[test]
fn cada_cosa_que_va_o_se_queda_tiene_su_frase() {
    let dichas: HashSet<&str> = Parte::TODAS
        .iter()
        .map(|p| p.que_lleva())
        .chain(que_va::Queda::TODAS.iter().map(|q| q.dicho()))
        .collect();
    assert_eq!(
        dichas.len(),
        Parte::TODAS.len() + que_va::Queda::TODAS.len()
    );
}

fn memoria() -> i64 {
    // SAFETY: `rusage` solo lleva números, y se le pasa una entera.
    let uso = unsafe {
        let mut uso: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &raw mut uso);
        uso
    };
    uso.ru_maxrss >> 20
}

/// El camino entero con lo de años: diez mil obras, dos mil notas y quinientas conversaciones, dos veces.
#[test]
fn a_lo_grande_va_y_vuelve_igual() {
    use undaload_engines::store::{Apunte, Dicha, LoSuyo, Visto};
    let base = carpeta("grande");
    let mut alli = mac(&base.join("alli"));
    let suyo = LoSuyo {
        obras: (0..10_000)
            .map(|i| Dicha {
                clave: format!("cine:obra {i}"),
                titulo: Some(format!("Obra {i}")),
                estrellas: Some(4),
                ..Dicha::default()
            })
            .collect(),
        vistos: (0..10_000)
            .map(|i| {
                let visto = Visto {
                    visto: true,
                    cuando: i,
                    titulo: format!("Obra {i}"),
                    ..Visto::default()
                };
                (format!("cine:obra {i}"), visto)
            })
            .collect(),
        apuntes: (0..2_000)
            .map(|i| Apunte {
                clave: format!("epub:{i}:5"),
                datos: format!(r#"{{"titulo":"Libro {i}","traidos":true}}"#),
                cuando: i,
            })
            .collect(),
        ..LoSuyo::default()
    };
    let sumar = |s: &State| {
        let store = s.entorno.motores().store().clone();
        let suma = store.sumar_lo_suyo(&suyo, &Aqui::default().como(), 1);
        suma.expect("llenar");
    };
    sumar(&alli);
    let largo = "Una respuesta como las de siempre, con su explicación. ".repeat(12);
    // Sin optimizar, taparles las claves a todos tarda minutos.
    let en_serio = !cfg!(debug_assertions);
    let mensajes = if en_serio { 40 } else { 8 };
    for i in 0..500 {
        charla(
            &base.join("alli"),
            &format!("{i}-1-1"),
            &[largo.as_str()].repeat(mensajes),
        );
    }
    let medir = |que: &str, desde: Instant| {
        let tarda = desde.elapsed();
        eprintln!("ida y vuelta · {que}: {tarda:.2?}, {} MB", memoria());
        assert!(!en_serio || tarda.as_secs() < 30, "{que} tarda {tarda:?}");
    };
    let archivo = base.join(format!("mia.{EXTENSION}"));
    let desde = Instant::now();
    guardar_en(&mut alli, archivo.clone(), false, true, true);
    hasta_en(&mut alli, "guardar", DE_SOBRA, &|s| {
        dicho(s, "Copia guardada")
    });
    medir("guardar", desde);
    let pesa = archivo.metadata().expect("copia").len();
    eprintln!("ida y vuelta · la copia pesa {} MB", pesa >> 20);

    let de_alli = alli.entorno.motores().store().lo_suyo().expect("lee");
    let mut aqui = mac(&base.join("aqui"));
    let charlas = Parte::TODAS
        .iter()
        .position(|p| *p == Parte::Conversaciones);
    for vez in ["la primera", "la segunda"] {
        let desde = Instant::now();
        let traer = abierta(&mut aqui, &archivo);
        medir(&format!("mirar {vez}"), desde);
        // El cuadro lo calcula cada vez que se pinta.
        let desde = Instant::now();
        let _ = traer.cambios(&aqui.preferencias);
        assert!(desde.elapsed() < Duration::from_millis(100), "se notaría");
        alternar(&mut aqui, charlas.expect("parte"));
        let desde = Instant::now();
        traida(&mut aqui);
        medir(&format!("traer {vez}"), desde);
        let hay = aqui.entorno.motores().store().lo_suyo().expect("lee");
        assert!(hay == de_alli, "igual que allí, {vez}");
        let suyas = base.join("aqui/datos").join(crate::conversaciones::CARPETA);
        let de_la_copia = crate::conversaciones::para_copia(&suyas).expect("lee");
        assert_eq!(de_la_copia.len(), 500, "{vez}");
        let (faltan, _) =
            crate::conversaciones::que_anaden(&suyas, &traer.copia.suyo.conversaciones);
        assert!(faltan.is_empty(), "{vez}");
    }
    drop((alli, aqui));
    let _ = std::fs::remove_dir_all(&base);
}

/// Si no se puede escribir donde se elige, la que ya hubiera sigue entera y no queda nada a medias.
#[test]
fn si_no_se_puede_guardar_la_de_antes_sigue_ahi() {
    use std::os::unix::fs::PermissionsExt as _;
    let base = carpeta("sin-sitio");
    let mut s = con_lo_suyo(&base.join("alli"));
    let fuera = base.join("disco");
    std::fs::create_dir_all(&fuera).expect("carpeta");
    let archivo = fuera.join(format!("mia.{EXTENSION}"));
    std::fs::write(&archivo, "la de antes").expect("la de antes");
    let modo = |m| std::fs::set_permissions(&fuera, std::fs::Permissions::from_mode(m));
    modo(0o555).expect("permisos");
    guardar_en(&mut s, archivo.clone(), false, false, false);
    hasta(&mut s, "fallar", &|s| {
        s.aviso.as_ref().is_some_and(|a| a.tono.malo())
    });
    modo(0o755).expect("permisos");
    assert_eq!(std::fs::read(&archivo).expect("sigue"), b"la de antes");
    // Lo que dejó a medias una app que se cerró de golpe se va con la siguiente.
    let resto = fuera.join(format!("mia.{EXTENSION}.1.0.tmp"));
    std::fs::write(&resto, "media").expect("resto");
    s.aviso = None;
    guardar_en(&mut s, archivo.clone(), false, false, false);
    hasta(&mut s, "guardar", &|s| dicho(s, "Copia guardada"));
    assert!(!resto.exists() && leer_archivo(&archivo).is_ok());
    assert_eq!(std::fs::read_dir(&fuera).expect("carpeta").count(), 1);
    drop(s);
    let _ = std::fs::remove_dir_all(&base);
}

/// Si algo no cabe al traer, no se da por traída: se dice, y desde el aviso se vuelve a traer.
#[test]
fn si_se_corta_al_traer_se_dice_y_se_puede_seguir() {
    use crate::errores::Lleva;
    let base = carpeta("cortada");
    let mut alli = con_lo_suyo(&base.join("alli"));
    let archivo = base.join(format!("mia.{EXTENSION}"));
    guardar_en(&mut alli, archivo.clone(), false, false, false);
    hasta(&mut alli, "guardar", &|s| dicho(s, "Copia guardada"));

    let rota = crate::base_rota::EnDisco::nuevo("copia-rota");
    let mut aqui = con_entorno(rota.entorno());
    abierta(&mut aqui, &archivo);
    rota.sin_dejar("INSERT ON obras");
    aplicar(&mut aqui);
    hasta(&mut aqui, "fallar", &|s| dicho(s, "no se ha traído entera"));
    let lleva = |s: &State| s.aviso.as_ref().and_then(|a| a.lleva);
    assert_eq!(lleva(&aqui), Some(Lleva::Copia));
    let store = aqui.entorno.motores().store().clone();
    let hay = store.lo_suyo().expect("lee");
    assert!(hay.obras.is_empty() && hay.vistos.is_empty() && hay.colecciones.is_empty());

    rota.dejar();
    aqui.cerrar_aviso();
    seguir(&mut aqui);
    hasta(&mut aqui, "leer", &|s| {
        matches!(s.dialogo, Some(Dialogo::TraerCopia(_)))
    });
    traida(&mut aqui);
    assert_eq!(store.lo_suyo().expect("lee").obras.len(), 1);
    assert_eq!(aqui.musica.podcast.seguidos.len(), 1);

    // Se cierra de golpe a mitad: al volver se dice, una vez.
    empieza(&aqui, &archivo);
    // Se escribe en la fila: la app se abre cuando ya está en el disco.
    let escrito = |s: &State| s.entorno.fin_de_la_fila().recv().expect("la fila");
    escrito(&aqui);
    aqui.aviso = None;
    empezar(&mut aqui);
    assert!(dicho(&aqui, "a medio traer") && lleva(&aqui) == Some(Lleva::Copia));
    assert_eq!(aqui.copia_a_medias.as_deref(), Some(archivo.as_path()));
    escrito(&aqui);
    aqui.aviso = None;
    empezar(&mut aqui);
    assert!(aqui.aviso.is_none());
    drop((alli, aqui));
    let _ = std::fs::remove_dir_all(&base);
}

/// Lo de antes de traer se guarda comprimido y no se borra solo: se ve en Ajustes, se vuelve a ello y se quita lo elegido.
#[test]
fn lo_de_antes_se_ve_se_recupera_y_se_quita_si_se_elige() {
    let base = carpeta("de-antes");
    let mut alli = con_lo_suyo(&base.join("alli"));
    let archivo = base.join(format!("mia.{EXTENSION}"));
    guardar_en(&mut alli, archivo.clone(), false, false, false);
    hasta(&mut alli, "guardar", &|s| dicho(s, "Copia guardada"));
    let mut aqui = mac(&base.join("aqui"));
    runtime::preferir(&mut aqui, |p| p.bajada_kib = 777);
    // Una de antes de comprimirlas sigue valiendo.
    let datos = base.join("aqui/datos");
    std::fs::copy(&archivo, datos.join(de_antes::nombre(1_700_000_000))).expect("vieja");
    std::fs::write(datos.join("antes-de-traer-otra.txt"), "no").expect("ajena");
    abierta(&mut aqui, &archivo);
    traida(&mut aqui);
    hasta(&mut aqui, "ver las que hay", &|s| {
        s.copias_de_antes.len() == 2
    });
    assert_eq!(aqui.preferencias.bajada_kib, 0, "lo traído");
    let nueva = aqui.copias_de_antes[0].clone();
    let bytes = std::fs::read(&nueva.ruta).expect("copia");
    assert!(bytes.starts_with(&[0x1f, 0x8b]) && nueva.ocupa == bytes.len() as u64);

    // Vuelve lo de entonces, y lo traído después se queda.
    de_antes::volver(&mut aqui, &nueva.ruta);
    hasta(
        &mut aqui,
        "leer",
        &|s| matches!(&s.dialogo, Some(Dialogo::TraerCopia(t)) if t.es_de_antes()),
    );
    traida(&mut aqui);
    assert_eq!(aqui.preferencias.bajada_kib, 777);
    let suyo = aqui.entorno.motores().store().lo_suyo().expect("lee");
    assert_eq!(suyo.obras.len(), 1);
    hasta(&mut aqui, "ver las que hay", &|s| {
        s.copias_de_antes.len() == 3
    });

    // Solo se va la elegida.
    let vieja = datos.join(de_antes::nombre(1_700_000_000));
    de_antes::abrir(&mut aqui);
    de_antes::quitar(&mut aqui);
    assert!(
        aqui.dialogo.is_some() && vieja.exists(),
        "sin elegir ninguna, nada"
    );
    de_antes::elegir(&mut aqui, &vieja);
    de_antes::elegir(&mut aqui, &nueva.ruta);
    de_antes::elegir(&mut aqui, &nueva.ruta);
    de_antes::quitar(&mut aqui);
    hasta(&mut aqui, "quitar", &|s| dicho(s, "en la Papelera"));
    assert!(!vieja.exists() && nueva.ruta.exists());
    assert!(datos.join("antes-de-traer-otra.txt").exists());
    assert!(aqui.copias_de_antes.iter().all(|x| x.ruta != vieja));
    drop((alli, aqui));
    let _ = std::fs::remove_dir_all(&base);
}

/// Una que al descomprimirla no acaba nunca se para, y una cortada se dice que está dañada.
#[test]
fn una_comprimida_rara_no_hace_dano() {
    let bueno = serde_json::json!({ "formato": FORMATO, "version": VERSION }).to_string();
    let apretada = de_antes::comprimir(bueno.as_bytes()).expect("comprimir");
    let entera = de_antes::descomprimir(apretada.clone()).expect("descomprimir");
    assert_eq!(entera, bueno.as_bytes());
    assert!(de_antes::descomprimir(apretada[..apretada.len() / 2].to_vec()).is_err());
    assert_eq!(
        de_antes::descomprimir(b"{}".to_vec()).expect("tal cual"),
        b"{}"
    );
}
