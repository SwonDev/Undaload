//! Lo que se lee y se pulsa de una descarga, en todos los casos: su fila, el botón derecho y lo que hace cada
//! uno. Solo mira la pantalla, así que vale también para comprobar una versión anterior.

use std::collections::HashMap;

use super::*;
use crate::entregar::{abrir_menu, clave_menu};
use crate::reproduccion::Clase;
use crate::state::Verificacion;
use undaload_engines::manager::EnDisco;
use undaload_engines::verificacion::Resumen;

const ID: &str = "caso";
const MALO: &str = "trampa.exe";

#[derive(Clone, Debug)]
struct Caso {
    motor: EngineKind,
    estado: EstadoDescarga,
    progreso: f64,
    analisis: Option<Verificacion>,
    propia: bool,
    falta: Option<EnDisco>,
}

/// Lo que se ve de ella.
#[derive(Debug)]
struct Visto {
    /// Lo que dice su fila, sin el nombre.
    dice: Vec<String>,
    /// Los botones de su fila.
    botones: Vec<String>,
    /// Lo que se puede elegir en su menú.
    menu: Vec<String>,
}

fn limpia() -> Verificacion {
    Verificacion::Hecha(Resumen {
        analizados: 1,
        motores: vec!["clamscan".into()],
        ..Resumen::default()
    })
}

fn mala() -> Verificacion {
    Verificacion::Hecha(Resumen {
        aislados: vec![MALO.into()],
        ..Resumen::default()
    })
}

fn analisis() -> Vec<Option<Verificacion>> {
    let dudosa = Resumen {
        dudosos: vec!["raro.bin".into()],
        ..Resumen::default()
    };
    let grande = Resumen {
        grandes: vec!["enorme.iso".into()],
        parcial: true,
        ..Resumen::default()
    };
    let sin_aislar = Resumen {
        sin_aislar: vec![MALO.into()],
        parcial: true,
        ..Resumen::default()
    };
    vec![
        None,
        Some(Verificacion::Analizando),
        Some(limpia()),
        Some(Verificacion::Hecha(dudosa)),
        Some(Verificacion::Hecha(grande)),
        Some(mala()),
        Some(Verificacion::Hecha(sin_aislar)),
        Some(Verificacion::Fallo("sin antivirus".into())),
    ]
}

const MOTORES: [EngineKind; 4] = [
    EngineKind::Rqbit,
    EngineKind::Amule,
    EngineKind::Directa,
    EngineKind::Video,
];

fn ventana() -> Runtime<State> {
    let mut rt = escena("descargas", 1120.0);
    rt.update(|s, _| {
        s.registro.clear();
        s.altas.clear();
        s.novedades.clear();
        s.descarga_abierta = None;
        s.pantalla = Pantalla::Descargas;
    });
    rt
}

fn ver(rt: &mut Runtime<State>, c: &Caso) -> Visto {
    let c = c.clone();
    rt.update(move |s, _| {
        s.transferencias = vec![Transferencia {
            infohash: ID.into(),
            nombre: "Obra.mkv".into(),
            progreso: c.progreso,
            estado: c.estado,
            tamano: Some(4_000_000_000),
            motor: c.motor,
            velocidad: None,
            restante: None,
            ruta: Some("/tmp/undaload-matriz/Obra.mkv".into()),
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }];
        s.verificaciones = c.analisis.map(|v| (ID.to_owned(), v)).into_iter().collect();
        s.propias = c.propia.then(|| ID.to_owned()).into_iter().collect();
        s.en_disco = c.falta.map(|f| (ID.to_owned(), f)).into_iter().collect();
        s.para_ver = HashMap::from([(ID.to_owned(), Clase::Video)]);
        s.motivos.clear();
        s.cola.clear();
    });
    asentar(rt);
    let elementos = rt.elements();
    let fila = format!("descarga-{ID}");
    let suyos = || {
        elementos
            .iter()
            .filter(|e| e.path.contains(&fila) && a_la_vista(e))
    };
    let dice = suyos()
        .filter(|e| e.path.contains("/situacion-"))
        .filter_map(|e| e.text.clone())
        .collect();
    let botones = suyos()
        .filter(|e| es_control(e))
        .filter_map(|e| e.label.clone())
        .map(|l| l.replace("Obra.mkv", "Obra"))
        .collect();
    rt.update(|s, tx| abrir_menu(s, ID, clave_menu(ID), tx));
    rt.frame(0.02);
    let abierto = rt.popup_menu().map(crate::menus::elegibles);
    let menu: Vec<String> = abierto.unwrap_or_default();
    if !menu.is_empty() {
        rt.resolve_popup(None).expect("cerrar");
    }
    Visto {
        dice,
        botones,
        menu,
    }
}

fn casos() -> Vec<Caso> {
    use EstadoDescarga::{Completada, Descargando, EnCola, Error, Pausada};
    let mut casos = Vec::new();
    for motor in MOTORES {
        for analisis in analisis() {
            for (estado, progreso) in [
                (Descargando, 34.0),
                (EnCola, 0.0),
                (Pausada, 34.0),
                (Pausada, 100.0),
                (Error, 34.0),
                (Completada, 100.0),
            ] {
                // Solo un torrent se queda parado una vez entero.
                if progreso >= 100.0 && estado == Pausada && motor != EngineKind::Rqbit {
                    continue;
                }
                casos.push(Caso {
                    motor,
                    estado,
                    progreso,
                    analisis: analisis.clone(),
                    propia: false,
                    falta: None,
                });
            }
        }
    }
    casos
}

fn junta(faltas: &[String]) {
    assert!(
        faltas.is_empty(),
        "{} casos:\n{}",
        faltas.len(),
        faltas
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// Un tamaño a secas no dice qué le pasa.
fn dice_algo(dice: &[String]) -> bool {
    dice.iter().any(|t| {
        !t.trim().is_empty() && !t.trim().starts_with(|c: char| c.is_ascii_digit())
            || t.contains('%')
            // Que esté limpia es lo normal, y va con lo que ocupa: «4 GB · analizado».
            || t.ends_with("analizado")
    })
}

/// 1. Toda fila dice algo además del nombre y de lo que ocupa.
#[test]
fn toda_fila_dice_que_le_pasa() {
    let mut rt = ventana();
    let mudas: Vec<String> = casos()
        .iter()
        .filter_map(|c| {
            let v = ver(&mut rt, c);
            (!dice_algo(&v.dice)).then(|| format!("{c:?}: {:?}", v.dice))
        })
        .collect();
    junta(&mudas);
}

/// 2. Con malware no se llega al archivo ni se continúa, esté como esté, y se dice cuál es.
#[test]
fn con_malware_se_dice_cual_y_no_se_llega_a_el() {
    let mut rt = ventana();
    let mal: Vec<String> = casos()
        .iter()
        .filter(|c| {
            matches!(&c.analisis, Some(Verificacion::Hecha(r))
                if !(r.aislados.is_empty() && r.sin_aislar.is_empty()))
        })
        .filter_map(|c| {
            let v = ver(&mut rt, c);
            let lo_dice = v.dice.iter().any(|t| t.contains(MALO));
            let lleva = v.botones.iter().chain(&v.menu).any(|t| {
                [
                    "Finder",
                    "Ver Obra",
                    "Continuar",
                    "Reintentar",
                    "Abrir",
                    "Vista",
                ]
                .iter()
                .any(|no| t.contains(no))
            });
            (!lo_dice || lleva).then(|| format!("{c:?}: {v:?}"))
        })
        .collect();
    junta(&mal);
}

/// 3. Terminada es terminada, se comparta o no: lo mismo salvo compartir.
#[test]
fn una_terminada_ofrece_lo_mismo_aunque_ya_no_se_comparta() {
    let mut rt = ventana();
    let sin_compartir = |v: Visto| {
        let quita = |t: &String| !t.to_lowercase().contains("compartir");
        let botones: Vec<_> = v.botones.into_iter().filter(quita).collect();
        let menu: Vec<_> = v.menu.into_iter().filter(quita).collect();
        (botones, menu)
    };
    let distintas: Vec<String> = analisis()
        .into_iter()
        .filter_map(|analisis| {
            let mut c = Caso {
                motor: EngineKind::Rqbit,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                analisis,
                propia: false,
                falta: None,
            };
            let una = sin_compartir(ver(&mut rt, &c));
            c.estado = EstadoDescarga::Pausada;
            let otra = sin_compartir(ver(&mut rt, &c));
            (una != otra).then(|| format!("{:?}: {una:?} / {otra:?}", c.analisis))
        })
        .collect();
    junta(&distintas);
}

/// 4. Lo que tiene botón en la fila está también en el botón derecho, y lo que no, tampoco allí.
#[test]
fn la_fila_y_el_boton_derecho_ofrecen_lo_mismo() {
    let mut rt = ventana();
    let distintas: Vec<String> = casos()
        .iter()
        .filter_map(|c| {
            let v = ver(&mut rt, c);
            let en_la_fila = |que: &str| v.botones.iter().any(|b| b.contains(que));
            let en_el_menu = |que: &str| v.menu.iter().any(|b| b.starts_with(que));
            // El botón de lo dudoso lleva al mismo sitio, después de explicarlo.
            let finder =
                en_la_fila("en el Finder") || en_la_fila("no se ha podido analizar del todo");
            let cuadra = finder == en_el_menu("Mostrar en el Finder")
                && en_la_fila("Ver Obra") == en_el_menu("Ver")
                && ["Pausar", "Continuar", "Reintentar"]
                    .iter()
                    .all(|que| en_la_fila(que) == en_el_menu(que));
            (!cuadra).then(|| format!("{c:?}: {v:?}"))
        })
        .collect();
    junta(&distintas);
}

/// Lo que ya no está no se ofrece ver ni enseñar, venga de donde venga, y se dice.
#[test]
fn lo_que_ya_no_esta_se_dice_en_todos_los_motores() {
    let mut rt = ventana();
    let mal: Vec<String> = MOTORES
        .into_iter()
        .flat_map(|motor| [(motor, None), (motor, Some(limpia()))])
        .filter_map(|(motor, analisis)| {
            let c = Caso {
                motor,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                analisis,
                propia: false,
                falta: Some(EnDisco::Falta),
            };
            let v = ver(&mut rt, &c);
            let lo_dice = v.dice.iter().any(|t| t.contains("No está en su carpeta"));
            let bueno = v.dice.iter().any(|t| t.contains("Sin malware"));
            let ofrece = v
                .botones
                .iter()
                .chain(&v.menu)
                .any(|t| t.contains("Finder") || t.contains("Ver Obra") || t == "Ver");
            (!lo_dice || bueno || ofrece).then(|| format!("{c:?}: {v:?}"))
        })
        .collect();
    junta(&mal);
}
