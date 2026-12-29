//! «Te faltan 3 de la T2»: se buscan esos en todas las fuentes, se elige la mejor copia de cada uno con los gustos de la
//! persona y se bajan. Lo que no se encuentra o no está como se quiere se dice, y no se baja nada en su lugar.

use std::collections::{BTreeMap, BTreeSet};

use undaload_sources::publicacion::nombre_llano;

use crate::eleccion;
use crate::errores::Sujeto;
use crate::formato;
use crate::motivo::Motivo;
use crate::proximos;
use crate::runtime::{self, Evento};
use crate::seguidos::{self, NoElegida};
use crate::seguimiento::{self, Buscados};
use crate::sitio;
use crate::state::{Alta, Resultado, State, Tono};

/// Lo que se está buscando y lo que se ha pedido.
#[derive(Debug, Default)]
pub struct Faltan {
    buscando: BTreeSet<String>,
    /// Con qué copia se ha pedido cada episodio: mientras se da de alta no está en ninguna lista.
    pedidos: Vec<(String, u32, u32, String)>,
}

impl Faltan {
    /// ¿Se está buscando lo que falta de esa serie?
    pub fn se_busca(&self, serie: &str) -> bool {
        self.buscando.contains(serie)
    }

    /// ¿Se ha pedido ese episodio y aún se está dando de alta?
    pub(crate) fn pedido(
        &self,
        serie: &str,
        temporada: u32,
        episodio: u32,
        altas: &BTreeMap<String, Alta>,
    ) -> bool {
        self.pedidos.iter().any(|(s, t, e, clave)| {
            (s.as_str(), *t, *e) == (serie, temporada, episodio)
                && altas.get(clave).is_some_and(|a| a.fallo.is_none())
        })
    }

    /// Para las escenas.
    pub(crate) fn poner_buscando(&mut self, serie: &str) {
        self.buscando.insert(serie.to_owned());
    }
}

/// Busca lo que le falta a una serie que se sigue y lo baja.
pub fn traer(s: &mut State, serie: &str) {
    let Some(faltan) = proximos::la_que_se_llama(s, serie).and_then(|x| x.faltan) else {
        return;
    };
    if s.sin_red {
        s.avisar(
            Tono::Mal(Sujeto::llamado(serie)),
            t!("Sin conexión no se puede buscar lo que falta"),
        );
        return;
    }
    if !s.faltan.buscando.insert(serie.to_owned()) {
        return;
    }
    let (nombre, seguidos) = (serie.to_owned(), s.entorno.seguidos.clone());
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    let ahora = crate::consultor::ahora();
    s.entorno.lanzar(async move {
        let hallados = seguimiento::buscar_los_que_faltan(
            &nombre,
            faltan.temporada,
            &faltan.episodios,
            &seguidos,
            &infra,
            ahora,
        )
        .await;
        buzon.enviar(Evento::Faltaban(Box::new(hallados)));
    });
}

/// «el 3», «el 3 y el 5», «el 3, el 5 y 2 más».
fn cuales(numeros: &[u32]) -> String {
    match numeros {
        [] => String::new(),
        [uno] => tf!("el {uno}"),
        [uno, dos] => tf!("el {uno} y el {dos}"),
        [uno, dos, resto @ ..] => tf!("el {uno}, el {dos} y {} más", resto.len()),
    }
}

/// Ya se han buscado: se bajan los que se pueden y se dice qué pasa con los demás.
pub(crate) fn recibir(s: &mut State, hallados: Buscados) {
    let Buscados {
        serie,
        temporada,
        elegidos,
        sin,
    } = hallados;
    s.faltan.buscando.remove(&serie);
    // Mientras se buscaba se ha podido bajar alguno a mano.
    let quedan = proximos::la_que_se_llama(s, &serie)
        .and_then(|x| x.faltan)
        .filter(|f| f.temporada == temporada)
        .map(|f| f.episodios)
        .unwrap_or_default();
    let elegidos: Vec<_> = elegidos
        .into_iter()
        .filter(|(suyos, r)| suyos.iter().any(|e| quedan.contains(e)) && s.descarga_de(r).is_none())
        .collect();
    let copias: Vec<_> = elegidos.iter().map(|(_, r)| r.clone()).collect();
    let ocupan: u64 = copias.iter().filter_map(|r| r.hit.size).sum();
    if !copias.is_empty() && sitio::no_cabe(s, Some(ocupan), None).is_some() {
        // Dice cuánto ocupan y cuánto queda.
        runtime::descargar_todas(s, &copias);
        return;
    }
    s.faltan
        .pedidos
        .retain(|(.., clave)| s.altas.contains_key(clave));
    runtime::descargar_todas(s, &copias);
    let mut bajan = 0;
    for (suyos, r) in &elegidos {
        for e in suyos.iter().filter(|e| quedan.contains(e)) {
            bajan += 1;
            let pedido = (serie.clone(), temporada, *e, r.clave());
            s.faltan.pedidos.push(pedido);
        }
    }
    s.proximos.olvidar();
    let mut por_motivo: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for (e, m) in sin.into_iter().filter(|(e, _)| quedan.contains(e)) {
        por_motivo.entry(en_un_aviso(m)).or_default().push(e);
    }
    let peros: Vec<String> = por_motivo
        .iter()
        .map(|(dicho, suyos)| format!("{}: {dicho}", formato::mayuscula(&cuales(suyos))))
        .collect();
    let suya = format!("{serie} · T{temporada}");
    let (tono, dicho) = match (bajan, peros.is_empty()) {
        (0, true) => return,
        (0, false) => (Tono::Mal(Sujeto::llamado(&suya)), peros.join(". ")),
        (n, sin_peros) => {
            let mut dicho = if n == 1 {
                t!("Se está descargando el que faltaba").to_owned()
            } else {
                tf!("Se están descargando {n} de los que faltaban")
            };
            if !sin_peros {
                dicho = format!("{dicho}. {}", peros.join(". "));
            }
            (Tono::Bien, dicho)
        }
    };
    let detalle = if tono.malo() { "" } else { &*suya };
    s.avisar_de(tono, dicho, detalle);
}

fn en_un_aviso(m: Motivo) -> String {
    match m {
        Motivo::SinEpisodios => t!("no hay ninguna copia").to_owned(),
        m => formato::minuscula(&m.frase()),
    }
}

/// Lo que se sabe de por qué no se eligió cada copia de los episodios de una serie: por temporada y número.
pub fn por_que_no(s: &State, nombres: &[&str]) -> BTreeMap<(u32, u32), Vec<NoElegida>> {
    let registro = seguidos::abrir(&s.entorno.seguidos);
    let mut hay = BTreeMap::new();
    for nombre in nombres {
        let prefijo = format!("{} ", nombre_llano(nombre).join(" "));
        for (clave, e) in registro.episodios.range(prefijo.clone()..) {
            let Some(numero) = clave.strip_prefix(&prefijo) else {
                break;
            };
            if e.no_elegidas.is_empty() {
                continue;
            }
            let suyo = numero.strip_prefix('s').and_then(|n| n.split_once('e'));
            if let Some((Ok(t), Ok(n))) = suyo.map(|(t, n)| (t.parse(), n.parse())) {
                hay.entry((t, n)).or_insert_with(|| e.no_elegidas.clone());
            }
        }
    }
    hay
}

/// Las que no se eligieron del episodio de una copia, si es de algo que se sigue.
pub fn las_demas_de(s: &State, r: &Resultado) -> Vec<NoElegida> {
    let Some(serie) = seguimiento::serie_de(r) else {
        return Vec::new();
    };
    let Some(numero) = eleccion::leida(r).numero else {
        return Vec::new();
    };
    let clave = format!("{} {}", nombre_llano(serie).join(" "), numero.clave());
    let registro = seguidos::abrir(&s.entorno.seguidos);
    let suyo = registro.episodios.get(&clave);
    suyo.map_or_else(Vec::new, |e| e.no_elegidas.clone())
}

#[cfg(test)]
mod pruebas;
