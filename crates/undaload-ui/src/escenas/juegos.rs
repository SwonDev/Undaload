//! Escenas de Juegos: el escaparate, la lista y la ficha en cada estado. Los juegos y las portadas son
//! inventados.

use undaload_engines::desinstalar::Impedimento;
use undaload_engines::verificacion::Resumen;
use undaload_engines::windows::arreglos::{Ajuste, Apunte, Fue, Sintoma};
use undaload_engines::windows::comun::Componente;
use undaload_engines::windows::intentos::{Cambio, Receta};
use undaload_engines::windows::recorrido::{Duda, Fin, Medidas, Motivo, Puesto};
use undaload_engines::windows::{Causa, Firmante, Grafico};
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};
use undaload_reproductor::Imagen;
use undaload_sources::abierto::Proyecto;
use undaload_sources::idioma::Idioma;
use undaload_sources::juego::{Encaje, Juego, Partida, Permiso, Pieza, Regalo};
use undaload_sources::{Category, SourceKind};

use super::{con_busqueda, equipo, resultado};
use crate::caratulas;
use crate::consultor;
use crate::de_windows::{Fase, Pregunta};
use crate::desinstalar::{Paso, Quitable, Visto};
use crate::juegos::Escaparate;
use crate::jugar;
use crate::state::{Dialogo, Pantalla, Respuesta, Resultado, State, Verificacion};

/// Una portada de mentira: un degradado que sale de su título, con una luna y un horizonte.
pub(super) fn portada(s: &mut State, titulo: &str) -> String {
    const ANCHO: u32 = 192;
    const ALTO: u32 = 120;
    let semilla = titulo
        .bytes()
        .fold(7_u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    let tono = |n: u32| ((semilla >> n) & 0x7f) as f32;
    let (cielo, suelo) = (
        [tono(0) + 20.0, tono(5) + 30.0, tono(11) + 90.0],
        [tono(3) + 90.0, tono(9) + 60.0, tono(14) + 40.0],
    );
    let (luna_x, luna_y) = ((semilla % 110 + 40) as f32, (semilla % 30 + 26) as f32);
    let mut rgb = Vec::with_capacity((ANCHO * ALTO * 3) as usize);
    for y in 0..ALTO {
        for x in 0..ANCHO {
            let (fx, fy) = (x as f32, y as f32);
            let monte = 78.0 + 14.0 * ((fx + tono(2)) * 0.045).sin() + 5.0 * (fx * 0.13).sin();
            let parte = fy / ALTO as f32;
            let de_luna = (fx - luna_x).hypot(fy - luna_y) < 13.0;
            for c in 0..3 {
                let v = if fy > monte {
                    cielo[c] * 0.35
                } else if de_luna {
                    238.0
                } else {
                    cielo[c] * (1.0 - parte) + suelo[c] * parte
                };
                rgb.push(v.clamp(0.0, 255.0) as u8);
            }
        }
    }
    let url = format!("https://img.itch.zone/muestra/{semilla:08x}.png");
    let imagen = Imagen {
        ancho: ANCHO,
        alto: ALTO,
        rgb,
    };
    let clave = caratulas::clave_de_fuera(&url);
    s.caratulas.poner_de_muestra(&clave, Some(&imagen));
    url
}

fn juego(s: &mut State, titulo: &str, source: SourceKind, mib: u64, ficha: Juego) -> Resultado {
    let mut r = resultado(titulo, source, Category::Games, 0, 0);
    r.hit.infohash = None;
    r.hit.magnet = None;
    r.hit.seeders = None;
    r.hit.leechers = None;
    r.hit.size = (mib > 0).then_some(mib << 20);
    r.hit.source_url = Some(format!("https://autora.itch.io/{}", titulo.len()));
    r.hit.idioma = match ficha.idioma.as_deref() {
        Some("Español") => Idioma::Castellano,
        Some("Inglés") => Idioma::Ingles,
        _ => Idioma::NoDice,
    };
    let caratula = portada(s, titulo);
    r.juego = Some(Juego {
        caratula: Some(caratula),
        ..ficha
    });
    r
}

fn aventura(s: &mut State, titulo: &str, idioma: Option<&str>, mib: u64) -> Resultado {
    let pieza = Pieza {
        nombre: "juego.zip".to_owned(),
        url: format!(
            "https://downloads.scummvm.org/frs/extras/{}/juego.zip",
            titulo.len()
        ),
        tamano: Some(mib << 20),
        sha256: format!("{:064x}", titulo.len()),
    };
    juego(
        s,
        titulo,
        SourceKind::DE_MUESTRA_DE_JUEGOS,
        mib,
        Juego {
            genero: Some("Aventura gráfica".to_owned()),
            temas: vec!["aventura gráfica faro".to_owned()],
            idioma: idioma.map(str::to_owned),
            edicion: Some("En CD, con voces"),
            permiso: Permiso::Dado("Gratuito, cedido por sus autores".to_owned()),
            graficos: Some("Los mismos: se reparte el juego entero".to_owned()),
            encaje: Encaje::Funciona,
            partida: Some(Partida {
                piezas: vec![pieza],
                idioma: "es".to_owned(),
            }),
            ..Juego::default()
        },
    )
}

fn regalo(
    s: &mut State,
    titulo: &str,
    tienda: &'static str,
    horas: i64,
    encaje: Encaje,
) -> Resultado {
    let hasta = consultor::ahora() + horas * 3_600;
    juego(
        s,
        titulo,
        SourceKind::Tiendas,
        0,
        Juego {
            permiso: Permiso::EnSuTienda,
            encaje,
            regalo: Some(Regalo { tienda, hasta }),
            ..Juego::default()
        },
    )
}

fn en_escaparate(s: &mut State, escaparate: Escaparate) {
    equipo(s);
    s.categoria = Some(Category::Games);
    s.escaparate = Escaparate {
        pedido: Some(std::time::Instant::now()),
        ..escaparate
    };
}

const AVENTURAS: [(&str, Option<&str>, u64); 7] = [
    ("El faro de la niebla", Some("Español"), 66),
    ("La posada del último tren", Some("Español"), 2),
    ("Mareas de papel", Some("Español"), 98),
    ("The Clockmaker's Island", Some("Inglés"), 107),
    ("Cosmos & Compañía", None, 7),
    ("Nieve en el tejado", Some("Italiano, Alemán"), 15),
    ("Tres llaves", Some("Inglés"), 9),
];

pub(super) fn escaparate(s: &mut State) {
    let jugables = AVENTURAS
        .map(|(titulo, idioma, mib)| aventura(s, titulo, idioma, mib))
        .to_vec();
    let regalos = vec![
        regalo(s, "Jardines de Marte", "Epic Games", 13, Encaje::NoConsta),
        regalo(
            s,
            "Bahía pirata",
            "Epic Games",
            24 * 6,
            Encaje::SegunSuAutor,
        ),
        regalo(s, "Rally de medianoche", "Epic Games", 24 * 9, Encaje::No),
    ];
    en_escaparate(
        s,
        Escaparate {
            regalos: Some(Ok(regalos)),
            jugables: Some(Ok(jugables)),
            ..Escaparate::default()
        },
    );
}

pub(super) fn cargando(s: &mut State) {
    en_escaparate(s, Escaparate::default());
}

pub(super) fn vacio(s: &mut State) {
    en_escaparate(
        s,
        Escaparate {
            regalos: Some(Ok(vec![])),
            jugables: Some(Ok(vec![])),
            ..Escaparate::default()
        },
    );
}

pub(super) fn sin_red(s: &mut State) {
    let fallo = || Some(Err("No se pudo conectar".to_owned()));
    en_escaparate(
        s,
        Escaparate {
            regalos: fallo(),
            jugables: fallo(),
            ..Escaparate::default()
        },
    );
}

const LARGO: &str = "Las extraordinarias y verídicas aventuras del capitán Bartolomé de las Mareas y su \
                     tripulación de gatos contra el reloj del fin del mundo: edición definitiva";
const SIN_ESPACIOS: &str =
    "Superaventurainterminabledelosmaresdelsurediciondecoleccionistaremasterizada";

/// Los peores nombres, sin portada y sin un solo dato.
pub(super) fn largo(s: &mut State) {
    let mut lista = vec![
        aventura(
            s,
            LARGO,
            Some("Español, Inglés, Francés, Italiano, Alemán, Polaco"),
            860,
        ),
        aventura(s, SIN_ESPACIOS, Some("Español"), 12_345),
        aventura(s, "Y", None, 0),
    ];
    for r in &mut lista {
        if let Some(j) = &mut r.juego {
            j.caratula = None;
        }
    }
    let mut regalos = vec![regalo(s, LARGO, "Epic Games", 2, Encaje::NoConsta)];
    regalos[0].hit.source_url = None;
    en_escaparate(
        s,
        Escaparate {
            regalos: Some(Ok(regalos)),
            jugables: Some(Ok(lista)),
            ..Escaparate::default()
        },
    );
}

/// Una búsqueda en Juegos con algo de cada clase.
pub(super) fn resultados(s: &mut State) {
    let mut lista = vec![
        aventura(s, "El faro de la niebla", Some("Español"), 66),
        regalo(s, "Faro del norte", "Epic Games", 13, Encaje::NoConsta),
        juego(
            s,
            "Un faro para dos",
            SourceKind::ItchIo,
            0,
            Juego {
                genero: Some("Puzles".to_owned()),
                idioma: Some("Español".to_owned()),
                permiso: Permiso::Dado("Gratis en la página de su autor".to_owned()),
                encaje: Encaje::SegunSuAutor,
                ..Juego::default()
            },
        ),
        juego(
            s,
            "Faro 1987 (disquete)",
            SourceKind::InternetArchive,
            1,
            Juego {
                permiso: Permiso::SinComprobar,
                ..Juego::default()
            },
        ),
        regalo(s, "Faro de Windows", "Epic Games", 48, Encaje::No),
        resultado(
            "Faro.Simulator.v1.2",
            SourceKind::DE_MUESTRA,
            Category::Games,
            4,
            31,
        ),
    ];
    lista.push(libre(s));
    con_busqueda(s, "faro", lista, Respuesta::Lista(3));
    s.categoria = Some(Category::Games);
    if let Some(b) = &mut s.busqueda {
        b.categoria = s.categoria;
    }
    s.reordenar();
}

fn libre(s: &mut State) -> Resultado {
    let mut r = consultor::de_proyecto(Proyecto {
        forja: SourceKind::Homebrew,
        id: "faro-libre".to_owned(),
        autor: "farolibre.org".to_owned(),
        nombre: "Faro Libre".to_owned(),
        descripcion: "Estrategia por turnos en una costa de fantasía".to_owned(),
        estrellas: 0,
        licencia: Some("GPL-3.0".to_owned()),
        lenguaje: None,
        actualizado: None,
        archivado: false,
        web: "https://farolibre.org/".to_owned(),
        rama: String::new(),
    });
    r.hit.category = Category::Games;
    r.juego = Some(Juego {
        genero: Some("Estrategia".to_owned()),
        permiso: Permiso::Dado("GPL-3.0 (el programa)".to_owned()),
        graficos: Some("CC BY-SA 3.0".to_owned()),
        encaje: Encaje::Funciona,
        caratula: Some(portada(s, "Faro Libre")),
        ..Juego::default()
    });
    r
}

fn abrir(s: &mut State, que: &str) {
    resultados(s);
    s.abierto = s
        .resultados
        .iter()
        .find(|r| r.hit.title.contains(que))
        .cloned();
}

pub(super) fn ficha(s: &mut State) {
    abrir(s, "de la niebla");
}

pub(super) fn sin_permiso(s: &mut State) {
    abrir(s, "1987");
}

pub(super) fn ficha_regalo(s: &mut State) {
    abrir(s, "del norte");
}

/// Un torrent del que nadie dice nada.
pub(super) fn no_consta(s: &mut State) {
    abrir(s, "Simulator");
}

/// La descarga de un juego, a medias o terminada.
fn bajando(s: &mut State, progreso: f64) -> Option<String> {
    let r = s.abierto.clone()?;
    let id = jugar::id_de(r.partida()?)?;
    s.transferencias = vec![Transferencia {
        infohash: id.clone(),
        nombre: "juego.zip".into(),
        progreso,
        estado: if progreso < 100.0 {
            EstadoDescarga::Descargando
        } else {
            EstadoDescarga::Completada
        },
        tamano: r.hit.size,
        motor: EngineKind::Directa,
        velocidad: (progreso < 100.0).then_some(4_200_000),
        restante: None,
        ruta: Some("/casa/persona/Downloads/Undaload/Juegos/juego.zip".into()),
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    }];
    jugar::de_muestra(s, &r);
    Some(id)
}

pub(super) fn ficha_bajando(s: &mut State) {
    ficha(s);
    bajando(s, 43.0);
}

/// Desde el escaparate, con uno a medias.
pub(super) fn escaparate_bajando(s: &mut State) {
    escaparate(s);
    s.abierto = s
        .escaparate
        .jugables
        .iter()
        .flatten()
        .flatten()
        .next()
        .cloned();
    bajando(s, 43.0);
}

pub(super) fn ficha_fallo(s: &mut State) {
    ficha(s);
    let id = bajando(s, 100.0).unwrap_or_default();
    let raro = Verificacion::Hecha(Resumen {
        analizados: 1,
        dudosos: vec!["juego.zip".into()],
        ..Resumen::default()
    });
    let motivo = jugar::no_se_abre(&raro).to_owned();
    s.verificaciones.insert(id, raro);
    let clave = s.jugadas.keys().next().cloned().unwrap_or_default();
    jugar::recibir(s, &clave, jugar::Noticia::Fallo(motivo));
    s.aviso = None;
}

/// Un juego ya bajado, en Descargas.
fn quitar_en(s: &mut State, paso: Paso) {
    descargado(s);
    s.dialogo = Some(Dialogo::Desinstalar {
        que: Quitable::Juego(jugar::Preparado::de_muestra(
            "El faro de las nueve campanas",
        )),
        elegidos: Default::default(),
        con_datos: false,
        paso,
    });
}

pub(super) fn quitar(s: &mut State) {
    quitar_en(s, Paso::Lista(Visto::Juego(74_200_000)));
}

pub(super) fn quitar_abierto(s: &mut State) {
    quitar_en(s, Paso::Impedida(Impedimento::Abierto));
}

pub(super) fn descargado(s: &mut State) {
    ficha(s);
    let id = bajando(s, 100.0).unwrap_or_default();
    s.jugadas.clear();
    s.verificaciones
        .insert(id, Verificacion::Hecha(Resumen::default()));
    s.abierto = None;
    s.pantalla = Pantalla::Descargas;
}

/// Un juego de Windows ya bajado y limpio, en Descargas.
fn de_windows_bajado(s: &mut State) -> &'static str {
    const ID: &str = "windows1";
    ficha(s);
    s.abierto = None;
    s.pantalla = Pantalla::Descargas;
    s.transferencias = vec![Transferencia {
        infohash: ID.into(),
        nombre: "El.faro.de.las.nueve.campanas.v1.2-windows-x64.zip".into(),
        progreso: 100.0,
        estado: EstadoDescarga::Completada,
        tamano: Some(1_240_000_000),
        motor: EngineKind::Directa,
        velocidad: None,
        restante: None,
        ruta: Some(
            "/casa/persona/Downloads/Undaload/Juegos/El.faro.de.las.nueve.campanas.v1.2-windows-x64.zip"
                .into(),
        ),
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    }];
    s.verificaciones
        .insert(ID.into(), Verificacion::Hecha(Resumen::default()));
    ID
}

fn de_windows_en(s: &mut State, fase: crate::de_windows::Fase) {
    let id = de_windows_bajado(s);
    crate::de_windows::de_muestra(s, id, "El faro de las nueve campanas", fase);
    s.dialogo = Some(Dialogo::DeWindows { id: id.into() });
}

fn con_duda(s: &mut State, d: Duda) {
    de_windows_en(s, Fase::Pregunta(Pregunta::Duda(d)));
}

fn puesto_de_windows(s: &mut State, estado: crate::de_windows::Estado) {
    s.preferencias.de_windows.insert(
        "windows1".into(),
        crate::de_windows::Guardado {
            titulo: "El faro de las nueve campanas".into(),
            ruta: "/casa/persona/Downloads/Undaload/Juegos/faro.zip".into(),
            puesto: Puesto {
                programa: "Juegos/faro/faro.exe".into(),
                desde: 0,
                receta: Receta::default(),
                sin_conexion: false,
                version: Some("1.0.0".into()),
            },
            estado,
            internet: false,
            por_fuera: false,
            mirar: false,
            apuntes: Vec::new(),
            antes: None,
        },
    );
}

pub(super) fn windows_bajado(s: &mut State) {
    let id = de_windows_bajado(s);
    crate::de_windows::de_muestra(s, id, "El faro", Fase::Acabado(Fin::Dejado));
    s.de_windows.partidas.clear();
}

pub(super) fn windows_para_mac(s: &mut State) {
    de_windows_en(s, Fase::Pregunta(Pregunta::HayParaMac("OpenTTD".into())));
}

pub(super) fn windows_mast(s: &mut State) {
    de_windows_en(s, Fase::Pregunta(Pregunta::PonerMast));
}

pub(super) fn windows_firma(s: &mut State) {
    con_duda(
        s,
        Duda::Firma {
            programa: "faro.exe".into(),
            firmante: Firmante::Nadie,
        },
    );
}

pub(super) fn windows_cual(s: &mut State) {
    let lista = [
        "Juegos/faro/faro.exe",
        "Juegos/faro/bin/x64/El faro (DirectX 11).exe",
    ];
    con_duda(s, Duda::Cual(lista.map(Into::into).to_vec()));
}

pub(super) fn windows_a_solas(s: &mut State) {
    con_duda(s, Duda::SinConexion);
}

pub(super) fn windows_poner(s: &mut State) {
    con_duda(s, Duda::Poner(Componente::VisualCpp));
}

pub(super) fn windows_internet(s: &mut State) {
    con_duda(s, Duda::InternetParaInstalar);
}

/// Lo mismo con una VPN elegida que no se lleva todo lo del Mac: el juego no va por ella.
pub(super) fn windows_internet_vpn(s: &mut State) {
    windows_internet(s);
    s.preferencias.interfaz = "utun4".into();
}

pub(super) fn windows_paso(s: &mut State) {
    let paso = undaload_engines::windows::recorrido::Paso::Abriendo {
        vez: 2,
        cambio: Some(Cambio::Pintar(Grafico::Dxvk)),
    };
    de_windows_en(s, Fase::Paso(paso));
}

pub(super) fn windows_abierto(s: &mut State) {
    puesto_de_windows(s, crate::de_windows::Estado::Arranca);
    de_windows_en(s, Fase::Abierto { pinta: true });
}

pub(super) fn windows_cerrado(s: &mut State) {
    puesto_de_windows(s, crate::de_windows::Estado::Arranca);
    let fin = Fin::Cerrado {
        segundos: 900,
        caida: false,
    };
    de_windows_en(s, Fase::Acabado(fin));
}

/// Con una VPN así elegida después de haberle dejado salir: hay que volver a decirlo.
pub(super) fn windows_cerrado_vpn(s: &mut State) {
    windows_cerrado(s);
    if let Some(g) = s.preferencias.de_windows.get_mut("windows1") {
        g.internet = true;
    }
    s.preferencias.interfaz = "utun4".into();
}

/// Y con un proxy.
pub(super) fn windows_cerrado_proxy(s: &mut State) {
    windows_cerrado(s);
    s.preferencias.proxy.encendido = true;
}

pub(super) fn windows_no_va(s: &mut State) {
    let con = |grafico| Receta {
        grafico,
        componentes: vec![Componente::VisualCpp],
        ..Receta::default()
    };
    let fin = Fin::NoHayManera {
        causa: Causa::SeCae,
        probadas: vec![
            Receta::default(),
            con(None),
            con(Some(Grafico::Dxvk)),
            con(Some(Grafico::Mullion)),
        ],
    };
    de_windows_en(s, Fase::Acabado(fin));
}

pub(super) fn windows_imposible(s: &mut State) {
    let motivo = Motivo::Proteccion(Some("Easy Anti-Cheat"));
    de_windows_en(s, Fase::Acabado(Fin::Imposible(motivo)));
}

pub(super) fn windows_falta_macos(s: &mut State) {
    let motivo = Motivo::Macos { pide: 27 };
    de_windows_en(s, Fase::Acabado(Fin::Imposible(motivo)));
}

/// Con lo que se ha probado hasta ahora para una imagen a cuadros.
fn con_apuntes(s: &mut State, hechos: &[(Cambio, Fue)]) {
    puesto_de_windows(s, crate::de_windows::Estado::Arranca);
    if let Some(g) = s.preferencias.de_windows.get_mut("windows1") {
        g.mirar = true;
        g.apuntes = hechos
            .iter()
            .map(|(cambio, fue)| Apunte {
                sintoma: Sintoma::Cuadros,
                cambio: cambio.clone(),
                receta: Receta::default(),
                fue: *fue,
            })
            .collect();
    }
}

pub(super) fn windows_que_le_pasa(s: &mut State) {
    puesto_de_windows(s, crate::de_windows::Estado::NoFunciona);
    de_windows_en(s, Fase::Abierto { pinta: true });
    if let Some(p) = s.de_windows.partidas.get_mut("windows1") {
        p.eligiendo = true;
    }
}

pub(super) fn windows_como_queda(s: &mut State) {
    let ahora = Cambio::Ajustar(Ajuste::SinRetina);
    con_apuntes(
        s,
        &[
            (Cambio::Pintar(Grafico::Dxvk), Fue::Mejor),
            (ahora.clone(), Fue::SinDecir),
        ],
    );
    de_windows_en(s, Fase::Abierto { pinta: true });
    if let Some(p) = s.de_windows.partidas.get_mut("windows1") {
        p.sintoma = Some(Sintoma::Cuadros);
        p.prueba = Some(ahora);
        p.medidas = Medidas {
            fotogramas: Some(58.0),
            negra: Some(false),
            quieta: Some(false),
            grafico: Some("DXVK".into()),
            ..Medidas::default()
        };
    }
}

pub(super) fn windows_sin_arreglo(s: &mut State) {
    con_apuntes(
        s,
        &[
            (Cambio::Pintar(Grafico::Dxvk), Fue::Mejor),
            (Cambio::Ajustar(Ajuste::SinRetina), Fue::Igual),
            (Cambio::Version("1.0.0".into()), Fue::NoArranca),
        ],
    );
    de_windows_en(s, Fase::SinArreglo(Sintoma::Cuadros));
}

/// En Ajustes, con una versión de Mast esperando.
pub(super) fn windows_ajustes(s: &mut State) {
    super::ajustes(s);
    s.selectores.pedido = Some(crate::vista::ajustes::Apartado::Mac);
    puesto_de_windows(s, crate::de_windows::Estado::Funciona);
    crate::de_windows::mast_de_muestra(
        s,
        crate::de_windows::EstadoDeMast::Esperando("1.0.1".into()),
    );
}

pub(super) fn windows_quitar(s: &mut State) {
    de_windows_bajado(s);
    puesto_de_windows(s, crate::de_windows::Estado::Funciona);
    s.dialogo = Some(Dialogo::Desinstalar {
        que: Quitable::DeWindows(crate::de_windows::Instalado {
            titulo: "El faro de las nueve campanas".into(),
            clave: "windows1".into(),
            carpeta: "/casa/persona/windows1".into(),
            desde: 0,
        }),
        elegidos: Default::default(),
        con_datos: true,
        paso: crate::desinstalar::Paso::Lista(Visto::DeWindows {
            ocupa: 1_900_000_000,
            partidas: 12,
        }),
    });
}
