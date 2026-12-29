//! La paleta (⌘K): escribir dos letras y hacer cualquier cosa de la app, abrir algo tuyo o llegar a un ajuste, a una
//! app o a un archivo del Mac sin buscar el botón. Se usa muchas veces al día: se forma en un instante y se escribe
//! en ella desde el primer fotograma.
//!
//! La misma sale dentro de la ventana y, con un atajo, sola encima de cualquier app ([`crate::llegar::desde_fuera`]).

use std::path::{Path, PathBuf};

use crate::errores::Sujeto;
use crate::idioma::text;
use rune::{
    Cx, El, Icon, Key, KeyEvent, ScrollSpec, SystemMaterial, TextStyle, Transition, Tx, col, el,
    icon, row,
};
use rune_kit::TextInput;

use super::Lienzo;
use super::piezas::{cristal, dato};
use crate::icons;
use crate::llegar::atajos;
use crate::llegar::buscar::{self, Elegida, Hallada, Que as Hallado, casa};
use crate::menus::{self, Sobre, tabla};
use crate::musica;
use crate::ordenes::{ORDENES, Orden};
use crate::recuerdos::Sale;
use crate::runtime;
use crate::state::{Dialogo, Pantalla, State, Tono};

/// Filas de lo que se sabe hacer que se enseñan como mucho, sin contar lo del resto del Mac.
const FILAS: usize = 8;
const ANCHO: f32 = 580.0;

/// Cuál de las dos: la de la ventana o la que sale sola.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Donde {
    Dentro,
    Fuera,
}

/// Lo que hace una fila.
#[derive(Clone, Debug, PartialEq)]
enum Hacer {
    /// Una de la tabla de órdenes, por su identificador.
    Orden(&'static str),
    Buscar(String),
    Preguntar(String),
    Puertos,
    Errores,
    SeguirBusqueda,
    QuieroVerla,
    Pausa,
    Siguiente,
    Anterior,
    Mirar(String),
    Ajuste(&'static str),
    DeCasa(i64, PathBuf),
    /// Por el sitio en el que sale lo escrito.
    Sale(Box<Sale>),
    App(PathBuf),
    Archivo(PathBuf),
}

impl Hacer {
    /// Con qué se reconoce la fila, aunque cambie de sitio, y con qué se aprende que se usa.
    fn clave(&self) -> String {
        match self {
            Self::Orden(id) => format!("orden:{id}"),
            Self::Buscar(_) => "buscar".to_owned(),
            Self::Preguntar(_) => "preguntar".to_owned(),
            Self::Puertos => "orden:puertos".to_owned(),
            Self::Errores => "orden:errores".to_owned(),
            Self::SeguirBusqueda => "orden:seguir-busqueda".to_owned(),
            Self::QuieroVerla => "orden:quiero-verla".to_owned(),
            Self::Pausa => "suena:pausa".to_owned(),
            Self::Siguiente => "suena:siguiente".to_owned(),
            Self::Anterior => "suena:anterior".to_owned(),
            Self::Mirar(id) => format!("descarga:{id}"),
            Self::Ajuste(nombre) => format!("ajuste:{nombre}"),
            Self::DeCasa(id, _) => format!("casa:{id}"),
            Self::Sale(h) => format!("sale:{}:{}", h.clave, h.sitio),
            Self::App(ruta) => format!("app:{}", ruta.display()),
            Self::Archivo(ruta) => format!("archivo:{}", ruta.display()),
        }
    }

    /// Lo que se puede enseñar sin abrirlo.
    fn se_ensena(&self) -> Option<&Path> {
        match self {
            Self::DeCasa(_, ruta) | Self::Archivo(ruta) => Some(ruta),
            _ => None,
        }
    }

    /// De qué es el menú, si es de algo que tiene el suyo.
    fn sobre(&self) -> Option<Sobre> {
        match self {
            Self::Mirar(id) => Some(Sobre::Descarga(id.clone())),
            Self::DeCasa(id, _) => Some(Sobre::Suyos(vec![*id])),
            Self::Sale(h) => h.elemento.map(|id| Sobre::Suyos(vec![id])),
            _ => None,
        }
    }

    /// Se hace sin que haga falta ver la ventana.
    fn sin_ventana(&self) -> bool {
        matches!(
            self,
            Self::Pausa
                | Self::Siguiente
                | Self::Anterior
                | Self::App(_)
                | Self::Orden("pausar-todo" | "seguir-todo" | "tranquilo" | "carpeta")
        )
    }
}

struct Mando {
    icono: &'static Icon,
    nombre: String,
    /// Atajo o situación, a la derecha.
    nota: String,
    hacer: Hacer,
}

fn mando(icono: &'static Icon, nombre: &str, nota: &str, hacer: Hacer) -> Mando {
    Mando {
        icono,
        nombre: nombre.to_owned(),
        nota: nota.to_owned(),
        hacer,
    }
}

/// Cómo se dice una orden aquí, y su icono, que es el de los menús. Nada si ahora no viene a cuento o si ya sale
/// de otra manera.
fn dicha(s: &State, o: &Orden) -> Option<(&'static Icon, String)> {
    if !o.viene_a_cuento(s) {
        return None;
    }
    let icono = tabla::de(&format!("orden:{}", o.id)).map(|v| v.icono);
    let nombre = match o.id {
        // Está abierta, o es la de al lado con otro nombre.
        "paleta" | "ventana" | "ajustes" | "errores" => return None,
        "anadir" => t!("Añadir una descarga"),
        "pausar-todo" => t!("Pausar todas las descargas"),
        "seguir-todo" => t!("Continuar todas las descargas"),
        "privada" => t!("Búsqueda privada con Tor"),
        "tema-auto" | "tema-claro" | "tema-oscuro" if o.marcada.is_some_and(|m| m(s)) => {
            return None;
        }
        "tema-auto" => t!("Apariencia automática"),
        "tema-claro" => t!("Apariencia clara"),
        "tema-oscuro" => t!("Apariencia oscura"),
        id => match a_donde(id) {
            Some(p) => return Some((super::icono_de(p), tf!("Ir a {}", p.titulo()))),
            None => undaload_idioma::texto(o.nombre).trim_end_matches('…'),
        },
    };
    Some((icono.unwrap_or(&icons::AJUSTES), nombre.to_owned()))
}

/// A qué pantalla lleva una orden, si lleva a alguna.
pub(crate) fn a_donde(id: &str) -> Option<Pantalla> {
    Some(match id {
        "ver-buscar" => Pantalla::Buscar,
        "ver-asistente" => Pantalla::Asistente,
        "ver-descargas" => Pantalla::Descargas,
        "ver-biblioteca" => Pantalla::Biblioteca,
        "ver-fuentes" => Pantalla::Fuentes,
        "ver-ajustes" => Pantalla::Ajustes,
        "ver-compartir" => Pantalla::Compartir,
        _ => return None,
    })
}

/// Las que van delante cuando no se ha escrito nada ni se usa nada más que otra cosa.
const DELANTE: [&str; 6] = [
    "anadir",
    "traer",
    "compartir",
    "pausar-todo",
    "seguir-todo",
    "tranquilo",
];

fn de_orden(s: &State, o: &'static Orden) -> Option<Mando> {
    let (icono, nombre) = dicha(s, o)?;
    let puesta = o.marcada.is_some_and(|m| m(s)) && !o.id.starts_with("identidad-");
    let nota = if puesta {
        t!("Activado").to_owned()
    } else {
        atajos::visible_de(&s.preferencias, o.id).unwrap_or_default()
    };
    Some(Mando {
        icono,
        nombre,
        nota,
        hacer: Hacer::Orden(o.id),
    })
}

/// Lo que suena o se ve, si hay algo que parar o que seguir.
fn de_lo_que_suena(s: &State) -> Vec<Mando> {
    let video = s.viendo.as_ref().filter(|v| !v.es_musica());
    let mut lista = Vec::new();
    if let Some(v) = video {
        let (icono, nombre) = if v.parado() {
            (&icons::SEGUIR, t!("Seguir con el vídeo"))
        } else {
            (&icons::PAUSAR, t!("Pausar el vídeo"))
        };
        lista.push(mando(icono, nombre, t!("Pausa"), Hacer::Pausa));
        if v.siguiente.is_some() {
            lista.push(mando(
                &icons::SIGUIENTE,
                t!("Ver el siguiente"),
                "",
                Hacer::Siguiente,
            ));
        }
    } else if s.musica.hay() {
        let (icono, nombre) = if musica::sonando(s) {
            (&icons::PAUSAR, t!("Pausar la música"))
        } else {
            (&icons::SEGUIR, t!("Seguir con la música"))
        };
        lista.extend([
            mando(icono, nombre, t!("Pausa"), Hacer::Pausa),
            mando(
                &icons::SIGUIENTE,
                t!("Canción siguiente"),
                "",
                Hacer::Siguiente,
            ),
            mando(
                &icons::PISTA_ANTERIOR,
                t!("Canción anterior"),
                "",
                Hacer::Anterior,
            ),
        ]);
    }
    lista
}

/// Todo lo que se puede hacer ahora mismo, lo más útil primero.
fn todos(s: &State) -> Vec<Mando> {
    let orden = |id: &str| ORDENES.iter().find(|o| o.id == id);
    let mut lista = de_lo_que_suena(s);
    lista.extend(DELANTE[..3].iter().filter_map(|id| de_orden(s, orden(id)?)));
    if s.hay_errores() {
        lista.push(mando(
            &icons::ALERTA,
            t!("Ver los errores por leer"),
            &crate::errores::cuantos(s.por_leer.iter().filter(|p| !p.resuelto).count()),
            Hacer::Errores,
        ));
    }
    lista.extend(DELANTE[3..].iter().filter_map(|id| de_orden(s, orden(id)?)));
    lista.push(mando(
        &icons::RED,
        t!("Comprobar y abrir los puertos"),
        "",
        Hacer::Puertos,
    ));
    if crate::quiero::propuesta(s).is_some() {
        lista.push(mando(
            &icons::PELICULA,
            t!("Descargar esta película cuando haya una buena copia"),
            "",
            Hacer::QuieroVerla,
        ));
    }
    if crate::seguir_webs::por_seguir(s).is_some() {
        lista.push(mando(
            &icons::CAMPANA,
            t!("Seguir esta búsqueda"),
            "",
            Hacer::SeguirBusqueda,
        ));
    }
    lista.extend(
        ORDENES
            .iter()
            .filter(|o| !DELANTE.contains(&o.id))
            .filter_map(|o| de_orden(s, o)),
    );
    lista
}

fn de_hallada(h: &Hallada) -> Mando {
    let (icono, hacer) = match &h.que {
        Hallado::DeCasa(id, ruta) => (&icons::BIBLIOTECA, Hacer::DeCasa(*id, ruta.clone())),
        Hallado::App(ruta) => (&icons::PROGRAMA, Hacer::App(ruta.clone())),
        Hallado::Archivo(ruta) => (&icons::DOCUMENTO, Hacer::Archivo(ruta.clone())),
    };
    Mando {
        icono,
        nombre: h.nombre.clone(),
        nota: h.nota.clone(),
        hacer,
    }
}

/// Cuánto viene a cuento una fila: lo que se parece a lo escrito y lo que se usa.
fn puntos(s: &State, m: &Mando, escrito: &str) -> f64 {
    let nombre = crate::formato::llano(&m.nombre);
    let escrito = crate::formato::llano(escrito);
    let parecido = if nombre == escrito {
        60.0
    } else if nombre.starts_with(&escrito) {
        30.0
    } else {
        0.0
    };
    let de_que = match m.hacer {
        Hacer::Pausa | Hacer::Siguiente | Hacer::Anterior => 26.0,
        Hacer::DeCasa(..) => 25.0,
        Hacer::Mirar(_) => 24.0,
        Hacer::App(_) => 16.0,
        Hacer::Ajuste(_) => 8.0,
        _ => 20.0,
    };
    parecido + de_que + buscar::uso(s, &m.hacer.clave()).min(8.0) * 6.0
}

fn por_puntos(s: &State, lista: &mut Vec<Mando>, escrito: &str) {
    let mut con: Vec<(f64, Mando)> = std::mem::take(lista)
        .into_iter()
        .map(|m| (puntos(s, &m, escrito), m))
        .collect();
    // Estable: a igualdad, como estaban.
    con.sort_by(|a, b| b.0.total_cmp(&a.0));
    lista.extend(con.into_iter().map(|(_, m)| m));
}

fn mandos(s: &State, escrito: &str) -> Vec<Mando> {
    let escrito = escrito.trim();
    let mut lista = todos(s);
    if escrito.is_empty() {
        // Sin escribir nada, lo que de verdad se repite sube; lo demás, en su orden de siempre.
        let uso = |m: &Mando| match buscar::uso(s, &m.hacer.clave()) {
            n if n >= 2.0 => n,
            _ => 0.0,
        };
        lista.sort_by(|a, b| uso(b).total_cmp(&uso(a)));
        lista.truncate(FILAS);
        return lista;
    }
    let palabras = |m: &Mando| format!("{} {}", m.nombre, m.nota);
    lista.retain(|m| {
        // «Pausa» es lo que se teclea, se llame como se llame.
        casa(&m.nombre, escrito) || m.nota == t!("Pausa") && casa(&palabras(m), escrito)
    });
    lista.extend(
        crate::candado::filas(s)
            .iter()
            .filter(|f| casa(&f.nombre, escrito) || casa(&f.titulo(), escrito))
            .take(3)
            .map(|f| {
                mando(
                    &icons::DESCARGA,
                    &f.titulo(),
                    &if f.comprobando {
                        t!("Comprobando").to_owned()
                    } else {
                        tf!("{:.0} %", f.progreso)
                    },
                    Hacer::Mirar(f.id.clone()),
                )
            }),
    );
    let halladas = &s.llegar.buscar;
    let al_dia = buscar::vale(s, escrito);
    if al_dia {
        // Lo que sigue en Descargas ya sale como descarga.
        let nuevas = halladas
            .de_casa
            .iter()
            .chain(&halladas.apps)
            .map(de_hallada);
        let nuevas: Vec<Mando> = nuevas
            .filter(|n| !lista.iter().any(|m| m.nombre == n.nombre))
            .collect();
        lista.extend(nuevas);
    }
    lista.extend(super::ajustes::que_digan(escrito).take(3).map(|nombre| {
        mando(
            &icons::AJUSTES,
            undaload_idioma::texto(nombre),
            t!("Ajuste"),
            Hacer::Ajuste(nombre),
        )
    }));
    por_puntos(s, &mut lista, escrito);
    lista.truncate(FILAS - 2);
    // Lo escrito siempre se puede buscar o preguntar: la paleta nunca se queda sin salida.
    lista.push(mando(
        &icons::LUPA,
        &tf!("Buscar «{escrito}»"),
        "",
        Hacer::Buscar(escrito.to_owned()),
    ));
    lista.push(mando(
        &icons::ASISTENTE,
        &tf!("Preguntar a Undine «{escrito}»"),
        "",
        Hacer::Preguntar(escrito.to_owned()),
    ));
    // Llega después y va detrás: nada de lo de arriba cambia de sitio.
    let suyo = &s.recuerdos.paleta;
    if suyo.texto == escrito.trim() {
        let ya = |id| {
            lista
                .iter()
                .any(|m| matches!(m.hacer, Hacer::DeCasa(otro, _) if otro == id))
        };
        let salen = crate::recuerdos::se_ensena(s, escrito, &suyo.hallados);
        let salen: Vec<Mando> = salen
            .into_iter()
            .filter(|h| h.elemento.is_none_or(|id| !ya(id)))
            .map(|h| {
                mando(
                    h.icono(),
                    &h.titulo,
                    &h.donde,
                    Hacer::Sale(Box::new(h.clone())),
                )
            })
            .collect();
        lista.extend(salen);
    }
    if al_dia {
        lista.extend(halladas.de_fuera.iter().map(de_hallada));
    }
    lista
}

/// Abre la paleta, o la cierra si ya estaba.
pub fn alternar(s: &mut State) {
    if matches!(s.dialogo, Some(Dialogo::Ordenes { .. })) {
        s.dialogo = None;
    } else {
        s.abrir(Dialogo::Ordenes {
            texto: rune::TextEdit::new(""),
            elegida: Elegida::default(),
        });
    }
}

/// Lo escrito en una de las dos y lo que tiene elegido.
fn abierta(s: &State, donde: Donde) -> Option<(&str, &Elegida)> {
    match donde {
        Donde::Dentro => match &s.dialogo {
            Some(Dialogo::Ordenes { texto, elegida }) => Some((&texto.text, elegida)),
            _ => None,
        },
        Donde::Fuera => {
            let p = s.llegar.desde_fuera.abierta.as_ref()?;
            Some((&p.texto.text, &p.elegida))
        }
    }
}

fn elegir(s: &mut State, donde: Donde, nueva: Elegida) {
    match donde {
        Donde::Dentro => {
            if let Some(Dialogo::Ordenes { elegida, .. }) = &mut s.dialogo {
                *elegida = nueva;
            }
        }
        Donde::Fuera => {
            if let Some(p) = &mut s.llegar.desde_fuera.abierta {
                p.elegida = nueva;
            }
        }
    }
}

/// El puesto de la elegida: al cambiar lo escrito, o si ya no está, se vuelve a la primera.
fn puesto(texto: &str, elegida: &Elegida, lista: &[Mando]) -> usize {
    if elegida.para != texto {
        return 0;
    }
    let suya = |m: &Mando| Some(m.hacer.clave()) == elegida.cual;
    lista.iter().position(suya).unwrap_or(0)
}

/// Una tecla, antes que el campo: las flechas eligen y, con algo elegido con ellas, espacio lo enseña.
fn tecla(s: &mut State, donde: Donde, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // Lo que se escriba se busca en cuanto esté escrito.
    tx.request_poll();
    let Some((texto, elegida)) = abierta(s, donde) else {
        return false;
    };
    let abajo = match &ev.key {
        Key::Down => true,
        Key::Up => false,
        // Sin haber bajado con las flechas, un espacio es un espacio.
        Key::Text(t) if t == " " && elegida.para == texto && elegida.cual.is_some() => {
            let lista = mandos(s, texto);
            let i = puesto(texto, elegida, &lista);
            let Some(ruta) = lista[i].hacer.se_ensena() else {
                return false;
            };
            if let Err(e) = tx.quick_look_path(ruta) {
                let dicho = crate::entregar::sin_abrir(&e);
                s.avisar(Tono::Mal(Sujeto::archivo(ruta)), dicho);
            }
            return true;
        }
        // La tecla de menú y ⇧F10 abren el de la elegida, y no el del campo.
        Key::ContextMenu | Key::Function(10) if donde == Donde::Dentro => {
            if ev.key == Key::Function(10) && !ev.mods.shift {
                return false;
            }
            let lista = mandos(s, texto);
            let hacer = lista[puesto(texto, elegida, &lista)].hacer.clone();
            let ancla = clave_de_fila(&hacer);
            return hacer
                .sobre()
                .map(|sobre| abrir_menu(s, sobre, ancla, tx))
                .is_some();
        }
        _ => return false,
    };
    let texto = texto.to_owned();
    let lista = mandos(s, &texto);
    let i = puesto(&texto, elegida, &lista);
    let nueva = if abajo { i + 1 } else { i + lista.len() - 1 } % lista.len();
    let cual = Some(lista[nueva].hacer.clave());
    tx.scroll_into_view_in("filas-de-la-paleta", clave_de_fila(&lista[nueva].hacer));
    elegir(s, donde, Elegida { para: texto, cual });
    true
}

/// El mismo menú que tiene en su lista. Lo que se elija quita la paleta de en medio.
fn abrir_menu(s: &mut State, sobre: Sobre, ancla: impl Into<rune::PopupAnchor>, tx: &mut Tx) {
    let hoja = menus::hoja(s, &sobre);
    menus::abrir_hoja(s, hoja, ancla, tx, move |s: &mut State, orden, tx| {
        s.dialogo = None;
        menus::hacer(s, &sobre, orden, tx);
    });
}

fn aceptar(s: &mut State, donde: Donde, tx: &mut Tx) {
    let Some((texto, elegida)) = abierta(s, donde) else {
        return;
    };
    let mut lista = mandos(s, texto);
    let i = puesto(texto, elegida, &lista);
    let hacer = lista.swap_remove(i).hacer;
    ejecutar(s, donde, hacer, tx);
}

fn ejecutar(s: &mut State, donde: Donde, hacer: Hacer, tx: &mut Tx) {
    match donde {
        Donde::Dentro => s.dialogo = None,
        Donde::Fuera => {
            crate::llegar::desde_fuera::cerrar(s);
            // El cuadro que hubiera en la ventana es de otra cosa: ahí sigue.
            if !hacer.sin_ventana() {
                crate::sistema::abrir_ventana();
            }
        }
    }
    if !matches!(
        hacer,
        Hacer::Buscar(_) | Hacer::Preguntar(_) | Hacer::Mirar(_)
    ) {
        buscar::usado(s, &hacer.clave());
    }
    match hacer {
        Hacer::Orden(id) => {
            let Some(o) = ORDENES.iter().find(|o| o.id == id) else {
                return;
            };
            (o.hacer)(s, tx);
            if id == "privada" {
                let texto = if s.preferencias.privada {
                    t!("Conectando con Tor para buscar en privado")
                } else {
                    t!("Las búsquedas vuelven a ir sin Tor")
                };
                s.avisar(Tono::Bien, texto);
            }
        }
        Hacer::Buscar(texto) => runtime::buscar_texto(s, &texto),
        Hacer::Preguntar(texto) => {
            runtime::preguntar_esto(s, &texto);
        }
        Hacer::Puertos => {
            super::ajustes::abrir_por(s, super::ajustes::Apartado::Conexion);
            runtime::abrir_puertos(s);
        }
        Hacer::Errores => s.ver_errores(),
        Hacer::SeguirBusqueda => crate::seguir_webs::seguir_busqueda(s),
        Hacer::QuieroVerla => crate::quiero::esperarla(s),
        Hacer::Pausa if s.viendo.as_ref().is_some_and(|v| !v.es_musica()) => {
            crate::reproduccion::alternar_pausa(s);
        }
        Hacer::Pausa => musica::alternar(s),
        Hacer::Siguiente if s.viendo.as_ref().is_some_and(|v| !v.es_musica()) => {
            crate::reproduccion::ver_siguiente(s);
        }
        Hacer::Siguiente => musica::siguiente(s),
        Hacer::Anterior => musica::anterior(s),
        Hacer::Mirar(id) => {
            s.ir_a(Pantalla::Descargas);
            runtime::mirar(s, Some(id));
        }
        Hacer::Ajuste(nombre) => super::ajustes::abrir_uno(s, nombre),
        Hacer::DeCasa(id, _) => crate::biblioteca::acciones::abrir(s, &[id], tx),
        Hacer::Sale(h) => crate::recuerdos::abrir(s, &h, tx),
        Hacer::App(ruta) => {
            if let Err(e) = tx.open_path(&ruta) {
                let dicho = crate::entregar::sin_abrir(&e);
                s.avisar(Tono::Mal(Sujeto::archivo(&ruta)), dicho);
            }
        }
        Hacer::Archivo(ruta) => crate::llegar::abrir::elegido(s, &ruta, tx),
    }
}

/// La paleta, si está abierta. La coloca y la oscurece por detrás [`super::dialogos::capa`].
pub(super) fn capa(s: &State, l: &Lienzo) -> Option<El> {
    let Some(Dialogo::Ordenes { texto, .. }) = &s.dialogo else {
        return None;
    };
    Some(
        cristal(l, col().w((l.ancho - 32.0).min(ANCHO)))
            .key("paleta")
            .role("dialog")
            .label(t!("Acciones"))
            // Se usa muchas veces al día: aparece ya formada, con todo lo que lleva dentro.
            .transition(Transition::none())
            .instant_changes()
            .modal(true, |s: &mut State| s.dialogo = None)
            .children(contenido(s, l, Donde::Dentro, texto)),
    )
}

/// La que sale sola, en su propia ventana.
pub fn ventana(s: &State, cx: &mut Cx<State>) -> El {
    let l = Lienzo::aparte(s, cx);
    let Some(p) = &s.llegar.desde_fuera.abierta else {
        return el().w_full();
    };
    // La que se está cerrando no enseña lo de la nueva.
    if cx.window_key() != Some(p.clave()) {
        return el().w_full();
    }
    cx.no_focus_rescue();
    super::piezas::foco_y_ayudas(cx, &l.k, &l.tk);
    col()
        .key("paleta-sola")
        .role("dialog")
        .label(t!("Acciones de Undaload"))
        .w_full()
        .system_material_with(SystemMaterial::Backdrop, l.tk.trasluz())
        .children(super::escritorio::detras(&l, 0.0))
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .inert()
                .fill(l.tk.pagina()),
        )
        .instant_changes()
        .children(contenido(s, &l, Donde::Fuera, &p.texto))
}

/// El campo y lo que se ha encontrado.
fn contenido(s: &State, l: &Lienzo, donde: Donde, texto: &rune::TextEdit) -> Vec<El> {
    let lista = mandos(s, &texto.text);
    let elegida = abierta(s, donde)
        .map(|(_, e)| e.clone())
        .unwrap_or_default();
    let marcada = puesto(&texto.text, &elegida, &lista);
    let campo = row()
        .w_full()
        .h(l.k.text_size(56.0))
        .px(20.0)
        .gap(12.0)
        .items_center()
        .child(icon(&icons::LUPA, 18.0).color(l.tk.tinta[1]))
        .child(
            TextInput::new(texto)
                .plain()
                .label(t!("Qué quieres hacer"))
                .placeholder(super::piezas::ayuda(t!("Busca, pregunta o haz algo")))
                .width(None)
                .on_edit(move |s: &mut State| {
                    // Pegar o dictar no pasa por ninguna tecla: que se busque también.
                    s.entorno.buzon().despertar();
                    match donde {
                        Donde::Fuera if s.llegar.desde_fuera.abierta.is_some() => {
                            let suya = s.llegar.desde_fuera.abierta.as_mut();
                            &mut suya.expect("se acaba de mirar").texto
                        }
                        _ => match &mut s.dialogo {
                            Some(Dialogo::Ordenes { texto, .. }) => texto,
                            _ => &mut s.consulta,
                        },
                    }
                })
                .on_key_preview(move |s: &mut State, ev, tx| tecla(s, donde, ev, tx))
                .on_submit(move |s: &mut State, tx: &mut Tx| aceptar(s, donde, tx))
                .build(&l.k)
                .key("orden")
                .font(l.k.text(TextStyle::new(16.0, 400.0)))
                .grow(1.0)
                .min_w(0.0),
        );
    let se_ensena = elegida.cual.is_some() && lista[marcada].hacer.se_ensena().is_some();
    // Lo que sale por dentro y lo del resto del Mac van aparte: se ve dónde empiezan.
    let por_dentro = lista.iter().position(|m| matches!(m.hacer, Hacer::Sale(_)));
    let de_fuera = lista
        .iter()
        .position(|m| matches!(m.hacer, Hacer::Archivo(_)));
    let rotulo = |dicho: &'static str, clave: &'static str| {
        dato(l, dicho).key(clave).px(12.0).pt(10.0).pb(4.0)
    };
    let mut filas = Vec::new();
    for (i, m) in lista.into_iter().enumerate() {
        if Some(i) == por_dentro {
            filas.push(rotulo(t!("Sale por dentro"), "sale-por-dentro"));
        }
        if Some(i) == de_fuera {
            filas.push(rotulo(t!("En el resto del Mac"), "en-el-resto-del-mac"));
        }
        filas.push(fila(l, donde, m, i == marcada));
    }
    let alto = match donde {
        Donde::Dentro => (l.alto - 220.0).max(l.k.text_size(200.0)),
        // Su ventana mide lo que lleve: medirse por ella no la dejaría crecer.
        Donde::Fuera => l.k.text_size(560.0),
    };
    let mut partes = vec![
        campo,
        el().w_full().h(1.0).fill(l.tk.line[0]),
        col()
            .key("filas-de-la-paleta")
            .role("group")
            .label(t!("Acciones"))
            .w_full()
            .max_h(alto)
            .scroll(ScrollSpec::default())
            .padding(10.0)
            .gap(2.0)
            .children(filas),
    ];
    if se_ensena {
        partes.push(
            row()
                .key("ayuda-de-la-paleta")
                .w_full()
                .px(20.0)
                .pb(12.0)
                .child(dato(l, t!("↩ lo abre · Espacio lo enseña"))),
        );
    }
    partes
}

fn clave_de_fila(hacer: &Hacer) -> String {
    format!("orden-{}", hacer.clave())
}

fn fila(l: &Lienzo, donde: Donde, m: Mando, marcada: bool) -> El {
    let hacer = m.hacer;
    let sobre = hacer.sobre();
    let tinta = if marcada {
        l.tk.tinta[0]
    } else {
        l.tk.tinta[1]
    };
    let frase = match &hacer {
        Hacer::Sale(h) => Some(h.trozo.clone()),
        _ => None,
    };
    let dicho = [&m.nombre, &m.nota, frase.as_ref().unwrap_or(&String::new())]
        .into_iter()
        .filter(|t| !t.is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" ");
    let mut fila = row()
        .key(clave_de_fila(&hacer))
        .role("button")
        .label(crate::idioma::dicho(dicho))
        .w_full()
        .min_h(l.k.text_size(40.0))
        .px(12.0)
        .gap(12.0)
        .items_center()
        .radius(12.0)
        .press_fill(l.tk.fill[2])
        .on_press(move |s: &mut State, tx: &mut Tx| ejecutar(s, donde, hacer.clone(), tx))
        .child(icon(m.icono, 17.0).color(if marcada { l.tk.accent } else { tinta }))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .py(if frase.is_some() { 7.0 } else { 0.0 })
                .gap(2.0)
                .child(
                    text(m.nombre)
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .children(frase.map(|f| dato(l, f).truncate())),
        );
    if let (Donde::Dentro, Some(sobre)) = (donde, sobre) {
        fila = fila.on_secondary_press(move |s: &mut State, p, tx: &mut Tx| {
            abrir_menu(s, sobre.clone(), p, tx);
        });
    }
    fila = if marcada {
        fila.fill(l.tk.fill[2])
    } else {
        fila.hover_fill(l.tk.fill[1])
    };
    if !m.nota.is_empty() {
        fila = fila.child(
            dato(l, m.nota)
                .color(tinta)
                .truncate()
                .max_w((l.ancho * 0.3).min(220.0)),
        );
    }
    fila
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn con_el_candado_echado_no_encuentra_lo_de_adultos() {
        let mut s = State::default();
        let suya = crate::escenas::ESCENAS.iter().find(|e| e.0 == "descargas");
        (suya.expect("la escena").1)(&mut s);
        let f = s.filas()[0].clone();
        crate::continuar::marcar_adulta(&mut s, &f.id);
        let titulo = f.titulo();
        let palabra = titulo.split(' ').next().expect("palabra").to_owned();
        let la_encuentra = |s: &State| {
            mandos(s, &palabra)
                .iter()
                .any(|m| matches!(&m.hacer, Hacer::Mirar(id) if *id == f.id))
        };
        assert!(la_encuentra(&s));
        s.preferencias.con_candado = true;
        assert!(!la_encuentra(&s));
    }

    fn con(texto: &str) -> State {
        let mut s = State::default();
        alternar(&mut s);
        if let Some(Dialogo::Ordenes { texto: t, .. }) = &mut s.dialogo {
            *t = rune::TextEdit::new(texto);
        }
        s
    }

    fn pulsa(s: &mut State, key: Key) -> bool {
        tecla(s, Donde::Dentro, &KeyEvent::from(key), &mut Tx::default())
    }

    fn marcada(s: &State) -> Hacer {
        let (texto, e) = abierta(s, Donde::Dentro).expect("abierta");
        let mut lista = mandos(s, texto);
        let i = puesto(texto, e, &lista);
        lista.swap_remove(i).hacer
    }

    #[test]
    fn lo_escrito_siempre_tiene_salida_y_la_eleccion_vuelve_arriba() {
        let s = State::default();
        let lista = mandos(&s, "zxqv");
        assert_eq!(lista.len(), 2);
        assert_eq!(lista[0].hacer, Hacer::Buscar("zxqv".into()));
        let antes = Elegida {
            para: "zxqv".into(),
            cual: Some("preguntar".into()),
        };
        assert_eq!(puesto("zxqv", &antes, &lista), 1);
        assert_eq!(puesto("zxqvw", &antes, &lista), 0);
    }

    /// Todo lo que está en los menús se puede hacer desde aquí, o tiene quien lo diga por él.
    #[test]
    fn no_falta_ninguna_orden() {
        let mut s = State::default();
        s.entorno.descargas = Some("/x".into());
        // Sin un campo a la vista, «Buscar donde estás» haría lo mismo que «Buscar en todas las fuentes», que ya está.
        let buscar = Hacer::Orden("buscar-todo");
        assert!(todos(&s).iter().all(|m| m.hacer != buscar));
        s.campo_de_aqui.set(Some(("filtro-biblioteca", true)));
        let hay: Vec<_> = todos(&s).into_iter().map(|m| m.hacer).collect();
        for o in ORDENES {
            let sale = hay.contains(&Hacer::Orden(o.id));
            let a_proposito = [
                "paleta",
                "ventana",
                "buscar-en-descargas",
                "ajustes",
                "errores",
                "pausar-todo",
                "seguir-todo",
                "flotante",
                "leer-imagen",
                "tema-auto",
                // A su tamaño no hay nada que reducir.
                "reducir",
                "sin-ampliar",
                // Sin nada que ver no hay entre qué elegir.
                "que-veo",
            ]
            .contains(&o.id);
            assert_eq!(sale, !a_proposito, "{}", o.id);
        }
        let mut claves: Vec<_> = hay.iter().map(Hacer::clave).collect();
        claves.sort_unstable();
        let cuantas = claves.len();
        claves.dedup();
        assert_eq!(claves.len(), cuantas, "dos filas con la misma clave");
        s.apariencia.ampliacion = 150;
        let hay: Vec<_> = todos(&s).into_iter().map(|m| m.hacer).collect();
        for id in ["ampliar", "reducir", "sin-ampliar"] {
            assert!(hay.contains(&Hacer::Orden(id)), "{id}, ampliada");
        }
        let con_que_ver = crate::escenas::ESCENAS.iter().find(|e| e.0 == "que-veo");
        con_que_ver.expect("escena").1(&mut s);
        let que_veo = Hacer::Orden("que-veo");
        assert!(todos(&s).iter().any(|m| m.hacer == que_veo));
    }

    #[test]
    fn lo_que_se_usa_sube_y_sin_escribir_tambien() {
        let mut s = State::default();
        let puesto = |s: &State, escrito: &str, id: &'static str| {
            let lista = mandos(s, escrito);
            lista.iter().position(|m| m.hacer == Hacer::Orden(id))
        };
        assert_eq!(puesto(&s, "", "ayuda"), None);
        for _ in 0..4 {
            buscar::usado(&mut s, "orden:ayuda");
        }
        assert_eq!(puesto(&s, "", "ayuda"), Some(0));
        let antes = puesto(&s, "ir", "ver-fuentes");
        for _ in 0..4 {
            buscar::usado(&mut s, "orden:ver-fuentes");
        }
        assert_ne!(antes, Some(0));
        assert_eq!(puesto(&s, "ir", "ver-fuentes"), Some(0));
    }

    /// Spotlight contesta después: lo elegido sigue siendo lo mismo y lo de arriba no se mueve.
    #[test]
    fn lo_que_llega_tarde_no_cambia_lo_que_se_abre() {
        let mut s = con("metro");
        buscar::de_muestra(&mut s, "metro");
        s.llegar.buscar.de_fuera.clear();
        let antes: Vec<_> = mandos(&s, "metro")
            .iter()
            .map(|m| m.hacer.clave())
            .collect();
        for _ in 0..antes.len() - 1 {
            assert!(pulsa(&mut s, Key::Down));
        }
        assert!(matches!(marcada(&s), Hacer::Preguntar(_)));
        buscar::de_muestra(&mut s, "metro");
        let ahora: Vec<_> = mandos(&s, "metro")
            .iter()
            .map(|m| m.hacer.clave())
            .collect();
        assert_eq!(ahora[..antes.len()], antes);
        assert!(ahora.len() > antes.len());
        assert!(matches!(marcada(&s), Hacer::Preguntar(_)));
    }

    #[test]
    fn el_espacio_escribe_hasta_que_se_baja_con_las_flechas() {
        let mut s = con("metro");
        buscar::de_muestra(&mut s, "metro");
        let espacio = || Key::Text(" ".into());
        assert!(!pulsa(&mut s, espacio()), "aún se está escribiendo");
        let casa = |h: &Hacer| h.se_ensena().is_some();
        while !casa(&marcada(&s)) || abierta(&s, Donde::Dentro).unwrap().1.cual.is_none() {
            assert!(pulsa(&mut s, Key::Down));
        }
        assert!(pulsa(&mut s, espacio()), "lo enseña");
    }

    #[test]
    fn se_llega_a_un_ajuste_por_su_nombre() {
        let mut s = con("doble clic");
        let Hacer::Ajuste(cual) = marcada(&s) else {
            panic!("{:?}", marcada(&s));
        };
        aceptar(&mut s, Donde::Dentro, &mut Tx::default());
        assert_eq!(s.pantalla, Pantalla::Ajustes);
        assert_eq!(s.selectores.filtro.text, cual);
    }
}
