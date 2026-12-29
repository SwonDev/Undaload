//! Lo que se ve, se oye y se lee: el reproductor, la música y los visores.

use rune::Tx;

use super::super::tabla::Ambito;
use super::super::{Hoja, Linea};
use super::{Lleva, archivos, llevar};
use crate::explorar;
use crate::icons;
use crate::musica;
use crate::reproduccion::{self, Fase, mandos};
use crate::state::State;
use crate::visor;
use crate::vista::musica::DeMusica;

pub(super) fn de_cine(s: &State) -> Lleva {
    let Some(v) = s.viendo.as_ref().filter(|v| v.fase == Fase::Abierto) else {
        return Lleva::nada();
    };
    let (clase, icono) = if v.de_audio {
        (t!("Audio"), &icons::AURICULARES)
    } else {
        (t!("Vídeo"), &icons::PELICULA)
    };
    let dura = v.duracion.map(|d| crate::formato::reloj(d as u64));
    let que_es = dura.map_or_else(|| clase.to_owned(), |d| format!("{clase} · {d}"));
    llevar(v.titulo.clone(), que_es, icono, mandos::lineas(s))
}

pub(super) fn hacer_con_cine(s: &mut State, orden: &str, tx: &mut Tx) {
    mandos::elegir(s, orden, tx);
}

/// Lo que se está viendo en un visor.
pub(super) fn de_visor(s: &State) -> Lleva {
    let Some(a) = &s.visor.abierto else {
        return Lleva::nada();
    };
    let mut lineas = a.visor.ofrece(s, &a.pase);
    let entera = s.visor.entero.get();
    let pantalla = Linea::nueva(
        "entera",
        if entera {
            t!("Salir de pantalla completa")
        } else {
            t!("Pantalla completa")
        },
    );
    lineas.push(pantalla);
    if visor::otras::se_puede(s) {
        lineas.push(Linea::nueva("en-otra", t!("Abrir en otra ventana")));
    }
    lineas.push(Linea::nueva("finder", t!("Mostrar en el Finder")));
    lineas.push(Linea::nueva(
        "enviar",
        t!("Enviar por AirDrop, Mensajes o Correo…"),
    ));
    lineas.push(Linea::nueva("cerrar", t!("Cerrar")));
    Lleva {
        ambito: Ambito::Visor,
        ..llevar(
            a.pase.titulo.clone(),
            a.pase.especie.nombre().to_owned(),
            a.pase.especie.icono(),
            lineas,
        )
    }
}

pub(super) fn hacer_con_visor(s: &mut State, orden: &str, tx: &mut Tx) {
    match orden {
        "entera" => tx.set_full_screen(!s.visor.entero.get()),
        "en-otra" => visor::otras::sacar(s, tx),
        "finder" => visor::mostrar_en_finder(s, tx),
        "enviar" => visor::enviar(s, tx),
        "cerrar" => visor::salir(s, tx),
        "comic" => visor::leer_como_comic(s, tx),
        _ => visor::hacer_del_menu(s, orden, tx),
    }
}

/// Canciones, discos, artistas y listas. Lo de cualquier archivo va con ello.
pub(super) fn de_musica(s: &State, sobre: &DeMusica) -> Lleva {
    let (titulo, que_es, suyas, ids) = sobre.lleva(s);
    let mut lineas = suyas;
    if let DeMusica::Podcast(_) = sobre {
        return llevar(titulo, que_es, &icons::MUSICA, lineas);
    }
    // «Escuchar» lo pone la música a su manera.
    let ya: Vec<String> = lineas.iter().map(|l| l.id.clone()).collect();
    lineas.extend(
        archivos::lineas_de_suyos(s, &ids)
            .into_iter()
            .filter(|l| !ya.contains(&l.id) && !matches!(&*l.id, "en-otra" | "tele" | "obra")),
    );
    archivos::si_cabe_mas_como_este(&mut lineas);
    Lleva {
        // Las teclas son de lo elegido, y este menú puede ser de otra cosa: de un disco o de un artista.
        ambito: Ambito::Otro,
        ..llevar(titulo, que_es, &icons::MUSICA, lineas)
    }
}

pub(super) fn hacer_con_musica(s: &mut State, sobre: &DeMusica, orden: &str, tx: &mut Tx) {
    if !sobre.hacer(s, orden, tx) {
        let (.., ids) = sobre.lleva(s);
        archivos::hacer_con_suyos(s, &ids, orden, tx);
    }
}

/// Una de la cola.
pub(super) fn de_tema(s: &State, n: u64) -> Lleva {
    let temas = s.musica.cola.temas();
    let Some(i) = temas.iter().position(|t| t.n == n) else {
        return Lleva::nada();
    };
    let t = &temas[i];
    let mut lineas = vec![Linea::nueva("ver", t!("Escuchar"))];
    if s.musica.indice.en(&t.pieza.ruta).is_some() {
        lineas.push(favorita(s, &t.pieza.ruta));
    }
    if i > 0 {
        lineas.push(Linea::nueva("subir", t!("Subir"; "mover en una lista")));
    }
    if i + 1 < temas.len() {
        lineas.push(Linea::nueva(
            "bajar-puesto",
            t!("Bajar"; "mover en una lista"),
        ));
    }
    lineas.push(Linea::nueva("finder", t!("Mostrar en el Finder")));
    lineas.push(Linea::nueva("sacar", t!("Quitar de la cola")));
    lineas.push(Linea::nueva("borrar", t!("Vaciar la cola")));
    Lleva {
        ambito: Ambito::Lateral,
        ..llevar(t.titulo.clone(), t.artista.clone(), &icons::MUSICA, lineas)
    }
}

/// Uno de los vídeos que van detrás.
pub(super) fn de_por_ver(s: &State, n: u64) -> Lleva {
    let cola = s.cine.detras.cola();
    let Some(i) = cola.iter().position(|p| p.n == n) else {
        return Lleva::nada();
    };
    let mut lineas = vec![Linea::nueva("ver", t!("Ver ya"))];
    if i > 0 {
        lineas.push(Linea::nueva("subir", t!("Subir"; "mover en una lista")));
    }
    if i + 1 < cola.len() {
        lineas.push(Linea::nueva(
            "bajar-puesto",
            t!("Bajar"; "mover en una lista"),
        ));
    }
    lineas.push(Linea::nueva("sacar", t!("Quitar de la lista")));
    let p = &cola[i];
    let titulo = if p.adulta && crate::candado::tapado(s) {
        t!("Algo de Adultos").to_owned()
    } else {
        p.titulo.clone()
    };
    Lleva {
        ambito: Ambito::Lateral,
        ..llevar(titulo, String::new(), &icons::PELICULA, lineas)
    }
}

pub(super) fn hacer_con_por_ver(s: &mut State, n: u64, orden: &str) {
    use crate::reproduccion::detras;
    match orden {
        "ver" => detras::abrir_este(s, n),
        "subir" => detras::empujar(s, n, -1),
        "bajar-puesto" => detras::empujar(s, n, 1),
        "sacar" => detras::quitar(s, n),
        _ => {}
    }
}

fn favorita(s: &State, ruta: &std::path::Path) -> Linea {
    let puesta = s.musica.ficha(ruta).is_some_and(|c| c.oida.favorita);
    if puesta {
        Linea::nueva("favorito", t!("Quitar de Favoritos")).icono(&icons::lleno::FAVORITO)
    } else {
        Linea::nueva("favorito", *crate::descarga::A_FAVORITOS)
    }
}

pub(super) fn hacer_con_tema(s: &mut State, n: u64, orden: &str, tx: &mut Tx) {
    let temas = s.musica.cola.temas();
    let Some(i) = temas.iter().position(|t| t.n == n) else {
        return;
    };
    let ruta = temas[i].pieza.ruta.clone();
    match orden {
        "ver" => musica::ir_a_tema(s, n),
        "favorito" => musica::alternar_favorita(s, &ruta),
        "subir" => musica::mover_tema(s, n, i.saturating_sub(1)),
        "bajar-puesto" => musica::mover_tema(s, n, i + 1),
        "finder" => {
            crate::entregar::entregar_archivo(s, &ruta, crate::descarga::Que::Finder, tx);
        }
        "sacar" => musica::quitar_tema(s, n),
        "borrar" => musica::limpiar_cola(s),
        _ => {}
    }
}

/// Lo que suena: su barra, su pantalla entera y su letra.
pub(super) fn de_lo_que_suena(s: &State) -> Lleva {
    let Some(t) = s.musica.cola.actual() else {
        return Lleva::nada();
    };
    let suena = musica::sonando(s);
    let mut lineas = vec![
        if suena {
            Linea::nueva("pausar", t!("Pausar"))
        } else {
            Linea::nueva("seguir", t!("Continuar"))
        },
        Linea::nueva("siguiente", t!("Siguiente"; "una canción")),
        Linea::nueva("anterior", t!("Anterior"; "una canción")),
    ];
    if s.musica.indice.en(&t.pieza.ruta).is_some() {
        lineas.push(favorita(s, &t.pieza.ruta));
    }
    lineas.push(Linea::nueva("ver-cola", t!("Lo que viene después")));
    lineas.push(Linea::nueva(
        "entera",
        if s.musica.a_la_vista() {
            t!("Verlo en pequeño")
        } else {
            t!("Verlo en grande")
        },
    ));
    lineas.push(Linea::nueva("ventanita", t!("Ventana pequeña")));
    lineas.push(Linea::nueva("finder", t!("Mostrar en el Finder")));
    if !s.musica.letra.letra.0.is_empty() {
        lineas.push(Linea::nueva("copiar", t!("Copiar la letra")));
    }
    let mut parar = Linea::nueva("parar", t!("Parar solo"));
    let puesto = s.musica.dormir;
    let minutos = reproduccion::detras::MINUTOS
        .iter()
        .map(|m| Linea::nueva(format!("parar:{m}"), tf!("Dentro de {m} minutos")));
    parar.dentro = Some(Hoja::con_grupos(vec![
        vec![Linea::nueva("parar:no", t!("No parar solo")).marcada(puesto.is_none())],
        minutos.collect(),
    ]));
    lineas.push(parar);
    lineas.push(Linea::nueva("cerrar", t!("Parar y guardar la cola")));
    llevar(t.titulo.clone(), t.artista.clone(), &icons::MUSICA, lineas)
}

pub(super) fn hacer_con_lo_que_suena(s: &mut State, orden: &str, tx: &mut Tx) {
    if let Some(cuando) = orden.strip_prefix("parar:") {
        match cuando.parse() {
            Ok(minutos) => musica::dormir_en(s, minutos),
            Err(_) => musica::dormir(s, None),
        }
        return;
    }
    let ruta = s.musica.cola.actual().map(|t| t.pieza.ruta.clone());
    match (orden, ruta) {
        ("pausar" | "seguir", _) => musica::alternar(s),
        ("siguiente", _) => musica::siguiente(s),
        ("anterior", _) => musica::anterior(s),
        ("favorito", _) => musica::alternar_favorita_actual(s),
        ("ver-cola", _) => musica::desplegar(s, musica::Desplegado::Cola),
        ("entera", _) if s.musica.a_la_vista() => musica::reducir(s),
        ("entera", _) => musica::ampliar(s),
        ("ventanita", _) => musica::alternar_ventanita(s, tx),
        ("finder", Some(ruta)) => {
            crate::entregar::entregar_archivo(s, &ruta, crate::descarga::Que::Finder, tx);
        }
        ("copiar", _) => {
            let versos: Vec<&str> = s.musica.letra.letra.0.iter().map(|v| &*v.texto).collect();
            let letra = versos.join("\n");
            explorar::copiar(s, t!("Letra"; "de una canción"), letra, tx);
        }
        ("cerrar", _) => musica::cerrar(s),
        _ => {}
    }
}
