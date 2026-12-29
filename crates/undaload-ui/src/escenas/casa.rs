//! Los aparatos de casa y el móvil, en cada una de sus situaciones.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use rune::TextEdit;
use undaload_casa::iguales as de_iguales;
use undaload_casa::pagina::{Donde, Enlace, Espera, Movil};
use undaload_casa::vecindad::{
    Aparato, Clase, Como, Conocido, Estado, Marcha, Numero, Pareja, Paso, Peticion, Sentido,
    Traslado,
};
use undaload_casa::{Fallo, Huella};

use crate::casa::fuera::ComoVa;
use crate::casa::{Cuadro, Emparejar};
use crate::state::{Dialogo, Pantalla, State};

fn huella(n: u8) -> Huella {
    // Inventada: no es de nadie.
    Huella::leer(&format!("{n:02X}{}", "7C".repeat(31))).unwrap_or_else(|| huella(1))
}

fn aparato(n: u8, nombre: &str, clase: Clase, modelo: &str) -> Aparato {
    Aparato {
        huella: huella(n),
        nombre: nombre.to_owned(),
        modelo: modelo.to_owned(),
        clase,
        undaload: false,
        de_confianza: false,
        presente: true,
        cifrado: true,
    }
}

fn portatil() -> Aparato {
    Aparato {
        undaload: true,
        de_confianza: true,
        ..aparato(1, "MacBook Pro", Clase::Ordenador, "Mac con Undaload")
    }
}

fn telefono() -> Aparato {
    aparato(2, "Pixel de Marta", Clase::Movil, "Google")
}

fn gente() -> Vec<Aparato> {
    vec![
        portatil(),
        telefono(),
        aparato(3, "Sobremesa del salón", Clase::Ordenador, "Windows"),
        Aparato {
            undaload: true,
            ..aparato(4, "Mac mini", Clase::Ordenador, "Mac con Undaload")
        },
        Aparato {
            cifrado: false,
            ..aparato(5, "Tableta vieja", Clase::Movil, "Samsung")
        },
        Aparato {
            presente: false,
            de_confianza: true,
            ..aparato(6, "iPhone de Ana", Clase::Movil, "")
        },
    ]
}

fn encendida(s: &mut State) {
    s.pantalla = Pantalla::Compartir;
    s.carpetas.sabido = true;
    s.casa.recuerdo.aparatos = true;
    s.casa.recuerdo.nombre = "Mac Studio".to_owned();
    s.casa.gente.estado = Estado::Encendida(vec![([192, 168, 1, 40].into(), 53_317)]);
}

pub(super) fn apagada(s: &mut State) {
    s.pantalla = Pantalla::Compartir;
    s.carpetas.sabido = true;
}

pub(super) fn buscando(s: &mut State) {
    encendida(s);
    s.casa.gente.buscando = true;
}

pub(super) fn nadie(s: &mut State) {
    encendida(s);
}

pub(super) fn sin_wifi(s: &mut State) {
    encendida(s);
    s.casa.gente.estado = Estado::SinRed;
}

pub(super) fn con_gente(s: &mut State) {
    encendida(s);
    s.casa.gente.aparatos = gente();
}

/// El portátil también es de la persona: lo que se deja a medias en uno sigue en el otro.
pub(super) fn uno_es_mio(s: &mut State) {
    con_gente(s);
    let suyo = portatil();
    s.casa.recuerdo.conocidos = vec![Conocido {
        huella: suyo.huella.to_string(),
        nombre: suyo.nombre,
        clase: suyo.clase,
        undaload: true,
        comprobado: true,
        donde: None,
        mio: true,
    }];
}

fn carpeta_igual(n: u8, nombre: &str, marcha: de_iguales::Marcha) -> de_iguales::Igual {
    de_iguales::Igual {
        id: format!("igual-{n}"),
        ruta: PathBuf::from(format!("/Users/ana/{nombre}")),
        con: vec![portatil().huella],
        marcha,
        archivos: 214,
        dobles: Vec::new(),
        no_pasan: Vec::new(),
    }
}

/// Dos carpetas iguales en el portátil, y otra que propone él.
pub(super) fn iguales(s: &mut State) {
    use de_iguales::Marcha;
    uno_es_mio(s);
    s.casa.iguales.carpetas = vec![
        carpeta_igual(1, "Documentos/Facturas", Marcha::Iguales),
        carpeta_igual(
            2,
            "Fotos del verano",
            Marcha::Pasando {
                faltan: 38,
                bytes: 412_000_000,
            },
        ),
    ];
    s.casa.iguales.propuestas = vec![de_iguales::Propuesta {
        id: "igual-3".to_owned(),
        de: portatil().huella,
        nombre: "Recetas".to_owned(),
        archivos: 52,
    }];
}

/// Lo que necesita que la persona mire: dos versiones, muchos quitados y un disco que no está.
pub(super) fn iguales_con_algo(s: &mut State) {
    use de_iguales::Marcha;
    uno_es_mio(s);
    let mut dobles = carpeta_igual(1, "Documentos/Facturas", Marcha::Iguales);
    dobles.dobles = vec![dobles.ruta.join("Marzo (cambiado en MacBook Pro).numbers")];
    let muchos = Marcha::SeQuitanMuchos {
        fuera: 198,
        hay: 214,
    };
    s.casa.iguales.carpetas = vec![
        dobles,
        carpeta_igual(2, "Fotos del verano", muchos),
        carpeta_igual(3, "Copia/Proyectos", Marcha::NoEsta),
        carpeta_igual(4, "Recetas", Marcha::EnPausa),
    ];
}

/// Tres enlaces dados: uno sin abrir, otro bajando y otro cortado.
pub(super) fn enlaces(s: &mut State) {
    use crate::por_enlace::Dado;
    use undaload_engines::por_enlace::Marcha;
    encendida(s);
    let (van, total) = (1_290_000_000, 2_147_483_648);
    let uno = |id, titulo: &str, marcha| Dado {
        id,
        titulo: titulo.to_owned(),
        direccion: String::new(),
        marcha,
        vivo: None,
    };
    s.casa.enlaces.dados = vec![
        uno(3, "Presupuesto de la cocina", Marcha::Esperando),
        uno(2, "Metropolis (1927)", Marcha::Bajando { van, total }),
        uno(1, "Fotos del verano", Marcha::Cortado { van: 9, total: 20 }),
    ];
}

fn enlace_en(s: &mut State, fase: crate::por_enlace::Fase) {
    encendida(s);
    s.dialogo = Some(Dialogo::Casa(Cuadro::PorEnlace {
        rutas: vec![PathBuf::from("/Volumes/Cine/Metropolis (1927).mkv")],
        titulo: "Metropolis (1927)".into(),
        bytes: Some(2_147_483_648),
        fase,
    }));
}

pub(super) fn enlace_antes(s: &mut State) {
    enlace_en(s, crate::por_enlace::Fase::Antes);
}

pub(super) fn enlace_copiado(s: &mut State) {
    enlace_en(s, crate::por_enlace::Fase::Copiado);
}

pub(super) fn enlace_mal(s: &mut State) {
    let motivo = t!(
        "No contesta ninguno de los servidores que ponen en contacto a este Mac con el otro navegador. Prueba en un rato"
    );
    enlace_en(s, crate::por_enlace::Fase::Mal(motivo.to_owned()));
}

fn traslado(id: u64, sentido: Sentido, con: Aparato, titulo: &str, marcha: Marcha) -> Traslado {
    Traslado {
        id,
        sentido,
        con,
        titulo: titulo.to_owned(),
        archivos: 1,
        hechos: 0,
        bytes: 0,
        total: 2_147_483_648,
        velocidad: 0,
        marcha,
        ruta: None,
    }
}

pub(super) fn mandando(s: &mut State) {
    con_gente(s);
    s.casa.gente.traslados = vec![Traslado {
        bytes: 1_290_000_000,
        velocidad: 108_000_000,
        ..traslado(
            1,
            Sentido::Sale,
            portatil(),
            "Metropolis.1927.1080p.mkv",
            Marcha::EnMarcha,
        )
    }];
}

pub(super) fn esperando(s: &mut State) {
    con_gente(s);
    s.casa.gente.traslados = vec![traslado(
        1,
        Sentido::Sale,
        telefono(),
        "Metropolis.1927.1080p.mkv",
        Marcha::Esperando,
    )];
}

pub(super) fn recibiendo(s: &mut State) {
    con_gente(s);
    s.casa.gente.traslados = vec![Traslado {
        archivos: 1_204,
        hechos: 377,
        bytes: 1_010_000_000,
        total: 3_200_000_000,
        velocidad: 41_000_000,
        ..traslado(
            1,
            Sentido::Entra,
            telefono(),
            "Verano en Garajonay",
            Marcha::EnMarcha,
        )
    }];
}

pub(super) fn rechazado(s: &mut State) {
    con_gente(s);
    let hecho = |id, titulo: &str, con| Traslado {
        bytes: 2_147_483_648,
        hechos: 1,
        ..traslado(id, Sentido::Sale, con, titulo, Marcha::Hecho)
    };
    s.casa.gente.traslados = vec![
        traslado(
            3,
            Sentido::Sale,
            telefono(),
            "Metropolis.1927.1080p.mkv",
            Marcha::Fallo(Fallo::Rechazado),
        ),
        Traslado {
            archivos: 1_204,
            hechos: 377,
            ..traslado(
                2,
                Sentido::Entra,
                aparato(3, "Sobremesa del salón", Clase::Ordenador, "Windows"),
                "Verano en Garajonay",
                Marcha::Fallo(Fallo::Cortado),
            )
        },
        hecho(1, "Nina Simone - Feeling Good.flac", portatil()),
    ];
}

fn piden_algo(s: &mut State, p: Peticion) {
    con_gente(s);
    let id = p.id;
    s.casa.gente.peticiones = vec![p];
    s.dialogo = Some(Dialogo::Casa(Cuadro::Piden(id)));
}

fn peticion() -> Peticion {
    Peticion {
        id: 7,
        de: telefono(),
        de_paso: false,
        archivos: 38,
        bytes: 412_000_000,
        muestra: vec![
            "Playa de Alojera.jpg".into(),
            "Roque de Agando, desde el mirador, con todas las nubes por debajo.jpg".into(),
            "Vídeo de la guagua.mp4".into(),
            "IMG_2231.HEIC".into(),
        ],
        texto: None,
    }
}

pub(super) fn piden(s: &mut State) {
    piden_algo(s, peticion());
}

/// Quien ha abierto el enlace manda una foto.
pub(super) fn pide_un_navegador(s: &mut State) {
    let mut p = peticion();
    p.de.nombre = "Un navegador".into();
    (p.de_paso, p.archivos, p.bytes) = (true, 1, 3_400_000);
    p.muestra = vec!["IMG_2231.HEIC".into()];
    piden_algo(s, p);
}

pub(super) fn piden_sin_cuadro(s: &mut State) {
    piden(s);
    s.dialogo = None;
}

pub(super) fn mandan_un_enlace(s: &mut State) {
    let p = Peticion {
        archivos: 1,
        bytes: 60,
        muestra: vec!["mensaje.txt".into()],
        texto: Some("https://archive.org/details/metropolis-1927".into()),
        ..peticion()
    };
    piden_algo(s, p);
}

fn emparejando(s: &mut State, escribe: bool, paso: Paso, texto: &str) {
    con_gente(s);
    let con = aparato(4, "Mac mini", Clase::Ordenador, "Mac con Undaload");
    s.casa.gente.pareja = Some(Pareja {
        con: con.clone(),
        paso,
    });
    s.dialogo = Some(Dialogo::Casa(Cuadro::Numero(Emparejar {
        con,
        escribe,
        texto: TextEdit::new(texto),
        malo: String::new(),
        fin: None,
    })));
}

fn emparejar_acabado(s: &mut State, escribe: bool, como: Como) {
    emparejando(s, escribe, Paso::Cierra, "");
    s.casa.gente.pareja = None;
    if let Some(Dialogo::Casa(Cuadro::Numero(e))) = &mut s.dialogo {
        e.fin = Some(como);
    }
}

fn ensenar(s: &mut State, quedan: u8) {
    let numero = Numero::de_muestra([4, 8, 2, 9, 1, 3]);
    emparejando(s, false, Paso::Ensena { numero, quedan }, "");
}

pub(super) fn numero(s: &mut State) {
    ensenar(s, 3);
}

pub(super) fn numero_mal(s: &mut State) {
    ensenar(s, 1);
}

pub(super) fn numero_confirmar(s: &mut State) {
    emparejando(s, false, Paso::Confirma, "");
}

pub(super) fn numero_agotado(s: &mut State) {
    emparejar_acabado(s, false, Como::Agotada);
}

pub(super) fn escribir(s: &mut State) {
    emparejando(s, true, Paso::Escribe { quedan: 3 }, "");
}

pub(super) fn escribir_a_medias(s: &mut State) {
    emparejando(s, true, Paso::Escribe { quedan: 3 }, "482 9");
}

pub(super) fn escribir_mal(s: &mut State) {
    emparejando(s, true, Paso::Escribe { quedan: 2 }, "");
}

pub(super) fn escribir_comprobando(s: &mut State) {
    emparejando(s, true, Paso::Comprueba, "482 913");
}

pub(super) fn escribir_espera(s: &mut State) {
    emparejando(s, true, Paso::Falta, "482 913");
}

pub(super) fn escribir_agotado(s: &mut State) {
    emparejar_acabado(s, true, Como::Agotada);
}

pub(super) fn escribir_caducado(s: &mut State) {
    emparejar_acabado(s, true, Como::Caducada);
}

pub(super) fn emparejados(s: &mut State) {
    emparejar_acabado(s, true, Como::Hecha);
}

pub(super) fn a_quien(s: &mut State) {
    con_gente(s);
    s.dialogo = Some(Dialogo::Casa(Cuadro::Enviar {
        rutas: vec![PathBuf::from("/Volumes/Cine/Metropolis (1927).mkv")],
        titulo: "Metropolis (1927)".into(),
        bytes: Some(2_147_483_648),
        ancla: Some("mas-x".into()),
        lejos: Some(crate::casa::Lejos::Archivo),
    }));
}

pub(super) fn a_quien_apagada(s: &mut State) {
    a_quien(s);
    s.casa.recuerdo.aparatos = false;
    s.casa.gente = undaload_casa::vecindad::Foto::default();
}

/// Se ha encendido, y este Mac no está en ninguna red.
pub(super) fn a_quien_sin_wifi(s: &mut State) {
    a_quien(s);
    s.casa.gente.aparatos.clear();
    s.casa.gente.estado = Estado::SinRed;
}

pub(super) fn clave(s: &mut State) {
    con_gente(s);
    s.dialogo = Some(Dialogo::Casa(Cuadro::Clave {
        a: telefono(),
        rutas: vec![PathBuf::from("/Volumes/Cine/Metropolis (1927).mkv")],
        clave: rune::TextEdit::new("1234"),
        mal: true,
    }));
}

/// Acaba de pedirla: aún no hay nada escrito.
pub(super) fn clave_vacia(s: &mut State) {
    clave(s);
    if let Some(Dialogo::Casa(Cuadro::Clave { clave, mal, .. })) = &mut s.dialogo {
        *clave = rune::TextEdit::default();
        *mal = false;
    }
}

pub(super) fn direccion(s: &mut State) {
    con_gente(s);
    s.dialogo = Some(Dialogo::Casa(Cuadro::Direccion {
        texto: rune::TextEdit::new("192.168.1.77"),
        fallo: Some("No contesta: mira que tenga la app abierta y esté en la misma red".to_owned()),
        llamando: false,
    }));
}

pub(super) fn direccion_vacia(s: &mut State) {
    direccion(s);
    if let Some(Dialogo::Casa(Cuadro::Direccion { texto, fallo, .. })) = &mut s.dialogo {
        *texto = rune::TextEdit::default();
        *fallo = None;
    }
}

pub(super) fn nombre(s: &mut State) {
    con_gente(s);
    s.dialogo = Some(Dialogo::Casa(Cuadro::Nombre(rune::TextEdit::new(
        "Mac Studio",
    ))));
}

fn enlace(cifras: Option<&str>) -> Enlace {
    let donde = "https://192.168.1.40:53380";
    Enlace {
        url: format!("{donde}/#c={}", "x7Kd".repeat(10)),
        direccion: donde.to_owned(),
        cifras: cifras.map(str::to_owned),
        lector: cifras.map(|_| "k7mq-4xpd-9rtn".to_owned()),
        hasta: Instant::now() + Duration::from_secs(290),
    }
}

fn con_moviles(s: &mut State) {
    con_gente(s);
    s.casa.gente.aparatos.truncate(3);
    s.casa.recuerdo.movil = true;
    s.casa.web.direcciones = vec![([192, 168, 1, 40].into(), 53_380)];
    s.casa.web.moviles = vec![
        Movil::de_muestra("a", "iPhone · Safari", 1_798_000_000),
        Movil::de_muestra("b", "Android · Chrome", 1_796_500_000),
    ];
    s.casa.web.dentro = vec!["a".into()];
}

pub(super) fn moviles(s: &mut State) {
    con_moviles(s);
}

pub(super) fn emparejar_movil(s: &mut State) {
    con_moviles(s);
    s.dialogo = Some(Dialogo::Casa(Cuadro::Movil(enlace(Some("684389")))));
}

pub(super) fn emparejar_por_nombre(s: &mut State) {
    emparejar_movil(s);
    s.casa.web.por_nombre = Some("https://mac-de-ana.local:53380".into());
    s.casa.web.ofrecidas = vec![undaload_casa::pagina::Donde {
        ip: [192, 168, 1, 40].into(),
        puerto: 53_380,
        nombre: "Wi-Fi".into(),
        red: Some("casa".into()),
    }];
    crate::casa::elegir_nombre(s);
}

pub(crate) fn un_movil_que_espera() -> Espera {
    Espera {
        id: "c".into(),
        nombre: "iPhone · Safari".into(),
        ip: [192, 168, 1, 34].into(),
        cifras: "4821".into(),
        lector: false,
        lejos: false,
    }
}

fn desde_fuera(s: &mut State, como: ComoVa) {
    con_moviles(s);
    s.casa.recuerdo.desde_fuera = true;
    s.casa.fuera.como = como;
    s.casa.web.moviles[1].lejos = true;
}

pub(super) fn fuera_lista(s: &mut State) {
    desde_fuera(s, ComoVa::Lista);
}

pub(super) fn fuera_preparando(s: &mut State) {
    desde_fuera(s, ComoVa::Entrando(45));
}

pub(super) fn fuera_fallo(s: &mut State) {
    desde_fuera(s, ComoVa::Fallo("no hay conexión".into()));
}

pub(super) fn emparejar_desde_fuera(s: &mut State) {
    desde_fuera(s, ComoVa::Lista);
    let donde = format!("http://{}.onion", "k7mq4xpd".repeat(7));
    s.dialogo = Some(Dialogo::Casa(Cuadro::Movil(Enlace {
        url: format!("{donde}/#c={}", "x7Kd".repeat(10)),
        direccion: donde,
        lector: None,
        ..enlace(Some("684389"))
    })));
}

pub(super) fn aceptar_desde_fuera(s: &mut State) {
    desde_fuera(s, ComoVa::Lista);
    let espera = Espera {
        nombre: "Android · Firefox".into(),
        ip: [0, 0, 0, 0].into(),
        lejos: true,
        ..un_movil_que_espera()
    };
    s.casa.web.esperando = Some(espera.clone());
    s.dialogo = Some(Dialogo::Casa(Cuadro::Aceptar(espera)));
}

/// Lo que hay que escribir en un lector de libros.
pub(super) fn emparejar_lector(s: &mut State) {
    emparejar_movil(s);
    s.casa.para_un_lector = true;
}

/// Un lector de libros que ha traído la clave del catálogo.
pub(super) fn aceptar_lector(s: &mut State) {
    con_moviles(s);
    let espera = Espera {
        nombre: "KOReader · Lector de libros".into(),
        lector: true,
        ..un_movil_que_espera()
    };
    s.casa.web.esperando = Some(espera.clone());
    s.dialogo = Some(Dialogo::Casa(Cuadro::Aceptar(espera)));
}

/// Ha traído el código y falta decir que sí.
pub(super) fn aceptar_movil(s: &mut State) {
    con_moviles(s);
    let espera = un_movil_que_espera();
    s.casa.web.esperando = Some(espera.clone());
    s.dialogo = Some(Dialogo::Casa(Cuadro::Aceptar(espera)));
}

pub(super) fn invitado(s: &mut State) {
    con_moviles(s);
    s.casa.web.invitados = 1;
    s.dialogo = Some(Dialogo::Casa(Cuadro::Invitado {
        enlace: enlace(None),
        lleva: Some("Metropolis (1927)".into()),
    }));
}

/// En casa, donde ya ha entrado alguien: la huella, plegada.
pub(super) fn recibir_de_un_navegador(s: &mut State) {
    con_moviles(s);
    s.casa.web.ofrecidas = vec![por([192, 168, 1, 40], "Wi-Fi")];
    s.dialogo = Some(Dialogo::Casa(Cuadro::Invitado {
        enlace: enlace(None),
        lleva: None,
    }));
}

/// Con el Mac en dos redes, y ninguna conocida: se elige cuál y se ve cómo comparar la huella.
pub(super) fn recibir_en_otra_red(s: &mut State) {
    recibir_de_un_navegador(s);
    s.casa.web.ofrecidas.push(por([10, 0, 0, 5], "Ethernet"));
    s.casa.huella_a_la_vista = true;
}

fn por(ip: [u8; 4], nombre: &str) -> Donde {
    Donde {
        ip: ip.into(),
        puerto: 53_380,
        nombre: nombre.to_owned(),
        red: None,
    }
}

pub(super) fn rezagados(s: &mut State) {
    con_moviles(s);
    s.casa.web.rezagados = 1;
}

pub(super) fn invitacion_viva(s: &mut State) {
    con_moviles(s);
    s.casa.web.invitados = 1;
    s.casa.web.invitacion = Some(enlace(None));
    s.casa.lleva = Some("Metropolis (1927)".into());
}

pub(super) fn se_lo_llevan(s: &mut State) {
    invitacion_viva(s);
    s.casa.web.llevan = vec![45];
}
