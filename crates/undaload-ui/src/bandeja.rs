//! Undaload en la barra de menús: el icono, que dice lo que pasa; el panel, para manejarlo sin abrir la
//! ventana, y el menú corto del botón derecho.
//!
//! Con la ventana cerrada está siempre; con ella abierta, si se pide en Ajustes. El icono del Dock solo se
//! quita cuando se ha comprobado que este se ve: nunca faltan los dos.

pub mod arranque;
pub mod dibujo;
pub mod panel;
mod vigia;
pub(crate) mod vivo;

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use rune::{TextEdit, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx};
use undaload_engines::EstadoDescarga;

use crate::al_acabar::AlAcabar;
use crate::descarga::{self, Situacion};
use crate::errores::Sujeto;
use crate::formato;
use crate::fuera::soltar::{self, Soltado};
use crate::marcha::Marcha;
use crate::ordenes::ORDENES;
use crate::reproduccion::Marco;
use crate::runtime;
use crate::state::{Fila, State, Tono};
use crate::vista::Oceano;
use dibujo::{Fase, Ola};
use panel::{Cual, Panel};
use vivo::Pantalla;

/// Descargas que se enseñan como mucho en el menú, y largo de sus nombres.
const FILAS: usize = 5;
const NOMBRE: usize = 44;
/// Las últimas terminadas que recuerda el panel.
const TERMINADAS: usize = 5;
/// macOS tarda un momento en colocar el icono. Se mira a estos segundos si se ve; después se da por perdido.
const MIRADAS: [f64; 3] = [0.6, 1.6, 4.0];

/// Cómo está Undaload en la barra de menús.
#[derive(Default)]
pub struct Bandeja {
    /// Desde cuándo está cerrada la ventana.
    cerrada: Option<Instant>,
    /// Cuántas veces se ha mirado si el icono se ve, desde que se cerró; nada, si ya se sabe.
    miradas: Option<usize>,
    /// macOS no dejó poner el icono: no se insiste hasta que se vuelva a cerrar o a pedir.
    fallo: bool,
    /// Qué se hace en cuanto no quede nada por acabar.
    pub al_acabar: AlAcabar,
    /// Desde cuándo no queda nada, si se ha pedido hacer algo al acabar.
    pub(crate) sin_nada: Option<Instant>,
    /// Desde cuándo se avisa de que el Mac se va a dormir o a apagar.
    pub(crate) cuenta_atras: Option<Instant>,
    /// Lo que había en marcha en la última vuelta.
    marcha: Marcha,
    /// Acaba de terminar algo y la ola no ha roto todavía.
    rompe: bool,
    /// Las últimas que han terminado, la más nueva primero.
    pub terminadas: Vec<String>,
    pub panel: Option<Panel>,
    /// Cuándo se cerró el último.
    cerrado: Option<Instant>,
    /// La velocidad que se ve junto al icono, y desde cuándo.
    cifra: Option<(Instant, String)>,
    /// Lo escrito en el hueco del panel.
    pub enlace: TextEdit,
    /// Hay algo encima del panel, a punto de soltarse.
    pub encima: bool,
    /// Lo que se está a punto de quitar.
    pub por_quitar: Option<Quitar>,
    /// El agua del panel: la de la ventana está parada mientras no se ve.
    pub agua: Oceano,
}

/// Lo que se pregunta antes de quitar algo desde el panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Quitar {
    /// Una, por su identificador.
    Una(String),
    /// Todo lo que no ha terminado.
    Todas,
}

impl Bandeja {
    /// Cierra el panel, si está abierto. Lo que se estuviera preguntando se olvida.
    pub fn cerrar_panel(&mut self) {
        vigia::quitar();
        if let Some(panel) = self.panel.take() {
            panel.cerrar();
            self.cerrado = Some(Instant::now());
        }
        self.por_quitar = None;
        self.encima = false;
    }

    /// Escape: primero deja la pregunta, si la hay; después, el panel.
    pub(crate) fn escapar(&mut self) {
        if self.por_quitar.take().is_none() {
            self.cerrar_panel();
        }
    }

    /// La persona está mirando el panel.
    pub fn a_la_vista(&self) -> bool {
        self.panel.as_ref().is_some_and(|p| p.cual == Cual::Gestor)
    }

    /// Han terminado estas descargas.
    pub(crate) fn al_terminar(&mut self, ids: impl Iterator<Item = String>) {
        for id in ids {
            self.terminadas.retain(|t| *t != id);
            self.terminadas.insert(0, id);
            self.rompe = true;
        }
        self.terminadas.truncate(TERMINADAS);
    }
}

/// Lo que enseña el icono.
#[derive(Clone, Debug, PartialEq)]
struct Barra {
    /// Junto al icono: la velocidad, mientras algo baja.
    titulo: String,
    menu: Vec<TrayItem>,
    ola: Ola,
    /// Lo mismo que dice el dibujo, para quien no lo ve.
    dicho: String,
}

fn linea(id: impl Into<String>, label: impl Into<String>, enabled: bool) -> TrayItem {
    TrayItem::Action {
        id: id.into(),
        label: label.into(),
        enabled,
    }
}

/// El nombre lo pone quien publicó: sin saltos ni controles, y corto.
fn corto(nombre: &str) -> String {
    let limpio: String = formato::titulo(nombre)
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    if limpio.chars().count() <= NOMBRE {
        return limpio;
    }
    let mut corto: String = limpio.chars().take(NOMBRE - 1).collect();
    corto.push('…');
    corto
}

fn barra(s: &State, filas: &[Fila], m: Marcha) -> Barra {
    let vivas: Vec<_> = filas
        .iter()
        .filter(|f| {
            f.viva
                && matches!(
                    f.estado,
                    EstadoDescarga::Descargando | EstadoDescarga::EnCola
                )
        })
        .collect();
    let velocidad = s.velocidad_dicha();
    let cabecera = match vivas.len() {
        0 => t!("Sin descargas en marcha").to_owned(),
        1 => tf!("1 descarga · {velocidad}"),
        n => tf!("{n} descargas · {velocidad}"),
    };
    let mut menu = vec![linea("resumen", cabecera, false)];
    menu.extend(vivas.iter().take(FILAS).map(|f| {
        linea(
            format!("descarga-{}", f.id),
            tf!(
                "{} — {:.0} %",
                corto(&crate::candado::titulo(s, f)),
                f.progreso
            ),
            false,
        )
    }));
    if vivas.len() > FILAS {
        menu.push(linea("mas", tf!("y {} más", vivas.len() - FILAS), false));
    }
    let puede_pausar = filas
        .iter()
        .any(|f| f.viva && descarga::se_puede_pausar(s, f));
    let puede_seguir = filas
        .iter()
        .any(|f| f.viva && descarga::se_puede_seguir(s, f));
    menu.extend([
        TrayItem::Separator,
        linea("pausar-todo", t!("Pausar todas"), puede_pausar),
        linea("seguir-todo", t!("Continuar todas"), puede_seguir),
        TrayItem::Check {
            id: "tranquilo".into(),
            label: t!("Modo tranquilo").into(),
            enabled: true,
            checked: s.tranquilo,
        },
        TrayItem::Submenu {
            label: t!("Al acabar").into(),
            enabled: true,
            items: AlAcabar::TODOS
                .map(|que| TrayItem::Check {
                    id: undaload_idioma::con(undaload_idioma::Idioma::Espanol, || {
                        format!("al-acabar-{}", que.nombre().to_lowercase())
                    }),
                    label: que.nombre().into(),
                    enabled: true,
                    checked: s.bandeja.al_acabar == que,
                })
                .to_vec(),
        },
        linea("pegar-enlace", t!("Añadir lo copiado"), true),
        TrayItem::Separator,
        linea("ventana", t!("Abrir Undaload"), true),
        linea("salir", t!("Salir de Undaload"), true),
    ]);
    Barra {
        titulo: if s.velocidad() > 0 {
            velocidad
        } else {
            String::new()
        },
        menu,
        ola: ola(s, filas, m),
        dicho: dicho(s, filas, m),
    }
}

/// El dibujo cambia de fila en fila, y la ola tiene treinta y seis: no hace falta uno por cada uno por ciento.
fn escalon(avance: f64) -> u8 {
    (avance.clamp(0.0, 100.0) as u8) / 3 * 3
}

/// Hasta dónde van las que cumplen eso, entre todas; por lo que ocupan si se sabe de alguna.
fn avance(s: &State, filas: &[Fila], cuales: fn(&Situacion) -> bool) -> f64 {
    let suyas: Vec<_> = filas
        .iter()
        .filter(|f| cuales(&descarga::situacion(s, f)))
        .collect();
    let (hecho, total) = suyas.iter().fold((0.0, 0.0), |(h, t), f| {
        let peso = f.tamano.unwrap_or(0) as f64;
        (h + f.progreso * peso, t + peso)
    });
    if total > 0.0 {
        hecho / total
    } else {
        suyas.iter().map(|f| f.progreso).sum::<f64>() / suyas.len().max(1) as f64
    }
}

/// Algo espera a la persona: un error que no ha leído o una pregunta en la ventana cerrada.
fn pide_atencion(s: &State) -> bool {
    s.hay_errores()
        || crate::agente::espera_permiso(s)
        || !s.percances.is_empty()
        || s.bandeja.cerrada.is_some() && s.dialogo.is_some()
}

fn ola(s: &State, filas: &[Fila], m: Marcha) -> Ola {
    let en_pausa = |x: &Situacion| *x == Situacion::EnPausa;
    let fase = if s.sin_red {
        Fase::SinRed
    } else if m.bajan > 0 {
        // Cuenta también lo que ha acabado en esta tanda: si no, al terminar una el agua bajaría.
        let suyo = s.dock.avance_puesto().map(f64::from);
        Fase::Bajando(escalon(suyo.unwrap_or_else(|| {
            avance(s, filas, |x| {
                matches!(x, Situacion::Bajando | Situacion::EnCola(_))
            })
        })))
    } else if m.se_comprueban + m.se_analizan > 0 || m.asistente {
        Fase::Mirando
    } else if filas.iter().any(|f| en_pausa(&descarga::situacion(s, f))) {
        Fase::EnPausa(escalon(avance(s, filas, |x| *x == Situacion::EnPausa)))
    } else if m.se_comparten > 0 {
        Fase::Compartiendo
    } else {
        Fase::Calma
    };
    Ola {
        fase,
        punto: pide_atencion(s),
        sin_ver: Ola::cuenta(crate::sin_ver::cuantas(s)),
    }
}

fn dicho(s: &State, filas: &[Fila], m: Marcha) -> String {
    let una = |n: usize, una: &str, varias: &str| {
        if n == 1 {
            una.to_owned()
        } else {
            format!("{n} {varias}")
        }
    };
    let mut partes = vec![match ola(s, filas, m).fase {
        Fase::SinRed => t!("sin conexión").to_owned(),
        Fase::Bajando(n) => tf!(
            "{} en marcha, {n} %",
            una(m.bajan, t!("1 descarga"), t!("descargas"))
        ),
        Fase::Mirando if m.se_comprueban > 0 => t!("comprobando descargas").to_owned(),
        Fase::Mirando if m.se_analizan > 0 => t!("buscando virus en lo descargado").to_owned(),
        Fase::Mirando => t!("Undine está trabajando").to_owned(),
        Fase::EnPausa(_) => t!("descargas en pausa").to_owned(),
        Fase::Compartiendo => tf!(
            "compartiendo {}",
            una(m.se_comparten, t!("1 descarga"), t!("descargas"))
        ),
        Fase::Calma | Fase::Rompe => t!("nada en marcha").to_owned(),
    }];
    partes.extend(crate::sin_ver::dicho(s));
    if pide_atencion(s) {
        partes.push(t!("hay algo que mirar").to_owned());
    }
    tf!("Undaload: {}", partes.join("; "))
}

/// Las que necesitan verse: antes se abre la ventana.
fn pide_ventana(id: &str) -> bool {
    matches!(id, "pegar-enlace" | "ventana")
}

/// Se ha elegido algo en el menú del icono.
fn elegir(s: &mut State, tx: &mut Tx, id: &str) {
    if id == "salir" {
        tx.quit();
    } else if let Some(orden) = ORDENES.iter().find(|o| o.id == id) {
        (orden.hacer)(s, tx);
    }
}

/// Se ha soltado algo en el icono: se enseña y la persona decide.
fn recoger(s: &mut State, que: &Soltado) {
    match que {
        Soltado::Archivos(rutas) => runtime::recibir_archivos(s, rutas),
        Soltado::Enlaces(texto) => runtime::pegar_pedido(s, texto),
    }
}

/// El icono cuando sale, y a qué pantalla pertenece. Con varias pantallas, macOS repite el icono en cada
/// barra y solo da el sitio de uno: si el puntero está en otra barra, se ha pulsado allí.
fn anclar(
    icono: Option<Marco>,
    raton: [f32; 2],
    pantallas: &[Pantalla],
) -> Option<(Marco, Pantalla)> {
    let [rx, ry] = raton;
    let barra = |p: &Pantalla| (p.zona[1] - p.marco[1]).max(24.0);
    let del_raton = pantallas.iter().find(|p| {
        let [x, y, w, _] = p.marco;
        (x..x + w).contains(&rx) && (y..=y + barra(p)).contains(&ry)
    });
    let suya = icono.and_then(|i| {
        let centro = [i[0] + i[2] / 2.0, i[1] + i[3] / 2.0];
        pantallas.iter().find(|p| dentro(centro, p.marco))
    });
    match (icono, suya, del_raton) {
        (Some(icono), Some(suya), None) => Some((icono, *suya)),
        (Some(icono), Some(suya), Some(otra)) if suya == otra => Some((icono, *suya)),
        (_, _, Some(otra)) => Some(([rx - 11.0, otra.marco[1], 22.0, barra(otra)], *otra)),
        // Ni icono ni puntero: arriba a la derecha, que es donde se busca.
        (_, _, None) => pantallas.first().map(|p| {
            let [x, y, w, _] = p.marco;
            ([x + w - 60.0, y, 22.0, barra(p)], *p)
        }),
    }
}

fn dentro([px, py]: [f32; 2], [x, y, w, h]: Marco) -> bool {
    (x..x + w).contains(&px) && (y..y + h).contains(&py)
}

/// ¿Está entero en la barra de alguna pantalla, y no debajo de la muesca?
fn cabe([x, y, w, h]: Marco, pantallas: &[Pantalla]) -> bool {
    pantallas.iter().any(|p| {
        let [px, _, pw, _] = p.marco;
        dentro([x + w / 2.0, y + h / 2.0], p.marco)
            && x >= px
            && x + w <= px + pw
            && p.muesca.is_none_or(|[a, b]| x + w <= a || x >= b)
    })
}

thread_local! {
    /// El icono y lo que enseña ahora. Solo existe en el hilo de la interfaz.
    static ICONO: RefCell<Option<(Tray, Barra)>> = const { RefCell::new(None) };
    /// Si está el icono del Dock.
    static DOCK: Cell<bool> = const { Cell::new(true) };
}

/// ¿Está el icono del Dock?
pub(crate) fn hay_dock() -> bool {
    DOCK.with(Cell::get)
}

/// Pone o quita el icono del Dock y, con él, la barra de menús de la app.
pub(crate) fn con_dock(si: bool) {
    if DOCK.with(|d| d.replace(si)) != si
        && let Some(asa) = crate::sistema::asa()
    {
        asa.set_dock_icon(si);
    }
}

impl Bandeja {
    /// Con la de la app cerrada, ¿se acaba de quedar sin ninguna ventana? También cuentan el panel, el vídeo
    /// flotante y la música: al cerrarse una de esas pasa lo mismo.
    pub(crate) fn recien_sin_ventanas(&self) -> bool {
        /// Lo que tardan, con mucho, las que cierran apps sin ventanas.
        const RECIEN: Duration = Duration::from_secs(20);
        let hace_nada = |c: Instant| c.elapsed() < RECIEN;
        self.cerrada
            .is_some_and(|c| hace_nada(c) || self.cerrado.is_some_and(hace_nada))
    }

    /// Se ha cerrado otra de las ventanas de la app.
    pub(crate) fn otra_cerrada(&mut self) {
        self.cerrado = Some(Instant::now());
    }
}

/// La ventana se ha cerrado, o la app se ha abierto sin ella: desde ahora Undaload está en la barra.
pub(crate) fn al_cerrar_la_ventana(s: &mut State, tx: &mut Tx) {
    s.bandeja.cerrada = Some(Instant::now());
    s.bandeja.miradas = Some(0);
    s.bandeja.fallo = false;
    tx.request_poll();
}

/// La ventana está otra vez a la vista.
fn al_volver(s: &mut State) {
    s.bandeja.cerrada = None;
    s.bandeja.miradas = None;
    if s.bandeja.al_acabar == AlAcabar::Salir {
        s.bandeja.al_acabar = AlAcabar::Nada;
    }
    s.bandeja.cerrar_panel();
    con_dock(true);
    crate::dock::cambiar(s);
    crate::dock::poner_al_dia(s);
    crate::dock::ha_vuelto(s);
}

/// Pone, cambia o quita el icono según lo elegido en Ajustes, la ventana y lo que esté pasando.
pub(crate) fn sincronizar(s: &mut State, tx: &mut Tx) {
    if crate::sistema::asa().is_none() {
        return;
    }
    // Recién pedido el cierre aún consta como a la vista.
    const YENDOSE: Duration = Duration::from_millis(500);
    if let Some(desde) = s.bandeja.cerrada
        && !crate::sistema::ventana_cerrada()
    {
        if desde.elapsed() > YENDOSE {
            al_volver(s);
        } else {
            crate::reloj::Reloj::Yendose.en(tx, YENDOSE);
        }
    }
    match arranque::como() {
        Some(arranque::Como::EnLaBarra) => al_cerrar_la_ventana(s, tx),
        Some(arranque::Como::ConVentana) => crate::sistema::abrir_ventana(),
        None => {}
    }
    let cerrada = s.bandeja.cerrada.is_some();
    if s.bandeja.fallo && !cerrada && !s.preferencias.barra {
        s.bandeja.fallo = false;
    }
    if !(cerrada || s.preferencias.barra) || s.bandeja.fallo {
        ICONO.with(|i| *i.borrow_mut() = None);
        vivo::olvidar();
        s.bandeja.rompe = false;
        if s.bandeja.al_acabar != AlAcabar::Nada {
            crate::al_acabar::latir(s, Marcha::de(s), Instant::now(), tx);
        }
        return;
    }
    let filas = s.filas_hechas();
    let m = Marcha::con(s, &filas);
    s.bandeja.marcha = m;
    if crate::al_acabar::latir(s, m, Instant::now(), tx) {
        return;
    }
    let mut ahora = barra(s, &filas, m);
    ahora.titulo = sin_prisa(&mut s.bandeja.cifra, ahora.titulo, tx);
    if let Err(motivo) = ensenar(ahora) {
        s.bandeja.fallo = true;
        // Sin icono, el Dock es la única puerta.
        con_dock(true);
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            tf!("No se pudo poner en la barra de menús: {motivo}"),
        );
        return;
    }
    if std::mem::take(&mut s.bandeja.rompe) {
        vivo::poner(Ola {
            fase: Fase::Rompe,
            punto: false,
            sin_ver: Ola::cuenta(crate::sin_ver::cuantas(s)),
        });
    }
    mirar_si_se_ve(s, tx);
}

/// La cifra que toca enseñar. Cada cambio obliga a macOS a redibujar el botón, así que no se cambia con cada
/// medida; aparecer y desaparecer, sí, al momento.
fn sin_prisa(vista: &mut Option<(Instant, String)>, nueva: String, tx: &mut Tx) -> String {
    const CADA: Duration = Duration::from_millis(2_500);
    if let Some((desde, antes)) = vista
        && *antes != nueva
        && !antes.is_empty()
        && !nueva.is_empty()
        && desde.elapsed() < CADA
    {
        tx.wake_after(CADA.saturating_sub(desde.elapsed()));
        return antes.clone();
    }
    if vista.as_ref().is_none_or(|(_, antes)| *antes != nueva) {
        *vista = Some((Instant::now(), nueva.clone()));
    }
    nueva
}

/// Lo que sale de mirar si el icono se ve.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mirada {
    /// Hay que volver a mirar pasado esto, y cuántas veces se habrá mirado.
    Espera(Duration, usize),
    SeSabe(bool),
}

/// Van `van` miradas y hace `lleva` segundos que se cerró la ventana. Puede llegar tarde: nadie promete que
/// la app se despierte a su hora.
fn mirada(van: usize, lleva: f64, se_ve: impl FnOnce() -> bool) -> Mirada {
    let falta = |cual: usize| Duration::from_secs_f64((MIRADAS[cual] - lleva).max(0.0));
    let ultima = MIRADAS.len() - 1;
    let van = van.min(ultima);
    if lleva < MIRADAS[van] {
        Mirada::Espera(falta(van), van)
    } else if se_ve() {
        Mirada::SeSabe(true)
    } else if van < ultima {
        Mirada::Espera(falta(van + 1), van + 1)
    } else {
        Mirada::SeSabe(false)
    }
}

/// Tras cerrar la ventana: si el icono se ve, sobra el del Dock; si no, se queda. La primera vez se señala.
fn mirar_si_se_ve(s: &mut State, tx: &mut Tx) {
    let (Some(desde), Some(van)) = (s.bandeja.cerrada, s.bandeja.miradas) else {
        return;
    };
    let se_ve = match mirada(van, desde.elapsed().as_secs_f64(), vivo::a_la_vista) {
        Mirada::Espera(cuanto, van) => {
            s.bandeja.miradas = Some(van);
            tx.wake_after(cuanto);
            return;
        }
        Mirada::SeSabe(se_ve) => se_ve,
    };
    s.bandeja.miradas = None;
    con_dock(!se_ve);
    if !s.preferencias.barra_explicada {
        runtime::preferir(s, |p| p.barra_explicada = true);
        panel::abrir(s, Cual::Senal { se_ve }, tx);
    }
}

/// Enseña eso en la barra; crea el icono si no estaba.
fn ensenar(ahora: Barra) -> Result<(), &'static str> {
    ICONO.with(|i| {
        let mut icono = i.borrow_mut();
        if let Some((tray, antes)) = icono.as_mut() {
            if antes.menu != ahora.menu {
                tray.set_menu(ahora.menu.clone());
            }
            if antes.titulo != ahora.titulo {
                tray.set_title(ahora.titulo.clone());
                vivo::recolocar();
            }
            if antes.dicho != ahora.dicho {
                tray.set_accessibility_label(ahora.dicho.clone());
            }
            vivo::poner(ahora.ola);
            *antes = ahora;
            return Ok(());
        }
        let tray = crear(&ahora).map_err(|e| {
            undaload_sistema::diario::anotar("barra", e);
            t!("macOS no ha dejado añadir el icono")
        })?;
        tray.set_title(ahora.titulo.clone());
        *icono = Some((tray, ahora.clone()));
        if let Some(boton) = soltar::boton() {
            vivo::estrenar(boton);
            vivo::poner(ahora.ola);
            soltar::en_el_icono(|que| {
                if let Some(asa) = crate::sistema::asa() {
                    crate::sistema::abrir_ventana();
                    asa.update(move |s, _| {
                        s.bandeja.cerrar_panel();
                        recoger(s, &que);
                    });
                }
            });
            // Con algo cogido, el panel se abre para poder soltarlo también en él.
            soltar::al_entrar(|| {
                if let Some(asa) = crate::sistema::asa() {
                    asa.update(panel::ofrecer);
                }
            });
        }
        Ok(())
    })
}

fn crear(ahora: &Barra) -> Result<Tray, rune::TrayError> {
    let [llana, fina] = ahora.ola.tira(true).base;
    let dibujo = TrayIcon::rgba(22, 22, llana)
        .with_rgba(44, 44, fina)
        .point_size(dibujo::LADO, dibujo::LADO)
        .template(true);
    // Una copia de desarrollo no se hace pasar por la instalada.
    let id = if crate::sistema::empaquetada() {
        "es.undaload.app"
    } else {
        "es.undaload.desarrollo"
    };
    let spec = TraySpec::new(id, t!("Undaload"), dibujo)
        .tooltip(t!("Undaload"))
        .menu(ahora.menu.clone());
    // En macOS todo esto llega en el hilo de la interfaz.
    let tray = Tray::new(spec, |suceso| {
        let Some(asa) = crate::sistema::asa() else {
            return;
        };
        match suceso {
            TrayEvent::Activate { .. } => asa.update(panel::alternar),
            // El menú del botón derecho y el panel no se ven a la vez.
            TrayEvent::MenuOpened => asa.update(|s, _| s.bandeja.cerrar_panel()),
            TrayEvent::Menu(id) => {
                if pide_ventana(&id) {
                    crate::sistema::abrir_ventana();
                }
                asa.update(move |s, tx| elegir(s, tx, &id));
            }
            _ => {}
        }
    })?;
    tray.set_accessibility_label(ahora.dicho.clone());
    Ok(tray)
}

/// Para medirlo en vivo, desde el hilo de la interfaz: si el icono se ve y si se está moviendo.
pub fn en_vivo() -> (bool, bool) {
    vivo::como_va()
}

/// Abre el panel como al traerle algo cogido: sin quitarle el teclado a nadie, y se queda.
pub fn abrir_en_vivo(s: &mut State, tx: &mut Tx) {
    panel::ofrecer(s, tx);
    s.bandeja.encima = true;
}

/// Lo mismo: como si se pasara a otra app.
pub fn cambiar_de_app_en_vivo() {
    vigia::como_si_cambiara_de_app();
}

/// Lo mismo: dónde está el panel, o la señal.
pub fn panel_en_vivo(s: &State) -> Option<Marco> {
    s.bandeja.panel.as_ref()?.marco()
}

/// Lo mismo: dónde está el icono, en puntos de la pantalla y desde arriba a la izquierda.
pub fn donde_en_vivo() -> Option<Marco> {
    vivo::donde().map(|(icono, _)| icono)
}

#[cfg(test)]
mod tests {
    use undaload_engines::{EngineKind, Transferencia};

    use super::*;

    fn barra(s: &State) -> Barra {
        super::barra(s, &s.filas(), Marcha::de(s))
    }

    fn transferencia(id: &str, nombre: &str, estado: EstadoDescarga) -> Transferencia {
        Transferencia {
            infohash: id.into(),
            nombre: nombre.into(),
            progreso: 64.2,
            estado,
            tamano: None,
            motor: EngineKind::Rqbit,
            velocidad: (estado == EstadoDescarga::Descargando).then_some(2 << 20),
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }
    }

    fn etiquetas(barra: &Barra) -> Vec<(String, bool)> {
        barra
            .menu
            .iter()
            .filter_map(|i| match i {
                TrayItem::Action { label, enabled, .. }
                | TrayItem::Check { label, enabled, .. } => Some((label.clone(), *enabled)),
                _ => None,
            })
            .collect()
    }

    /// Desde el panel se baja sin preguntar, salvo un torrent en privado: el cuadro dice antes que no va por Tor.
    #[test]
    fn en_privado_lo_del_panel_espera_en_su_cuadro() {
        const IMAN: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Una";
        for privada in [true, false] {
            let mut s = State::default();
            s.preferencias.privada = privada;
            panel::anadir(&mut s, IMAN, &mut rune::Tx::default());
            assert_eq!(s.altas.is_empty(), privada, "se ha pedido solo");
            let en_su_cuadro = matches!(s.dialogo, Some(crate::state::Dialogo::Anadir { .. }));
            assert_eq!(en_su_cuadro, privada);
        }
    }

    #[test]
    fn ensena_lo_que_baja_y_solo_deja_hacer_lo_que_tiene_sentido() {
        let vacia = barra(&State::default());
        assert_eq!(vacia.titulo, "");
        let textos = etiquetas(&vacia);
        assert!(textos.contains(&("Sin descargas en marcha".into(), false)));
        assert!(textos.contains(&("Pausar todas".into(), false)));
        assert!(textos.contains(&("Continuar todas".into(), false)));

        let largo = "Un título muy largo\nque alguien ha publicado con saltos y de sobra";
        let s = State {
            transferencias: vec![transferencia("aa", largo, EstadoDescarga::Descargando)],
            ..State::default()
        };
        let llena = barra(&s);
        assert_eq!(llena.titulo, formato::velocidad(2 << 20));
        let textos = etiquetas(&llena);
        assert!(textos.contains(&("Pausar todas".into(), true)));
        let descarga = &textos[1].0;
        assert!(descarga.ends_with("… — 64 %"), "{descarga}");
        assert!(!descarga.contains('\n'));
    }

    /// La orden se busca por su identificador: no puede cambiar con el idioma.
    #[test]
    fn al_acabar_se_elige_en_cualquier_idioma() {
        for idioma in undaload_idioma::Idioma::TODOS {
            let menu = undaload_idioma::con(idioma, || barra(&State::default()).menu);
            let ids: Vec<&str> = menu
                .iter()
                .filter_map(|e| match e {
                    TrayItem::Submenu { items, .. } => Some(items),
                    _ => None,
                })
                .flatten()
                .filter_map(|e| match e {
                    TrayItem::Check { id, .. } => Some(id.as_str()),
                    _ => None,
                })
                .collect();
            for id in ["al-acabar-salir", "al-acabar-dormir", "al-acabar-apagar"] {
                assert!(ids.contains(&id), "{idioma:?}: {ids:?}");
            }
        }
    }

    #[test]
    fn cada_entrada_activa_hace_algo() {
        for id in [
            "pausar-todo",
            "seguir-todo",
            "tranquilo",
            "pegar-enlace",
            "ventana",
        ] {
            assert!(ORDENES.iter().any(|o| o.id == id), "{id}");
        }
        let mut s = State::default();
        elegir(&mut s, &mut Tx::default(), "tranquilo");
        assert!(s.tranquilo);
    }

    fn pantalla(x: f32, ancho: f32, muesca: Option<[f32; 2]>) -> Pantalla {
        Pantalla {
            marco: [x, 0.0, ancho, 900.0],
            zona: [x, 30.0, ancho, 800.0],
            muesca,
        }
    }

    #[test]
    fn el_panel_sale_debajo_del_icono_y_cabe_entero() {
        let p = pantalla(0.0, 1440.0, None);
        let ([x, y], punta) = panel::sitio([700.0, 0.0, 30.0, 30.0], p, 372.0);
        assert_eq!((x, y, punta), (529.0, 36.0, 186.0));
        // Pegado al borde, se arrima y la punta sigue señalando.
        let ([x, _], punta) = panel::sitio([1400.0, 0.0, 30.0, 30.0], p, 372.0);
        assert_eq!((x, x + punta), (1062.0, 1415.0));
        let ([x, _], _) = panel::sitio(
            [-1900.0, 0.0, 30.0, 30.0],
            pantalla(-1920.0, 1920.0, None),
            372.0,
        );
        assert_eq!(x, -1914.0);
        // Una pantalla más estrecha que el panel no lo manda fuera.
        let ([x, _], _) = panel::sitio([10.0, 0.0, 30.0, 30.0], pantalla(0.0, 300.0, None), 372.0);
        assert_eq!(x, 6.0);
    }

    #[test]
    fn con_varias_pantallas_sale_en_la_que_se_ha_pulsado() {
        let dos = [pantalla(0.0, 1440.0, None), pantalla(1440.0, 1920.0, None)];
        let icono = [1300.0, 0.0, 30.0, 30.0];
        let en = |raton| anclar(Some(icono), raton, &dos).expect("sitio");
        assert_eq!(en([1310.0, 10.0]), (icono, dos[0]));
        // Con el teclado o VoiceOver, el puntero está en cualquier parte: manda el icono.
        assert_eq!(en([2000.0, 500.0]), (icono, dos[0]));
        let (otro, donde) = en([3000.0, 12.0]);
        assert_eq!((otro[0] + 11.0, donde), (3000.0, dos[1]));
        // Sin icono, arriba a la derecha.
        let (sin, donde) = anclar(None, [5.0, 500.0], &dos).expect("sitio");
        assert!(sin[0] > 1300.0 && donde == dos[0]);
        assert_eq!(anclar(None, [0.0, 0.0], &[]), None);
    }

    #[test]
    fn se_sabe_si_lo_tapa_la_muesca_o_no_cabe() {
        let p = [pantalla(0.0, 1512.0, Some([660.0, 850.0]))];
        let en = |x: f32| cabe([x, 0.0, 30.0, 30.0], &p);
        assert!(en(900.0) && en(600.0));
        assert!(
            !en(700.0) && !en(640.0) && !en(840.0),
            "debajo de la muesca"
        );
        assert!(!en(-3000.0) && !en(1500.0), "fuera de la pantalla");
        assert!(!cabe([900.0, -60.0, 30.0, 30.0], &p), "escondido arriba");
    }

    /// Cada estado tiene su dibujo y se dice también con palabras.
    #[test]
    fn el_icono_dice_lo_que_pasa() {
        use EstadoDescarga::{Completada, Descargando, Error, Pausada};
        let de = |estados: &[EstadoDescarga]| State {
            transferencias: estados
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let mut t = transferencia(&format!("t{i}"), "Obra", *e);
                    t.tamano = Some(1 << 30);
                    if *e == Completada {
                        t.progreso = 100.0;
                    }
                    t
                })
                .collect(),
            ..State::default()
        };
        let mira = |s: &State| {
            let b = barra(s);
            (b.ola.fase, b.ola.punto, b.dicho)
        };
        let casos: [(&[EstadoDescarga], _, _); 5] = [
            (&[], Fase::Calma, "nada en marcha"),
            (
                &[Descargando],
                Fase::Bajando(63),
                "1 descarga en marcha, 63 %",
            ),
            (
                &[Pausada, Completada],
                Fase::EnPausa(63),
                "descargas en pausa",
            ),
            (&[Completada], Fase::Compartiendo, "compartiendo 1 descarga"),
            (&[Error], Fase::Calma, "nada en marcha"),
        ];
        for (estados, fase, dicho) in casos {
            assert_eq!(
                mira(&de(estados)),
                (fase, false, format!("Undaload: {dicho}"))
            );
        }
        let mut s = de(&[Descargando, Pausada]);
        s.transferencias[0].comprobando = true;
        assert_eq!(mira(&s).0, Fase::Mirando);
        s.sin_red = true;
        assert_eq!(mira(&s).0, Fase::SinRed);

        // Un cuadro que se ha quedado en la ventana cerrada pide atención; con ella abierta ya se ve.
        let mut s = de(&[Descargando]);
        s.dialogo = Some(crate::state::Dialogo::Salir);
        assert!(!mira(&s).1);
        s.bandeja.cerrada = Some(Instant::now());
        let (_, punto, dicho) = mira(&s);
        assert!(punto && dicho.ends_with("; hay algo que mirar"));
    }

    /// La barra y el Dock dicen lo mismo y se apagan en la misma vuelta.
    #[test]
    fn lo_terminado_sin_ver_se_dice_en_los_dos_sitios_y_se_quita_a_la_vez() {
        let mut s = State {
            transferencias: vec![transferencia("a", "Obra", EstadoDescarga::Completada)],
            ..State::default()
        };
        let ids = ["a".to_owned(), "b".to_owned(), "c".to_owned()].into();
        crate::sin_ver::al_listar(&mut s, &ids, &ids);
        let mira = |s: &mut State| {
            crate::dock::poner_al_dia(s);
            let b = barra(s);
            (s.dock.sin_ver_puesto(), b.ola.sin_ver, b.dicho)
        };
        let (dock, cifra, dicho) = mira(&mut s);
        assert_eq!((dock, cifra), (3, 3));
        assert!(
            dicho.ends_with("; 3 descargas terminadas sin ver"),
            "{dicho}"
        );
        assert!(!dicho.contains("Obra"), "se cuentan, no se nombran");
        s.pantalla = crate::state::Pantalla::Descargas;
        crate::sin_ver::latir(&mut s, true);
        let (dock, cifra, dicho) = mira(&mut s);
        assert_eq!((dock, cifra), (0, 0));
        assert!(!dicho.contains("sin ver"), "{dicho}");
    }

    #[test]
    fn se_mira_varias_veces_si_el_icono_se_ve_aunque_se_llegue_tarde() {
        let no = || false;
        assert!(matches!(mirada(0, 0.1, || true), Mirada::Espera(d, 0) if d.as_millis() == 500));
        assert_eq!(mirada(0, 0.7, || true), Mirada::SeSabe(true));
        assert!(matches!(mirada(0, 0.7, no), Mirada::Espera(d, 1) if d.as_millis() == 900));
        // La app se despierta mucho después de cuando tocaba.
        assert_eq!(mirada(0, 60.0, no), Mirada::Espera(Duration::ZERO, 1));
        assert_eq!(mirada(1, 60.0, no), Mirada::Espera(Duration::ZERO, 2));
        assert_eq!(mirada(2, 60.0, no), Mirada::SeSabe(false));
        assert_eq!(mirada(9, 60.0, || true), Mirada::SeSabe(true));
    }

    #[test]
    fn la_cifra_no_baila_pero_aparece_y_se_va_al_momento() {
        let mut vista = None;
        let mut pon = |n: &str| sin_prisa(&mut vista, n.to_owned(), &mut Tx::default());
        assert_eq!(pon(""), "");
        assert_eq!(pon("4 MB/s"), "4 MB/s");
        assert_eq!(pon("5 MB/s"), "4 MB/s");
        assert_eq!(pon(""), "");
        assert_eq!(pon("6 MB/s"), "6 MB/s");
        vista = Some((Instant::now() - Duration::from_secs(3), "6 MB/s".into()));
        let ya = sin_prisa(&mut vista, "7 MB/s".into(), &mut Tx::default());
        assert_eq!(ya, "7 MB/s");
    }

    #[test]
    fn el_panel_recuerda_lo_ultimo_terminado() {
        let mut b = Bandeja::default();
        b.al_terminar((0..7).map(|i| i.to_string()));
        b.al_terminar(["4".to_owned()].into_iter());
        assert_eq!(b.terminadas, ["4", "6", "5", "3", "2"]);
        assert!(b.rompe);
    }
}
