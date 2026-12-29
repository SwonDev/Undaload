//! El panel que sale del icono: otra ventana de Rune sobre el mismo estado, que coge el teclado sin traer
//! delante la app. La misma ventana, más pequeña, señala la primera vez dónde se ha quedado Undaload.

use std::time::{Duration, Instant};

use rune::compose::StatelessCompositor;
use rune::{Key, KeyEvent, SharedWindowSpec, Tx, WindowHandle, WindowOptions};
use std::path::PathBuf;

use super::Quitar;
use super::vivo::Pantalla;
use crate::enlace::Enlace;
use crate::errores::Sujeto;
use crate::reproduccion::Marco;
use crate::runtime::{self, Orden};
use crate::state::{Dialogo, State, Tono};
use crate::vista::Mar;

/// Lo que mide el panel; el alto, hasta que se sabe el de lo que lleva.
pub const MEDIDA: [f32; 2] = [372.0, 420.0];
/// Lo que mide la señal.
pub const SENAL: [f32; 2] = [316.0, 92.0];
/// Radio de sus esquinas.
pub const RADIO: f32 = 16.0;
/// Hueco con la barra y con los bordes de la pantalla.
const HUECO: f32 = 6.0;
/// `NSStatusWindowLevel`: encima de las apps, como lo que sale de la barra.
const DE_LA_BARRA: isize = 25;
/// Dibujos por segundo de lo que se mueve sin que nadie lo toque.
const RITMO: f32 = 24.0;
/// Lo que se ve la señal sin que nadie la toque.
const SE_VE: f64 = 9.0;
/// Pulsar el icono con el panel abierto lo cierra al bajar el dedo; al subirlo no se vuelve a abrir.
const MISMA_PULSACION: Duration = Duration::from_millis(400);

/// Qué enseña la ventana.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cual {
    /// Lo que está pasando, con sus mandos.
    Gestor,
    /// «Sigo aquí»; si el icono no se ve, cómo encontrarlo.
    Senal { se_ve: bool },
}

/// La ventana abierta.
pub struct Panel {
    pub cual: Cual,
    clave: String,
    /// Falta en las escenas.
    asa: Option<WindowHandle>,
    /// A qué distancia de su borde izquierdo queda el icono.
    pub punta: f32,
    hasta: Option<f64>,
}

impl std::fmt::Debug for Panel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Panel")
            .field("cual", &self.cual)
            .field("clave", &self.clave)
            .finish_non_exhaustive()
    }
}

impl Panel {
    pub fn clave(&self) -> &str {
        &self.clave
    }

    /// Dónde está, en puntos del escritorio.
    pub(super) fn marco(&self) -> Option<Marco> {
        let sitio = self.asa.as_ref()?.placement()?;
        crate::sistema::marcos(&sitio).map(|(suyo, _)| suyo)
    }

    pub(super) fn cerrar(&self) {
        if let Some(asa) = &self.asa {
            asa.close();
        }
    }
}

/// Dónde va algo de esa anchura que sale del icono, y a qué distancia de su borde queda él.
pub(super) fn sitio(icono: Marco, pantalla: Pantalla, ancho: f32) -> ([f32; 2], f32) {
    let [ix, iy, iw, ih] = icono;
    let [zx, zy, zw, _] = pantalla.zona;
    let centro = ix + iw / 2.0;
    let tope = (zx + zw - ancho - HUECO).max(zx + HUECO);
    let x = (centro - ancho / 2.0).clamp(zx + HUECO, tope);
    let y = (iy + ih).max(zy) + HUECO;
    ([x, y], (centro - x).clamp(RADIO, ancho - RADIO))
}

/// Lo que mide con la letra elegida: con el texto mayor y lo mismo de ancho, los botones no cabrían.
pub(crate) fn medida(s: &State, cual: Cual) -> [f32; 2] {
    let letra = s.apariencia.escala().max(1.0) * s.apariencia.suelta();
    let base = match cual {
        Cual::Gestor => MEDIDA,
        Cual::Senal { .. } => SENAL,
    };
    base.map(|n| (n * letra).round())
}

fn ventana(
    clave: &str,
    [ancho, alto]: [f32; 2],
    [x, y]: [f32; 2],
    con_teclado: bool,
) -> SharedWindowSpec<State> {
    let opciones = WindowOptions::default()
        .borderless(true)
        .transparent(true)
        .resizable(false)
        .min_size((0.0, 0.0))
        .macos(|m| {
            m.nonactivating_panel(true)
                .level(DE_LA_BARRA)
                .shadow(true)
                .corner_radius(RADIO)
        });
    let spec = SharedWindowSpec::new(
        clave,
        t!("Undaload en la barra de menús"),
        (ancho, alto),
        crate::vista::bandeja::panel_de_la_barra,
    )
    .options(opciones)
    .logical_position((f64::from(x), f64::from(y)))
    .fit_content_height()
    // Lo que se mueve solo aquí es una olita: al ritmo de la pantalla costaría cinco veces más y se vería igual.
    .ambient_fps(RITMO)
    .compositor(StatelessCompositor::new(crate::vista::Pintor::default()))
    .poll(latir)
    .on_key_capture(tecla)
    .on_focus(|s, dentro, tx| {
        // Pulsar en cualquier otro sitio lo cierra, como un menú. La señal no se lleva el teclado.
        if !dentro && es_esta(s, tx) && gestiona(s) {
            s.bandeja.cerrar_panel();
        }
    })
    .on_close(|s, tx| {
        if es_esta(s, tx) {
            s.bandeja.cerrar_panel();
        }
    })
    .on_open_failed(|s, motivo, tx| {
        undaload_sistema::diario::anotar("panel de la barra", motivo);
        if es_esta(s, tx) {
            s.bandeja.cerrar_panel();
            // Sin panel queda la ventana de siempre.
            crate::sistema::abrir_ventana();
        }
    });
    if con_teclado {
        spec
    } else {
        spec.open_inactive()
    }
}

fn gestiona(s: &State) -> bool {
    s.bandeja
        .panel
        .as_ref()
        .is_some_and(|p| p.cual == Cual::Gestor)
}

fn es_esta(s: &State, tx: &Tx) -> bool {
    s.bandeja
        .panel
        .as_ref()
        .is_some_and(|p| tx.window_key() == Some(p.clave()))
}

/// Uno abierto, para las escenas y las pruebas: `--window barra`.
pub(crate) fn de_muestra(s: &mut State, cual: Cual) {
    rune::scene_window(ventana("barra", medida(s, cual), [40.0, 40.0], false));
    s.bandeja.panel = Some(Panel {
        cual,
        clave: "barra".to_owned(),
        asa: None,
        punta: MEDIDA[0] / 2.0,
        hasta: None,
    });
}

/// Abre la ventana. La señal, y el panel al que se trae algo cogido, se abren sin quitarle el teclado a
/// nadie y se van solos.
pub(super) fn abrir(s: &mut State, cual: Cual, tx: &mut Tx) {
    poner(s, cual, cual == Cual::Gestor, tx);
}

fn poner(s: &mut State, cual: Cual, con_teclado: bool, tx: &mut Tx) {
    s.bandeja.cerrar_panel();
    let clave = format!("barra-{}", s.entorno.numero());
    s.bandeja.agua.impulsar();
    let mide = medida(s, cual);
    let (donde, punta) = super::vivo::donde().map_or(([24.0, 40.0], RADIO), |(icono, pantalla)| {
        sitio(icono, pantalla, mide[0])
    });
    // Se dibuja en los puntos del panel, que ampliado tiene menos.
    let punta = punta / s.apariencia.suelta();
    let asa = tx.open_shared_window(ventana(&clave, mide, donde, con_teclado));
    if con_teclado {
        // Un panel que no activa la app se enseña sin teclado si no se pide.
        asa.open();
    }
    if cual == Cual::Gestor {
        super::vigia::poner(con_teclado);
    }
    s.bandeja.panel = Some(Panel {
        cual,
        clave,
        asa: Some(asa),
        punta,
        hasta: (!con_teclado).then(|| tx.clock() + SE_VE),
    });
}

/// Hay algo cogido encima del icono: el panel se abre para poder soltarlo en él.
pub(super) fn ofrecer(s: &mut State, tx: &mut Tx) {
    if !gestiona(s) {
        poner(s, Cual::Gestor, false, tx);
    }
}

/// Se ha pulsado la señal.
pub(crate) fn abrir_gestor(s: &mut State, tx: &mut Tx) {
    abrir(s, Cual::Gestor, tx);
}

/// Baja lo escrito en el hueco.
pub(crate) fn anadir_escrito(s: &mut State, tx: &mut Tx) {
    let texto = s.bandeja.enlace.text.clone();
    anadir(s, &texto, tx);
}

/// Baja esos enlaces. Aquí ya se ha decidido: solo se abre la ventana si hay algo que elegir o que preguntar.
pub(crate) fn anadir(s: &mut State, texto: &str, _: &mut Tx) {
    s.bandeja.encima = false;
    let enlaces = Enlace::varios(texto);
    if enlaces.is_empty() {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Ahí no hay ningún enlace que se pueda descargar"),
        );
        return;
    }
    s.bandeja.enlace = rune::TextEdit::new("");
    // Lo que no puede ir por Tor lo dice antes el cuadro.
    let hay_que_elegir =
        crate::por_la_normal::no_va_por_tor(s, texto) || matches!(enlaces[..], [Enlace::Pagina(_)]);
    if s.dialogo.is_some() || hay_que_elegir {
        s.bandeja.cerrar_panel();
        crate::sistema::abrir_ventana();
        runtime::pegar(s, texto);
        return;
    }
    let juntos: Vec<&str> = enlaces.iter().map(Enlace::texto).collect();
    s.nombrar = None;
    s.dialogo = Some(Dialogo::Anadir {
        texto: rune::TextEdit::new(juntos.join(" ")),
        carpeta: None,
    });
    runtime::anadir(s);
    if s.dialogo.is_some() {
        s.bandeja.cerrar_panel();
        crate::sistema::abrir_ventana();
    }
}

/// Se han soltado archivos: los `.torrent` se bajan; qué se hace con lo demás se decide en la ventana.
pub(crate) fn recibir(s: &mut State, rutas: &[PathBuf], _: &mut Tx) {
    s.bandeja.encima = false;
    runtime::recibir_archivos(s, rutas);
    if !rutas.iter().all(|r| runtime::es_torrent(r)) {
        s.bandeja.cerrar_panel();
        crate::sistema::abrir_ventana();
    }
}

/// A la pregunta de quitar: sí.
pub(crate) fn quitar(s: &mut State) {
    let ids = match s.bandeja.por_quitar.take() {
        Some(Quitar::Una(id)) => vec![id],
        Some(Quitar::Todas) => {
            let altas: Vec<String> = s.altas.keys().cloned().collect();
            for clave in altas {
                runtime::cancelar_alta(s, &clave);
            }
            let vivas = s.filas().into_iter().filter(|f| !f.terminada());
            vivas.map(|f| f.id).collect()
        }
        None => return,
    };
    for id in ids {
        runtime::ordenar(s, Orden::Quitar, &id);
    }
}

/// Se ha pulsado el icono.
pub(super) fn alternar(s: &mut State, tx: &mut Tx) {
    if gestiona(s) {
        s.bandeja.cerrar_panel();
    } else if s
        .bandeja
        .cerrado
        .is_none_or(|c: Instant| c.elapsed() >= MISMA_PULSACION)
    {
        abrir(s, Cual::Gestor, tx);
    }
}

fn latir(s: &mut State, ahora: f64, tx: &mut Tx) -> bool {
    if !es_esta(s, tx) {
        return false;
    }
    let hasta = s.bandeja.panel.as_ref().and_then(|p| p.hasta);
    match hasta {
        // Con algo encima se espera a que lo suelte.
        Some(hasta) if ahora >= hasta && !s.bandeja.encima => {
            s.bandeja.cerrar_panel();
            return false;
        }
        Some(hasta) => {
            crate::reloj::Reloj::Panel.en(tx, Duration::from_secs_f64((hasta - ahora).max(0.5)))
        }
        None => {}
    }
    if gestiona(s) {
        let mar = if s.bandeja.marcha.bajan > 0 {
            Mar::Llenando(0)
        } else {
            Mar::Calma
        };
        // Pasado un rato se queda quieta: así el panel abierto deja de gastar y suelta lo que le sobra.
        if s.bandeja.agua.despierto() && s.bandeja.agua.avanzar(ahora, Some(mar)) {
            crate::reloj::Reloj::AguaDelPanel.en(tx, Duration::from_secs_f32(1.0 / RITMO));
        }
    }
    crate::vista::tinta::latir()
}

pub(crate) fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !es_esta(s, tx) || ev.key != Key::Escape {
        return false;
    }
    s.bandeja.escapar();
    true
}
