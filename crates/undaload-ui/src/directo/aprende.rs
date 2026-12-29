//! Apuntar lo que la persona ha contado de sí misma, sin que lo pida y sin estorbar.
//!
//! No corre prisa: lo que cuenta queda en el disco en cuanto lo manda. Se mira cuando la charla lleva unos minutos quieta, al dejarla o al
//! abrir en Ajustes lo que sabe, y solo si el modelo está libre. En cuanto vuelve a escribir se deja, y se mira todo junto después. Lo que
//! no se haya mirado se le cuenta tal cual al empezar la siguiente: no se pierde nada.
//!
//! Lo de la charla abierta se le pide al final de ella, que ya la tiene leída. Pedírselo aparte y a los dos segundos le quitaba lo leído, y
//! el mensaje siguiente tardaba de 7 a 11 segundos más.
//!
//! De lo privado, nada. De las conversaciones de antes de tener esto, tampoco: esas se buscan cuando pregunta.

use std::time::Duration;

use undaload_brain::agente::aprender::{self, Contado, Turno};
use undaload_engines::apuntes::{Origen, Sitio};

use super::{Noticia, memoria, recuerdos};
use crate::agente;
use crate::apuntes::{self, Pendiente};
use crate::runtime::Evento;
use crate::state::{Mensaje, Rol, State};

/// Lo que se espera callada antes de mirar. Menos de lo que tarda el motor en soltar la memoria.
const QUIETA: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 180 });
/// Al dejar una charla: por si abre otra y escribe.
const AL_DEJARLA: Duration = Duration::from_secs(10);
/// Si el modelo está con otro, cuándo se vuelve a mirar y cuántas veces.
const LUEGO: Duration = Duration::from_secs(6);
const VECES: usize = 20;

/// ¿Lo ha escrito ella y se puede apuntar? Lo que se elige de unos botones no lo ha escrito, y lo que llega de un móvil puede ser de otra
/// persona de la casa. Vale igual para lo que se mira ahora y para lo que un día se rescate de las conversaciones.
fn se_puede_apuntar(s: &State, m: &Mensaje) -> bool {
    m.rol == Rol::Usuario && !m.elegido && (!m.desde_movil || s.preferencias.recuerda_en_el_movil)
}

/// Lo que ha escrito desde la última vez, con lo que se le había preguntado delante.
fn por_mirar(s: &State) -> Option<Pendiente> {
    let desde = s.directo.aprendido.min(s.mensajes.len());
    let mut turnos: Vec<(bool, String)> = Vec::new();
    for m in &s.mensajes[desde..] {
        let suyo = match m.rol {
            Rol::Usuario if se_puede_apuntar(s, m) => true,
            Rol::Asistente => false,
            _ => continue,
        };
        if m.texto.trim().is_empty() || m.texto == *crate::conversaciones::OLVIDADO {
            continue;
        }
        turnos.push((suyo, m.texto.clone()));
    }
    // Lo que contestó después de lo último que ella escribió no hace falta para entenderla.
    let hasta = turnos.iter().rposition(|(suya, _)| *suya)? + 1;
    turnos.truncate(hasta);
    Some(Pendiente {
        charla: s.conversaciones.abierta()?.to_owned(),
        cuando: crate::consultor::ahora(),
        turnos,
    })
}

/// Lo que se estuviera sacando se deja: se mirará con lo siguiente.
pub(super) fn dejar(s: &mut State) {
    // Lo que ya hubiera mandado tampoco vale: es de otro momento de la charla.
    s.recuerda.veces += 1;
    if let Some(hilo) = s.directo.aprende.take() {
        hilo.abort();
    }
}

/// Lo que acaba de mandar queda escrito ya, antes de que se le conteste: un corte a mitad no se lo lleva.
pub(super) fn al_enviar(s: &mut State) {
    if apuntes::en_esta_charla(s).is_none() {
        return;
    }
    // Recién dicho puede no tener aún su archivo, y sin él no se sabría de dónde sale.
    if s.conversaciones.abierta().is_none() {
        crate::conversaciones::guardar_ya(s, false);
    }
    if let Some(suyo) = por_mirar(s) {
        // Queda dicho en la conversación que esto se podía apuntar.
        for i in s.directo.aprendido.min(s.mensajes.len())..s.mensajes.len() {
            let m = &s.mensajes[i];
            if se_puede_apuntar(s, m) && !m.contado {
                s.mensajes[i].contado = true;
                s.mensajes.tocar(i);
            }
        }
        apuntes::dejar_escrito(s, suyo);
    }
}

/// Ha acabado de contestar: si se queda quieta, se mira.
pub(super) fn cuando_calle(s: &mut State, espera: Duration) {
    dejar(s);
    if apuntes::en_esta_charla(s).is_none() {
        // Lo que se dice sin querer que se apunte tampoco se apunta después. Lo de un móvil se salta aparte, y lo que hubiera de antes se queda.
        if !apuntes::desde_un_movil(s) {
            s.directo.aprendido = s.mensajes.len();
        }
        return;
    }
    al_enviar(s);
    esperar(s, espera);
}

/// Pasado ese rato, se mira.
fn esperar(s: &mut State, espera: Duration) {
    let (vez, veces, buzon) = (s.directo.vez, s.recuerda.veces, s.entorno.buzon());
    s.directo.aprende = Some(s.entorno.lanzar_cortable(async move {
        tokio::time::sleep(espera).await;
        buzon.enviar(Evento::Directo(vez, Box::new(Noticia::Quieta(veces))));
    }));
}

pub(super) fn al_acabar(s: &mut State) {
    cuando_calle(s, QUIETA);
}

/// ¿Se puede mirar ahora sin cargar el modelo para esto?
pub(super) fn esta_cargado(s: &State) -> bool {
    super::ha_contestado_ya(s) || s.modelo == crate::modelo::Modelo::Listo
}

/// Ha dejado una charla, y nadie espera nada del modelo: se mira lo que contó en ella, que ya está escrito.
pub(super) fn lo_de_la_que_deja(s: &mut State) {
    dejar(s);
    if falta_algo(s) {
        esperar(s, AL_DEJARLA);
    }
}

/// ¿Hay algo por mirar de otras charlas?
fn falta_algo(s: &State) -> bool {
    let rescatados = s.recuerda.rescatados.iter().flatten();
    !s.recuerda.pendientes.is_empty() || rescatados.count() > 0
}

/// Va a ver lo que sabe Undine: que esté lo último que le ha contado.
pub(crate) fn a_ver_lo_que_sabe(s: &mut State) {
    if esta_cargado(s) && !s.pensando && s.directo.va.is_none() {
        cuando_calle(s, Duration::ZERO);
    }
}

/// Lleva un rato quieta.
pub(super) fn quieta(s: &mut State, veces: u64) {
    // Mientras se le pregunta si olvida algo no se vuelve a apuntar lo que ha escrito para pedirlo.
    if veces != s.recuerda.veces
        || s.pensando
        || s.directo.va.is_some()
        || recuerdos::pregunta_si_olvida(s)
    {
        return;
    }
    if !s.borrador.text.trim().is_empty() {
        return al_acabar(s);
    }
    let Some(con) = apuntes::en_esta_charla(s) else {
        return;
    };
    let suya = por_mirar(s);
    if suya.is_none() && !falta_algo(s) {
        return;
    }
    let Some(cerebro) = agente::cerebro(s) else {
        return;
    };
    let propio = s.entorno.modelos().0;
    let abierta = suya.as_ref().and_then(|_| memoria::abierta(s));
    let (de_ahora, hasta) = (suya.map(|p| p.charla), s.mensajes.len());
    let (vez, buzon) = (s.directo.vez, s.entorno.buzon());
    // Lo que acaba de contar se está escribiendo: se mira cuando ya está.
    let escrito = s.entorno.fin_de_la_fila();
    s.directo.aprende = Some(s.entorno.lanzar_cortable(async move {
        let _ = tokio::task::spawn_blocking(move || escrito.recv()).await;
        if let Some(propio) = propio {
            let mut veces = 0;
            while !propio.libre().await {
                veces += 1;
                // Si no queda libre, otro rato: se mira con lo siguiente que se hable.
                if veces == VECES {
                    return;
                }
                tokio::time::sleep(LUEGO).await;
            }
        }
        let faltan = con.pendientes().await;
        let faltan = faltan.inspect_err(|e| undaload_sistema::diario::anotar("apuntes", e));
        // Si no se puede leer lo uno, tampoco lo otro: ya está dicho.
        let rescatados = con.rescatados().await;
        // Primero lo de ahora. Lo rescatado va detrás, de lo más viejo a lo más nuevo.
        let faltan = faltan.unwrap_or_default().into_iter().map(|p| (p, false));
        let rescatados = rescatados.unwrap_or_default().unwrap_or_default();
        for (suya, rescatada) in faltan.chain(rescatados.into_iter().map(|p| (p, true))) {
            let es_esta = !rescatada && de_ahora.as_ref() == Some(&suya.charla);
            let (hoy, _) = memoria::que_dia_era(suya.cuando);
            let mut quedan = &suya.turnos[..];
            while !quedan.is_empty() {
                let (estos, luego) = quedan.split_at(trozo(quedan));
                quedan = luego;
                let Ok(hay) = con.todos().await else { return };
                let sabido: Vec<_> = hay.into_iter().map(|a| (a.tema, a.dice)).collect();
                let turno = |(suyo, texto): &(bool, String)| Turno {
                    suyo: *suyo,
                    texto: texto.clone(),
                };
                let turnos: Vec<Turno> = estos.iter().map(turno).collect();
                let en = abierta.clone().filter(|_| es_esta);
                let cambios = aprender::aprender(&cerebro, &sabido, &turnos, &hoy, en).await;
                let Ok(cambios) = cambios else { return };
                // Lo que sale y lo contado cambian a la vez. Si no se puede escribir, no está mirado: se queda para otro rato.
                let (apunta, quita) = (apuntados(cambios.apunta, &suya), cambios.quita);
                let (charla, vistos) = (&suya.charla, estos.len());
                let escrito = if rescatada {
                    con.mirado_lo_rescatado(charla, vistos, apunta, quita).await
                } else {
                    con.mirado(charla, vistos, apunta, quita).await
                };
                if let Err(e) = escrito {
                    return undaload_sistema::diario::anotar("apuntes", e);
                }
            }
            // De lo rescatado no se dice de cuál es: de esa misma puede faltar algo de ahora.
            let charla = if rescatada {
                String::new()
            } else {
                suya.charla
            };
            let hecho = Noticia::Aprendido(charla, es_esta.then_some(hasta));
            buzon.enviar(Evento::Directo(vez, Box::new(hecho)));
            if rescatada {
                apuntes::releer(&con, &buzon).await;
            }
        }
        apuntes::releer(&con, &buzon).await;
    }));
}

/// Cuántos turnos se miran de una vez: de cada una salen pocos apuntes, y de una charla larga se perdería lo demás.
fn trozo(turnos: &[(bool, String)]) -> usize {
    const SUYOS: usize = 10;
    let suyos = turnos.iter().enumerate().filter(|(_, (suyo, _))| *suyo);
    suyos
        .map(|(i, _)| i + 1)
        .nth(SUYOS - 1)
        .unwrap_or(turnos.len())
}

fn apuntados(salen: Vec<Contado>, suya: &Pendiente) -> Vec<(String, String, Origen)> {
    let uno = |a: Contado| {
        let de = Origen {
            donde: vec![Sitio {
                charla: suya.charla.clone(),
                cuando: suya.cuando,
                dicho: a.cita,
            }],
            delicado: a.delicado,
        };
        (a.tema, a.dice, de)
    };
    salen.into_iter().map(uno).collect()
}

/// Ya está mirado lo de esa conversación. Si es la que está abierta, hasta ese mensaje.
pub(super) fn aprendido(s: &mut State, charla: &str, hasta: Option<usize>) {
    s.recuerda.pendientes.retain(|p| p.charla != charla);
    if let Some(n) = hasta.filter(|_| s.conversaciones.abierta() == Some(charla)) {
        s.directo.aprendido = s.directo.aprendido.max(n);
    }
}

/// Se deja esta conversación, o la app: lo que no se ha mirado se queda para después.
pub(crate) fn al_dejarla(s: &mut State) {
    dejar(s);
    if apuntes::en_esta_charla(s).is_none() {
        return;
    }
    if let Some(suyo) = por_mirar(s) {
        s.directo.aprendido = s.mensajes.len();
        apuntes::dejar_escrito(s, suyo);
    }
}

/// ¿Falta algo por mirar, o se está mirando?
#[cfg(test)]
pub(crate) fn queda(s: &State) -> bool {
    let nuevo = s.directo.aprendido < s.mensajes.len() && por_mirar(s).is_some();
    nuevo || !s.recuerda.pendientes.is_empty()
}

#[cfg(test)]
mod pruebas {
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use rune::Tx;
    use undaload_brain::agente::cerebro::{Con, Contesta, Dicho};
    use undaload_engines::apuntes::Apuntes;

    use super::*;
    use crate::runtime::{self, Entorno};

    fn app(caso: &str) -> (State, std::path::PathBuf, Arc<Mutex<Vec<String>>>) {
        let base =
            std::env::temp_dir().join(format!("undaload-aprende-{caso}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let entorno = Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno");
        let mut s = State {
            entorno: entorno.con_llavero_en_memoria(),
            va_directo: true,
            ..State::default()
        };
        // Sin el programa: se mira qué se le pide al modelo, y no dónde se guarda.
        apuntes::con_estos(
            &mut s,
            Apuntes::con_programa("/no/existe", base.join("apuntes")),
        );
        let oido = Arc::new(Mutex::new(Vec::new()));
        let suyo = oido.clone();
        crate::agente::pruebas::poner_a(&mut s, move |_, dicha, con| {
            if con == Con::Nada
                && let Some(Dicho::Persona(t)) = dicha.last()
            {
                suyo.lock().expect("oído").push(t.clone());
            }
            Contesta {
                texto: r#"{"apunta":[],"quita":[]}"#.to_owned(),
                ..Contesta::default()
            }
        });
        (s, base, oido)
    }

    /// Lo que se deja pasar para ver que no ocurre nada.
    fn un_rato(s: &mut State) {
        let tope = Instant::now() + Duration::from_secs(3);
        while Instant::now() < tope {
            runtime::poll(s, 0.0, &mut Tx::default());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn hasta(s: &mut State, que: impl Fn(&State) -> bool) -> bool {
        let tope = Instant::now() + Duration::from_secs(20);
        while !que(s) && Instant::now() < tope {
            runtime::poll(s, 0.0, &mut Tx::default());
            std::thread::sleep(Duration::from_millis(5));
        }
        que(s)
    }

    /// Al quedarse quieta se mira lo que ha escrito ella, una vez. De lo que ha pulsado, nada.
    #[test]
    fn con_la_charla_quieta_se_mira_lo_que_ha_escrito() {
        let (mut s, base, oido) = app("quieta");
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "soy del Betis"));
        s.mensajes.push(Mensaje {
            elegido: true,
            ..Mensaje::nuevo(Rol::Usuario, "Descargar la primera")
        });
        s.mensajes
            .push(Mensaje::nuevo(Rol::Asistente, "¡Qué bien!"));
        cuando_calle(&mut s, Duration::ZERO);
        assert!(hasta(&mut s, |s| !queda(s)), "no se ha mirado");
        cuando_calle(&mut s, Duration::ZERO);
        un_rato(&mut s);
        let oido = oido.lock().expect("oído").clone();
        assert_eq!(oido.len(), 1, "{oido:?}");
        assert!(oido[0].contains("soy del Betis") && !oido[0].contains("Descargar"));
        let _ = std::fs::remove_dir_all(base);
    }

    /// Si vuelve a escribir, se deja: se mirará con lo siguiente. Y en privado, o si no quiere que recuerde, no se mira nunca.
    #[test]
    fn no_estorba_ni_mira_lo_privado() {
        let (mut s, base, oido) = app("privado");
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "soy del Betis"));
        cuando_calle(&mut s, Duration::ZERO);
        dejar(&mut s);
        un_rato(&mut s);
        assert!(oido.lock().expect("oído").is_empty() && queda(&s));
        let _ = std::fs::remove_dir_all(base);
        let (mut s, base, oido) = app("sin-permiso");
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "soy del Betis"));
        s.preferencias.que_recuerde = false;
        cuando_calle(&mut s, Duration::ZERO);
        s.preferencias.que_recuerde = true;
        cuando_calle(&mut s, Duration::ZERO);
        s.preferencias.privada = true;
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "y esto es un secreto"));
        cuando_calle(&mut s, Duration::ZERO);
        al_dejarla(&mut s);
        un_rato(&mut s);
        assert!(oido.lock().expect("oído").is_empty() && s.recuerda.pendientes.is_empty());
        let _ = std::fs::remove_dir_all(base);
    }

    /// Lo de la charla abierta se le pide en ella, con lo que ya tiene leído delante.
    #[test]
    fn lo_de_la_charla_abierta_se_pide_en_ella() {
        let (mut s, base, _) = app("en-ella");
        let oido: Arc<Mutex<Vec<(usize, bool)>>> = Arc::default();
        let suyo = oido.clone();
        crate::agente::pruebas::poner_a(&mut s, move |_, dichos, con| {
            let directo = matches!(con, Con::Directo(_));
            suyo.lock().expect("oído").push((dichos.len(), directo));
            Contesta {
                texto: r#"{"apunta":[],"quita":[]}"#.to_owned(),
                ..Contesta::default()
            }
        });
        apuntes::se_sabe(&mut s, Vec::new(), Vec::new());
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "soy del Betis"));
        s.mensajes
            .push(Mensaje::nuevo(Rol::Asistente, "¡Qué bien!"));
        s.directo.dichos = vec![
            Dicho::Persona("soy del Betis".to_owned()),
            Dicho::Asistente {
                texto: "¡Qué bien!".to_owned(),
                llamadas: Vec::new(),
            },
        ];
        cuando_calle(&mut s, Duration::ZERO);
        assert!(hasta(&mut s, |s| !queda(s)), "no se ha mirado");
        let oido = oido.lock().expect("oído").clone();
        assert!(
            matches!(oido[..], [(son, true)] if son >= 3),
            "una vez, y en la charla: {oido:?}"
        );
        assert_eq!(
            s.directo.dichos.len(),
            2,
            "en la charla no queda nada de esto"
        );
        let _ = std::fs::remove_dir_all(base);
    }

    /// Se estropea todo menos las conversaciones: lo que contó se saca de ellas y, mientras se mira, Undine sabe que lo está recuperando.
    #[test]
    fn si_se_pierde_el_cuaderno_vuelve_de_las_conversaciones() {
        let (mut s, base, oido) = app("rescate");
        apuntes::se_sabe(&mut s, Vec::new(), Vec::new());
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "soy del Betis"));
        al_enviar(&mut s);
        s.mensajes
            .push(Mensaje::nuevo(Rol::Asistente, "¡Qué bien!"));
        crate::conversaciones::guardar_ya(&mut s, true);
        crate::conversaciones::empezar_otra(&mut s);
        let _ = s.entorno.fin_de_la_fila().recv();
        let suyo = base.join("cuaderno-de-undine");
        for n in std::fs::read_dir(&suyo).expect("está").flatten() {
            std::fs::write(n.path(), "nada que se entienda").expect("estropea");
        }
        // Como al volver a abrir la app.
        s.recuerda = apuntes::Apuntados::default();
        apuntes::con_estos(
            &mut s,
            Apuntes::con_programa("/no/existe", base.join("apuntes")),
        );
        apuntes::preparar(&mut s);
        let espera = |s: &State| s.recuerda.rescatados.as_ref().is_some_and(|r| r.len() == 1);
        assert!(hasta(&mut s, espera), "{:?}", s.recuerda.rescatados);
        let dice = recuerdos::ya_se_sabe(&mut s).expect("ya se sabe");
        assert!(
            dice.contains("getting them back") && dice.contains("soy del Betis"),
            "{dice}"
        );
        esperar(&mut s, Duration::ZERO);
        assert!(
            hasta(&mut s, |s| !apuntes::recuperando(s)),
            "no se ha mirado"
        );
        assert!(oido.lock().expect("oído")[0].contains("soy del Betis"));
        let _ = std::fs::remove_dir_all(base);
    }

    /// Lo de un móvil puede ser de otra persona de la casa: si no se apunta ahora, tampoco se rescata otro día.
    #[test]
    fn lo_de_un_movil_no_se_marca_para_rescatarlo() {
        let (mut s, base, _) = app("del-movil");
        s.mensajes.push(Mensaje {
            desde_movil: true,
            ..Mensaje::nuevo(Rol::Usuario, "soy del Cádiz")
        });
        s.mensajes.push(Mensaje::nuevo(Rol::Asistente, "¡Anda!"));
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "soy del Betis"));
        al_enviar(&mut s);
        let marcados = |s: &State| s.mensajes.iter().map(|m| m.contado).collect::<Vec<_>>();
        assert_eq!(marcados(&s), [false, false, true]);
        s.preferencias.recuerda_en_el_movil = true;
        al_enviar(&mut s);
        assert_eq!(marcados(&s), [true, false, true]);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn de_una_charla_larga_se_mira_por_trozos() {
        let turnos: Vec<(bool, String)> = (0..50).map(|n| (n % 2 == 1, n.to_string())).collect();
        assert_eq!(trozo(&turnos), 20);
        assert_eq!(trozo(&turnos[40..]), 10);
    }

    /// Un corte mientras contesta tampoco se lo lleva, y en la misma charla no se le cuenta dos veces.
    #[test]
    fn lo_que_manda_queda_escrito_antes_de_que_conteste() {
        let (mut s, base, _) = app("al-enviar");
        apuntes::se_sabe(&mut s, Vec::new(), Vec::new());
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "soy del Racing"));
        crate::directo::empezar(&mut s, 0);
        assert!(crate::directo::en_marcha(&s), "aún no ha contestado");
        let _ = s.entorno.fin_de_la_fila().recv();
        let hay = std::fs::read_to_string(base.join("cuaderno-de-undine/cuaderno.json"));
        assert!(hay.expect("está").contains("soy del Racing"));
        let sabe = recuerdos::ya_se_sabe(&mut s).expect("ya se sabe");
        assert!(!sabe.contains("Racing"), "{sabe}");
        let _ = std::fs::remove_dir_all(base);
    }

    /// Ni aunque se cierre de golpe, sin despedirse: está en el disco desde que lo cuenta, y se va de ahí en cuanto se mira.
    #[test]
    fn lo_que_cuenta_esta_en_el_disco_hasta_que_se_mira() {
        let (mut s, base, _) = app("de-golpe");
        let escrito = || {
            let hay = std::fs::read_to_string(base.join("cuaderno-de-undine/cuaderno.json"));
            hay.unwrap_or_default()
        };
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "soy del Racing"));
        cuando_calle(&mut s, Duration::ZERO);
        let _ = s.entorno.fin_de_la_fila().recv();
        assert!(escrito().contains("soy del Racing"));
        assert!(hasta(&mut s, |s| !queda(s)), "no se ha mirado");
        assert!(!escrito().contains("soy del Racing"));
        s.preferencias.privada = true;
        s.mensajes.push(Mensaje::nuevo(Rol::Usuario, "un secreto"));
        cuando_calle(&mut s, Duration::ZERO);
        al_dejarla(&mut s);
        let _ = s.entorno.fin_de_la_fila().recv();
        assert!(!escrito().contains("un secreto"), "de lo privado, nada");
        let _ = std::fs::remove_dir_all(base);
    }

    /// Cerrar la app a mitad no pierde lo que ha contado: se le cuenta igual, y se mira la próxima vez.
    #[test]
    fn lo_que_no_dio_tiempo_a_mirar_vuelve_al_abrir_la_app() {
        let (mut s, base, _) = app("cierre");
        s.mensajes
            .push(Mensaje::nuevo(Rol::Usuario, "soy del Betis"));
        crate::conversaciones::al_salir(&mut s);
        apuntes::al_salir(&mut s);
        let _ = s.entorno.fin_de_la_fila().recv();
        let vieja = std::mem::take(&mut s);
        vieja.entorno.cierre()();
        let entorno = Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno");
        let mut s = State {
            entorno: entorno.con_llavero_en_memoria(),
            va_directo: true,
            ..State::default()
        };
        apuntes::con_estos(
            &mut s,
            Apuntes::con_programa("/no/existe", base.join("apuntes")),
        );
        apuntes::preparar(&mut s);
        assert!(hasta(&mut s, |s| apuntes::sabidos(s).is_some()));
        let dice = recuerdos::ya_se_sabe(&mut s).expect("ya se sabe");
        assert!(dice.contains("soy del Betis"), "{dice}");
        let _ = std::fs::remove_dir_all(base);
    }
}
