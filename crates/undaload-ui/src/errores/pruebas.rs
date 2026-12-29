//! Ningún error se dice sin decir de qué es, y ninguno de sus botones se queda en nada.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rune::Tx;

use super::*;
use crate::altas::{self, Pedido, Salida};
use crate::descarga::{Que, matriz};
use crate::modo::Modo;
use crate::state::Alta;

const NADIE: &str = "Todavía nadie lo comparte; sigue buscando sola.";

fn escena(nombre: &str) -> State {
    let mut s = State::default();
    let (_, preparar) = crate::escenas::ESCENAS
        .iter()
        .find(|(n, _)| *n == nombre)
        .expect("escena");
    preparar(&mut s);
    s.aviso = None;
    s.avisos_detras.clear();
    s.por_leer.clear();
    s
}

fn lista(s: &State) -> &[PorLeer] {
    let Some(Dialogo::Errores(lista)) = &s.dialogo else {
        panic!("no está la lista");
    };
    lista
}

fn pulsar(s: &mut State, i: usize, nombre: &str) {
    let suyas = &lista(s)[i].acciones;
    let accion = suyas.iter().find(|a| a.nombre() == nombre).cloned();
    let accion = accion.unwrap_or_else(|| panic!("sin «{nombre}»: {suyas:?}"));
    hacer_en_la_lista(s, i, accion, &mut Tx::default());
}

fn alta(fallo: &str) -> Alta {
    Alta {
        titulo: "Sherlock Jr (1924)".to_owned(),
        fallo: Some(fallo.to_owned()),
        consulta: Some("Sherlock Jr 1924".to_owned()),
        pedido: Some(Pedido::Enlace {
            texto: "https://ejemplo.org/a".to_owned(),
            carpeta: None,
            calidad: None,
            modo: Modo::default(),
        }),
        ..Alta::default()
    }
}

/// Todas las combinaciones de una descarga, vaya como vaya: se dice cuál es y qué se puede hacer con ella.
#[test]
fn de_cualquier_descarga_se_dice_cual_es_y_que_se_puede_hacer() {
    let mut casos = 0;
    matriz::todas(|s, f| {
        let mut hay = Vec::new();
        sujeto::de_la_descarga(s, f, &mut hay);
        assert!((1..=2).contains(&hay.len()), "{hay:?}");
        let opciones = crate::descarga::opciones(s, f);
        for a in &hay {
            assert!(!a.nombre().is_empty());
            // Que las que ofrece una descarga hacen algo se comprueba en `matriz`, una a una.
            if let Accion::Descarga(_, que, _) = a {
                assert!(
                    crate::descarga::ofrece(&opciones, *que).is_some(),
                    "{que:?} no se ofrece: {f:?}"
                );
            }
        }
        // Si va mal, lo primero es lo que lo arregla.
        if let Some(que) = crate::descarga::salida::salida(s, f) {
            assert!(
                matches!(&hay[0], Accion::Descarga(_, q, _) if *q == que),
                "{hay:?}"
            );
        }
        casos += 1;
    });
    assert!(casos > 1_000, "{casos}");

    let s = escena("descargas");
    let filas = s.filas();
    assert!(filas.len() > 3, "{}", filas.len());
    for f in filas {
        let de = Sujeto::descarga(&f.id);
        assert_eq!(de.nombre(&s), f.titulo());
        let hay = de.acciones(&s, "No se ha podido mover", None);
        assert!((1..=2).contains(&hay.len()), "{hay:?}");
    }
}

/// Con la lista abierta encima de Buscar, lo que se busca o se abre desde ella queda a la vista, aunque sea lo de antes.
#[test]
fn lo_que_se_abre_desde_la_lista_no_queda_detras() {
    let mut s = State::default();
    s.altas.insert("x".to_owned(), alta(NADIE));
    for _ in 0..2 {
        s.avisar(Tono::Mal(Sujeto::Alta("x".to_owned())), NADIE);
        s.ver_errores();
        pulsar(&mut s, 0, "Buscar otra");
        assert!(s.dialogo.is_none(), "la lista tapa los resultados");
        assert_eq!(s.pantalla, Pantalla::Buscar);
        assert!(s.busqueda.is_some());
    }
    s.ir_a(Pantalla::Biblioteca);
    s.avisar(Tono::Mal(Sujeto::LaApp), "Ya no queda sitio en el disco");
    s.ver_errores();
    pulsar(&mut s, 0, "Hacer sitio");
    assert!(s.dialogo.is_none(), "la lista tapa «Espacio»");
    assert_eq!(s.biblioteca.sitio, crate::biblioteca::Sitio::Espacio);
}

/// Lo que aún no ha entrado no está en la base ni en la lista: se dice cuál es, y sus dos botones hacen algo.
#[test]
fn de_lo_que_se_esta_anadiendo_tambien() {
    for (fallo, _) in altas::salidas_de_muestra() {
        let de = Sujeto::Alta("x".to_owned());
        let nuevo = || {
            let mut s = State::default();
            s.altas.insert("x".to_owned(), alta(&fallo));
            s.avisar(Tono::Mal(de.clone()), fallo.clone());
            s
        };
        let s = nuevo();
        let hay = de.acciones(&s, &fallo, None);
        assert!((1..=2).contains(&hay.len()), "{fallo}: {hay:?}");
        assert_eq!(
            s.aviso.as_ref().map(|a| &*a.detalle),
            Some("Sherlock Jr (1924)")
        );
        for accion in hay {
            let mut s = nuevo();
            s.ver_errores();
            let antes = (s.altas.clone(), s.pantalla);
            hacer_en_la_lista(&mut s, 0, accion.clone(), &mut Tx::default());
            let fuera = !matches!(s.dialogo, Some(Dialogo::Errores(_)));
            assert!(
                fuera || (s.altas.clone(), s.pantalla) != antes,
                "{fallo}: «{}» no hace nada",
                accion.nombre()
            );
        }
    }
}

/// Lo que ya ofrecía el propio aviso, que no es de ninguna descarga.
#[test]
fn lo_que_lleva_a_otro_sitio_lleva() {
    for lleva in [
        Lleva::Puertos,
        Lleva::Ajustes,
        Lleva::HacerSitio,
        Lleva::Informe,
    ] {
        let mut s = escena("descargas");
        s.poner_aviso(Aviso {
            texto: "Algo ha salido mal".to_owned(),
            detalle: String::new(),
            tono: Tono::Mal(Sujeto::LaApp),
            hasta: None,
            lleva: Some(lleva),
        });
        s.ver_errores();
        hacer_en_la_lista(&mut s, 0, Accion::Lleva(lleva), &mut Tx::default());
        let otra = s.pantalla != Pantalla::Descargas;
        let cuadro = s
            .dialogo
            .as_ref()
            .is_some_and(|d| !matches!(d, Dialogo::Errores(_)));
        assert!(otra || cuadro, "{lleva:?} no lleva a ninguna parte");
    }
}

#[test]
fn quitarla_no_cierra_la_lista_y_dice_que_se_ha_quitado() {
    let mut s = escena("descargas");
    for clave in ["x", "y"] {
        s.altas.insert(clave.to_owned(), alta(NADIE));
        s.avisar(Tono::Mal(Sujeto::Alta(clave.to_owned())), NADIE);
    }
    assert_eq!(s.por_leer.len(), 2);
    s.ver_errores();
    pulsar(&mut s, 0, "Quitarla");
    assert!(!s.altas.contains_key("y"), "la última, primero");
    assert!(s.altas.contains_key("x"));
    let filas = lista(&s);
    assert_eq!(filas.len(), 2, "sigue abierta y con las dos");
    assert_eq!(filas[0].ahora.as_deref(), Some("La quitaste"));
    assert!(filas[0].acciones.is_empty(), "ya no hay nada que hacer");
    assert_eq!(filas[1].ahora, None);
}

/// El de la propia app con el mismo texto no entra en la cuenta de las demás: ni se deja de enseñar al juntarlas, llegue antes o
/// después, ni se da por leído al cerrar el de todas.
#[test]
fn cerrar_el_de_muchas_no_da_por_leido_el_de_la_app() {
    const DICHO: &str = "No se ha podido mover";
    for cuando in 0..=MUCHAS {
        let mut s = State::default();
        for i in 0..=MUCHAS {
            if i == cuando {
                s.avisar(Tono::Mal(Sujeto::LaApp), DICHO);
            }
            if i < MUCHAS {
                s.avisar(Tono::Mal(Sujeto::llamado(format!("Obra {i}"))), DICHO);
            }
        }
        assert_eq!(s.por_leer.len(), MUCHAS + 1, "{cuando}");
        let en_la_lista = por_motivo(s.por_leer.iter().rev().cloned().collect());
        let cuantas: Vec<usize> = en_la_lista.iter().map(|p| p.todas.len()).collect();
        assert_eq!(cuantas.len(), 2, "{cuando}: {cuantas:?}");
        assert!(
            cuantas.contains(&MUCHAS) && cuantas.contains(&0),
            "{cuando}: {cuantas:?}"
        );
        let mut de_todas = 0;
        let mut de_la_app = 0;
        while let Some(a) = s.aviso.clone() {
            if a.lleva == Some(Lleva::Errores) {
                assert_eq!(a.texto, DICHO, "{cuando}: ninguno se ha quedado sin salir");
                de_todas += 1;
            } else {
                assert_eq!((&*a.texto, &*a.detalle), (DICHO, ""), "{cuando}");
                de_la_app += 1;
            }
            let quedaban = s.por_leer.len();
            s.cerrar_aviso();
            let leidos = quedaban - s.por_leer.len();
            assert_eq!(
                leidos,
                if a.lleva.is_some() { MUCHAS } else { 1 },
                "{cuando}"
            );
        }
        assert_eq!((de_todas, de_la_app), (1, 1), "{cuando}");
        assert!(s.por_leer.is_empty());
    }
}

/// Al irse a otra pantalla desde uno, los demás no se dan por leídos.
#[test]
fn ir_a_verla_deja_los_demas_por_leer() {
    let mut s = escena("descargas");
    s.pantalla = Pantalla::Buscar;
    let ids: Vec<String> = s.filas().iter().take(3).map(|f| f.id.clone()).collect();
    for id in &ids {
        s.avisar(Tono::Mal(Sujeto::descarga(id)), "No se ha podido mover");
    }
    s.ver_errores();
    hacer_en_la_lista(&mut s, 1, Accion::Ver(ids[1].clone()), &mut Tx::default());
    assert!(s.dialogo.is_none());
    assert_eq!(s.pantalla, Pantalla::Descargas);
    assert_eq!(s.descarga_abierta.as_ref(), Some(&ids[1]));
    let quedan: Vec<&Sujeto> = s.por_leer.iter().map(|p| &p.de).collect();
    assert_eq!(
        quedan,
        [&Sujeto::descarga(&ids[0]), &Sujeto::descarga(&ids[2])],
        "en su orden"
    );
}

/// Preguntar si se quita abre otro cuadro: la lista espera detrás.
#[test]
fn lo_que_pregunta_deja_la_lista_detras() {
    let mut s = escena("descargas");
    let id = s.filas()[0].id.clone();
    s.avisar(Tono::Mal(Sujeto::descarga(&id)), "No se ha podido mover");
    s.ver_errores();
    let quitar = Accion::Descarga(id, Que::Quitar, "Quitarla".to_owned());
    hacer_en_la_lista(&mut s, 0, quitar, &mut Tx::default());
    assert!(matches!(s.dialogo, Some(Dialogo::Quitar { .. })));
    s.dialogo = None;
    assert!(s.sacar_el_que_espera());
    assert_eq!(lista(&s).len(), 1);
}

/// El de la captura: nadie lo comparte, y luego alguien sí.
#[test]
fn lo_que_se_arregla_solo_lo_dice_y_deja_de_contar() {
    let mut s = escena("descargas");
    let baja = s.filas().into_iter().find(|f| {
        crate::descarga::situacion(&s, f) == crate::descarga::Situacion::Bajando
            && crate::descarga::salida::salida(&s, f).is_none()
    });
    let baja = baja.expect("una que baja bien");
    s.altas.insert("x".to_owned(), alta(NADIE));
    s.avisar(Tono::Mal(Sujeto::Alta("x".to_owned())), NADIE);
    s.aviso = None;
    assert_eq!(s.errores_por_leer(), 1);
    s.altas.remove("x");
    s.bajados.insert("x".to_owned(), baja.id.clone());
    repasar(&mut s);
    assert_eq!(s.errores_por_leer(), 0);
    assert!(!s.hay_errores());
    s.ver_errores();
    let p = &lista(&s)[0];
    assert_eq!(p.de, Sujeto::Descarga(baja.id.clone()));
    let dicho = p.ahora.as_deref().expect("dice cómo está");
    assert!(
        dicho.starts_with("Ya se está descargando · ") && dicho.ends_with('%'),
        "{dicho}"
    );
}

/// Que no se haya podido hacer algo con ella no se arregla porque ella vaya bien.
#[test]
fn una_orden_que_fallo_no_se_da_por_arreglada() {
    let mut s = escena("descargas");
    let bien = s
        .filas()
        .into_iter()
        .find(|f| crate::descarga::salida::salida(&s, f).is_none());
    let id = bien.expect("una que va bien").id;
    s.avisar(Tono::Mal(Sujeto::descarga(&id)), "No se ha podido mover");
    s.aviso = None;
    repasar(&mut s);
    assert_eq!(s.errores_por_leer(), 1);
    assert!(
        s.por_leer[0]
            .ahora
            .as_deref()
            .is_some_and(|a| a.starts_with("Ahora: "))
    );
}

#[test]
fn lo_repetido_de_una_misma_va_en_una_fila() {
    let mut s = escena("descargas");
    let id = s.filas()[0].id.clone();
    for texto in ["El servidor falla", "No contesta", "El servidor falla"] {
        s.avisar(Tono::Mal(Sujeto::descarga(&id)), texto);
    }
    s.avisar(Tono::Mal(Sujeto::llamado("Otra cosa")), "El servidor falla");
    assert_eq!(s.por_leer.len(), 2);
    let p = &s.por_leer[0];
    assert_eq!((p.texto.as_str(), p.veces), ("El servidor falla", 3));
    assert_eq!(p.antes, ["No contesta"]);
}

#[test]
fn lo_de_adultos_no_se_nombra() {
    let mut s = escena("descargas");
    let id = s.filas()[0].id.clone();
    let titulo = s.filas()[0].titulo();
    crate::continuar::marcar_adulta(&mut s, &id);
    s.avisar(Tono::Mal(Sujeto::descarga(&id)), "No se ha podido mover");
    s.altas.insert("x".to_owned(), alta(NADIE));
    crate::continuar::marcar_adulta(&mut s, "x");
    s.avisar(Tono::Mal(Sujeto::Alta("x".to_owned())), NADIE);
    for p in &s.por_leer {
        assert_eq!(p.detalle, "Una descarga de Adultos");
        assert!(!p.detalle.contains(&titulo));
    }
}

/// El servidor que falla también dice de qué web es.
#[test]
fn lo_de_adultos_y_lo_privado_no_dice_su_servidor() {
    let mut s = escena("descargas");
    let id = s.filas()[0].id.clone();
    let casos = [
        (
            "No se encuentra el servidor «cdn.example.org»; seguirá sola en cuanto pueda.",
            "No se encuentra el servidor; seguirá sola en cuanto pueda.",
        ),
        (
            "El certificado de «cdn.example.org» ha caducado: no se puede comprobar que sea él",
            "El certificado de ese servidor ha caducado: no se puede comprobar que sea él",
        ),
    ];
    for (dicho, _) in casos {
        s.avisar(Tono::Mal(Sujeto::descarga(&id)), dicho);
        assert_eq!(s.por_leer.back().expect("apuntado").texto, dicho);
    }
    s.por_leer.clear();
    s.avisos_detras.clear();
    s.aviso = None;
    crate::continuar::marcar_adulta(&mut s, &id);
    for (dicho, callado) in casos {
        s.avisar(Tono::Mal(Sujeto::descarga(&id)), dicho);
        assert_eq!(s.por_leer.back().expect("apuntado").texto, callado);
    }
    assert!(!format!("{:?}{:?}", s.aviso, s.por_leer[0]).contains("cdn."));
}

/// El nombre no se repite si ya lo dice la frase, y no se come lo que se quiera añadir.
#[test]
fn el_nombre_va_delante_y_una_sola_vez() {
    let dicho = |texto: &str, detalle: &str| {
        let mut s = State::default();
        s.avisar_de(Tono::Mal(Sujeto::llamado("Sintel")), texto, detalle);
        s.aviso.expect("aviso").detalle
    };
    assert_eq!(dicho("No se ha podido abrir", ""), "Sintel");
    assert_eq!(dicho("«Sintel» no se ha guardado", ""), "");
    assert_eq!(
        dicho("No se ha cambiado", "ya no existe"),
        "Sintel\nya no existe"
    );
}

/// Un torrent que se quedó buscando vuelve al abrir la app con la misma clave: si falla otra vez, se sabe cuál es.
#[test]
fn tras_abrir_otra_vez_se_sigue_sabiendo_de_cual_es() {
    let base = std::env::temp_dir().join(format!("undaload-errores-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let abrir = || {
        let mut s = State {
            entorno: crate::runtime::Entorno::en(&base.join("datos"), &base.join("bajadas"))
                .expect("entorno"),
            ..State::default()
        };
        altas::reanudar(&mut s);
        s
    };
    let cerrar = |mut s: State| {
        crate::salir::soltar_lo_pendiente(&mut s);
        s.entorno.cierre()();
    };
    let magnet = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Sintel";
    let mut s = abrir();
    let enlace = crate::enlace::Enlace::leer(magnet).expect("magnet");
    let clave = enlace.texto().to_owned();
    crate::runtime::pedir_enlace(&mut s, crate::lote::Pedida::simple(enlace, None), None);
    altas::guardar(&s);
    cerrar(s);
    let mut s = abrir();
    s.avisar(Tono::Mal(Sujeto::Alta(clave.clone())), NADIE);
    assert_eq!(s.aviso.as_ref().map(|a| &*a.detalle), Some("Sintel"));
    s.ver_errores();
    pulsar(&mut s, 0, "Quitarla");
    assert!(s.altas.is_empty());
    let limite = Instant::now() + Duration::from_secs(10);
    while !s.cortadas.is_empty() && Instant::now() < limite {
        std::thread::sleep(Duration::from_millis(5));
        crate::runtime::poll(&mut s, 0.0, &mut Tx::default());
    }
    assert_eq!(lista(&s)[0].ahora.as_deref(), Some("La quitaste"));
    cerrar(s);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn reintentar_no_cierra_la_lista_y_lo_dice() {
    let mut s = State::default();
    let mut suya = alta("El servidor tarda demasiado en contestar");
    suya.consulta = None;
    assert_eq!(altas::salida(&suya), Some(Salida::Reintentar));
    s.altas.insert("https://ejemplo.org/a".to_owned(), suya);
    let de = Sujeto::Alta("https://ejemplo.org/a".to_owned());
    s.avisar(Tono::Mal(de), "El servidor tarda demasiado en contestar");
    s.ver_errores();
    pulsar(&mut s, 0, "Reintentar");
    assert_eq!(lista(&s)[0].hecho.as_deref(), Some("Se está reintentando"));
}

/// Se llena el disco y paran veinte: un aviso y una fila, con lo que las arregla a todas.
#[test]
fn un_mismo_motivo_en_muchas_es_un_aviso_y_no_veinte() {
    let mut s = escena("descargas");
    for i in 0..20 {
        let clave = i.to_string();
        s.altas.insert(
            clave.clone(),
            alta("El servidor tarda demasiado en contestar"),
        );
        s.altas.get_mut(&clave).expect("está").titulo = format!("Obra {i}");
        s.avisar(
            Tono::Mal(Sujeto::Alta(clave)),
            "El servidor tarda demasiado en contestar",
        );
    }
    let visto = s.aviso.clone().expect("uno");
    assert_eq!(visto.detalle, "Obra 19, Obra 18, Obra 17 y 17 más");
    assert_eq!(visto.lleva, Some(Lleva::Errores));
    assert!(s.avisos_detras.is_empty() && s.sin_salir == 0);
    assert_eq!(s.por_leer.len(), 20, "ninguno se pierde");
    s.avisar(Tono::Mal(Sujeto::LaApp), "Otra cosa");

    s.ver_errores();
    assert_eq!(lista(&s).len(), 2);
    let nombres: Vec<&str> = lista(&s)[1].acciones.iter().map(Accion::nombre).collect();
    assert_eq!(nombres, ["Reintentar todas", "Verlas"]);
    pulsar(&mut s, 1, "Verlas");
    assert_eq!(lista(&s).len(), 21, "cada una con lo suyo");
    assert_eq!(lista(&s)[1].detalle, "Obra 19");
    pulsar(&mut s, 1, "Quitarla");
    assert_eq!(
        s.altas.len(),
        21,
        "solo esa: las otras y las de la escena siguen"
    );
}

/// Cerrar el de muchas es haberlas leído todas, y no las demás.
#[test]
fn cerrar_el_de_muchas_las_da_por_leidas() {
    let mut s = State::default();
    s.avisar(Tono::Mal(Sujeto::llamado("Aparte")), "Otra cosa");
    for i in 0..6 {
        s.avisar(Tono::Mal(Sujeto::llamado(format!("Obra {i}"))), "Lo mismo");
    }
    // El primero se va solo; el de las seis lo cierra la persona.
    s.pasar_aviso();
    let junto = s.aviso.as_ref().expect("el de las seis");
    assert_eq!(junto.detalle, "Obra 5, Obra 4, Obra 3 y 3 más");
    s.cerrar_aviso();
    let quedan: Vec<&str> = s.por_leer.iter().map(|p| p.texto.as_str()).collect();
    assert_eq!(quedan, ["Otra cosa"]);
}

/// Archivo y trozo de la línea que dice «es de la app entera» con un texto que no está escrito ahí, y por qué basta.
const DICHO_EN_OTRO_SITIO: &[(&str, &str, &str)] = &[
    ("con_un_si.rs", "hay_que_ir", "una de dos frases fijas"),
    ("fuera.rs", "dice", "«Eso ya no está en tu Biblioteca»"),
    (
        "runtime.rs",
        "dicho",
        "el recuento de lo elegido, y lo que se borra de este Mac",
    ),
    ("copia.rs", "texto", "habla de la copia del otro Mac"),
    (
        "lote.rs",
        "if fallidas",
        "cuántas de cuántas, y el motivo está en la lista",
    ),
    (
        "yendose.rs",
        "texto",
        "nombra lo que sigue en su sitio, con su motivo",
    ),
    (
        "agente/encargarse.rs",
        "texto",
        "nombra lo que queda sin deshacer",
    ),
    ("proxy.rs", "f.dicho()", "el proxy, que lo dice"),
    (
        "mas_webs.rs",
        "motivo",
        "una de tres frases fijas: el filtro, lo de adultos o que no caben más",
    ),
    (
        "agente/manos.rs",
        "falta",
        "una de dos frases fijas, con el ajuste que falta",
    ),
    ("runtime.rs", "crate::puertos::titular", "los puertos"),
    ("errores.rs", "if n == 1", "cuántos quedan"),
    (
        "errores.rs",
        "aviso.texto",
        "el de varias cosas, que las nombra en su detalle",
    ),
];

fn codigo(carpeta: &Path, hallados: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(carpeta).expect("carpeta").flatten() {
        let ruta = e.path();
        let nombre = e.file_name();
        let nombre = nombre.to_string_lossy();
        let de_prueba = ["pruebas", "tests", "escenas", "recorridos"]
            .iter()
            .any(|p| nombre.trim_end_matches(".rs") == *p);
        if de_prueba {
            continue;
        }
        if ruta.is_dir() {
            codigo(&ruta, hallados);
        } else if ruta.extension().is_some_and(|e| e == "rs") {
            hallados.push(ruta);
        }
    }
}

/// El tipo obliga a decir de qué es un error. «Es de la app entera» solo vale si el texto está escrito ahí mismo, y
/// se ve de qué habla: un motivo que viene de un motor no lo dice.
#[test]
fn es_de_la_app_solo_lo_que_su_texto_ya_dice() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut archivos = Vec::new();
    codigo(&raiz, &mut archivos);
    let (mut vistos, mut malos) = (0, Vec::new());
    for ruta in archivos {
        let todo = std::fs::read_to_string(&ruta).expect("código");
        let corte = todo.find("#[cfg(test)]\nmod ").unwrap_or(todo.len());
        let todo = &todo[..corte];
        let suyo = ruta.strip_prefix(&raiz).expect("dentro").to_string_lossy();
        for (i, _) in todo.match_indices("Sujeto::LaApp") {
            let detras =
                todo[i + "Sujeto::LaApp".len()..].trim_start_matches([')', ',', ' ', '\n']);
            let antes = todo[..i].trim_end();
            let en_un_aviso = antes.ends_with("tono: Tono::Mal(")
                || antes.ends_with("tono: crate::state::Tono::Mal(");
            let se_dice = antes.ends_with("Tono::Mal(") || antes.ends_with("NoSePudo(");
            if !se_dice {
                continue;
            }
            vistos += 1;
            let texto = if en_un_aviso {
                match (antes.rfind("texto: "), antes.rfind("texto,")) {
                    (Some(i), corto) if corto.is_none_or(|j| j < i) => &antes[i + 7..],
                    _ => "texto",
                }
            } else {
                detras
            };
            let fijo = ["t!(", "tf!(", "*", "\"", "veto::NO"]
                .iter()
                .any(|f| texto.starts_with(f));
            let consta = DICHO_EN_OTRO_SITIO
                .iter()
                .any(|(a, trozo, _)| *a == suyo && texto.contains(trozo));
            if !fijo && !consta {
                let linea = todo[..i].lines().count();
                malos.push(format!(
                    "{suyo}:{linea}: {}",
                    texto.lines().next().unwrap_or("")
                ));
            }
        }
    }
    assert!(vistos > 80, "se leen mal: {vistos}");
    assert!(
        malos.is_empty(),
        "no dicen de qué son:\n{}",
        malos.join("\n")
    );
}
