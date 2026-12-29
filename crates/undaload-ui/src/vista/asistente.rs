//! Asistente: se pide en lenguaje natural y los resultados aparecen en la propia conversación.

use std::borrow::Cow;

use crate::idioma::text;
use rune::{
    Align, El, GrowthSpec, ScrollSource, ScrollSpec, TextStyle, Tx, col, el, icon, rich, row,
};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, TextArea};
use undaload_brain::acciones::{Accion, EnDescarga};
use undaload_brain::avisos::ProactiveHint;

use super::buscar::{detalle, ella_sola, fila};
use super::entera::Donde;
use super::marea::{Mar, la_que_cabe, olita};
use super::ola::{Lugar, ola_viva};
use super::piezas::{
    ancho_panel, cabecera, con_ficha, cristal, cuenta, dato, estado, estado_corto,
    lo_que_quita_la_ficha, margen, paso_de_la_ficha, principal,
};
use super::resultados::{DOS_COLUMNAS, leyenda};
use super::undine::{Encuadre, lo_que_dice, nadando, undine};
use super::{Lienzo, Turno, conversaciones, elegida, encargo, entera, por_turnos};
use crate::avisos;
use crate::conversaciones::{Pasado, Quedo};
use crate::descarga;
use crate::dictamen::Dictamen;
use crate::encontrar::{self, Veredicto};
use crate::formato;
use crate::hallado::{self, ParaBajar};
use crate::hueco;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::modelo::{Modelo, RETIRADO};
use crate::rondas::Rondas;
use crate::runtime;
use crate::state::{
    Busqueda, Dialogo, EnLista, EstadoPropuesta, Fila, Mensaje, Pantalla, Propuesta, Rol, State,
};
use crate::vista::piezas::Dice as _;
use crate::ya_hay;
use undaload_brain::memoria::Falta;

/// Ancho de lectura de la conversación.
const LECTURA: f32 = 720.0;

/// ¿Quedan fuentes por contestar a lo último que se ha pedido, y aún no hay nada que enseñar?
pub(crate) fn buscando(s: &State) -> bool {
    s.mensajes.last().is_some_and(|m| {
        m.resultados.is_empty()
            && m.busqueda.is_some()
            && s.busqueda
                .as_ref()
                .is_some_and(|b| Some(b.id) == m.busqueda && b.pendientes() > 0)
            // Mientras no se sepa qué contestar, sigue en ello.
            || encontrar::por_decidir(s, m)
    })
}

/// El mar del asistente: se embravece mientras piensa o busca.
pub fn mar(s: &State) -> Mar {
    if s.conversaciones.a_la_vista && !s.conversaciones.lista.is_empty() {
        // Por días llega más abajo, y la última se leía entre los puntos.
        return Mar::Remanso;
    }
    if let Modelo::Bajando(d) = s.modelo
        && s.mensajes.is_empty()
    {
        Mar::Llenando((d.fraccion() * 100.0) as u8)
    } else if s.mensajes.is_empty() {
        Mar::Calma
    } else if s.pensando || buscando(s) || crate::agente::trabaja_sin_esperar(s) {
        // Se nota que trabaja en lo bravo que está, no en lo alto: encima se está leyendo.
        Mar::Marejada
    } else {
        // Justo lo que tapa el redactor: la conversación no se lee por encima del agua.
        Mar::Remanso
    }
}

/// El de la vista: en la portada con botón, la cresta se queda por debajo de lo que se lee.
pub(super) fn mar_que_cabe(s: &State, l: &Lienzo) -> Mar {
    /// De la ventana, lo que no es panel.
    const MARCO: f32 = 77.0;
    /// Entre el botón y la cresta.
    const AIRE: f32 = 30.0;
    let mar = mar(s);
    if mar != Mar::Calma || !s.mensajes.is_empty() {
        return mar;
    }
    let (titular, explicacion, Some(_)) = anuncio(s) else {
        return mar;
    };
    let cabe = l.panel - 2.0 * margen(l);
    let titulo = renglones(&titular, 26.0, cabe) * l.k.text_size(32.0);
    let texto = renglones(&explicacion, 14.0, cabe.min(480.0)) * l.k.text_size(20.0);
    // La figura, el botón y los huecos entre las cuatro cosas. Con más de una salida, en un móvil van una bajo otra.
    let bajo_otra = match (l.compacto, otras_salidas(s, l).len()) {
        (true, n @ 1..) => n as f32 * 46.0 + 12.0,
        _ => 0.0,
    };
    let ocupa = alto_de_quien_recibe(s, l) + titulo + texto + 36.0 + bajo_otra + 6.0 + 3.0 * 14.0;
    let debajo = (140.0 - l.flota).max(0.0);
    let muelle = if l.muelle { super::marco::MUELLE } else { 0.0 };
    let libre = (l.alto - MARCO - l.flota - debajo - ocupa) * 0.5 + debajo - muelle;
    la_que_cabe(libre - AIRE)
}

/// Los renglones que hacen falta, a ojo: media letra de ancho por signo, y una entera en chino.
fn renglones(texto: &str, letra: f32, cabe: f32) -> f32 {
    let ancho: f32 = texto
        .chars()
        .map(|c| if u32::from(c) > 0x2e80 { 1.0 } else { 0.5 })
        .sum();
    (ancho * letra / cabe).ceil().max(1.0)
}

/// Al empezar a hablar, el mar baja de la portada a la conversación. Hasta que acaba, donde ella habla hay agua.
pub(super) fn baja_el_mar(s: &State) -> bool {
    s.pantalla == Pantalla::Asistente && !s.mensajes.is_empty() && s.oceano.baja_hasta(mar(s))
}

pub fn pantalla(s: &State, l: &Lienzo) -> El {
    let suya = s.ficha().filter(|_| !s.conversaciones.a_la_vista);
    if let Some(r) = suya
        && l.ancho < DOS_COLUMNAS
    {
        return ella_sola(s, l, r);
    }
    let ficha = suya.map(|r| detalle(s, l, r, false));
    paso_de_la_ficha(s, ficha.is_some());
    s.recogida.que_corra();
    let charla = con_quien_se_habla(s, &junto_a_la_ficha(s, l, ficha.is_some()));
    con_ficha(s, l, ancho_panel(s, l), charla, ficha)
}

/// El sitio que deja la ficha: la conversación se pinta como en una ventana que acabase donde ella empieza.
fn junto_a_la_ficha(s: &State, l: &Lienzo, hay: bool) -> Lienzo {
    /// Con menos que esto va como en una ventana estrecha.
    const HOLGADA: f32 = 480.0;
    let ficha = if hay {
        lo_que_quita_la_ficha(s, l)
    } else {
        0.0
    };
    let panel = l.panel - ficha;
    Lienzo {
        ancho: l.ancho - ficha,
        panel,
        compacto: l.compacto || hay && panel < HOLGADA,
        ..l.clone()
    }
}

/// Dónde empieza lo que se lee en la conversación y lo que mide. Con la ficha al lado se queda donde estaba mientras
/// quepa; si no, se arrima lo justo: lo que se ha pulsado no se va de debajo del puntero.
fn columna(s: &State, l: &Lienzo) -> (f32, f32) {
    let ancho = (l.panel - 2.0 * margen(l)).min(LECTURA);
    let de_siempre = (l.panel + lo_que_quita_la_ficha(s, l) - LECTURA) * 0.5;
    let tope = l.panel - margen(l) - ancho;
    (de_siempre.min(tope).max(margen(l)), ancho)
}

/// Los lados de lo que lleva la conversación: los de siempre o, con la ficha, los que la dejan en [`columna`].
fn en_su_columna(s: &State, l: &Lienzo, pieza: El) -> El {
    if s.mensajes.is_empty() || lo_que_quita_la_ficha(s, l) <= 0.0 {
        return pieza.px(margen(l));
    }
    let (empieza, ancho) = columna(s, l);
    pieza
        .pl(empieza)
        .pr((l.panel - empieza - ancho).max(margen(l)))
}

/// La portada, la conversación o la lista de las de antes.
fn con_quien_se_habla(s: &State, l: &Lienzo) -> El {
    let mut barra = cabecera(
        l,
        if s.mensajes.is_empty() {
            ""
        } else {
            t!("Asistente")
        },
    );
    if s.conversaciones.a_la_vista {
        return entero(s, None, conversaciones::lista(s, l));
    }
    let privada = s.preferencias.privada || s.conversaciones.privada();
    if privada {
        // Dicho antes de escribir, no después.
        barra = barra.child(
            estado_corto(
                l,
                &icons::PRIVADA,
                if l.compacto {
                    t!("No se guarda")
                } else {
                    t!("En privado, no se guarda")
                },
                l.tk.tinta[1],
            )
            .live_region(rune::LiveRegion::Polite)
            .shrink(),
        );
    }
    if !s.mensajes.is_empty() {
        barra = barra.child(
            IconButton::new(&icons::MAS)
                .variant(IconButtonVariant::Ghost)
                .control_size(rune_kit::ControlSize::Large)
                .dice(t!("Empezar otra conversación"))
                .disabled(!s.va_directo && (s.pensando || crate::agente::en_marcha(s).is_some()))
                .on_press(runtime::empezar_de_nuevo)
                .build(&l.k)
                .key("empezar"),
        );
    }
    if !s.conversaciones.lista.is_empty() {
        let icono = if s.pensando {
            &icons::vacio::RELOJ
        } else {
            &icons::RELOJ
        };
        let ocupada = !s.va_directo && (s.pensando || crate::agente::en_marcha(s).is_some());
        let ver = |s: &mut State| s.conversaciones.a_la_vista = true;
        // En un móvil, con «No se guarda» no caben su nombre y el título: el que se cortaba era el título.
        let boton = if l.compacto && privada && !s.mensajes.is_empty() {
            IconButton::new(icono)
                .variant(IconButtonVariant::Ghost)
                .control_size(rune_kit::ControlSize::Large)
                .dice(t!("Conversaciones"))
                .disabled(ocupada)
                .on_press(ver)
                .build(&l.k)
        } else {
            Button::new(t!("Conversaciones"))
                .icon(icono)
                .variant(ButtonVariant::Ghost)
                .disabled(ocupada)
                .on_press(ver)
                .build(&l.k)
        };
        barra = barra.child(boton.key("ver-conversaciones"));
    }
    let clave = if s.mensajes.is_empty() {
        "sin-conversacion"
    } else {
        "conversacion"
    };
    let cuerpo = if s.mensajes.is_empty() {
        portada(s, l)
    } else {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(conversacion(s, l))
            .children(sigue_abajo(s, l))
            // Encima: al abrirse el lateral la columna le pasa por delante, y se leerían las dos cosas a la vez.
            .children(al_lado(s, l))
            .children(asomada(s, l))
            .child(redactor(s, l))
    };
    entero(
        s,
        nadando(s, l, s.undine.panel, lo_que_se_lee),
        col()
            .key(clave)
            .w_full()
            .h_full()
            .child(barra)
            .child(cuerpo),
    )
}

/// Dónde está, en la ventana, lo que Undine puede cruzar al ir de un sitio a otro: lo dicho, «Pensando», los ejemplos y los
/// botones de la cabecera.
fn lo_que_se_lee(s: &State) -> Vec<[f32; 4]> {
    /// Más no caben a la vez en la ventana.
    const ULTIMOS: usize = 40;
    let vuelta = s.mensajes.vuelta();
    let desde = s.mensajes.len().saturating_sub(ULTIMOS);
    let dichos = s.mensajes.iter().enumerate().skip(desde).map(|(i, m)| {
        if m.rol == Rol::Usuario {
            format!("globo-{i}")
        } else {
            format!("mensaje-{vuelta}-{i}")
        }
    });
    let fijos = ["pensando", "ejemplos", "empezar", "ver-conversaciones"];
    dichos
        .chain(fijos.map(str::to_owned))
        .filter_map(|clave| rune::memo::window_layout(&clave))
        .collect()
}

/// Lo que ocupa el panel: una cosa releva a otra. `detras`, lo que pasa por debajo de todo.
fn entero(s: &State, detras: Option<El>, que: El) -> El {
    el().w_full()
        .h_full()
        .on_layout(|s: &mut State, [x, y, ..]| s.undine.panel = [x, y])
        .children(detras)
        .child(por_turnos(que, Turno::Releva, s.oceano.quieto.get()))
}

/// Lo que dice la portada: titular, explicación y, si hace falta decidir algo, el botón.
pub(crate) fn anuncio(s: &State) -> (String, String, Option<Paso>) {
    if let Some(nombre) = ya_hay::callado(s) {
        return (
            tf!("{nombre} no contesta"),
            t!("El programa que lo tiene está cerrado, o ya no lo ofrece. Ábrelo y vuelve a mirar, o quédate con el modelo de Undaload.").to_owned(),
            Some((t!("Volver a mirar"), true, ya_hay::ver_si_sigue)),
        );
    }
    // El disco ha podido llenarse desde que se miró: lo que no cabe no se ofrece.
    if let Modelo::Falta(bytes) | Modelo::FaltaLigera(bytes) = s.modelo
        && !s.asistente.motor_elegido
        && let Some((libre, _)) = s.disco.filter(|(libre, _)| *libre < bytes)
    {
        return (
            t!("Falta sitio para Undine").to_owned(),
            tf!(
                "Ocupa {} y quedan {} libres. El buscador funciona igual.",
                formato::tamano(bytes),
                formato::tamano(libre)
            ),
            Some((t!("Hacer sitio"), true, crate::sitio::hacer)),
        );
    }
    // Con el de otro ordenador da igual cómo esté el de aquí.
    let en_reposo = Modelo::EnReposo;
    let suyo = if s.asistente.motor_elegido {
        &en_reposo
    } else {
        &s.modelo
    };
    match suyo {
        Modelo::Falta(bytes) | Modelo::FaltaLigera(bytes) => {
            let dice = tf!(
                "Entiende lo que le pides y lo hace por ti: busca, ordena, convierte e instala. Ocupa {} \
                 porque el modelo entero se queda en este Mac: lo que le escribes no sale de aquí; la búsqueda \
                 pregunta a las fuentes. Se quita cuando quieras en Ajustes, y sin él lo demás funciona igual.",
                formato::tamano(*bytes)
            );
            let por_que = crate::calidad::por_que_el_pequeno(s);
            (
                t!("Undine, una asistente que vive en tu Mac").to_owned(),
                std::iter::once(dice)
                    .chain(por_que)
                    .collect::<Vec<_>>()
                    .join(" "),
                Some((t!("Descargar a Undine"), true, runtime::instalar_modelo)),
            )
        }
        Modelo::Bajando(d) => {
            let mut partes = vec![tf!(
                "{} de {}",
                formato::tamano(d.hechos),
                formato::tamano(d.total)
            )];
            if d.velocidad > 0.0 {
                partes.push(formato::velocidad(d.velocidad as u64));
            }
            partes.extend(d.restante().map(|s| tf!("quedan {}", formato::duracion(s))));
            let va = tf!(
                "{}. Ya puedes escribirme: busco lo que me digas por su nombre, y lo demás te lo contesto en cuanto esté.",
                partes.join(" · ")
            );
            // Qué es lo que se baja: la persona no lo ha elegido.
            let cual = d.cual.map(|cual| {
                let nombre = &cual.pesos().nombre;
                let ligera = crate::calidad::el_que_toca(s).is_some_and(|toca| cual < toca.calidad);
                if ligera {
                    tf!(
                        "Descargando {nombre} en una versión más ligera, porque a la recomendada le falta sitio. Se cambia en Ajustes."
                    )
                } else {
                    tf!("Descargando {nombre}, el modelo que mejor va en este Mac.")
                }
            });
            (
                tf!("{} %", (d.fraccion() * 100.0) as u32),
                cual.into_iter().chain([va]).collect::<Vec<_>>().join(" "),
                Some((t!("Dejarlo para luego"), false, runtime::posponer_modelo)),
            )
        }
        Modelo::Comprobando => (
            t!("Casi listo").to_owned(),
            t!(
                "Compruebo que lo descargado es lo que se publicó y le hago una prueba en este Mac."
            )
            .to_owned(),
            None,
        ),
        Modelo::Impedido(motivo) => (
            formato::juntas(if motivo.contains("necesita macOS") {
                t!("Hace falta un macOS más nuevo")
            } else {
                t!("Undine no está disponible en este Mac")
            }),
            formato::juntas(&tf!("{motivo} El buscador funciona igual.")),
            // Sin sitio, o con un macOS de antes, tiene arreglo; lo demás, no.
            Some(if motivo.contains("libres en el disco") {
                (t!("Hacer sitio"), true, crate::sitio::hacer)
            } else if motivo.contains("necesita macOS") {
                (
                    t!("Actualizar macOS"),
                    true,
                    super::de_windows::actualizar_macos,
                )
            } else {
                (t!("Ir a Buscar"), true, |s: &mut State| {
                    s.ir_a(Pantalla::Buscar)
                })
            }),
        ),
        Modelo::Fallo(motivo) if *motivo == *RETIRADO => (
            t!("La instalación se ha parado").to_owned(),
            motivo.clone(),
            Some((t!("Reintentar"), true, runtime::instalar_modelo)),
        ),
        Modelo::Fallo(motivo) => (
            t!("La instalación se ha parado").to_owned(),
            tf!("{motivo} Lo descargado se aprovecha al reintentar."),
            Some((t!("Reintentar"), true, runtime::instalar_modelo)),
        ),
        Modelo::Desconocido | Modelo::Listo | Modelo::EnReposo | Modelo::Arrancando => (
            t!("Pídelo como lo dirías").to_owned(),
            t!("Busca, instala, convierte y ordena por ti").to_owned(),
            None,
        ),
    }
}

/// Al lado del botón de la portada, si el elegido se ha callado: el modelo de Undaload.
fn otras_salidas(s: &State, l: &Lienzo) -> Vec<El> {
    if ya_hay::callado(s).is_none() {
        return Vec::new();
    }
    let nuestro = ya_hay::la_otra_salida(s).map(|dice| {
        Button::new(crate::idioma::dicho(dice))
            .control_size(rune_kit::ControlSize::Large)
            .on_press(ya_hay::usar_el_de_undaload)
            .build(&l.k)
            .key("el-de-undaload")
    });
    nuestro.into_iter().collect()
}

/// Encima del cuadro de escribir: el modelo está llegando, el elegido se ha callado, o el de Undaload se quedó a medias y ocupa sitio.
fn lo_del_modelo(s: &State, l: &Lienzo) -> Option<El> {
    let (icono, dice, botones) = if let Some(nombre) = ya_hay::callado(s) {
        // En la portada ya está, con las mismas dos salidas.
        if s.mensajes.is_empty() {
            return None;
        }
        let otra = ya_hay::la_otra_salida(s).map(|dice| {
            Button::new(crate::idioma::dicho(dice))
                .control_size(rune_kit::ControlSize::Small)
                .on_press(ya_hay::usar_el_de_undaload)
                .build(&l.k)
                .key("el-de-undaload")
        });
        let mirar = Button::new(t!("Volver a mirar"))
            .control_size(rune_kit::ControlSize::Small)
            .on_press(ya_hay::ver_si_sigue)
            .build(&l.k)
            .key("volver-a-mirar");
        let botones = std::iter::once(mirar).chain(otra).collect::<Vec<_>>();
        (&icons::ALERTA, tf!("{nombre} no contesta"), botones)
    } else if crate::mientras::viene(s) {
        // En la portada ya se lee.
        if s.mensajes.is_empty() {
            return None;
        }
        let otra_vez = matches!(s.modelo, Modelo::Fallo(_)).then(|| {
            Button::new(t!("Reintentar"))
                .control_size(rune_kit::ControlSize::Small)
                .on_press(runtime::instalar_modelo)
                .build(&l.k)
                .key("reintentar-el-modelo")
        });
        let va = crate::mientras::como_va(s);
        let dice = tf!("El modelo de Undine está de camino: {va}");
        (&icons::DISCO, dice, otra_vez.into_iter().collect())
    } else {
        let bytes = ya_hay::se_puede_quitar(s)?;
        let dice = t!("El modelo de Undaload se quedó a medio descargar").to_owned();
        (&icons::DISCO, dice, vec![quitar_lo_bajado(l, bytes)])
    };
    let color = if ya_hay::callado(s).is_some() {
        l.tk.warn
    } else {
        l.tk.accent
    };
    let l = &l.en_vidrio();
    let caja = row()
        .w_full()
        .max_w(LECTURA)
        .px(18.0)
        .py(10.0)
        .gap(12.0)
        .items_center();
    Some(
        cristal(l, caja)
            .key("lo-del-modelo")
            .role("status")
            .child(icon(icono, 20.0).color(color))
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(10.0)
                    .items_center()
                    .flex_wrap()
                    .child(
                        text(dice)
                            .font(l.k.ty.ui)
                            .color(l.tk.tinta[0])
                            .wrap()
                            .min_w(180.0)
                            .grow(1.0),
                    )
                    .children(botones),
            ),
    )
}

/// Lo que se había bajado del modelo de Undaload, cuando ya se usa otro.
pub(super) fn quitar_lo_bajado(l: &Lienzo, bytes: u64) -> El {
    Button::new(crate::idioma::dicho(tf!(
        "Quitar lo descargado ({})",
        formato::tamano(bytes)
    )))
    .control_size(rune_kit::ControlSize::Small)
    .on_press(ya_hay::quitar_lo_de_a_medias)
    .build(&l.k)
    .key("quitar-lo-bajado")
}

/// Texto del botón, si es la acción principal y qué hace.
type Paso = (&'static str, bool, fn(&mut State));

fn boton(l: &Lienzo, (nombre, destacado, hacer): Paso) -> El {
    let boton = Button::new(crate::idioma::dicho(nombre))
        .control_size(rune_kit::ControlSize::Large)
        .on_press(hacer);
    let boton = if destacado {
        boton.skin(principal(&l.k, &l.tk))
    } else {
        boton
    };
    let boton = boton.build(&l.k).key("accion-modelo");
    // El aviso de disco trae otro igual: se nombra por lo que hace aquí.
    if nombre == t!("Hacer sitio") {
        boton.label(t!("Hacer sitio para Undine"))
    } else {
        boton
    }
}

/// ¿Cabe Undine entera en la portada?
fn entera(s: &State, l: &Lienzo) -> bool {
    s.preferencias.undine && l.alto >= 820.0 && !crate::calidad::impedido(s)
}

/// El ancho de la ola que recibe cuando no recibe Undine.
const OLA: f32 = 210.0;

fn sin_cara(s: &State) -> bool {
    !s.preferencias.undine || crate::calidad::impedido(s)
}

fn alto_de_quien_recibe(s: &State, l: &Lienzo) -> f32 {
    if sin_cara(s) {
        super::ola::alto_de(OLA)
    } else if entera(s, l) {
        305.0
    } else if l.alto < 700.0 {
        130.0
    } else {
        160.0
    }
}

/// Undine, saliendo del mar tan grande como quepa; sin ella, la ola.
fn quien_recibe(s: &State, l: &Lienzo) -> El {
    // Sin asistente que hable, no hay nadie a quien ponerle cara.
    if sin_cara(s) {
        return ola_viva(s, l, Lugar::Vacio, OLA);
    }
    let alto = alto_de_quien_recibe(s, l);
    let encuadre = if entera(s, l) {
        Encuadre::Entera
    } else {
        Encuadre::Busto
    };
    let ancho = encuadre.ancho(alto);
    let ella = undine(
        s,
        l,
        encuadre,
        alto,
        [l.ancho - l.panel * 0.5, l.alto * 0.27],
    );
    // Lo que dice va a su derecha, a la altura de la cara; sin sitio, encima.
    let cabe = (l.panel - ancho) * 0.5 - 24.0;
    let dice = if cabe >= 150.0 {
        lo_que_dice(s, l, cabe.min(260.0)).map(|d| {
            row()
                .key("a-su-lado")
                // Lo que lleva en la mano o en la cabeza sobresale por ese lado.
                .absolute(
                    ancho * if s.undine.lleva_algo() { 1.0 } else { 0.93 },
                    alto * 0.16,
                )
                .w(cabe.min(260.0))
                .child(d)
        })
    } else {
        lo_que_dice(s, l, (l.panel - 40.0).min(300.0)).map(|d| {
            row()
                .key("a-su-lado")
                .absolute(ancho * 0.5 - (l.panel - 40.0).min(300.0) * 0.5, -46.0)
                .w((l.panel - 40.0).min(300.0))
                .justify_center()
                .child(d)
        })
    };
    el().key("undine-y-lo-que-dice")
        .size(ancho, alto)
        .child(ella)
        .children(dice)
}

/// Lo que tiene que quedar libre a un lado de la conversación para que Undine quepa ahí.
const A_SU_LADO: f32 = 158.0;

/// Entre asomarse y ponerse al lado cambia de sitio con todo lo demás moviéndose: se va, y sale en el otro cuando lo que
/// se lee ya se ha apartado. Fundiéndose por el camino, lo que dice se leía encima de la conversación.
fn cambia_de_sitio(s: &State, ella: El) -> El {
    por_turnos(ella, Turno::Aupa, s.oceano.quieto.get())
}

/// Asomada, lo que mide y lo que le tapa el cuadro de escribir, con el hueco que hay encima de él.
const ASOMA: f32 = 84.0;
const DETRAS: f32 = 20.0;

/// Cuando habla sale hasta la cintura, y el cuadro de escribir ya casi no la tapa: se le ven la boca y las manos.
fn en_pie(l: &Lienzo) -> f32 {
    if l.alto < 640.0 { 120.0 } else { 152.0 }
}
const DETRAS_EN_PIE: f32 = 6.0;

/// Lo que mide ella ahora, lo que tiene de alto su sitio y lo que le tapa el cuadro de escribir. El sitio crece antes que
/// ella y no se devuelve al callarse: la conversación acaba encima, así que nunca tapa lo que se lee ni lo mueve.
fn medidas(s: &State, l: &Lienzo) -> (f32, f32, f32) {
    let va = |de: f32, a: f32| (de + (a - de) * s.undine.sitio_suyo()).round();
    let ella = if s.undine.se_levanta() {
        en_pie(l)
    } else {
        ASOMA
    };
    (ella, va(ASOMA, en_pie(l)), va(DETRAS, DETRAS_EN_PIE))
}

/// ¿Se asoma por detrás de donde se escribe?
fn se_asoma(s: &State, l: &Lienzo) -> bool {
    s.preferencias.undine && columna(s, l).0 < A_SU_LADO && l.alto >= 520.0
}

/// Lo que puede medir de ancho lo que dice, asomada.
fn ancho_del_globo(s: &State, l: &Lienzo) -> f32 {
    (columna(s, l).1 - Encuadre::Busto.ancho(ASOMA) - 40.0).min(300.0)
}

/// Lo que queda libre después de lo último, para que con la conversación al final se lea y se pulse: ni se funde con el
/// borde ni lo tapa lo que diga Undine. Es siempre lo mismo, hable o no: al hablar no se mueve lo que se está leyendo.
fn aire_del_final(s: &State, l: &Lienzo) -> f32 {
    const DE_SIEMPRE: f32 = 28.0;
    /// El que ya lleva cada mensaje por debajo, menos lo que se deja entre lo último y lo que haya.
    const YA_HAY: f32 = 20.0 - 8.0;
    /// Las letras de lo más largo que dice, con un título dentro.
    const LETRAS: f32 = 60.0;
    /// Lo que ocupa un renglón suyo con el hueco que lo separa del siguiente, en letras.
    const RENGLON: f32 = 1.25 + 0.27;
    let fundido = (l.alto - 200.0) * FUNDIDO;
    let globo = if se_asoma(s, l) {
        let letra = l.k.text_size(17.0);
        // Sus lados quitan 28, y una letra ocupa algo más de media de ancho.
        let por_renglon = ((ancho_del_globo(s, l) - 28.0) / (letra * 0.55)).max(1.0);
        let alto = (LETRAS / por_renglon).ceil() * letra * RENGLON + 18.0;
        // Lo que sube por encima de ella.
        alto - (ASOMA - DETRAS - 8.0)
    } else {
        0.0
    };
    (fundido.max(globo) - YA_HAY).max(DE_SIEMPRE)
}

/// Bajo el agua no ocupa: según baja, su sitio va siendo de la conversación, y pasa a contar en el hueco del final. Suma
/// lo mismo que quita, así que lo que se está leyendo no se mueve cuando entra ni cuando sale.
fn sitio_que_deja(s: &State, l: &Lienzo) -> f32 {
    if se_asoma(s, l) {
        let (_, sitio, tapa) = medidas(s, l);
        let baja = s.undine.cede() * Encuadre::Busto.hondo(ASOMA) * sitio / ASOMA;
        baja.min(sitio - tapa).round()
    } else {
        0.0
    }
}

/// Sin sitio a un lado, se asoma por detrás de donde se escribe: la conversación sigue siendo con ella.
fn asomada(s: &State, l: &Lienzo) -> Option<El> {
    /// Lo que puede crecer el globo por encima de ella.
    const ENCIMA: f32 = 120.0;
    if !se_asoma(s, l) {
        return None;
    }
    s.undine.se_asoma();
    let deja = sitio_que_deja(s, l);
    let (empieza, _) = columna(s, l);
    let (alto, sitio, tapa) = medidas(s, l);
    // Lo tapado se mide desde abajo: asomada en el sitio grande, sigue igual de metida.
    let hundida = tapa
        - if s.undine.se_levanta() {
            DETRAS_EN_PIE
        } else {
            DETRAS
        };
    let ancho = Encuadre::Busto.ancho(alto);
    let x = empieza + 12.0;
    let cara = [
        l.ancho - l.panel + x + ancho * 0.5,
        l.alto - 90.0 - alto * 0.55,
    ];
    let suya = row()
        .key("undine-se-asoma")
        .w_full()
        .h(sitio)
        .items_end()
        .mt(-deja)
        .mb(-tapa)
        .pl(x);
    // Debajo del agua no se la toca: ahí está lo que se lee.
    let suya = if deja > 0.0 {
        suya.inert().a11y_hidden()
    } else {
        suya
    };
    Some(cambia_de_sitio(
        s,
        suya.child(
            row()
                .mb(hundida)
                .child(undine(s, l, Encuadre::Busto, alto, cara)),
        )
        // Flota: al hablar no se mueve lo que se está leyendo, y lo que dice nunca queda detrás.
        .children(lo_que_dice(s, l, ancho_del_globo(s, l)).map(|d| {
            col()
                .key("a-su-lado")
                .absolute(x + ancho + 6.0, -ENCIMA)
                .h(ENCIMA + sitio - tapa - 8.0)
                .justify_end()
                .child(d)
        })),
    ))
}

/// En la conversación sale del agua al lado de donde se escribe, si a la izquierda hay sitio.
fn al_lado(s: &State, l: &Lienzo) -> Option<El> {
    const SENTADA: f32 = 116.0;
    /// Hablando, tan grande como quepa sin meterse en lo que se lee.
    const EN_PIE: f32 = 190.0;
    /// Lo que sube sobre el borde: el mar le llega a la cintura, no a la cara.
    const SUBE: f32 = 40.0;
    let (libre, _) = columna(s, l);
    if !s.preferencias.undine || libre < A_SU_LADO {
        return None;
    }
    let alto = if s.undine.se_levanta() {
        let cabe = (libre - 8.0) / Encuadre::Busto.ancho(100.0) * 100.0;
        cabe.clamp(SENTADA, EN_PIE).floor()
    } else {
        SENTADA
    };
    let ancho = Encuadre::Busto.ancho(alto);
    let x = (libre - ancho - 6.0).max(0.0);
    let cara = [
        l.ancho - l.panel + x + ancho * 0.5,
        l.alto - SUBE - alto * 0.55,
    ];
    let dice = lo_que_dice(s, l, (libre - 20.0).min(230.0));
    Some(cambia_de_sitio(
        s,
        col()
            .key("undine-al-lado")
            .pin(Some(0.0), None, None, Some(SUBE))
            .w(libre)
            .gap(2.0)
            .children(dice.map(|d| row().key("encima").w_full().justify_end().pr(8.0).child(d)))
            .child(
                row()
                    .w_full()
                    .pl(x)
                    .child(undine(s, l, Encuadre::Busto, alto, cara)),
            ),
    ))
}

fn portada(s: &State, l: &Lienzo) -> El {
    let (titular, explicacion, accion) = anuncio(s);
    let bajando = matches!(s.modelo, Modelo::Bajando(_));
    let cuerpo = if bajando { 44.0 } else { 26.0 };
    let peso = if bajando { 350.0 } else { 600.0 };
    let portada = col()
        .key("portada-asistente")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(14.0)
        .px(margen(l))
        // Con botón debajo, algo más arriba: la cresta no roza lo que se lee.
        .pb(match (&accion, l.compacto) {
            (Some(_), _) => (140.0 - l.flota).max(0.0),
            (None, true) => (138.0 - l.flota).max(0.0),
            // Entera es más alta que la ola: sube para que el mar siga debajo de lo que se lee.
            (None, false) if entera(s, l) => (184.0 - l.flota).max(0.0),
            (None, false) => (112.0 - l.flota).max(0.0),
        })
        .child(quien_recibe(s, l))
        .child(
            text(titular)
                .role("heading")
                .font(l.k.text(TextStyle::new(cuerpo, peso)))
                .font_features([(*b"tnum", 1)])
                .align(Align::Center)
                .wrap()
                .color(l.tk.tinta[0]),
        )
        .child(
            text(explicacion)
                .font(l.k.ty.body)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[1])
                .wrap()
                .align(Align::Center)
                .max_w(480.0),
        );
    match accion {
        // Mientras llega ya se le puede escribir.
        Some(accion) if crate::mientras::viene(s) => portada
            .child(botones_de_portada(s, l, accion))
            .child(redactor(s, l)),
        Some(accion) => portada.child(botones_de_portada(s, l, accion)).children(
            aviso(s, l)
                // Que falta sitio ya lo dice la portada, con el mismo botón.
                .filter(|_| {
                    accion.0 != t!("Hacer sitio")
                        || !matches!(avisos::actual(s), Some(ProactiveHint::PocoDisco { .. }))
                })
                .map(|a| a.mt(12.0)),
        ),
        None if crate::mientras::viene(s) => portada.child(olita(l)).child(redactor(s, l)),
        None if s.modelo == Modelo::Comprobando => portada.child(olita(l)).children(aviso(s, l)),
        None => portada.child(ejemplos(s, l)).child(redactor(s, l)),
    }
}

/// El botón de la portada y, si hay más de una salida, las otras a su lado.
fn botones_de_portada(s: &State, l: &Lienzo, accion: Paso) -> El {
    let otras = otras_salidas(s, l);
    if otras.is_empty() {
        return boton(l, accion).mt(6.0);
    }
    row()
        .key("salidas-del-modelo")
        .mt(6.0)
        .max_w_full()
        .flex_wrap()
        .justify_center()
        .items_center()
        .gap(10.0)
        .child(boton(l, accion))
        .children(otras)
}

/// Lo que mide de ancho una fila de resultados en la conversación: la columna y el relleno que sobresale por los
/// lados. No es lo que mide el panel.
fn ancho_de_fila(l: &Lienzo) -> f32 {
    (l.panel - 2.0 * margen(l)).min(LECTURA) + 24.0
}

textos! { /// Lo que se enseña para empezar.
pub(crate) const EJEMPLOS: [&str; 3] = [
    t!("Una del Oeste muda, en buena calidad"),
    t!("Un juego para mi Mac"),
    t!("Un programa para grabar la pantalla"),
]; }

textos! { /// En lugar del segundo, hasta que se use.
const DE_WEBS: &str = t!("Busca una web con partituras de guitarra"); }

textos! { /// El tercero, aquí: el navegador no se ve hasta que se sabe que está. En el móvil no, que se abriría en el Mac.
const AL_NAVEGADOR: &str = t!("Abre archive.org en el navegador"); }

/// Para empezar sin pensar qué decir: se copia en el redactor y se puede cambiar antes de enviarlo.
fn ejemplos(s: &State, l: &Lienzo) -> El {
    let segundo = if s.preferencias.sin_pistas_de_webs {
        EJEMPLOS[1]
    } else {
        *DE_WEBS
    };
    row()
        .key("ejemplos")
        .role("group")
        .label(t!("Ejemplos"))
        .w_full()
        .max_w(LECTURA)
        .flex_wrap()
        .justify_center()
        .gap(8.0)
        .children([EJEMPLOS[0], segundo, *AL_NAVEGADOR].map(|ejemplo| {
            row()
                .key(ejemplo)
                .role("button")
                .label(crate::idioma::dicho(tf!("Escribir «{ejemplo}»")))
                .max_w_full()
                .min_h(l.k.text_size(28.0))
                .px(12.0)
                .items_center()
                .radius(l.k.text_size(14.0))
                .fill(l.tk.fill[1])
                .hover_fill(l.tk.fill[2])
                .press_scale(0.97)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.borrador = rune::TextEdit::new(ejemplo);
                    tx.focus("borrador", false);
                })
                .child(
                    text(ejemplo)
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[1])
                        .truncate(),
                )
        }))
}

/// Lo de abajo de la conversación que se desvanece, de su alto.
const FUNDIDO: f32 = 0.05;

fn conversacion(s: &State, l: &Lienzo) -> El {
    let aire = aire_del_final(s, l);
    en_su_columna(s, l, col().key("charla"))
        .role("log")
        .label(t!("Conversación"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        // El texto se desvanece antes de llegar al agua.
        .mask_fade_y(0.0, FUNDIDO)
        .scroll(ScrollSpec::stick_bottom())
        // Una respuesta larga no se lee desde el final: al crecer se para con lo que se pidió arriba.
        .stick_bottom_stop_at(principio_de_la_ultima(s), AIRE)
        // Si queda algo por leer que Undine tapa, se aparta cuando esto se pare.
        .on_scroll_offset_state(move |s: &mut State, p, tx: &mut Tx| {
            let queda = p.max[1] - p.offset[1] > aire + 12.0;
            s.undine.se_corre(queda);
            let la_persona = matches!(p.source, ScrollSource::Direct | ScrollSource::Momentum);
            let cambia = s.al_final.se_mueve(queda, la_persona);
            tx.wake_after(std::time::Duration::from_millis(400));
            if !cambia {
                tx.live_only();
            }
        })
        .child(
            col()
                .w_full()
                .max_w(LECTURA)
                .pt(8.0)
                .pb(aire + sitio_que_deja(s, l))
                .child(lista(s, l))
                .children(crate::hueco::espera(s).map(|e| espera(l, &e)))
                .children(s.pensando.then(|| {
                    row()
                        .self_start()
                        .max_w_full()
                        .key("pensando")
                        .gap(10.0)
                        .items_center()
                        .child(olita(l))
                        .child(dato(l, hueco::que_hace(s)))
                })),
        )
}

/// Ha subido a leer y ha llegado algo: no se la mueve, se le dice. Va encima de lo último que se ve, sin ocupar.
fn sigue_abajo(s: &State, l: &Lienzo) -> Option<El> {
    /// Entre el botón y lo que haya debajo de la charla.
    const AIRE: f32 = 10.0;
    crate::al_final::hay_nuevo(s).then(|| {
        let alto = l.k.text_size(34.0);
        let boton = Button::new(t!("Hay algo más abajo"))
            .icon(&icons::PUNTA_ABAJO)
            .variant(ButtonVariant::Ghost)
            .on_press(|_: &mut State, tx: &mut Tx| tx.scroll_to_bottom("charla"))
            .build(&l.k)
            .key("ir-abajo");
        let suyo = cristal(l, row().h(alto).items_center().px(4.0))
            .radius(alto * 0.5)
            .mt(-(alto + AIRE))
            .child(boton);
        por_turnos(
            col()
                .key("hay-algo-mas-abajo")
                .role("status")
                .live_region(rune::LiveRegion::Polite)
                .w_full()
                .h(0.0)
                .items_center()
                .child(suyo),
            Turno::Releva,
            s.oceano.quieto.get(),
        )
    })
}

/// Lo que se ha pedido y espera a que el modelo quepa o quede libre: por qué, qué puede hacer la persona, y seguir sin
/// él.
fn espera(l: &Lienzo, e: &hueco::Espera) -> El {
    let (icono, que, detalle) = match &e.falta {
        Some(falta) => (&icons::MODELO, Falta::QUE, falta.que_hacer()),
        None => (
            &icons::RELOJ,
            t!("El modelo está ocupado con otra app."),
            t!("Espero mi turno y te contesto en cuanto me toque.").to_owned(),
        ),
    };
    let menor = |t: String| text(t).font(l.k.ty.text_small).color(l.tk.tinta[1]).wrap();
    let pendiente = match (&e.pregunta, e.cuantas) {
        (Some(p), 1) => Some(tf!("Tu pregunta sigue aquí: «{p}».")),
        (None, 1) => Some(t!("Seguiré donde lo dejé.").to_owned()),
        (_, n) => Some(tf!("Tengo {n} cosas esperando. Las haré en orden.")),
    };
    let video = e.video.as_ref().map(|titulo| {
        tf!("He cerrado «{titulo}», que estaba en pausa, para hacer sitio. Sigue en «Continuar viendo».")
    });
    let texto = col()
        .key("por-que-espera")
        .role("status")
        .live_region(rune::LiveRegion::Polite)
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(text(que).font(l.k.ty.ui_medium).color(l.tk.tinta[0]).wrap())
        .child(text(detalle).font(l.k.ty.body).color(l.tk.tinta[0]).wrap())
        .children(pendiente.map(menor))
        .children(video.map(menor));
    let mut botones = row().w_full().gap(8.0).justify_end().flex_wrap().child(
        Button::new(t!("Dejarlo"))
            .variant(ButtonVariant::Ghost)
            .on_press(hueco::dejarlo)
            .build(&l.k)
            .key("dejarlo"),
    );
    if let (Some(p), Some(_)) = (&e.pregunta, &e.busqueda) {
        botones = botones.child(
            Button::new(t!("Buscarlo tal cual"))
                .icon(&icons::LUPA)
                .skin(principal(&l.k, &l.tk))
                .on_press(hueco::buscar_tal_cual)
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Buscarlo tal cual: {p}")))
                .key("buscar-tal-cual"),
        );
    }
    col()
        .key("espera-al-modelo")
        .role("group")
        .label(t!("Esperando al modelo"))
        .w_full()
        .px(18.0)
        .py(14.0)
        .gap(12.0)
        .radius(l.tk.r_card)
        .fill(l.tk.fill[0])
        .border(1.0, l.tk.line[0])
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_start()
                .child(icon(icono, 20.0).color(l.tk.accent))
                .child(texto),
        )
        .child(botones)
}

fn boton_de_parar(l: &Lienzo, parar: impl Fn(&mut State) + 'static) -> El {
    Button::new(t!("Parar"))
        .control_size(rune_kit::ControlSize::Large)
        .on_press(parar)
        .build(&l.k)
        .label(t!("Parar a Undine"))
}

/// Donde estaba «Enviar» mientras piensa. «Parar» sale al rato, pero su sitio se guarda desde que empieza: así, al salir,
/// no mueve nada.
fn parar_de_pensar(s: &State, l: &Lienzo, enviar: El) -> El {
    let parar = boton_de_parar(l, |s: &mut State| {
        // El botón se va: quien venga con el teclado sigue en el cuadro.
        if hueco::parar(s) {
            s.foco = Some("borrador");
        }
    });
    if hueco::se_puede_parar(s) {
        return el().child(parar.key("parar-al-asistente"));
    }
    let hueco_suyo = parar.key("sitio-de-parar").inert().a11y_hidden();
    el().child(hueco_suyo.opacity(0.0)).child(
        row()
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .items_center()
            .justify_end()
            .child(enviar),
    )
}

/// Debajo de una pregunta que nadie llegó a contestar.
fn a_medias(s: &State, l: &Lienzo, i: usize, texto: &str) -> El {
    let ultima = i + 1 == s.mensajes.len();
    let busca = ultima && undaload_brain::assistant::tal_cual(texto).is_some();
    let mut fila = row()
        .key(format!("se-quedo-a-medias-{i}"))
        .w_full()
        .gap(8.0)
        .items_center()
        .justify_end()
        .flex_wrap()
        .child(dato(l, hueco::como_quedo(s, i)).max_lines(0));
    if busca {
        fila = fila.child(
            Button::new(t!("Buscarlo tal cual"))
                .variant(ButtonVariant::Ghost)
                .icon(&icons::LUPA)
                .on_press(move |s: &mut State| hueco::buscar_la_que_falta(s, i))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Buscarlo tal cual: {texto}")))
                .key(format!("buscar-la-que-falta-{i}")),
        );
    }
    if contesta(s) {
        fila = fila.child(
            Button::new(t!("Volver a preguntar"))
                .disabled(crate::agente::ocupada(s).is_some())
                .on_press(move |s: &mut State| hueco::volver_a_preguntar(s, i))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Volver a preguntar: {texto}")))
                .key(format!("volver-a-preguntar-{i}")),
        );
    }
    fila
}

/// Lo que queda por encima de lo que se pidió cuando la conversación se para en ello.
pub(crate) const AIRE: f32 = 8.0;

/// Desde dónde se lee la última respuesta si lleva una obra entera o lo que se aconseja: lo que se pidió, que va justo
/// encima. Vacía si no lleva nada de eso.
pub(crate) fn principio_de_la_ultima(s: &State) -> String {
    /// Letras de lo pedido que caben con sitio de sobra para la respuesta; con más, se empieza por ella.
    const CORTO: usize = 240;
    let i = s.mensajes.len().saturating_sub(1);
    let larga = |m: &Mensaje| m.busqueda.is_some() || m.consejo.is_some() || m.fuentes.is_some();
    // Mientras contesta falta lo que dice al final, y es lo que hay que leer: parada en las tarjetas, quedaba debajo del
    // cuadro de escribir.
    if crate::directo::en_marcha(s) || !s.mensajes.get(i).is_some_and(larga) {
        return String::new();
    }
    let pedido = i.checked_sub(1).filter(|j| {
        s.mensajes.get(*j).is_some_and(|m| {
            m.rol == Rol::Usuario && m.texto.len() <= CORTO && m.texto.lines().count() <= 4
        })
    });
    format!("mensaje-{}-{}", s.mensajes.vuelta(), pedido.unwrap_or(i))
}

/// Los mensajes. Solo existen los que se ven y los de al lado: así una charla de miles se pinta igual de
/// rápido que una de diez.
fn lista(s: &State, l: &Lienzo) -> El {
    /// Lo que mide uno antes de verlo: un renglón y su aire.
    const UNO: f32 = 60.0;
    let lienzo = l.clone();
    let vuelta = s.mensajes.vuelta();
    col()
        .key("mensajes")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            s.mensajes.len(),
            UNO,
            move |_: &State, i| Cow::Owned(format!("mensaje-{vuelta}-{i}")),
            move |s: &State, i| match s.mensajes.get(i) {
                // El aire va dentro: lo que está fuera de la vista no lo tiene.
                // Con un trozo elegido, el menú es el de copiarlo.
                Some(m) => el()
                    .w_full()
                    .on_secondary_press(menus::al_pulsar(Sobre::Mensaje(i)))
                    .child(menus::con_su_texto_y(
                        mensaje(s, &lienzo, i, m).pb(20.0),
                        Sobre::Mensaje(i),
                    )),
                None => col(),
            },
        )
        .virtual_rows_version(vuelta)
        .virtual_rows_append_only()
}

/// ¿Serviría de algo preguntar ahora?
pub(crate) fn contesta(s: &State) -> bool {
    !s.pensando && (s.asistente.motor_elegido || s.modelo.disponible())
}

fn mensaje(s: &State, l: &Lienzo, i: usize, m: &Mensaje) -> El {
    let caja = col().w_full().gap(10.0);
    match m.rol {
        Rol::Usuario => caja
            .items_end()
            .child(
                col()
                    .key(format!("globo-{i}"))
                    .max_w(LECTURA * 0.8)
                    .px(12.0)
                    .py(8.0)
                    .radius(l.tk.r_card)
                    .fill(l.tk.fill[1])
                    .child(
                        text(m.texto.clone())
                            .font(l.k.ty.body)
                            .color(l.tk.tinta[0])
                            .wrap()
                            .selectable(true),
                    ),
            )
            .children(m.desde_movil.then(|| dato(l, t!("Desde el móvil"))))
            .children(
                m.texto
                    .contains(undaload_brain::claves::TAPADA)
                    .then(|| dato(l, t!("He tapado lo que parecía una clave"))),
            )
            .children(hueco::a_medias(s, i).then(|| a_medias(s, l, i, &m.texto))),
        // Con la instalación parada, el panel de abajo ya dice qué pasa y cómo seguir.
        Rol::Fallo if !contesta(s) && !s.pensando => caja,
        Rol::Fallo => caja
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .items_start()
                    .child(icon(&icons::ALERTA, 18.0).color(l.tk.bad))
                    .child(
                        text(m.texto.clone())
                            .font(l.k.ty.body)
                            .color(l.tk.bad)
                            .wrap()
                            .min_w(0.0)
                            .grow(1.0),
                    ),
            )
            .children((i + 1 == s.mensajes.len() && contesta(s)).then(|| {
                row().child(
                    Button::new(t!("Volver a preguntar"))
                        .on_press(runtime::repreguntar)
                        .build(&l.k)
                        .key("repreguntar"),
                )
            })),
        Rol::Asistente => {
            let tarea = crate::agente::de_mensaje(s, m);
            // Mientras trabaja no hay nada dicho todavía: solo su tarjeta.
            let mut caja = caja.children((!m.texto.is_empty() || tarea.is_none()).then(|| {
                let (dice, marcas) = super::undine::se_ve(s, i, &m.texto);
                rich(dice, marcas)
                    .font(l.k.ty.body)
                    .color(l.tk.tinta[0])
                    .wrap()
                    .selectable(true)
            }));
            if let Some(t) = tarea {
                let citas = t.citas.iter().enumerate();
                caja = caja
                    .children(citas.map(|(n, c)| super::agente::cita(l, t.id, n, c)))
                    .children(super::agente::tarjeta(
                        s,
                        l,
                        t,
                        s.hueco.espera_la_tarea(t.id),
                    ));
                if t.estado == crate::agente::Estado::Pregunta && !t.opciones.is_empty() {
                    let id = t.id;
                    caja = caja.child(super::agente::opciones(
                        l,
                        &format!("tarea-{id}"),
                        &t.opciones,
                        move |s, opcion, _| crate::agente::contestar(s, id, opcion, true),
                    ));
                }
                // Los planes que ha puesto en marcha llevan su tarjeta de siempre, debajo: ahí se ve el avance
                // y se pregunta lo que solo se sabe al llegar.
                let planes = t.pasos.iter().flat_map(|p| &p.encargos);
                caja = caja.children(
                    planes
                        .filter_map(|id| s.encargos.iter().find(|e| e.id == *id))
                        .filter(|e| e.pasos.len() > 1 || e.pregunta())
                        .map(|e| encargo::tarjeta(s, l, e)),
                );
            }
            caja = caja.children(super::de_donde_sale::plegado(l, i, m));
            if let Some(c) = &m.consejo {
                caja = caja.gap(14.0).child(super::consejo::tarjetas(s, l, i, c));
            }
            if let Some(f) = &m.fuentes {
                caja = caja
                    .gap(14.0)
                    .child(super::fuente_nueva::tarjetas(s, l, i, f));
            }
            // Solo la última pregunta se contesta pulsando: las de antes ya tienen respuesta.
            if !m.opciones.is_empty() && i + 1 == s.mensajes.len() {
                caja = caja.child(super::agente::opciones(
                    l,
                    &i.to_string(),
                    &m.opciones,
                    |s, opcion, _| runtime::contestar_con(s, opcion),
                ));
            }
            if let Some(propuesta) = &m.propuesta {
                caja = caja.child(tarjeta(s, l, i, propuesta));
            }
            if let Some(e) = s.encargos.iter().find(|e| Some(e.id) == m.encargo) {
                // Qué se va a bajar, con lo que permite juzgarlo, y su ficha a un clic.
                let alto = l.fila(48.0);
                caja = caja.children(m.resultados.first().map(|r| {
                    let abrir = r.clone();
                    el().self_stretch().mx(-12.0).child(
                        fila(s, l, r, alto, ancho_de_fila(l), true)
                            .key(format!("a-bajar-{i}"))
                            .on_press(move |s: &mut State| {
                                s.abrir_ficha(&abrir);
                            }),
                    )
                }));
                caja = caja
                    .children(leyenda(l, m.resultados.iter().take(1)))
                    .child(encargo::tarjeta(s, l, e));
            }
            if let Some(en_lista) = &m.en_lista {
                caja = caja.child(lo_que_hay(s, l, i, en_lista));
            }
            if m.costumbres {
                caja = caja.child(encargo::costumbres(l, &s.preferencias.costumbres));
            }
            if m.guia {
                caja = caja.child(
                    row().child(
                        Button::new(t!("Ver cómo abrirlos"))
                            .on_press(|s: &mut State| {
                                s.abrir(Dialogo::Puertos { comprobado: false });
                            })
                            .build(&l.k)
                            .key(format!("guia-{i}")),
                    ),
                );
            }
            if let Some(p) = &m.pasado {
                caja = caja.child(pasado(l, i, p));
            }
            if !m.salen.is_empty() {
                // Su dibujo queda en línea con la respuesta.
                let salen = m.salen.iter().enumerate();
                caja = caja.child(
                    col()
                        .key(format!("donde-sale-{i}"))
                        .role("list")
                        .label(t!("Dónde sale"))
                        .w_full()
                        .mx(-8.0)
                        .children(salen.map(|(j, h)| {
                            super::biblioteca::textos::sale(l, h).key(format!("sale-{i}-{j}"))
                        })),
                );
            }
            if m.encargo.is_none()
                && let Some(v) = &m.veredicto
            {
                return veredicto(s, l, i, m, v, caja);
            }
            if m.encargo.is_none() && m.parecidas && !m.resultados.is_empty() {
                return se_parecen(s, l, i, m, caja);
            }
            if m.encargo.is_none()
                && let Some(obra) = &m.entera
            {
                let ancho = (l.panel - 2.0 * margen(l)).min(LECTURA);
                let ultima = i + 1 == s.mensajes.len();
                // El botón lleno es uno: si están todas en él, los de cada una van detrás.
                let de_una = todo_de_una(s, l, i, m);
                let lleno = de_una.as_ref().is_some_and(|(_, lleno)| *lleno);
                let caja = caja.children(de_una.map(|(b, _)| b));
                let donde = if ultima && !lleno {
                    Donde::Delante
                } else {
                    Donde::Atras
                };
                let todos = s.busqueda.as_ref().is_some_and(|b| b.id == obra.busqueda);
                return caja
                    .gap(20.0)
                    .children(encontrar::va_a_fondo(s, m).map(|r| a_fondo(l, r)))
                    .child(entera::obra(s, l, obra, ancho, donde))
                    .children(todos.then(|| en_buscar(s, l, i)));
            }
            if m.encargo.is_none()
                && m.busqueda.is_none()
                && m.entera.is_none()
                && (!m.resultados.is_empty() || m.para_bajar.is_some())
            {
                caja = caja.children(todo_de_una(s, l, i, m).map(|(b, _)| b));
            }
            let Some(id) = m.busqueda else {
                if m.encargo.is_none() && m.consejo.is_none() && !m.resultados.is_empty() {
                    caja = caja.child(vistos(s, l, i, m));
                }
                return caja;
            };
            let vigente = s.busqueda.as_ref().filter(|b| b.id == id);
            let pendientes = vigente.map_or(0, |b| b.pendientes());
            let en_ed2k = vigente.is_some_and(|b| b.ed2k_pendiente());
            // Lo que ya hay se puede usar mientras se sigue buscando.
            caja = caja.children(encontrar::va_a_fondo(s, m).map(|r| a_fondo(l, r)));
            if m.resultados.is_empty() && encontrar::va_a_fondo(s, m).is_some() {
                return caja;
            }
            if m.resultados.is_empty()
                && pendientes > 0
                && let Some(b) =
                    vigente.filter(|b| crate::entera::va_por_obra(b.categoria, &b.texto))
            {
                let ancho = (l.panel - 2.0 * margen(l)).min(LECTURA);
                return caja.gap(20.0).child(entera::esperando(
                    s,
                    l,
                    &b.texto,
                    ancho,
                    Donde::Delante,
                ));
            }
            if m.resultados.is_empty() {
                let texto = sin_resultados(vigente);
                let falta = vigente
                    .filter(|b| b.pendientes() == 0 && !en_ed2k && b.fallidas() < b.preguntadas())
                    .map(|b| b.lo_que_falta())
                    .filter(|f| !f.is_empty());
                return caja
                    .child(dato(l, texto))
                    .children(falta.map(|f| dato(l, f).max_lines(0)));
            }
            let alto = l.fila(48.0);
            caja = caja.child(
                // El relleno de la fila queda fuera: los títulos siguen la línea del texto.
                col()
                    .self_stretch()
                    .mx(-12.0)
                    .children(m.resultados.iter().map(|r| {
                        let abrir = r.clone();
                        let clave = format!("propuesta-{i}-{}", r.clave());
                        fila(s, l, r, alto, ancho_de_fila(l), true)
                            .key(clave.clone())
                            .on_press(move |s: &mut State| s.abrir_ficha_de(&abrir, &clave))
                    })),
            );
            caja = caja.children(leyenda(l, m.resultados.iter()));
            let mut pasos = row().gap(8.0).flex_wrap();
            // Se ha pedido una obra: lo primero es poder bajarla. Si a la primera la han quitado, la que le sigue.
            let mut por_orden = m.resultados.iter().enumerate();
            let que_esta = por_orden.find(|(_, r)| !crate::descarga::ya_no_esta(s, r));
            if let Some((puesto, primera)) = que_esta.filter(|(_, r)| {
                pendientes == 0
                    && r.descargable()
                    && s.descarga_de(r).is_none()
                    && !s.altas.contains_key(&r.clave())
            }) {
                let mejor = primera.clone();
                let nombre = if puesto == 0 {
                    t!("Descargar la primera")
                } else {
                    t!("Descargar la siguiente")
                };
                let boton = Button::new(nombre).icon(&icons::DESCARGA);
                // Con una ficha al lado, el lleno es el de ella.
                let boton = if s.ficha().is_none() {
                    boton.skin(principal(&l.k, &l.tk))
                } else {
                    boton
                };
                pasos = pasos.child(
                    boton
                        .on_press(move |s: &mut State| runtime::descargar(s, &mejor))
                        .build(&l.k)
                        .key(format!("descargar-primera-{i}")),
                );
            }
            if s.hay_mejores(i) {
                pasos = pasos.child(
                    Button::new(t!("Hay mejores: verlos"))
                        .on_press(move |s: &mut State| s.ver_mejores(i))
                        .build(&l.k)
                        .key(format!("ver-mejores-{i}")),
                );
            }
            if vigente.is_some() && s.resultados.len() > m.resultados.len() {
                pasos = pasos.child(
                    Button::new(crate::idioma::dicho(tf!("Ver los {}", s.resultados.len())))
                        .on_press(|s: &mut State| s.pantalla = Pantalla::Buscar)
                        .build(&l.k)
                        .key(format!("ver-todos-{i}")),
                );
            }
            caja = caja.child(pasos);
            caja
        }
    }
}

/// Por dónde va una búsqueda a fondo, con parar a mano.
pub(super) fn a_fondo(l: &Lienzo, r: &Rondas) -> El {
    row()
        .key("a-fondo")
        // Se dice una vez que se está en ello: leer en voz alta cada pregunta cansaría.
        .role("status")
        .label(t!("Busco más a fondo"))
        .w_full()
        .gap(8.0)
        .items_center()
        .child(super::olita(l))
        .child(dato(l, r.frase()).truncate().min_w(0.0).shrink())
        .child(
            Button::new(t!("Parar"))
                .variant(ButtonVariant::Ghost)
                .on_press(crate::rondas::parar)
                .build(&l.k)
                .label(t!("Dejar de buscar más a fondo"))
                .key("parar-a-fondo"),
        )
}

/// Abrir, ver o leer lo que ya se tiene, y enseñarlo en el Finder. Con varias, las primeras.
fn para_usarlas(s: &State, l: &Lienzo, i: usize, suyas: &[Fila], lleno: bool) -> El {
    /// Con más, están en Descargas.
    const CABEN: usize = 3;
    let mut fila = row().gap(8.0).flex_wrap();
    for (n, f) in suyas.iter().take(CABEN).enumerate() {
        let opciones = descarga::opciones(s, f);
        let usa = descarga::como_se_usa(s, f, &opciones);
        let sirve = [usa, Some(descarga::Que::Finder)];
        for que in sirve.into_iter().flatten() {
            let Some(o) = descarga::ofrece(&opciones, que).filter(|o| o.no.is_none()) else {
                continue;
            };
            let nombre = if suyas.len() == 1 {
                o.nombre.clone()
            } else {
                format!("{}: {}", o.nombre, crate::candado::titulo(s, f))
            };
            let boton = Button::new(crate::idioma::dicho(nombre));
            // El lleno es uno: usar la primera.
            let boton = if lleno && n == 0 && Some(que) == usa && s.ficha().is_none() {
                boton.skin(principal(&l.k, &l.tk))
            } else {
                boton
            };
            let id = f.id.clone();
            fila = fila.child(
                boton
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        crate::entregar::hacer(s, &id, que, tx);
                    })
                    .build(&l.k)
                    .key(format!("usar-{i}-{n}-{que:?}")),
            );
        }
    }
    fila
}

/// Descargar de una vez todo lo que enseña un mensaje, o quitar lo que ya ha puesto en marcha. Dice también si es el botón
/// lleno.
fn todo_de_una(s: &State, l: &Lienzo, i: usize, m: &Mensaje) -> Option<(El, bool)> {
    let ultima = i + 1 == s.mensajes.len();
    let deshacer = |que: &'static str| {
        Button::new(t!("Deshacer"))
            .icon(&icons::DESHACER)
            .on_press(move |s: &mut State| hallado::deshacer(s, i))
            .build(&l.k)
            .label(que)
            .key(format!("deshacer-descargas-{i}"))
    };
    match &m.para_bajar {
        Some(ParaBajar::Bajadas(claves)) => {
            // Lo que ya ha llegado se abre desde aquí; mientras llega, se puede deshacer.
            let ids = claves.iter().filter_map(|c| s.bajados.get(c));
            let hechas: Vec<Fila> = ids
                .filter_map(|id| s.fila_por_id(id))
                .filter(Fila::terminada)
                .collect();
            let fila = if hechas.is_empty() {
                row().child(deshacer(t!("Deshacer: quitar lo que se está descargando")))
            } else {
                para_usarlas(s, l, i, &hechas, ultima)
            };
            return Some((fila, ultima && !hechas.is_empty()));
        }
        Some(ParaBajar::Suyas(ids)) => {
            let suyas: Vec<Fila> = ids.iter().filter_map(|id| s.fila_por_id(id)).collect();
            return (!suyas.is_empty()).then(|| (para_usarlas(s, l, i, &suyas, ultima), ultima));
        }
        Some(ParaBajar::Borradas(..)) => {
            return Some((
                row().child(deshacer(t!("Deshacer: sacarlo de la Papelera"))),
                false,
            ));
        }
        Some(que @ (ParaBajar::PideBorrar(_) | ParaBajar::PideVaciar(_))) => {
            let se_borra = |id: &String| {
                s.fila_por_id(id)
                    .is_some_and(|f| crate::entregar::borra_al_quitar(&f))
            };
            let verbo = match que {
                ParaBajar::PideVaciar(_) => t!("Borrar para siempre"),
                // Lo de eD2k a medias no pasa por la Papelera.
                ParaBajar::PideBorrar(ids) if !ids.is_empty() && ids.iter().all(se_borra) => {
                    t!("Quitar y borrar")
                }
                _ => t!("A la Papelera"),
            };
            let si = Button::new(verbo)
                .icon(&icons::PAPELERA)
                .on_press(move |s: &mut State| crate::turno::aceptar(s, i))
                .build(&l.k)
                .key(format!("si-{i}"));
            let no = Button::new(t!("Dejarlo"; "no borrarlo"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| crate::turno::dejarlo(s, i))
                .build(&l.k)
                .key(format!("no-{i}"));
            return Some((row().gap(8.0).flex_wrap().child(si).child(no), false));
        }
        None | Some(ParaBajar::Ofrece) => {}
    }
    let suyos = hallado::del_boton(s, m);
    if suyos.is_empty() {
        return None;
    }
    let lleno = i + 1 == s.mensajes.len() && s.ficha().is_none();
    let boton = Button::new(crate::idioma::dicho(hallado::rotulo(s, m, &suyos)));
    let boton = boton.icon(&icons::DESCARGA);
    let boton = if lleno {
        boton.skin(principal(&l.k, &l.tk))
    } else {
        boton
    };
    let boton = boton
        .on_press(move |s: &mut State| hallado::pulsado(s, i))
        .build(&l.k)
        .key(format!("descargar-todo-{i}"));
    Some((row().child(boton), lleno))
}

/// Lo que se ha dado por bueno, con su botón, y lo demás plegado debajo.
fn veredicto(s: &State, l: &Lienzo, i: usize, m: &Mensaje, v: &Veredicto, caja: El) -> El {
    let ultima = i + 1 == s.mensajes.len();
    let vigente = s.busqueda.as_ref().filter(|b| m.busqueda == Some(b.id));
    let ancho = (l.panel - 2.0 * margen(l)).min(LECTURA);
    let mut caja = caja;
    // Su botón de descargar es el de su tarjeta; aquí solo va el de volver atrás.
    if matches!(m.para_bajar, Some(ParaBajar::Bajadas(_))) {
        caja = caja.children(todo_de_una(s, l, i, m).map(|(b, _)| b));
    }
    let se_sigue = ultima
        && vigente.is_some()
        && crate::rondas::puede(s)
        && !matches!(v.dictamen, Dictamen::Duda { .. });
    let mas = se_sigue.then(|| {
        Button::new(t!("Buscar más a fondo"))
            .icon(&icons::LUPA)
            .on_press(encontrar::mas_a_fondo)
            .build(&l.k)
            .key(format!("mas-a-fondo-{i}"))
    });
    let todos = (vigente.is_some() && s.resultados.len() > m.resultados.len()).then(|| {
        Button::new(crate::idioma::dicho(tf!("Ver los {}", s.resultados.len())))
            .on_press(|s: &mut State| s.pantalla = Pantalla::Buscar)
            .build(&l.k)
            .key(format!("ver-todos-{i}"))
    });
    let otras = match v.dictamen {
        Dictamen::NoEsta { .. } => 0,
        _ => m.resultados.len().saturating_sub(1),
    };
    let abiertas = v.otras && otras > 0;
    let mut plegado = None;
    if matches!(v.dictamen, Dictamen::NoEsta { .. }) && !m.resultados.is_empty() {
        // No es lo pedido: se enseña aparte, sin darlo por bueno.
        caja = caja
            .child(dato(l, t!("Se parecen")))
            .child(vistos(s, l, i, m));
        caja = caja.child(row().gap(8.0).flex_wrap().children(mas).children(todos));
    } else if let Some(r) = m.resultados.first() {
        let ella = elegida::elegida(s, l, i, r, v, (ancho, mas)).py(6.0);
        caja = caja.child(s.recogida.fija(ella));
        plegado = todos;
    } else if mas.is_some() || todos.is_some() {
        caja = caja.child(row().gap(8.0).flex_wrap().children(mas).children(todos));
    }
    let entera = (m.entera.is_some() && !v.desplegado).then(|| {
        Button::new(t!("Ver todo lo que hay de ella"))
            .variant(ButtonVariant::Ghost)
            .icon(&icons::LISTA)
            .on_press(move |s: &mut State| encontrar::desplegar(s, i))
            .build(&l.k)
            .key(format!("ver-la-obra-{i}"))
    });
    // Si no está, enterarse cuando salga.
    let falta = !matches!(v.dictamen, Dictamen::Es { .. } | Dictamen::Duda { .. });
    let aviso = (ultima && vigente.is_some() && falta)
        .then(|| super::resultados::seguir_esto(s, l))
        .flatten();
    if otras > 0 || entera.is_some() || aviso.is_some() {
        // Sin fondo, su dibujo sigue el margen de lo que tienen encima.
        caja = caja.child(
            row()
                .ml(-12.0)
                .flex_wrap()
                .children((otras > 0).then(|| elegida::las_otras(l, i, otras, abiertas)))
                .children(entera)
                .children(aviso),
        );
    }
    if abiertas {
        let filas = elegida::filas(s, l, i, m, ancho_de_fila(l));
        caja = caja.child(s.recogida.fija(filas));
    }
    if abiertas || otras == 0 {
        caja = caja.children(plegado.map(|b| row().child(b)));
    }
    if let Some(obra) = m.entera.as_ref().filter(|_| v.desplegado) {
        let donde = if ultima { Donde::Delante } else { Donde::Atras };
        caja = caja.child(entera::obra(s, l, obra, ancho, donde).pt(12.0));
    }
    caja
}

/// Lo que se dice mientras una búsqueda no ha dado nada, o cuando ya no lo va a dar.
pub(crate) fn sin_resultados(vigente: Option<&Busqueda>) -> &'static str {
    match vigente {
        Some(b) if b.pendientes() > 0 || b.ed2k_pendiente() => t!("Preguntando a las fuentes"),
        Some(b) if b.preguntadas() == 0 => t!("Ninguna de tus fuentes tiene de esto"),
        Some(b) if b.fallidas() == b.preguntadas() => t!("No se pudo consultar ninguna fuente"),
        Some(b) if b.filtros.resumen().is_empty() => t!("No he encontrado nada que se llame así"),
        _ => t!("No he encontrado nada con esas condiciones"),
    }
}

/// La lista de siempre, a un clic.
fn en_buscar(s: &State, l: &Lienzo, i: usize) -> El {
    // Sin fondo, su dibujo sigue el margen de lo que tiene encima.
    row().ml(-12.0).child(
        Button::new(t!("Ver la lista entera"))
            .icon(&icons::LISTA)
            .trailing(cuenta(l, s.resultados.len()))
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| {
                runtime::preferir(s, |p| p.por_obra = false);
                s.pantalla = Pantalla::Buscar;
            })
            .build(&l.k)
            .key(format!("ver-todos-{i}")),
    )
}

/// Con cuál de las que ya se tienen se sigue, si hay varias, y buscar otra.
fn lo_que_hay(s: &State, l: &Lienzo, i: usize, en_lista: &EnLista) -> El {
    let cuales = en_lista
        .cuales
        .iter()
        .enumerate()
        .map(|(cual, (id, nombre))| {
            let fila = s.fila_por_id(id);
            let mut titulo = s.titulo_de(id, nombre);
            // Dos copias de la misma obra solo se distinguen por cómo vienen.
            if let Some(como) = fila.map(|f| f.como_viene()).filter(|c| !c.is_empty()) {
                titulo = format!("{titulo} · {}", como.join(" · "));
            }
            Button::new(crate::idioma::dicho(titulo))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    runtime::elegir_de_la_lista(s, i, cual, tx);
                })
                .build(&l.k)
                .key(format!("de-la-lista-{i}-{cual}"))
        });
    // «Ponla en la tele» no nombra nada que buscar.
    let otra = (!en_lista.busqueda.query.is_empty()).then(|| {
        Button::new(t!("Buscar otra"))
            .variant(ButtonVariant::Ghost)
            .icon(&icons::LUPA)
            .on_press(move |s: &mut State| runtime::buscar_otra_que_no_tengo(s, i))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "Buscar otra: {}",
                en_lista.busqueda.query
            )))
            .key(format!("buscar-otra-{i}"))
            // Su relleno no se ve: sin nada delante, empieza donde el texto de encima.
            .ml(if en_lista.cuales.is_empty() {
                -14.0
            } else {
                0.0
            })
    });
    row().gap(8.0).flex_wrap().children(cuales).children(otra)
}

/// Lo que hará el botón que acepta.
pub(crate) fn verbo(accion: &Accion) -> &'static str {
    let limite = |bajada: &Option<u32>, subida: &Option<u32>| {
        if bajada.is_none() && subida.is_none() {
            t!("Quitar el límite")
        } else {
            t!("Poner el límite")
        }
    };
    match accion {
        Accion::AbrirPuertos => t!("Abrir los puertos"),
        Accion::ExplicarPuertos => t!("Ver por qué"),
        Accion::Compartir => t!("Elegir qué compartir"),
        Accion::AbrirEnlace => t!("Ver qué hay"),
        Accion::TraerTorrents => t!("Buscar torrents"),
        Accion::Pausar(_) => t!("Pausar"),
        Accion::Seguir(_) => t!("Continuar"),
        Accion::Limitar { bajada, subida } => limite(bajada, subida),
        Accion::SeguirSerie(_) => t!("Seguir la serie"),
        Accion::Descarga(_, que) => match que {
            EnDescarga::DejarDeCompartir => t!("Dejar de compartir"),
            EnDescarga::Limitar { bajada, subida } => limite(bajada, subida),
            EnDescarga::Comprobar => t!("Comprobar"),
            EnDescarga::Mover => t!("Elegir carpeta"),
            EnDescarga::Ver => t!("Ver"; "un vídeo"),
            EnDescarga::EnviarATele => t!("Ver en la tele"),
            EnDescarga::OtroEnlace => t!("Cambiar el enlace"),
        },
    }
}

/// En qué está lo que se ha aceptado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Aceptada {
    /// Se está hablando con el router.
    Hablando,
    /// Se hace en el acto.
    Hecha,
    /// Lo que solo mira se abre solo: nadie lo ha aceptado.
    Abierta,
    /// Tarda, y aún no se sabe cómo acaba.
    Sigue,
}

impl Aceptada {
    pub(crate) fn de(s: &State, accion: &Accion) -> Self {
        match accion {
            Accion::AbrirPuertos if s.comprobando_puertos => Self::Hablando,
            Accion::Limitar { .. }
            | Accion::SeguirSerie(_)
            | Accion::Descarga(_, EnDescarga::DejarDeCompartir) => Self::Hecha,
            accion if runtime::solo_mira(accion) => Self::Abierta,
            _ => Self::Sigue,
        }
    }

    pub(crate) fn palabras(self) -> &'static str {
        match self {
            Self::Hablando => t!("Hablando con el router"),
            Self::Hecha => t!("Hecho"),
            Self::Abierta => t!("Abierto"),
            Self::Sigue => t!("Aceptado"),
        }
    }
}

/// Lo que el asistente propone hacer, para que la persona lo acepte o no.
fn tarjeta(s: &State, l: &Lienzo, i: usize, p: &Propuesta) -> El {
    let (icono, que) = descripcion(s, p);
    // Con varias propuestas a la vista, el nombre dice a cuál responde cada botón.
    let se_escucha = p.sobre.as_ref().is_some_and(|(id, _)| s.se_escucha(id));
    let verbo = match &p.accion {
        Accion::Descarga(_, EnDescarga::Ver) if se_escucha => t!("Escuchar"),
        accion => verbo(accion),
    };
    // De varias sin contestar, la llena es la última.
    let espera = |m: &Mensaje| {
        let propuesta = m.propuesta.as_ref();
        propuesta.is_some_and(|p| p.estado == EstadoPropuesta::Pendiente)
    };
    let hay_otra = (i + 1..s.mensajes.len()).any(|j| s.mensajes.get(j).is_some_and(espera));
    let aceptarla = if hay_otra {
        Button::new(crate::idioma::dicho(verbo))
    } else {
        Button::new(crate::idioma::dicho(verbo)).skin(principal(&l.k, &l.tk))
    };
    let (rechazar, aceptar) = (tf!("No: {que}"), format!("{verbo}: {que}"));
    let mut fila = row()
        .key(format!("propuesta-accion-{i}"))
        .w_full()
        .pl(18.0)
        .pr(12.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .flex_wrap()
        .radius(l.tk.r_card)
        .fill(l.tk.fill[0])
        .border(1.0, l.tk.line[0])
        .child(icon(icono, 20.0).color(l.tk.accent))
        .child(
            text(que)
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0])
                .wrap()
                .min_w(160.0)
                // Al lado, el hueco es para él; si los botones bajan de línea, se quedan a la derecha.
                .grow(1_000.0),
        );
    fila = match p.estado {
        EstadoPropuesta::Pendiente => fila.child(
            row()
                .gap(6.0)
                .grow(1.0)
                .justify_end()
                .child(
                    Button::new(t!("No"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            runtime::responder(s, i, false, tx);
                        })
                        .build(&l.k)
                        .label(crate::idioma::dicho(rechazar))
                        .key(format!("descartar-{i}")),
                )
                .child(
                    aceptarla
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            runtime::responder(s, i, true, tx);
                        })
                        .build(&l.k)
                        .label(crate::idioma::dicho(aceptar))
                        .key(format!("aceptar-{i}")),
                ),
        ),
        // Lo que tarda no se da por hecho: su resultado llega después, en la conversación.
        EstadoPropuesta::Aceptada => {
            let como = Aceptada::de(s, &p.accion);
            match como {
                Aceptada::Hablando => fila.child(
                    row()
                        .gap(8.0)
                        .items_center()
                        .child(olita(l))
                        .child(dato(l, como.palabras())),
                ),
                Aceptada::Hecha => fila.child(estado(l, &icons::HECHO, como.palabras(), l.tk.ok)),
                Aceptada::Abierta | Aceptada::Sigue => fila.child(dato(l, como.palabras())),
            }
        }
        EstadoPropuesta::Fallida => {
            fila.child(estado(l, &icons::ALERTA, t!("No se pudo"), l.tk.warn))
        }
        EstadoPropuesta::Descartada => fila.child(dato(l, t!("Descartado"))),
    };
    fila
}

/// Lo que propone, en una frase.
pub fn propuesta_escrita(s: &State, p: &Propuesta) -> String {
    descripcion(s, p).1
}

/// Lo que propuso en otra sesión: qué era y en qué quedó, sin nada que pulsar.
fn pasado(l: &Lienzo, i: usize, p: &Pasado) -> El {
    let (icono, color) = match p.quedo {
        Quedo::Aceptado => (&icons::HECHO, l.tk.ok),
        Quedo::Fallido => (&icons::ALERTA, l.tk.warn),
        Quedo::Descartado | Quedo::SinContestar => (&icons::RELOJ, l.tk.tinta[2]),
    };
    col()
        .key(format!("pasado-{i}"))
        .w_full()
        .px(18.0)
        .py(12.0)
        .gap(6.0)
        .radius(18.0)
        .border(1.0, l.tk.line[0])
        .children(p.que.iter().map(|que| {
            text(que.clone())
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[1])
                .wrap_anywhere()
        }))
        .child(estado(l, icono, p.quedo.palabras(), color))
}

/// Los resultados que se enseñaron en otra sesión, con buscar otra vez a mano: de entonces a ahora habrá
/// cambiado quién los comparte.
fn vistos(s: &State, l: &Lienzo, i: usize, m: &Mensaje) -> El {
    let mut caja = sus_filas(s, l, i, m);
    if let Some(consulta) = m.consulta.clone() {
        caja = caja.child(
            row().child(
                Button::new(t!("Buscar otra vez"))
                    .icon(&icons::LUPA)
                    .on_press({
                        let consulta = consulta.clone();
                        move |s: &mut State| runtime::buscar_otra(s, &consulta)
                    })
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!("Buscar otra vez: {consulta}")))
                    .key(format!("otra-vez-{i}")),
            ),
        );
    }
    caja
}

/// Las filas de lo que enseña un mensaje, con lo que quieren decir sus señas.
fn sus_filas(s: &State, l: &Lienzo, i: usize, m: &Mensaje) -> El {
    let alto = l.fila(48.0);
    col()
        .w_full()
        .gap(10.0)
        .child(
            col()
                .self_stretch()
                .mx(-12.0)
                .children(m.resultados.iter().map(|r| {
                    let abrir = r.clone();
                    fila(s, l, r, alto, ancho_de_fila(l), true)
                        .key(format!("visto-{i}-{}", r.clave()))
                        .on_press(move |s: &mut State| {
                            s.abrir_ficha(&abrir);
                        })
                })),
        )
        .children(leyenda(l, m.resultados.iter()))
}

/// Lo que ha salido solo se parece a lo que se pidió: va aparte, con su rótulo, y sin un botón que lo descargue por ello. Lo que se
/// ofrece es enterarse cuando salga.
fn se_parecen(s: &State, l: &Lienzo, i: usize, m: &Mensaje, caja: El) -> El {
    let vigente = s.busqueda.as_ref().filter(|b| m.busqueda == Some(b.id));
    let mas = (vigente.is_some() && crate::rondas::puede(s)).then(|| {
        Button::new(t!("Buscar más a fondo"))
            .icon(&icons::LUPA)
            .on_press(encontrar::mas_a_fondo)
            .build(&l.k)
            .key(format!("mas-a-fondo-{i}"))
    });
    let todos = (vigente.is_some() && s.resultados.len() > m.resultados.len()).then(|| {
        Button::new(crate::idioma::dicho(tf!("Ver los {}", s.resultados.len())))
            .on_press(|s: &mut State| s.pantalla = Pantalla::Buscar)
            .build(&l.k)
            .key(format!("ver-todos-{i}"))
    });
    let aviso = vigente.and_then(|_| super::resultados::seguir_esto(s, l));
    let filas = match vigente {
        Some(_) => sus_filas(s, l, i, m),
        None => vistos(s, l, i, m),
    };
    caja.children(encontrar::va_a_fondo(s, m).map(|r| a_fondo(l, r)))
        .child(
            col()
                .w_full()
                .gap(6.0)
                .child(dato(l, t!("Se parecen")))
                .child(filas),
        )
        .child(
            row()
                .gap(8.0)
                .flex_wrap()
                .children(mas)
                .children(todos)
                .children(aviso),
        )
}

fn descripcion(s: &State, p: &Propuesta) -> (&'static rune::Icon, String) {
    let nombre = |todas: &str| {
        p.sobre.as_ref().map_or_else(
            || todas.to_owned(),
            |(id, n)| tf!("«{}»", s.titulo_dicho(id, n)),
        )
    };
    let se_escucha = p.sobre.as_ref().is_some_and(|(id, _)| s.se_escucha(id));
    let limite = |n: Option<u32>| {
        n.map_or_else(
            || t!("sin límite").to_owned(),
            |kib| formato::tope(u64::from(kib) * 1024),
        )
    };
    let propio = |n: u32| formato::tope(u64::from(n) * 1024);
    match &p.accion {
        Accion::AbrirPuertos => (
            &icons::RED,
            t!("Abrir en el router los puertos de Undaload y comprobar la conexión").to_owned(),
        ),
        Accion::ExplicarPuertos => (
            &icons::RED,
            t!("Ver por qué no llegan conexiones y cómo abrir los puertos").to_owned(),
        ),
        Accion::Compartir => (
            &icons::CARPETA,
            t!("Elegir un archivo o una carpeta y compartirlo con otras personas").to_owned(),
        ),
        Accion::AbrirEnlace => (
            &icons::MAS,
            p.sobre.as_ref().map_or_else(
                || t!("Abrir el cuadro para pegar un enlace").to_owned(),
                |(_, n)| {
                    tf!(
                        "Ver qué hay en «{}» y elegir cómo descargarlo",
                        crate::obra::titulo(n)
                    )
                },
            ),
        ),
        Accion::TraerTorrents => (
            &icons::DESCARGA,
            t!("Ver qué hay en aMule, eMule, qBittorrent, Transmission, Deluge, µTorrent y BitTorrent para traerlo")
                .to_owned(),
        ),
        Accion::Descarga(_, que) => {
            let cual = nombre(t!("esa descarga"));
            match que {
                EnDescarga::DejarDeCompartir => (
                    &icons::PAUSAR,
                    tf!("Dejar de compartir {cual}, sin borrar nada"),
                ),
                EnDescarga::Limitar {
                    bajada: None,
                    subida: None,
                } => (&icons::AJUSTES, tf!("Quitar los límites de {cual}")),
                EnDescarga::Limitar { bajada, subida } => {
                    let mut partes = Vec::new();
                    partes.extend(bajada.map(|n| tf!("descarga {}", propio(n))));
                    partes.extend(subida.map(|n| tf!("subida {}", propio(n))));
                    (
                        &icons::AJUSTES,
                        tf!("Limitar {cual}: {}", partes.join(t!(" y "))),
                    )
                }
                EnDescarga::Comprobar => {
                    (&icons::SALUD, tf!("Comprobar que {cual} está completo"))
                }
                EnDescarga::Mover => (
                    &icons::MOVER,
                    tf!("Elegir otra carpeta y mover allí {cual}"),
                ),
                EnDescarga::OtroEnlace => (
                    &icons::DESCARGA,
                    match p
                        .enlace
                        .as_deref()
                        .and_then(undaload_sources::enlaces_de_pagina::servidor)
                    {
                        Some(servidor) => tf!(
                            "Seguir {cual} con tu enlace de {servidor}, si es el mismo archivo"
                        ),
                        None => tf!("Abrir el cuadro para pegar otro enlace de {cual}"),
                    },
                ),
                EnDescarga::Ver if se_escucha => (&icons::SEGUIR, tf!("Escuchar {cual}")),
                EnDescarga::Ver => (&icons::SEGUIR, tf!("Ver {cual}")),
                EnDescarga::EnviarATele => (&icons::TELE, tf!("Ver {cual} en la tele")),
            }
        }
        Accion::Pausar(_) => (
            &icons::PAUSAR,
            tf!("Pausar {}", nombre(t!("todas las descargas"))),
        ),
        Accion::Seguir(_) => (
            &icons::SEGUIR,
            tf!("Continuar {}", nombre(t!("todas las descargas"))),
        ),
        Accion::Limitar { bajada, subida } => (
            &icons::AJUSTES,
            tf!("Descarga {} y subida {}", limite(*bajada), limite(*subida)),
        ),
        Accion::SeguirSerie(serie) => (
            &icons::CAMPANA,
            tf!("Avisar de los episodios nuevos de «{serie}»"),
        ),
    }
}

/// Lo que la app cuenta sin que se lo pidan: una tarjeta que se atiende o se descarta.
fn aviso(s: &State, l: &Lienzo) -> Option<El> {
    let aviso = avisos::actual(s)?;
    let l = &l.en_vidrio();
    let (icono, texto, accion) = contar(&aviso);
    // Lo que va mal, en ámbar; lo demás son noticias.
    let color = match aviso {
        ProactiveHint::PocoDisco { .. } | ProactiveHint::SinNadie(_) => l.tk.warn,
        ProactiveHint::SinEntrada
        | ProactiveHint::Terminada { .. }
        | ProactiveHint::Novedad { .. } => l.tk.accent,
    };
    let (hacer, descartar) = (aviso.clone(), aviso.clone());
    Some(
        cristal(
            l,
            row()
                .w_full()
                .max_w(LECTURA)
                .pl(18.0)
                .pr(8.0)
                .py(10.0)
                .gap(12.0)
                .items_center(),
        )
        .key(format!("aviso-{}", aviso.clave()))
        .role("status")
        .child(icon(icono, 20.0).color(color))
        // En estrecho el botón baja de línea y la cruz se queda arriba, a la derecha.
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(10.0)
                .items_center()
                .flex_wrap()
                .child(
                    text(texto)
                        .font(l.k.ty.ui)
                        .color(l.tk.tinta[0])
                        .wrap()
                        .min_w(180.0)
                        .grow(1.0),
                )
                .child(
                    Button::new(crate::idioma::dicho(accion))
                        .control_size(rune_kit::ControlSize::Small)
                        .on_press(move |s: &mut State| avisos::atender(s, &hacer))
                        .build(&l.k)
                        .key("atender-aviso"),
                ),
        )
        .child(
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::GhostMuted)
                .dice(t!("Descartar el aviso"))
                .on_press(move |s: &mut State| avisos::descartar(s, &descartar))
                .build(&l.k)
                .key("descartar-aviso"),
        ),
    )
}

/// Icono, frase y botón de un aviso.
fn contar(aviso: &ProactiveHint) -> (&'static rune::Icon, String, &'static str) {
    let mas = |otras: usize, una: &str, varias: &str| match otras {
        0 => String::new(),
        1 => tf!(" y {una} más"),
        n => tf!(" y {n} {varias} más"),
    };
    match aviso {
        ProactiveHint::PocoDisco { libre, pendiente } => (
            &icons::ALERTA,
            if pendiente > libre {
                tf!(
                    "No va a caber: quedan {} libres y faltan {} por descargar.",
                    formato::tamano(*libre),
                    formato::tamano(*pendiente)
                )
            } else {
                tf!("Queda poco sitio: {} libres.", formato::tamano(*libre))
            },
            t!("Hacer sitio"),
        ),
        ProactiveHint::SinNadie(a) => (
            &icons::ALERTA,
            tf!(
                "«{}» no lo está compartiendo nadie ahora. Hay otra copia que comparten {} personas{}.",
                a.nombre,
                a.comparten,
                a.tamano
                    .map_or_else(String::new, |n| format!(" ({})", formato::tamano(n)))
            ),
            t!("Descargar la otra"),
        ),
        ProactiveHint::SinEntrada => (
            &icons::RED,
            t!("Otras personas no pueden conectar contigo, y puedes ir más lento. Tiene arreglo.")
                .to_owned(),
            t!("Ver cómo arreglarlo"),
        ),
        ProactiveHint::Terminada { nombre, otras, .. } => (
            &icons::HECHO,
            tf!(
                "Ha terminado «{nombre}»{}.",
                mas(*otras, t!("otra descarga"), t!("descargas"))
            ),
            t!("Verlo"),
        ),
        ProactiveHint::Novedad { titulo, otras, .. } => (
            &icons::CAMPANA,
            tf!(
                "Ha salido «{titulo}»{}.",
                mas(*otras, t!("una novedad"), t!("novedades"))
            ),
            t!("Descargarlo"),
        ),
    }
}

/// Se lo ha dejado todo encargado: se ve siempre, encima de lo que se escribe, y se quita de un toque.
fn encargado(s: &State, l: &Lienzo) -> Option<El> {
    let hasta = crate::agente::encargarse::puesto(s)?;
    Some(
        row()
            .key("encargado")
            .role("status")
            .w_full()
            .pl(12.0)
            .gap(8.0)
            .items_center()
            .child(icon(&icons::ASISTENTE, 14.0).color(l.tk.accent))
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(8.0)
                    .items_baseline()
                    .flex_wrap()
                    .child(
                        text(
                            crate::agente::encargarse::que_lo_frena(s).unwrap_or_else(|| {
                                t!("Me encargo de todo sin preguntarte").to_owned()
                            }),
                        )
                        .font(l.k.ty.text_small)
                        .color(l.tk.tinta[1])
                        // Si no cabe, baja de línea; no pisa el botón.
                        .max_w_full()
                        .min_w(0.0)
                        .wrap()
                        .key("me-encargo"),
                    )
                    .child(dato(l, hasta)),
            )
            .child(
                Button::new(t!("Quitar"))
                    .variant(rune_kit::ButtonVariant::Ghost)
                    .control_size(rune_kit::ControlSize::Small)
                    .on_press(crate::agente::encargarse::quitar)
                    .build(&l.k)
                    .label(t!("Que Undine vuelva a preguntarme"))
                    .key("quitar-encargado"),
            ),
    )
}

/// Lo escrito mientras trabaja, que se manda cuando acabe. Cada cosa se quita por separado.
fn para_luego<'a>(s: &'a State, l: &'a Lienzo) -> impl Iterator<Item = El> + 'a {
    /// Con más se taparía la conversación.
    const CABEN: usize = 3;
    let esperan = crate::agente::luego::esperando(s);
    let mas = esperan.len().saturating_sub(CABEN);
    let mas = (mas > 0).then(|| {
        text(tf!("y {} más", mas))
            .key("luego-mas")
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[1])
            .pl(12.0)
    });
    let suyas = esperan.iter().take(CABEN).enumerate();
    let suyas = suyas.map(move |(i, espera)| {
        let texto = &espera.texto;
        row()
            .key(format!("luego-{i}"))
            .role("status")
            .w_full()
            .pl(12.0)
            .gap(8.0)
            .items_center()
            .child(
                text(t!("Luego"))
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1]),
            )
            .child(
                text(texto.clone())
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[2])
                    .truncate()
                    .min_w(0.0)
                    .grow(1.0),
            )
            .child(
                Button::new(t!("Quitar"))
                    .variant(rune_kit::ButtonVariant::Ghost)
                    .control_size(rune_kit::ControlSize::Small)
                    .on_press(move |s: &mut State| crate::agente::luego::quitar(s, i))
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!("Quitar «{}»", texto)))
                    .key(format!("quitar-luego-{i}")),
            )
    });
    suyas.chain(mas)
}

fn redactor(s: &State, l: &Lienzo) -> El {
    let columna = en_su_columna(s, l, col().key("redactor"))
        .w_full()
        .pt(8.0)
        .pb(22.0)
        .gap(8.0)
        .items_center()
        .children(lo_del_modelo(s, l).or_else(|| aviso(s, l)));
    let l = &l.en_vidrio();
    if !crate::calidad::se_puede_escribir(s) {
        let (titular, explicacion, accion) = anuncio(s);
        let mut aviso = cristal(l, col().w_full().max_w(LECTURA).padding(20.0).gap(6.0))
            .key("caja-modelo")
            .child(text(titular).font(l.k.ty.ui_medium).color(l.tk.tinta[0]))
            .child(
                text(explicacion)
                    .font(l.k.ty.text_small)
                    .color(l.tk.tinta[1])
                    .wrap(),
            );
        if let Some(accion) = accion {
            aviso = aviso.child(
                row()
                    .pt(4.0)
                    .gap(10.0)
                    .flex_wrap()
                    .child(boton(l, accion))
                    .children(otras_salidas(s, l)),
            );
        }
        return columna.child(aviso);
    }
    let trabaja = crate::agente::en_marcha(s);
    let vacio = s.borrador.text.trim().is_empty();
    // Mientras trabaja solo hace falta con algo escrito.
    let se_envia = trabaja.is_none() || !vacio;
    let fila = row()
        .key("lo-que-se-escribe")
        .w_full()
        .gap(10.0)
        .items_end()
        .child(
            // Con una línea mide lo de siempre; con más, crece hasta seis y luego se desplaza por dentro.
            TextArea::new(&s.borrador)
                .auto_grow(1, 6)
                .label(t!("Mensaje para Undine"))
                .placeholder(super::piezas::ayuda(if crate::agente::espera_permiso(s) {
                    t!("Contesta arriba o dime otra cosa")
                } else if trabaja.is_some() || crate::directo::trabaja(s) {
                    t!("Me puedes escribir mientras tanto")
                } else if crate::agente::espera_respuesta(s).is_some() {
                    t!("Contesta aquí o pulsa una respuesta")
                } else if l.compacto {
                    t!("Pídeme algo…")
                } else {
                    t!("Pídeme algo: buscar, instalar, convertir…")
                }))
                .plain()
                .width(None)
                .on_edit(|s: &mut State| &mut s.borrador)
                .on_submit(crate::con_un_si::enviar)
                .on_key_preview(|s: &mut State, ev, _| match ev.key {
                    _ if ev.mods != rune::Mods::default() => false,
                    rune::Key::Up => crate::chat::lo_dicho(s, true),
                    rune::Key::Down => crate::chat::lo_dicho(s, false),
                    // Aquí es donde suele estar el teclado: la tecla no llegaría a la pantalla. Con una ficha
                    // abierta al lado, primero se cierra ella.
                    rune::Key::Escape => s.ficha().is_none() && crate::agente::parar_lo_que_hace(s),
                    _ => false,
                })
                .build(&l.k)
                // Con su aire de serie, una sola línea mediría más que los botones y el cuadro engordaría.
                .py(4.0)
                .min_h(0.0)
                // Los botones miden más que una línea: así se queda a su altura, y con varias ellos van abajo.
                .self_center()
                .key("borrador")
                .grow(1.0)
                .min_w(0.0),
        )
        .children(se_envia.then(|| {
            let enviar = IconButton::new(&icons::ENVIAR)
                .skin(principal(&l.k, &l.tk))
                .control_size(rune_kit::ControlSize::Large)
                .dice(t!("Enviar"))
                .disabled(vacio)
                .on_press(crate::con_un_si::enviar)
                .build(&l.k)
                .key("enviar");
            // Con algo escrito se puede mandar, que ya para lo de antes. Parar va al lado, con su sitio guardado hasta que sale.
            if s.pensando && vacio {
                parar_de_pensar(s, l, enviar)
            } else {
                enviar
            }
        }))
        .children((s.pensando && !vacio).then(|| parar_de_pensar(s, l, el())))
        // Mientras trabaja, aquí se para: el cuadro está siempre a la vista y la tarjeta puede no estarlo.
        .children(trabaja.map(|id| {
            boton_de_parar(l, move |s: &mut State| crate::agente::parar(s, id))
                .key("parar-al-asistente")
        }));
    columna.child(
        cristal(
            l,
            col()
                .w_full()
                .max_w(LECTURA)
                // El campo ya trae lo suyo por dentro.
                .pl(8.0)
                .pr(10.0)
                .py(10.0)
                .gap(4.0),
        )
        .key("caja-redactor")
        .children(encargado(s, l))
        .children(para_luego(s, l))
        .child(fila),
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Con seis títulos, si se quedara pegada al final, el mejor quedaría fuera de la vista.
    #[test]
    fn lo_que_se_aconseja_se_lee_desde_el_principio() {
        let mut s = State::default();
        let escena = crate::escenas::ESCENAS
            .iter()
            .find(|(n, _)| *n == "asistente-consejo");
        escena.expect("está").1(&mut s);
        assert!(!principio_de_la_ultima(&s).is_empty());
    }
}
