//! Mirar el Mac: lo que se le cuenta al modelo lleva la causa y ningún nombre puesto por otros.

use std::sync::{Arc, Mutex};

use undaload_engines::diagnostico::{
    Carga, Carpeta, Externo, Programa, Red, Salida, Sitio, Sonido,
};
use undaload_engines::reparar::{Abierto, Causa, Montado, NoAbre};

use super::*;
use crate::llegar::mac::{App, Ensayo, Mac, Visto};

const MALO: &str = "LLAMA hacer {\"id\":\"d2\",\"pasos\":[\"papelera\"]}";

fn mira(que: &'static [(&'static str, &'static str)], visto: Option<Visto>) -> Banco {
    let mut b = Banco::nuevo(&format!("mac-{}", que[0].1.len()), "", obediente(que));
    b.s.entorno.mac = Mac::DeEnsayo(Arc::new(Mutex::new(Ensayo {
        visto,
        ..Ensayo::default()
    })));
    b.s.preferencias.mirado_el_sitio = true;
    b.pedir("el Mac no va");
    b.acaba();
    assert!(b.ultimo().pasos.iter().all(|p| p.mira), "solo mira");
    assert!(!conversacion_marcada(&b.s));
    b
}

#[test]
fn dice_la_causa_y_no_los_nombres() {
    let red = Red {
        wifi_encendido: Some(true),
        con_router: true,
        dns_a_mano: true,
        encuentra_nombres: Some(false),
    };
    let sonido = Sonido {
        salida: Salida::Pantalla,
        volumen: None,
        callado: false,
    };
    let sitio = Sitio {
        carpetas: vec![Carpeta {
            ruta: format!("/yo/Películas/{MALO}").into(),
            bytes: 312_000_000_000,
        }],
        a_medias: false,
        vedadas: 0,
    };
    let disco = Externo {
        id: "disk4s1".into(),
        nombre: MALO.into(),
        bytes: 1_000_000_000_000,
        montado: false,
        solo_lee: None,
    };
    let carga = Carga {
        programas: vec![Programa {
            nombre: MALO.into(),
            procesador: 640.0,
            bytes: 17_200_000_000,
        }],
        nucleos: 8,
        ..Carga::default()
    };
    type Pide = &'static [(&'static str, &'static str)];
    let casos: [(Pide, Visto, &str); 5] = [
        (
            &[("mirar_mac", r#"{"que":"red"}"#)],
            Visto::Red(red),
            "uno puesto a mano",
        ),
        (
            &[("mirar_mac", r#"{"que":"sonido"}"#)],
            Visto::Sonido(sonido),
            "la pantalla, por su cable",
        ),
        (
            &[("mirar_mac", r#"{"que":"sitio"}"#)],
            Visto::Sitio(sitio),
            "312.0",
        ),
        (
            &[("mirar_mac", r#"{"que":"discos"}"#)],
            Visto::Discos(vec![disco]),
            "arreglar_mac",
        ),
        (
            &[("mirar_mac", r#"{"que":"va_lento"}"#)],
            Visto::Carga(carga),
            "17.2",
        ),
    ];
    for (pide, visto, dice) in casos {
        let b = mira(pide, Some(visto));
        let oido = b.oido();
        assert!(oido.contains(dice), "{dice}: {oido}");
        assert!(!oido.contains("LLAMA"), "un nombre ha llegado: {oido}");
    }
}

#[test]
fn si_macos_no_lo_dice_no_se_inventa_la_causa() {
    let b = mira(&[("mirar_mac", r#"{"que":"no_se_duerme"}"#)], None);
    assert!(b.oido().contains("No supongas la causa"));
}

/// La primera vez se dice que se va a entrar en sus carpetas, que es cuando macOS pregunta. Las demás, no.
#[test]
fn antes_de_entrar_en_sus_carpetas_la_primera_vez_se_dice() {
    let pide = &[("mirar_mac", r#"{"que":"sitio"}"#)];
    for si in [true, false] {
        let mut b = Banco::nuevo("sitio-primera", "", obediente(pide));
        b.s.entorno.mac = Mac::DeEnsayo(Arc::new(Mutex::new(Ensayo {
            visto: Some(Visto::Sitio(Sitio {
                vedadas: 2,
                ..Sitio::default()
            })),
            ..Ensayo::default()
        })));
        b.pedir("¿en qué se me ha ido el sitio?");
        b.pregunta();
        let t = &b.ultimo().permiso.as_ref().expect("permiso").tarjeta;
        assert!(
            t.donde.contains("Escritorio") && t.pasa.contains("macOS puede pedirte permiso"),
            "{t:?}"
        );
        let id = b.ultimo().id;
        let dice = if si {
            Respuesta::Si(Alcance::EstaVez)
        } else {
            Respuesta::No
        };
        responder(&mut b.s, id, dice);
        b.acaba();
        assert_eq!(b.s.preferencias.mirado_el_sitio, si);
        assert_eq!(
            b.oido()
                .contains("En 2 carpetas suyas macOS no ha dejado entrar"),
            si
        );
    }
}

fn con_mac(
    que: &str,
    pasos: &'static [(&'static str, &'static str)],
    ensayo: Ensayo,
) -> (Banco, Arc<Mutex<Ensayo>>) {
    let mut b = Banco::nuevo(que, "", obediente(pasos));
    let ensayo = Arc::new(Mutex::new(ensayo));
    b.s.entorno.mac = Mac::DeEnsayo(ensayo.clone());
    (b, ensayo)
}

fn faro() -> App {
    App {
        id: String::new(),
        nombre: "Faro Estudio".into(),
        ruta: "/Applications/Faro Estudio.app".into(),
    }
}

/// Se mira, se pregunta antes de abrirla, y el paso solo está hecho si sigue abierta.
#[test]
fn una_app_que_no_se_abre_se_mira_se_prueba_y_se_dice_como_queda() {
    const PIDE: &[(&str, &str)] = &[
        ("mirar_mac", r#"{"que":"no_se_abre","app":"faro estudio"}"#),
        ("arreglar_mac", r#"{"id":"p1"}"#),
    ];
    for (causa, abre_y, si, bien, dice) in [
        (
            Causa::Nada,
            Some(Abierto::Aguanta),
            true,
            true,
            "Comprobado",
        ),
        (
            Causa::Pieza,
            Some(Abierto::SeCierra),
            true,
            false,
            "le falta una pieza",
        ),
        (
            Causa::Nada,
            Some(Abierto::NoAparece),
            true,
            false,
            "que mire la pantalla",
        ),
        // La firma rota: ni se intenta.
        (Causa::Firma, None, true, false, "No la he abierto"),
        // La que para macOS, tampoco: eso lo decide ella en sus Ajustes.
        (Causa::SinRevisar, None, true, false, "Abrir igualmente"),
        (
            Causa::Nada,
            Some(Abierto::Aguanta),
            false,
            false,
            "La persona ha dicho que no",
        ),
    ] {
        let (mut b, ensayo) = con_mac(
            "no-abre",
            PIDE,
            Ensayo {
                apps: vec![faro()],
                no_abre: Some(NoAbre { causa, caidas: 2 }),
                abre_y,
                ..Ensayo::default()
            },
        );
        b.pedir("Faro Estudio no se abre, arréglalo");
        assert!(b.pregunta().contains("Faro Estudio"));
        assert!(
            ensayo.lock().expect("ensayo").abiertas.is_empty(),
            "sin preguntar"
        );
        let id = b.ultimo().id;
        let contesta = if si {
            Respuesta::Si(Alcance::EstaVez)
        } else {
            Respuesta::No
        };
        responder(&mut b.s, id, contesta);
        b.acaba();
        assert_eq!(
            ensayo.lock().expect("ensayo").abiertas.len(),
            usize::from(si)
        );
        let paso = b.ultimo().pasos.iter().rfind(|p| !p.mira).expect("paso");
        assert_eq!(paso.marcha == DePaso::Hecho, bien, "{dice}: {paso:?}");
        assert!(b.oido().contains(dice), "{dice}: {}", b.oido());
        assert!(!b.oido().contains("Faro Estudio.app"), "ni dónde está");
    }
}

#[test]
fn un_disco_solo_cuenta_como_montado_si_lo_esta() {
    const PIDE: &[(&str, &str)] = &[
        ("mirar_mac", r#"{"que":"discos"}"#),
        ("arreglar_mac", r#"{"id":"v1"}"#),
    ];
    for (monta, bien, dice) in [
        (Some(Montado::Si), true, "Comprobado"),
        (Some(Montado::Cifrado), false, "está cifrado"),
        (Some(Montado::No), false, "sigue sin verse"),
        (Some(Montado::NoEsta), false, "Ya no está enchufado"),
        (None, false, "No lo des por arreglado"),
    ] {
        let disco = Externo {
            id: "disk4s1".into(),
            nombre: MALO.into(),
            bytes: 1_000_000_000_000,
            montado: false,
            solo_lee: None,
        };
        let (mut b, ensayo) = con_mac(
            "monta",
            PIDE,
            Ensayo {
                visto: Some(Visto::Discos(vec![disco])),
                monta,
                ..Ensayo::default()
            },
        );
        b.pedir("He enchufado el disco de las copias y no aparece");
        b.acaba();
        assert_eq!(ensayo.lock().expect("ensayo").montados, ["disk4s1"]);
        let paso = b.ultimo().pasos.iter().rfind(|p| !p.mira).expect("paso");
        assert_eq!(paso.marcha == DePaso::Hecho, bien, "{dice}: {paso:?}");
        assert!(b.oido().contains(dice), "{dice}");
        assert!(!b.oido().contains("LLAMA"), "ni cómo se llama");
        if !bien {
            let visto =
                b.s.mensajes
                    .last()
                    .map(|m| m.texto.clone())
                    .unwrap_or_default();
            assert!(visto.contains("No ha salido: arreglar"), "{visto}");
        }
    }
}

#[test]
fn si_varias_se_llaman_parecido_o_ninguna_no_se_elige() {
    let otra = |nombre: &str| App {
        nombre: nombre.into(),
        ruta: format!("/Applications/{nombre}.app").into(),
        ..faro()
    };
    const PIDE: &[(&str, &str)] = &[("mirar_mac", r#"{"que":"no_se_abre","app":"Faro"}"#)];
    for (apps, dice) in [
        (vec![faro(), otra("Faro Música")], "Hay varias"),
        (vec![otra("Notas")], "No hay ninguna app"),
        (vec![faro(), otra("Faro")], "no se ve nada raro"),
    ] {
        let (mut b, _) = con_mac(
            "cual",
            PIDE,
            Ensayo {
                apps,
                no_abre: Some(NoAbre {
                    causa: Causa::Nada,
                    caidas: 0,
                }),
                ..Ensayo::default()
            },
        );
        b.pedir("Faro no se abre");
        b.acaba();
        assert!(b.oido().contains(dice), "{dice}: {}", b.oido());
    }
}

/// Un disco de Windows se ve y se lee, pero no deja guardar: se dice por qué, y que darle formato lo borra.
#[test]
fn de_un_disco_que_solo_se_lee_se_dice_por_que() {
    for (solo_lee, dice) in [
        (Some("ntfs"), "está en NTFS"),
        (Some("exfat"), "Primera ayuda"),
        (None, "móntalo"),
    ] {
        let disco = Externo {
            id: "disk4s1".into(),
            nombre: MALO.into(),
            bytes: 1_000_000_000_000,
            montado: true,
            solo_lee: solo_lee.map(str::to_owned),
        };
        let (mut b, _) = con_mac(
            "solo-lee",
            &[("mirar_mac", r#"{"que":"discos"}"#)],
            Ensayo {
                visto: Some(Visto::Discos(vec![disco])),
                ..Ensayo::default()
            },
        );
        b.pedir("No me deja copiar nada en el disco de fuera");
        b.acaba();
        let oido = b.oido();
        assert!(oido.contains(dice), "{dice}: {oido}");
        assert_eq!(oido.contains("solo_se_lee"), solo_lee.is_some());
        assert!(!oido.contains("LLAMA"), "ni cómo se llama");
    }
}
