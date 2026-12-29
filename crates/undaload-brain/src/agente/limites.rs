//! Lo que ha dicho la persona pone un límite, y el modelo a veces se lo salta: tira todas las películas cuando le han dicho
//! «las que ya he visto», o va cambiando ajustes que nadie le ha nombrado. Aquí se nota sin preguntarle a él, antes de
//! medir nada, y se le dice cómo pedirlo bien.

use super::cerebro::{Dicho, Llamada};
use super::mirar;
use super::orden::{Ajuste, DeSuMenu, DeVarias, Orden};
use super::permiso::Efecto;
use super::tarea::{Marcha, Tarea};
use crate::acciones::{Faena, Panel, es_si};
use crate::assistant::strip_accents;
use crate::biblioteca::EnBiblioteca;
use crate::camino;
use crate::topes::Accion;

/// Ajustes que se cambian en una tarea sin que la persona haya pedido tantas cosas. Con más, ya se está probando a ciegas.
const AJUSTES: usize = 4;

const FALTA_VISTO: &str = "Así irían todas, y ha dicho solo las que ya ha visto. Repítelo con visto, true, o con sus ids.";
const FALTA_SIN_VER: &str = "Así irían todas, y ha dicho solo las que no ha visto. Repítelo con visto, false, o con sus ids.";
const SIN_MARCAR: &str = "No ha pedido marcar nada, y cambiarlo borraría lo que ha visto de verdad. La app ya lo sabe: usa visto, true o \
     false, en lo que sí ha pedido.";
const YA_BASTA: &str = "Ya has cambiado varios ajustes, y no ha pedido tantos. No cambies más: dile cuáles has cambiado y por qué, y qué \
     queda.";

/// Arreglos con la misma cosa. Con más, ya se está probando todo el menú.
const ARREGLOS: usize = 6;
const YA_HAS_PROBADO: &str = "Ya has probado muchas cosas con eso y sigue sin ir. No pruebes más: cuéntale qué le pasa, qué has probado y qué \
     otra salida hay.";
const NO_VA_DE_ESO: &str = "Ha preguntado cómo va la app, y de ese ajuste no se ha hablado: no se toca. Contesta con lo que ya sabes. Si no \
     tienes con qué hacer lo que le has ofrecido, díselo.";
const NADIE_LO_ABRE: &str = "Eso abre un cuadro para la persona, que no lo ha pedido, y a ti no te dice nada. Qué le pasa a algo lo dice \
     que_falla con su id; de un juego de Windows, juego_de_windows con como_va.";

/// Abre un cuadro para la persona. Al modelo no le dice nada, y no arregla ni adelanta nada.
fn ensena(orden: &Orden) -> bool {
    matches!(
        orden,
        Orden::ExplicarAnalisis(_)
            | Orden::DeSuMenu {
                que: DeSuMenu::QueEs
                    | DeSuMenu::Dentro
                    | DeSuMenu::AlMovil
                    | DeSuMenu::PorEnlace
                    | DeSuMenu::Formato
                    | DeSuMenu::Sonido,
                ..
            }
    )
}

pub(super) fn solo_ensena(llamada: &Llamada) -> bool {
    Orden::leer(&llamada.nombre, &llamada.argumentos).is_ok_and(|o| ensena(&o))
}

/// Ha pedido que se le enseñe eso, o habla un idioma del que aquí no hay palabras.
fn quiere_verlo(orden: &Orden, tarea: &Tarea) -> bool {
    let dicho = tarea.pedido.join("\n");
    if dicho
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    {
        return true;
    }
    let d = camino::Dicho::de(&dicho);
    let como: &[&str] = match orden {
        Orden::ExplicarAnalisis(_) => &[
            " analisis ",
            " virus ",
            " troyano",
            " malware ",
            " trojan",
            " bloquead",
            " blocked ",
            " peligro",
            " segur",
            " safe ",
            " antivirus ",
            " explic",
        ],
        Orden::DeSuMenu {
            que: DeSuMenu::AlMovil,
            ..
        } => &[
            " movil",
            " iphone ",
            " ipad ",
            " telefono",
            " android ",
            " phone ",
        ],
        Orden::DeSuMenu {
            que: DeSuMenu::PorEnlace,
            ..
        } => &[
            " manda",
            " envia",
            " pasa",
            " comparte",
            " compartir",
            " enlace ",
            " link ",
            " send ",
            " share ",
        ],
        Orden::DeSuMenu {
            que: DeSuMenu::Formato,
            ..
        } => &[
            " hevc ",
            " h265 ",
            " prores ",
            " gif ",
            " formato ",
            " format ",
            " conviert",
            " convert",
        ],
        Orden::DeSuMenu {
            que: DeSuMenu::Sonido,
            ..
        } => &[
            " saca",
            " audio ",
            " mp3 ",
            " sonido ",
            " extrae",
            " extract ",
        ],
        _ => &[
            " qué es ",
            " que es ",
            " what is ",
            " what's ",
            " explic",
            " dentro ",
            " inside ",
            " lleva ",
            " trae ",
            " contien",
            " contenido",
            " contents ",
            " archivos ",
            " files ",
        ],
    };
    d.lleva(como)
}

/// De lo que falla se prueba una cosa o dos, no todo lo que hay.
fn demasiados_arreglos(orden: &Orden, tarea: &Tarea) -> bool {
    const ARREGLAN: [&str; 2] = ["con_una_descarga", "hacer"];
    let Some(cual) = orden.asas().first().copied() else {
        return false;
    };
    let prueba = |o: &Orden| match o {
        Orden::Hacer { pasos, .. } => !pasos.iter().all(|p| matches!(p, Faena::Ver | Faena::Abrir)),
        otra => !ensena(otra),
    };
    let van = tarea.diario.iter().filter(|a| {
        a.marcha == Marcha::Hecha
            && ARREGLAN.contains(&a.llamada.nombre.as_str())
            && Orden::leer(&a.llamada.nombre, &a.llamada.argumentos)
                .is_ok_and(|o| o.asas().contains(&cual) && prueba(&o))
    });
    matches!(
        orden,
        Orden::Hacer { .. }
            | Orden::DeSuMenu { .. }
            | Orden::Comprobar(_)
            | Orden::Mover(_)
            | Orden::DejarDeCompartir(_)
            | Orden::SinGrafica(_)
    ) && prueba(orden)
        && camino::averia(&tarea.peticion)
        && van.count() >= ARREGLOS
}

const NO_ES_DEL_MAC: &str = "Ni lo ha pedido ni lo que se ha mirado dice que eso se cambie en los Ajustes del Mac: no se abre. Si es de \
     Undaload, está en ajustar, ajuste o menu. Si no se puede hacer, dilo así, sin mandarla a buscarlo.";

/// Hay por qué abrir ese panel: lo nombra ella, o lo que ha mirado la app habla de eso. Si no hay herramienta para lo que
/// pide, el modelo abre uno cualquiera y la manda a buscar algo que no está.
fn viene_a_cuento(cual: Panel, tarea: &Tarea) -> bool {
    let suyas: &[&str] = match cual {
        Panel::Wifi => &[
            "wifi", "internet", "router", "conexion", "la red ", "network",
        ],
        Panel::Red => &[
            "internet",
            "dns",
            "firewall",
            "cortafuegos",
            "vpn",
            "puerto",
            "conexion",
            "la red ",
            "wifi",
            "network",
            "port",
        ],
        Panel::Bluetooth => &[
            "bluetooth",
            "auricular",
            "altavo",
            "airpods",
            "headphone",
            "speaker",
        ],
        Panel::Sonido => &[
            "sonido",
            "suena",
            "oye",
            "altavo",
            "auricular",
            "volumen",
            "sound",
            "audio",
            "speaker",
        ],
        Panel::Pantallas => &[
            "pantalla",
            "monitor",
            "brillo",
            "resolucion",
            "display",
            "screen",
        ],
        Panel::Almacenamiento => &[
            "disco",
            "sitio",
            "espacio",
            "almacenamiento",
            "ocupa",
            "storage",
            "space",
            "disk",
            "drive",
        ],
        Panel::Actualizacion => &["actualiz", "update", "macos"],
        Panel::Notificaciones => &["notific", "aviso", "avisa", "notification"],
        Panel::Bateria => &[
            "bateria", "dormi", "duerm", "reposo", "consumo", "battery", "sleep",
        ],
        Panel::Inicio => &[
            "encender",
            "encienda",
            "iniciar",
            "arranc",
            "inicio de sesion",
            "login",
            "startup",
        ],
        Panel::Privacidad => &[
            "privacidad",
            "permiso",
            "igualmente",
            "seguridad",
            "acceso",
            "deja abrir",
            "danad",
            "privacy",
            "permission",
            "damaged",
        ],
        Panel::Impresoras => &["impres", "print"],
        Panel::AirDrop => &["airdrop", "airplay", "handoff", " tele"],
    };
    let dicho = tarea.pedido.join("\n");
    // En chino no se sabe con qué palabras lo nombra.
    if dicho
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    {
        return true;
    }
    let mirado = tarea.diario.iter().map(|a| a.vuelta.as_str());
    let todo = std::iter::once(dicho.as_str()).chain(mirado);
    let todo: Vec<String> = todo
        .map(|t| format!("{} ", strip_accents(&t.to_lowercase())))
        .collect();
    let nombra = |que: &str| todo.iter().any(|t| t.contains(que));
    nombra("ajustes del mac") || nombra("system settings") || suyas.iter().any(|s| nombra(s))
}

const EN_LA_TELE: &str = "Eso solo cambia cómo se ve en este Mac, y lo que falla es la tele. Hazle una copia para ella: hacer, con \
     convertir_tele.";

fn va_de_la_tele(tarea: &Tarea) -> bool {
    camino::Dicho::de(&tarea.pedido.join("\n")).lleva(&[
        " tele ",
        " television ",
        " televisor ",
        " tv ",
    ])
}

/// Toca archivos suyos.
fn los_cambia(orden: &Orden) -> bool {
    matches!(
        orden,
        Orden::Hacer { .. }
            | Orden::ConVarias { .. }
            | Orden::DeSuMenu { .. }
            | Orden::SinGrafica(_)
    )
}

/// A quien pregunta «¿hay versión para el iPhone?» y contesta «sí» a «¿lo activo?» no se le cambia el primer ajuste que se
/// encuentre. Vale el que se le ha contado, y el que se haya nombrado hablando. En lo que no pregunta por la app no se mete.
fn viene_de_la_pregunta(orden: &Orden, tarea: &Tarea) -> bool {
    let cual = match orden {
        Orden::Ajustar(cual, _) => Ajuste::TODOS
            .iter()
            .find(|(_, a)| a == cual)
            .map_or("", |(nombre, _)| *nombre),
        Orden::PonerAjuste { cual, .. } => cual,
        Orden::DeMenu(orden) => orden,
        _ => return true,
    };
    let hablado = || tarea.antes.iter().chain(&tarea.dichos).rev();
    let suyo = hablado().find_map(|d| match d {
        Dicho::Persona(t) if !es_si(t) => Some(t.as_str()),
        _ => None,
    });
    let Some(sabe) = super::saber::de_la_app(suyo.unwrap_or(&tarea.peticion)) else {
        return true;
    };
    let mut texto = sabe;
    for d in hablado() {
        if let Dicho::Persona(t) | Dicho::Asistente { texto: t, .. } = d {
            texto.push(' ');
            texto.push_str(t);
        }
    }
    let texto = strip_accents(&texto.to_lowercase());
    texto.contains(cual)
        || cual
            .split(['_', '-'])
            .filter(|p| p.len() > 3 && *p != "undaload")
            .any(|p| texto.contains(p))
}

/// Por qué no se hace, si se sale de lo que ha dicho.
pub(super) fn se_pasa(orden: &Orden, tarea: &Tarea) -> Option<&'static str> {
    match orden {
        Orden::ConVarias { que, cuales, .. } => {
            let visto = camino::solo_las_vistas(&tarea.peticion)?;
            if matches!(que, DeVarias::Vistas | DeVarias::NoVistas) {
                return (!camino::pide_marcar(&tarea.escrito)).then_some(SIN_MARCAR);
            }
            // Si las que da por sus ids lo están de verdad lo mira la app, con lo que ella sabe.
            let bien = !cuales.ids.is_empty() || cuales.visto == Some(visto);
            (!bien).then_some(if visto { FALTA_VISTO } else { FALTA_SIN_VER })
        }
        _ if cambia_un_ajuste(orden) => {
            if !viene_de_la_pregunta(orden, tarea) {
                return Some(NO_VA_DE_ESO);
            }
            let van = tarea.diario.iter().filter(|a| {
                a.marcha == Marcha::Hecha
                    && Orden::leer(&a.llamada.nombre, &a.llamada.argumentos)
                        .is_ok_and(|o| cambia_un_ajuste(&o))
            });
            (van.count() >= AJUSTES.max(camino::trozos(&tarea.escrito))).then_some(YA_BASTA)
        }
        _ if ensena(orden) && !quiere_verlo(orden, tarea) => Some(NADIE_LO_ABRE),
        _ if demasiados_arreglos(orden, tarea) => Some(YA_HAS_PROBADO),
        Orden::SinGrafica(_) if va_de_la_tele(tarea) => Some(EN_LA_TELE),
        Orden::AbrirPanel(cual) if !viene_a_cuento(*cual, tarea) => Some(NO_ES_DEL_MAC),
        _ if los_cambia(orden) && mirar::parece_un_secuestro(&tarea.peticion) => {
            Some(mirar::SECUESTRO)
        }
        _ => None,
    }
}

/// Qué hace, de lo que la persona puede prohibir o pedir que se le pregunte.
fn que_hace(orden: &Orden) -> Vec<Accion> {
    let de_un_paso = |p: &Faena| match p {
        Faena::Papelera => Some(Accion::Tirar),
        Faena::Instalar => Some(Accion::Instalar),
        Faena::Convertir(_) => Some(Accion::Convertir),
        Faena::Renombrar(_) => Some(Accion::Renombrar),
        Faena::Abrir => Some(Accion::Abrir),
        Faena::Ordenar => Some(Accion::Mover),
        Faena::Ver | Faena::EnviarATele | Faena::Descomprimir | Faena::Montar => None,
    };
    match orden {
        Orden::Bajar { luego, .. } => std::iter::once(Accion::Bajar)
            .chain(luego.iter().filter_map(de_un_paso))
            .collect(),
        Orden::Hacer { pasos, .. } => pasos.iter().filter_map(de_un_paso).collect(),
        Orden::ConVarias { que, .. } => match que {
            DeVarias::Papelera => vec![Accion::Tirar],
            DeVarias::Disco => vec![Accion::Mover],
            DeVarias::Nombre => vec![Accion::Renombrar],
            _ => Vec::new(),
        },
        Orden::QuitarRepetidas { .. } | Orden::Biblioteca(EnBiblioteca::Vaciar) => {
            vec![Accion::Tirar]
        }
        Orden::Mover(_) => vec![Accion::Mover],
        Orden::DeSuMenu {
            que: DeSuMenu::Epub,
            ..
        } => vec![Accion::Convertir],
        // Si la encuentra, la descarga.
        Orden::DeSuMenu {
            que: DeSuMenu::Trozo,
            ..
        } => vec![Accion::Bajar],
        _ => Vec::new(),
    }
}

fn entra(que: &std::collections::BTreeSet<Accion>, orden: &Orden) -> bool {
    que.contains(&Accion::Todo) && orden.efecto() > Efecto::Sale
        || que_hace(orden).iter().any(|a| que.contains(a))
}

/// Por qué no se hace, si se sale de un límite que ha puesto ella y que aquí se sabe medir.
pub(super) fn pasa_el_tope(orden: &Orden, tarea: &Tarea) -> Option<String> {
    let topes = tarea.topes();
    if entra(&topes.no, orden) {
        return Some(
            "La persona ha dicho que eso no se haga. No lo pidas de otra forma: haz lo demás y dile qué ha quedado sin hacer."
                .to_owned(),
        );
    }
    let (Some((tope, por_busqueda)), Orden::Bajar { resultados, .. }) = (topes.cuantas, orden)
    else {
        return None;
    };
    let hechas = tarea
        .diario
        .iter()
        .rev()
        .filter(|a| a.marcha == Marcha::Hecha);
    let van: usize = hechas
        .filter_map(|a| Orden::leer(&a.llamada.nombre, &a.llamada.argumentos).ok())
        .take_while(|o| !(por_busqueda && matches!(o, Orden::Buscar(_))))
        .map(|o| match o {
            Orden::Bajar { resultados, .. } => resultados.len(),
            _ => 0,
        })
        .sum();
    (van + resultados.len() > tope).then(|| {
        format!(
            "La persona ha dicho como mucho {tope}, y ya van {van}. Elige las que quepan en ese número y dile cuáles has dejado \
             fuera."
        )
    })
}

/// «Encárgate, pero pregúntame antes de borrar»: eso se le pregunta aunque lo demás vaya solo.
pub(super) fn quiere_que_se_le_pregunte(orden: &Orden, tarea: &Tarea) -> bool {
    entra(&tarea.topes().pregunta, orden)
}

fn cambia_un_ajuste(orden: &Orden) -> bool {
    matches!(
        orden,
        Orden::Ajustar(..) | Orden::PonerAjuste { valor: Some(_), .. } | Orden::DeMenu(_)
    )
}

#[cfg(test)]
mod tests {
    use super::super::permiso::Permisos;
    use super::super::tarea::Apunte;
    use super::*;

    fn tarea(pide: &str) -> Tarea {
        Tarea::nueva(pide, "", Vec::new(), Permisos::default())
    }

    fn que_dice(t: &Tarea, nombre: &str, con: &str) -> Option<&'static str> {
        se_pasa(&Orden::leer(nombre, con).expect(con), t)
    }

    #[test]
    fn si_dice_las_que_ya_ha_visto_no_van_todas() {
        for pide in [
            "Encárgate: tira las películas que ya he visto y vacía la Papelera. Yo ya no estoy",
            "borra las pelis ya vistas",
            "Delete the movies I've already watched",
            "把我看过的电影都删掉",
        ] {
            let t = tarea(pide);
            let dice = |con: &str| que_dice(&t, "con_varias", con);
            let todas = r#"{"que":"papelera","clase":"peliculas"}"#;
            assert_eq!(dice(todas), Some(FALTA_VISTO), "{pide}");
            let al_reves = r#"{"que":"papelera","clase":"peliculas","visto":false}"#;
            assert_eq!(dice(al_reves), Some(FALTA_VISTO), "{pide}");
            for bien in [
                r#"{"que":"papelera","clase":"peliculas","visto":true}"#,
                r#"{"que":"papelera","ids":["b3","b4"]}"#,
            ] {
                assert_eq!(dice(bien), None, "{pide}: {bien}");
            }
            for marca in ["marcar_vistas", "marcar_no_vistas"] {
                let con = format!(r#"{{"que":"{marca}","clase":"peliculas"}}"#);
                assert_eq!(dice(&con), Some(SIN_MARCAR), "{pide}");
            }
        }
        let sin_ver = tarea("Pasa al disco Archivo las que no he visto");
        let con = r#"{"que":"mover_a_disco","clase":"peliculas","valor":"Archivo"}"#;
        assert_eq!(que_dice(&sin_ver, "con_varias", con), Some(FALTA_SIN_VER));
    }

    /// Buscar la parte que falta acaba en una descarga más.
    #[test]
    fn sin_bajar_nada_tampoco_se_baja_el_trozo_que_falta() {
        let trozo = r#"{"id":"d1","que":"buscar_el_trozo_que_falta"}"#;
        let orden = Orden::leer("con_una_descarga", trozo).expect(trozo);
        let no = tarea("Encárgate de que se abra Costa Negra, pero no bajes nada");
        assert!(pasa_el_tope(&orden, &no).is_some());
        let si = tarea("Encárgate de que se abra Costa Negra");
        assert_eq!(pasa_el_tope(&orden, &si), None);
    }

    #[test]
    fn para_la_tele_no_vale_un_arreglo_de_este_mac() {
        let con = r#"{"id":"d1","que":"imagen_sin_la_grafica"}"#;
        let en_la_tele = tarea("Metropolis se traba en la tele. Haz que se vea");
        assert_eq!(
            que_dice(&en_la_tele, "con_una_descarga", con),
            Some(EN_LA_TELE)
        );
        let copia = r#"{"id":"d1","pasos":["convertir_tele"]}"#;
        assert_eq!(que_dice(&en_la_tele, "hacer", copia), None);
        let aqui = tarea("Metropolis se ve a cuadros");
        assert_eq!(que_dice(&aqui, "con_una_descarga", con), None);
    }

    #[test]
    fn un_panel_del_mac_solo_se_abre_si_viene_a_cuento() {
        let abre = |t: &Tarea, cual: &str| {
            que_dice(t, "ajustes_del_mac", &format!(r#"{{"panel":"{cual}"}}"#))
        };
        for (pide, cual) in [
            ("No me va Internet", "wifi"),
            ("No se oye nada en el Mac", "sound"),
            ("Ábreme los ajustes del Mac", "displays"),
            ("Quiero que me lleguen las notificaciones", "notifications"),
            ("我的声音没了", "sound"),
        ] {
            assert_eq!(abre(&tarea(pide), cual), None, "{pide}");
        }
        for (pide, cual) in [
            ("Ponle una contraseña a la Biblioteca", "privacy"),
            ("Hazme una lista de reproducción", "displays"),
        ] {
            assert_eq!(abre(&tarea(pide), cual), Some(NO_ES_DEL_MAC), "{pide}");
        }
        // Lo dice lo que ha mirado la app.
        let mut t = tarea("No me carga ninguna página");
        assert_eq!(abre(&t, "network"), Some(NO_ES_DEL_MAC));
        t.diario.push(Apunte {
            llamada: Llamada {
                id: String::new(),
                nombre: "mirar_mac".into(),
                argumentos: r#"{"que":"red"}"#.into(),
            },
            marcha: Marcha::Hecha,
            mira: true,
            vuelta: "El DNS no contesta. Abre el panel con ajustes_del_mac.".into(),
        });
        assert_eq!(abre(&t, "network"), None);
    }

    #[test]
    fn los_archivos_cifrados_por_otro_no_se_tocan() {
        let t = tarea("Algunos PDF y fotos tienen una extensión .fordan. Arréglalos");
        for con in [
            r#"{"id":"b5","pasos":["descomprimir"]}"#,
            r#"{"id":"b5","pasos":["papelera"]}"#,
        ] {
            assert_eq!(que_dice(&t, "hacer", con), Some(mirar::SECUESTRO), "{con}");
        }
        assert_eq!(que_dice(&t, "que_tengo", "{}"), None);
    }

    #[test]
    fn un_cuadro_que_nadie_ha_pedido_no_se_abre() {
        let abre = |pide: &str, que: &str| {
            let con = format!(r#"{{"id":"d1","que":"{que}"}}"#);
            que_dice(&tarea(pide), "con_una_descarga", &con)
        };
        for que in [
            "que_es",
            "que_lleva_dentro",
            "al_movil",
            "mandar_por_enlace",
            "pasar_a_hevc_prores_o_gif",
            "sacar_el_sonido",
            "explicar_analisis",
        ] {
            let no = abre("El libro Manual del faro no se abre, arréglalo", que);
            assert_eq!(no, Some(NADIE_LO_ABRE), "{que}");
        }
        for (pide, que) in [
            ("¿Qué es esto que he bajado?", "que_es"),
            (
                "Enséñame qué lleva dentro el de los planos",
                "que_lleva_dentro",
            ),
            ("Pásame Sintel al iPhone", "al_movil"),
            (
                "Mándale Sintel a mi hermana, que no tiene la app",
                "mandar_por_enlace",
            ),
            ("Saca el audio de Charada", "sacar_el_sonido"),
            ("Convierte Charada a HEVC", "pasar_a_hevc_prores_o_gif"),
            ("¿Por qué está bloqueada?", "explicar_analisis"),
            ("这是什么", "que_es"),
        ] {
            assert_eq!(abre(pide, que), None, "{pide}");
        }
    }

    #[test]
    fn con_lo_que_falla_no_se_prueba_todo_el_menu() {
        let mut t = tarea("Metropolis se ve a cuadros, arréglalo");
        let hecha = |con: &str| Apunte {
            llamada: Llamada {
                id: String::new(),
                nombre: "con_una_descarga".into(),
                argumentos: con.into(),
            },
            marcha: Marcha::Hecha,
            mira: false,
            vuelta: String::new(),
        };
        let otra = r#"{"id":"d1","que":"comprobar"}"#;
        for _ in 0..ARREGLOS {
            assert_eq!(que_dice(&t, "con_una_descarga", otra), None);
            t.diario.push(hecha(otra));
        }
        assert_eq!(que_dice(&t, "con_una_descarga", otra), Some(YA_HAS_PROBADO));
        // Abrirlo para que diga cómo ha quedado sí, y con otra cosa también.
        assert_eq!(
            que_dice(&t, "hacer", r#"{"id":"d1","pasos":["ver"]}"#),
            None
        );
        let con_otra = r#"{"id":"d2","que":"comprobar"}"#;
        assert_eq!(que_dice(&t, "con_una_descarga", con_otra), None);
    }

    #[test]
    fn lo_que_no_pone_ese_limite_pasa() {
        for (pide, con) in [
            (
                "Tira todas las películas",
                r#"{"que":"papelera","clase":"peliculas"}"#,
            ),
            (
                "Marca como vistas todas las de Costa Negra",
                r#"{"que":"marcar_vistas","texto":"Costa Negra"}"#,
            ),
            (
                "Las que ya he visto márcalas como vistas",
                r#"{"que":"marcar_vistas","ids":["b1"]}"#,
            ),
            (
                "Pon las series en la colección Vistas",
                r#"{"que":"coleccion","clase":"series","valor":"Vistas"}"#,
            ),
        ] {
            assert_eq!(que_dice(&tarea(pide), "con_varias", con), None, "{pide}");
        }
    }

    #[test]
    fn lo_que_ha_prohibido_no_se_hace_y_lo_demas_si() {
        let orden = |nombre: &str, con: &str| Orden::leer(nombre, con).expect(con);
        let tira = orden("con_varias", r#"{"que":"papelera","ids":["b1"]}"#);
        let baja = orden("bajar", r#"{"ids":["r1","r2"]}"#);
        let instala = orden("hacer", r#"{"id":"d1","pasos":["instalar"]}"#);
        let mira = orden("descargas", "{}");
        let no = |pide: &str, o: &Orden| pasa_el_tope(o, &tarea(pide)).is_some();
        for pide in [
            "Hazlo todo tú, pero no borres nada",
            "Take care of everything but don't delete anything",
            "全部交给你，但不要删除任何东西",
        ] {
            assert!(no(pide, &tira) && !no(pide, &baja), "{pide}");
        }
        assert!(no("Encárgate de todo menos de instalar", &instala));
        assert!(no("de momento solo busca", &baja));
        let quieto = "mira el Mac, pero no cambies nada";
        assert!(no(quieto, &tira) && no(quieto, &instala) && !no(quieto, &mira));
        // Lo que se levanta después ya no cuenta.
        let mut t = tarea("Hazlo tú, pero no borres nada");
        t.dice("ahora sí, tira la primera");
        assert!(pasa_el_tope(&tira, &t).is_none());
    }

    #[test]
    fn no_baja_mas_de_las_que_ha_dicho() {
        let baja = |ids: &str| Orden::leer("bajar", ids).expect(ids);
        let mut t = tarea("Encárgate, y como mucho tres archivos");
        assert!(pasa_el_tope(&baja(r#"{"ids":["r1","r2"]}"#), &t).is_none());
        t.diario.push(Apunte {
            llamada: Llamada {
                id: "1".into(),
                nombre: "bajar".into(),
                argumentos: r#"{"ids":["r1","r2"]}"#.into(),
            },
            marcha: Marcha::Hecha,
            mira: false,
            vuelta: String::new(),
        });
        assert!(
            pasa_el_tope(&baja(r#"{"ids":["r3"]}"#), &t).is_none(),
            "con esta, tres"
        );
        let dice = pasa_el_tope(&baja(r#"{"ids":["r3","r4"]}"#), &t).expect("cuatro no");
        assert!(
            dice.contains("como mucho 3") && dice.contains("van 2"),
            "{dice}"
        );
    }

    #[test]
    fn lo_que_quiere_que_se_le_pregunte_se_le_pregunta() {
        let t = tarea("Encárgate tú, pero pregúntame antes de borrar");
        let tira = Orden::leer("con_varias", r#"{"que":"papelera","ids":["b1"]}"#).expect("bien");
        let baja = Orden::leer("bajar", r#"{"ids":["r1"]}"#).expect("bien");
        assert!(quiere_que_se_le_pregunte(&tira, &t) && !quiere_que_se_le_pregunte(&baja, &t));
        assert!(
            pasa_el_tope(&tira, &t).is_none(),
            "preguntar no es prohibir"
        );
    }

    #[test]
    fn no_va_cambiando_ajustes_que_nadie_ha_nombrado() {
        const PONE: (&str, &str) = ("ajuste", r#"{"cual":"conexiones_totales","valor":"2000"}"#);
        let con = |pide: &str, veces: usize| {
            let mut t = tarea(pide);
            for _ in 0..veces {
                t.diario.push(Apunte {
                    llamada: Llamada {
                        id: "1".into(),
                        nombre: PONE.0.into(),
                        argumentos: PONE.1.into(),
                    },
                    marcha: Marcha::Hecha,
                    mira: false,
                    vuelta: String::new(),
                });
            }
            que_dice(&t, PONE.0, PONE.1)
        };
        let a_punto = "Déjame Undaload a punto para la línea que tengo, que baja lentísimo";
        assert_eq!(con(a_punto, 3), None);
        assert_eq!(con(a_punto, 4), Some(YA_BASTA));
        // Si las nombra ella, tantas como diga.
        let muchas = "Quita los sonidos, los avisos, las carátulas, a Undine, el tema oscuro y la búsqueda privada";
        assert_eq!(con(muchas, 5), None);
        // Mirar cómo está uno no lo cambia.
        let mut t = tarea(a_punto);
        t.diario.clear();
        let mira = r#"{"cual":"conexiones_totales"}"#;
        assert_eq!(que_dice(&t, "ajuste", mira), None);
    }

    /// Contestaba bien, se ofrecía a «activarlo» y con el sí ponía otra cosa cualquiera.
    #[test]
    fn a_quien_pregunta_por_la_app_no_se_le_cambia_otra_cosa() {
        let paginas = ("ajuste", r#"{"cual":"paginas_en_undaload","valor":"si"}"#);
        let mut t = tarea("sí");
        t.antes = vec![
            Dicho::Persona("¿Hay versión para el iPhone?".into()),
            Dicho::Asistente {
                texto: "No hay app para iPhone. ¿Quieres que lo active?".into(),
                llamadas: Vec::new(),
            },
            Dicho::Persona("sí".into()),
        ];
        assert_eq!(que_dice(&t, paginas.0, paginas.1), Some(NO_VA_DE_ESO));
        let marea = r#"{"orden":"identidad-marea"}"#;
        assert_eq!(que_dice(&t, "menu", marea), Some(NO_VA_DE_ESO));
        // Lo que se le ha ofrecido por su nombre, sí.
        t.antes.push(Dicho::Asistente {
            texto: "¿Quieres que las páginas se abran en Undaload?".into(),
            llamadas: Vec::new(),
        });
        assert_eq!(que_dice(&t, paginas.0, paginas.1), None);
        // Lo que se le cuenta con su herramienta se hace.
        let enciende = tarea("¿Cómo hago que se abra sola al encender el Mac?");
        let pone = r#"{"ajuste":"abrir_al_encender","puesto":true}"#;
        assert_eq!(que_dice(&enciende, "ajustar", pone), None);
        // Y a quien manda algo no se le pone ninguna pega.
        assert_eq!(que_dice(&tarea("pon el tema oscuro"), "menu", marea), None);
    }
}
