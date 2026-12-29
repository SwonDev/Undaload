use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use undaload_engines::store::Elemento as DelIndice;
use undaload_engines::verificacion::Resumen;
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};

use super::*;
use crate::adultos::Adultos;
use crate::biblioteca::Lectura;
use crate::state::Verificacion;

const MAGNET: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Sintel";

fn elemento(id: i64, ruta: &str) -> DelIndice {
    DelIndice {
        id,
        ruta: Path::new("/yo/Undaload").join(ruta),
        en_carpeta: true,
        tamano: 1_000_000,
        anadido: id,
        ..DelIndice::default()
    }
}

fn con(elementos: Vec<DelIndice>) -> State {
    let mut s = State::default();
    let raices = [PathBuf::from("/yo/Undaload")];
    let fichas = elementos
        .into_iter()
        .map(|e| {
            let l = Lectura::de(&e.ruta, e.paquete, &raices);
            Ficha::nueva(e, l)
        })
        .collect();
    s.biblioteca.poner_fichas(Arc::new(fichas));
    s.fuera.motores_leidos = true;
    s.fuera.hay_alguien = || true;
    s
}

fn bajando(id: &str, nombre: &str, progreso: f64) -> Transferencia {
    Transferencia {
        infohash: id.into(),
        nombre: nombre.into(),
        progreso,
        estado: EstadoDescarga::Descargando,
        tamano: Some(1_000_000),
        motor: EngineKind::Rqbit,
        velocidad: Some(1_000),
        restante: Some(300),
        ruta: None,
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    }
}

fn pedido(titulo: &str) -> crate::altas::Pedido {
    crate::altas::Pedido::Resultado {
        titulo: titulo.into(),
        fuente: undaload_sources::source::SourceKind::ALL[0].id().into(),
        categoria: undaload_sources::category::Category::Movies.id().into(),
        infohash: None,
        magnet: Some(MAGNET.into()),
        torrent: None,
        directa: None,
        pagina: None,
        privado: false,
        carpeta: None,
        autor: None,
        licencia: None,
        huella: None,
    }
}

fn pedir(s: &mut State, orden: Orden) -> Respuesta {
    hacer(s, orden, &mut Tx::default())
}

fn salen(s: &mut State) -> Vec<i64> {
    let orden = Orden::Elementos {
        texto: None,
        ids: None,
    };
    let mut ids: Vec<i64> = pedir(s, orden)
        .elementos
        .unwrap()
        .iter()
        .map(|e| e.id)
        .collect();
    ids.sort_unstable();
    ids
}

/// Cada motivo por el que algo no sale, uno a uno, y por todos los caminos.
#[test]
fn lo_reservado_no_sale_por_ningun_sitio() {
    let de = |id: i64, hacer: fn(&mut DelIndice)| {
        let mut e = elemento(id, &format!("Obra {id}.mkv"));
        hacer(&mut e);
        e
    };
    let mut s = con(vec![
        elemento(1, "Metropolis.1927.mkv"),
        de(2, |e| e.adulto = Some(true)),
        de(3, |e| e.privado = true),
        de(4, |e| e.tirado = 7),
        de(5, |e| e.falta = true),
        de(6, |e| e.bajado = true),
        de(7, |e| e.descarga = Some("aa".into())),
        de(8, |e| e.descarga = Some("bb".into())),
        de(9, |e| (e.bajado, e.acceso) = (true, biblioteca::LIMPIO)),
        elemento(10, "XXX/peli xxx.mkv"),
    ]);
    // Aún en la lista: de una se sabe que se pidió en privado y de la otra que es de adultos.
    s.transferencias = vec![bajando("aa", "uno", 100.0), bajando("bb", "dos", 100.0)];
    for id in ["aa", "bb"] {
        s.transferencias
            .iter_mut()
            .for_each(|t| t.estado = EstadoDescarga::Completada);
        s.verificaciones.insert(
            id.into(),
            Verificacion::Hecha(Resumen {
                analizados: 1,
                motores: vec!["ClamAV".into()],
                ..Resumen::default()
            }),
        );
    }
    assert_eq!(salen(&mut s), [1, 7, 8, 9]);
    marcar_privada(&mut s, "aa");
    crate::continuar::marcar_adulta(&mut s, "bb");
    assert_eq!(salen(&mut s), [1, 9]);
    // Ni pidiéndolo por su número.
    for id in 2..=8 {
        let suyo = Orden::Elementos {
            texto: None,
            ids: Some(vec![id]),
        };
        assert_eq!(pedir(&mut s, suyo).elementos, Some(vec![]), "{id}");
        let r = pedir(&mut s, Orden::Abrir { ids: vec![id] });
        assert!(!r.bien, "{id}");
        assert!(!r.dice.contains("Obra"));
    }
}

#[test]
fn ni_el_widget_ni_siri_cuentan_lo_privado() {
    let mut s = con(vec![]);
    s.transferencias = vec![
        bajando("aa", "Sintel.mkv", 50.0),
        bajando("bb", "Peli xxx.mkv", 50.0),
        bajando("cc", "Secreta.mkv", 50.0),
    ];
    marcar_privada(&mut s, "cc");
    let e = Estado::de(&s);
    assert_eq!((e.bajando, e.descargas.len()), (1, 1));
    assert!(e.descargas[0].titulo.starts_with("Sintel"));
    // Igual que si las otras dos no estuvieran.
    let mut sola = con(vec![]);
    sola.transferencias = vec![bajando("aa", "Sintel.mkv", 50.0)];
    let suyo = Estado::de(&sola);
    let cifras = |e: &Estado| (e.avance, e.faltan, e.velocidad, e.en_pausa);
    assert_eq!(cifras(&e), cifras(&suyo));
    assert_eq!(e.frase(), suyo.frase());
    let dice = pedir(&mut s, Orden::QueSeBaja).dice;
    assert!(dice.contains("Sintel") && !dice.contains("otra"), "{dice}");
    let escrito = serde_json::to_string(&e).unwrap();
    for no in ["xxx", "Secreta", "aa", "cc"] {
        assert!(!escrito.contains(no), "{no}: {escrito}");
    }
}

#[test]
fn con_solo_algo_privado_fuera_no_pasa_nada() {
    for estado in [EstadoDescarga::Descargando, EstadoDescarga::Pausada] {
        let mut s = con(vec![]);
        s.transferencias = vec![bajando("cc", "Secreta.mkv", 50.0)];
        s.transferencias[0].estado = estado;
        marcar_privada(&mut s, "cc");
        let (e, nada) = (Estado::de(&s), Estado::de(&con(vec![])));
        assert_eq!(
            Estado {
                cuando: 0.0,
                ..e.clone()
            },
            Estado {
                cuando: 0.0,
                ..nada
            },
            "{estado:?}"
        );
        assert_eq!(e.frase(), "No se está descargando nada");
        let dice = pedir(&mut s, Orden::Pausar).dice;
        assert_eq!(dice, "No se estaba descargando nada");
        let dice = pedir(&mut s, Orden::Seguir { confirmado: true }).dice;
        assert_eq!(dice, "No hay nada en pausa");
    }
}

#[test]
fn sin_nadie_delante_lo_que_gasta_red_se_pregunta_y_con_un_si_se_hace() {
    let mut s = con(vec![]);
    s.fuera.hay_alguien = || false;
    let anadir = |confirmado| Orden::Anadir {
        enlaces: vec![MAGNET.into()],
        confirmado,
    };
    let r = pedir(&mut s, anadir(false));
    assert_eq!(
        r.pregunta.as_deref(),
        Some("¿Descargar «Sintel» con Undaload?")
    );
    assert!(s.altas.is_empty() && s.dialogo.is_none() && !r.bien);
    let r = pedir(&mut s, anadir(true));
    assert!(r.bien && !r.ventana, "{r:?}");
    assert_eq!(s.altas.len(), 1);

    let mut parada = bajando("aa", "Sintel.mkv", 50.0);
    parada.estado = EstadoDescarga::Pausada;
    s.transferencias = vec![parada];
    let r = pedir(&mut s, Orden::Seguir { confirmado: false });
    assert!(r.pregunta.is_some());
    assert_eq!(s.transferencias[0].estado, EstadoDescarga::Pausada);
    assert!(pedir(&mut s, Orden::Seguir { confirmado: true }).bien);
    assert_eq!(s.transferencias[0].estado, EstadoDescarga::Descargando);
    let buscar = |confirmado| Orden::Buscar {
        texto: "Metrópolis".into(),
        confirmado,
    };
    assert!(pedir(&mut s, buscar(false)).pregunta.is_some());
    assert!(s.busqueda.is_none());
    // Parar no gasta nada: no se pregunta.
    assert!(pedir(&mut s, Orden::Pausar).pregunta.is_none());
    assert_eq!(s.transferencias[0].estado, EstadoDescarga::Pausada);
}

#[test]
fn anadir_desde_fuera_no_mueve_a_quien_esta_usando_la_ventana() {
    let mut s = con(vec![]);
    s.pantalla = Pantalla::Fuentes;
    let r = pedir(
        &mut s,
        Orden::Anadir {
            enlaces: vec![MAGNET.into()],
            confirmado: false,
        },
    );
    assert_eq!(r.dice, "Descargando «Sintel»");
    assert_eq!(s.pantalla, Pantalla::Fuentes);
    // Con otro cuadro delante, se le suma al que toca y decide ella.
    s.abrir(Dialogo::Ayuda);
    let r = pedir(
        &mut s,
        Orden::Anadir {
            enlaces: vec![MAGNET.replace("0123", "4567")],
            confirmado: false,
        },
    );
    assert!(r.ventana);
    assert_eq!(s.altas.len(), 1);
}

#[test]
fn un_navegador_propone_y_no_baja_ni_senala_archivos_ni_lleva_claves() {
    let mut s = con(vec![]);
    let proponer = |e: &str| Orden::Proponer {
        enlaces: vec![e.into()],
    };
    let r = pedir(&mut s, proponer(MAGNET));
    assert!(r.bien && r.ventana && s.altas.is_empty());
    assert!(matches!(&s.dialogo, Some(Dialogo::Anadir { texto, .. }) if texto.text == MAGNET));
    s.dialogo = None;
    for no in [
        "/Users/yo/cosa.torrent",
        "https://yo:secreta@a.example/x.torrent",
        "https://yo@a.example/",
        "javascript:alert(1)",
        "nada",
    ] {
        let r = pedir(&mut s, proponer(no));
        assert!(!r.bien && s.dialogo.is_none(), "{no}");
        assert!(!r.dice.contains("secreta"));
    }
    // La lista de un vídeo llega con su página y su título detrás: no se enseñan, pero se le dan a quien la baja.
    let lista = "https://a.example/hls/master.m3u8?t=1#undaload=%7B%22pagina%22%3A%22https%3A%2F%2Fb.example%2F%40yo%22%7D";
    assert!(pedir(&mut s, proponer(lista)).bien);
    let limpia = "https://a.example/hls/master.m3u8?t=1";
    assert!(matches!(&s.dialogo, Some(Dialogo::Anadir { texto, .. }) if texto.text == limpia));
    // De la página, solo de qué web es.
    let sabido = crate::paginas::con_lo_sabido(&s, limpia);
    assert!(sabido.starts_with(&format!("{limpia}#undaload=")) && sabido.contains("b.example"));
    assert!(!sabido.contains("yo"), "{sabido}");
    // Una arroba más adelante es de la dirección, no de una clave.
    assert!(!con_clave("https://a.example/@canal/video"));
}

#[test]
fn esta_noche_solo_elige_sola_si_esta_claro_que_obra_es() {
    let obra = |titulo: &str| {
        let (mut r, _) = crate::altas::resultado_de(pedido(titulo)).unwrap();
        r.hit.size = Some(1_000_000);
        r
    };
    let clara = [obra("Metropolis 1927 1080p"), obra("Metropolis 1927 720p")];
    for dicho in ["metropolis", "Metrópolis", "metropolis 1927"] {
        assert!(la_obra_que_se_pide(dicho, &clara).is_some(), "{dicho}");
    }
    let dudosa = [obra("Metropolis 1927 1080p"), obra("Metropolis 2001 1080p")];
    assert!(la_obra_que_se_pide("metropolis", &dudosa).is_none());
    assert!(la_obra_que_se_pide("metropolis 2001", &dudosa).is_some());
    assert!(la_obra_que_se_pide("otra", &clara).is_none());

    let mut s = con(vec![]);
    let orden = |confirmado| Orden::EstaNoche {
        texto: "metropolis".into(),
        confirmado,
    };
    s.fuera.hay_alguien = || false;
    assert!(pedir(&mut s, orden(false)).pregunta.is_some());
    assert!(s.busqueda.is_none());
    // Con la búsqueda acabada: de la dudosa se pregunta y de la clara se deja bajando.
    for (hay, entran) in [(&dudosa, 0), (&clara, 1)] {
        s.busqueda = Some(crate::state::Busqueda {
            id: 7,
            texto: "metropolis".into(),
            ..Default::default()
        });
        s.resultados = hay.to_vec();
        s.fuera.para_esta_noche = Some(7);
        assert!(dejar_para_esta_noche(&mut s));
        assert_eq!(s.preferencias.noche.citas.len(), entran);
        assert!(s.fuera.para_esta_noche.is_none());
    }
    // Si mientras tanto se busca otra cosa, no se deja nada.
    s.fuera.para_esta_noche = Some(6);
    assert!(!dejar_para_esta_noche(&mut s) && s.fuera.para_esta_noche.is_none());
}

#[test]
fn cada_pieza_solo_puede_lo_suyo() {
    let todas = [
        Orden::Buscar {
            texto: "x".into(),
            confirmado: false,
        },
        Orden::QueSeBaja,
        Orden::Pausar,
        Orden::Abrir { ids: vec![1] },
        Orden::Proponer { enlaces: vec![] },
        Orden::Ofrecer {
            enlace: String::new(),
            tamano: None,
        },
        Orden::Privada { puesto: false },
    ];
    let puede = |p: Pieza| todas.each_ref().map(|o| o.la_puede_dar(p));
    assert_eq!(
        puede(Pieza::Atajos),
        [true, true, true, true, false, false, false]
    );
    assert_eq!(
        puede(Pieza::Panel),
        [false, false, true, false, false, false, true]
    );
    assert_eq!(
        puede(Pieza::Safari),
        [false, false, false, false, true, false, false]
    );
    assert_eq!(
        puede(Pieza::Navegador),
        [false, false, false, false, true, true, false]
    );
}

/// Desde el Centro de control se dice cómo ha de quedar: repetirlo no lo deshace.
#[test]
fn el_modo_tranquilo_y_la_privada_quedan_como_se_pide() {
    let mut s = con(vec![]);
    for puesto in [true, true, false, false] {
        assert!(pedir(&mut s, Orden::Tranquilo { puesto }).bien);
        assert!(pedir(&mut s, Orden::Privada { puesto }).bien);
        let e = Estado::de(&s);
        assert_eq!((e.tranquilo, e.privada), (puesto, puesto));
        assert_eq!((s.tranquilo, s.preferencias.privada), (puesto, puesto));
    }
}

#[test]
fn de_lo_que_se_sigue_se_cuenta_lo_que_sale_hoy_y_lo_de_adultos_no() {
    let mut s = con(vec![]);
    assert_eq!(
        Estado::de(&s).hoy,
        None,
        "sin seguir nada no hay nada que decir"
    );
    let hoy = biblioteca::averiguar::hoy();
    let serie = |fecha: &str| undaload_sources::fichas::Serie {
        nombre: String::new(),
        url: String::new(),
        estreno: None,
        sigue: true,
        clase: String::new(),
        temporadas: vec![undaload_sources::fichas::TemporadaPublica {
            numero: 2,
            episodios: vec![undaload_sources::entera::Episodio {
                numero: 5,
                fecha: fecha.into(),
                titulo: String::new(),
            }],
        }],
        corrida: false,
        cuenta: String::new(),
        generos: Vec::new(),
        nota: None,
        minutos: None,
    };
    s.preferencias.series = ["Caminandes", "Otra", "Peli xxx"].map(str::to_owned).into();
    {
        let mut registro = crate::seguidos::abrir(&s.entorno.seguidos);
        registro.publicas.poner("Caminandes", serie(&hoy));
        registro.publicas.poner("Otra", serie("2999-01-01"));
        registro.publicas.poner("Peli xxx", serie(&hoy));
    }
    let suyo = Estado::de(&s).hoy.expect("se siguen dos");
    assert_eq!(suyo.dia, hoy);
    let salen: Vec<_> = suyo
        .salen
        .iter()
        .map(|e| (e.titulo.as_str(), e.cual.as_str()))
        .collect();
    assert_eq!(salen, [("Caminandes", "T2 · E5")]);
    s.preferencias.series = vec!["Peli xxx".into()];
    assert_eq!(Estado::de(&s).hoy, None);
}

/// Lo que escriben las piezas de Swift es lo que aquí se entiende, y al revés.
#[test]
fn se_habla_igual_a_los_dos_lados() {
    let swift = [
        include_str!("../../../../macos/comun/Pausa.swift"),
        include_str!("../../../../macos/atajos/Atajos.swift"),
        include_str!("../../../../macos/safari/Safari.swift"),
        include_str!("../../../../macos/panel/Panel.swift"),
    ]
    .concat();
    for (nombre, resto) in [
        ("buscar", r#","texto":"a""#),
        ("anadir", r#","enlaces":["a"]"#),
        ("proponer", r#","enlaces":["a"]"#),
        ("que_se_baja", ""),
        ("pausar", r#","confirmado":true"#),
        ("seguir", r#","confirmado":true"#),
        ("elementos", ""),
        ("elementos", r#","ids":[1]"#),
        ("abrir", r#","ids":[1]"#),
        ("esta_noche", r#","texto":"a""#),
        ("tranquilo", r#","puesto":true"#),
        ("privada", r#","puesto":false"#),
    ] {
        assert!(swift.contains(&format!("\"{nombre}\"")), "{nombre}");
        let texto = format!(r#"{{"hacer":"{nombre}"{resto}}}"#);
        serde_json::from_str::<Orden>(&texto).unwrap_or_else(|e| panic!("{texto}: {e}"));
    }
    let estado = serde_json::to_value(Estado::default()).unwrap();
    let suyo = include_str!("../../../../macos/comun/Estado.swift");
    for campo in estado.as_object().unwrap().keys() {
        let mut partes = campo.split('_');
        let camello = partes.next().unwrap().to_owned()
            + &partes
                .map(|p| p[..1].to_uppercase() + &p[1..])
                .collect::<String>();
        assert!(suyo.contains(&format!("var {camello}:")), "{camello}");
    }
    let permisos = include_str!("../../../../macos/permisos.plist");
    assert!(permisos.contains("/Library/Application Support/Undaload/fuera/"));
    assert!(!permisos.contains("application-groups"));
}

/// El canal de verdad, con la app contestando.
#[test]
fn por_el_canal_solo_entra_quien_trae_la_clave_y_es_de_la_casa() {
    let carpeta = std::env::temp_dir().join(format!("undaload-canal-{}", std::process::id()));
    canal::carpeta(&carpeta).unwrap();
    let mut s = con(vec![]);
    let abrir = |s: &State, portero: canal::Portero| {
        canal::abrir(&s.entorno.asa(), &carpeta, s.entorno.buzon(), portero).unwrap()
    };
    let hablar = |s: &mut State, texto: String| -> String {
        let donde: serde_json::Value =
            serde_json::from_slice(&std::fs::read(carpeta.join("canal.json")).unwrap()).unwrap();
        let texto = texto.replace("CLAVE", donde["clave"].as_str().unwrap());
        let puerto = donde["puerto"].as_u64().unwrap() as u16;
        let hilo = std::thread::spawn(move || {
            let mut c = TcpStream::connect(("127.0.0.1", puerto)).unwrap();
            c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            // Al que no se escucha se le puede cortar a la mitad.
            let _ = c.write_all(texto.as_bytes());
            let mut vuelta = String::new();
            let _ = BufReader::new(c).read_line(&mut vuelta);
            vuelta
        });
        let limite = Instant::now() + Duration::from_secs(15);
        while !hilo.is_finished() && Instant::now() < limite {
            runtime::poll(s, 0.0, &mut Tx::default());
            std::thread::sleep(Duration::from_millis(5));
        }
        hilo.join().unwrap()
    };
    let pregunta = r#"{"clave":"CLAVE","orden":{"hacer":"que_se_baja"}}"#.to_owned() + "\n";

    let canal = abrir(&s, |_, _| Ok(Pieza::Atajos));
    use std::os::unix::fs::PermissionsExt as _;
    let modo = |r: &Path| std::fs::metadata(r).unwrap().permissions().mode() & 0o777;
    assert_eq!(modo(&carpeta.join("canal.json")), 0o600);
    assert_eq!(modo(&carpeta), 0o700);
    let vuelta = hablar(&mut s, pregunta.clone());
    assert!(vuelta.contains("No se está descargando nada"), "{vuelta}");
    // Sin la clave no hay ni un «no».
    for mudo in [
        pregunta.replace("CLAVE", "otra"),
        "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n".to_owned(),
        "{}\n".to_owned(),
        "x".repeat(300 << 10) + "\n",
    ] {
        assert_eq!(hablar(&mut s, mudo), "");
    }
    let rara = pregunta.replace("que_se_baja", "borrar_todo");
    assert!(hablar(&mut s, rara).contains("no entiende"));
    drop(canal);
    assert!(!carpeta.join("canal.json").exists());

    let canal = abrir(&s, |_, _| Ok(Pieza::Safari));
    assert!(hablar(&mut s, pregunta.clone()).contains("no entiende"));
    drop(canal);
    let canal = abrir(&s, |_, _| Err("no es una pieza de la app"));
    assert_eq!(hablar(&mut s, pregunta), "");
    drop(canal);
    std::fs::remove_dir_all(carpeta).unwrap();
}

#[test]
fn se_dice_lo_que_ha_pasado_con_cada_enlace() {
    let mut s = con(vec![]);
    let orden = |enlaces: &[&str]| Orden::Anadir {
        enlaces: enlaces.iter().map(|e| (*e).to_owned()).collect(),
        confirmado: true,
    };
    let otro = MAGNET.replace("0123", "4567");
    assert_eq!(pedir(&mut s, orden(&[MAGNET])).dice, "Descargando «Sintel»");
    assert_eq!(pedir(&mut s, orden(&[MAGNET])).dice, "Ya tienes «Sintel»");
    let dice = pedir(&mut s, orden(&[MAGNET, &otro])).dice;
    assert_eq!(dice, "Descargando 1 de 2 enlaces");
    // Una que falló se vuelve a pedir, y no es que ya se tenga.
    s.altas.get_mut(MAGNET).unwrap().fallo = Some("sin red".into());
    assert_eq!(pedir(&mut s, orden(&[MAGNET])).dice, "Descargando «Sintel»");
}

/// En privado, un torrent que mandan otra app, un atajo o la extensión no entra hasta que la persona lee en el cuadro que no
/// va por Tor. Lo de una web va por él, y no espera.
#[test]
fn en_privado_un_enlace_de_otro_programa_espera_en_su_cuadro() {
    const PAGINA: &str = "https://v.example/watch?v=faro";
    for (enlace, espera) in [(MAGNET, true), (PAGINA, false)] {
        let mut s = con(vec![]);
        s.preferencias.privada = true;
        let orden = Orden::Anadir {
            enlaces: vec![enlace.to_owned()],
            confirmado: true,
        };
        let dice = pedir(&mut s, orden).dice;
        assert_eq!(dice == "Te espera en Undaload", espera, "{enlace}: {dice}");
        if !espera {
            continue;
        }
        assert!(s.altas.is_empty(), "se ha pedido solo: {enlace}");
        let suyo = |d: &crate::state::Dialogo| matches!(d, crate::state::Dialogo::Anadir { texto, .. } if texto.text == enlace);
        assert!(s.dialogo.as_ref().is_some_and(suyo));
    }
}

/// El motor puede enseñarla en su lista antes de que se sepa que es la que se pidió.
#[test]
fn lo_reservado_no_se_nombra_ni_mientras_entra() {
    let mut s = con(vec![]);
    s.transferencias = vec![bajando("vieja", "Metropolis.mkv", 50.0)];
    s.preferencias.privada = true;
    pedir(
        &mut s,
        Orden::Anadir {
            enlaces: vec![MAGNET.into()],
            confirmado: true,
        },
    );
    crate::runtime::anadir(&mut s);
    s.preferencias.privada = false;
    s.transferencias.push(bajando("nueva", "Secreta.mkv", 0.0));
    let titulos = |s: &State| -> Vec<String> {
        Estado::de(s)
            .descargas
            .into_iter()
            .map(|d| d.titulo)
            .collect()
    };
    assert_eq!(titulos(&s).len(), 1);
    // De una lista entran varias y ninguna se nombra después.
    for id in ["nueva", "otra"] {
        enterarse(&mut s, Noticia::Entra(MAGNET.into(), id.into()));
    }
    s.altas.clear();
    s.transferencias.push(bajando("otra", "Tambien.mkv", 0.0));
    assert_eq!(titulos(&s).len(), 1);
}

#[test]
fn lo_que_salio_de_una_busqueda_privada_lo_es_aunque_ya_se_haya_apagado() {
    let mut s = con(vec![]);
    s.pantalla = Pantalla::Buscar;
    assert!(!es_en_privado(&s, "x"));
    let (resultado, _) = crate::altas::resultado_de(pedido("Secreta")).unwrap();
    let clave = resultado.clave();
    s.resultados = vec![resultado];
    s.busqueda = Some(crate::state::Busqueda {
        privada: true,
        ..Default::default()
    });
    assert!(es_en_privado(&s, &clave));
    assert!(!es_en_privado(&s, "otra"));
}

/// Con la Biblioteca llena, decidir qué sale no puede parar la ventana.
#[test]
fn con_diez_mil_archivos_y_dos_mil_descargas_se_decide_en_un_suspiro() {
    let mut s = con((0..10_000)
        .map(|i| {
            let mut e = elemento(i, &format!("Obra {i}.mkv"));
            e.descarga = (i % 2 == 0).then(|| format!("d{}", i % 2_000));
            e
        })
        .collect());
    s.transferencias = (0..2_000)
        .map(|i| bajando(&format!("d{i}"), &format!("Obra {i}.mkv"), 50.0))
        .collect();
    let mirar = |s: &State| {
        let filas = biblioteca::filas_por_id(s);
        let fichas = s.biblioteca.fichas.iter();
        fichas.filter(|f| se_puede_ensenar(s, &filas, f)).count()
    };
    // La primera vez se leen los nombres, que luego se recuerdan.
    mirar(&s);
    let antes = Instant::now();
    assert_eq!(mirar(&s), 5_000);
    let tarda = antes.elapsed();
    println!("decidir qué sale: {tarda:?}");
    assert!(tarda < Duration::from_millis(400), "{tarda:?}");
}

/// Lo que solo hace pensar que es de adultos se ve en la app, pero fuera no se nombra.
#[test]
fn con_la_duda_no_se_nombra_fuera() {
    let mut s = con(vec![
        elemento(1, "Metropolis (1927).mkv"),
        elemento(2, "Naked (1993).mkv"),
    ]);
    s.transferencias = vec![
        bajando("a", "Nosferatu (1922).mkv", 10.0),
        bajando("b", "Horny in January.mp4", 10.0),
    ];
    let dichos = Estado::de(&s).descargas;
    assert_eq!(dichos.len(), 1, "{dichos:?}");
    let salen = |s: &State| {
        let filas = biblioteca::filas_por_id(s);
        let fichas = s.biblioteca.fichas.iter();
        fichas.filter(|f| se_puede_ensenar(s, &filas, f)).count()
    };
    assert_eq!(salen(&s), 1);
    // Si la persona dice que no lo es, sale.
    for f in Arc::make_mut(&mut s.biblioteca.fichas) {
        Arc::make_mut(f).e.adulto = Some(false);
    }
    assert_eq!(salen(&s), 2);
}

/// Se enciende aparte, y ni el candado puesto ni lo pedido en privado lo dejan pasar.
#[test]
fn lo_de_adultos_se_nombra_fuera_solo_si_se_enciende() {
    let mut s = con(vec![
        elemento(1, "Metropolis (1927).mkv"),
        {
            let mut e = elemento(2, "Una obra.mkv");
            e.adulto = Some(true);
            e
        },
        {
            let mut e = elemento(3, "Otra obra.mkv");
            (e.adulto, e.privado) = (Some(true), true);
            e
        },
    ]);
    s.transferencias = vec![
        bajando("a", "Nosferatu (1922).mkv", 10.0),
        bajando("b", "Un título.mp4", 10.0),
        bajando("c", "Otro título.mp4", 10.0),
    ];
    crate::continuar::marcar_adulta(&mut s, "b");
    crate::continuar::marcar_adulta(&mut s, "c");
    marcar_privada(&mut s, "c");
    let cuantos = |s: &mut State| (salen(s).len(), Estado::de(s).descargas.len());
    let nombrada =
        |s: &State| crate::avisos_del_mac::discreto(s, "b", "Un título.mp4") == "Un título.mp4";
    // Que se vea mezclado dentro no cambia nada fuera.
    crate::adultos::elegir(&mut s, Adultos::ConLoDemas);
    assert_eq!(cuantos(&mut s), (1, 1));
    assert!(!nombrada(&s));
    crate::adultos::alternar_fuera(&mut s);
    assert_eq!(cuantos(&mut s), (2, 2), "lo privado sigue sin salir");
    assert!(nombrada(&s));
    s.preferencias.con_candado = true;
    assert_eq!(cuantos(&mut s), (1, 1), "con el candado puesto, no");
    assert!(!nombrada(&s));
    s.preferencias.con_candado = false;
    crate::adultos::elegir(&mut s, Adultos::NoEnsenarlo);
    assert_eq!(cuantos(&mut s), (1, 1));
}

#[test]
fn recien_abierta_espera_a_saber_que_hay() {
    let mut s = con(vec![]);
    s.fuera.motores_leidos = false;
    let (vuelta, mut espera) = tokio::sync::oneshot::channel();
    recibir(
        &mut s,
        Pedido {
            orden: Orden::QueSeBaja,
            vuelta,
        },
    );
    latir(&mut s, &mut Tx::default());
    assert!(espera.try_recv().is_err());
    motores_leidos(&mut s);
    latir(&mut s, &mut Tx::default());
    assert!(espera.try_recv().unwrap().bien);
}

#[test]
fn lo_pedido_en_privado_se_apunta_al_darlo_de_alta() {
    let mut s = con(vec![]);
    s.preferencias.privada = true;
    runtime::pegar_pedido(&mut s, MAGNET);
    runtime::anadir(&mut s);
    assert!(s.fuera.privadas.contains(MAGNET));
    aceptada(&mut s, MAGNET, "aa");
    s.entorno.fin_de_la_fila().recv().unwrap();
    let guardadas = s.entorno.motores().store().privadas().unwrap();
    assert!(guardadas.contains("aa") && guardadas.contains(MAGNET));
}

/// Un modelo son varias descargas y la carpeta vigilada recoge las suyas: ninguna viene de un alta.
#[test]
fn lo_que_entra_sin_alta_en_privado_tampoco_se_nombra() {
    let mut s = con(vec![]);
    s.transferencias = vec![bajando("vieja", "Metropolis.mkv", 50.0)];
    s.preferencias.privada = true;
    s.fuera.motores_leidos = false;
    assert_eq!(lo_que_habia(&s), None, "al abrir, todo es de antes");
    motores_leidos(&mut s);
    let habia = lo_que_habia(&s).expect("se sabe");
    let de_casa = format!("{DE_CASA}1");
    s.entorno
        .motores()
        .store()
        .registrar_compartido_propio("mia", None, None)
        .unwrap();
    for (id, nombre) in [
        ("nueva", "Secreta.gguf"),
        ("mia", "Mia.zip"),
        (&de_casa, "De Marta.zip"),
    ] {
        s.transferencias.push(bajando(id, nombre, 1.0));
    }
    al_listar(&mut s, &habia);
    s.preferencias.privada = false;
    let dichos: Vec<String> = Estado::de(&s)
        .descargas
        .into_iter()
        .map(|d| d.titulo)
        .collect();
    assert_eq!(dichos.len(), 3, "{dichos:?}");
    assert!(!dichos.iter().any(|d| d.contains("Secreta")), "{dichos:?}");
    assert_eq!(lo_que_habia(&s), None, "sin ella no hay nada que marcar");
}

#[test]
fn la_copia_que_sustituye_a_otra_es_igual_de_reservada() {
    let mut s = con(vec![]);
    marcar_privada(&mut s, "privada");
    crate::continuar::marcar_adulta(&mut s, "adulta");
    for de in ["privada", "adulta", "cualquiera"] {
        heredar(&mut s, de, &format!("otra {de}"));
    }
    assert!(s.fuera.privadas.contains("otra privada"));
    assert!(crate::continuar::se_pidio_de_adultos(&s, "otra adulta"));
    assert!(
        !s.fuera.privadas.contains("otra adulta") && !s.fuera.privadas.contains("otra cualquiera")
    );
    assert!(!crate::continuar::se_pidio_de_adultos(
        &s,
        "otra cualquiera"
    ));
}
