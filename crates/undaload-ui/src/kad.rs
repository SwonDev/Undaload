//! Kad en una búsqueda privada. Va por UDP y por Tor no puede: no se le pregunta sin decirlo. Al final de los resultados
//! se ofrece, por la conexión de la persona, y se puede dejar dicho para las siguientes.
//!
//! Fuera de la búsqueda privada va junto con lo demás de eD2k, y nada de esto se usa.

use std::sync::atomic::Ordering;
use std::sync::mpsc::channel;
use std::time::Duration;

use undaload_engines::manager::PorDondeEd2k;
use undaload_sources::SourceKind;
use undaload_sources::red_privada::Via;

use crate::consultor::{self, TandaEd2k};
use crate::runtime::{self, Evento};
use crate::state::{Busqueda, KadAparte, Respuesta, State};

/// ¿Podría preguntársele? Con una VPN o un proxy no va, y sin haber bajado nunca nada tampoco va fuera de la privada.
fn puede(s: &State) -> bool {
    s.preferencias.ed2k
        && !s.preferencias.sale_por_algo()
        && !s.entorno.motores().red_por_estrenar()
}

fn esta(s: &mut State, id: u64) -> Option<&mut Busqueda> {
    s.busqueda.as_mut().filter(|b| b.id == id)
}

/// Acaba de empezar una búsqueda.
pub(crate) fn al_buscar(s: &mut State) {
    // Si Tor no puede y ya se ha dicho, eD2k va como siempre y él también.
    let puede = puede(s) && s.via != Via::Normal;
    let Some(b) = &mut s.busqueda else { return };
    if b.privada && puede && b.fuentes.iter().any(|(k, _)| *k == SourceKind::Ed2k) {
        b.kad = KadAparte::Falta;
        if s.preferencias.kad_en_privado {
            preguntar(s);
        }
    }
}

/// Ya se sabe por dónde ha ido lo demás de eD2k.
pub(crate) fn fue_por(s: &mut State, id: u64, por: PorDondeEd2k) {
    let puede = puede(s);
    let Some(b) = esta(s, id) else { return };
    b.kad = match (por, b.kad) {
        (PorDondeEd2k::LaNormal, KadAparte::Falta) => KadAparte::NoToca,
        (PorDondeEd2k::Tor, KadAparte::NoToca) if puede => KadAparte::Falta,
        (_, como_estaba) => como_estaba,
    };
}

/// «Buscar también allí por mi conexión».
pub(crate) fn preguntar(s: &mut State) {
    let Some(b) = &mut s.busqueda else { return };
    if !matches!(b.kad, KadAparte::Falta | KadAparte::Fallo) {
        return;
    }
    b.kad = KadAparte::Preguntando;
    let (id, texto, categoria, filtros) = (b.id, b.texto.clone(), b.categoria, b.filtros.clone());
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let vigente = s.entorno.vigente();
    vigente.store(id, Ordering::Relaxed);
    s.entorno.lanzar(async move {
        let consulta = undaload_sources::rank::consulta_para_fuentes(&texto, categoria);
        let (envia, recibe) = channel();
        let parcial = buzon.clone();
        let lectura = tokio::task::spawn_blocking(move || {
            for dados in recibe {
                parcial.enviar(Evento::DeKad {
                    busqueda: id,
                    tanda: consultor::preparar_ed2k(dados, &texto, categoria, &filtros),
                });
            }
        });
        let clases = consultor::clases_de(categoria);
        let buscar = motores.buscar_solo_en_kad(&consulta, clases, move |dados| {
            let _ = envia.send(dados);
        });
        let otra = async {
            while vigente.load(Ordering::Relaxed) == id {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        };
        let bien = tokio::select! {
            fin = buscar => fin.is_ok(),
            () = otra => return,
        };
        let _ = lectura.await;
        buzon.enviar(Evento::FinDeKad(id, bien));
    });
}

pub(crate) fn llega(s: &mut State, id: u64, tanda: TandaEd2k) {
    if let Some(b) = esta(s, id) {
        b.poner_lo_de_kad(tanda);
        contar(b);
        s.marcar_reordenar();
    }
}

pub(crate) fn acaba(s: &mut State, id: u64, bien: bool) {
    if let Some(b) = esta(s, id) {
        b.kad = if bien {
            KadAparte::Hecho
        } else {
            KadAparte::Fallo
        };
        s.marcar_reordenar();
    }
}

/// Lo de Kad cuenta como de eD2k, si los servidores ya habían acabado.
fn contar(b: &mut Busqueda) {
    let suyas = b.brutos.iter();
    let suyas = suyas.filter(|r| r.hit.source == SourceKind::Ed2k).count();
    for (kind, respuesta) in &mut b.fuentes {
        if *kind == SourceKind::Ed2k && matches!(respuesta, Respuesta::Lista(_)) {
            *respuesta = Respuesta::Lista(suyas);
        }
    }
}

/// Que las siguientes búsquedas privadas le pregunten sin tener que pedirlo, o que dejen de hacerlo.
pub(crate) fn recordar(s: &mut State, siempre: bool) {
    runtime::preferir(s, |p| p.kad_en_privado = siempre);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::SinPreguntar;
    use undaload_engines::amule::ResultadoEd2k;

    fn privada() -> State {
        let mut s = State::default();
        // Con la red privada sin montar, nada sale de verdad en esta prueba.
        s.entorno.infra().privada(true);
        s.preferencias.privada = true;
        s.preferencias.ed2k = true;
        s
    }

    fn buscada(s: &mut State) -> &Busqueda {
        runtime::lanzar(s, "gutenberg", Default::default()).expect("busca");
        s.busqueda.as_ref().expect("búsqueda")
    }

    fn dado(hash: &str, gente: u64) -> ResultadoEd2k {
        ResultadoEd2k {
            enlace: format!("ed2k://|file|Metropolis.1927.mkv|700000000|{hash}|/"),
            hash: hash.to_owned(),
            nombre: "Metropolis.1927.mkv".to_owned(),
            tamano: 700_000_000,
            fuentes: Some(gente),
            completas: 1,
            otros_nombres: Vec::new(),
            aviso: None,
        }
    }

    #[test]
    fn en_privado_ed2k_participa_y_kad_no_sin_pedirlo() {
        let mut s = privada();
        let b = buscada(&mut s);
        assert!(b.fuentes.iter().any(|(k, _)| *k == SourceKind::Ed2k));
        assert_eq!(b.kad, KadAparte::Falta, "se dice, y no se pregunta");
        s.preferencias.kad_en_privado = true;
        assert_eq!(buscada(&mut s).kad, KadAparte::Preguntando);
    }

    #[test]
    fn fuera_de_la_privada_no_se_dice_nada() {
        let mut s = State::default();
        s.preferencias.ed2k = true;
        // Lo que se recuerda es solo para las privadas.
        s.preferencias.kad_en_privado = true;
        assert_eq!(buscada(&mut s).kad, KadAparte::NoToca);
    }

    #[test]
    fn con_una_vpn_o_sin_ed2k_no_se_ofrece() {
        let casos: [fn(&mut State); 3] = [
            |s| s.preferencias.interfaz = "utun9".into(),
            |s| s.preferencias.proxy.encendido = true,
            |s| s.preferencias.ed2k = false,
        ];
        for prepara in casos {
            let mut s = privada();
            prepara(&mut s);
            assert_eq!(buscada(&mut s).kad, KadAparte::NoToca);
            preguntar(&mut s);
            let b = s.busqueda.as_ref().expect("búsqueda");
            assert_eq!(b.kad, KadAparte::NoToca, "ni a mano");
            assert!(
                b.sin_preguntar
                    .iter()
                    .all(|(k, por)| { *k != SourceKind::Ed2k || *por != SinPreguntar::PorLaVpn })
            );
        }
    }

    #[test]
    fn si_se_sigue_por_la_normal_ya_va_incluido() {
        let mut s = privada();
        s.via = Via::Normal;
        assert_eq!(buscada(&mut s).kad, KadAparte::NoToca);
        // Tor ha vuelto antes de que saliera: ha ido por él, y falta Kad.
        let id = s.busqueda.as_ref().expect("búsqueda").id;
        fue_por(&mut s, id, PorDondeEd2k::Tor);
        assert_eq!(s.busqueda.as_ref().expect("b").kad, KadAparte::Falta);
        fue_por(&mut s, id, PorDondeEd2k::LaNormal);
        assert_eq!(s.busqueda.as_ref().expect("b").kad, KadAparte::NoToca);
        fue_por(&mut s, id + 1, PorDondeEd2k::Tor);
        assert_eq!(s.busqueda.as_ref().expect("b").kad, KadAparte::NoToca);
    }

    /// Lo que ya ha dado un servidor sabe más de su gente: Kad añade, y no lo cambia.
    #[test]
    fn lo_de_kad_se_suma_a_lo_de_los_servidores() {
        let mut s = privada();
        let id = buscada(&mut s).id;
        let tanda =
            |dados| consultor::preparar_ed2k(dados, "metropolis", None, &Default::default());
        let (a, b) = ("aa".repeat(16), "bb".repeat(16));
        let gente = |s: &State| {
            let b = s.busqueda.as_ref().expect("búsqueda");
            let mut hay: Vec<_> = b.brutos.iter().map(|r| r.hit.seeders).collect();
            hay.sort();
            hay
        };
        esta(&mut s, id)
            .expect("búsqueda")
            .poner_al_dia(tanda(vec![dado(&a, 40)]));
        llega(&mut s, id, tanda(vec![dado(&a, 2), dado(&b, 3)]));
        assert_eq!(gente(&s), [Some(3), Some(40)]);
        // Lo suyo sí lo pone al día.
        llega(&mut s, id, tanda(vec![dado(&b, 7)]));
        assert_eq!(gente(&s), [Some(7), Some(40)]);
        // Y si después lo da un servidor, manda él.
        esta(&mut s, id)
            .expect("búsqueda")
            .poner_al_dia(tanda(vec![dado(&b, 12)]));
        llega(&mut s, id, tanda(vec![dado(&b, 1)]));
        assert_eq!(gente(&s), [Some(12), Some(40)]);
        acaba(&mut s, id, false);
        assert_eq!(s.busqueda.as_ref().expect("b").kad, KadAparte::Fallo);
    }
}
