//! Escenas de lo que la app recuerda: lo que se puede continuar, la vista previa de la barra, las
//! conversaciones y los programas instalados.

use std::path::Path;

use undaload_engines::desinstalar::{Impedimento, Quitado, Resto, Revisado};
use undaload_engines::store::{Instalada, Mirada};
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};
use undaload_reproductor::Imagen;
use undaload_sources::{Category, SourceKind};

use super::{equipo, flotante, paisaje, reproductor, resultado};
use crate::caratulas::{ALTO, ANCHO};
use crate::continuar::{self, identificar};
use crate::conversaciones::{Pasado, Quedo};
use crate::desinstalar::{Paso, Quitable, Visto};
use crate::modelo::Modelo;
use crate::reproduccion::{EN_LINEA, EnVuelo, Lista, Publicacion};
use crate::state::{Dialogo, Mensaje, Pantalla, Rol, State};

/// Una bajada con un solo archivo.
pub(crate) fn bajada(id: &str, motor: EngineKind, nombre: &str, progreso: f64) -> Transferencia {
    Transferencia {
        infohash: id.to_owned(),
        nombre: nombre.to_owned(),
        progreso,
        estado: if progreso >= 100.0 {
            EstadoDescarga::Completada
        } else {
            EstadoDescarga::Descargando
        },
        tamano: Some(2_400_000_000),
        motor,
        velocidad: None,
        restante: None,
        ruta: Some(Path::new("/Users/ana/Downloads/Undaload").join(nombre)),
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    }
}

fn vista(id: &str, nombre: &str, segundo: f64, duracion: Option<f64>, cuando: i64) -> Mirada {
    let ruta = Path::new(nombre);
    let identidad = identificar(ruta);
    Mirada {
        obra: identidad.obra(id),
        descarga: Some(id.to_owned()),
        indice: 0,
        ruta: nombre.to_owned(),
        titulo: identidad.titulo.clone(),
        segundo,
        duracion,
        de_audio: crate::reproduccion::Clase::de(ruta) == Some(crate::reproduccion::Clase::Audio),
        adulta: false,
        cuando,
        oculta: false,
    }
}

/// Un cielo sobre el mar, distinto para cada una.
pub(super) fn estampa(semilla: usize) -> Imagen {
    let tono = semilla as f32 * 1.7;
    let mut rgb = Vec::with_capacity((ANCHO * ALTO * 3) as usize);
    for y in 0..ALTO {
        for x in 0..ANCHO {
            let (u, v) = (x as f32 / ANCHO as f32, y as f32 / ALTO as f32);
            let sol = (-((u - 0.3 - 0.13 * (semilla % 4) as f32).powi(2) * 3.2
                + (v - 0.45).powi(2))
                * 30.0)
                .exp();
            let monte = 0.58 + 0.08 * (u * 8.0 + tono).sin() - 0.04 * (u * 25.0 + tono).sin();
            let cielo = |fase: f32| 0.42 + 0.28 * (tono + fase + v * 1.6).sin();
            let punto = if v < monte {
                [cielo(0.0) + 0.5 * sol, cielo(1.1) + 0.4 * sol, cielo(2.3)]
            } else {
                [0.07 + 0.3 * sol, 0.12 + 0.2 * sol, 0.18]
            };
            rgb.extend(punto.map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8));
        }
    }
    Imagen {
        ancho: ANCHO,
        alto: ALTO,
        rgb,
    }
}

/// Pone imagen a las que toque y deja sin ella a las demás.
fn ilustrar(s: &mut State, con: impl Fn(usize) -> bool) {
    let claves: Vec<String> = s
        .continuar
        .tarjetas
        .iter()
        .take(12)
        .map(|t| t.imagen.clone())
        .collect();
    for (i, clave) in claves.iter().enumerate() {
        let imagen = con(i).then(|| estampa(i));
        s.caratulas.poner_de_muestra(clave, imagen.as_ref());
    }
}

/// Con cada motor y en cada situación.
pub(super) fn varias(s: &mut State) {
    equipo(s);
    s.foco = None;
    let torrent = "Silo.S02.1080p";
    s.transferencias = vec![
        bajada(
            "m1",
            EngineKind::Rqbit,
            "Metropolis (1927) 1080p.mkv",
            100.0,
        ),
        bajada("m2", EngineKind::Rqbit, torrent, 100.0),
        bajada(
            "m3",
            EngineKind::Amule,
            "Nosferatu (1922) DVDRip.avi",
            100.0,
        ),
        bajada(
            "m4",
            EngineKind::Video,
            "Charla sobre el fondo del mar.mp4",
            100.0,
        ),
        bajada(
            "m5",
            EngineKind::Rqbit,
            "El hombre invisible (1933).mkv",
            41.0,
        ),
    ];
    s.transferencias[4].estado = EstadoDescarga::Pausada;
    let mut perdida = vista(
        "m3",
        "Nosferatu (1922) DVDRip.avi",
        1_260.0,
        Some(5_640.0),
        60,
    );
    perdida.descarga = Some("ya-no".to_owned());
    s.transferencias.remove(2);
    continuar::poner_de_muestra(
        s,
        vec![
            vista(
                "m1",
                "Metropolis (1927) 1080p.mkv",
                5_400.0,
                Some(8_954.0),
                90,
            ),
            vista("m2", "Silo.S02E04.1080p.mkv", 2_990.0, Some(3_010.0), 80),
            vista(
                "m4",
                "Charla sobre el fondo del mar.mp4",
                640.0,
                Some(4_300.0),
                70,
            ),
            perdida,
            vista(
                "m5",
                "El hombre invisible (1933).mkv",
                900.0,
                Some(4_260.0),
                50,
            ),
        ],
        &[
            ("m1", &[(0, "Metropolis (1927) 1080p.mkv")]),
            (
                "m2",
                &[(3, "Silo.S02E04.1080p.mkv"), (4, "Silo.S02E05.1080p.mkv")],
            ),
            ("m5", &[(0, "El hombre invisible (1933).mkv")]),
        ],
    );
    ilustrar(s, |i| i != 2);
}

pub(super) fn una(s: &mut State) {
    varias(s);
    s.continuar.tarjetas.truncate(1);
}

pub(super) fn muchas(s: &mut State) {
    equipo(s);
    s.foco = None;
    let nombres: Vec<(String, String)> = (0..500)
        .map(|i| {
            (
                format!("n{i}"),
                format!("Documental {i:03} (19{:02}).mkv", i % 90 + 10),
            )
        })
        .collect();
    s.transferencias = nombres
        .iter()
        .map(|(id, nombre)| bajada(id, EngineKind::Directa, nombre, 100.0))
        .collect();
    let miradas = nombres
        .iter()
        .enumerate()
        .map(|(i, (id, nombre))| {
            let segundo = 300.0 + (i * 37 % 4_000) as f64;
            vista(id, nombre, segundo, Some(5_400.0), 1_000 - i as i64)
        })
        .collect();
    continuar::poner_de_muestra(s, miradas, &[]);
    ilustrar(s, |i| i % 5 != 4);
}

pub(super) fn nombres_larguisimos(s: &mut State) {
    equipo(s);
    s.foco = None;
    let nombres = [
        "Una_recopilación_larguísima_de_documentales_sobre_el_fondo_marino_edición_definitiva.mkv",
        "Donaudampfschifffahrtselektrizitätenhauptbetriebswerkbauunterbeamtengesellschaft.mkv",
        "月世界旅行 (1902).mkv",
        "Å.mkv",
    ];
    s.transferencias = nombres
        .iter()
        .enumerate()
        .map(|(i, n)| bajada(&format!("n{i}"), EngineKind::Directa, n, 100.0))
        .collect();
    let miradas = nombres
        .iter()
        .enumerate()
        // De las de antes no se sabe cuánto duran.
        .map(|(i, n)| {
            let dura = (i % 2 == 0).then_some(36_000.0);
            vista(&format!("n{i}"), n, 4_000.0, dura, 9 - i as i64)
        })
        .collect();
    continuar::poner_de_muestra(s, miradas, &[]);
    ilustrar(s, |_| false);
}

pub(super) fn sin_red(s: &mut State) {
    varias(s);
    s.sin_red = true;
    ilustrar(s, |_| false);
}

pub(super) fn vaciar(s: &mut State) {
    varias(s);
    s.continuar.vaciando = true;
}

/// Con «Adultos» elegido salen las suyas y solo ellas.
pub(super) fn adultos(s: &mut State) {
    varias(s);
    s.categoria = Some(Category::Adult);
    if let Some(t) = s.continuar.tarjetas.get_mut(2) {
        t.adulta = true;
        t.titulo = "Vídeo para adultos".to_owned();
    }
}

/// Lo que se vio de su página, sin descargarlo.
pub(super) fn plataformas(s: &mut State) {
    equipo(s);
    s.foco = None;
    let de = |pagina: &str, titulo: &str, segundo, duracion, de_audio, cuando| Mirada {
        obra: format!("{EN_LINEA}{pagina}"),
        titulo: titulo.to_owned(),
        segundo,
        duracion,
        de_audio,
        cuando,
        ..Mirada::default()
    };
    let miradas = vec![
        de(
            "https://www.youtube.com/watch?v=1",
            "El bosque animado, corto completo",
            754.0,
            Some(1_510.0),
            false,
            30,
        ),
        de(
            "https://www.rtve.es/play/videos/archivo/2/",
            "Paseo por la ría en 1931",
            95.0,
            None,
            false,
            20,
        ),
        de(
            "https://soundcloud.com/3",
            "Una hora de lluvia sobre el tejado",
            1_260.0,
            Some(3_600.0),
            true,
            10,
        ),
    ];
    continuar::poner_de_muestra(s, miradas, &[]);
    ilustrar(s, |i| i != 1);
}

fn en_vuelo(s: &mut State) {
    if let Some(v) = &mut s.viendo {
        let publicacion = Publicacion {
            pagina: "https://www.youtube.com/watch?v=1".to_owned(),
            titulo: "El bosque animado, corto completo".to_owned(),
            de_audio: false,
            duracion: Some(1_510.0),
            adulta: false,
            directo: None,
            episodio: false,
        };
        v.id = format!("{EN_LINEA}{}", publicacion.pagina);
        v.titulo.clone_from(&publicacion.titulo);
        v.mostrar(0.0, 1_510.0, 0.2);
        v.pausa = true;
        v.en_linea = Some(EnVuelo::de_muestra(publicacion, 320.0, 754.0));
    }
}

/// Lo que se iba a ver de una web pide algo que solo se hace en ella.
pub(super) fn la_web_no_deja(s: &mut State) {
    super::reproductor_fallo(s);
    en_vuelo(s);
    if let Some(v) = &mut s.viendo {
        v.fase = crate::reproduccion::Fase::Fallo(
            t!("La página pide comprobar tu edad, y eso solo se hace en su web").to_owned(),
        );
    }
}

/// Ya está en otro segundo y su imagen no ha llegado.
pub(super) fn saltando(s: &mut State) {
    llegando(s);
    if let Some(v) = &mut s.viendo {
        v.muestra_de_un_salto();
    }
}

pub(super) fn llegando(s: &mut State) {
    reproductor(s);
    en_vuelo(s);
}

pub(super) fn llegando_flotante(s: &mut State) {
    flotante(s);
    en_vuelo(s);
}

pub(super) fn previa(s: &mut State) {
    previa_solo_tiempo(s);
    if let Some(v) = &mut s.viendo {
        v.previa.muestra = Some(paisaje());
    }
}

pub(super) fn previa_solo_tiempo(s: &mut State) {
    reproductor(s);
    if let Some(v) = &mut s.viendo {
        v.previa.senalado = Some(2_293.0);
        v.previa.reloj.set("38:13".to_owned());
        v.previa.donde.set([150.0, 0.0]);
    }
}

pub(super) fn previa_flotante(s: &mut State) {
    flotante(s);
    if let Some(v) = &mut s.viendo {
        v.previa.senalado = Some(5_730.0);
        v.previa.reloj.set("1:35:30".to_owned());
        v.previa.donde.set([210.0, 0.0]);
        v.previa.muestra = Some(paisaje());
    }
}

pub(super) fn velocidad(s: &mut State) {
    reproductor(s);
    crate::reproduccion::poner_velocidad(s, 1.5);
    if let Some(v) = &mut s.viendo {
        v.lista = Some(Lista::Velocidad);
    }
}

pub(super) fn conversaciones(s: &mut State) {
    conversaciones_vacia(s);
    // De hoy, de ayer y de antes, cualquiera que sea el día en que se mire.
    let ahora = crate::musica::ahora_unix();
    let a_mediodia = crate::formato::dia_de_aqui(ahora).0 * 86_400 + 43_200;
    let hace = |dias: i64| a_mediodia - dias * 86_400;
    s.conversaciones.poner_de_muestra(&[
        (
            "Quiero ver Metrópolis, la de Fritz Lang, en buena calidad",
            hace(0),
            4,
        ),
        ("Por qué va tan despacio la descarga", hace(1), 1),
        ("Películas mudas para el domingo", hace(12), 12),
        (
            "Una conversación con un nombre larguísimo que no cabe en su renglón y hay que cortar",
            hace(95),
            1_204,
        ),
    ]);
}

pub(super) fn conversaciones_vacia(s: &mut State) {
    equipo(s);
    s.pantalla = Pantalla::Asistente;
    s.modelo = Modelo::EnReposo;
    s.conversaciones.a_la_vista = true;
}

pub(super) fn conversaciones_leyendo(s: &mut State) {
    conversaciones_vacia(s);
    s.conversaciones.leyendo.set(true);
}

/// Sin permiso para leer su carpeta: las que se sabían, y qué ha pasado.
pub(super) fn conversaciones_sin_leer(s: &mut State) {
    conversaciones(s);
    s.conversaciones.fallo = Some("sin permiso para acceder al archivo o la carpeta".to_owned());
}

pub(super) fn conversaciones_renombrar(s: &mut State) {
    conversaciones(s);
    crate::conversaciones::renombrar(s, "muestra-1");
}

pub(super) fn conversaciones_borrar(s: &mut State) {
    conversaciones(s);
    s.conversaciones.borrando = Some("muestra-2".to_owned());
}

/// Una de otra sesión: se lee igual, y lo que se propuso dice en qué quedó.
pub(super) fn reabierta(s: &mut State) {
    conversaciones(s);
    s.conversaciones.a_la_vista = false;
    let mut hallada = resultado(
        "Metropolis (1927) Restored 1080p BluRay x265",
        SourceKind::InternetArchive,
        Category::Movies,
        4,
        0,
    );
    hallada.hit.seeders = None;
    hallada.hit.added = None;
    let pasado = |que: &str, quedo| {
        Some(Pasado {
            que: vec![que.to_owned()],
            quedo,
            para_modelo: String::new(),
        })
    };
    s.mensajes = vec![
        Mensaje::nuevo(Rol::Usuario, "Quiero ver Metrópolis, la de Fritz Lang"),
        Mensaje {
            resultados: vec![hallada],
            consulta: Some("Metropolis 1927".to_owned()),
            ..Mensaje::nuevo(Rol::Asistente, "Busco «Metropolis 1927».")
        },
        Mensaje::nuevo(Rol::Usuario, "Pausa lo demás mientras tanto"),
        Mensaje {
            pasado: pasado("Pausar todas las descargas", Quedo::Aceptado),
            ..Mensaje::nuevo(Rol::Asistente, "¿Pauso todas las descargas?")
        },
        Mensaje::nuevo(Rol::Usuario, "Y sigue la serie Silo"),
        Mensaje {
            pasado: pasado(
                "Avisar de los episodios nuevos de «Silo»",
                Quedo::SinContestar,
            ),
            ..Mensaje::nuevo(Rol::Asistente, "¿Te aviso cuando salga un episodio?")
        },
    ]
    .into();
}

pub(super) fn en_privado(s: &mut State) {
    reabierta(s);
    s.preferencias.privada = true;
    s.mensajes.truncate(2);
}

pub(super) fn programa() -> Instalada {
    Instalada {
        ruta: "/Applications/VLC.app".into(),
        identificador: "org.videolan.vlc".to_owned(),
        nombre: "VLC".to_owned(),
        version: Some("3.0.21".to_owned()),
        equipo: Some("75GAHG3SZQ".to_owned()),
        descarga: None,
    }
}

fn desinstalar_en(s: &mut State, paso: Paso) {
    equipo(s);
    s.instaladas = vec![programa()];
    s.dialogo = Some(Dialogo::Desinstalar {
        que: Quitable::Programa(programa()),
        elegidos: Default::default(),
        con_datos: false,
        paso,
    });
}

pub(super) fn desinstalar(s: &mut State) {
    let casa = Path::new("/Users/ana/Library");
    let resto = |donde: &str, que, ocupa| Resto {
        ruta: casa.join(donde),
        que,
        ocupa,
    };
    let visto = Revisado {
        app: programa(),
        restos: vec![
            resto(
                "Application Support/org.videolan.vlc",
                "Sus datos",
                Some(1_240_000),
            ),
            resto(
                "Containers/org.videolan.vlc",
                "Sus datos, guardados aparte por macOS",
                None,
            ),
            resto(
                "Preferences/org.videolan.vlc.plist",
                "Sus ajustes",
                Some(4_100),
            ),
        ],
        dudosos: vec![casa.join("Application Support/VLC")],
    };
    desinstalar_en(s, Paso::Lista(Visto::Programa(visto)));
}

fn despedirse_en(s: &mut State, paso: crate::despedida::Paso) {
    use crate::despedida::{Despedida, Paso};
    equipo(s);
    s.despedida = match &paso {
        Paso::Quitando => Some(Despedida::de_muestra(false)),
        Paso::Hecha(_) => Some(Despedida::de_muestra(true)),
        Paso::Mirando | Paso::Lista(_) | Paso::DelRouter(_) => None,
    };
    s.dialogo = Some(Dialogo::Despedida {
        con_lo_bajado: false,
        paso,
    });
}

pub(super) fn despedida(s: &mut State) {
    use undaload_engines::despedida::{Inventario, Pieza};
    let piezas = [
        ("La app", 412_000_000),
        ("Undine", 24_200_000_000),
        ("El orden por significado", 640_000_000),
        ("El antivirus", 510_000_000),
        ("El reproductor y las herramientas de vídeo", 388_000_000),
        ("eD2k y lo que está a medio descargar", 2_310_000_000),
        (
            "Tus listas, ajustes, historial y conversaciones",
            96_000_000,
        ),
        ("Lo que macOS guarda de ella", 14_000_000),
        (*crate::herencia::COPIA, 230_000_000),
    ];
    let vista = crate::despedida::Vista {
        hay: Inventario {
            piezas: piezas.map(|(que, ocupa)| Pieza { que, ocupa }).to_vec(),
            ..Inventario::default()
        },
        bajado: (0..212)
            .map(|i| format!("/Users/ana/Downloads/Undaload/{i}.mkv").into())
            .collect(),
        ocupa_lo_bajado: 84_000_000_000,
        navegadores: vec!["Firefox", "Google Chrome"],
    };
    despedirse_en(s, crate::despedida::Paso::Lista(vista));
}

pub(super) fn despedida_quitando(s: &mut State) {
    despedirse_en(s, crate::despedida::Paso::Quitando);
}

/// Quitando del router lo que abrió la app.
pub(super) fn despedida_del_router(s: &mut State) {
    despedirse_en(
        s,
        crate::despedida::Paso::DelRouter(crate::despedida::Vista::default()),
    );
}

pub(super) fn despedida_hecha(s: &mut State) {
    despedirse_en(
        s,
        crate::despedida::Paso::Hecha(crate::despedida::Fin {
            navegadores: vec!["Google Chrome"],
            ..Default::default()
        }),
    );
}

pub(super) fn despedida_queda(s: &mut State) {
    despedirse_en(
        s,
        crate::despedida::Paso::Hecha(crate::despedida::Fin {
            fallos: vec!["/Applications/Undaload.app".into()],
            claves: vec!["es.undaload.app.indexador"],
            ..Default::default()
        }),
    );
}

pub(super) fn desinstalar_abierto(s: &mut State) {
    desinstalar_en(s, Paso::Impedida(Impedimento::Abierto));
}

pub(super) fn desinstalar_hecho(s: &mut State) {
    let casa = Path::new("/Users/ana/Library");
    desinstalar_en(
        s,
        Paso::Hecha(Quitado {
            tirados: Vec::new(),
            quedan: vec![casa.join("Application Support/org.videolan.vlc")],
            fallos: vec![casa.join("Containers/org.videolan.vlc")],
        }),
    );
}

pub(super) fn ajustes_programas(s: &mut State) {
    equipo(s);
    s.pantalla = Pantalla::Ajustes;
    s.instaladas = vec![programa()];
}
