//! Lo que se ve cuando Tor no puede: un aviso por caída, antes de que salga nada, y con qué esperar a que vuelva. Quien
//! decide es [`undaload_sources::red_privada::Relevo`]; aquí se enseña lo que decide y se le dice que ya está enseñado.
//!
//! Solo con la búsqueda privada puesta. Apagada, nada de esto existe.

use undaload_sources::red_privada::Via;

use crate::avisos_del_mac::{AvisoDelMac, Destino};
use crate::errores::{Aviso, Lleva};
use crate::runtime;
use crate::state::{State, Tono};

/// ¿Se está yendo por la conexión normal porque Tor no puede?
pub fn por_la_normal(s: &State) -> bool {
    s.preferencias.privada && s.via == Via::Normal
}

/// Se ha dado a Tor por perdido, se ha decidido qué hacer o ha vuelto.
pub(crate) fn al_cambiar(s: &mut State, via: Via) {
    if !s.preferencias.privada {
        return;
    }
    let antes = std::mem::replace(&mut s.via, via);
    s.van_por_tor = match via {
        Via::Tor => Default::default(),
        _ => s.entorno.motores().las_que_van_por_tor(),
    };
    match via {
        Via::Avisando => {
            avisar(
                s,
                t!("Tor no responde. Sigo por tu conexión normal"),
                t!("En unos segundos las webs verán tu dirección. Tor se sigue intentando."),
                Some(Lleva::EsperarATor),
            );
            // Puesto ya, o mandado a macOS si está en otra cosa. Hasta aquí no ha salido nada, y el rato empieza ahora.
            s.entorno.infra().relevo().dicho();
        }
        Via::Normal => {
            quitar_el_de_antes(s);
            avisar(
                s,
                t!("Tor no responde: vas por tu conexión normal"),
                t!(
                    "Las webs ven tu dirección. En cuanto vuelva Tor, lo nuevo irá otra vez por él."
                ),
                Some(Lleva::EsperarATor),
            );
            runtime::preguntar_a_las_rendidas(s);
            crate::lista_de_virus::mirar(s);
        }
        // Lo ha dicho ella con el botón, y ya lo sabe.
        Via::Esperando if matches!(antes, Via::Avisando | Via::Normal) => quitar_el_de_antes(s),
        Via::Esperando if antes == Via::Tor => avisar(
            s,
            t!("Tor no responde. Se espera a que vuelva"),
            t!("Mientras, no sale nada. Lo elegiste así en Ajustes."),
            None,
        ),
        Via::Esperando => {}
        Via::Tor => {
            quitar_el_de_antes(s);
            if antes != Via::Tor {
                poner(
                    s,
                    Aviso {
                        texto: t!("Tor ha vuelto. Lo nuevo va otra vez por él").to_owned(),
                        detalle: String::new(),
                        tono: Tono::Bien,
                        hasta: None,
                        lleva: None,
                    },
                );
            }
        }
    }
    crate::navegador::puente::al_dia(s);
}

/// «Esperar a Tor». Se dice ya, sin aguardar a que lo cuente quien decide.
pub fn esperar(s: &mut State) {
    quitar_el_de_antes(s);
    s.entorno.infra().relevo().esperar();
    if matches!(s.via, Via::Avisando | Via::Normal) {
        al_cambiar(s, Via::Esperando);
    }
}

/// Lo que se hace si falla: parar y esperar, o avisar y seguir.
pub fn elegir(s: &mut State, esperar: bool) {
    runtime::preferir(s, |p| p.si_tor_falla_esperar = esperar);
    s.entorno.infra().relevo().si_falla_seguir(!esperar);
    crate::lista_de_virus::mirar(s);
}

/// Se ha encendido o apagado: lo de antes ya no cuenta.
pub(crate) fn olvidar(s: &mut State) {
    s.via = Via::Tor;
    s.van_por_tor = Default::default();
    quitar_el_de_antes(s);
}

fn avisar(s: &mut State, texto: &str, detalle: &str, lleva: Option<Lleva>) {
    poner(
        s,
        Aviso {
            texto: texto.to_owned(),
            detalle: detalle.to_owned(),
            tono: Tono::Ojo,
            hasta: None,
            lleva,
        },
    );
    // Con la app detrás o sin ventana. Lo puede leer cualquiera que pase: no dice qué se buscaba.
    let fuera = AvisoDelMac::nuevo("tor", texto, detalle, Destino::Privada);
    crate::sistema::avisar(s.permiso_avisos, &fuera);
}

/// Delante de lo que haya: los demás pueden esperar, y este tiene los segundos contados.
pub(crate) fn poner(s: &mut State, aviso: Aviso) {
    if let Some(antes) = s.aviso.replace(aviso) {
        s.avisos_detras.push_front(antes);
    }
}

fn es_de_tor(a: &Aviso) -> bool {
    a.lleva == Some(Lleva::EsperarATor)
}

fn quitar_el_de_antes(s: &mut State) {
    s.avisos_detras.retain(|a| !es_de_tor(a));
    if s.aviso.as_ref().is_some_and(es_de_tor) {
        s.pasar_aviso();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en_privado() -> State {
        let mut s = State::default();
        s.preferencias.privada = true;
        s
    }

    fn dice(s: &State) -> &str {
        s.aviso.as_ref().map_or("", |a| a.texto.as_str())
    }

    #[test]
    fn una_caida_se_dice_antes_y_se_puede_esperar() {
        let mut s = en_privado();
        s.avisar(
            Tono::Mal(crate::errores::Sujeto::LaApp),
            "Otra cosa que ha ido mal",
        );
        al_cambiar(&mut s, Via::Avisando);
        assert!(dice(&s).starts_with("Tor no responde. Sigo por tu conexión"));
        assert_eq!(s.aviso.as_ref().unwrap().lleva, Some(Lleva::EsperarATor));
        assert!(!por_la_normal(&s), "aún no");
        al_cambiar(&mut s, Via::Normal);
        assert!(por_la_normal(&s));
        assert!(dice(&s).contains("vas por tu conexión normal"));
        assert_eq!(
            s.avisos_detras.len(),
            1,
            "lo otro no se pierde, y de Tor hay uno"
        );
        al_cambiar(&mut s, Via::Tor);
        assert!(dice(&s).starts_with("Tor ha vuelto"));
        assert!(!por_la_normal(&s));
    }

    #[test]
    fn apagada_no_se_dice_nada_ni_se_cambia_nada() {
        for via in [Via::Avisando, Via::Normal, Via::Esperando] {
            let mut s = State::default();
            al_cambiar(&mut s, via);
            assert!(s.aviso.is_none() && s.via == Via::Tor && !por_la_normal(&s));
        }
    }

    fn se_lee(rt: &rune::Runtime<State>, que: &str) -> bool {
        let todo = rt.elements();
        todo.iter()
            .filter_map(|e| e.text.as_ref())
            .any(|t| t.contains(que))
    }

    /// Lo que va de unos a otros no puede ir por Tor, y se lee antes de descargarlo. Con la búsqueda privada apagada, ni una
    /// palabra.
    #[test]
    fn en_los_resultados_se_dice_que_no_puede_ir_por_tor() {
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), rune::Env::default());
        let (_, resultados) = crate::escenas::ESCENAS
            .iter()
            .find(|e| e.0 == "resultados")
            .expect("está");
        resultados(&mut rt.state);
        rt.state.tor = undaload_sources::EstadoTor::Lista;
        for privada in [false, true] {
            rt.state.preferencias.privada = privada;
            rt.frame(0.0);
            rt.frame(1.0);
            assert_eq!(
                se_lee(&rt, "Los torrents y eD2k no pueden ir por Tor"),
                privada
            );
            assert_eq!(se_lee(&rt, "Tor"), privada);
        }
    }

    /// Lo que dice Ajustes de cómo va Tor es lo que está haciendo la app, y no contradice lo elegido debajo.
    #[test]
    fn en_ajustes_se_dice_lo_que_hace_con_lo_elegido() {
        use undaload_sources::EstadoTor::{Fallo, Lista, Volviendo};
        const ESPERAN: &str = "las búsquedas esperan";
        const SEGUIRE: &str = "si tarda, te aviso y sigo por tu conexión";
        const YA_VA: &str = "En unos segundos sigo por tu conexión normal";
        const NADA_SALE: &str = "no sale nada hasta que vuelva";
        const POR_LA_NORMAL: &str = "vas por tu conexión normal";
        const SIN_RED: &str = "Este Mac no tiene conexión";
        let fallo = || Fallo("no ha podido conectar".to_owned());
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 5_000.0), rune::Env::default());
        for (tor, via, esperar, sin_red, dice) in [
            (fallo(), Via::Tor, false, false, SEGUIRE),
            (fallo(), Via::Tor, true, false, ESPERAN),
            (fallo(), Via::Avisando, false, false, YA_VA),
            (Volviendo, Via::Avisando, false, false, YA_VA),
            (fallo(), Via::Normal, false, false, POR_LA_NORMAL),
            (fallo(), Via::Esperando, true, false, NADA_SALE),
            // «Esperar a Tor», pulsado con «Seguir por mi conexión» elegido.
            (fallo(), Via::Esperando, false, false, NADA_SALE),
            (fallo(), Via::Tor, false, true, SIN_RED),
            (Lista, Via::Tor, false, false, "Si falla, te aviso y sigo"),
        ] {
            let caso = format!("{tor:?} {via:?}, esperar {esperar}, sin red {sin_red}");
            let s = &mut rt.state;
            s.preferencias.privada = true;
            s.preferencias.si_tor_falla_esperar = esperar;
            (s.tor, s.via, s.sin_red) = (tor, via, sin_red);
            crate::vista::ajustes::abrir_la_privada(s);
            rt.frame(0.0);
            rt.frame(1.0);
            for uno in [
                ESPERAN,
                SEGUIRE,
                YA_VA,
                NADA_SALE,
                POR_LA_NORMAL,
                SIN_RED,
                dice,
            ] {
                assert_eq!(se_lee(&rt, uno), uno == dice, "{caso}: «{uno}»");
            }
        }
    }

    /// Lo que se descarga solo se dice a la vista, y solo lo que tenga puesto.
    #[test]
    fn en_ajustes_se_nombra_lo_que_entra_solo() {
        use crate::canales::{Canal, Regla};
        const TODOS: [&str; 6] = [
            "Los torrents de la carpeta vigilada van por tu conexión normal",
            "Los torrents de la API de qBittorrent van por tu conexión normal",
            "Los torrents de los canales que sigues van por tu conexión normal",
            "Los torrents de los canales que sigues y la carpeta vigilada van por tu conexión normal",
            "Los torrents de las series que sigues van por tu conexión normal",
            "Los torrents de la carpeta vigilada y la API de qBittorrent van por tu conexión normal",
        ];
        let canal = |bajar| Canal {
            id: "c1".into(),
            nombre: "Faros".into(),
            regla: Regla::default(),
            bajar,
            ..Canal::default()
        };
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 5_000.0), rune::Env::default());
        for (privada, canales, vigilar, api, series, dice) in [
            (true, vec![], false, false, false, None),
            // Un canal que solo avisa no descarga nada solo.
            (true, vec![canal(false)], false, false, false, None),
            (true, vec![], true, false, false, Some(TODOS[0])),
            (true, vec![], false, true, false, Some(TODOS[1])),
            (true, vec![canal(true)], false, false, false, Some(TODOS[2])),
            (true, vec![canal(true)], true, false, false, Some(TODOS[3])),
            (true, vec![], false, false, true, Some(TODOS[4])),
            (true, vec![], true, true, false, Some(TODOS[5])),
            (false, vec![canal(true)], true, true, true, None),
        ] {
            let caso = format!("{privada} {} {vigilar} {api} {series}", canales.len());
            let s = &mut rt.state;
            s.preferencias.privada = privada;
            s.preferencias.canales = canales;
            s.preferencias.vigilar = vigilar;
            s.preferencias.series = vec!["Faro".into()];
            s.preferencias.bajar_series = series;
            s.casa.recuerdo.api_qb_local = api;
            s.tor = undaload_sources::EstadoTor::Lista;
            crate::vista::ajustes::abrir_la_privada(s);
            rt.frame(0.0);
            rt.frame(1.0);
            for uno in TODOS {
                assert_eq!(se_lee(&rt, uno), Some(uno) == dice, "{caso}: «{uno}»");
            }
        }
    }

    /// El ajuste y lo que lo cuenta solo están con la búsqueda privada puesta.
    #[test]
    fn el_ajuste_solo_se_ve_con_ella_puesta() {
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 5_000.0), rune::Env::default());
        for privada in [false, true] {
            rt.state.preferencias.privada = privada;
            rt.state.tor = undaload_sources::EstadoTor::Lista;
            crate::vista::ajustes::abrir_la_privada(&mut rt.state);
            rt.frame(0.0);
            rt.frame(1.0);
            assert_eq!(rt.find("ajuste-si-tor-falla-trigger").is_some(), privada);
            for suyo in ["Si Tor falla", "te aviso y sigo por tu conexión"] {
                assert_eq!(se_lee(&rt, suyo), privada, "{suyo}");
            }
            assert!(!se_lee(&rt, "Tor no responde"));
        }
    }

    /// Con la búsqueda privada puesta todo se mira y se baja por Tor, venga del navegador o pegado a mano. Un torrent lo dice
    /// antes de que se añada, y no se añade solo.
    #[test]
    fn en_privado_todo_nace_por_tor_venga_de_donde_venga() {
        use crate::navegador::puente;
        use crate::state::Dialogo;
        use undaload_navega::dicho::Por;
        const IMAN: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Una";
        const ARCHIVO: &str = "https://faro.example/faro.zip";
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), rune::Env::default());
        rt.frame(0.0);
        for (por, enlace, nace, dice) in [
            (Por::Tor, ARCHIVO, true, Some("Va por Tor")),
            (
                Por::Tor,
                IMAN,
                true,
                Some("Esto no puede ir por Tor: sale con tu conexión"),
            ),
            (Por::Normal, ARCHIVO, false, None),
            (Por::Normal, IMAN, false, None),
        ] {
            rt.state.preferencias.privada = por == Por::Tor;
            rt.state.entorno.motores().cierre().cerrar(por == Por::Tor);
            (rt.state.dialogo, rt.state.pagina) = (None, None);
            rt.state.largo_enlace = 0;
            let _ordenes = puente::de_mentira(&mut rt.state, por.clone());
            puente::bajar(&mut rt.state, vec![enlace.to_owned()]);
            assert_eq!(rt.state.entorno.motores().va_por_tor(), nace);
            assert!(rt.state.altas.is_empty(), "no se añade solo");
            rt.frame(0.0);
            rt.frame(1.0);
            for uno in ["Va por Tor", "Esto no puede ir por Tor"] {
                let toca = dice.is_some_and(|d| d.starts_with(uno));
                assert_eq!(se_lee(&rt, uno), toca, "{por:?} {enlace}: {uno}");
            }
            if let Some(p) = &rt.state.pagina {
                assert_eq!(p.modo.por_tor, nace);
            }
            (rt.state.dialogo, rt.state.pagina) = (None, None);
            rt.state.largo_enlace = 0;
            rt.state.abrir(Dialogo::Anadir {
                texto: rune::TextEdit::new(ARCHIVO),
                carpeta: None,
            });
            crate::paginas::al_escribir(&mut rt.state);
            let a_mano = rt.state.pagina.as_ref().map(|p| p.modo.por_tor);
            assert_eq!(a_mano, Some(nace), "{por:?}: pegado a mano");
        }
    }
}
