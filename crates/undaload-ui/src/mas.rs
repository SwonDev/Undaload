//! Cuando una fuente da poco o se queda a medias: se le pregunta de otra manera, se le piden las páginas
//! siguientes y, si no hay nada de nada, se mira si lo escrito lleva una errata.

use std::ops::Range;
use std::time::Duration;

use undaload_sources::adaptadores::lenguas::en_la_que_pide;
use undaload_sources::category::Category;
use undaload_sources::errata::{self, Correccion};
use undaload_sources::rank::Cobertura;
use undaload_sources::{SourceKind, adaptadores, variantes};

use crate::consultor::{self, Filtros, InfraRed};
use crate::embudo::{Llegada, Siguiente};
use crate::runtime::{self, Buzon, Evento};
use crate::state::{Busqueda, Errata, Respuesta, Resultado, State};

/// Con menos filas buenas que estas, una fuente ha dado poco.
const POCAS: usize = 5;
/// Lo que se insiste a una fuente antes de darla por contestada.
const PLAZO_INSISTIR: Duration = Duration::from_secs(6);
/// Lo que se espera a una página, y lo mismo por Tor.
const PLAZO_PAGINA: Duration = Duration::from_secs(20);
const PLAZO_PAGINA_TOR: Duration = Duration::from_secs(60);
/// Lo que se deja respirar a una fuente antes de pedirle la segunda página sin que nadie la pida.
const CALMA: Duration = Duration::from_millis(1200);
/// A cuántas líneas del final se pide más: unas dos pantallas.
const CERCA: usize = 24;
/// Tandas seguidas sin que la persona baje: una página puede no traer ninguna línea nueva.
const TANDAS: u8 = 3;
/// Filas a partir de las que no se pide más: nadie las va a mirar.
const TOPE: usize = 10_000;

/// Si `primera` trae poco, la enseña ya y pregunta a la misma fuente de otras maneras. Devuelve lo que
/// quede por enseñar.
pub(crate) async fn insistir(
    buzon: &Buzon,
    id: u64,
    kind: SourceKind,
    (texto, categoria, filtros): (&str, Option<Category>, &Filtros),
    primera: (Vec<Resultado>, Llegada),
    infra: &InfraRed,
) -> (Vec<Resultado>, Llegada) {
    let nombres: Vec<String> = variantes::nombre_dentro(texto).into_iter().collect();
    let claves = consultor::claves(texto, &nombres, categoria);
    let mut buenas = consultor::con_todo(&primera.0, &claves);
    if buenas >= POCAS {
        return primera;
    }
    if primera.0.is_empty() && adaptadores::sigue_en_todos(kind) {
        return primera;
    }
    let maneras = consultor::otras_maneras(kind, texto, categoria, buenas == 0);
    if maneras.is_empty() {
        return primera;
    }
    let ensenar = |(mas, llegada): (Vec<Resultado>, Llegada)| {
        buzon.enviar(Evento::Llegada {
            busqueda: id,
            llegada,
        });
        buzon.enviar(Evento::Parcial { busqueda: id, mas });
    };
    ensenar(primera);
    let preguntar = async {
        for manera in maneras {
            if buenas >= POCAS {
                break;
            }
            if let Ok(lote) = consultor::consultar_siguiente(manera, infra).await {
                let suyo = consultor::preparar_lote(lote, texto, &nombres, categoria, filtros);
                buenas += consultor::con_todo(&suyo.0, &claves);
                ensenar(suyo);
            }
        }
    };
    // Lo que ya haya llegado se queda.
    let _ = tokio::time::timeout(PLAZO_INSISTIR, preguntar).await;
    Default::default()
}

/// Si la primera página de una fuente vino llena y era lo que se buscaba, se le pide la segunda sin
/// esperar a que la persona llegue al final.
pub(crate) fn seguir_si_es_buena(s: &mut State, kind: SourceKind) {
    let Some(b) = &s.busqueda else { return };
    // A las webs de la persona no se les pide nada que no haga falta: solo al llegar al final.
    if kind == SourceKind::Propio || !b.siguientes.iter().any(|x| x.kind == kind) {
        return;
    }
    let claves = consultor::claves(&b.texto, &b.nombres, b.categoria);
    let (mut suyas, mut buenas) = (0, 0);
    for r in b.brutos.iter().filter(|r| r.hit.source == kind) {
        suyas += 1;
        buenas += usize::from(consultor::cobertura(r, &claves) == Cobertura::Toda);
    }
    if buenas > 0 && buenas * 2 >= suyas {
        pedir(s, CALMA, |x| x.kind == kind);
    }
}

/// Pide las páginas de `cuales`, cada una a su fuente. Dice si ha pedido alguna.
fn pedir(s: &mut State, calma: Duration, cuales: impl Fn(&Siguiente) -> bool) -> bool {
    let plazo = if s.preferencias.privada {
        PLAZO_PAGINA_TOR
    } else {
        PLAZO_PAGINA
    };
    let Some(b) = s.busqueda.as_mut().filter(|b| b.brutos.len() < TOPE) else {
        return false;
    };
    let suyas: Vec<Siguiente> = b.siguientes.extract_if(.., |x| cuales(x)).collect();
    b.trayendo += suyas.len();
    let id = b.id;
    let pedido = (
        b.texto.clone(),
        b.nombres.clone(),
        b.categoria,
        b.filtros.clone(),
    );
    let alguna = !suyas.is_empty();
    for siguiente in suyas {
        let (buzon, infra) = (s.entorno.buzon(), s.entorno.infra());
        let (texto, nombres, categoria, filtros) = pedido.clone();
        s.entorno.lanzar(async move {
            tokio::time::sleep(calma).await;
            let consulta = consultor::consultar_siguiente(siguiente, &infra);
            let consulta = en_la_que_pide(filtros.idioma.clone(), consulta);
            let traido = tokio::time::timeout(plazo, consulta)
                .await
                .ok()
                .and_then(Result::ok)
                .map(|lote| consultor::preparar_lote(lote, &texto, &nombres, categoria, &filtros));
            buzon.enviar(Evento::PaginaSiguiente {
                busqueda: id,
                traido,
            });
        });
    }
    alguna
}

/// Llega una página. Si la fuente repite lo que ya dio, no se le pide otra.
pub(crate) fn recibir_pagina(s: &mut State, id: u64, traido: Option<(Vec<Resultado>, Llegada)>) {
    let Some(b) = s.busqueda.as_mut().filter(|b| b.id == id) else {
        return;
    };
    b.trayendo = b.trayendo.saturating_sub(1);
    if let Some((mas, mut llegada)) = traido {
        if !b.es_nuevo(&mas) && !b.es_nuevo(&llegada.de_otra) {
            llegada.siguientes.clear();
        }
        b.anotar(llegada);
        b.brutos.extend(mas);
        for (kind, respuesta) in &mut b.fuentes {
            if matches!(respuesta, Respuesta::Lista(_)) {
                let suyas = b.brutos.iter().filter(|r| r.hit.source == *kind);
                *respuesta = Respuesta::Lista(suyas.count());
            }
        }
        s.marcar_reordenar();
    }
    if s.busqueda.as_ref().is_some_and(|b| b.trayendo == 0) {
        s.asegurar_resultados();
        seguir_al_final(s);
    }
}

/// La lista enseña estas líneas. Cerca del final se pide más. Dice si hay que volver a pintar.
pub(crate) fn al_ver(s: &mut State, lineas: Range<usize>) -> bool {
    let Some(b) = &mut s.busqueda else {
        return false;
    };
    if b.hasta != lineas.end {
        b.hasta = lineas.end;
        b.tandas = 0;
    }
    seguir_al_final(s)
}

/// Pide la página siguiente de todas si se está viendo el final y no falta nada por llegar.
pub(crate) fn seguir_al_final(s: &mut State) -> bool {
    let lineas = s.lineas.len();
    let Some(b) = &mut s.busqueda else {
        return false;
    };
    if b.pendientes() > 0
        || b.trayendo > 0
        || b.tandas >= TANDAS
        || b.siguientes.is_empty()
        || b.hasta + CERCA < lineas
    {
        return false;
    }
    b.tandas += 1;
    pedir(s, Duration::ZERO, |_| true)
}

/// Las que tienen de todo: si ninguna tiene lo escrito, puede ser una errata.
const GENERALES: [SourceKind; 2] = [SourceKind::InternetArchive, SourceKind::HuggingFace];

/// Si las fuentes generales no dan nada que lleve lo escrito, se mira una vez si lleva una errata. Se empieza a mirar en
/// cuanto lo dicen tres, para no hacer esperar, y no se corrige hasta que lo digan todas o se les haya esperado bastante.
pub(crate) fn mirar_errata(s: &mut State) {
    /// Con cuántas que no la tengan se empieza a mirar.
    const DAN_QUE_PENSAR: usize = 3;
    let Some(b) = &s.busqueda else { return };
    if b.corregida && b.correccion.is_none()
        || b.literal
        || b.errata.is_some()
        || !errata::corregible_aqui(&b.texto)
    {
        return;
    }
    // La que está insistiendo de otra manera ya ha contestado a la primera.
    let ha_dicho = |k: SourceKind| b.llegadas.cuentas().any(|(de, _)| *de == k);
    let generales = || b.fuentes.iter().filter(|(k, _)| GENERALES.contains(k));
    let oidas = generales()
        .filter(|(k, r)| *r != Respuesta::Esperando || ha_dicho(*k))
        .count();
    // Han contestado todas las fuentes, sin contar esto mismo.
    let nadie_falta = b.pendientes() == usize::from(b.corrigiendo);
    let todas = nadie_falta || oidas > 0 && oidas == generales().count();
    if !todas && oidas < DAN_QUE_PENSAR {
        return;
    }
    let sabido = todas && !b.ampliando || b.esperada;
    // Ordenar la lista cuesta: con algo que lleve lo escrito solo se mira bien al final.
    let claves = consultor::claves(&b.texto, &b.nombres, b.categoria);
    if !b.corregida && !nadie_falta && lo_tiene(b, &b.brutos, &claves) {
        return;
    }
    s.asegurar_resultados();
    let hay = hay_buenas(s);
    let Some(b) = &mut s.busqueda else { return };
    if !b.corregida {
        if hay {
            return;
        }
        b.corregida = true;
        b.corrigiendo = true;
        let (id, texto, categoria) = (b.id, b.texto.clone(), b.categoria);
        let (buzon, infra) = (s.entorno.buzon(), s.entorno.infra());
        let suyo = lo_conocido(s);
        s.entorno.lanzar(async move {
            let correccion = consultor::corregir(&texto, categoria, &suyo, &infra).await;
            buzon.enviar(Evento::Corregida(id, correccion));
        });
    } else if hay || sabido {
        let correccion = b.correccion.take();
        corregir_o_dejarlo(s, correccion);
    }
}

/// Los nombres que ya se han visto en este Mac, y los buscadores de la persona que no están apagados. Lo tapado no se dice.
pub(crate) fn lo_conocido(s: &State) -> consultor::Conocido {
    let suyas = crate::candado::filas(s).into_iter();
    let suyas = suyas
        .filter(|f| !crate::candado::es_de_adultos(s, f))
        .map(|f| f.titulo());
    let nombres = suyas.chain(s.preferencias.recientes.iter().cloned());
    let apagados = &s.preferencias.indexadores;
    let encendido = |id: &str| !apagados.iter().any(|i| i.apagado && i.id == id);
    let indexadores = s.entorno.indexadores().iter();
    consultor::Conocido {
        nombres: nombres.collect(),
        indexadores: indexadores.filter(|c| encendido(&c.id)).cloned().collect(),
    }
}

/// ¿Ha salido algo que lleve lo escrito?
pub(crate) fn hay_buenas(s: &State) -> bool {
    s.busqueda.as_ref().is_some_and(|b| {
        let claves = consultor::claves(&b.texto, &b.nombres, b.categoria);
        lo_tiene(b, &s.resultados, &claves)
    })
}

/// ¿Hay algo que lleve lo escrito? Si se queda a una letra de un título conocido, uno o dos vídeos no bastan: siempre hay
/// quien se equivoca igual, y con «OpenTDD» hay dos de OpenTTD. Un archivo sí: se llama así de verdad.
fn lo_tiene(b: &Busqueda, lista: &[Resultado], claves: &[Vec<String>]) -> bool {
    const DESPISTADOS: usize = 2;
    let suyos = lista
        .iter()
        .filter(|r| consultor::cobertura(r, claves) == Cobertura::Toda);
    let mut videos = 0;
    for r in suyos {
        videos += 1;
        // PeerTube da su vídeo como un archivo más.
        let es_video = r.hit.video.is_some() || r.hit.source == SourceKind::PeerTube;
        if !b.parece || !es_video || videos > DESPISTADOS {
            return true;
        }
    }
    false
}

/// Llega la corrección, o que no la hay. Si aún puede llegar algo que lleve lo escrito, espera.
pub(crate) fn recibir_correccion(s: &mut State, id: u64, correccion: Option<Correccion>) {
    let Some(b) = s.busqueda.as_mut().filter(|b| b.id == id) else {
        return;
    };
    if correccion.is_some() {
        b.correccion = correccion;
        mirar_errata(s);
    } else {
        corregir_o_dejarlo(s, None);
    }
}

/// Con una errata evidente se busca lo corregido, y se dice. Si entre tanto ha llegado algo que lleva lo
/// escrito, no lo era.
fn corregir_o_dejarlo(s: &mut State, correccion: Option<Correccion>) {
    let Some(b) = &mut s.busqueda else { return };
    let id = b.id;
    b.corrigiendo = false;
    let (escrito, filtros) = (b.texto.clone(), b.filtros.clone());
    let pedido = b.pedido.clone();
    s.asegurar_resultados();
    let nueva = correccion.filter(|_| !hay_buenas(s)).and_then(|c| {
        let nueva = runtime::lanzar(s, &c.consulta, filtros)?;
        if let Some(b) = &mut s.busqueda {
            // Se pide lo mismo, bien escrito.
            b.pedido = pedido.map(|p| {
                let mut p = p.as_ref().clone();
                p.nombre.clone_from(&c.escrita);
                std::sync::Arc::new(p)
            });
            b.errata = Some(Errata {
                escrito,
                corregido: c.escrita,
            });
        }
        Some(nueva)
    });
    let Some(nueva) = nueva else {
        if s.busqueda.as_ref().is_some_and(|b| b.pendientes() == 0) {
            runtime::ha_contestado_todo(s);
        }
        return;
    };
    // Lo que esperaba a la primera búsqueda espera ahora a esta.
    if let Some((de, _)) = s.busca_para.as_mut().filter(|(de, _)| *de == id) {
        *de = nueva;
    }
    let suyos: Vec<usize> = (0..s.mensajes.len())
        .filter(|&i| s.mensajes[i].busqueda == Some(id))
        .collect();
    for i in suyos {
        s.mensajes[i].busqueda = Some(nueva);
    }
}

/// Busca lo que se escribió, tal cual.
pub fn buscar_lo_escrito(s: &mut State) {
    let Some(b) = &s.busqueda else { return };
    let (Some(errata), filtros) = (b.errata.clone(), b.filtros.clone()) else {
        return;
    };
    runtime::lanzar(s, &errata.escrito, filtros);
    if let Some(b) = &mut s.busqueda {
        b.literal = true;
    }
}

/// Va a lo de adultos que ha salido sin pedirlo: la misma búsqueda en su categoría, con lo que ya ha llegado puesto.
pub fn ver_los_de_adultos(s: &mut State) {
    if crate::candado::tapado(s) {
        return crate::candado::pedir(s, crate::candado::Para::Categoria);
    }
    let Some(b) = &s.busqueda else { return };
    let ya = crate::consultor::adultos_sin_pedir(b);
    s.categoria = Some(Category::Adult);
    s.abierto = None;
    runtime::repetir(s);
    if let Some(b) = &mut s.busqueda {
        for r in &ya {
            b.llegadas.de(r.hit.source).llegaron += 1;
        }
        b.brutos.extend(ya);
        s.reordenar();
    }
}

/// Enseña u oculta lo que se apartó y podría valer.
pub fn alternar_dudosos(s: &mut State) {
    if let Some(b) = &mut s.busqueda {
        b.con_dudosos = !b.con_dudosos;
        s.reordenar();
    }
}
