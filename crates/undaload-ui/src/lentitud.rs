//! Por qué va lenta una descarga, en una frase. Lo que se dice está medido: que haya un límite o una VPN no basta, tiene
//! que ser lo que la frena. Si no se sabe, no se dice nada.
//!
//! Lo preguntan aquí la fila, la ficha y el asistente. Cómo está la conexión en general lo cuenta [`crate::conexion`].

use std::collections::HashMap;
use std::time::{Duration, Instant};

use undaload_engines::linea::Respiro;
use undaload_engines::manager::{Freno, Frenos};
use undaload_engines::rqbit::RED_POR_ELEGIR;
use undaload_engines::{EngineKind, Transferencia};

use crate::conexion::{self, SERVIDOR_LENTO};
use crate::formato;
use crate::runtime::Evento;
use crate::state::{Fila, Puertos, State};

/// Por debajo de esto, una que comparten otros va despacio.
const DESPACIO: u64 = 500_000;
/// Hasta aquí, poca gente. La misma cuenta que en los resultados.
const POCOS: u32 = 4;
/// Con esta parte de un tope ya va pegada a él: los motores no lo apuran del todo.
const PEGADA: f64 = 0.8;
/// Lo que tiene que llevar bajando algún torrent para que no haber recibido a nadie diga algo.
const RATO_SIN_NADIE: Duration = Duration::from_secs(10 * 60);
/// Lo que tiene que durar para decirlo, o para dejar de decirlo.
const CONSTA: Duration = Duration::from_secs(6);

/// Lo que la frena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Causa {
    /// El límite que se le ha puesto a ella.
    SuLimite,
    /// El de todas.
    Limite,
    /// El horario de ir despacio.
    Horario,
    Tranquilo,
    /// El disco no escribe más deprisa.
    Disco,
    /// Otro programa o alguien de casa usa la conexión.
    DejaSitio,
    /// Los que la tienen no la mandan todavía: hay otros delante.
    EnSuCola,
    PocaGente,
    /// Hay poca, y otros no pueden llegar a este Mac.
    SinPuertos,
    /// Hay poca, y por la VPN elegida no ha llegado nadie.
    SinPuertosEnLaVpn,
    /// Su web.
    Fuente,
}

/// Lo que se va viendo de cada una.
#[derive(Clone, Copy, Debug)]
pub struct Vista {
    vista: Option<Causa>,
    desde: Instant,
    dicha: Option<Causa>,
}

/// Lo medido fuera de la interfaz, y lo que se ha sacado de ello.
#[derive(Debug, Default)]
pub struct Lentitud {
    pub frenos: Frenos,
    /// Desde cuándo baja algún torrent sin parar.
    con_torrents: Option<Instant>,
    /// Ya hay quien vuelva a mirar cuando toque.
    avisado: bool,
    de: HashMap<String, Vista>,
}

/// Lo que se dice ahora de `id`.
#[must_use]
pub fn causa(s: &State, id: &str) -> Option<Causa> {
    s.lentitud.de.get(id)?.dicha
}

/// Pone al día lo que se dice. Una causa que va y viene no se dice.
pub(crate) fn mirar(s: &mut State, ahora: Instant) {
    let mut de = std::mem::take(&mut s.lentitud.de);
    let bajan: Vec<&Transferencia> = conexion::activas(s).collect();
    de.retain(|id, _| bajan.iter().any(|t| t.infohash == *id));
    let con_torrents = bajan
        .iter()
        .any(|t| t.motor == EngineKind::Rqbit)
        .then(|| s.lentitud.con_torrents.unwrap_or(ahora));
    let nadie_llega = s.lentitud.frenos.nadie_llega
        && con_torrents.is_some_and(|d| ahora.duration_since(d) >= RATO_SIN_NADIE);
    for t in &bajan {
        let vista = la_que_es(s, t, nadie_llega);
        let suya = de.entry(t.infohash.clone()).or_insert(Vista {
            vista,
            desde: ahora,
            dicha: None,
        });
        if suya.vista != vista {
            (suya.vista, suya.desde) = (vista, ahora);
        }
        if ahora.duration_since(suya.desde) >= CONSTA {
            suya.dicha = vista;
        }
    }
    // Una parada en una cola no cambia nada, y sin cambios nadie volvería a preguntar.
    let falta = de.values().any(|v| v.vista != v.dicha);
    s.lentitud.de = de;
    s.lentitud.con_torrents = con_torrents;
    if falta && !std::mem::replace(&mut s.lentitud.avisado, true) {
        let buzon = s.entorno.buzon();
        s.entorno.lanzar(async move {
            tokio::time::sleep(CONSTA).await;
            buzon.enviar(Evento::Lentitud);
        });
    }
}

/// Ha pasado el rato que había que esperar.
pub(crate) fn otra_vez(s: &mut State) {
    s.lentitud.avisado = false;
    mirar(s, Instant::now());
}

/// De lo que se puede asegurar, lo primero que la frena.
fn la_que_es(s: &State, t: &Transferencia, nadie_llega: bool) -> Option<Causa> {
    let v = t.velocidad.unwrap_or(0);
    let de_otros = matches!(t.motor, EngineKind::Rqbit | EngineKind::Amule);
    let gente = t.pares.unwrap_or(0);
    if v == 0 {
        // Sin nadie ya lo dice su fila. En eD2k se sabe además si la tienen y no toca aún.
        let enviando = s.ed2k.get(&t.infohash).and_then(|d| d.enviando);
        return (t.motor == EngineKind::Amule && gente > 0 && enviando == Some(0))
            .then_some(Causa::EnSuCola);
    }
    let pegada = |v: u64, tope: u64| v as f64 >= tope as f64 * PEGADA;
    let Freno { limite, disco } = s
        .lentitud
        .frenos
        .de
        .get(&t.infohash)
        .copied()
        .unwrap_or_default();
    if limite.is_some_and(|l| pegada(v, u64::from(l.get()))) {
        return Some(Causa::SuLimite);
    }
    let entre_todas = conexion::activas(s).filter_map(|t| t.velocidad).sum();
    if let Some((tope, freno)) = conexion::freno(s)
        && tope.is_some_and(|tope| pegada(entre_todas, tope))
    {
        return Some(match freno {
            conexion::Freno::Limite => Causa::Limite,
            conexion::Freno::Horario => Causa::Horario,
            conexion::Freno::Tranquilo => Causa::Tranquilo,
        });
    }
    if disco {
        return Some(Causa::Disco);
    }
    if s.respiro == Respiro::DejaSitio {
        return Some(Causa::DejaSitio);
    }
    if de_otros {
        return (v < DESPACIO && (1..=POCOS).contains(&gente))
            .then(|| por_que_tan_pocos(s, t, nadie_llega));
    }
    // Con la línea llena, por esta u otras, no se puede echar la culpa a la web.
    (v < SERVIDOR_LENTO && s.respiro == Respiro::Libre).then_some(Causa::Fuente)
}

fn por_que_tan_pocos(s: &State, t: &Transferencia, nadie_llega: bool) -> Causa {
    let p = &s.preferencias;
    if !p.sale_por_algo() {
        let cerrados =
            !s.comprobando_puertos && s.puertos.as_ref().is_some_and(consta_que_no_llegan);
        return if cerrados {
            Causa::SinPuertos
        } else {
            Causa::PocaGente
        };
    }
    // Los del router no cuentan por una VPN: lo que se sabe es si ha llegado alguien.
    let por_vpn = !p.interfaz.is_empty() && p.interfaz != RED_POR_ELEGIR;
    if por_vpn && t.motor == EngineKind::Rqbit && nadie_llega {
        Causa::SinPuertosEnLaVpn
    } else {
        Causa::PocaGente
    }
}

/// ¿Se sabe que no llegan? No haber podido asegurar que lleguen es otra cosa.
fn consta_que_no_llegan(p: &Puertos) -> bool {
    !p.bien
        && (p.guia.is_some()
            || p.delante.is_some()
            || p.mudanza.is_some()
            || p.cortafuegos
            || p.partes.ocupado.is_some()
            || p.id_alta == Some(false))
}

/// Con pocas palabras, para su fila.
#[must_use]
pub fn en_corto(s: &State, f: &Fila) -> Option<String> {
    let dicho = match causa(s, &f.id)? {
        Causa::SuLimite => t!("tiene un límite puesto"),
        Causa::Limite => t!("va a tu límite"),
        Causa::Horario => t!("va despacio por tu horario"),
        Causa::Tranquilo => t!("va despacio por el modo tranquilo"),
        Causa::Disco => t!("el disco no escribe más deprisa"),
        Causa::DejaSitio => t!("deja sitio a otros de tu red"),
        Causa::EnSuCola => t!("esperando turno con quienes la tienen"),
        Causa::PocaGente => t!("la comparte poca gente"),
        Causa::SinPuertos => t!("poca gente, y otros no llegan a tu Mac"),
        Causa::SinPuertosEnLaVpn => t!("poca gente, y por tu VPN no llega nadie"),
        Causa::Fuente => t!("su web la envía despacio"),
    };
    Some(dicho.to_owned())
}

/// Entera, para su ficha.
#[must_use]
pub fn frase(s: &State, f: &Fila) -> Option<String> {
    let suyo = s.lentitud.frenos.de.get(&f.id).and_then(|f| f.limite);
    let general = conexion::freno(s).and_then(|(tope, _)| tope);
    let gente = f.pares.unwrap_or(0);
    // Va pegada a él: si se acaba de quitar, lo que lleva es lo que había.
    let tope = |puesto: Option<u64>| formato::tope(puesto.or(f.velocidad).unwrap_or(0));
    Some(match causa(s, &f.id)? {
        Causa::SuLimite => {
            let tope = tope(suyo.map(|l| u64::from(l.get())));
            tf!("Va todo lo deprisa que deja el límite que le pusiste, {tope}.")
        }
        Causa::Limite => {
            let tope = tope(general);
            tf!("Va todo lo deprisa que deja tu límite de descarga, {tope}.")
        }
        Causa::Horario => tf!(
            "Va despacio por el horario que elegiste en Ajustes, «{}».",
            s.preferencias.nombre_del_horario()
        ),
        Causa::Tranquilo => t!("Va despacio porque tienes puesto el modo tranquilo.").to_owned(),
        Causa::Disco => {
            t!("Llega más deprisa de lo que el disco puede escribir: no depende de tu conexión.")
                .to_owned()
        }
        Causa::DejaSitio => t!(
            "Otro programa o alguien de casa está usando tu conexión, y le deja sitio. Volverá sola a toda velocidad."
        )
        .to_owned(),
        Causa::EnSuCola => match gente {
            1 => t!("La tiene una persona, que ahora se la está mandando a otros: espera su turno.").to_owned(),
            _ => tf!("La tienen {gente} personas, que ahora se la están mandando a otros: espera su turno."),
        },
        Causa::PocaGente => match gente {
            1 => t!("Solo la comparte una persona: no puede ir más deprisa que ella.").to_owned(),
            _ => tf!("Solo la comparten {gente} personas: no puede ir más deprisa que ellas."),
        },
        Causa::SinPuertos => t!("La comparte poca gente, y otros no pueden conectar con tu Mac.").to_owned(),
        Causa::SinPuertosEnLaVpn => t!(
            "La comparte poca gente, y por la VPN que elegiste no ha conseguido llegar nadie a tu Mac."
        )
        .to_owned(),
        Causa::Fuente => t!("La web de la que sale la envía despacio: no depende de tu conexión.").to_owned(),
    })
}

/// Para el asistente: palabras de la app, sin nombres ni cifras.
#[must_use]
pub fn para_el_modelo(s: &State, id: &str) -> Option<&'static str> {
    Some(match causa(s, id)? {
        Causa::SuLimite => "la persona le puso un límite de velocidad a esta descarga",
        Causa::Limite => "la persona tiene puesto un límite de bajada para todas",
        Causa::Horario => "por el horario de ir despacio que eligió la persona",
        Causa::Tranquilo => "está puesto el modo tranquilo",
        Causa::Disco => "el disco no puede escribir más deprisa",
        Causa::DejaSitio => "otro programa o alguien de casa está usando la conexión",
        Causa::EnSuCola => "quienes la tienen se la están mandando a otros: espera su turno",
        Causa::PocaGente => "la comparte muy poca gente",
        Causa::SinPuertos => "la comparte poca gente y otros no pueden conectar con este Mac",
        Causa::SinPuertosEnLaVpn => {
            "la comparte poca gente y por la VPN elegida no llega nadie a este Mac"
        }
        Causa::Fuente => "la web de la que sale la envía despacio",
    })
}

/// Una que ya consta, para las escenas y las pruebas.
pub(crate) fn de_muestra(s: &mut State, id: &str, causa: Causa) {
    let suya = Vista {
        vista: Some(causa),
        desde: Instant::now(),
        dicha: Some(causa),
    };
    s.lentitud.de.insert(id.to_owned(), suya);
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use undaload_engines::EstadoDescarga;

    use super::*;
    use crate::descarga::{self, Hueco};

    fn una(motor: EngineKind, velocidad: u64, pares: Option<u32>) -> Transferencia {
        Transferencia {
            infohash: "a".into(),
            nombre: "Sintel.mkv".into(),
            progreso: 10.0,
            estado: EstadoDescarga::Descargando,
            tamano: Some(4_000_000_000),
            motor,
            velocidad: Some(velocidad),
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares,
            comprobando: false,
        }
    }

    fn con(t: Transferencia) -> State {
        State {
            transferencias: vec![t],
            ..State::default()
        }
    }

    fn ve(s: &State) -> Option<Causa> {
        la_que_es(s, &s.transferencias[0], false)
    }

    fn cerrados() -> Option<Puertos> {
        Some(Puertos {
            bien: false,
            texto: String::new(),
            guia: None,
            falta_permiso: None,
            id_alta: Some(false),
            mudanza: None,
            filtrada: false,
            cortafuegos: false,
            delante: None,
            partes: crate::state::Partes {
                torrents: crate::state::Llegan::No,
                ..Default::default()
            },
        })
    }

    /// Que esté puesto no es que frene: tiene que ir pegada a él.
    #[test]
    fn un_limite_solo_cuenta_si_va_pegada_a_el() {
        let mut s = con(una(EngineKind::Rqbit, 480 * 1024, Some(40)));
        s.preferencias.bajada_kib = 500;
        assert_eq!(ve(&s), Some(Causa::Limite));
        s.preferencias.bajada_kib = 5000;
        assert_eq!(ve(&s), None, "hay gente y el límite no la toca");
        let suyo = Freno {
            limite: NonZeroU32::new(500 * 1024),
            disco: false,
        };
        s.lentitud.frenos.de.insert("a".into(), suyo);
        assert_eq!(ve(&s), Some(Causa::SuLimite));
        // El de todas se mira con lo que bajan entre todas.
        s.lentitud.frenos.de.clear();
        s.preferencias.bajada_kib = 1000;
        assert_eq!(ve(&s), None);
        let otra = Transferencia {
            infohash: "b".into(),
            ..una(EngineKind::Directa, 500 * 1024, None)
        };
        s.transferencias.push(otra);
        assert_eq!(ve(&s), Some(Causa::Limite));
    }

    #[test]
    fn con_poca_gente_se_dice_y_los_puertos_solo_si_estan_cerrados() {
        let mut s = con(una(EngineKind::Rqbit, 90_000, Some(2)));
        assert_eq!(ve(&s), Some(Causa::PocaGente));
        s.puertos = cerrados();
        assert_eq!(ve(&s), Some(Causa::SinPuertos));
        s.comprobando_puertos = true;
        assert_eq!(ve(&s), Some(Causa::PocaGente), "aún no se sabe");
        s.comprobando_puertos = false;
        s.puertos.as_mut().unwrap().id_alta = None;
        assert_eq!(ve(&s), Some(Causa::PocaGente), "no se pudo asegurar");
        s.puertos = cerrados();
        // Con mucha gente, o deprisa, no se dice nada.
        s.transferencias[0].pares = Some(30);
        assert_eq!(ve(&s), None);
        s.transferencias[0].pares = Some(2);
        s.transferencias[0].velocidad = Some(9_000_000);
        assert_eq!(ve(&s), None);
    }

    /// Con una VPN, los puertos del router no dicen nada, y tenerla tampoco.
    #[test]
    fn de_una_vpn_se_habla_si_no_ha_llegado_nadie_por_ella() {
        let mut s = con(una(EngineKind::Rqbit, 90_000, Some(2)));
        s.puertos = cerrados();
        s.preferencias.interfaz = "utun4".into();
        assert_eq!(ve(&s), Some(Causa::PocaGente));
        // La app llevaba rato abierta, pero sin ningún torrent: hasta los diez minutos con uno no dice nada.
        s.lentitud.frenos.nadie_llega = true;
        let inicio = Instant::now();
        mirar(&mut s, inicio);
        mirar(&mut s, inicio + CONSTA);
        assert_eq!(causa(&s, "a"), Some(Causa::PocaGente));
        mirar(&mut s, inicio + RATO_SIN_NADIE);
        mirar(&mut s, inicio + RATO_SIN_NADIE + CONSTA);
        assert_eq!(causa(&s, "a"), Some(Causa::SinPuertosEnLaVpn));
        // Si deja de haber, se vuelve a contar.
        s.transferencias[0].estado = EstadoDescarga::Pausada;
        mirar(&mut s, inicio + RATO_SIN_NADIE * 2);
        assert!(s.lentitud.con_torrents.is_none());
    }

    /// Una de eD2k en cola no cambia en nada: se tiene que decir aunque no llegue ninguna noticia.
    #[test]
    fn se_vuelve_a_mirar_aunque_nada_cambie() {
        let mut s = con(una(EngineKind::Amule, 0, Some(12)));
        let suyo = undaload_engines::amule::DeEd2k {
            fase: None,
            enviando: Some(0),
        };
        s.ed2k.insert("a".into(), suyo);
        mirar(&mut s, Instant::now());
        assert!(s.lentitud.avisado);
        s.lentitud.de.get_mut("a").unwrap().desde -= CONSTA;
        crate::runtime::aplicar(&mut s, Evento::Lentitud);
        assert_eq!(causa(&s, "a"), Some(Causa::EnSuCola));
        assert!(!s.lentitud.avisado, "ya no falta nada");
    }

    #[test]
    fn la_culpa_es_de_la_web_solo_si_la_linea_no_esta_llena() {
        let mut s = con(una(EngineKind::Directa, 40_000, None));
        assert_eq!(ve(&s), Some(Causa::Fuente));
        s.respiro = Respiro::SinCola;
        assert_eq!(ve(&s), None);
        s.respiro = Respiro::DejaSitio;
        assert_eq!(ve(&s), Some(Causa::DejaSitio));
        s.respiro = Respiro::Libre;
        let suyo = Freno {
            limite: None,
            disco: true,
        };
        s.lentitud.frenos.de.insert("a".into(), suyo);
        assert_eq!(ve(&s), Some(Causa::Disco));
    }

    #[test]
    fn en_ed2k_se_distingue_esperar_turno_de_que_no_haya_nadie() {
        let mut s = con(una(EngineKind::Amule, 0, Some(12)));
        assert_eq!(ve(&s), None, "no consta cuántos envían");
        let suyo = undaload_engines::amule::DeEd2k {
            fase: None,
            enviando: Some(0),
        };
        s.ed2k.insert("a".into(), suyo);
        assert_eq!(ve(&s), Some(Causa::EnSuCola));
        s.transferencias[0].pares = Some(0);
        assert_eq!(ve(&s), None);
    }

    /// Lo que dura un momento no se dice, y lo dicho no se quita por un momento.
    #[test]
    fn tiene_que_durar_para_decirse_y_para_callarse() {
        let mut s = con(una(EngineKind::Rqbit, 90_000, Some(2)));
        let inicio = Instant::now();
        mirar(&mut s, inicio);
        assert_eq!(causa(&s, "a"), None);
        mirar(&mut s, inicio + CONSTA);
        assert_eq!(causa(&s, "a"), Some(Causa::PocaGente));
        s.transferencias[0].pares = Some(9);
        mirar(&mut s, inicio + CONSTA + Duration::from_secs(1));
        assert_eq!(causa(&s, "a"), Some(Causa::PocaGente));
        mirar(&mut s, inicio + CONSTA * 3);
        assert_eq!(causa(&s, "a"), None);
        // De la que ya no baja no queda nada.
        s.transferencias[0].estado = EstadoDescarga::Pausada;
        mirar(&mut s, inicio + CONSTA * 4);
        assert!(s.lentitud.de.is_empty());
    }

    /// En su fila, salvo en la que tiene la ficha abierta: ahí va entera, y una vez.
    #[test]
    fn se_dice_una_vez_en_la_fila_o_en_la_ficha() {
        let mut s = con(una(EngineKind::Rqbit, 90_000, Some(2)));
        de_muestra(&mut s, "a", Causa::PocaGente);
        let f = s.fila_por_id("a").unwrap();
        let dicho = |s: &State, hueco| -> String {
            let frases = descarga::frases(s, &f, hueco);
            frases.into_iter().map(|f| f.texto).collect()
        };
        for hueco in [Hueco::Renglon, Hueco::Columna] {
            assert!(dicho(&s, hueco).contains("poca gente"), "{hueco:?}");
        }
        // Con otra ficha al lado solo cabría a medias.
        assert!(!dicho(&s, Hueco::Breve).contains("poca gente"));
        s.descarga_abierta = Some("a".into());
        for hueco in [Hueco::Renglon, Hueco::Columna, Hueco::Breve] {
            assert!(!dicho(&s, hueco).contains("poca gente"), "{hueco:?}");
        }
        assert!(frase(&s, &f).unwrap().contains("2 personas"));
    }

    #[test]
    fn todas_se_dicen_y_al_modelo_sin_nombres() {
        let todas = [
            Causa::SuLimite,
            Causa::Limite,
            Causa::Horario,
            Causa::Tranquilo,
            Causa::Disco,
            Causa::DejaSitio,
            Causa::EnSuCola,
            Causa::PocaGente,
            Causa::SinPuertos,
            Causa::SinPuertosEnLaVpn,
            Causa::Fuente,
        ];
        let mut s = con(una(EngineKind::Rqbit, 90_000, Some(1)));
        let f = s.fila_por_id("a").unwrap();
        for causa in todas {
            de_muestra(&mut s, "a", causa);
            assert!(frase(&s, &f).unwrap().ends_with('.'), "{causa:?}");
            assert!(!en_corto(&s, &f).unwrap().ends_with('.'), "{causa:?}");
            assert!(!para_el_modelo(&s, "a").unwrap().contains("Sintel"));
        }
    }
}
