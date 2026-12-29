//! Lo que se está viendo en la tarjeta, para que el modelo lea lo mismo que la persona: las obras, cuántas copias hay de cada una, en qué
//! idiomas y qué episodios sueltos se pueden descargar. Con las copias en bruto hablaba de una sola con siete delante.

use std::sync::Arc;

use undaload_brain::agente::undine::Vista;
use undaload_sources::category::Category;
use undaload_sources::entera::{Alcance, Cuerpo, Hay};
use undaload_sources::idioma::Lengua;

use super::Pedida;
use super::campos;
use crate::entera::{self, ObraEntera};
use undaload_sources::fichas::detalle::Cosa;

use crate::hallado;
use crate::state::{Resultado, State};

/// Una fila de la tarjeta.
#[derive(Clone, Debug)]
pub(crate) struct Grupo {
    /// Sus copias, la que se descarga delante.
    pub copias: Vec<Resultado>,
    /// De esas, las que la traen igual de entera: un episodio no se descarga en lugar de la temporada.
    pub sirven: Vec<Resultado>,
    /// Las que hacen falta para tenerla entera, si no basta una.
    pub enteras: Vec<Resultado>,
    /// Cómo se llama en la tarjeta, si no es como se ha pedido.
    pub nombre: Option<String>,
    /// De qué obra y qué temporada es, si es una serie: de ahí salen sus episodios.
    pub de: Option<(Arc<ObraEntera>, u32)>,
    /// Lo demás que se lee en ella.
    pub dice: Vec<String>,
}

impl Grupo {
    fn suelto(r: Resultado) -> Self {
        Self {
            sirven: vec![r.clone()],
            copias: vec![r],
            enteras: Vec::new(),
            nombre: None,
            de: None,
            dice: Vec::new(),
        }
    }

    pub(crate) fn tiene(&self, clave: &str) -> bool {
        self.copias.iter().any(|c| c.clave() == clave)
    }

    /// Si es una temporada, sus episodios sueltos: de qué temporada, cuál y su copia.
    pub(crate) fn episodios(&self, s: &State) -> Vec<(u32, u32, Resultado)> {
        let Some((obra, n)) = &self.de else {
            return Vec::new();
        };
        let suya = obra.temporadas().find(|t| t.numero == *n);
        let sueltos = suya.and_then(|t| {
            let lengua = obra.lengua_de(t, &s.enteras.de(obra.busqueda))?;
            Some(t.por_episodio(lengua))
        });
        let sueltos = sueltos.into_iter().flatten();
        sueltos
            .filter_map(|(e, (copia, _))| {
                let r = obra.copias.get(copia)?.clone();
                Some((*n, e, r))
            })
            .collect()
    }

    /// Lo que hay que descargar para tenerla: la que mejor cumple, o todas las que la completan.
    pub(crate) fn lo_que_se_baja(&self, p: &Pedida) -> Vec<Resultado> {
        if self.enteras.is_empty() {
            let suya = self.la_que_cumple(p);
            vec![suya.unwrap_or_else(|| self.copias[0].clone())]
        } else {
            self.enteras.clone()
        }
    }

    /// De sus copias, la que mejor cumple lo que se pide.
    pub(crate) fn la_que_cumple(&self, p: &Pedida) -> Option<Resultado> {
        let suyas = self.sirven.iter().filter(|r| r.descargable());
        if std::env::var_os("UNDALOAD_VER_MODELO").is_some() && p.idioma.is_some() {
            for r in &self.sirven {
                let l = hallado::su_lengua(r);
                if matches!(
                    l,
                    Lengua::Espanol | Lengua::Castellano | Lengua::Subtitulada
                ) {
                    eprintln!(
                        "COPIA {l:?} {} baja {} {:?}",
                        r.hit.title,
                        r.descargable(),
                        campos::cotejar(r, p)
                    );
                }
            }
        }
        let (r, x) = campos::ordenar(suyas, p).into_iter().next()?;
        x.impide(p).is_none().then(|| r.clone())
    }
}

/// Las filas de la tarjeta de esa búsqueda, en su orden. Vacío, si aún no se ve ninguna.
pub(crate) fn lo_que_se_ve(s: &State, busqueda: u64, p: &Pedida, caben: usize) -> Vec<Grupo> {
    let Some(m) = s.mensajes.iter().rfind(|m| m.busqueda == Some(busqueda)) else {
        return Vec::new();
    };
    if let Some(v) = &m.veredicto {
        let mut vistas = v.dictamen.a_la_vista();
        if vistas.is_empty() {
            vistas.extend(hallado::la_que_mas_se_acerca(m).cloned());
            vistas.extend(m.resultados.iter().cloned());
        }
        return vistas.into_iter().take(caben).map(Grupo::suelto).collect();
    }
    let obra = m.entera.as_ref().or(s.entera.as_ref());
    let Some(obra) = obra.filter(|o| o.busqueda == busqueda && o.sirve()) else {
        let suyas = m.resultados.iter().take(caben).cloned();
        return suyas.map(Grupo::suelto).collect();
    };
    let vista = s.enteras.de(busqueda);
    let copia = |i: &usize| obra.copias.get(*i).cloned();
    let mut grupos: Vec<Grupo> = Vec::new();
    for b in &obra.orden.bloques {
        match &b.cuerpo {
            Cuerpo::Temporada(t) => {
                let Some(lengua) = obra.lengua_de(t, &vista) else {
                    continue;
                };
                let enteras: Vec<Resultado> = t
                    .plan(lengua, &std::collections::BTreeSet::new())
                    .map(|plan| plan.copias.iter().filter_map(copia).collect())
                    .unwrap_or_default();
                let Some(primera) = enteras.first().cloned() else {
                    continue;
                };
                let clave = primera.clave();
                let otras = t.piezas.iter().filter(|x| x.se_puede);
                let otras = otras.filter_map(|x| copia(&x.copia));
                let de_una_vez = enteras.len() == 1;
                let paquetes = t.piezas.iter().filter(|x| {
                    de_una_vez && x.se_puede && x.alcance == Alcance::Entera && x.temporadas <= 1
                });
                let paquetes = paquetes.filter_map(|x| copia(&x.copia));
                let mut sirven = vec![primera.clone()];
                sirven.extend(paquetes.filter(|r| r.clave() != clave));
                let mut copias = vec![primera];
                copias.extend(otras.filter(|r| r.clave() != clave));
                let hay = match t.hay(lengua) {
                    Some(Hay::Completa) => Some("complete".to_owned()),
                    Some(Hay::Parte(n, de)) => Some(format!("{n} of its {de} episodes")),
                    Some(Hay::Sueltos(n)) => Some(format!("{n} episodes")),
                    Some(Hay::Paquete) | None => None,
                };
                let sueltos = entera::tramos(t.por_episodio(lengua).into_keys());
                let sueltos = (!sueltos.is_empty())
                    .then(|| format!("episodes that can be downloaded one by one: {sueltos}"));
                let mut dice = vec![format!("season {}", t.numero)];
                dice.extend(hay);
                dice.extend(cuantas(&copias));
                dice.extend(idiomas(t.lenguas()));
                dice.extend(sueltos);
                grupos.push(Grupo {
                    copias,
                    sirven,
                    enteras,
                    nombre: None,
                    de: Some((obra.clone(), t.numero)),
                    dice,
                });
            }
            Cuerpo::Filas(filas) => {
                for f in filas {
                    let Some(primera) = obra.mejor_de(f, &vista).cloned() else {
                        continue;
                    };
                    let clave = primera.clave();
                    let mut copias = vec![primera];
                    let otras = f.copias.iter().filter_map(copia);
                    copias.extend(otras.filter(|r| r.clave() != clave));
                    // La que se descarga de ella es la que mejor cumple: el botón y el modelo hablan de la misma.
                    let enteras = if f.partes.is_empty() {
                        Vec::new()
                    } else {
                        obra.lo_que_se_baja(f, &vista)
                            .iter()
                            .filter_map(copia)
                            .collect()
                    };
                    let mut dice: Vec<String> = cuantas(&copias).into_iter().collect();
                    dice.extend(como(&copias));
                    dice.extend(idiomas(f.lenguas.iter().map(|(l, _)| *l).collect()));
                    grupos.push(Grupo {
                        sirven: copias.clone(),
                        copias,
                        enteras,
                        nombre: Some(entera::con_su_año(f)),
                        de: None,
                        dice,
                    });
                }
            }
        }
    }
    // El manga y los vídeos que hablan de ella también están en la tarjeta de la serie; con la serie delante, solo estorban.
    if grupos.iter().any(|g| g.la_que_cumple(p).is_some()) {
        grupos.retain(|g| !g.copias.iter().all(|r| campos::es_de_otro_tipo(r, p)));
    }
    // Si no caben todas, se quedan fuera antes las que no son como la pide. En el orden de la tarjeta: «la primera» es la misma para los dos.
    while grupos.len() > caben {
        let peor = grupos.iter().rposition(|g| g.la_que_cumple(p).is_none());
        grupos.remove(peor.unwrap_or(grupos.len() - 1));
    }
    grupos
}

/// De qué clase es lo que hay ahí, para preguntar por su ficha.
pub(crate) fn que_cosa(r: &Resultado) -> Option<Cosa> {
    Some(match r.hit.category {
        Category::Movies => Cosa::Pelicula,
        Category::Tv | Category::Anime => Cosa::Serie,
        Category::Libros => Cosa::Libro,
        Category::Music => Cosa::Disco,
        Category::Games => Cosa::Juego,
        Category::Programas => Cosa::Programa,
        _ => return None,
    })
}

fn lo_que_consta(v: &mut Vista, r: &Resultado, p: &Pedida) {
    const RENGLON: usize = 220;
    const REPARTO: usize = 4;
    let Some(cosa) = que_cosa(r) else { return };
    let de_ver = matches!(cosa, Cosa::Pelicula | Cosa::Serie);
    let quien = p.autor.as_deref().filter(|a| !a.trim().is_empty());
    if let Some(quien) = quien.filter(|_| de_ver) {
        let papel = p
            .ficha
            .as_deref()
            .and_then(|d| crate::consejo::su_papel(d, quien));
        v.tambien.push(match papel {
            Some(papel) => format!("{quien} {papel}"),
            None => format!("NOT confirmed that {quien} made it or is in it"),
        });
    }
    let Some(d) = p.ficha.as_deref() else {
        // De un programa, un libro o un disco ya dice lo suyo quien lo publica.
        if de_ver || p.sin_ficha.is_some() {
            let falta = p.sin_ficha.unwrap_or("not checked");
            v.tambien.push(format!(
                "its record: {falta}, so what is not in this row is not known"
            ));
        }
        return;
    };
    v.ano = v.ano.or(d.año);
    if matches!(cosa, Cosa::Pelicula | Cosa::Disco) {
        v.minutos = v.minutos.or(d.minutos);
    }
    let reparto = d.reparto.iter().take(REPARTO).map(|q| q.nombre.as_str());
    let reparto: Vec<&str> = reparto.collect();
    let suelto = |suyo: &Option<String>| suyo.clone().unwrap_or_default();
    let mut datos = vec![("kind", d.generos.join(", "))];
    datos.extend(match cosa {
        Cosa::Pelicula | Cosa::Serie => vec![
            ("directed by", d.direccion.join(", ")),
            ("with", reparto.join(", ")),
            ("original language", suelto(&d.idioma_original)),
            ("part of", suelto(&d.saga)),
        ],
        Cosa::Libro => vec![
            ("by", d.autores.join(", ")),
            ("original language", suelto(&d.idioma_original)),
            ("part of", suelto(&d.saga)),
        ],
        Cosa::Disco => vec![("by", d.autores.join(", "))],
        Cosa::Juego => vec![
            ("by", d.autores.join(", ")),
            ("published by", d.publica.join(", ")),
            ("runs on", d.plataformas.join(", ")),
        ],
        Cosa::Programa => vec![
            ("by", d.autores.join(", ")),
            ("runs on", d.plataformas.join(", ")),
            ("licence", suelto(&d.licencia)),
        ],
    });
    // Lo han escrito otros: va entre comillas y corto.
    let va = [&d.sinopsis, &d.en_ingles, &d.que_es];
    let va = va.into_iter().find(|t| !t.is_empty());
    let va = va.map(|t| {
        t.replace('"', "'")
            .chars()
            .take(RENGLON)
            .collect::<String>()
    });
    datos.push(("about", va.unwrap_or_default()));
    if cosa == Cosa::Pelicula && v.minutos.is_none() {
        datos.push(("length", String::new()));
    }
    let mut faltan = Vec::new();
    for (que, dice) in datos {
        if dice.is_empty() {
            faltan.push(que);
        } else if que == "about" {
            v.tambien.push(format!("about: \"{dice}\""));
        } else {
            v.tambien.push(format!("{que}: {dice}"));
        }
    }
    if let (Cosa::Serie, Some(m)) = (cosa, d.minutos) {
        v.tambien.push(format!(
            "{} each episode",
            undaload_brain::agente::undine::dura(m)
        ));
    }
    // Si a la ficha le faltó alguna respuesta, no se sabe si consta.
    let por = if d.a_medias {
        "not checked"
    } else {
        "not on record"
    };
    if !faltan.is_empty() {
        v.tambien.push(format!("{por}: {}", faltan.join(", ")));
    }
}

/// La ficha es de la que se ha pedido: a otra con el mismo nombre, o de otro año, no le presta sus datos.
pub(crate) fn es_la_de_su_ficha(r: &Resultado, p: &Pedida) -> bool {
    let suyo = r.ficha.año.or(r.hit.procedencia.ano.map(i64::from));
    let ficha = p.ficha.as_ref().and_then(|d| d.año).map(i64::from);
    // El estreno de cada país puede ir de un año a otro.
    let mismo = suyo.zip(ficha).is_none_or(|(a, b)| a.abs_diff(b) <= 1);
    mismo && super::se_llama_asi(r, p)
}

/// Para qué procesador es, y si vale para este Mac.
fn para_que_ordenador(r: &Resultado) -> Vec<String> {
    use undaload_sources::programa::Chip;
    let chip = crate::aqui::chip(r).map(|c| match c {
        Chip::Universal => "for Apple Silicon and Intel",
        Chip::Arm => "for ARM (Apple Silicon)",
        Chip::Intel => "for Intel (amd64)",
        Chip::DeAntes => "for very old computers",
    });
    let vale = campos::para_este_mac(r).map(|si| {
        if si {
            "works on this Mac"
        } else {
            "NOT for this Mac"
        }
    });
    let suyos = chip.into_iter().chain(vale);
    suyos.map(str::to_owned).collect()
}

/// Lo que lee el modelo de una fila: lo mismo que se ve en ella, y en qué no es como se pide.
pub(crate) fn renglon(n: usize, r: &Resultado, grupo: Option<&Grupo>, p: &Pedida) -> Vista {
    let mut v = super::vista(n, p, r);
    v.avisos.extend(campos::cotejar(r, p).avisos(p));
    // «Ubuntu» puede ser la distribución o un proyecto que la usa: de dónde sale y qué es lo dicen.
    if let Some(x) = &r.proyecto {
        v.tambien.push(super::suyas::corto(&x.descripcion));
    }
    if crate::aqui::es_programa(r) {
        v.tambien.push(format!("from {}", r.hit.source.label()));
        v.tambien.extend(para_que_ordenador(r));
    }
    if r.hit.descarga_directa.is_some() {
        v.tambien
            .push("downloads straight from its site, no people needed".to_owned());
    }
    lo_que_consta(&mut v, r, p);
    if let Some(g) = grupo {
        // Lo que se ha pedido se llama como se ha pedido; lo demás, como en la tarjeta.
        let suyo = g.nombre.as_ref().filter(|_| !super::se_llama_asi(r, p));
        if let Some(nombre) = suyo {
            v.obra = super::suyas::corto(nombre);
        }
        if g.de.is_some() {
            (v.obra, v.parte) = (p.titulo.clone(), None);
        }
        // Lo que dicen unas copias no lo dice la que se descargaría, que es la que se ve.
        let calla = v.idioma.is_none() && hallado::su_lengua(r) == Lengua::NoDice;
        v.tambien
            .extend(g.dice.iter().map(|d| match d.strip_prefix(IDIOMAS) {
                Some(suyos) if calla => format!("only other copies say a language: {suyos}"),
                _ => d.clone(),
            }));
    }
    if campos::es_de_ver(r.hit.category)
        && v.idioma.is_none()
        && hallado::su_lengua(r) == Lengua::NoDice
    {
        v.tambien.push(
            "nobody says what language this copy is in, whatever language its title is in: do not tell them that it is in theirs".to_owned(),
        );
    }
    v
}

fn cuantas(copias: &[Resultado]) -> Option<String> {
    (copias.len() > 1).then(|| format!("{} copies", copias.len()))
}

/// En qué calidades o formatos vienen, si es en más de uno.
fn como(copias: &[Resultado]) -> Option<String> {
    let mut suyas: Vec<&str> = Vec::new();
    for c in copias.iter().filter_map(|r| r.ficha.calidad) {
        if !suyas.contains(&c.palabras()) {
            suyas.push(c.palabras());
        }
    }
    (suyas.len() > 1).then(|| format!("in {}", suyas.join(", ")))
}

/// Con esto empiezan los que constan.
const IDIOMAS: &str = "languages it says: ";

/// Los idiomas que constan.
pub(crate) fn idiomas(lenguas: Vec<Lengua>) -> Option<String> {
    let mut suyos: Vec<&str> = lenguas.into_iter().filter_map(como_se_dice).collect();
    suyos.dedup();
    (!suyos.is_empty()).then(|| format!("{IDIOMAS}{}", suyos.join(", ")))
}

fn como_se_dice(l: Lengua) -> Option<&'static str> {
    Some(match l {
        Lengua::CastellanoYLatino => "Spanish from Spain and Latin American Spanish",
        Lengua::Castellano => "Spanish from Spain",
        Lengua::Latino => "Latin American Spanish",
        Lengua::Espanol => "Spanish",
        Lengua::Subtitulada => "subtitled in Spanish",
        Lengua::DobleAudio => "several languages",
        Lengua::Ingles => "English",
        Lengua::Otra => "another language",
        Lengua::NoDice => return None,
    })
}

/// En qué idiomas dicen estar esas copias.
pub(crate) fn sus_idiomas(copias: &[Resultado]) -> Option<String> {
    let mut suyos: Vec<Lengua> = copias.iter().map(hallado::su_lengua).collect();
    suyos.sort_by_key(|l| Lengua::TODAS.iter().position(|x| x == l));
    suyos.dedup();
    idiomas(suyos)
}
