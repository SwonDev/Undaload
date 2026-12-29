//! Llegar a todo desde el Mac: qué se abre con doble clic y lo demás que se pide sobre este Mac.

use crate::errores::{Aviso, Lleva};
use std::path::PathBuf;
use std::sync::Arc;

use undaload_engines::apps::{App, Huerfano};
use undaload_engines::arranque::{Alcance, Arranque, Cuando, Defensa, Firmante};
use undaload_engines::desinstalar::{Impedimento, Quitado, Resto};
use undaload_engines::examen::{Avance, Encontrado, Informe, SinMirar};
use undaload_sources::opinion::Opinion;

use crate::llegar::apps::Paso;
use crate::llegar::arranque::Visto;
use crate::llegar::buscar::Elegida;
use crate::llegar::examen::{Cada, EnMarcha};
use crate::llegar::opinion::Paso as DeOpinion;
use crate::llegar::{Cuadro, atajos, buscar, desde_fuera as fuera, por_defecto};
use crate::state::{Dialogo, State, Tono};

use super::ajustes;

pub(super) fn abrir_con(s: &mut State) {
    ajustes(s);
    por_defecto::de_muestra(s);
    s.dialogo = Some(Dialogo::Llegar(Cuadro::PorDefecto));
}

pub(super) fn abrir_con_mirando(s: &mut State) {
    ajustes(s);
    s.dialogo = Some(Dialogo::Llegar(Cuadro::PorDefecto));
}

pub(super) fn abrir_con_ofrecido(s: &mut State) {
    super::descargas(s);
    s.aviso = Some(Aviso {
        texto: "¿Abrir siempre estos archivos con Undaload?".to_owned(),
        detalle: "Eliges cuáles y puedes volver atrás".to_owned(),
        tono: Tono::Bien,
        hasta: Some(f64::INFINITY),
        lleva: Some(Lleva::AbrirCon),
    });
}

fn con_la_paleta(s: &mut State, elegida: Elegida) {
    super::descargas(s);
    s.aviso = None;
    buscar::de_muestra(s, "metr");
    s.dialogo = Some(Dialogo::Ordenes {
        texto: rune::TextEdit::new("metr"),
        elegida,
    });
}

/// Lo tuyo, una app y, detrás, el resto del Mac.
pub(super) fn paleta_encuentra(s: &mut State) {
    con_la_paleta(s, Elegida::default());
}

/// Se ha bajado con las flechas hasta un archivo: espacio lo enseña.
pub(super) fn paleta_espacio(s: &mut State) {
    let elegida = Elegida {
        para: "metr".to_owned(),
        cual: Some("casa:2".to_owned()),
    };
    con_la_paleta(s, elegida);
}

/// La que sale encima de otra app: `--window paleta`.
pub(super) fn paleta_sola(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    fuera::de_muestra(s, "metr");
}

pub(super) fn desde_fuera(s: &mut State) {
    ajustes(s);
    fuera::elegir(s);
}

pub(super) fn desde_fuera_elegida(s: &mut State) {
    ajustes(s);
    s.preferencias.atajo_global = "ctrl+alt+u".to_owned();
    s.dialogo = Some(Dialogo::Llegar(Cuadro::DesdeCualquierApp));
}

pub(super) fn ayuda_grabando(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    s.preferencias
        .atajos
        .insert("compartir".to_owned(), "shift+cmd+y".to_owned());
    s.dialogo = Some(Dialogo::Ayuda);
    atajos::grabar(s, "anadir");
}

pub(super) fn ayuda_choca(s: &mut State) {
    ayuda_grabando(s);
    s.llegar.atajos.no = Some(atajos::No {
        texto: "⌘3 ya es «Descargas», que lo perdería".to_owned(),
        de: Some(("ver-descargas", "cmd+3".to_owned())),
    });
}

fn en_casa(ruta: &str) -> PathBuf {
    let casa = std::env::var("HOME").unwrap_or_else(|_| "/Users/ana".to_owned());
    PathBuf::from(casa).join(ruta)
}

fn con_cuadro(s: &mut State, cuadro: Cuadro) {
    ajustes(s);
    s.dialogo = Some(Dialogo::Llegar(cuadro));
}

pub(super) fn analizar(s: &mut State) {
    con_cuadro(s, Cuadro::Analizar);
}

pub(super) fn analizar_marcha(s: &mut State) {
    con_cuadro(s, Cuadro::Analizar);
    s.llegar.examen.en_marcha = Some(EnMarcha::de_muestra(
        en_casa("Downloads"),
        Arc::new(Avance::de_muestra(12_480, 48_300_000_000, 1)),
    ));
}

const DIA: i64 = 86_400;

fn informe_de_muestra() -> Informe {
    let malo = Encontrado {
        ruta: en_casa("Downloads/Factura pendiente/factura-2026.pdf.exe"),
        sha256: "275a021bbfb6489e54d471899f7db9d1663fc695ec2fe2a2c4538aabf651fd0f".to_owned(),
        por_que: vec![
            "Se hace pasar por un documento y es un programa".to_owned(),
            "El antivirus lo reconoce: Win.Trojan.Agent".to_owned(),
        ],
    };
    let dudoso = Encontrado {
        ruta: en_casa("Downloads/instalador-viejo.pkg"),
        sha256: "b".repeat(64),
        por_que: vec!["Trae una nota de las que acompañan a las descargas falsas".to_owned()],
    };
    let sin = |ruta: &str, por_que: &str| SinMirar {
        ruta: en_casa(ruta),
        por_que: por_que.to_owned(),
    };
    let acabo = crate::consultor::ahora() - DIA;
    Informe {
        que: en_casa("Downloads"),
        empezo: acabo - 700,
        acabo,
        mirados: 12_480,
        bytes: 48_300_000_000,
        malos: vec![malo],
        cuantos_malos: 1,
        dudosos: vec![dudoso],
        cuantos_dudosos: 1,
        sin_mirar: vec![
            sin(
                "Downloads/copia.dmg",
                "Es demasiado grande para el antivirus",
            ),
            sin(
                "Downloads/privado",
                "macOS no deja leerla. Para mirarla, da a Undaload «Acceso total al disco» en Ajustes del Sistema",
            ),
        ],
        cuantos_sin_mirar: 2,
        en_nube: 14,
        excluidos: 1,
        con_antivirus: true,
        ..Informe::default()
    }
}

pub(super) fn analizar_informe(s: &mut State) {
    con_cuadro(s, Cuadro::Analizar);
    let i = informe_de_muestra();
    let huella = i.malos[0].sha256.clone();
    s.llegar.opiniones.de.insert(
        i.malos[0].ruta.clone(),
        DeOpinion::Hecha(
            Opinion::Conocida {
                malos: 61,
                raros: 1,
                miraron: 70,
                cuando: Some(i.acabo - 30 * DIA),
            },
            huella,
        ),
    );
    s.llegar.examen.guardado.informe = Some(i);
}

pub(super) fn analizar_limpio(s: &mut State) {
    con_cuadro(s, Cuadro::Analizar);
    let g = &mut s.llegar.examen.guardado;
    g.informe = Some(Informe {
        malos: Vec::new(),
        cuantos_malos: 0,
        dudosos: Vec::new(),
        cuantos_dudosos: 0,
        sin_mirar: Vec::new(),
        cuantos_sin_mirar: 0,
        en_nube: 0,
        excluidos: 0,
        iguales: 9_310,
        ..informe_de_muestra()
    });
    g.cada = Cada::Semana;
    g.que = en_casa("Downloads");
    g.menos = vec![en_casa("Documents/Trabajo")];
}

fn app(nombre: &str, id: &str, version: &str) -> App {
    App {
        ruta: PathBuf::from("/Applications").join(format!("{nombre}.app")),
        id: id.to_owned(),
        nombre: nombre.to_owned(),
        version: Some(version.to_owned()),
        piezas: Vec::new(),
    }
}

pub(super) fn quitar_apps(s: &mut State) {
    con_cuadro(s, Cuadro::Apps);
    s.llegar.apps.lista = Some(vec![
        app("Audacity", "org.audacityteam.audacity", "3.7.4"),
        app(
            "Editor de fotos con un nombre larguísimo que no cabe en una línea",
            "org.faena.fotos",
            "12.0.1",
        ),
        app("Faena", "org.faena.app", "2.1"),
        app("IINA", "com.colliderli.iina", "1.4.2"),
        app("VLC", "org.videolan.vlc", "3.0.23"),
    ]);
    // La última aún se está midiendo.
    s.llegar.apps.ocupan = s
        .llegar
        .apps
        .lista
        .iter()
        .flatten()
        .zip([198_000_000, 2_140_000_000, 412_000_000, 96_300_000])
        .map(|(a, ocupa)| (a.ruta.clone(), ocupa))
        .collect();
}

fn resto(ruta: &str, que: &'static str, ocupa: Option<u64>) -> Resto {
    Resto {
        ruta: en_casa(ruta),
        que,
        ocupa,
    }
}

pub(super) fn quitar_app(s: &mut State) {
    con_cuadro(s, Cuadro::QuitarApp);
    let suya = app("Faena", "org.faena.app", "2.1");
    let restos = vec![
        resto(
            "Library/Application Support/org.faena.app",
            "Sus datos",
            Some(1_240_000_000),
        ),
        resto(
            "Library/Preferences/org.faena.app.plist",
            "Sus ajustes",
            Some(4_096),
        ),
        resto(
            "Library/Containers/org.faena.app.widget",
            "Sus datos, guardados aparte por macOS",
            None,
        ),
    ];
    s.llegar.apps.elegidos = restos.iter().map(|r| r.ruta.clone()).collect();
    s.llegar.apps.elegidos.remove(&restos[1].ruta);
    s.llegar.apps.cual = Some(suya.clone());
    s.llegar.apps.paso = Paso::Lista(Box::new(undaload_engines::apps::Vista::de_muestra(
        suya,
        412_000_000,
        restos,
        vec![en_casa("Library/Application Support/Faena")],
        vec!["/Library/LaunchDaemons/org.faena.app.plist".into()],
    )));
}

pub(super) fn quitar_app_hecha(s: &mut State) {
    quitar_app(s);
    s.llegar.apps.paso = Paso::Hecha(Quitado {
        quedan: vec![en_casa("Library/Preferences/org.faena.app.plist")],
        fallos: vec![en_casa("Library/Containers/org.faena.app.widget")],
        tirados: Vec::new(),
    });
}

pub(super) fn quitar_app_abierta(s: &mut State) {
    quitar_app(s);
    s.llegar.apps.paso = Paso::Impedida(Impedimento::Abierto);
}

pub(super) fn restos_de_apps(s: &mut State) {
    con_cuadro(s, Cuadro::Restos);
    let hace = |dias: u64| {
        std::time::SystemTime::now().checked_sub(std::time::Duration::from_secs(dias * 86_400))
    };
    let hay = vec![
        Huerfano {
            id: "net.vieja.editor".to_owned(),
            restos: vec![
                resto(
                    "Library/Application Support/net.vieja.editor",
                    "Sus datos",
                    Some(860_000_000),
                ),
                resto(
                    "Library/Saved Application State/net.vieja.editor.savedState",
                    "Cómo estaban sus ventanas",
                    Some(120_000),
                ),
            ],
            ultima: hace(400),
        },
        Huerfano {
            id: "com.juegos.olvidado".to_owned(),
            restos: vec![
                resto(
                    "Library/WebKit/com.juegos.olvidado",
                    "Datos de sus páginas",
                    Some(33_000_000),
                ),
                resto(
                    "Library/Preferences/com.juegos.olvidado.plist",
                    "Sus ajustes",
                    Some(2_048),
                ),
            ],
            ultima: hace(95),
        },
    ];
    s.llegar.apps.elegidos = hay[0].restos.iter().map(|r| r.ruta.clone()).collect();
    s.llegar.apps.huerfanos = Some(hay);
}

pub(super) fn restos_ninguno(s: &mut State) {
    con_cuadro(s, Cuadro::Restos);
    s.llegar.apps.huerfanos = Some(Vec::new());
}

pub(super) fn arranca_solo(s: &mut State) {
    con_cuadro(s, Cuadro::Arranque);
    let uno = |nombre: &str, programa: &str, alcance, cuando, firmante, nuevo| Arranque {
        nombre: nombre.to_owned(),
        ficha: PathBuf::from("/Library/LaunchDaemons").join(format!("{nombre}.plist")),
        programa: Some(programa.into()),
        alcance,
        cuando,
        apagado: false,
        firmante,
        nuevo,
    };
    s.llegar.arranque = Some(Visto {
        hay: vec![
            uno(
                "com.update.helper.agent",
                "/Users/Shared/.up/helper",
                Alcance::Tuyo,
                Cuando::Siempre,
                Firmante::Nadie,
                true,
            ),
            uno(
                "net.vieja.editor.sync",
                "/Applications/Editor.app/Contents/MacOS/sync",
                Alcance::DeTodos,
                Cuando::Cada(3_600),
                Firmante::NoEsta,
                false,
            ),
            uno(
                "org.faena.actualizador",
                "/Library/Faena/actualizador",
                Alcance::DelMac,
                Cuando::ASuHora,
                Firmante::De("Faena, S.L.".to_owned()),
                false,
            ),
        ],
        defensas: vec![
            (Defensa::Cifrado, Some(true)),
            (Defensa::Cortafuegos, Some(false)),
            (Defensa::Actualizaciones, None),
        ],
        antes: crate::consultor::ahora() - 20 * DIA,
    });
    let primera = s.llegar.arranque.as_ref().and_then(|v| v.hay.first());
    s.llegar.arranque_abierto = primera.map(|a| a.ficha.clone());
}

pub(super) fn arranca_mirando(s: &mut State) {
    con_cuadro(s, Cuadro::Arranque);
}

pub(super) fn ajustes_seguridad(s: &mut State) {
    ajustes(s);
    s.llegar.examen.guardado.informe = Some(informe_de_muestra());
    s.selectores.filtro = rune::TextEdit::new("seguridad");
}

pub(super) fn soltada_una_app(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    crate::biblioteca::acciones::preguntar_por(s, &["/Applications/Faena.app".into()]);
}
