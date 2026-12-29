//! Las órdenes de la app: una sola tabla de la que salen la barra de menús y la ayuda con los
//! atajos, para que no puedan decir cosas distintas.

use std::cell::RefCell;

use rune::{Key, KeyEvent, MenuItem, Mods, Tx};

use crate::al_acabar::AlAcabar;
use crate::donde;
use crate::errores::Sujeto;
use crate::llegar::atajos;
use crate::menus::tabla;
use crate::reproduccion;
use crate::reproduccion::mandos::MANDOS;
use crate::runtime;
use crate::state::{Dialogo, Fila, Pantalla, State, Tono};
use crate::temas::Identidad;
use crate::theme::Tema;

/// Menú en el que va una orden. Los nombres son los que Rune traduce y coloca como en cualquier
/// app de Mac.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    /// El de la app.
    Undaload,
    Archivo,
    Edicion,
    Visualizacion,
    Reproduccion,
    Descargas,
    Ventana,
    Ayuda,
}

impl Menu {
    /// Todos, en el orden en que se ven.
    pub const TODOS: [Self; 8] = [
        Self::Undaload,
        Self::Archivo,
        Self::Edicion,
        Self::Visualizacion,
        Self::Reproduccion,
        Self::Descargas,
        Self::Ventana,
        Self::Ayuda,
    ];

    /// Nombre visible.
    pub fn titulo(self) -> &'static str {
        match self {
            Self::Undaload => t!("Undaload"),
            Self::Archivo => t!("Archivo"),
            Self::Edicion => t!("Edición"),
            Self::Visualizacion => t!("Visualización"),
            Self::Reproduccion => t!("Reproducción"),
            Self::Descargas => t!("Descargas"),
            Self::Ventana => t!("Ventana"),
            Self::Ayuda => t!("Ayuda"),
        }
    }

    /// Nombre interno; `None` es el menú de la app.
    fn interno(self) -> Option<&'static str> {
        match self {
            Self::Undaload => None,
            Self::Archivo => Some("File"),
            Self::Edicion => Some("Edit"),
            Self::Visualizacion => Some("View"),
            Self::Reproduccion => Some("Reproducción"),
            Self::Descargas => Some("Descargas"),
            Self::Ventana => Some("Window"),
            Self::Ayuda => Some("Help"),
        }
    }
}

/// Una orden de la app.
pub struct Orden {
    /// Identificador del elemento del menú.
    pub id: &'static str,
    pub menu: Menu,
    pub nombre: &'static str,
    /// Atajo de serie, escrito como lo lee Rune. La persona puede cambiarlo: el de ahora lo dice
    /// [`atajos::de_orden`].
    pub atajo: Option<&'static str>,
    pub hacer: fn(&mut State, &mut Tx),
    /// Para las que se marcan: si ahora está puesta.
    pub marcada: Option<fn(&State) -> bool>,
    /// Va separada de la anterior.
    pub separada: bool,
}

const fn orden(
    id: &'static str,
    menu: Menu,
    nombre: &'static str,
    atajo: Option<&'static str>,
    hacer: fn(&mut State, &mut Tx),
) -> Orden {
    Orden {
        id,
        menu,
        nombre,
        atajo,
        hacer,
        marcada: None,
        separada: false,
    }
}

impl Orden {
    const fn separada(mut self) -> Self {
        self.separada = true;
        self
    }

    const fn con_marca(mut self, marca: fn(&State) -> bool) -> Self {
        self.marcada = Some(marca);
        self
    }

    /// ¿Haría algo ahora? Los menús de la app y la paleta no ofrecen la que no.
    pub(crate) fn viene_a_cuento(&self, s: &State) -> bool {
        let en_alguna =
            |que: fn(&State, &Fila) -> bool| s.filas_hechas().iter().any(|f| f.viva && que(s, f));
        match self.id {
            "pausar-todo" => en_alguna(crate::descarga::se_puede_pausar),
            "seguir-todo" => en_alguna(crate::descarga::se_puede_seguir),
            "carpeta" => s.entorno.descargas.is_some(),
            "que-veo" => crate::hoy::se_ofrece(s),
            "buscar-en-descargas" => !s.filas_hechas().is_empty(),
            // Sin un campo a la vista sería «Buscar en todas las fuentes».
            "buscar-todo" => s.campo_de_aqui.get().is_some() || s.visor.abierto.is_some(),
            "ampliar" => s.apariencia.otra_ampliacion(true).is_some(),
            "reducir" | "sin-ampliar" => s.apariencia.ampliado() > 100,
            "flotante" | "leer-imagen" => s.viendo.is_some() || s.visor.abierto.is_some(),
            _ => true,
        }
    }

    /// El atajo de serie como se escribe en un Mac: «⇧⌘N». El que tenga ahora lo dice [`atajos`].
    #[cfg(test)]
    fn atajo_visible(&self) -> Option<String> {
        self.atajo.map(atajos::visible)
    }
}

/// ⌘F: al campo de donde se está. Si no lo hay, o ya se está en él sin haber escrito nada, a Buscar.
fn buscar_donde_se_esta(s: &mut State, tx: &mut Tx) {
    let con_cuadro = s.dialogo.is_some();
    if !con_cuadro && crate::visor::buscar_dentro(s, tx) {
        return;
    }
    // Lo que tapa la ventana tapa también el campo de detrás.
    let campo = s.campo_de_aqui.get();
    let campo = campo.filter(|_| con_cuadro || !crate::vista::tapada(s));
    match campo.filter(|(clave, vacio)| !(*vacio && tx.focus_within(clave))) {
        Some((clave, _)) => tx.focus(clave, true),
        // Un cuadro espera respuesta: detrás de él no se va a ningún sitio.
        None if con_cuadro => {}
        None => ir_al_buscador(s, tx),
    }
}

/// Lleva el cursor al buscador, esté donde esté. Lo que tapaba la ventana se cierra por donde iba.
pub fn ir_al_buscador(s: &mut State, tx: &mut Tx) {
    let video = reproduccion::en_la_ventana(s).is_some_and(|v| v.ampliada && v.entera.get());
    if video || s.visor.abierto.is_some() && s.visor.entero.get() {
        tx.set_full_screen(false);
    }
    s.ir_a(Pantalla::Buscar);
    s.soltar_ficha_de(Pantalla::Buscar);
    tx.focus_when_shown("consulta", true);
}

pub(crate) fn poner_tema(s: &mut State, tema: Tema) {
    s.tema = tema;
    runtime::preferir(s, |p| p.tema = tema.id().to_owned());
}

/// ⌘O. En la Biblioteca y en Descargas abre lo elegido, como el Finder; sin nada elegido, pregunta qué archivo.
fn abrir_algo(s: &mut State, tx: &mut Tx) {
    let ev = KeyEvent {
        key: Key::Command('o'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    };
    let abierto = !crate::vista::tapada(s)
        && match s.pantalla {
            Pantalla::Biblioteca => crate::vista::biblioteca::atajos(s, &ev, tx),
            Pantalla::Descargas => crate::elegidas::atajos(s, &ev, tx),
            _ => false,
        };
    if !abierto {
        crate::llegar::abrir::elegir(tx);
    }
}

/// Lee el portapapeles solo cuando se pide, y dice si no había nada que bajar.
pub fn anadir_lo_copiado(_: &mut State, tx: &mut Tx) {
    tx.read_clipboard(|s: &mut State, copiado, _| runtime::pegar_pedido(s, copiado.text()));
}

/// Elegirlo otra vez lo quita.
fn alternar_al_acabar(s: &mut State, que: AlAcabar) {
    let nuevo = if s.bandeja.al_acabar == que {
        AlAcabar::Nada
    } else {
        que
    };
    crate::al_acabar::elegir(s, nuevo);
    if nuevo != AlAcabar::Nada {
        s.avisar(
            Tono::Bien,
            match nuevo {
                AlAcabar::Dormir => {
                    t!("Cuando acabe todo, el Mac se dormirá. Te aviso un minuto antes")
                }
                AlAcabar::Apagar => {
                    t!("Cuando acabe todo, el Mac se apagará. Te aviso un minuto antes")
                }
                _ => t!("Cuando acabe todo, saldré"),
            },
        );
    }
}

fn abrir_carpeta(s: &mut State, tx: &mut Tx) {
    if let Some(carpeta) = s.entorno.descargas.clone() {
        crate::entregar::abrir_carpeta(s, &carpeta, tx);
    }
}

/// Con qué se va a un minuto de lo que se ve: una letra sola la tienen ya otros mandos.
pub const IR_A_UN_MINUTO: &str = "cmd+j";

/// Todas, en el orden en que salen en sus menús.
pub const ORDENES: &[Orden] = &[
    orden(
        "ajustes",
        Menu::Undaload,
        "Ajustes…",
        Some("cmd+,"),
        |s, _| {
            s.ir_a(Pantalla::Ajustes);
        },
    ),
    orden(
        "anadir",
        Menu::Archivo,
        "Añadir una descarga…",
        Some("cmd+n"),
        |s, _| runtime::abrir_anadir(s),
    ),
    orden(
        "abrir-archivo",
        Menu::Archivo,
        "Abrir…",
        Some("cmd+o"),
        abrir_algo,
    ),
    orden(
        "navegador",
        Menu::Archivo,
        "Abrir el navegador",
        Some("cmd+shift+b"),
        |s, _| crate::navegador::puente::abrir(s, None),
    ),
    orden(
        "pegar-enlace",
        Menu::Archivo,
        "Añadir lo copiado",
        Some("cmd+shift+v"),
        anadir_lo_copiado,
    ),
    orden(
        "compartir",
        Menu::Archivo,
        "Compartir un archivo o una carpeta…",
        Some("cmd+shift+n"),
        runtime::elegir_para_compartir,
    ),
    orden(
        "traer",
        Menu::Archivo,
        "Traer de otro programa…",
        None,
        |s, _| crate::torrents::abrir_traer(s),
    )
    .separada(),
    orden(
        "analizar",
        Menu::Archivo,
        "Analizar un archivo o una carpeta…",
        None,
        crate::llegar::examen::elegir,
    )
    .separada(),
    orden(
        "quitar-app",
        Menu::Archivo,
        "Quitar una app del todo…",
        None,
        |s, _| crate::llegar::apps::abrir(s),
    ),
    orden(
        "carpeta-biblioteca",
        Menu::Archivo,
        "Añadir una carpeta a la Biblioteca…",
        None,
        crate::biblioteca::acciones::elegir_carpeta,
    ),
    orden(
        "servidor-biblioteca",
        Menu::Archivo,
        "Añadir tu Jellyfin o tu Emby…",
        None,
        |s, _| crate::servidores::anadir(s),
    ),
    orden(
        "carpeta",
        Menu::Archivo,
        "Abrir la carpeta de descargas",
        Some("cmd+shift+o"),
        abrir_carpeta,
    ),
    orden(
        "leer-imagen",
        Menu::Edicion,
        "Copiar el texto que se ve en la imagen",
        Some("cmd+shift+c"),
        |s, _| crate::reproduccion::captura::leer_lo_que_se_ve(s),
    )
    .separada(),
    orden(
        "visto",
        Menu::Edicion,
        "Marcar como visto o no visto",
        Some("cmd+u"),
        |s, _| crate::vistos::alternar(s),
    )
    .separada(),
    orden(
        "deshacer-biblioteca",
        Menu::Edicion,
        "Deshacer lo último",
        None,
        |s, _| crate::biblioteca::acciones::deshacer_lo_ultimo(s),
    )
    .separada(),
    orden(
        "buscar-todo",
        Menu::Edicion,
        "Buscar donde estás",
        Some("cmd+f"),
        buscar_donde_se_esta,
    )
    .separada(),
    orden(
        "buscar-fuentes",
        Menu::Edicion,
        "Buscar en todas las fuentes",
        None,
        ir_al_buscador,
    ),
    orden(
        "buscar-en-descargas",
        Menu::Edicion,
        "Buscar en Descargas",
        Some("alt+cmd+f"),
        |s, tx| {
            s.ir_a(Pantalla::Descargas);
            // Sin ninguna no hay entre qué buscar.
            if !s.filas_hechas().is_empty() {
                s.busca_en_descargas = true;
                tx.focus_when_shown(crate::vista::descargas::FILTRO, true);
            }
        },
    ),
    orden(
        "ver-buscar",
        Menu::Visualizacion,
        "Buscar",
        Some("cmd+1"),
        |s, tx| {
            donde::pulsar_seccion(s, Pantalla::Buscar, false, tx);
        },
    ),
    orden(
        "explorar-modelos",
        Menu::Visualizacion,
        "Explorar modelos de IA",
        Some("cmd+shift+m"),
        |s, _| crate::explorar::volver(s),
    ),
    orden(
        "ver-asistente",
        Menu::Visualizacion,
        "Asistente",
        Some("cmd+2"),
        |s, tx| donde::pulsar_seccion(s, Pantalla::Asistente, false, tx),
    ),
    orden(
        "ver-descargas",
        Menu::Visualizacion,
        "Descargas",
        Some("cmd+3"),
        |s, tx| donde::pulsar_seccion(s, Pantalla::Descargas, false, tx),
    ),
    orden(
        "ver-biblioteca",
        Menu::Visualizacion,
        "Biblioteca",
        Some("cmd+4"),
        |s, tx| donde::pulsar_seccion(s, Pantalla::Biblioteca, false, tx),
    ),
    orden(
        "ver-fuentes",
        Menu::Visualizacion,
        "Fuentes",
        Some("cmd+5"),
        |s, tx| {
            donde::pulsar_seccion(s, Pantalla::Fuentes, false, tx);
        },
    ),
    orden(
        "ver-ajustes",
        Menu::Visualizacion,
        "Ajustes",
        Some("cmd+6"),
        |s, tx| {
            donde::pulsar_seccion(s, Pantalla::Ajustes, false, tx);
        },
    ),
    orden(
        "ver-compartir",
        Menu::Visualizacion,
        "Compartir",
        Some("cmd+7"),
        |s, tx| donde::pulsar_seccion(s, Pantalla::Compartir, false, tx),
    ),
    orden(
        "que-veo",
        Menu::Visualizacion,
        "¿Qué veo hoy?",
        None,
        |s, _| crate::hoy::abrir(s),
    ),
    orden(
        "ver-musica",
        Menu::Visualizacion,
        "Música",
        Some("ctrl+cmd+m"),
        |s, _| crate::musica::ir_a_su_seccion(s),
    ),
    orden(
        "atras",
        Menu::Visualizacion,
        "Volver a donde estabas",
        Some("cmd+["),
        |s, tx| {
            donde::pedir_atras(s, tx);
        },
    )
    .separada(),
    orden(
        "adelante",
        Menu::Visualizacion,
        "Ir adelante",
        Some("cmd+]"),
        |s, tx| {
            donde::pedir_adelante(s, tx);
        },
    ),
    orden(
        "lateral",
        Menu::Visualizacion,
        "Mostrar u ocultar el lateral",
        Some("ctrl+cmd+s"),
        |s, _| crate::vista::alternar_lateral(s),
    )
    .separada(),
    orden(
        "ampliar",
        Menu::Visualizacion,
        "Ampliar todo",
        Some("cmd+plus"),
        |s, tx| crate::vista::cambiar_ampliacion(s, true, tx),
    )
    .separada(),
    orden(
        "reducir",
        Menu::Visualizacion,
        "Reducir",
        Some("cmd+-"),
        |s, tx| crate::vista::cambiar_ampliacion(s, false, tx),
    ),
    orden(
        "sin-ampliar",
        Menu::Visualizacion,
        "Tamaño real",
        None,
        |s, _| crate::vista::poner_ampliacion(s, crate::apariencia::AMPLIACIONES[0]),
    ),
    orden(
        "paleta",
        Menu::Visualizacion,
        "Acciones…",
        Some("cmd+k"),
        |s, _| crate::vista::paleta::alternar(s),
    )
    .separada(),
    orden(
        "flotante",
        Menu::Visualizacion,
        "Vídeo en ventana flotante",
        Some("ctrl+cmd+p"),
        |s, tx| {
            if reproduccion::se_puede_sacar(s) {
                reproduccion::alternar_flotante(s, tx);
            } else {
                s.avisar(
                    Tono::Mal(Sujeto::LaApp),
                    "Abre antes un vídeo para verlo en la ventana flotante",
                );
            }
        },
    )
    .con_marca(|s| s.flotante.is_some()),
    orden(
        "tema-auto",
        Menu::Visualizacion,
        "Tema como el del sistema",
        None,
        |s, _| poner_tema(s, Tema::Auto),
    )
    .con_marca(|s| s.tema == Tema::Auto)
    .separada(),
    orden(
        "tema-claro",
        Menu::Visualizacion,
        "Tema claro",
        None,
        |s, _| {
            poner_tema(s, Tema::Claro);
        },
    )
    .con_marca(|s| s.tema == Tema::Claro),
    orden(
        "tema-oscuro",
        Menu::Visualizacion,
        "Tema oscuro",
        None,
        |s, _| {
            poner_tema(s, Tema::Oscuro);
        },
    )
    .con_marca(|s| s.tema == Tema::Oscuro),
    orden(
        "identidad-marea",
        Menu::Visualizacion,
        "Color: Marea",
        None,
        |s, _| crate::vista::elegir_identidad(s, Identidad::Marea),
    )
    .con_marca(|s| s.apariencia.es(Identidad::Marea))
    .separada(),
    orden(
        "identidad-abisal",
        Menu::Visualizacion,
        "Color: Abisal",
        None,
        |s, _| crate::vista::elegir_identidad(s, Identidad::Abisal),
    )
    .con_marca(|s| s.apariencia.es(Identidad::Abisal)),
    orden(
        "identidad-coral",
        Menu::Visualizacion,
        "Color: Coral",
        None,
        |s, _| crate::vista::elegir_identidad(s, Identidad::Coral),
    )
    .con_marca(|s| s.apariencia.es(Identidad::Coral)),
    orden(
        "identidad-arrecife",
        Menu::Visualizacion,
        "Color: Arrecife",
        None,
        |s, _| crate::vista::elegir_identidad(s, Identidad::Arrecife),
    )
    .con_marca(|s| s.apariencia.es(Identidad::Arrecife)),
    orden(
        "identidad-aurora",
        Menu::Visualizacion,
        "Color: Aurora",
        None,
        |s, _| crate::vista::elegir_identidad(s, Identidad::Aurora),
    )
    .con_marca(|s| s.apariencia.es(Identidad::Aurora)),
    orden(
        "identidad-cerezo",
        Menu::Visualizacion,
        "Color: Cerezo",
        None,
        |s, _| crate::vista::elegir_identidad(s, Identidad::Cerezo),
    )
    .con_marca(|s| s.apariencia.es(Identidad::Cerezo)),
    orden(
        "identidad-medusa",
        Menu::Visualizacion,
        "Color: Medusa",
        None,
        |s, _| crate::vista::elegir_identidad(s, Identidad::Medusa),
    )
    .con_marca(|s| s.apariencia.es(Identidad::Medusa)),
    orden(
        "identidad-ambar",
        Menu::Visualizacion,
        "Color: Ámbar",
        None,
        |s, _| crate::vista::elegir_identidad(s, Identidad::Ambar),
    )
    .con_marca(|s| s.apariencia.es(Identidad::Ambar)),
    orden(
        "identidad-tinta",
        Menu::Visualizacion,
        "Color: Tinta",
        None,
        |s, _| crate::vista::elegir_identidad(s, Identidad::Tinta),
    )
    .con_marca(|s| s.apariencia.es(Identidad::Tinta)),
    orden(
        "identidad-grafito",
        Menu::Visualizacion,
        "Color: Grafito",
        None,
        |s, _| crate::vista::elegir_identidad(s, Identidad::Grafito),
    )
    .con_marca(|s| s.apariencia.es(Identidad::Grafito)),
    orden(
        "pausar-todo",
        Menu::Descargas,
        "Pausar todas",
        Some("alt+cmd+p"),
        |s, _| runtime::pausar_todo(s),
    ),
    orden(
        "seguir-todo",
        Menu::Descargas,
        "Continuar todas",
        Some("alt+cmd+r"),
        |s, _| runtime::seguir_todo(s),
    ),
    orden(
        "como-van",
        Menu::Descargas,
        "Decir cómo van las descargas",
        Some("alt+cmd+i"),
        |s, _| {
            let dicho = crate::voz::como_van(s);
            s.avisar(Tono::Bien, dicho);
        },
    ),
    orden(
        "tranquilo",
        Menu::Descargas,
        "Modo tranquilo",
        None,
        |s, _| runtime::alternar_tranquilo(s),
    )
    .con_marca(|s| s.tranquilo)
    .separada(),
    orden(
        "al-acabar-salir",
        Menu::Descargas,
        "Al acabar, salir de Undaload",
        None,
        |s, _| alternar_al_acabar(s, AlAcabar::Salir),
    )
    .con_marca(|s| s.bandeja.al_acabar == AlAcabar::Salir)
    .separada(),
    orden(
        "al-acabar-dormir",
        Menu::Descargas,
        "Al acabar, dormir el Mac",
        None,
        |s, _| alternar_al_acabar(s, AlAcabar::Dormir),
    )
    .con_marca(|s| s.bandeja.al_acabar == AlAcabar::Dormir),
    orden(
        "al-acabar-apagar",
        Menu::Descargas,
        "Al acabar, apagar el Mac",
        None,
        |s, _| alternar_al_acabar(s, AlAcabar::Apagar),
    )
    .con_marca(|s| s.bandeja.al_acabar == AlAcabar::Apagar),
    orden(
        "privada",
        Menu::Descargas,
        "Búsqueda privada",
        None,
        |s, _| runtime::alternar_privada(s),
    )
    .con_marca(|s| s.preferencias.privada)
    .separada(),
    orden(
        "errores",
        Menu::Ventana,
        "Errores por leer…",
        None,
        |s, _| s.ver_errores(),
    ),
    orden(
        "ventana",
        Menu::Ventana,
        "Ventana de Undaload",
        Some("cmd+0"),
        |_, _| crate::sistema::abrir_ventana(),
    )
    .separada(),
    orden(
        "ayuda",
        Menu::Ayuda,
        "Ayuda de Undaload y atajos",
        Some("shift+cmd+/"),
        |s, _| s.abrir(Dialogo::Ayuda),
    ),
    #[cfg(debug_assertions)]
    orden(
        "probar-delfin",
        Menu::Ayuda,
        "Probar el delfín",
        None,
        |s, _| {
            if !crate::delfin::lanzar(s) {
                s.avisar(
                    Tono::Mal(Sujeto::LaApp),
                    "Aquí no hay mar en calma donde saltar",
                );
            }
        },
    )
    .separada(),
    #[cfg(debug_assertions)]
    orden(
        "probar-tsunami",
        Menu::Ayuda,
        "Probar el tsunami, sin borrar nada",
        None,
        |s, _| crate::tsunami::lanzar(s),
    ),
];

/// La barra de menús según está ahora la app. Cualquier orden enseña antes la ventana, que puede
/// estar cerrada: lo que pida no puede quedarse sin verse.
pub fn menus(s: Option<&State>) -> Vec<MenuItem<State>> {
    let mut elementos = vec![
        MenuItem::about(t!("Acerca de Undaload"), |s: &mut State, _| {
            crate::sistema::abrir_ventana();
            s.abrir(Dialogo::AcercaDe);
        })
        .id(ACERCA_DE),
    ];
    let mut puesta_la_reproduccion = false;
    let mut colores = Vec::new();
    for o in ORDENES {
        let color = del_color(o);
        if color.is_none() && !colores.is_empty() {
            colores.extend(s.map(los_suyos).unwrap_or_default());
            elementos.push(submenu_del_color(std::mem::take(&mut colores)));
        }
        // Va detrás de Visualización: Rune coloca los menús donde aparecen.
        if o.menu == Menu::Descargas && !std::mem::replace(&mut puesta_la_reproduccion, true) {
            elementos.extend(de_reproduccion(s));
        }
        let hacer = o.hacer;
        let mut elemento = MenuItem::with_action(
            color.map_or_else(|| undaload_idioma::texto(o.nombre), Identidad::nombre),
            move |s: &mut State, tx: &mut Tx| {
                crate::sistema::abrir_ventana();
                hacer(s, tx);
            },
        )
        .id(o.id);
        // Lo que va en un submenú ya está en su sitio.
        if let Some(menu) = o.menu.interno().filter(|_| color.is_none()) {
            elemento = elemento.menu(menu);
        }
        let atajo = s.map_or(o.atajo, |s| atajos::de_orden(&s.preferencias, o));
        // Mientras se graba uno, macOS no se queda con las teclas: llegan a quien las espera.
        let atajo = atajo.filter(|_| !s.is_some_and(|s| atajos::esperando(s).is_some()));
        // Uno guardado por otra versión puede no entenderse: el menú va igual, sin él.
        if let Some(atajo) = atajo.and_then(|a| a.parse().ok()) {
            elemento = elemento.key_equivalent(atajo);
        }
        if let Some(marcada) = o.marcada {
            elemento = elemento.checked(s.is_some_and(marcada));
        }
        if o.separada {
            let mut raya = MenuItem::separator();
            if let Some(menu) = o.menu.interno() {
                raya = raya.menu(menu);
            }
            elementos.push(raya);
        }
        if color.is_some() {
            colores.push(elemento);
        } else {
            elementos.push(elemento);
        }
    }
    elementos.extend(s.map(del_dock).unwrap_or_default());
    elementos
}

/// El color que pone una orden. Son diez y se cambian una vez: van recogidos, y no ocupando media pantalla.
fn del_color(o: &Orden) -> Option<Identidad> {
    let id = o.id.strip_prefix("identidad-")?;
    Identidad::TODAS.into_iter().find(|i| i.id() == id)
}

/// Los temas de la persona, detrás de los de serie.
fn los_suyos(s: &State) -> Vec<MenuItem<State>> {
    let uno = |t: &std::sync::Arc<crate::temas::suyo::TemaSuyo>| {
        let id = t.id.clone();
        let puesto = matches!(s.apariencia.cual(), crate::apariencia::Cual::Suyo(p) if p.id == id);
        MenuItem::with_action(&t.nombre, move |s: &mut State, _: &mut Tx| {
            crate::sistema::abrir_ventana();
            crate::mis_temas::elegir(s, &id);
        })
        .id(format!("identidad-suyo-{}", t.id))
        .checked(puesto)
    };
    s.mis_temas.todos.iter().map(uno).collect()
}

fn submenu_del_color(colores: Vec<MenuItem<State>>) -> MenuItem<State> {
    let submenu = MenuItem::submenu(t!("Color"), colores).id("color");
    match Menu::Visualizacion.interno() {
        Some(menu) => submenu.menu(menu),
        None => submenu,
    }
}

const ACERCA_DE: &str = "acerca-de";

/// Lo que lleva el menú del icono del Dock.
const DEL_DOCK: [&str; 4] = ["pausar-todo", "seguir-todo", "tranquilo", "pegar-enlace"];

/// Las que se piden sin querer ver la ventana. Solo salen las que harían algo.
fn del_dock(s: &State) -> Vec<MenuItem<State>> {
    let suyas = DEL_DOCK
        .iter()
        .filter_map(|id| ORDENES.iter().find(|o| o.id == *id))
        .filter(|o| o.viene_a_cuento(s));
    suyas
        .map(|o| {
            let hacer = o.hacer;
            // Lo copiado se enseña antes de descargarlo.
            let se_ve = o.id == "pegar-enlace";
            let accion = move |s: &mut State, tx: &mut Tx| {
                if se_ve {
                    crate::sistema::abrir_ventana();
                }
                hacer(s, tx);
            };
            let elemento = MenuItem::with_action(undaload_idioma::texto(o.nombre), accion)
                .id(format!("dock-{}", o.id))
                .dock();
            match o.marcada {
                Some(marcada) => elemento.checked(marcada(s)),
                None => elemento,
            }
        })
        .collect()
}

/// El dibujo de una línea de la barra: el que ya tiene en los demás menús, en la paleta o en el lateral.
fn dibujo(id: &str) -> Option<&'static rune::Icon> {
    use crate::icons;
    Some(match id {
        ACERCA_DE => &icons::MARCA,
        "color" => &icons::GOTA,
        _ if id.starts_with("identidad-suyo-") => &icons::GOTA,
        "servidor-biblioteca" => &icons::SERVIDOR,
        "atras" => &icons::VOLVER,
        "adelante" => &icons::ADELANTE,
        "ampliar" => &icons::MAS,
        "reducir" => &icons::MENOS,
        "sin-ampliar" => &icons::AJUSTAR,
        "como-van" => &icons::VOLUMEN,
        "ventana" => &icons::VENTANA,
        _ => match crate::vista::paleta::a_donde(id) {
            Some(p) => crate::vista::icono_de(p),
            None => {
                tabla::de(&format!("orden:{id}"))
                    .or_else(|| tabla::de(id))?
                    .icono
            }
        },
    })
}

/// Cómo se llama cada línea de la barra y su dibujo, con lo que hay en los submenús. El del Dock lo pinta macOS y no
/// los lleva.
fn dibujos(menu: &[MenuItem<State>]) -> Vec<(String, String)> {
    let mut todos = Vec::new();
    for linea in menu
        .iter()
        .filter(|l| *l.location() != rune::MenuLocation::Dock)
    {
        let id = linea.item_id();
        let color = id.strip_prefix("identidad-").and_then(Identidad::de_id);
        if let Some(icono) = dibujo(id) {
            // Los colores, cada uno con el suyo.
            let trazo = color.map_or_else(
                || icono.body.to_owned(),
                |c| icono.body.replace("currentColor", &c.tinte()),
            );
            todos.push((linea.title().to_owned(), trazo));
        }
        todos.extend(linea.children().map(dibujos).unwrap_or_default());
    }
    todos
}

/// El menú «Reproducción»: lo mismo que el del botón derecho sobre la imagen, para quien no la pulsa.
fn de_reproduccion(s: Option<&State>) -> Vec<MenuItem<State>> {
    let nombre = Menu::Reproduccion.interno().unwrap_or_default();
    let mut elementos = Vec::new();
    for m in MANDOS.iter().filter(|m| m.en_menu) {
        if m.separado {
            elementos.push(MenuItem::separator().menu(nombre));
        }
        // Las teclas sueltas no van aquí: macOS se las quitaría a lo que se escribe en cualquier campo.
        let tecla = s.map_or(m.tecla, |s| atajos::de_mando(&s.preferencias, m));
        let titulo = if tecla.is_empty() || tecla == " " {
            undaload_idioma::texto(m.nombre).to_owned()
        } else {
            format!("{} ({tecla})", undaload_idioma::texto(m.nombre))
        };
        let id = m.id;
        let mut elemento = MenuItem::with_action(titulo, move |s: &mut State, tx: &mut Tx| {
            crate::reproduccion::mandos::hacer(s, id, tx);
        })
        .id(id)
        .menu(nombre);
        if id == "cine-minuto" {
            elemento =
                elemento.key_equivalent(IR_A_UN_MINUTO.parse().expect("atajo escrito a mano"));
        }
        if let Some(marcado) = m.marcado {
            elemento = elemento.checked(s.is_some_and(marcado));
        }
        elementos.push(elemento);
    }
    elementos
}

thread_local! {
    /// Las marcas, los atajos cambiados y el idioma con los que está montada la barra de menús. Solo en el hilo de la
    /// interfaz.
    static PUESTO: RefCell<Option<Puesto>> = const { RefCell::new(None) };
}

type Puesto = (
    Vec<bool>,
    bool,
    std::collections::BTreeMap<String, String>,
    undaload_idioma::Idioma,
);

/// Vuelve a montar la barra de menús cuando cambia alguna marca, algún atajo o el idioma.
pub(crate) fn actualizar_menu(s: &State) {
    let Some(asa) = crate::sistema::asa() else {
        return;
    };
    let ahora = marcas(s);
    let grabando = atajos::esperando(s).is_some();
    let idioma = undaload_idioma::actual();
    let igual = |p: &Puesto| {
        p.0 == ahora && p.1 == grabando && p.2 == s.preferencias.atajos && p.3 == idioma
    };
    if PUESTO.with(|p| p.borrow().as_ref().is_some_and(igual)) {
        return;
    }
    let nuevo = menus(Some(s));
    let suyos = dibujos(&nuevo);
    // Si el sistema no admite el menú no hay nada que hacer salvo seguir con el anterior.
    if asa.set_menu(nuevo).is_ok() {
        crate::palabras::iconos::son(suyos);
        PUESTO.with(|p| {
            *p.borrow_mut() = Some((ahora, grabando, s.preferencias.atajos.clone(), idioma))
        });
    }
}

/// Qué marcas están puestas.
fn marcas(s: &State) -> Vec<bool> {
    ORDENES
        .iter()
        .filter_map(|o| o.marcada)
        .chain(MANDOS.iter().filter_map(|m| m.marcado))
        .map(|m| m(s))
        // El del Dock quita las que no harían nada.
        .chain(
            ORDENES
                .iter()
                .filter(|o| DEL_DOCK.contains(&o.id))
                .map(|o| o.viene_a_cuento(s)),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn cada_orden_tiene_su_id_su_atajo_y_su_menu() {
        let mut ids = HashSet::new();
        let mut atajos = HashSet::new();
        for o in ORDENES {
            assert!(ids.insert(o.id), "id repetido: {}", o.id);
            if let Some(atajo) = o.atajo {
                assert!(atajo.parse::<rune::Shortcut>().is_ok(), "{atajo}");
                assert!(atajos.insert(o.atajo_visible()), "atajo repetido: {atajo}");
            }
        }
        for menu in Menu::TODOS.into_iter().filter(|m| *m != Menu::Reproduccion) {
            assert!(
                ORDENES.iter().any(|o| o.menu == menu),
                "{} sin nada",
                menu.titulo()
            );
        }
        // Rune coloca los menús con nombre propio donde aparecen: Visualización va antes.
        let primero = |menu| ORDENES.iter().position(|o| o.menu == menu).unwrap();
        assert!(primero(Menu::Visualizacion) < primero(Menu::Descargas));
    }

    #[test]
    fn el_atajo_se_escribe_como_en_un_mac() {
        let atajo = |id| {
            ORDENES
                .iter()
                .find(|o| o.id == id)
                .and_then(Orden::atajo_visible)
        };
        assert_eq!(atajo("compartir").as_deref(), Some("⇧⌘N"));
        assert_eq!(atajo("lateral").as_deref(), Some("⌃⌘S"));
        assert_eq!(atajo("ajustes").as_deref(), Some("⌘,"));
    }

    #[test]
    fn las_marcas_siguen_al_estado_y_el_menu_las_lleva() {
        let mut s = State::default();
        let antes = marcas(&s);
        s.tranquilo = true;
        assert_ne!(marcas(&s), antes);
        let menu = menus(Some(&s));
        assert_eq!(menu.iter().filter(|i| i.is_about()).count(), 1);
        let tranquilo = menu.iter().find(|i| i.item_id() == "tranquilo").unwrap();
        assert_eq!(tranquilo.checked_state(), Some(true));
    }

    #[test]
    fn los_diez_colores_van_en_un_submenu_con_el_suyo_marcado() {
        let menu = menus(Some(&State::default()));
        assert!(
            !menu.iter().any(|i| i.item_id().starts_with("identidad-")),
            "sueltos ocupan media pantalla"
        );
        let colores = menu.iter().find(|i| i.item_id() == "color");
        let colores = colores.and_then(MenuItem::children).expect("submenú");
        assert_eq!(colores.len(), Identidad::TODAS.len());
        let marcados: Vec<_> = colores.iter().filter(|c| c.is_checked()).collect();
        assert_eq!(marcados.len(), 1);
        assert_eq!(marcados[0].title(), Identidad::Marea.nombre());
    }

    /// En los demás menús, cada línea lleva el suyo. En la barra solo lo llevaban las de macOS.
    #[test]
    fn cada_linea_de_la_barra_lleva_su_dibujo() {
        let menu = menus(Some(&State::default()));
        let con: HashSet<String> = dibujos(&menu)
            .into_iter()
            .map(|(titulo, _)| titulo)
            .collect();
        let mut sin = Vec::new();
        let dentro = menu.iter().filter_map(MenuItem::children).flatten();
        for linea in menu.iter().chain(dentro).filter(|l| !l.title().is_empty()) {
            // Las del Dock y las de probar no salen en la barra que ve la persona.
            let aparte = *linea.location() == rune::MenuLocation::Dock
                || linea.item_id().starts_with("probar-");
            if !aparte && !con.contains(linea.title()) {
                sin.push(linea.item_id());
            }
        }
        assert!(sin.is_empty(), "sin dibujo: {sin:?}");
        // Y macOS los entiende todos.
        for (titulo, trazo) in dibujos(&menu) {
            assert!(crate::palabras::iconos::leer(&trazo).is_some(), "{titulo}");
        }
    }

    /// El icono del Dock no ofrecía nada de la app.
    #[test]
    fn el_dock_ofrece_solo_lo_que_haria_algo() {
        let del_dock = |s: &State| -> Vec<String> {
            let menu = menus(Some(s));
            let suyos = menu
                .iter()
                .filter(|i| *i.location() == rune::MenuLocation::Dock);
            suyos.map(|i| i.item_id().to_owned()).collect()
        };
        let mut s = State::default();
        assert!(!del_dock(&s).iter().any(|i| i.contains("-todo")));
        let (_, escena) = crate::escenas::ESCENAS
            .iter()
            .find(|e| e.0 == "descargas")
            .expect("escena");
        let antes = marcas(&s);
        escena(&mut s);
        let hay = del_dock(&s);
        for id in ["dock-pausar-todo", "dock-seguir-todo", "dock-tranquilo"] {
            assert!(hay.iter().any(|i| i == id), "{id}: {hay:?}");
        }
        assert_ne!(marcas(&s), antes, "se vuelve a montar al empezar una");
    }

    #[test]
    fn las_ordenes_hacen_lo_que_dicen() {
        let mut s = State::default();
        let hacer = |s: &mut State, id: &str| {
            let o = ORDENES.iter().find(|o| o.id == id).unwrap();
            (o.hacer)(s, &mut Tx::default());
        };
        hacer(&mut s, "ver-fuentes");
        assert_eq!(s.pantalla, Pantalla::Fuentes);
        hacer(&mut s, "ajustes");
        assert_eq!(s.pantalla, Pantalla::Ajustes);
        hacer(&mut s, "buscar-todo");
        assert_eq!(s.pantalla, Pantalla::Buscar);
        hacer(&mut s, "tema-oscuro");
        assert_eq!(s.tema, Tema::Oscuro);
        // Sin nada elegido, ⌘O pregunta qué abrir en cualquier sección, y no cambia de sitio.
        for pantalla in [Pantalla::Buscar, Pantalla::Biblioteca, Pantalla::Descargas] {
            s.ir_a(pantalla);
            hacer(&mut s, "abrir-archivo");
            assert_eq!(s.pantalla, pantalla);
            assert!(s.dialogo.is_none() && s.aviso.is_none(), "{pantalla:?}");
        }
        hacer(&mut s, "ayuda");
        assert!(matches!(s.dialogo, Some(Dialogo::Ayuda)));
    }
}
