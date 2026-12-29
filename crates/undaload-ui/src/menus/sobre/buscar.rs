//! Lo que se encuentra y lo que se sigue: resultados, modelos, «Continuar viendo», recientes y siguiendo.

use rune::Tx;

use super::super::tabla::Ambito;
use super::super::{Cabecera, Dibujo, Linea};
use super::Lleva;
use crate::continuar;
use crate::explorar;
use crate::formato;
use crate::icons;
use crate::marcados::{self, Obra};
use crate::mas_como_este;
use crate::motivo::Salida;
use crate::navegador::puente::abrir_web;
use crate::personas;
use crate::programas::visto::{self, Toca};
use crate::runtime;
use crate::seguimiento;
use crate::seguir_webs::Seguido;
use crate::state::{Pantalla, Resultado, State};

fn llevar(cabecera: Cabecera, lineas: Vec<Linea>) -> Lleva {
    Lleva {
        cabecera: Some(cabecera),
        ambito: Ambito::Otro,
        lineas,
    }
}

pub(super) fn de_resultado(s: &State, r: &Resultado, obra: Option<&str>) -> Lleva {
    let mut lineas = Vec::new();
    match s.descarga_de(r) {
        Some(_) => lineas.push(Linea::nueva("ir", t!("Ver en Descargas"))),
        None if s.altas.contains_key(&r.clave()) || crate::descarga::ya_no_esta(s, r) => {}
        None => {
            let nombre = if r.partida().is_some() {
                t!("Jugar")
            } else if matches!(
                visto::que_toca(s, r),
                Some(Toca::Instalar | Toca::Actualizar)
            ) {
                // Su botón además lo instala; esto no.
                t!("Solo descargar")
            } else {
                t!("Descargar")
            };
            let id = if r.partida().is_some() {
                "jugar"
            } else {
                "bajar"
            };
            // Lo que solo tiene su web ya lleva debajo «Abrir su página».
            if (r.descargable() || r.proyecto.is_some() || r.partida().is_some())
                && visto::solo_su_web(s, r).is_none()
            {
                lineas.push(Linea::nueva(id, nombre));
            }
        }
    }
    lineas.push(Linea::nueva("ficha", t!("Ver su ficha")));
    if let Some(obra) = obra
        && let Some(suya) = s.grupos.iter().find(|o| o.clave == obra)
        && suya.copias.len() > 1
    {
        let abierta = s.obras_abiertas.contains(obra);
        lineas.push(
            Linea::nueva(
                "ver-como",
                if abierta {
                    t!("Ocultar sus versiones")
                } else {
                    t!("Ver sus versiones")
                },
            )
            .icono(&icons::LISTA),
        );
    }
    if r.web().is_some() {
        lineas.push(Linea::nueva("abrir-web", t!("Abrir su página")));
    }
    if r.direccion_para_compartir().is_some() {
        lineas.push(Linea::nueva("copiar-enlace", t!("Copiar el enlace")));
    }
    lineas.push(Linea::nueva("copiar", t!("Copiar el nombre")));
    if let Some(serie) = crate::cobertura::serie_para_seguir(s, r) {
        lineas.push(seguir_serie(s, serie));
    }
    if se_ve(r) {
        lineas.push(Linea::nueva("quiero-ver", t!("Quiero verlo")));
    }
    lineas.push(Linea::nueva("buscar", t!("Buscar otras versiones")));
    if mas_como_este::se_puede_con(s, r) {
        lineas.push(Linea::nueva(mas_como_este::ORDEN, t!("Más como este")));
    }
    llevar(cabecera_de(r), lineas)
}

/// Lo de varios se llama y se dibuja como lo de uno.
fn verbo(obra: Obra) -> &'static str {
    match obra {
        Obra::Descargar => "bajar",
        Obra::Seguir => "seguir-obra",
        Obra::Copiar => "copiar-enlace",
    }
}

pub(super) fn de_marcados(s: &State) -> Lleva {
    let suyos = marcados::marcados(s);
    let ocupan: u64 = suyos.iter().filter_map(|r| r.hit.size).sum();
    let lineas = Obra::TODAS
        .into_iter()
        .filter(|o| marcados::se_puede(s, &suyos, *o))
        .map(|o| Linea::nueva(verbo(o), o.nombre()))
        .collect();
    llevar(
        Cabecera {
            titulo: marcados::cuenta(s.marcados.cuantos()),
            que_es: if ocupan > 0 {
                format!("{} · {}", t!("Resultados"), formato::tamano(ocupan))
            } else {
                t!("Resultados").to_owned()
            },
            dibujo: Dibujo::Icono(&icons::LISTA),
        },
        lineas,
    )
}

pub(super) fn hacer_con_marcados(s: &mut State, orden: &str, tx: &mut Tx) {
    if let Some(obra) = Obra::TODAS.into_iter().find(|o| verbo(*o) == orden) {
        marcados::hacer(s, obra, tx);
    }
}

/// Es una película, una serie o un vídeo, y no es para adultos.
fn se_ve(r: &Resultado) -> bool {
    use undaload_sources::Category as C;
    matches!(r.hit.category, C::Movies | C::Tv | C::Anime)
        && !undaload_sources::rank::es_adulto(r.hit.category, &r.hit.title)
}

fn cabecera_de(r: &Resultado) -> Cabecera {
    Cabecera {
        titulo: crate::obra::de_resultado(r),
        que_es: [
            Some(r.hit.source.label().to_owned()),
            r.hit.size.map(formato::tamano),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · "),
        dibujo: Dibujo::Resultado(Box::new(r.clone())),
    }
}

fn seguir_serie(s: &State, serie: &str) -> Linea {
    if runtime::sigue_serie(s, serie) {
        Linea::nueva("seguir-obra", tf!("Dejar de seguir {serie}")).icono(&icons::lleno::CAMPANA)
    } else {
        Linea::nueva("seguir-obra", tf!("Seguir {serie}"))
    }
}

pub(super) fn hacer_con_resultado(
    s: &mut State,
    r: &Resultado,
    obra: Option<&str>,
    orden: &str,
    tx: &mut Tx,
) {
    match orden {
        "ir" => {
            let id = s.descarga_de(r).map(|f| f.id.clone());
            s.ir_a(Pantalla::Descargas);
            runtime::mirar(s, id);
        }
        "bajar" | "jugar" => runtime::descargar(s, r),
        "ficha" => s.abrir_ficha(r),
        "ver-como" => {
            if let Some(obra) = obra {
                s.alternar_obra(obra);
            }
        }
        "abrir-web" => {
            if let Some(web) = r.web().map(str::to_owned) {
                abrir_web(s, &web, tx);
            }
        }
        "copiar-enlace" => {
            if let Some(enlace) = r.direccion_para_compartir() {
                explorar::copiar(s, t!("Enlace"), enlace, tx);
            }
        }
        "copiar" => explorar::copiar(s, t!("Nombre"), r.hit.title.clone(), tx),
        mas_como_este::ORDEN => mas_como_este::pedir(s, r),
        "quiero-ver" => crate::por_ver::apuntar(
            s,
            &crate::entera::solo_nombre(&crate::obra::de_resultado(r)),
        ),
        "seguir-obra" => {
            if let Some(serie) = seguimiento::serie_de(r) {
                let serie = serie.to_owned();
                runtime::alternar_serie(s, &serie);
            }
        }
        "buscar" => runtime::buscar_texto(
            s,
            &crate::entera::solo_nombre(&crate::obra::de_resultado(r)),
        ),
        _ => {}
    }
}

pub(super) fn de_modelo(s: &State, clave: &str) -> Lleva {
    let Some(t) = s.explorar.tarjetas.iter().find(|t| t.clave() == clave) else {
        return Lleva::nada();
    };
    llevar(
        Cabecera {
            titulo: t.nombre.clone(),
            que_es: t.autor.clone(),
            dibujo: Dibujo::Icono(&icons::MODELO),
        },
        vec![
            Linea::nueva("ficha", t!("Ver su ficha")),
            Linea::nueva("abrir-web", t!("Abrir su página")),
            Linea::nueva("copiar-enlace", t!("Copiar el enlace")),
            Linea::nueva("copiar", t!("Copiar el nombre")),
        ],
    )
}

pub(super) fn hacer_con_modelo(s: &mut State, clave: &str, orden: &str, tx: &mut Tx) {
    let Some(i) = s.explorar.tarjetas.iter().position(|t| t.clave() == clave) else {
        return;
    };
    let t = s.explorar.tarjetas[i].clone();
    match orden {
        "ficha" => explorar::abrir_ficha(s, i),
        "abrir-web" => abrir_web(s, &t.web, tx),
        "copiar-enlace" => explorar::copiar(s, t!("Enlace"), t.web.clone(), tx),
        "copiar" => explorar::copiar(s, t!("Nombre"), t.nombre.clone(), tx),
        _ => {}
    }
}

/// Una página se abre aquí o en el navegador del Mac.
pub(super) fn de_pagina(url: &str) -> Lleva {
    llevar(
        Cabecera {
            titulo: undaload_navega::direccion::sitio(url).unwrap_or_default(),
            que_es: t!("Página web").to_owned(),
            dibujo: Dibujo::Icono(&icons::MUNDO),
        },
        vec![
            Linea::nueva("abrir-web", t!("Abrir en Undaload")),
            Linea::nueva("abrir-mac", t!("Abrir en el navegador del Mac")),
            Linea::nueva("copiar-enlace", t!("Copiar el enlace")),
        ],
    )
}

pub(super) fn hacer_con_pagina(s: &mut State, url: &str, orden: &str, tx: &mut Tx) {
    match orden {
        "abrir-web" => crate::navegador::puente::abrir_aqui(s, url),
        "abrir-mac" => crate::navegador::puente::abrir_en_el_mac(s, url, tx),
        "copiar-enlace" => explorar::copiar(s, t!("Enlace"), url.to_owned(), tx),
        _ => {}
    }
}

pub(super) fn de_continuar(s: &State, obra: &str) -> Lleva {
    let hay = continuar::a_la_vista(s);
    let Some(t) = hay.into_iter().find(|t| t.obra == obra) else {
        return Lleva::nada();
    };
    let mut lineas = vec![match (&t.que, t.de_audio) {
        (continuar::Que::PorBajar(_), _) => Linea::nueva("bajar", t!("Descargar")),
        (_, true) => Linea::nueva("ver", t!("Seguir escuchando")),
        _ => Linea::nueva("ver", t!("Seguir viendo")),
    }];
    if continuar::en_linea(s, obra).is_some_and(|p| !crate::reproduccion::se_tiene(s, &p)) {
        lineas.push(Linea::nueva("descargar", t!("Descargar")));
    }
    if t.sitio.is_some() {
        lineas.push(Linea::nueva("ir", t!("Ver en Descargas")));
        lineas.push(Linea::nueva("finder", t!("Mostrar en el Finder")));
    }
    if t.sitio.is_some() && !t.de_audio {
        // Visto en otra parte: así sale el siguiente, y quitarla lo dejaría a medias.
        lineas.push(Linea::nueva(
            "visto",
            crate::vistos::opcion(t!("visto"), false),
        ));
    }
    lineas.push(Linea::nueva("sacar", t!("Quitar de «Continuar viendo»")));
    llevar(
        Cabecera {
            titulo: t.titulo_entero(),
            que_es: t.frase(),
            dibujo: Dibujo::Icono(if t.de_audio {
                &icons::AURICULARES
            } else {
                &icons::PELICULA
            }),
        },
        lineas,
    )
}

pub(super) fn hacer_con_continuar(s: &mut State, obra: &str, orden: &str, tx: &mut Tx) {
    let sitio = continuar::a_la_vista(s)
        .into_iter()
        .find(|t| t.obra == obra)
        .and_then(|t| t.sitio.clone());
    match (orden, sitio) {
        ("ver" | "bajar", _) => continuar::abrir(s, obra),
        ("descargar", _) => {
            if let Some(p) = continuar::en_linea(s, obra) {
                crate::reproduccion::bajar(s, &p);
            }
        }
        ("sacar", _) => continuar::quitar(s, obra),
        ("visto", _) => crate::vistos::marcar_la_que_se_sigue(s, obra),
        ("ir", Some(sitio)) => {
            s.ir_a(Pantalla::Descargas);
            runtime::mirar(s, Some(sitio.id));
        }
        ("finder", Some(sitio)) => {
            crate::entregar::hacer(s, &sitio.id, crate::descarga::Que::Finder, tx);
        }
        _ => {}
    }
}

pub(super) fn de_reciente(texto: &str) -> Lleva {
    llevar(
        Cabecera {
            titulo: texto.to_owned(),
            que_es: t!("Búsqueda reciente").to_owned(),
            dibujo: Dibujo::Icono(&icons::RELOJ),
        },
        vec![
            Linea::nueva("buscar", t!("Buscar otra vez")),
            Linea::nueva("nombre", t!("Cambiarla antes de buscar")),
            Linea::nueva("copiar", t!("Copiar lo que se buscó")),
            Linea::nueva("sacar", t!("Quitar de las recientes")),
            Linea::nueva("borrar", t!("Vaciar las recientes")),
        ],
    )
}

pub(super) fn hacer_con_reciente(s: &mut State, texto: &str, orden: &str, tx: &mut Tx) {
    match orden {
        "buscar" => runtime::buscar_texto(s, texto),
        "nombre" => {
            crate::ordenes::ir_al_buscador(s, tx);
            s.consulta = rune::TextEdit::new(texto);
        }
        "copiar" => explorar::copiar(s, t!("Búsqueda"), texto.to_owned(), tx),
        "sacar" => runtime::olvidar_reciente(s, texto),
        "borrar" => runtime::vaciar_recientes(s),
        _ => {}
    }
}

/// Alguien, un canal, una lista, una búsqueda o un juego que se sigue.
pub(super) fn de_seguido(s: &State, id: &str) -> Lleva {
    let Some(p) = s.preferencias.personas.iter().find(|p| p.id == id) else {
        return Lleva::nada();
    };
    let mut ir = Linea::nueva("ir", personas::que_se_ve(p));
    ir.icono = match &*ir.nombre {
        n if n == undaload_idioma::texto(t!("Ver lo que trae")) => Some(&icons::INDICE),
        n if n == undaload_idioma::texto(t!("Ver su ficha")) => Some(&icons::INFO),
        _ => Some(&icons::LUPA),
    };
    // Una película se espera: sale una vez y ya está.
    let (bajarla, dejarla) = match Seguido::leer(id) {
        Some(Seguido::Pelicula { .. }) => (t!("Descargarla sola"), t!("Ya no la espero")),
        _ => (t!("Descargar solo lo nuevo"), t!("Dejar de seguir")),
    };
    let mut lineas = vec![ir];
    if personas::se_baja_solo(id) {
        lineas.push(Linea::nueva("bajar-solo", bajarla).marcada(p.bajar));
    }
    lineas.push(Linea::nueva("dejar", dejarla));
    llevar(
        Cabecera {
            titulo: p.nombre.clone(),
            que_es: crate::personas::dato_dicho(&p.dato),
            dibujo: Dibujo::Icono(crate::vista::icono_de_seguido(id)),
        },
        lineas,
    )
}

pub(super) fn hacer_con_seguido(s: &mut State, id: &str, orden: &str) {
    match orden {
        "ir" => personas::ir_a_lo_suyo(s, id),
        "bajar-solo" => personas::alternar_bajar(s, id),
        "dejar" => personas::dejar(s, id),
        _ => {}
    }
}

pub(super) fn de_serie(s: &State, serie: &str) -> Lleva {
    let motivo = s.motivos_seguido.get(serie);
    let faltan = crate::proximos::la_que_se_llama(s, serie)
        .and_then(|x| x.faltan)
        .filter(|_| !s.faltan.se_busca(serie));
    let mut lineas: Vec<Linea> = faltan
        .map(|f| {
            let nombre = match f.episodios.len() {
                1 => tf!("Descargar el que falta de la T{}", f.temporada),
                n => tf!("Descargar los {n} que faltan de la T{}", f.temporada),
            };
            Linea::nueva("faltan", nombre)
        })
        .into_iter()
        .collect();
    lineas.push(Linea::nueva("buscar", t!("Buscar sus episodios")));
    lineas.push(Linea::nueva("dejar", t!("Dejar de seguir")));
    llevar(
        Cabecera {
            titulo: serie.to_owned(),
            que_es: motivo.map_or_else(|| t!("Serie que sigues").to_owned(), |m| m.frase()),
            dibujo: Dibujo::Obra(undaload_sources::Category::Tv, serie.to_owned()),
        },
        lineas,
    )
}

pub(super) fn hacer_con_serie(s: &mut State, serie: &str, orden: &str) {
    match orden {
        "faltan" => crate::faltan::traer(s, serie),
        "buscar" => Salida::Buscar.ir(s, serie),
        "dejar" if runtime::sigue_serie(s, serie) => runtime::alternar_serie(s, serie),
        _ => {}
    }
}
