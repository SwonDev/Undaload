//! El fondo de cada pantalla, las secciones del lateral y los apartados de la Biblioteca: lo que se hace con el
//! sitio y no con algo que haya en él.

use rune::{TextEdit, Tx};
use undaload_engines::musica::Lista;

use super::super::tabla::Ambito;
use super::super::{Cabecera, Dibujo, Hoja, Linea};
use super::Lleva;
use crate::biblioteca::acciones::{self, Cuadro};
use crate::biblioteca::lectura::Clase;
use crate::biblioteca::{self, Filtro, Orden as OrdenDeBiblioteca, Sitio, Vista, organizar};
use crate::descarga::Que;
use crate::errores::Aviso;
use crate::formato;
use crate::icons;
use crate::lista;
use crate::llegar::atajos;
use crate::musica::{self, listas};
use crate::ordenes::ORDENES;
use crate::runtime;
use crate::state::{Orden, Pantalla, State, Tono};
use crate::vista::{ajustes, icono_de};

/// Una de la barra de menús, con el nombre y la tecla que tiene allí. Nada si ahora no haría nada.
pub(super) fn orden(s: &State, id: &str) -> Option<Linea> {
    let o = ORDENES.iter().find(|o| o.id == id && o.viene_a_cuento(s))?;
    // Van dentro de «Al acabar todo»: repetirlo en cada una sobra.
    let corto = o.nombre.strip_prefix("Al acabar, ");
    let nombre = corto.map_or_else(
        || undaload_idioma::texto(o.nombre).to_owned(),
        |corto| crate::idioma::dicho(crate::formato::mayuscula(corto)),
    );
    let mut l = Linea::nueva(format!("orden:{id}"), nombre);
    l.marcada = o.marcada.map(|puesta| puesta(s));
    l.tecla = atajos::visible_de(&s.preferencias, id).unwrap_or_default();
    Some(l)
}

fn ordenes<const N: usize>(s: &State, ids: [&str; N]) -> Vec<Linea> {
    ids.into_iter().filter_map(|id| orden(s, id)).collect()
}

/// La hace, si es una de esas.
pub(super) fn hacer_orden(s: &mut State, elegida: &str, tx: &mut Tx) -> bool {
    let suya = elegida
        .strip_prefix("orden:")
        .and_then(|id| ORDENES.iter().find(|o| o.id == id));
    if let Some(o) = suya {
        (o.hacer)(s, tx);
    }
    suya.is_some()
}

/// Elegir uno de varios: el que está puesto lleva su marca.
fn de_varios<T: Copy + PartialEq>(
    (id, nombre): (&str, &str),
    todos: &[T],
    puesto: T,
    dicho: impl Fn(T) -> &'static str,
) -> Linea {
    let lineas = todos
        .iter()
        .enumerate()
        .map(|(i, t)| Linea::nueva(format!("{id}:{i}"), dicho(*t)).marcada(*t == puesto))
        .collect();
    let mut l = Linea::nueva(id, nombre);
    l.dentro = Some(Hoja::de(lineas));
    l
}

/// Lo elegido de [`de_varios`].
fn elegido<T: Copy>(orden: &str, id: &str, todos: &[T]) -> Option<T> {
    let i = orden.strip_prefix(id)?.strip_prefix(':')?;
    todos.get(i.parse::<usize>().ok()?).copied()
}

fn de_resultados(o: Orden) -> &'static str {
    match o {
        Orden::Mejores => t!("Lo mejor primero"),
        Orden::Compartidos => t!("Lo más compartido"),
        Orden::Tamano => t!("Lo más grande"),
        Orden::TamanoMenor => t!("Lo más pequeño"),
        Orden::Recientes => t!("Lo más reciente"),
        Orden::Calidad => t!("La mejor calidad"),
        Orden::Fuente => t!("Por fuente"),
        Orden::FuentePorNombre => t!("Por el nombre de la fuente"),
        Orden::MenosCompartidos => t!("Lo menos compartido"),
        Orden::Antiguos => t!("Lo más antiguo"),
        Orden::PeorCalidad => t!("La peor calidad"),
    }
}

const AL_REVES: &str = "ordenar-por:al-reves";

pub(super) fn de_pantalla(s: &State, p: Pantalla) -> Lleva {
    let en_musica = p == Pantalla::Biblioteca && s.pantalla == p && musica::en_su_seccion(s);
    let mut lineas = Vec::new();
    if s.pantalla != p {
        lineas.push(Linea::nueva("ir", tf!("Ir a {}", p.titulo())));
    }
    match p {
        Pantalla::Buscar => {
            lineas.extend(ordenes(
                s,
                ["buscar-fuentes", "pegar-enlace", "anadir", "privada"],
            ));
            if s.pantalla == p && s.busqueda.is_some() && !s.resultados.is_empty() {
                lineas.push(de_varios(
                    ("ordenar-por", t!("Ordenar por")),
                    &Orden::TODOS,
                    s.orden,
                    de_resultados,
                ));
            }
            lineas.extend(ordenes(s, ["explorar-modelos", "navegador"]));
        }
        Pantalla::Asistente => {
            if !s.mensajes.is_empty() {
                lineas.push(Linea::nueva("nueva", t!("Empezar otra conversación")));
            }
            // Con la lista delante, pedirla otra vez no haría nada: se vuelve de ella.
            lineas.push(if s.pantalla == p && s.conversaciones.a_la_vista {
                Linea::nueva("volver", t!("Volver a la conversación"))
            } else {
                Linea::nueva("ver-como", t!("Conversaciones")).icono(&icons::ASISTENTE)
            });
        }
        Pantalla::Descargas => {
            lineas.extend(ordenes(
                s,
                [
                    "anadir",
                    "pegar-enlace",
                    "pausar-todo",
                    "seguir-todo",
                    "buscar-en-descargas",
                    "carpeta",
                    "tranquilo",
                    "al-acabar-salir",
                    "al-acabar-dormir",
                    "al-acabar-apagar",
                    "traer",
                ],
            ));
            if s.pantalla == p && !crate::vista::descargas::vacia(s) {
                if s.lista.caben_columnas.get() {
                    lineas.push(de_varios(
                        ("ver-como", t!("Ver como")),
                        &[false, true],
                        s.preferencias.lista_descargas.en_columnas,
                        en_filas_o_columnas,
                    ));
                }
                lineas.push(orden_de_descargas(s));
            }
            let en_ella =
                s.pantalla == Pantalla::Biblioteca && s.biblioteca.sitio == Sitio::Papelera;
            if !s.biblioteca.papelera.is_empty() && !en_ella {
                lineas.push(Linea::nueva("ver-papelera", t!("Ver la Papelera")));
            }
        }
        Pantalla::Biblioteca if en_musica => {
            lineas.push(Linea::nueva("nueva", t!("Lista nueva…")));
            lineas.push(Linea::nueva("carpeta-de-musica", t!("Añadir una carpeta…")));
            lineas.push(Linea::nueva(
                "traer-lista",
                t!("Traer listas (.m3u o Apple Music)…"),
            ));
            if s.musica.vista.borrada.is_some() {
                lineas.push(Linea::nueva(
                    "como-de-serie",
                    t!("Recuperar la lista borrada"),
                ));
            }
        }
        Pantalla::Biblioteca => {
            let g = &s.preferencias.biblioteca;
            lineas.extend(orden(s, "carpeta-biblioteca"));
            lineas.extend(orden(s, "que-veo"));
            lineas.push(Linea::nueva("nueva", t!("Nueva colección…")));
            // Donde no se ven sus archivos, cambiaría cómo se ven sin que se notara.
            let con_archivos = !matches!(
                s.biblioteca.sitio,
                Sitio::Papelera | Sitio::Espacio | Sitio::Semana | Sitio::Compras
            );
            if s.pantalla == p && con_archivos {
                lineas.push(de_varios(
                    ("ver-como", t!("Ver como")),
                    &Vista::TODAS,
                    g.vista,
                    Vista::nombre,
                ));
                lineas.push(por_orden(s));
                lineas.push(de_varios(
                    ("filtrar", t!("Enseñar")),
                    &Filtro::TODOS,
                    s.biblioteca.filtro,
                    Filtro::nombre,
                ));
                if !s.biblioteca.entradas.is_empty() {
                    lineas.push(Linea::nueva("organizar", t!("Poner en carpetas…")));
                }
            }
            if crate::compras::se_ofrece(s) && s.biblioteca.sitio != Sitio::Compras {
                lineas.push(Linea::nueva("compras", t!("Tus compras en itch.io")));
            }
            // Desde otra sección no se vería lo que vuelve.
            if s.pantalla == p {
                lineas.extend(deshacer(s));
            }
        }
        Pantalla::Compartir => {
            lineas.push(Linea::nueva("nueva", t!("Compartir una carpeta…")));
            lineas.push(Linea::nueva("mandar", t!("Compartir un archivo…")));
            lineas.push(Linea::nueva("pegar", t!("Abrir una invitación…")));
            let suyas = &s.carpetas.foto.suyas;
            if suyas.iter().any(|c| !c.ficha.parada) {
                lineas.push(Linea::nueva(
                    "pausar-todas",
                    t!("Parar todo lo que compartes"),
                ));
            } else if !suyas.is_empty() {
                lineas.push(Linea::nueva("seguir-todas", t!("Seguir compartiendo todo")));
            }
        }
        Pantalla::Fuentes => {
            lineas.push(Linea::nueva("nueva", t!("Añadir un canal…")));
            lineas.push(Linea::nueva("buscador", t!("Añadir un buscador…")));
            if !s.preferencias.canales.is_empty() {
                lineas.push(Linea::nueva("probar", t!("Leer otra vez tus canales")));
            }
        }
        Pantalla::Ajustes => {
            lineas.push(de_varios(
                ("ver-como", t!("Ir a un apartado")),
                &ajustes::Apartado::TODOS,
                s.selectores.apartado,
                ajustes::Apartado::nombre,
            ));
            lineas.extend(ordenes(
                s,
                ["tema-auto", "tema-claro", "tema-oscuro", "ayuda", "errores"],
            ));
        }
    }
    let titulo = if en_musica { t!("Música") } else { p.titulo() };
    Lleva {
        cabecera: Some(Cabecera {
            titulo: titulo.to_owned(),
            que_es: String::new(),
            dibujo: Dibujo::Icono(if en_musica {
                &icons::MUSICA
            } else {
                icono_de(p)
            }),
        }),
        ambito: Ambito::Otro,
        lineas,
    }
}

/// Deshacer lo último que se ha hecho en la Biblioteca.
fn deshacer(s: &State) -> Option<Linea> {
    let ultima = s.biblioteca.vueltas.last()?;
    let mut l = Linea::nueva(
        "orden:deshacer-biblioteca",
        tf!("Deshacer «{}»", ultima.titulo()),
    );
    l.tecla = "⌘Z".into();
    Some(l)
}

/// Lo que queda vacío en la Papelera.
pub(super) fn de_papelera(s: &State) -> Lleva {
    let mut lineas = vec![Linea::nueva("repetir", t!("Volver a leer la Papelera"))];
    lineas.extend(deshacer(s));
    if !s.biblioteca.papelera.is_empty() {
        lineas.push(Linea::nueva("borrar", t!("Vaciar…")));
    }
    del_marco(t!("Papelera"), String::new(), &icons::PAPELERA, lineas)
}

pub(super) fn hacer_en_la_papelera(s: &mut State, orden: &str, tx: &mut Tx) {
    if hacer_orden(s, orden, tx) {
        return;
    }
    match orden {
        "repetir" => acciones::releer_papelera(s),
        "borrar" => {
            let todos = s.biblioteca.papelera.iter().map(|p| p.apunte).collect();
            acciones::preguntar_vaciar(s, todos);
        }
        _ => {}
    }
}

/// Algo tirado que sigue en la Papelera.
pub(super) fn de_tirado(s: &State, apunte: i64) -> Lleva {
    let b = &s.biblioteca;
    let Some(p) = b.papelera.iter().find(|p| p.apunte == apunte) else {
        return Lleva::nada();
    };
    // El Finder diría el nombre que aquí no se dice.
    let sin_nombre =
        !crate::adultos::se_leen_en_la_papelera(s) && biblioteca::tirado_de_adultos(b, p);
    let titulo = if sin_nombre {
        t!("Algo de Adultos").to_owned()
    } else {
        p.nombre()
    };
    let mut lineas = vec![Linea::nueva("devolver", t!("Devolver"))];
    if !sin_nombre {
        lineas.push(Linea::nueva("finder", t!("Mostrar en el Finder")));
    }
    lineas.push(Linea::nueva("borrar", t!("Borrar…")));
    del_marco(&titulo, formato::tamano(p.tamano), &icons::PAPELERA, lineas)
}

pub(super) fn hacer_con_tirado(s: &mut State, apunte: i64, orden: &str, tx: &mut Tx) {
    // Con el menú abierto ha podido vaciarse.
    let tirados = &s.biblioteca.papelera;
    let Some(donde) = tirados
        .iter()
        .find(|p| p.apunte == apunte)
        .map(|p| p.a.clone())
    else {
        return;
    };
    match orden {
        "devolver" => acciones::devolver(s, apunte),
        "finder" => crate::entregar::entregar_archivo(s, &donde, Que::Finder, tx),
        "borrar" => acciones::preguntar_vaciar(s, vec![apunte]),
        _ => {}
    }
}

fn del_marco(
    titulo: &str,
    que_es: String,
    icono: &'static rune::Icon,
    lineas: Vec<Linea>,
) -> Lleva {
    Lleva {
        cabecera: Some(Cabecera {
            titulo: titulo.to_owned(),
            que_es,
            dibujo: Dibujo::Icono(icono),
        }),
        ambito: Ambito::Otro,
        lineas,
    }
}

pub(super) fn de_marca(s: &State) -> Lleva {
    let mut lineas = Vec::new();
    if let Some(mut lateral) = orden(s, "lateral") {
        lateral.nombre = if s.lateral.is_open() {
            t!("Ocultar el lateral").to_owned()
        } else {
            t!("Mostrar el lateral").to_owned()
        };
        lateral.marcada = None;
        lineas.push(lateral);
    }
    if s.lateral.is_open() {
        if s.lateral.width() < s.lateral.max_width() {
            lineas.push(Linea::nueva("lateral-ancho", t!("Ensanchar el lateral")));
        }
        if s.lateral.width() > s.lateral.min_width() {
            lineas.push(Linea::nueva("lateral-estrecho", t!("Estrechar el lateral")));
        }
    }
    lineas.extend(ordenes(s, ["paleta", "tranquilo", "ajustes", "ayuda"]));
    if s.errores_por_leer() > 0 {
        lineas.extend(orden(s, "errores"));
    }
    del_marco(t!("Undaload"), String::new(), &icons::MARCA, lineas)
}

/// Lo que se hace con todas las copias a la vez, donde no caben sus botones.
pub(super) fn de_compras(s: &State) -> Lleva {
    let ocupado = s.compras.mirando.is_some() || s.compras.comprobando;
    let linea = |id: &str, nombre: &str| {
        let mut l = Linea::nueva(id, nombre);
        l.no = ocupado.then(|| t!("espera a que acabe lo que está haciendo").to_owned());
        l
    };
    let mut lineas = Vec::new();
    if s.compras.registro.copias.is_empty() {
        lineas.push(Linea::nueva("ir", t!("Volver a la Biblioteca")).icono(&icons::VOLVER));
    } else {
        if crate::cuentas::lista(s, undaload_sources::cuentas::Sitio::Itch) {
            lineas.push(linea("compras-nuevas", t!("Buscar versiones nuevas")));
        }
        lineas.push(linea("compras-comprobar", t!("Comprobar copias")));
    }
    del_marco(
        t!("Tus compras en itch.io"),
        String::new(),
        &icons::BOLSA,
        lineas,
    )
}

pub(super) fn hacer_con_compras(s: &mut State, orden: &str) {
    match orden {
        "compras-nuevas" => crate::compras::guardar::mirar_nuevas(s),
        "compras-comprobar" => crate::compras::guardar::comprobar(s),
        "ir" => biblioteca::ir(s, Sitio::Todo),
        _ => {}
    }
}

pub(super) fn de_disco(s: &State) -> Lleva {
    let mut lineas = vec![Linea::nueva("hacer-sitio", t!("Hacer sitio"))];
    // Mientras se muda todo a otra, no se puede elegir una tercera.
    if s.mudando.is_none() && s.entorno.descargas.is_some() {
        lineas.push(Linea::nueva(
            "carpeta-nueva",
            t!("Guardar en otra carpeta…"),
        ));
    }
    lineas.extend(orden(s, "carpeta"));
    let que_es = s.disco.map_or_else(String::new, |(libre, total)| {
        tf!(
            "{} libres de {}",
            formato::tamano(libre),
            formato::tamano(total)
        )
    });
    del_marco(t!("El disco"), que_es, &icons::DISCO, lineas)
}

pub(super) fn de_conexion(s: &State) -> Lleva {
    let mut lineas = vec![Linea::nueva("ir", t!("Ver cómo está")).icono(&icons::INFO)];
    lineas.extend(ordenes(s, ["tranquilo", "privada"]));
    lineas.push(Linea::nueva("ajustes", t!("Ajustes de conexión")));
    let dicho = crate::conexion::de(s).texto.to_owned();
    del_marco(t!("La conexión"), dicho, &icons::RED, lineas)
}

/// Lo que cambia el lateral de una vez desde su menú.
const UN_POCO: f32 = 40.0;

/// Lo mismo que arrastrar su borde, para quien no puede arrastrar.
fn ensanchar_el_lateral(s: &mut State, cuanto: f32) {
    let (menor, mayor) = (s.lateral.min_width(), s.lateral.max_width());
    s.lateral
        .set_width((s.lateral.width() + cuanto).clamp(menor, mayor));
}

/// Lo que se hace con la marca y con el pie del lateral.
pub(super) fn hacer_en_el_marco(s: &mut State, orden: &str, tx: &mut Tx) {
    if hacer_orden(s, orden, tx) {
        return;
    }
    match orden {
        "hacer-sitio" => crate::sitio::hacer(s),
        "lateral-ancho" => ensanchar_el_lateral(s, UN_POCO),
        "lateral-estrecho" => ensanchar_el_lateral(s, -UN_POCO),
        "carpeta-nueva" => runtime::elegir_general(tx),
        "ir" => crate::conexion::explicar(s),
        "ajustes" => ajustes::abrir_por(s, ajustes::Apartado::Conexion),
        _ => {}
    }
}

/// Lo que se puede hacer desde un aviso, que son dos cosas como mucho.
const DEL_AVISO: [&str; 2] = ["aviso", "aviso-2"];

pub(super) fn de_aviso(s: &State, a: &Aviso) -> Lleva {
    let mut lineas = Vec::new();
    for (cual, accion) in DEL_AVISO.into_iter().zip(s.acciones_del_aviso(a)) {
        lineas.push(Linea::nueva(cual, accion.nombre()).icono(accion.icono()));
    }
    if s.lleva_a_la_papelera(a) {
        lineas.push(Linea::nueva("ver-papelera", t!("Ver la Papelera")));
    }
    lineas.push(Linea::nueva("copiar", t!("Copiar lo que dice")));
    if s.errores_por_leer() > 0 && a.lleva != Some(crate::errores::Lleva::Errores) {
        lineas.extend(orden(s, "errores"));
    }
    lineas.push(Linea::nueva("cerrar", t!("Cerrar el aviso")));
    let icono = match a.tono {
        Tono::Bien => &icons::HECHO,
        Tono::Ojo | Tono::Mal(_) => &icons::ALERTA,
    };
    del_marco(&a.texto, a.detalle.clone(), icono, lineas)
}

pub(super) fn hacer_con_aviso(s: &mut State, a: &Aviso, orden: &str, tx: &mut Tx) {
    if hacer_orden(s, orden, tx) {
        return;
    }
    if let Some(i) = DEL_AVISO.iter().position(|o| *o == orden) {
        if let Some(accion) = s.acciones_del_aviso(a).into_iter().nth(i) {
            crate::errores::hacer_del_aviso(s, accion, tx);
        }
        return;
    }
    match orden {
        "ver-papelera" => s.seguir_a_la_papelera(),
        "copiar" => {
            let partes = [&a.texto, &a.detalle].into_iter().filter(|t| !t.is_empty());
            let dicho: Vec<&str> = partes.map(String::as_str).collect();
            crate::explorar::copiar(s, t!("Lo que decía"), dicho.join("\n"), tx);
        }
        // Mientras se elegía ha podido salir otro: ese no se cierra.
        "cerrar" if s.aviso.as_ref().is_some_and(|b| b.texto == a.texto) => s.cerrar_aviso(),
        _ => {}
    }
}

pub(super) fn hacer_en_pantalla(s: &mut State, p: Pantalla, orden: &str, tx: &mut Tx) {
    if orden == "ir" {
        return match p {
            Pantalla::Biblioteca => crate::donde::a_la_biblioteca(s),
            _ => s.ir_a(p),
        };
    }
    // Lo que se elige se ve: desde el lateral se puede estar en otra.
    if s.pantalla != p && !orden.starts_with("orden:") {
        s.ir_a(p);
    }
    if hacer_orden(s, orden, tx) {
        return;
    }
    match (p, orden) {
        (Pantalla::Buscar, _) => {
            if let Some(o) = elegido(orden, "ordenar-por", &Orden::TODOS) {
                s.orden = o;
                s.soltar_orden();
                // Con todas las filas cambiando de sitio, unas pasarían por encima de otras.
                tx.instant();
            }
        }
        (Pantalla::Asistente, "nueva") => runtime::empezar_de_nuevo(s),
        (Pantalla::Asistente, "volver") => crate::conversaciones::dejar_la_lista(s),
        (Pantalla::Asistente, _) => s.conversaciones.a_la_vista = true,
        (Pantalla::Descargas, "ver-papelera") => biblioteca::ir(s, Sitio::Papelera),
        (Pantalla::Descargas, AL_REVES) => lista::gustar(s, |g| g.al_reves = !g.al_reves, tx),
        (Pantalla::Descargas, _) => {
            if let Some(columnas) = elegido(orden, "ver-como", &[false, true]) {
                lista::gustar(s, |g| g.en_columnas = columnas, tx);
            } else if let Some(o) = elegido(orden, "ordenar-por", &lista::Orden::TODOS) {
                lista::gustar(
                    s,
                    |g| {
                        g.al_reves &= o != lista::Orden::Estado;
                        g.orden = o;
                    },
                    tx,
                );
            }
        }
        (Pantalla::Biblioteca, "carpeta-de-musica") => acciones::elegir_carpeta(s, tx),
        (Pantalla::Biblioteca, "traer-lista") => listas::importar(tx),
        (Pantalla::Biblioteca, "como-de-serie") => listas::recuperar(s),
        (Pantalla::Biblioteca, "nueva") if musica::en_su_seccion(s) => {
            listas::escribir(s, Lista::default());
        }
        (Pantalla::Biblioteca, "nueva") => nueva_coleccion(s),
        (Pantalla::Biblioteca, "organizar") => organizar::las_que_se_ven(s),
        (Pantalla::Biblioteca, "compras") => crate::compras::ir(s),
        (Pantalla::Biblioteca, AL_REVES) => biblioteca::gustar(s, |g| g.al_reves = !g.al_reves),
        (Pantalla::Biblioteca, _) => {
            if let Some(v) = elegido(orden, "ver-como", &Vista::TODAS) {
                biblioteca::gustar(s, |g| g.vista = v);
            } else if let Some(o) = elegido(orden, "ordenar-por", &OrdenDeBiblioteca::TODOS) {
                biblioteca::ordenar_por(s, o);
            } else if let Some(f) = elegido(orden, "filtrar", &Filtro::TODOS) {
                biblioteca::filtrar(s, f);
            }
        }
        (Pantalla::Compartir, "nueva") => crate::carpetas::elegir(tx),
        (Pantalla::Compartir, "mandar") => runtime::elegir_archivo_para_compartir(tx),
        (Pantalla::Compartir, "pegar") => crate::carpetas::abrir_invitacion(s, ""),
        (Pantalla::Compartir, "pausar-todas" | "seguir-todas") => {
            crate::carpetas::parar_todo(s, orden == "pausar-todas");
        }
        (Pantalla::Fuentes, "nueva") => runtime::abrir_canal(s),
        (Pantalla::Fuentes, "buscador") => runtime::abrir_indexador(s),
        (Pantalla::Fuentes, "probar") => runtime::mirar_novedades(s),
        (Pantalla::Ajustes, _) => {
            if let Some(a) = elegido(orden, "ver-como", &ajustes::Apartado::TODOS) {
                ajustes::abrir_por(s, a);
            }
        }
        _ => {}
    }
}

/// El menú del botón que dice cómo está ordenada la Biblioteca: el mismo que hay en el de su fondo.
pub(super) fn ordenes_de_biblioteca(s: &State) -> Hoja {
    por_orden(s).dentro.unwrap_or_default()
}

fn en_filas_o_columnas(columnas: bool) -> &'static str {
    if columnas {
        t!("Columnas")
    } else {
        t!("Filas")
    }
}

fn orden_de_descargas(s: &State) -> Linea {
    let g = &s.preferencias.lista_descargas;
    let mut por = de_varios(
        ("ordenar-por", t!("Ordenar por")),
        &lista::Orden::TODOS,
        g.orden,
        lista::Orden::nombre,
    );
    // Por estado van en grupos: no hay revés.
    if let Some(dentro) = por
        .dentro
        .as_mut()
        .filter(|_| g.orden != lista::Orden::Estado)
    {
        let al_reves = Linea::nueva(AL_REVES, t!("Al revés")).marcada(g.al_reves);
        dentro.grupos.push(vec![al_reves]);
    }
    por
}

/// El menú del botón que dice cómo está ordenada la lista de Descargas, con cómo se ve donde caben columnas.
pub(super) fn ordenes_de_descargas(s: &State) -> Hoja {
    let mut hoja = orden_de_descargas(s).dentro.unwrap_or_default();
    if s.lista.caben_columnas.get() {
        let puestas = s.preferencias.lista_descargas.en_columnas;
        let otra = format!("ver-como:{}", usize::from(!puestas));
        let columnas = Linea::nueva(otra, t!("En columnas")).marcada(puestas);
        match hoja.grupos.get_mut(1) {
            Some(ultimo) => ultimo.push(columnas),
            None => hoja.grupos.push(vec![columnas]),
        }
    }
    hoja
}

fn por_orden(s: &State) -> Linea {
    let g = &s.preferencias.biblioteca;
    let mut por = de_varios(
        ("ordenar-por", t!("Ordenar por")),
        &OrdenDeBiblioteca::TODOS,
        g.orden,
        OrdenDeBiblioteca::nombre,
    );
    if let Some(dentro) = &mut por.dentro {
        let al_reves = Linea::nueva(AL_REVES, t!("Al revés")).marcada(g.al_reves);
        dentro.grupos.push(vec![al_reves]);
    }
    por
}

fn nueva_coleccion(s: &mut State) {
    acciones::cuadro(
        s,
        Cuadro::NombreDeColeccion {
            id: None,
            texto: TextEdit::new(""),
        },
    );
}

/// Un apartado de la Biblioteca en el lateral.
pub(super) fn de_clase(s: &State, c: Clase) -> Lleva {
    use crate::vista::apartados;
    let vistas = apartados::a_la_vista(s);
    let puesto = vistas.iter().position(|x| *x == c);
    let mut lineas = vec![Linea::nueva("ir", tf!("Ir a {}", c.titulo()))];
    if puesto.is_some_and(|i| i > 0) {
        lineas.push(Linea::nueva("subir", t!("Subir"; "mover en una lista")));
    }
    if puesto.is_some_and(|i| i + 1 < vistas.len()) {
        lineas.push(Linea::nueva(
            "bajar-puesto",
            t!("Bajar"; "mover en una lista"),
        ));
    }
    let g = &s.preferencias.biblioteca;
    if !g.ocultas.is_empty() {
        lineas.push(Linea::nueva(
            "mostrar-todos",
            t!("Mostrar todos los apartados"),
        ));
    }
    if !g.puestos.is_empty() {
        lineas.push(Linea::nueva("como-de-serie", t!("Restablecer el orden")));
    }
    lineas.push(Linea::nueva("ocultar", tf!("Ocultar «{}»", c.titulo())));
    del_lateral(c.titulo().to_owned(), c.icono(), lineas)
}

fn del_lateral(titulo: String, icono: &'static rune::Icon, lineas: Vec<Linea>) -> Lleva {
    Lleva {
        cabecera: Some(Cabecera {
            titulo,
            que_es: t!("Biblioteca").to_owned(),
            dibujo: Dibujo::Icono(icono),
        }),
        ambito: Ambito::Lateral,
        lineas,
    }
}

pub(super) fn hacer_con_clase(s: &mut State, c: Clase, orden: &str) {
    use crate::vista::apartados;
    match orden {
        "ir" => biblioteca::ir(s, Sitio::Clase(c)),
        "subir" => apartados::mover(s, c, -1),
        "bajar-puesto" => apartados::mover(s, c, 1),
        "ocultar" => {
            biblioteca::gustar(s, |g| {
                g.ocultas.insert(c.id().to_owned());
            });
            crate::recuerdos::poner_al_dia_ya(s);
        }
        "mostrar-todos" => {
            biblioteca::gustar(s, |g| g.ocultas.clear());
            crate::recuerdos::poner_al_dia_ya(s);
        }
        "como-de-serie" => biblioteca::gustar(s, |g| g.puestos.clear()),
        _ => {}
    }
}

/// Una colección, los favoritos, lo de adultos, la Papelera…: el resto del lateral de la Biblioteca.
pub(super) fn de_sitio(s: &State, sitio: &Sitio, titulo: &str) -> Lleva {
    let mut lineas = vec![Linea::nueva("ir", t!("Abrir")).icono(&icons::ABRIR)];
    let mut icono = &icons::BIBLIOTECA;
    match sitio {
        Sitio::Coleccion(id) => {
            icono = &icons::COLECCION;
            let todas = &s.biblioteca.colecciones;
            let puesto = todas.iter().position(|c| c.id == *id);
            lineas.push(Linea::nueva("nombre", t!("Cambiar el nombre…")));
            if puesto.is_some_and(|i| i > 0) {
                lineas.push(Linea::nueva("subir", t!("Subir"; "mover en una lista")));
            }
            if puesto.is_some_and(|i| i + 1 < todas.len()) {
                lineas.push(Linea::nueva(
                    "bajar-puesto",
                    t!("Bajar"; "mover en una lista"),
                ));
            }
            lineas.push(Linea::nueva("borrar", t!("Borrar la colección")));
        }
        Sitio::Papelera => icono = &icons::PAPELERA,
        Sitio::Favoritos => icono = &icons::FAVORITO,
        Sitio::Adultos => icono = &icons::ADULTOS,
        _ => {}
    }
    lineas.push(Linea::nueva("nueva", t!("Nueva colección…")));
    del_lateral(titulo.to_owned(), icono, lineas)
}

pub(super) fn hacer_con_sitio(s: &mut State, sitio: &Sitio, orden: &str) {
    match (orden, sitio) {
        ("ir", _) => biblioteca::ir(s, sitio.clone()),
        ("nueva", _) => nueva_coleccion(s),
        ("nombre", Sitio::Coleccion(id)) => {
            let suya = s.biblioteca.colecciones.iter().find(|c| c.id == *id);
            let nombre = suya.map_or_else(String::new, |c| c.nombre.clone());
            acciones::cuadro(
                s,
                Cuadro::NombreDeColeccion {
                    id: Some(*id),
                    texto: TextEdit::new(&nombre),
                },
            );
        }
        ("subir", Sitio::Coleccion(id)) => acciones::mover_coleccion(s, *id, -1),
        ("bajar-puesto", Sitio::Coleccion(id)) => acciones::mover_coleccion(s, *id, 1),
        ("borrar", Sitio::Coleccion(id)) => acciones::borrar_coleccion(s, *id),
        _ => {}
    }
}

/// Un tema de la persona, en Ajustes.
pub(super) fn de_mi_tema(s: &State, id: &str) -> Lleva {
    let Some(t) = s.mis_temas.uno(id) else {
        return Lleva::nada();
    };
    let puesto = matches!(s.apariencia.cual(), crate::apariencia::Cual::Suyo(p) if p.id == id);
    super::llevar(
        t.nombre.clone(),
        t!("Tema tuyo").to_owned(),
        &icons::GOTA,
        vec![
            Linea::nueva("ir", t!("Usar este tema")).marcada(puesto),
            Linea::nueva("compartir", t!("Guardar para compartir…")),
            Linea::nueva("quitar", t!("Quitar el tema")),
        ],
    )
}

pub(super) fn hacer_con_mi_tema(s: &mut State, id: &str, orden: &str, tx: &mut Tx) {
    match orden {
        "ir" => crate::mis_temas::elegir(s, id),
        "compartir" => crate::mis_temas::compartir(s, id, tx),
        "quitar" => crate::mis_temas::quitar(s, id),
        _ => {}
    }
}

/// Una extensión de la persona.
pub(super) fn de_mi_extension(s: &State, id: &str) -> Lleva {
    let Some(p) = s.mis_extensiones.una(id) else {
        return Lleva::nada();
    };
    use undaload_extensiones::Clase;
    let panel = p.encendida && matches!(p.clase(), Clase::Panel | Clase::Verbo);
    let mut lineas = Vec::new();
    if panel {
        lineas.push(Linea::nueva("panel", t!("Abrir el panel")));
    }
    lineas.push(Linea::nueva("alternar", t!("Encendida")).marcada(p.encendida));
    lineas.push(Linea::nueva("ver", t!("Ver o cambiar el código…")));
    lineas.push(Linea::nueva("compartir", t!("Guardar para compartir…")));
    lineas.push(Linea::nueva("quitar", t!("Quitar la extensión")));
    super::llevar(
        p.nombre().to_owned(),
        t!("Extensión tuya").to_owned(),
        &icons::CODIGO,
        lineas,
    )
}

pub(super) fn hacer_con_mi_extension(s: &mut State, id: &str, orden: &str, tx: &mut Tx) {
    use crate::mis_extensiones as suyas;
    match orden {
        "panel" => suyas::abrir_panel(s, id),
        "alternar" => suyas::alternar(s, id),
        "ver" => suyas::abrir_la_suya(s, id),
        "compartir" => suyas::compartir(s, id, tx),
        "quitar" => suyas::quitar(s, id),
        _ => {}
    }
}
