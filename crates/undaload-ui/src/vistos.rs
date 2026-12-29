//! Lo visto, lo leído y lo terminado: se apunta solo al acabarlo, se marca a mano, y queda una lista por fechas.
//!
//! De una serie, «Continuar viendo» recuerda solo el último episodio y da por vistos los de antes. Lo de aquí
//! manda sobre eso: se puede dejar sin ver uno de en medio, o marcar uno que se vio en otro sitio.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use undaload_engines::salud::se_llega_a;
use undaload_engines::servidores::es_de_servidor;
use undaload_engines::store::{De, Mirada, Visto};

use crate::biblioteca::{Clase, Ficha, acciones};
use crate::consultor::ahora;
use crate::continuar;
use crate::errores::Sujeto;
use crate::reproduccion::{self, SUYO};
use crate::state::{State, Tono};

/// Lo que consta.
#[derive(Clone, Debug, Default)]
pub struct Vistos {
    marcas: HashMap<String, Visto>,
}

/// Lo que había antes de marcar, para deshacerlo.
#[derive(Clone, Debug, PartialEq)]
pub struct Antes {
    marcas: Vec<(String, Option<Visto>)>,
    miradas: Vec<(String, Option<Mirada>)>,
    /// Lo que se hizo: marcar o desmarcar.
    pub visto: bool,
}

/// Algo que se puede marcar.
#[derive(Clone, Debug)]
struct Cosa {
    id: String,
    ruta: PathBuf,
    titulo: String,
    adulta: bool,
    /// Se ve o se oye: también cuenta para «Continuar viendo».
    suena: bool,
}

impl Vistos {
    /// Lo que se ha dicho de algo, si se ha dicho.
    pub(crate) fn dicho(&self, clave: &str) -> Option<&Visto> {
        self.marcas.get(clave)
    }

    /// Todo lo que consta, sin ningún orden.
    pub(crate) fn todos(&self) -> impl Iterator<Item = (&String, &Visto)> {
        self.marcas.iter()
    }

    /// Lo que consta de unos archivos que han cambiado de sitio.
    pub(crate) fn se_mueven(&mut self, pasar: impl FnOnce(&mut HashMap<String, Visto>)) {
        pasar(&mut self.marcas);
    }

    /// Lo pone sin pasar por la base, para las escenas.
    pub(crate) fn poner_de_muestra(&mut self, marcas: impl IntoIterator<Item = (String, Visto)>) {
        self.marcas = marcas.into_iter().collect();
    }

    /// Lo visto con su fecha, lo último primero. Lo de adultos, solo si va con lo demás.
    pub fn por_fecha(&self, con_adultos: bool) -> Vec<(&str, &Visto)> {
        let mut lista: Vec<_> = self
            .marcas
            .iter()
            .filter(|(_, v)| v.visto && v.cuando > 0 && (con_adultos || !v.adulto))
            .map(|(clave, v)| (clave.as_str(), v))
            .collect();
        lista.sort_by(|(a, x), (b, y)| y.cuando.cmp(&x.cuando).then_with(|| a.cmp(b)));
        lista
    }
}

/// Lee lo que consta al abrir la app.
pub(crate) fn empezar(s: &mut State) {
    s.vistos.marcas = s.entorno.motores().store().vistos().unwrap_or_default();
}

/// Lo apunta aquí y se lo cuenta al servidor de casa que lo tenga.
fn escribir(s: &mut State, cuales: Vec<(String, Option<Visto>)>) {
    let visto = |v: Option<&Visto>| v.is_some_and(|v| v.visto);
    let cambian: Vec<(String, bool)> = cuales
        .iter()
        .filter(|(clave, v)| visto(s.vistos.dicho(clave)) != visto(v.as_ref()))
        .map(|(clave, v)| (clave.clone(), visto(v.as_ref())))
        .collect();
    crate::servidores::contar_marcas(s, &cambian);
    poner(s, cuales);
}

/// Lo apunta solo aquí: es lo que ha dicho el servidor.
pub(crate) fn poner(s: &mut State, cuales: Vec<(String, Option<Visto>)>) {
    if cuales.is_empty() {
        return;
    }
    for (clave, visto) in &cuales {
        match visto {
            Some(v) => s.vistos.marcas.insert(clave.clone(), v.clone()),
            None => s.vistos.marcas.remove(clave),
        };
    }
    s.biblioteca.ensuciar();
    s.enteras.olvidar_lo_mio();
    continuar::ensuciar(s);
    let almacen = s.entorno.motores().store().clone();
    let en_privado = s.preferencias.privada;
    s.entorno.en_fila(move || {
        let hecho = almacen.guardar_vistos(&cuales).and_then(|()| {
            // Lo que se marca a mano en privado se queda aquí.
            let suyos = cuales.iter().filter(|(_, v)| en_privado && v.is_some());
            suyos
                .into_iter()
                .try_for_each(|(clave, _)| almacen.no_sale(De::Vistos, clave))
        });
        if let Err(e) = hecho {
            undaload_sistema::diario::anotar("vistos", e);
        }
    });
}

/// Se ha acabado de ver u oír: queda apuntado con su fecha. En privado no queda nada.
pub(crate) fn al_acabar(s: &mut State, id: &str, ruta: &Path, m: &Mirada) {
    if s.preferencias.privada {
        return;
    }
    let clave = continuar::clave_de_visto(id, ruta);
    let ya = s.vistos.dicho(&clave);
    // Sigue en los créditos: es la misma vez.
    if ya.is_some_and(|v| v.visto && m.cuando - v.cuando < 3_600) {
        return;
    }
    // De lo que solo se oye no dice nada.
    if !m.de_audio && !m.adulta {
        crate::vista::undine::apuntar_acabado(s, crate::vista::undine::Cosa::Visto, id, ruta);
    }
    let visto = Visto {
        visto: true,
        cuando: m.cuando,
        titulo: s.titulo_de_archivo(id, ruta, &[]),
        ruta: ruta.to_owned(),
        descarga: (!id.starts_with(SUYO)).then(|| id.to_owned()),
        adulto: m.adulta,
    };
    escribir(s, vec![(clave, Some(visto))]);
}

/// Se está viendo otra vez algo que se había marcado sin ver: ya no es verdad.
pub(crate) fn al_empezar(s: &mut State, id: &str, ruta: &Path) {
    let clave = continuar::clave_de_visto(id, ruta);
    if s.vistos.dicho(&clave).is_some_and(|v| !v.visto) {
        escribir(s, vec![(clave, None)]);
    }
}

/// Con qué palabra se marca, según lo que sea. Nada si no es algo que se acabe.
pub fn verbo(f: &Ficha, avance: Option<f32>) -> Option<&'static str> {
    Some(match f.l.clase {
        Clase::Peliculas | Clase::Series | Clase::Videos => t!("visto"),
        Clase::Libros | Clase::Comics | Clase::Documentos => t!("leído"),
        Clase::Juegos => t!("terminado"),
        // Una canción no se termina; un audiolibro, sí.
        Clase::Musica if reproduccion::es_de(&f.e.ruta, &["m4b"]) || avance.is_some() => {
            t!("terminado")
        }
        _ if crate::reproduccion::Clase::de(&f.e.ruta) == Some(reproduccion::Clase::Video) => {
            t!("visto")
        }
        _ => return None,
    })
}

/// Lo mismo, como se dice en la lista y en la ficha.
pub fn acabado(f: &Ficha, avance: Option<f32>) -> String {
    crate::formato::mayuscula(verbo(f, avance).unwrap_or(t!("visto")))
}

/// Lo que ofrece el menú: «Marcar como visto», o lo contrario si ya lo está.
pub fn opcion(verbo: &str, ya: bool) -> String {
    if !ya {
        tf!("Marcar como {verbo}")
    } else if verbo == t!("visto") {
        t!("Marcar como no visto").to_owned()
    } else if verbo == t!("leído") {
        t!("Marcar como no leído").to_owned()
    } else {
        t!("Marcar como no terminado").to_owned()
    }
}

/// ¿Es la opción que lo deja sin marcar?
pub fn es_quitar(nombre: &str) -> bool {
    [t!("visto"), t!("leído"), t!("terminado")]
        .into_iter()
        .any(|verbo| opcion(verbo, true) == nombre)
}

/// Marca unos cuantos de la Biblioteca. Se puede deshacer.
pub fn marcar(s: &mut State, ids: &[i64], visto: bool) {
    let cosas: Vec<Cosa> = ids
        .iter()
        .filter_map(|id| s.biblioteca.ficha(*id))
        .map(|f| {
            let id = identificador(f.e.descarga.as_deref(), &f.e.ruta);
            Cosa {
                titulo: s.titulo_de_archivo(&id, &f.e.ruta, &[]),
                id,
                ruta: f.e.ruta.clone(),
                adulta: f.adulta,
                suena: reproduccion::Clase::de(&f.e.ruta).is_some(),
            }
        })
        .collect();
    marcar_cosas(s, &cosas, visto);
}

fn identificador(descarga: Option<&str>, ruta: &Path) -> String {
    descarga.map_or_else(|| format!("{SUYO}{}", ruta.display()), str::to_owned)
}

/// Da por visto lo de una tarjeta de «Continuar viendo». Se puede deshacer desde su aviso.
pub(crate) fn marcar_la_que_se_sigue(s: &mut State, obra: &str) {
    let suya = continuar::a_la_vista(s)
        .into_iter()
        .find(|t| t.obra == obra);
    let Some((t, sitio)) = suya.and_then(|t| Some((t, t.sitio.as_ref()?))) else {
        return;
    };
    let cosa = Cosa {
        id: sitio.id.clone(),
        ruta: sitio.ruta.clone(),
        titulo: t.titulo_entero(),
        adulta: t.adulta,
        suena: true,
    };
    marcar_cosas(s, std::slice::from_ref(&cosa), true);
    s.avisar_con_vuelta(t!("Marcado como visto"), cosa.titulo);
}

/// Marca lo que se está viendo.
fn marcar_lo_que_se_ve(s: &mut State) -> bool {
    let Some(v) = s
        .viendo
        .as_ref()
        .filter(|v| v.en_linea.is_none() && v.tema.is_none())
    else {
        return false;
    };
    let cosa = Cosa {
        id: v.id.clone(),
        ruta: v.ruta.clone(),
        titulo: v.titulo.clone(),
        adulta: continuar::es_adulta(s, &v.id, &v.ruta),
        suena: true,
    };
    let clave = continuar::clave_de_visto(&cosa.id, &cosa.ruta);
    let visto = !s.vistos.dicho(&clave).is_some_and(|v| v.visto);
    marcar_cosas(s, &[cosa], visto);
    if let Some(v) = &mut s.viendo {
        v.decir(if visto {
            t!("Marcado como visto")
        } else {
            t!("Marcado como no visto")
        });
    }
    true
}

/// ⌘U: lo que se está viendo o, si no, lo elegido en la Biblioteca.
pub fn alternar(s: &mut State) {
    if reproduccion::en_la_ventana(s).is_some() && marcar_lo_que_se_ve(s) {
        return;
    }
    let mut ids = s.biblioteca.elegidos();
    if ids.is_empty()
        && let Some(e) = s
            .biblioteca
            .abierta
            .as_deref()
            .and_then(|c| s.biblioteca.de_clave(c))
    {
        ids = e.ids;
    }
    if s.pantalla != crate::state::Pantalla::Biblioteca || ids.is_empty() {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Elige antes algo de la Biblioteca, o abre un vídeo"),
        );
        return;
    }
    let todos = ids.iter().all(|id| {
        s.biblioteca
            .ficha(*id)
            .and_then(|f| crate::biblioteca::avance(s, f))
            .is_some_and(|a| a >= 1.0)
    });
    marcar(s, &ids, !todos);
}

fn marcar_cosas(s: &mut State, cosas: &[Cosa], visto: bool) {
    if cosas.is_empty() {
        return;
    }
    let propias: Vec<String> = cosas
        .iter()
        .map(|c| continuar::clave_de_visto(&c.id, &c.ruta))
        .collect();
    let mut nuevas: Vec<(String, Option<Visto>)> = Vec::new();
    if !visto {
        // Los de antes de una serie se dan por vistos por este: que lo sigan estando sin él.
        for (id, ruta) in cosas
            .iter()
            .filter(|c| c.suena)
            .flat_map(|c| de_la_misma_obra(s, c))
        {
            let clave = continuar::clave_de_visto(&id, &ruta);
            let sabida = s.vistos.dicho(&clave).is_some()
                || propias.contains(&clave)
                || nuevas.iter().any(|(c, _)| *c == clave);
            let avance = || continuar::avance_de(s.continuar.miradas(), &s.vistos, &id, &ruta);
            if !sabida && avance().is_some_and(|a| a >= 1.0) {
                let suya = Visto {
                    visto: true,
                    cuando: 0,
                    titulo: s.titulo_de_archivo(&id, &ruta, &[]),
                    descarga: (!id.starts_with(SUYO)).then_some(id),
                    ruta,
                    adulto: false,
                };
                nuevas.push((clave, Some(suya)));
            }
        }
    }
    let hora = ahora();
    let con_fecha = visto && !s.preferencias.privada;
    for (n, (c, clave)) in cosas.iter().zip(propias).enumerate() {
        let suya = Visto {
            visto,
            // Al marcar una temporada, el orden de la lista es el de los episodios.
            cuando: if con_fecha {
                hora - (cosas.len() - n - 1) as i64
            } else {
                0
            },
            titulo: c.titulo.clone(),
            ruta: c.ruta.clone(),
            descarga: (!c.id.starts_with(SUYO)).then(|| c.id.clone()),
            adulto: c.adulta,
        };
        nuevas.push((clave, Some(suya)));
    }
    let antes = Antes {
        marcas: nuevas
            .iter()
            .map(|(clave, _)| (clave.clone(), s.vistos.dicho(clave).cloned()))
            .collect(),
        miradas: cosas
            .iter()
            .filter(|c| c.suena)
            .filter_map(|c| continuar::al_marcar(s, &c.id, &c.ruta, visto))
            .collect(),
        visto,
    };
    escribir(s, nuevas);
    acciones::apilar(s, acciones::Vuelta::Vistos(antes));
}

/// Los demás archivos de la misma serie que hay en la Biblioteca.
fn de_la_misma_obra(s: &State, c: &Cosa) -> Vec<(String, PathBuf)> {
    let obra = continuar::identificar(&c.ruta).obra(&c.id);
    s.biblioteca
        .fichas
        .iter()
        .filter(|f| f.puede_ser_de(&obra) && f.e.ruta != c.ruta)
        .filter(|f| reproduccion::Clase::de(&f.e.ruta).is_some())
        .map(|f| {
            (
                identificador(f.e.descarga.as_deref(), &f.e.ruta),
                f.e.ruta.clone(),
            )
        })
        .filter(|(id, ruta)| continuar::identificar(ruta).obra(id) == obra)
        .collect()
}

/// Lo deja como estaba.
pub(crate) fn deshacer(s: &mut State, antes: Antes) {
    for (obra, mirada) in antes.miradas.into_iter().rev() {
        continuar::reponer(s, obra, mirada);
    }
    escribir(s, antes.marcas);
}

/// Lo quita de la lista por fechas; sigue estando visto.
pub fn quitar_de_la_lista(s: &mut State, clave: &str) {
    if let Some(v) = s.vistos.dicho(clave).cloned() {
        escribir(s, vec![(clave.to_owned(), Some(Visto { cuando: 0, ..v }))]);
    }
}

/// Vacía la lista por fechas; todo sigue estando visto.
pub fn vaciar_la_lista(s: &mut State) {
    let suyas = s
        .vistos
        .marcas
        .iter()
        .filter(|(_, v)| v.cuando > 0)
        .map(|(c, v)| {
            (
                c.clone(),
                Some(Visto {
                    cuando: 0,
                    ..v.clone()
                }),
            )
        })
        .collect();
    escribir(s, suyas);
}

/// Lo que se ha movido o renombrado se reconoce por su ficha: lo que se dijo de ello sigue siendo suyo.
pub(crate) fn seguir_a_los_movidos(s: &mut State, ahora: &[Arc<Ficha>]) {
    if s.vistos.marcas.is_empty() {
        return;
    }
    let movidos: Vec<(Option<String>, PathBuf, PathBuf)> = ahora
        .iter()
        .filter_map(|f| {
            let antes = s.biblioteca.ficha(f.e.id)?;
            (antes.e.ruta != f.e.ruta)
                .then(|| (f.e.descarga.clone(), antes.e.ruta.clone(), f.e.ruta.clone()))
        })
        .collect();
    for (descarga, de, a) in movidos {
        mudar(s, descarga.as_deref(), &de, &a);
    }
}

fn mudar(s: &mut State, descarga: Option<&str>, de: &Path, a: &Path) {
    let clave = |ruta: &Path| continuar::clave_de_visto(&identificador(descarga, ruta), ruta);
    let (vieja, nueva) = (clave(de), clave(a));
    if vieja == nueva {
        return;
    }
    if let Some(v) = s.vistos.dicho(&vieja).cloned() {
        let suya = Visto {
            ruta: a.to_owned(),
            ..v
        };
        escribir(s, vec![(vieja, None), (nueva, Some(suya))]);
    }
}

/// Vuelve a abrir algo de la lista, si sigue estando.
pub fn abrir(s: &mut State, clave: &str) {
    let Some(v) = s.vistos.dicho(clave).cloned() else {
        return;
    };
    match &v.descarga {
        Some(id) if s.fila_por_id(id).is_some() => reproduccion::ver_de_descarga(s, id, &v.ruta),
        _ if es_de_servidor(&v.ruta) => {
            if crate::servidores::se_llega(s, &v.ruta) {
                reproduccion::ver_suyo(s, &v.ruta);
            } else {
                s.avisar(
                    Tono::Mal(Sujeto::llamado(&v.titulo)),
                    t!("Su servidor no contesta, o ya no lo tiene"),
                );
            }
        }
        _ if v.ruta.is_absolute() && se_llega_a(&v.ruta) => reproduccion::ver_suyo(s, &v.ruta),
        _ => s.avisar(Tono::Mal(Sujeto::llamado(&v.titulo)), t!("Ya no lo tienes")),
    }
}

#[cfg(test)]
mod tests;
