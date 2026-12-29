//! El usuario y la contraseña de un servidor que los pide para dar sus archivos.
//!
//! Se preguntan desde la fila de la descarga que se ha parado y se prueban con su propio servidor antes de darlos por
//! buenos. Van del cuadro al motor, y al Llavero solo si la persona lo marca: no pasan por ningún [`Evento`] ni por
//! los ajustes, donde queda únicamente con qué usuario se entra en cada sitio.

use std::collections::HashMap;

use rune::TextEdit;
use undaload_engines::directa::{Accesos, Credencial, Pega, Puerta, servidor_del_origen};

use crate::comprimidos::Guardada;
use crate::cuentas::CALLADAS;
use crate::errores::Sujeto;
use crate::quitadas::{self, Suya};
use crate::runtime::{self, Evento, LLAVERO, Orden, preferir};
use crate::state::{Dialogo, Pantalla, State, Tono};

/// Las descargas paradas en la puerta de su servidor.
pub type Puertas = HashMap<String, Puerta>;

/// Con qué nombre están en el Llavero.
pub(crate) fn en_el_llavero(origen: &str) -> String {
    format!("acceso:{origen}")
}

/// Pone los que se han leído del Llavero.
pub(crate) fn poner_leidos(accesos: &Accesos, origen: &str, secreto: &str) {
    if let Some(suya) = Credencial::de_guardada(secreto) {
        accesos.poner(origen, suya);
    }
}

/// Cómo se llama el botón de su fila.
#[must_use]
pub fn arreglo(puerta: &Puerta) -> &'static str {
    match puerta.que {
        Pega::Faltan | Pega::NoValen => t!("Entrar"),
        Pega::Callada => t!("Ir a Ajustes"),
    }
}

/// Abre el cuadro en el que se escriben.
pub fn pedir(s: &mut State, id: &str) {
    let Some(puerta) = s.en_la_puerta.get(id).cloned() else {
        return;
    };
    if s.preferencias.privada {
        s.avisar(Tono::Mal(Sujeto::LaApp), *CALLADAS);
        if puerta.que == Pega::Callada {
            s.ir_a(Pantalla::Ajustes);
        }
        return;
    }
    let Some(f) = s.fila_por_id(id) else { return };
    let antes = s.preferencias.accesos.get(&puerta.origen);
    s.abrir(Dialogo::Acceso {
        id: id.to_owned(),
        nombre: f.titulo(),
        usuario: TextEdit::new(antes.map_or("", String::as_str)),
        clave: TextEdit::new("").secure(),
        // Si ya lo dijo para este servidor, sigue dicho.
        recordar: antes.is_some(),
        probando: false,
        fallo: None,
        puerta,
    });
}

/// Los prueba con su servidor y, si valen, los deja puestos.
pub fn probar(s: &mut State) {
    let Some(Dialogo::Acceso {
        id,
        puerta,
        usuario,
        clave,
        recordar,
        probando,
        fallo,
        ..
    }) = &mut s.dialogo
    else {
        return;
    };
    if *probando {
        return;
    }
    let suya = match Credencial::nueva(&usuario.text, &clave.text) {
        Ok(suya) => suya,
        Err(no) => {
            *fallo = Some(no.to_owned());
            return;
        }
    };
    if let Some(fuente) = id.strip_prefix(crate::webs::DE_FUENTE) {
        let (fuente, origen, recordar) = (fuente.to_owned(), puerta.origen.clone(), *recordar);
        return crate::webs::con_usuario(s, &fuente, &origen, &suya, recordar);
    }
    (*probando, *fallo) = (true, None);
    let (id, origen, recordar) = (id.clone(), puerta.origen.clone(), *recordar);
    quitadas::adelantar(s, &en_el_llavero(&origen));
    let (buzon, llavero, motores) = (s.entorno.buzon(), s.entorno.llavero(), s.entorno.motores());
    s.entorno.lanzar(async move {
        let usuario = suya.usuario().to_owned();
        let fin = match motores.llamar(&id, suya.clone()).await {
            Err(no) => Err(no),
            Ok(()) if !recordar => Ok(Guardada::SoloAhora),
            Ok(()) => {
                let cuenta = en_el_llavero(&origen);
                // El Llavero puede preguntar algo a la persona: nunca en el hilo de la interfaz.
                let guardada = tokio::task::spawn_blocking(move || {
                    llavero.write_account(LLAVERO, &cuenta, suya.para_guardar().as_bytes())
                })
                .await;
                Ok(if runtime::sin_guardar(guardada) {
                    Guardada::NoCabe
                } else {
                    Guardada::EnElLlavero
                })
            }
        };
        buzon.enviar(Evento::Acceso {
            id,
            origen,
            usuario,
            fin,
        });
    });
}

/// Ya se sabe si valen.
pub(crate) fn recibir(
    s: &mut State,
    id: &str,
    origen: &str,
    usuario: String,
    fin: Result<Guardada, String>,
) {
    let cuadro = match &mut s.dialogo {
        Some(Dialogo::Acceso {
            id: suyo,
            probando,
            fallo,
            ..
        }) if *suyo == id => Some((probando, fallo)),
        _ => None,
    };
    let guardada = match (fin, cuadro) {
        (Err(no), Some((probando, fallo))) => {
            (*probando, *fallo) = (false, Some(no));
            return;
        }
        (Err(_), None) => return,
        // Se cerró el cuadro: la persona cambió de idea.
        (Ok(guardada), None) => {
            s.entorno.motores().accesos().quitar(origen);
            if guardada == Guardada::EnElLlavero {
                runtime::olvidar_del_llavero(s, &en_el_llavero(origen), t!("Su contraseña"));
                preferir(s, |p| {
                    p.accesos.remove(origen);
                });
            }
            return;
        }
        (Ok(guardada), Some(_)) => guardada,
    };
    s.dialogo = None;
    match guardada {
        Guardada::SoloAhora => {}
        Guardada::EnElLlavero => {
            s.sin_clave.remove(&en_el_llavero(origen));
            preferir(s, |p| {
                p.accesos.insert(origen.to_owned(), usuario);
            });
        }
        Guardada::NoCabe => s.avisar(Tono::Mal(Sujeto::LaApp), t!("Son esos, pero no se pudieron guardar en el Llavero: valen hasta que cierres la app")),
    }
    seguir_con(s, |p| p.origen == origen);
}

/// Deja de usarlos ya. Del Llavero se borran cuando ya no se pueden devolver.
pub fn quitar(s: &mut State, origen: &str) {
    let Some(usuario) = s.preferencias.accesos.get(origen).cloned() else {
        return;
    };
    s.entorno.motores().accesos().quitar(origen);
    let suya = Suya::Acceso {
        origen: origen.to_owned(),
        usuario,
    };
    quitadas::poner(
        s,
        suya,
        t!("Quitados. Su contraseña se borra de este Mac al irse este aviso").to_owned(),
        crate::formato::titulo(servidor_del_origen(origen)),
        |p| {
            p.accesos.remove(origen);
        },
    );
}

fn seguir_con(s: &mut State, cual: impl Fn(&Puerta) -> bool) {
    let ids: Vec<String> = s
        .en_la_puerta
        .iter()
        .filter(|(_, p)| cual(p))
        .map(|(id, _)| id.clone())
        .collect();
    for id in ids {
        s.en_la_puerta.remove(&id);
        s.motivos.remove(&id);
        runtime::seguir_en_silencio(s, Orden::Seguir, &id);
    }
}

/// Sigue con las que se pararon antes de que se tuvieran los suyos: al abrir la app, el Llavero puede tardar más que
/// el servidor.
pub(crate) fn seguir_las_que_ya_se_puede(s: &mut State) {
    if s.en_la_puerta.is_empty() || s.preferencias.privada {
        return;
    }
    let accesos = s.entorno.motores().accesos();
    seguir_con(s, |p| p.que == Pega::Faltan && accesos.hay(&p.origen));
}

/// Ha dejado de haber búsqueda privada: lo que se paró por ella puede seguir.
pub(crate) fn al_dejar_de_callar(s: &mut State) {
    seguir_con(s, |p| p.que == Pega::Callada);
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::descarga::{self, Que};
    use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};

    const ORIGEN: &str = "https://archivos.example";

    fn parada(que: Pega) -> State {
        let puerta = Puerta {
            origen: ORIGEN.into(),
            que,
        };
        let mut s = State {
            transferencias: ["directa:a", "directa:b"]
                .map(|id| Transferencia {
                    infohash: id.into(),
                    nombre: "fotos.zip".into(),
                    progreso: 0.0,
                    estado: EstadoDescarga::Error,
                    tamano: None,
                    motor: EngineKind::Directa,
                    velocidad: None,
                    restante: None,
                    ruta: None,
                    subida: None,
                    subido: None,
                    pares: None,
                    comprobando: false,
                })
                .into(),
            ..State::default()
        };
        for id in ["directa:a", "directa:b"] {
            s.motivos.insert(id.into(), puerta.frase());
            s.en_la_puerta.insert(id.into(), puerta.clone());
        }
        s
    }

    fn escribir(s: &mut State, quien: &str, secreta: &str) {
        let Some(Dialogo::Acceso { usuario, clave, .. }) = &mut s.dialogo else {
            panic!("sin cuadro");
        };
        *usuario = TextEdit::new(quien);
        *clave = TextEdit::new(secreta).secure();
    }

    #[test]
    fn se_pregunta_en_su_fila_y_no_se_guarda_si_no_se_dice() {
        let mut s = parada(Pega::Faltan);
        let f = s.fila_por_id("directa:a").unwrap();
        assert_eq!(descarga::salida(&s, &f), Some(Que::Cuenta));
        assert_eq!(
            descarga::para_el_modelo(&s, &f),
            "parada: su servidor pide usuario y contraseña"
        );
        pedir(&mut s, "directa:a");
        assert!(matches!(
            s.dialogo,
            Some(Dialogo::Acceso {
                recordar: false,
                ..
            })
        ));
        // Sin usuario no sale nada a la red.
        probar(&mut s);
        assert!(matches!(
            &s.dialogo,
            Some(Dialogo::Acceso {
                probando: false,
                fallo: Some(_),
                ..
            })
        ));
        escribir(&mut s, "ana", "s3creta");
        recibir(
            &mut s,
            "directa:a",
            ORIGEN,
            "ana".into(),
            Ok(Guardada::SoloAhora),
        );
        assert!(s.dialogo.is_none());
        assert!(s.preferencias.accesos.is_empty());
        // Vale para todas las de ese servidor.
        assert!(s.en_la_puerta.is_empty());
    }

    #[test]
    fn si_se_dice_queda_el_usuario_en_los_ajustes_y_la_contrasena_no() {
        let mut s = parada(Pega::NoValen);
        pedir(&mut s, "directa:a");
        escribir(&mut s, "ana", "s3creta");
        recibir(
            &mut s,
            "directa:a",
            ORIGEN,
            "ana".into(),
            Ok(Guardada::EnElLlavero),
        );
        let guardado = serde_json::to_string(&s.preferencias).unwrap();
        assert!(guardado.contains("ana") && !guardado.contains("s3creta"));
        quitar(&mut s, ORIGEN);
        assert!(s.preferencias.accesos.is_empty());
    }

    /// Una app con su contraseña guardada, en un Llavero que solo está en la memoria.
    fn con_uno_guardado(prueba: &str) -> (State, rune::credentials::Credentials, PathBuf) {
        let llavero = rune::credentials::Credentials::memory();
        let suya = Credencial::nueva("ana", "s3creta").expect("vale");
        let cuenta = en_el_llavero(ORIGEN);
        llavero
            .write_account(LLAVERO, &cuenta, suya.para_guardar().as_bytes())
            .expect("se guarda");
        let base = std::env::temp_dir().join(format!("undaload-{prueba}-{}", std::process::id()));
        // Con sus motores de verdad: sin ellos no hay quien se acuerde de los accesos.
        let entorno = runtime::Entorno::en(&base.join("datos"), &base.join("bajadas"));
        let mut s = State {
            entorno: entorno
                .expect("entorno")
                .sin_internet()
                .con_llavero(llavero.clone()),
            ..State::default()
        };
        s.entorno.motores().accesos().poner(ORIGEN, suya);
        assert!(s.entorno.motores().accesos().hay(ORIGEN));
        preferir(&mut s, |p| {
            p.accesos.insert(ORIGEN.into(), "ana".into());
        });
        (s, llavero, base)
    }

    fn hay(llavero: &rune::credentials::Credentials) -> bool {
        let suya = llavero.read_account(LLAVERO, &en_el_llavero(ORIGEN));
        suya.expect("se lee").is_some()
    }

    fn hasta(s: &mut State, que: impl Fn(&State) -> bool) {
        let tope = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !que(s) {
            assert!(std::time::Instant::now() < tope, "no llega");
            runtime::poll(s, 0.0, &mut rune::Tx::default());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn quitados_se_dejan_de_usar_ya_y_se_pueden_devolver() {
        let (mut s, llavero, base) = con_uno_guardado("devueltos");
        quitar(&mut s, ORIGEN);
        assert!(!s.entorno.motores().accesos().hay(ORIGEN), "ya no se usan");
        assert!(s.preferencias.accesos.is_empty());
        for _ in 0..5 {
            runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
        }
        assert!(hay(&llavero), "con el aviso delante no se borra");
        assert!(crate::biblioteca::acciones::deshacer_aqui(&mut s), "⌘Z");
        assert_eq!(s.preferencias.accesos[ORIGEN], "ana");
        assert!(s.preferencias.claves_por_borrar.is_empty());
        hasta(&mut s, |s| s.entorno.motores().accesos().hay(ORIGEN));
        // Y ya no se borra, aunque pase el tiempo.
        quitadas::latir(&mut s);
        assert!(hay(&llavero) && s.quitadas.is_empty());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn al_irse_el_aviso_se_borran_del_llavero() {
        let (mut s, llavero, base) = con_uno_guardado("sin-aviso");
        quitar(&mut s, ORIGEN);
        assert!(
            s.preferencias
                .claves_por_borrar
                .contains(&en_el_llavero(ORIGEN))
        );
        s.cerrar_aviso();
        hasta(&mut s, |s| s.preferencias.claves_por_borrar.is_empty());
        assert!(!hay(&llavero));
        assert!(!crate::biblioteca::acciones::deshacer_aqui(&mut s));
        assert!(s.preferencias.accesos.is_empty());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn al_cerrar_la_app_se_borran_y_si_muere_al_volver_a_abrirla() {
        let (mut s, llavero, base) = con_uno_guardado("al-cerrar");
        quitar(&mut s, ORIGEN);
        quitadas::al_salir(&mut s).expect("hay que borrarla")();
        assert!(!hay(&llavero));
        // Muere con el aviso delante: queda apuntado, sin la contraseña.
        let (mut s, llavero, otra) = con_uno_guardado("muere");
        quitar(&mut s, ORIGEN);
        let guardado = serde_json::to_string(&s.preferencias).unwrap();
        assert!(guardado.contains("claves_por_borrar") && !guardado.contains("s3creta"));
        s.quitadas.clear();
        quitadas::al_abrir(&mut s);
        hasta(&mut s, |s| s.preferencias.claves_por_borrar.is_empty());
        assert!(!hay(&llavero));
        // Si se ha vuelto a entrar, la que hay es la buena.
        let (mut s, llavero, buena) = con_uno_guardado("vuelta");
        preferir(&mut s, |p| {
            p.claves_por_borrar.insert(en_el_llavero(ORIGEN));
        });
        quitadas::al_abrir(&mut s);
        runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
        assert!(hay(&llavero));
        for suya in [base, otra, buena] {
            let _ = std::fs::remove_dir_all(suya);
        }
    }

    #[test]
    fn si_no_valen_se_queda_el_cuadro_y_si_se_cierra_se_olvidan() {
        let mut s = parada(Pega::Faltan);
        pedir(&mut s, "directa:a");
        let no = || Err("No los reconoce".to_owned());
        recibir(&mut s, "directa:a", ORIGEN, "ana".into(), no());
        assert!(matches!(
            &s.dialogo,
            Some(Dialogo::Acceso { fallo: Some(f), .. }) if f == "No los reconoce"
        ));
        s.dialogo = None;
        recibir(
            &mut s,
            "directa:a",
            ORIGEN,
            "ana".into(),
            Ok(Guardada::EnElLlavero),
        );
        assert!(s.preferencias.accesos.is_empty());
        assert_eq!(s.en_la_puerta.len(), 2, "sigue parada");
    }

    #[test]
    fn con_la_busqueda_privada_no_se_pregunta_y_al_apagarla_sigue() {
        let mut s = parada(Pega::Callada);
        s.preferencias.privada = true;
        pedir(&mut s, "directa:a");
        assert!(s.dialogo.is_none());
        s.preferencias.privada = false;
        al_dejar_de_callar(&mut s);
        assert!(s.en_la_puerta.is_empty());
    }
}
