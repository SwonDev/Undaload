//! Lo que se comparte, con quién se habla y de dónde se saca: carpetas, invitaciones, aparatos de casa,
//! conversaciones y fuentes.

use rune::Tx;
use undaload_casa::iguales::Marcha;
use undaload_engines::store::carpetas::Con;

use super::super::Linea;
use super::{Lleva, llevar};
use crate::canales;
use crate::carpetas::{self, Abierta, Cuadro};
use crate::casa;
use crate::consultor::web_de_fuente;
use crate::conversaciones;
use crate::explorar;
use crate::formato;
use crate::icons;
use crate::iguales;
use crate::navegador::puente::abrir_web;
use crate::runtime;
use crate::state::{Dialogo, Rol, State};
use crate::vista::carpetas as de_vista;
use undaload_sources::SourceKind;

/// Una carpeta que se comparte, o una de otra persona.
pub(super) fn de_carpeta(s: &State, cual: Abierta) -> Lleva {
    let abierta = s.carpetas.abierta == Some(cual);
    let ficha = Linea::nueva(
        "ficha",
        if abierta {
            t!("Cerrar su ficha")
        } else {
            t!("Ver su ficha")
        },
    );
    match cual {
        Abierta::Suya(id) => {
            let Some(c) = s.carpetas.foto.suyas.iter().find(|c| c.ficha.id == id) else {
                return Lleva::nada();
            };
            let mut lineas = vec![ficha];
            lineas.push(if c.ficha.parada {
                Linea::nueva("seguir", t!("Seguir compartiendo"))
            } else {
                Linea::nueva("pausar", t!("Parar"))
            });
            if c.ficha.solo.is_none() && c.ficha.con != Con::Cualquiera {
                lineas.push(Linea::nueva("nueva", t!("Invitar a alguien…")));
            }
            if c.esperan > 0 {
                lineas.push(Linea::nueva("ya", t!("Dejar salir lo nuevo")));
            }
            lineas.push(Linea::nueva("finder", t!("Mostrar en el Finder")));
            lineas.push(Linea::nueva("quitar", t!("Dejar de compartir…")));
            llevar(
                c.ficha.nombre.clone(),
                de_vista::con_quien(c),
                &icons::CARPETA,
                lineas,
            )
        }
        Abierta::DeOtro(id) => {
            let Some(c) = s.carpetas.foto.recibidas.iter().find(|c| c.ficha.id == id) else {
                return Lleva::nada();
            };
            let mut lineas = vec![ficha, Linea::nueva("probar", t!("Volver a mirar"))];
            if c.ficha.destino.is_some() {
                lineas.push(Linea::nueva("finder", t!("Mostrar en el Finder")));
            }
            lineas.push(Linea::nueva("sacar", t!("Quitar de la lista")));
            llevar(
                c.ficha.nombre.clone(),
                t!("Te la comparten").to_owned(),
                &icons::COMPARTIENDO,
                lineas,
            )
        }
    }
}

pub(super) fn hacer_con_carpeta(s: &mut State, cual: Abierta, orden: &str, tx: &mut Tx) {
    let (id, ruta, nombre) = match cual {
        Abierta::Suya(id) => {
            let suya = s.carpetas.foto.suyas.iter().find(|c| c.ficha.id == id);
            let Some(f) = suya.map(|c| &c.ficha) else {
                return;
            };
            (id, Some(f.ruta.clone()), f.nombre.clone())
        }
        Abierta::DeOtro(id) => {
            let suya = s.carpetas.foto.recibidas.iter().find(|c| c.ficha.id == id);
            let Some(f) = suya.map(|c| &c.ficha) else {
                return;
            };
            (id, f.destino.clone(), f.nombre.clone())
        }
    };
    match orden {
        "ficha" => {
            let nueva = (s.carpetas.abierta != Some(cual)).then_some(cual);
            carpetas::mirar(s, nueva);
        }
        "pausar" | "seguir" => {
            let parada = orden == "pausar";
            carpetas::cambiar(s, id, move |c| c.parada = parada);
        }
        "nueva" => carpetas::invitar(s, id),
        "ya" => carpetas::dejar_salir(s, id),
        "probar" => carpetas::volver_a_mirar(s, id),
        "sacar" => carpetas::olvidar(s, id),
        "quitar" => s.abrir(Dialogo::Carpetas(Cuadro::Quitar { id, nombre })),
        "finder" => {
            if let Some(ruta) = ruta {
                crate::entregar::senalar_carpeta(s, &ruta, tx);
            }
        }
        _ => {}
    }
}

pub(super) fn de_invitacion(s: &State, carpeta: i64, invitacion: i64) -> Lleva {
    let suya = s
        .carpetas
        .foto
        .suyas
        .iter()
        .find(|c| c.ficha.id == carpeta)
        .and_then(|c| c.invitaciones.iter().find(|(i, _)| i.id == invitacion));
    let Some((i, _)) = suya else {
        return Lleva::nada();
    };
    let vale = de_vista::ficha::vale(i);
    let mut lineas = Vec::new();
    if vale {
        lineas.push(Linea::nueva("mandar", t!("Ver su invitación")).icono(&icons::ENLACE));
    }
    if i.enteros > 0 {
        let abierto = s.carpetas.llevado.as_ref();
        lineas.push(Linea::nueva(
            "llevado",
            if abierto.is_some_and(|(id, _)| *id == invitacion) {
                t!("Ocultar lo que se ha llevado")
            } else {
                t!("Ver lo que se ha llevado")
            },
        ));
    }
    if vale {
        lineas.push(Linea::nueva("sacar", t!("Retirar la invitación…")));
    }
    llevar(
        de_vista::ficha::nombre_de(i),
        t!("Invitación").to_owned(),
        &icons::PERSONA,
        lineas,
    )
}

pub(super) fn hacer_con_invitacion(s: &mut State, carpeta: i64, invitacion: i64, orden: &str) {
    match orden {
        "mandar" => carpetas::ensenar_invitacion(s, carpeta, invitacion),
        "llevado" => carpetas::alternar_llevado(s, invitacion),
        "sacar" => {
            let suya = s.carpetas.foto.suyas.iter().find(|c| c.ficha.id == carpeta);
            let nombre = suya
                .and_then(|c| c.invitaciones.iter().find(|(i, _)| i.id == invitacion))
                .map(|(i, _)| de_vista::ficha::nombre_de(i))
                .unwrap_or_default();
            s.abrir(Dialogo::Carpetas(Cuadro::Retirar {
                carpeta,
                invitacion,
                nombre,
            }));
        }
        _ => {}
    }
}

/// Un aparato de casa.
pub(super) fn de_aparato(s: &State, huella: &str) -> Lleva {
    let Some(a) = s
        .casa
        .gente
        .aparatos
        .iter()
        .find(|a| a.huella.to_string() == huella)
    else {
        return Lleva::nada();
    };
    let mut mandar = Linea::nueva("mandar", t!("Mandarle algo…"));
    if !a.presente {
        mandar.no = Some(t!("ahora no está en casa").to_owned());
    } else if !a.cifrado {
        mandar.no = Some(t!("no admite envíos cifrados").to_owned());
    }
    let mut lineas = vec![mandar];
    if a.presente && a.undaload && !a.de_confianza {
        lineas.push(Linea::nueva(
            "emparejar",
            t!("Emparejar: que entre sin preguntar"),
        ));
    }
    match casa::es_mio(s, &a.huella) {
        Some(false) => lineas.push(Linea::nueva(
            "mio",
            t!("Es mío: seguir en uno lo que deje en el otro"),
        )),
        Some(true) => {
            lineas.push(Linea::nueva(
                "igual",
                t!("Tener una carpeta igual en los dos…"),
            ));
            lineas.push(Linea::nueva(
                "ajeno",
                t!("Ya no es mío: olvidar lo que contó"),
            ));
        }
        None => {}
    }
    if a.de_confianza {
        lineas.push(Linea::nueva("dejar", t!("Dejar de fiarme: que pregunte")));
    }
    llevar(
        a.nombre.clone(),
        crate::vista::casa::que_es(s, a),
        crate::vista::casa::dibujo_de(a.clase).0,
        lineas,
    )
}

pub(super) fn hacer_con_aparato(s: &mut State, huella: &str, orden: &str, tx: &mut Tx) {
    let suyo = s
        .casa
        .gente
        .aparatos
        .iter()
        .find(|a| a.huella.to_string() == huella)
        .cloned();
    let Some(a) = suyo else { return };
    match orden {
        "mandar" => casa::elegir_para(tx, a.huella),
        "emparejar" => casa::emparejar(s, &a),
        "mio" => casa::decir_que_es_mio(s, &a.huella, true),
        "igual" => iguales::elegir(tx, a.huella),
        "ajeno" => casa::decir_que_es_mio(s, &a.huella, false),
        "dejar" => casa::olvidar(s, &a.huella),
        _ => {}
    }
}

/// Una carpeta igual en otro Mac de la persona.
pub(super) fn de_igual(s: &State, id: &str) -> Lleva {
    let Some(i) = iguales::una(s, id) else {
        return Lleva::nada();
    };
    let mut lineas = vec![Linea::nueva("finder", t!("Ver en el Finder"))];
    if !i.dobles.is_empty() {
        lineas.push(Linea::nueva("dobles", t!("Ver las dos versiones")));
    }
    lineas.push(if i.marcha == Marcha::EnPausa {
        Linea::nueva("seguir", t!("Seguir"))
    } else {
        Linea::nueva("pausar", t!("Parar"))
    });
    lineas.push(Linea::nueva("dejar", t!("Dejar de tenerlas iguales")));
    llevar(
        iguales::nombre(&i.ruta),
        t!("Carpeta igual en otro Mac").to_owned(),
        &icons::CARPETA,
        lineas,
    )
}

pub(super) fn hacer_con_igual(s: &mut State, id: &str, orden: &str, tx: &mut Tx) {
    let Some(i) = iguales::una(s, id) else { return };
    let (ruta, doble) = (i.ruta.clone(), i.dobles.first().cloned());
    let id = id.to_owned();
    match orden {
        "finder" => iguales::ensenar(tx, &ruta),
        "dobles" => iguales::ensenar(tx, &doble.unwrap_or(ruta)),
        "pausar" => iguales::parar(s, id, true),
        "seguir" => iguales::parar(s, id, false),
        "dejar" => iguales::dejar(s, id),
        _ => {}
    }
}

pub(super) fn de_conversacion(s: &State, id: &str) -> Lleva {
    let halladas = s.conversaciones.halladas();
    let Some(f) = halladas.into_iter().find(|f| f.id == id) else {
        return Lleva::nada();
    };
    llevar(
        f.titulo.clone(),
        tf!("Conversación · {}", formato::fecha(f.tocada)),
        &icons::ASISTENTE,
        vec![
            Linea::nueva("ir", t!("Abrir")).icono(&icons::ABRIR),
            Linea::nueva("nombre", t!("Cambiar el nombre")),
            Linea::nueva("borrar", t!("Borrar…")),
        ],
    )
}

pub(super) fn hacer_con_conversacion(s: &mut State, id: &str, orden: &str) {
    match orden {
        "ir" => conversaciones::abrir(s, id),
        "nombre" => conversaciones::renombrar(s, id),
        "borrar" => {
            s.conversaciones.renombrando = None;
            s.conversaciones.borrando = Some(id.to_owned());
        }
        _ => {}
    }
}

/// Lo que se ha dicho en la conversación.
pub(super) fn de_mensaje(s: &State, i: usize) -> Lleva {
    let Some(m) = s.mensajes.get(i) else {
        return Lleva::nada();
    };
    let mia = m.rol == Rol::Usuario;
    let mut lineas = Vec::new();
    if mia {
        lineas.push(Linea::nueva("repetir", t!("Preguntar otra vez")));
        lineas.push(Linea::nueva("nombre", t!("Cambiarla y preguntar")));
        // En lo último que ha dicho no hay nada detrás que dejar.
        if s.mensajes[i + 1..].iter().any(|m| m.rol == Rol::Usuario) {
            lineas.push(Linea::nueva(
                "seguir-desde",
                t!("Cambiarla y seguir desde aquí"),
            ));
        }
    }
    if !m.texto.is_empty() {
        lineas.push(Linea::nueva("copiar", t!("Copiar el mensaje")));
    }
    lineas.push(Linea::nueva("nueva", t!("Empezar otra conversación")));
    llevar(
        m.texto.lines().next().unwrap_or_default().to_owned(),
        if mia {
            t!("Lo que has escrito")
        } else {
            t!("Asistente")
        }
        .to_owned(),
        if mia {
            &icons::PERSONA
        } else {
            &icons::ASISTENTE
        },
        lineas,
    )
}

pub(super) fn hacer_con_mensaje(s: &mut State, i: usize, orden: &str, tx: &mut Tx) {
    let Some(texto) = s.mensajes.get(i).map(|m| m.texto.clone()) else {
        return;
    };
    match orden {
        "repetir" => {
            runtime::preguntar_esto(s, &texto);
        }
        "nombre" => {
            s.borrador = rune::TextEdit::new(&texto);
            tx.focus("borrador", false);
        }
        "seguir-desde" => crate::conversaciones::seguir_desde(s, i),
        "copiar" => explorar::copiar(s, t!("Mensaje"), texto, tx),
        "nueva" => runtime::empezar_de_nuevo(s),
        _ => {}
    }
}

/// Una fuente de las de la app.
pub(super) fn de_fuente(s: &State, kind: SourceKind) -> Lleva {
    let mut lineas = Vec::new();
    if s.busqueda.is_some() && s.pantalla != crate::state::Pantalla::Buscar {
        lineas.push(Linea::nueva("ir", t!("Ver los resultados")));
    }
    if web_de_fuente(kind).is_some() {
        lineas.push(Linea::nueva("abrir-web", t!("Abrir su web")));
    }
    lineas.push(Linea::nueva(
        "alternar",
        if crate::fuentes_de_serie::apagada(s, kind) {
            t!("Volver a buscar en ella")
        } else {
            t!("No buscar en ella")
        },
    ));
    lineas.push(Linea::nueva("copiar", t!("Copiar su nombre")));
    lineas.push(Linea::nueva("nueva", t!("Añadir un canal…")));
    lineas.push(Linea::nueva("buscador", t!("Añadir un buscador…")));
    llevar(
        kind.label().to_owned(),
        t!("Fuente").to_owned(),
        crate::vista::fuentes::icono_de(kind),
        lineas,
    )
}

pub(super) fn hacer_con_fuente(s: &mut State, kind: SourceKind, orden: &str, tx: &mut Tx) {
    match orden {
        "abrir-web" => {
            if let Some(web) = web_de_fuente(kind) {
                abrir_web(s, &web, tx);
            }
        }
        "alternar" => crate::fuentes_de_serie::alternar(s, kind),
        "copiar" => explorar::copiar(s, t!("Nombre"), kind.label().to_owned(), tx),
        "ir" => s.ir_a(crate::state::Pantalla::Buscar),
        "nueva" => runtime::abrir_canal(s),
        "buscador" => runtime::abrir_indexador(s),
        _ => {}
    }
}

/// Un canal RSS de la persona.
pub(super) fn de_canal(s: &State, id: &str) -> Lleva {
    let Some(c) = s.preferencias.canales.iter().find(|c| c.id == id) else {
        return Lleva::nada();
    };
    llevar(
        c.nombre.clone(),
        t!("Canal").to_owned(),
        &icons::CANAL,
        vec![
            Linea::nueva("ir", t!("Ver lo que trae")).icono(&icons::INDICE),
            Linea::nueva("probar", t!("Leer otra vez tus canales")),
            if c.en_pausa {
                Linea::nueva("seguir", t!("Seguir"; "lo que está parado"))
            } else {
                Linea::nueva("pausar", t!("Pausar"))
            },
            Linea::nueva("ajustes", t!("Cambiar…")),
            Linea::nueva("mover", t!("Elegir su carpeta…")),
            Linea::nueva("quitar", t!("Quitar el canal")),
        ],
    )
}

pub(super) fn hacer_con_canal(s: &mut State, id: &str, orden: &str, tx: &mut Tx) {
    match orden {
        "ir" => canales::dentro::abrir(s, id),
        "probar" => runtime::mirar_novedades(s),
        "pausar" => runtime::pausar_canal(s, id, true),
        "seguir" => runtime::pausar_canal(s, id, false),
        "ajustes" => runtime::cambiar_canal(s, id),
        "mover" => canales::dentro::elegir_carpeta(tx, id.to_owned()),
        "quitar" => runtime::quitar_canal(s, id),
        _ => {}
    }
}

/// Un buscador propio, de Jackett o Prowlarr.
pub(super) fn de_buscador(s: &State, id: &str) -> Lleva {
    if let Some(web) = s.preferencias.webs.iter().find(|b| b.id == id) {
        return llevar(
            web.nombre.clone(),
            t!("Web tuya").to_owned(),
            &icons::LUPA,
            vec![
                Linea::nueva("ver-web", t!("Abrir su página")),
                Linea::nueva("copiar", t!("Copiar su nombre")),
                Linea::nueva(
                    "alternar",
                    if web.apagado {
                        t!("Volver a buscar en ella")
                    } else {
                        t!("No buscar en ella")
                    },
                ),
                Linea::nueva("web", t!("Añadir otra web…")),
                Linea::nueva("quitar", t!("Quitar la web")),
            ],
        );
    }
    let Some(b) = s.preferencias.indexadores.iter().find(|b| b.id == id) else {
        return Lleva::nada();
    };
    llevar(
        b.nombre.clone(),
        t!("Buscador tuyo").to_owned(),
        &icons::SERVIDOR,
        vec![
            Linea::nueva("copiar", t!("Copiar su nombre")),
            Linea::nueva("buscador", t!("Añadir otro buscador…")),
            Linea::nueva("quitar", t!("Quitar el buscador")),
        ],
    )
}

pub(super) fn hacer_con_buscador(s: &mut State, id: &str, orden: &str, tx: &mut Tx) {
    let web = s.preferencias.webs.iter().find(|b| b.id == id).cloned();
    match orden {
        "ver-web" => {
            let suya = web.and_then(|w| Some(w.revisar().ok()?.servidor()));
            if let Some(suya) = suya {
                abrir_web(s, &suya, tx);
            }
        }
        "alternar" => crate::webs::alternar(s, id),
        "web" => crate::webs::abrir(s),
        "quitar" if web.is_some() => crate::webs::quitar(s, id),
        "copiar" => {
            let suyo = s.preferencias.indexadores.iter().find(|b| b.id == id);
            let nombre = suyo.map(|b| b.nombre.clone()).or(web.map(|w| w.nombre));
            if let Some(nombre) = nombre {
                explorar::copiar(s, t!("Nombre"), nombre, tx);
            }
        }
        "buscador" => runtime::abrir_indexador(s),
        "quitar" => runtime::quitar_indexador(s, id),
        _ => {}
    }
}
