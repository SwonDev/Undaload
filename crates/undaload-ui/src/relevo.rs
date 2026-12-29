//! Ponerle otro enlace a una descarga directa cuando el suyo ya no vale.

use rune::{TextEdit, Tx};
use undaload_engines::directa::Relevo;
use undaload_engines::{EngineKind, EstadoDescarga};

use crate::enlace::Enlace;
use crate::errores::Sujeto;
use crate::runtime::{self, Evento};
use crate::state::{Dialogo, Fila, Pantalla, State, Tono};

/// En qué punto está el cambio.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Paso {
    /// Se espera el enlace.
    #[default]
    Escribir,
    /// Se está mirando si ese enlace lleva al mismo archivo.
    Comprobando(String),
    /// No sirve, y por qué.
    Fallo(String),
    /// Funciona, pero no se ha demostrado que sea el mismo archivo.
    Distinto {
        /// El enlace.
        url: String,
        /// Lo que falla.
        motivo: String,
    },
}

/// ¿Se le puede poner otro enlace?
pub fn admite(f: &Fila) -> bool {
    f.viva
        && f.motor == EngineKind::Directa
        && matches!(
            f.estado,
            EstadoDescarga::Error | EstadoDescarga::Pausada | EstadoDescarga::EnCola
        )
}

/// La dirección de una web que haya en un texto.
pub fn direccion(texto: &str) -> Option<String> {
    Enlace::varios(texto).into_iter().find_map(|e| match e {
        Enlace::Pagina(url) => Some(url),
        _ => None,
    })
}

/// El último enlace que ha escrito la persona en la conversación, si no es el que ya tenía.
pub fn escrito(s: &State, id: &str) -> Option<String> {
    s.mensajes
        .iter()
        .rev()
        .filter(|m| m.rol == crate::state::Rol::Usuario)
        .find_map(|m| direccion(&m.texto))
        .filter(|url| undaload_engines::directa::id_para_url(url) != id)
}

/// Un mensaje al asistente que trae otro enlace para una descarga de la lista.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pedido {
    /// Se sabe para cuál: identificador, nombre y enlace.
    Para(String, String, String),
    /// Puede ser para varias.
    SinSaberCual,
}

/// ¿Trae el mensaje otro enlace para algo que ya está en la lista?
pub fn pedido(s: &State, texto: &str) -> Option<Pedido> {
    const DICEN: [&str; 9] = [
        "caduc",
        "otro enlace",
        "enlace nuevo",
        "nuevo enlace",
        "cambia",
        "ya no vale",
        "no funciona",
        "otro link",
        "tienes otro",
    ];
    let url = direccion(texto)?;
    let dicho = texto.replace(&url, " ").to_lowercase();
    if !DICEN.iter().any(|d| dicho.contains(d)) {
        return None;
    }
    let filas: Vec<Fila> = s.filas().into_iter().filter(admite).collect();
    let nombradas: Vec<&Fila> = filas
        .iter()
        .filter(|f| undaload_brain::acciones::se_nombra(&dicho, &f.nombre))
        .collect();
    let caducadas: Vec<&Fila> = filas
        .iter()
        .filter(|f| s.caducadas.contains(&f.id))
        .collect();
    let (nombradas, caducadas) = (&nombradas[..], &caducadas[..]);
    match (nombradas, caducadas) {
        ([una], _) | ([], [una]) => Some(Pedido::Para(una.id.clone(), una.nombre.clone(), url)),
        ([], []) => None,
        _ => Some(Pedido::SinSaberCual),
    }
}

/// Abre el diálogo con lo que haya copiado, si es una dirección.
pub fn pegar(s: &mut State, id: &str, tx: &mut Tx) {
    abrir(s, id, None);
    let id = id.to_owned();
    tx.read_clipboard(move |s: &mut State, copiado, _| {
        if let Some(Dialogo::OtroEnlace {
            id: de,
            texto,
            paso: Paso::Escribir,
            ..
        }) = &mut s.dialogo
            && *de == id
            && texto.text.is_empty()
            && let Some(url) = direccion(copiado.text())
        {
            *texto = TextEdit::new(url);
        }
    });
}

/// Abre el diálogo. Si ya se sabe el enlace, se comprueba sin más.
pub fn abrir(s: &mut State, id: &str, url: Option<String>) {
    let Some(f) = s.filas().into_iter().find(|f| f.id == id) else {
        s.avisar(
            Tono::Mal(Sujeto::descarga(id)),
            t!("Esa descarga ya no está"),
        );
        return;
    };
    s.abrir(Dialogo::OtroEnlace {
        id: f.id,
        nombre: f.nombre,
        texto: TextEdit::new(url.clone().unwrap_or_default()),
        paso: Paso::default(),
    });
    if url.is_some() {
        comprobar(s);
    }
}

/// Se ha soltado un texto sobre una fila. Si no está para cambiarle el enlace, se añade aparte.
pub fn soltar(s: &mut State, id: &str, texto: &str) {
    s.soltando_en = None;
    let suya = s.filas().iter().any(|f| f.id == id && admite(f));
    match direccion(texto).filter(|_| suya) {
        Some(url) => abrir(s, id, Some(url)),
        None => runtime::pegar_pedido(s, texto),
    }
}

/// Mira si el enlace escrito lleva al mismo archivo y, si es así, sigue con él.
pub fn comprobar(s: &mut State) {
    let Some(Dialogo::OtroEnlace {
        id, texto, paso, ..
    }) = &mut s.dialogo
    else {
        return;
    };
    if matches!(paso, Paso::Comprobando(_)) {
        return;
    }
    let Some(url) = direccion(&texto.text) else {
        *paso = Paso::Fallo(t!("Ahí no hay ninguna dirección que empiece por https").to_owned());
        return;
    };
    if s.cambiando.contains_key(id) {
        *paso =
            Paso::Fallo(t!("Aún se está comprobando otro enlace. Espera un momento").to_owned());
        return;
    }
    *paso = Paso::Comprobando(url.clone());
    let id = id.clone();
    s.cambiando.insert(id.clone(), t!("Comprobando el enlace"));
    let motores = s.entorno.motores();
    let buzon = s.entorno.buzon();
    let pulso = s.entorno.pulso.clone();
    s.entorno.lanzar(async move {
        let fin = motores
            .cambiar_enlace(&id, &url)
            .await
            .map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(Evento::OtroEnlace { id, url, fin });
        pulso.notify_one();
    });
}

/// Ya se sabe si el enlace sirve.
pub fn recibir(s: &mut State, id: &str, url: String, fin: Result<Relevo, String>) {
    s.cambiando.remove(id);
    let sigue = fin == Ok(Relevo::Sigue);
    if sigue {
        s.caducadas.remove(id);
        s.motivos.remove(id);
    }
    let paso = match &mut s.dialogo {
        Some(Dialogo::OtroEnlace { id: de, paso, .. })
            if de == id && *paso == Paso::Comprobando(url.clone()) =>
        {
            Some(paso)
        }
        _ => None,
    };
    match (fin, paso) {
        (Ok(Relevo::Sigue), abierto) => {
            if abierto.is_some() {
                s.dialogo = None;
            }
            s.avisar(Tono::Bien, t!("Enlace cambiado: la descarga sigue"));
        }
        (Ok(Relevo::Distinto(motivo)), Some(paso)) => *paso = Paso::Distinto { url, motivo },
        (Err(motivo), Some(paso)) => *paso = Paso::Fallo(motivo),
        // Se cerró el diálogo sin esperar.
        (Ok(Relevo::Distinto(motivo)) | Err(motivo), None) => {
            s.avisar_de(
                Tono::Mal(Sujeto::descarga(id)),
                t!("No se ha cambiado el enlace"),
                &motivo,
            );
        }
    }
}

/// Baja el enlace nuevo entero, en otro archivo. Lo que había no se toca.
pub fn de_cero(s: &mut State) {
    let Some(Dialogo::OtroEnlace {
        id,
        nombre,
        paso: Paso::Distinto { url, .. },
        ..
    }) = &s.dialogo
    else {
        return;
    };
    let (id, nombre, url) = (id.clone(), nombre.clone(), url.clone());
    s.dialogo = None;
    let titulo = s.titulo_de(&id, &nombre);
    let motores = s.entorno.motores();
    runtime::alta(
        s,
        url.clone(),
        titulo,
        true,
        runtime::Con::default(),
        async move {
            motores
                .empezar_de_cero(&id, &url)
                .map_err(undaload_engines::fallos::en_frase)
        },
    );
    s.ir_a(Pantalla::Descargas);
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use rune::{App, Env, Runtime};
    use undaload_brain::acciones::{Accion, EnDescarga};
    use undaload_brain::assistant::Decision;

    use super::*;
    use crate::state::{EstadoPropuesta, Mensaje, Rol};

    const NUEVO: &str = "https://ejemplo.org/ubuntu.iso?firma=2";

    fn ventana(escena: &str) -> Runtime<State> {
        let app = App::new(crate::app_spec_aislada());
        let mut rt = app.headless_runtime((1120.0, 1000.0), Env::default());
        let (_, preparar) = crate::escenas::ESCENAS
            .iter()
            .find(|e| e.0 == escena)
            .expect("escena");
        rt.update(move |s, _| {
            s.foco = None;
            preparar(s);
        });
        for _ in 0..3 {
            rt.frame(0.1);
        }
        rt.settle_all();
        rt
    }

    fn paso(s: &State) -> Option<&Paso> {
        match &s.dialogo {
            Some(Dialogo::OtroEnlace { paso, .. }) => Some(paso),
            _ => None,
        }
    }

    fn hasta(rt: &mut Runtime<State>, que: impl Fn(&State) -> bool) {
        let limite = Instant::now() + Duration::from_secs(10);
        while !que(&rt.state) {
            assert!(Instant::now() < limite, "no llega: {:?}", rt.state.dialogo);
            rt.update(|_, tx| tx.request_poll());
            rt.frame(0.02);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn la_fila_y_la_ficha_ofrecen_otro_enlace_solo_si_ha_caducado() {
        for (escena, boton) in [
            ("enlace-caducado", "otro-enlace-d1"),
            ("enlace-caducado-ficha", "otro-enlace-descarga"),
        ] {
            let mut rt = ventana(escena);
            assert!(rt.elements().iter().all(|e| {
                e.key
                    .as_deref()
                    .is_none_or(|k| !k.ends_with("otro-enlace-d2"))
            }));
            rt.click(boton);
            rt.settle_all();
            assert!(
                matches!(&rt.state.dialogo, Some(Dialogo::OtroEnlace { id, .. }) if id == "d1"),
                "{escena}"
            );
        }
    }

    #[test]
    fn lo_escrito_se_comprueba_y_el_fallo_se_dice_en_el_dialogo() {
        let mut rt = ventana("otro-enlace");
        rt.update(|s, _| {
            if let Some(Dialogo::OtroEnlace { texto, .. }) = &mut s.dialogo {
                *texto = TextEdit::new("no es un enlace");
            }
            comprobar(s);
        });
        assert!(matches!(paso(&rt.state), Some(Paso::Fallo(m)) if m.contains("https")));
        // Aquí no hay motor de directas: la respuesta llega igual y no deja la fila ocupada.
        rt.update(|s, _| {
            // Con algo escrito delante, otro cuadro esperaría.
            s.dialogo = None;
            abrir(s, "d1", Some(NUEVO.into()));
        });
        assert_eq!(paso(&rt.state), Some(&Paso::Comprobando(NUEVO.into())));
        assert!(rt.state.cambiando.contains_key("d1"));
        hasta(&mut rt, |s| matches!(paso(s), Some(Paso::Fallo(_))));
        assert!(!rt.state.cambiando.contains_key("d1"));
        assert!(rt.state.caducadas.contains("d1"));
    }

    #[test]
    fn la_respuesta_va_al_dialogo_que_la_espera_o_a_un_aviso() {
        let distinto = || Ok(Relevo::Distinto("Lleva a un archivo de otro tamaño".into()));
        let mut rt = ventana("otro-enlace-comprobando");
        rt.update(move |s, _| {
            let esperado = match paso(s) {
                Some(Paso::Comprobando(url)) => url.clone(),
                otro => panic!("{otro:?}"),
            };
            // La de otro enlace, que llega tarde, no se cree.
            recibir(s, "d1", NUEVO.into(), distinto());
            assert!(matches!(paso(s), Some(Paso::Comprobando(_))));
            assert!(s.aviso.take().is_some());
            recibir(s, "d1", esperado, distinto());
            assert!(matches!(paso(s), Some(Paso::Distinto { .. })));
            assert!(s.aviso.is_none());
        });
        // Lo pegado puede traer más que el enlace.
        rt.update(|s, _| {
            if let Some(Dialogo::OtroEnlace { texto, .. }) = &mut s.dialogo {
                *texto = TextEdit::new(format!("Descargar {}", texto.text));
            }
        });
        rt.settle_all();
        rt.click("de-cero");
        rt.update(|s, _| {
            assert!(s.dialogo.is_none());
            assert_eq!(s.altas.len(), 1);
            assert!(s.filas().iter().any(|f| f.id == "d1"), "la de antes sigue");
            recibir(s, "d1", NUEVO.into(), Ok(Relevo::Sigue));
            assert!(!s.caducadas.contains("d1") && !s.motivos.contains_key("d1"));
        });
    }

    #[test]
    fn soltar_un_enlace_lo_pone_en_la_fila_o_lo_anade_aparte() {
        let mut rt = ventana("enlace-caducado");
        rt.update(|s, _| {
            soltar(s, "d1", &format!("Descargar\n{NUEVO}"));
            assert_eq!(paso(s), Some(&Paso::Comprobando(NUEVO.into())));
            // Un torrent no tiene enlace que cambiar.
            s.dialogo = None;
            soltar(s, "a1", NUEVO);
            assert!(matches!(s.dialogo, Some(Dialogo::Anadir { .. })));
            s.dialogo = None;
            soltar(s, "d1", "nada que bajar");
            assert!(s.dialogo.is_none());
        });
    }

    /// Lo que decide el modelo sobre lo último que se le ha preguntado.
    fn decide(s: &mut State, n: usize) {
        let otro = Accion::Descarga(n, EnDescarga::OtroEnlace);
        let decision = Decision::Act(otro, "Lo miro.".to_owned());
        runtime::aplicar(s, Evento::Asistente(Ok(decision)));
    }

    fn escribe(s: &mut State, texto: String) {
        s.borrador = TextEdit::new(texto);
        runtime::preguntar(s);
    }

    #[test]
    fn el_asistente_usa_el_enlace_de_la_persona_y_no_el_suyo() {
        let mut rt = ventana("enlace-caducado");
        rt.update(|s, tx| {
            s.mensajes.push(Mensaje::nuevo(
                Rol::Asistente,
                "Prueba https://malo.example/ubuntu.iso",
            ));
            // Nombra dos: qué quiere lo tiene que entender el modelo.
            escribe(
                s,
                format!("ni ubuntu ni big buck bunny van; ubuntu ha caducado, usa {NUEVO}"),
            );
            assert!(s.pensando && s.dialogo.is_none());
            let n = s.preguntado.descargas.iter().position(|d| d.0 == "d1");
            let n = n.expect("se le cuenta");
            assert_eq!(
                s.preguntado.situacion.descargas[n].estado,
                "parada: su enlace no sirve y hace falta otro"
            );
            decide(s, n);
            let i = s.mensajes.len() - 1;
            let propuesta = s.mensajes[i].propuesta.clone().expect("propuesta");
            assert_eq!(propuesta.enlace.as_deref(), Some(NUEVO));
            assert!(s.dialogo.is_none(), "nada antes del sí");
            // Lo que se escriba después no cambia lo que se aceptó.
            s.mensajes.push(Mensaje::nuevo(
                Rol::Usuario,
                "https://ejemplo.org/otra-cosa.iso",
            ));
            runtime::responder(s, i, true, tx);
            assert_eq!(paso(s), Some(&Paso::Comprobando(NUEVO.into())));
            let estado = s.mensajes[i].propuesta.as_ref().map(|p| p.estado);
            assert_eq!(estado, Some(EstadoPropuesta::Aceptada));
        });
    }

    #[test]
    fn si_solo_puede_ser_una_se_propone_sin_esperar_al_modelo() {
        let mut rt = ventana("enlace-caducado");
        rt.update(|s, _| {
            for texto in [
                format!("El enlace ha caducado, aquí tienes otro: {NUEVO}"),
                format!("cambia el enlace de Ubuntu por {NUEVO}"),
            ] {
                escribe(s, texto);
                assert!(!s.pensando && s.dialogo.is_none());
                let p = s.mensajes.last().and_then(|m| m.propuesta.clone());
                let p = p.expect("propuesta");
                assert_eq!(p.sobre.expect("descarga").0, "d1");
                assert_eq!(p.enlace.as_deref(), Some(NUEVO));
            }
            // Un enlace sin más, o que no habla de cambiar nada, se añade como siempre.
            for texto in [NUEVO.to_owned(), format!("bájame esto {NUEVO}")] {
                escribe(s, texto);
                assert!(matches!(s.dialogo.take(), Some(Dialogo::Anadir { .. })));
            }
        });
    }

    #[test]
    fn a_un_torrent_el_asistente_no_le_cambia_el_enlace() {
        let mut rt = ventana("descargas");
        rt.update(|s, _| {
            escribe(s, "el enlace de metropolis ha caducado".to_owned());
            decide(s, 0);
            let dicho = s.mensajes.last().expect("mensaje");
            assert!(dicho.propuesta.is_none());
            assert!(dicho.texto.contains("directamente"), "{}", dicho.texto);
        });
    }

    #[test]
    fn el_arrastre_marca_la_fila_y_suelta_el_enlace_en_ella() {
        let mut rt = ventana("enlace-caducado");
        let donde = (100..990)
            .step_by(20)
            .map(|y| (300.0, y as f32))
            .find(|donde| {
                rt.drag_text(Some(*donde));
                rt.frame(0.02);
                rt.drop_hovered().as_deref() == Some("descarga-d1")
            });
        assert!(donde.is_some());
        assert_eq!(rt.state.soltando_en.as_deref(), Some("d1"));
        // La lista aún se está colocando.
        for _ in 0..3 {
            rt.drag_text(donde);
            rt.frame(0.02);
        }
        rt.drop_text(NUEVO, donde);
        rt.frame(0.02);
        assert!(
            matches!(&rt.state.dialogo, Some(Dialogo::OtroEnlace { id, texto, .. })
                if id == "d1" && texto.text == NUEVO),
            "{:?}",
            rt.state.dialogo
        );
        assert!(rt.state.soltando_en.is_none());
    }
}
