//! Las pantallas. Una página tranquila, el lateral directamente sobre ella y un solo panel con el
//! trabajo; en una ventana estrecha, el lateral pasa a una fila de iconos y todo va en una columna.

mod acerca;
pub(crate) mod agente;
pub mod ajustes;
mod apuntes;
pub(crate) mod asistente;
mod aspecto;
mod ayuda;
pub(crate) mod bandeja;
pub(crate) mod biblioteca;
mod bloques;
pub mod brillos;
mod buscar;
mod calidad;
pub(crate) mod campo;
pub(crate) mod carpetas;
pub(crate) mod casa;
mod celebra;
pub(crate) mod cine;
mod citas;
mod comprimidos;
pub(crate) mod consejo;
mod continuar;
mod conversaciones;
mod copia;
mod cuarentena;
mod cuentas;
mod de_donde_sale;
mod de_windows;
mod delfin;
pub(crate) mod descargas;
mod desinstalar;
mod despedida;
mod detalle;
mod dialogos;
mod elegida;
pub(crate) mod encargo;
pub(crate) mod entera;
mod errores;
mod escrito;
pub(crate) mod escritorio;
mod estreno;
mod explorar;
mod extensiones;
mod familias;
mod filtros;
pub(crate) mod flotante;
mod fuente_nueva;
pub(crate) mod fuentes;
mod fuera;
mod hojear;
mod hoy;
mod imagen;
mod juegos;
pub(crate) mod lectura;
mod llegar;
mod lote;
mod marco;
pub mod marea;
mod mas_webs;
pub(crate) mod menu;
mod momentos;
#[cfg(test)]
mod movimiento;
pub(crate) mod musica;
mod noche;
mod nombrar;
mod nombres;
pub mod ola;
pub mod otra;
mod pagina;
pub mod paleta;
pub(crate) mod paso;
pub(crate) mod piezas;
pub(crate) mod por_dentro;
pub mod portadas;
#[cfg(test)]
mod pruebas;
#[cfg(test)]
pub(crate) use pruebas::se_ve::lo_que_se_ve;
pub(crate) mod que_es;
mod recogida;
mod reglas;
mod reproductor;
mod resultados;
mod seguir;
mod siguiendo;
mod tele;
pub(crate) mod tinta;
pub(crate) mod tira;
pub(crate) mod totales;
pub mod trama;
mod tsunami;
mod turnos;
pub mod undine;
mod vidrio;
mod visor;
pub(crate) mod vistazo;
mod web_escrita;
mod webs;

#[cfg(test)]
pub(crate) use estreno::hay_dibujo;

use std::rc::Rc;

use crate::idioma::text;
use rune::{
    AnimExt, Color, Curve, Cx, Easing, El, KeyEvent, LiveRegion, SystemMaterial, TextStyle,
    Transition, Tx, col, el, icon, row,
};
use rune_kit::Kit;
use rune_kit::shell::SplitView;
use rune_kit::{Button, IconButton, IconButtonVariant};

pub(crate) use asistente::propuesta_escrita;
pub(crate) use aspecto::{cambiar_ampliacion, poner_ampliacion};
pub(crate) use aspecto::{elegir as elegir_identidad, transparentar};
pub(crate) use biblioteca::lateral::ensenar_apartado;
#[cfg(test)]
pub(crate) use biblioteca::{LISTA as LISTA_BIBLIOTECA, pega as pega_de};
pub(crate) use biblioteca::{puntos_de, suelta_de, tiene_portada};
pub(crate) use bloques::{bloque, par_que_se_copia};
pub(crate) use buscar::en_portada;
pub(crate) use buscar::se_ve_por_obra;
pub(crate) use buscar::{en_escaparate, en_explorar, nombre_categoria, volver_de_la_ficha};
pub(crate) use dialogos::{abrir_licencias, hueco, preparando_videos};
pub(crate) use encargo::pasos_escritos;
pub(crate) use marco::{alternar_lateral, latir_asomo};
pub(crate) use marea::{Mar, Oceano, marea as marea_en, olita};
pub(crate) use piezas::{cristal, estado, ficha as ficha_de_visor, letra_grande, principal};
pub use recogida::Recogida;
pub(crate) use vidrio::{HACIA_ARRIBA, desplegar, entrar_en_la_lista};
pub use vidrio::{Pintor, Vidrio};
pub(crate) use visor::{
    bajo_la_hoja, con_agua_al_pie, espera_de_visor, fallo_de_visor, haciendo, hoja_sobre_el_agua,
    sobre_el_agua,
};

use crate::icons;
use crate::menus::{Hoja, Linea, Sobre};
use crate::reproduccion::{Fase, en_la_ventana};
use crate::state::{Pantalla, State, Tono};
use crate::temas::suyo::{Cara, Mandos};
use crate::theme::{self, Tokens};
use crate::vista::piezas::Dice as _;
pub(crate) use biblioteca::lateral as apartados;
pub(crate) use marco::icono_de_seguido;

/// Por debajo de este ancho todo va en una columna.
pub(crate) const ANCHO_COMPACTO: f32 = 720.0;
/// Alto de la cabecera del panel; los botones de la ventana quedan a esa misma altura.
pub const CABECERA: f32 = 56.0;
/// Marco que Rune deja alrededor del panel, junto al lateral.
const MARCO: f32 = 8.0;

/// Lo que toda pantalla necesita para pintarse.
#[derive(Clone)]
pub(crate) struct Lienzo {
    pub k: Rc<Kit>,
    pub tk: Rc<Tokens>,
    pub compacto: bool,
    /// Ancho de la ventana.
    pub ancho: f32,
    /// Alto de la ventana.
    pub alto: f32,
    /// Ancho que le queda al panel de contenido; es el que manda dentro de las pantallas.
    pub panel: f32,
    /// Alto real de la cabecera de cristal de Buscar, para que la primera fila empiece debajo.
    pub cristal: f32,
    /// Alto real de la barra de vidrio de la ficha, que crece si el nombre ocupa dos líneas.
    pub barra_ficha: f32,
    /// Lo que mide de verdad lo encontrado por obra, si es lo que se ve: hasta que se mide, no cabe agua debajo.
    pub por_obra: Option<f32>,
    /// Lo que mide de alto el sitio donde se desliza: el muelle y la música le quitan.
    pub sitio_por_obra: Option<f32>,
    /// Lo que mide de alto el sitio de una pantalla sin nada, y lo que mide lo que se dice en ella con sus botones.
    pub sin_nada: Option<[f32; 2]>,
    /// Ancho real de las acciones a la derecha de la barra superior (`Compartir` + `Añadir`).
    pub acciones_barra: f32,
    /// Lo que ocupa abajo lo que flota sobre el panel (un aviso, la barra de la música). El panel acaba
    /// encima, así que ninguna pantalla tiene que contar con ello, salvo las que centran algo o miden el agua.
    pub flota: f32,
    /// Hay muelle de descargas visible abajo.
    pub muelle: bool,
    /// Lo que mide una fila respecto a la de siempre, según la densidad elegida.
    pub densidad: f32,
    /// Dónde se apunta por dónde va cada lista, y el sitio que se ve. Solo en la ventana de la app.
    pub donde: Option<(Rc<crate::donde::Donde>, Rc<str>)>,
    /// A qué ritmo va lo que se mueve: el del agua.
    pub cadencia: marea::Cadencia,
}

impl Lienzo {
    /// El alto de una fila de lista: crece con el texto y con la densidad elegida.
    pub fn fila(&self, alto: f32) -> f32 {
        (self.k.text_size(alto) * self.densidad).round()
    }

    /// Un dibujo al lado de un texto: crece con él, y menos.
    pub fn dibujo(&self, puntos: f32) -> f32 {
        puntos * theme::de_los_mandos(self.k.text_scale())
    }

    /// El aire de arriba y abajo de una fila que mide lo que lleve dentro.
    pub fn aire(&self, puntos: f32) -> f32 {
        // Se nota más que el alto: en una fila de dos renglones casi todo es texto.
        (puntos * (1.0 + (self.densidad - 1.0) * 2.4)).round()
    }

    /// El de una ventana pequeña que solo lleva vídeo o música: siempre de noche. Se amplía mientras quepa `justo`.
    pub fn suelto(s: &State, cx: &mut Cx<State>, justo: (f32, f32)) -> Self {
        let k = crate::apariencia::cabe(s.apariencia.ampliacion, sin_ampliar(s, cx), justo);
        Self::de_otra(s, cx, true, k)
    }

    /// El de otra ventana con el tema de la app.
    pub fn aparte(s: &State, cx: &mut Cx<State>) -> Self {
        Self::aparte_como(s, cx, s.apariencia.suelta())
    }

    /// El de otra ventana que se amplía tanto como la que la pidió.
    pub fn aparte_como(s: &State, cx: &mut Cx<State>, veces: f32) -> Self {
        Self::de_otra(s, cx, s.tema.oscuro(cx.system_dark()), veces)
    }

    /// El de un libro en su ventana, que es tan ancha como la persona quiera.
    pub fn de_lectura(s: &State, cx: &mut Cx<State>) -> Self {
        let l = Self::aparte(s, cx);
        Self {
            compacto: l.ancho < ANCHO_COMPACTO,
            ..l
        }
    }

    fn de_otra(s: &State, cx: &mut Cx<State>, oscuro: bool, veces: f32) -> Self {
        cx.zoom(veces);
        s.apariencia.apuntar(cx.window_key(), veces);
        let vista = theme::Vista {
            opaca: s
                .apariencia
                .efectos
                .reduce(cx.system_reduced_transparency()),
            contraste: cx.system_increased_contrast(),
        };
        let [theme::Juego { tk, k }, _] =
            theme::juegos(oscuro, vista, s.apariencia.aspecto(oscuro, true));
        let (ancho, alto) = cx.window_size();
        Self {
            k,
            tk,
            compacto: true,
            ancho,
            alto,
            panel: ancho,
            cristal: 0.0,
            barra_ficha: 0.0,
            por_obra: None,
            sitio_por_obra: None,
            sin_nada: None,
            acciones_barra: 0.0,
            flota: 0.0,
            muelle: false,
            densidad: 1.0,
            donde: None,
            cadencia: marea::Cadencia::Despierta,
        }
    }

    /// El del navegador, que tiene su propio estado y corre en otro proceso.
    pub fn de_navegador(
        k: Rc<Kit>,
        tk: Rc<Tokens>,
        (ancho, alto): (f32, f32),
        densidad: f32,
    ) -> Self {
        Self {
            k,
            tk,
            compacto: ancho < ANCHO_COMPACTO,
            ancho,
            alto,
            panel: ancho,
            cristal: 0.0,
            barra_ficha: 0.0,
            por_obra: None,
            sitio_por_obra: None,
            sin_nada: None,
            acciones_barra: 0.0,
            flota: 0.0,
            muelle: false,
            densidad,
            donde: None,
            cadencia: marea::Cadencia::Despierta,
        }
    }

    fn con(&self, juego: theme::Juego) -> Self {
        Self {
            k: juego.k,
            tk: juego.tk,
            ..self.clone()
        }
    }

    /// Para escribir sobre una pieza de vidrio líquido.
    pub fn en_vidrio(&self) -> Self {
        let [_, vidrio] = theme::juegos(self.tk.dark, self.tk.vista, self.tk.aspecto);
        self.con(vidrio)
    }

    /// Del tema, solo los colores: ni sus esquinas ni su letra. Así van la portada y el lateral.
    pub fn solo_colores(&self) -> Self {
        let suyo = self.tk.aspecto;
        let de_siempre = Mandos::DE_SERIE;
        if suyo.esquinas == de_siempre.esquinas && suyo.letra == de_siempre.letra {
            return self.clone();
        }
        let aspecto = theme::Aspecto {
            esquinas: de_siempre.esquinas,
            letra: de_siempre.letra,
            ..suyo
        };
        let [ventana, _] = theme::juegos(self.tk.dark, self.tk.vista, aspecto);
        self.con(ventana)
    }

    /// Con todas las letras del mismo ancho, para el código.
    pub fn de_maquina(&self) -> Self {
        let aspecto = theme::Aspecto {
            letra: Cara::Fija,
            ..self.tk.aspecto
        };
        let [_, vidrio] = theme::juegos(self.tk.dark, self.tk.vista, aspecto);
        self.con(vidrio)
    }

    /// Con la luz que haga falta, y la misma identidad: sobre un papel claro, tinta oscura.
    pub fn con_luz(&self, s: &State, oscuro: bool) -> Self {
        let aspecto = s.apariencia.aspecto(oscuro, self.tk.aspecto.activa);
        let [ventana, _] = theme::juegos(oscuro, self.tk.vista, aspecto);
        self.con(ventana)
    }

    /// En oscuro, con la misma identidad.
    pub fn de_noche(&self, s: &State) -> Self {
        let aspecto = s.apariencia.aspecto(true, self.tk.aspecto.activa);
        let [ventana, _] = theme::juegos(true, self.tk.vista, aspecto);
        self.con(ventana)
    }
}

/// La ventana menos el lateral, el marco y el borde de un punto de cada lado.
fn ancho_del_panel(s: &State, ancho: f32) -> f32 {
    if ancho < ANCHO_COMPACTO {
        return ancho;
    }
    let izquierda = if s.lateral.is_open() {
        s.lateral.width()
    } else {
        MARCO
    };
    ancho - izquierda - MARCO - 2.0
}

/// Lo que separa un aviso del borde de la ventana.
fn borde_del_aviso(l: &Lienzo) -> f32 {
    if l.compacto { 12.0 } else { 18.0 }
}

/// Lo que flota abajo no tapa nada de lo que se lee: el panel acaba encima, con aire por los dos lados. En la
/// portada de Buscar no hay lista que tapar, y no se mueve por nada.
fn lo_que_flota(s: &State, l: &Lienzo, cx: &Cx<State>) -> f32 {
    /// Entre lo que flota y la última fila.
    const AIRE: f32 = 10.0;
    if tapada(s) || buscar::en_portada(s) {
        return 0.0;
    }
    let barra = musica::sube(s, l);
    if s.aviso_a_la_vista().is_some() {
        let alto = cx.layout_size("aviso-abajo").map_or(88.0, |[_, alto]| alto);
        barra + alto + borde_del_aviso(l) + AIRE
    } else if barra > 0.0 {
        // `sube` ya lleva el aire de encima de la barra; falta lo que la separa del borde.
        barra + musica::borde(l)
    } else {
        0.0
    }
}

/// Lo que mide la ventana en la pantalla. Rune la da en los puntos ampliados de la vuelta de antes y no dice cuánto se
/// amplió: `cx.core.zoom` empieza siempre en uno. Por eso lo apunta la vista.
fn sin_ampliar(s: &State, cx: &Cx<State>) -> (f32, f32) {
    let (ancho, alto) = cx.window_size();
    let k = s.apariencia.puesta(cx.window_key());
    (ancho * k, alto * k)
}

/// Lo pinta todo más grande si se ha pedido. Va antes de medir nada: de aquí en adelante la ventana tiene menos puntos.
fn ampliar(s: &State, cx: &mut Cx<State>) {
    let k = s.apariencia.ampliar(sin_ampliar(s, cx));
    cx.zoom(k);
    s.apariencia.apuntar(cx.window_key(), k);
    if k > 1.0 {
        // Los botones de la ventana no crecen, pero se quedan a la altura de «Undaload».
        cx.core.titlebar_height(crate::SEMAFOROS * k);
    }
}

/// Lo primero que dice de un juego su fila: si va en este Mac y cómo.
#[cfg(test)]
pub(crate) fn como_va_en_su_fila(r: &crate::state::Resultado) -> String {
    juegos::segunda_linea(r).swap_remove(0)
}

/// La ventana.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    s.caratulas.otra_vuelta();
    s.hojeo.otra_vuelta();
    s.estampas.otra_vuelta();
    s.biblioteca.miniaturas.otra_vuelta();
    // Sin esto el tabulador se salta los botones que no son de rune-kit: el lateral y los títulos
    // de cada fila, entre otros.
    cx.web_focus();
    ampliar(s, cx);
    let (ancho, alto) = cx.window_size();
    let vista = theme::Vista {
        opaca: s
            .apariencia
            .efectos
            .reduce(cx.system_reduced_transparency()),
        contraste: cx.system_increased_contrast(),
    };
    let oscuro = s.tema.oscuro(cx.system_dark());
    s.apariencia.en_el_mac(cx.system_text_scale());
    let aspecto = s.apariencia.aspecto(oscuro, cx.window_focused());
    let [theme::Juego { tk, k }, _] = theme::juegos(oscuro, vista, aspecto);
    piezas::foco_y_ayudas(cx, &k, &tk);
    let hay_muelle = marco::hay_muelle(s);
    let por_obra = buscar::se_ve_por_obra(s).then(|| {
        let obra = s.entera.as_ref().map(|o| entera::clave(o));
        obra.and_then(|clave| cx.layout_size(&clave))
            .map_or(f32::INFINITY, |[_, alto]| alto)
    });
    let mut l = Lienzo {
        por_obra,
        sitio_por_obra: cx.layout_size(resultados::POR_OBRA).map(|[_, alto]| alto),
        sin_nada: cx
            .layout_size(piezas::SIN_NADA)
            .zip(cx.layout_size(piezas::LO_DICHO))
            .map(|([_, sitio], [_, dicho])| [sitio, dicho]),
        tk,
        k,
        compacto: ancho < ANCHO_COMPACTO,
        ancho,
        alto,
        panel: ancho_del_panel(s, ancho),
        barra_ficha: cx.layout_size("barra-ficha").map_or(40.0, |[_, alto]| alto),
        cristal: cx.layout_size("cristal").map_or(140.0, |[_, alto]| alto),
        acciones_barra: cx.layout_size("acciones-barra").map_or(216.0, |[w, _]| w),
        flota: 0.0,
        muelle: hay_muelle,
        densidad: s.apariencia.densidad.factor(),
        cadencia: s.oceano.montar(),
        donde: None,
    };
    l.flota = lo_que_flota(s, &l, cx);
    if crate::donde::mirar(s, que_se_ve(s, &l)) {
        s.entorno.buzon().despertar();
    }
    l.donde = Some((Rc::clone(&s.donde), s.donde.lugar()));
    let l = l;
    tsunami::medir(s, &l, cx);
    celebra::medir(s, &l, cx);
    s.encuentro.otra_vista();
    // Lo vuelve a poner el que se pinte.
    s.campo_de_aqui.set(None);
    // Con el reproductor delante no se ve, y moverlo gastaría para nada.
    marco::mirar_portada(s);
    let en_barra = marco::buscador_arriba(s, &l);
    s.brillos.en_barra.set(en_barra);
    s.con_buscador
        .set(!tapada(s) && (en_barra || s.pantalla == Pantalla::Buscar));
    let quieto = s.apariencia.efectos.reduce(cx.is_reduced_motion());
    s.apariencia
        .el_mac_reduce
        .set(cx.is_reduced_motion() || cx.system_reduced_transparency());
    for ola in [&s.ola, &s.ola_vacia] {
        ola.otra_vista(cx.is_shader_ready(&ola::OLA));
    }
    // Sin ventana Rune no dice nunca que esté compilado, aunque lo pinta: se quedaba quieta en las capturas y en la app que
    // se maneja por dentro. Las pruebas sí lo dicen, cuando lo necesitan.
    let sin_ventana = !cfg!(test) && rune::is_headless();
    s.undine
        .otra_vista(sin_ventana || cx.is_shader_ready(&undine::UNDINE));
    s.paso.otra_vista();
    s.recogida.otra_vista();
    s.oceano.quieto.set(quieto);
    s.oceano
        .listos
        .set(sombreadores().all(|spec| cx.is_shader_ready(spec)));
    s.oceano.en_foco.set(cx.window_focused());
    let mut de_la_musica = Vec::new();
    let contenido = match s.pantalla {
        Pantalla::Buscar => buscar::pantalla(s, &l),
        Pantalla::Asistente => asistente::pantalla(s, &l),
        Pantalla::Descargas => descargas::pantalla(s, &l),
        Pantalla::Biblioteca if crate::musica::en_su_seccion(s) => {
            musica::seccion(s, &l, &mut de_la_musica)
        }
        Pantalla::Biblioteca => biblioteca::pantalla(s, &l),
        Pantalla::Compartir => carpetas::pantalla(s, &l),
        Pantalla::Fuentes => fuentes::pantalla(s, &l),
        Pantalla::Ajustes => ajustes::pantalla(s, &l),
    };
    let contenido = crate::menus::con_fondo(contenido, Sobre::del_fondo(s));
    if s.recogida.por_empezar() {
        s.entorno.buzon().despertar();
    }
    // En español siempre: si cambiara con el idioma, al elegir otro se perderían el foco y el sitio.
    let nombre = undaload_idioma::con(undaload_idioma::Idioma::Espanol, || s.pantalla.titulo());
    let cual = format!("pantalla-{nombre}-{}", que_se_ve(s, &l));
    // Al cambiar de sección el foco no salta al control que haya quedado en su sitio: podría ser
    // «Quitar».
    if s.del_foco.ver(&cual, |que| cx.layout_size(que).is_some()) {
        cx.no_focus_rescue();
    }
    let puesta = agua(s, &l);
    if s.oceano.poner(puesta) {
        s.entorno.buzon().despertar();
    }
    delfin::mirar_el_sitio(s, cx);
    // El agua nota el puntero en cualquier punto del panel, sin quitarle el gesto a nadie.
    let contenido = el()
        .key("panel-vivo")
        .w_full()
        .h_full()
        .on_pointer_move_local(|s: &mut State, ev: rune::PointerEvent, tx: &mut Tx| {
            s.brillos.apuntar(ev.window_x, ev.window_y);
            s.del_foco.olvidar();
            if let Some(mar) = mar(s) {
                s.oceano.tocar(ev.x, ev.y - (ev.h - mar.nivel()));
            }
            tx.live_only();
        })
        // Siempre el mismo mar, detrás de todas las secciones: sube y se retira en vez de aparecer.
        .child(sin_pasar_por_la_ficha(
            s,
            &l,
            marea::con_delfin(&l, &s.oceano, puesta, Some(&s.delfin)),
        ))
        .children(celebra::en_el_panel(s, &l))
        .child(por_turnos(
            el().key(cual)
                .w_full()
                .h_full()
                .pb(l.flota)
                .child(contenido),
            Turno::Releva,
            quieto,
        ))
        // El canto del panel lo separa de la página cuando los dos dejan ver el mismo fondo.
        .children((!l.compacto && l.tk.translucido()).then(|| canto(&l, "canto-panel", 0.55)));
    let cuerpo = if l.compacto {
        col()
            .w_full()
            .h_full()
            .child(navegacion_compacta(s, &l))
            .child(
                el().key("panel")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .fill(l.tk.panel())
                    .child(contenido),
            )
    } else {
        SplitView::new(contenido)
            .sidebar(
                &s.lateral,
                |s: &mut State| &mut s.lateral,
                if marco::va_en_la_hoja(s, &l) {
                    // Está flotando: dos iguales se pelearían por la placa de la sección.
                    el()
                } else {
                    marco::lateral(s, &l)
                },
            )
            .titlebar(false)
            .hide_sidebar_toggle()
            .frame_inset(MARCO)
            .no_background()
            .region_labels(t!("Secciones"), t!("Detalle"))
            .grip_labels(t!("Ancho del lateral"), t!("Ancho del detalle"))
            .reduced_motion(quieto)
            .build(&l.k)
    };
    // Lateral y barra de estado van sobre el cristal del sistema: se intuye el escritorio.
    let mut raiz = col()
        .key("undaload")
        .on_paste(|s: &mut State, texto: &str, _: &mut Tx| {
            // Con otro diálogo abierto, pegar no puede cambiarlo por este. En el suyo, se suma.
            if matches!(s.dialogo, None | Some(crate::state::Dialogo::Anadir { .. })) {
                crate::runtime::pegar(s, texto);
            }
        })
        .w_full()
        .h_full()
        .system_material_with(SystemMaterial::Backdrop, l.tk.trasluz());
    if s.sin_fondo {
        // Con cero justo, Rune pondría su propio tinte neutro.
        raiz = raiz.fill(Color {
            a: 0.001,
            ..Color::BLACK
        });
    }
    raiz = raiz
        .children(escritorio::detras(&l, 0.0))
        // El tinte va en una capa aparte: Rune descarta el relleno del nodo que lleva el material.
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .inert()
                .fill(l.tk.pagina()),
        )
        // La luz propia del vidrio: con un fondo negro detrás no parece una losa.
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h(alto * 0.5)
                .inert()
                .gradient(
                    l.tk.brillo(),
                    Color {
                        a: 0.0,
                        ..Color::WHITE
                    },
                ),
        )
        .children(celebra::detras(s, &l))
        .children((!l.compacto).then(|| marco::barra(s, &l)))
        .child(
            el().w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(cuerpo)
                .children(marco::asomo(s, &l)),
        );
    if let Some(muelle) = marco::muelle(s, &l) {
        let mut sitio = por_turnos(
            el().key("sitio-muelle")
                .w_full()
                .px(if l.compacto { 8.0 } else { 10.0 })
                .pb(10.0)
                .pt(if l.compacto { 8.0 } else { 0.0 })
                .child(muelle),
            Turno::Aparta,
            quieto,
        );
        if l.compacto && !quieto {
            // En estrecho su texto empieza donde el de la lista, que baja a su sitio en cuanto se va: se quita antes de
            // que llegue.
            sitio = sitio.transition_motion(
                Curve::tween(0.16, Easing::EASE_OUT),
                Curve::tween(SALIR * 0.5, Easing::EASE_IN),
            );
        }
        raiz = raiz.child(sitio);
    }
    if l.tk.translucido() && !cx.is_full_screen() {
        raiz = raiz.child(canto(&l, "canto-ventana", 1.0));
    }
    let mut aviso_flotante = None;
    if let Some(aviso) = s.aviso_a_la_vista() {
        let en_curso = matches!(aviso, std::borrow::Cow::Owned(_));
        let la = if en_la_ventana(s).is_some() {
            l.de_noche(s)
        } else {
            l.clone()
        }
        .en_vidrio();
        // Es una pregunta: nada ha salido bien todavía, y su respuesta va al lado.
        let de_que = match aviso.lleva {
            Some(crate::errores::Lleva::LoCopiado) => Some(&icons::ENLACE),
            Some(crate::errores::Lleva::Siempre) => Some(&icons::CARPETA),
            _ => None,
        };
        let pregunta = de_que.is_some();
        let (icono, color) = match (&aviso.tono, de_que) {
            (Tono::Bien, Some(suyo)) => (suyo, la.tk.tinta[1]),
            (Tono::Bien, None) => (&icons::HECHO, la.tk.ok),
            (Tono::Ojo, _) => (&icons::ALERTA, la.tk.warn),
            (Tono::Mal(_), _) => (&icons::ALERTA, la.tk.bad),
        };
        let mut textos = col().grow(1.0).min_w(0.0).gap(2.0).child(
            // Lo que se pregunta, en su renglón: partido por la mitad se lee peor.
            text(if pregunta {
                aviso.texto.replacen(". ", ".\n", 1)
            } else {
                aviso.texto.clone()
            })
            .font(la.k.ty.ui_medium)
            .color(la.tk.tinta[0])
            .wrap(),
        );
        if !aviso.detalle.is_empty() {
            textos = textos.child(
                text(aviso.detalle.clone())
                    .font(la.k.ty.text_small)
                    .color(la.tk.tinta[1])
                    .wrap(),
            );
        }
        // Por cuántas va cambia a cada momento: quien lo oye se entera una vez de qué se está haciendo.
        let se_oye = en_curso.then(|| aviso.texto.clone());
        let mut al_lado = None;
        let mut salidas = Vec::new();
        for accion in s.acciones_del_aviso(&aviso) {
            let boton = Button::new(crate::idioma::dicho(accion.nombre().to_owned()));
            let boton = if salidas.is_empty() {
                boton
            } else {
                boton.variant(rune_kit::ButtonVariant::Ghost)
            };
            let clave = accion.clave();
            salidas.push(
                boton
                    .control_size(rune_kit::ControlSize::Small)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        crate::errores::hacer_del_aviso(s, accion.clone(), tx);
                    })
                    .build(&la.k)
                    .key(clave),
            );
        }
        if pregunta {
            al_lado = salidas.pop();
        } else if !salidas.is_empty() {
            textos = textos.child(
                row()
                    .pt(4.0)
                    .gap(4.0)
                    .flex_wrap()
                    .children(salidas)
                    .children(s.lleva_a_la_papelera(&aviso).then(|| {
                        Button::new(t!("Ver la Papelera"))
                            .variant(rune_kit::ButtonVariant::Ghost)
                            .control_size(rune_kit::ControlSize::Small)
                            .on_press(State::seguir_a_la_papelera)
                            .build(&la.k)
                            .key("aviso-papelera")
                    })),
            );
        }
        let estrecho_con_lateral = !l.compacto && l.panel < 680.0;
        let ancho_aviso = if estrecho_con_lateral {
            (l.panel - 198.0).clamp(240.0, 280.0)
        } else {
            (l.panel - if l.compacto { 24.0 } else { 36.0 }).min(340.0)
        };
        let pastilla = piezas::cristal(
            &la,
            row()
                .w(ancho_aviso)
                .pl(14.0)
                .pr(8.0)
                .py(11.0)
                .gap(10.0)
                .items_center()
                .child(if en_curso {
                    marea::olita(&la)
                } else {
                    icon(icono, 16.0).color(color)
                })
                .child(textos)
                .children(al_lado)
                // Lo que está pasando se va solo cuando acaba.
                .children((!en_curso).then(|| {
                    IconButton::new(&icons::QUITAR)
                        .variant(IconButtonVariant::GhostMuted)
                        .dice(t!("Cerrar el aviso"))
                        .on_press(State::cerrar_aviso)
                        .build(&la.k)
                        .key("cerrar-aviso")
                })),
        )
        .key("aviso-abajo")
        .role("status")
        .live_region(LiveRegion::Polite)
        .motion_snaps()
        // Encima de un cuadro se puede pulsar; con un menú abierto, lo suyo está en el menú.
        .modal_exempt(!s.menus.hay())
        .on_hover_change(|s: &mut State, dentro, _| s.aviso_sujeto = dentro)
        .on_secondary_press(crate::menus::al_pulsar(Sobre::Aviso(Box::new(
            aviso.into_owned(),
        ))));
        let pastilla = match se_oye {
            Some(dicho) => pastilla.label(crate::idioma::dicho(dicho)),
            None => pastilla,
        };
        let borde = borde_del_aviso(&l);
        let abajo = if hay_muelle {
            marco::MUELLE + 22.0
        } else {
            borde
        } + musica::sube(s, &l);
        let colocado = if tapada(s) {
            pastilla.pin(None, Some(CABECERA + 8.0), Some(borde), None)
        } else if musica::sube(s, &l) > 0.0 {
            // A plomo con la barra de la música, que tiene debajo.
            pastilla.pin(None, None, Some(musica::borde(&l)), Some(abajo))
        } else {
            // Centrado dentro del panel activo (o a la izquierda si el panel es estrecho junto al
            // lateral) para dejar libres los botones de la derecha de cada fila.
            let izq_panel = if l.compacto || !s.lateral.is_open() {
                0.0
            } else {
                s.lateral.shown_width() + MARCO
            };
            let x = if estrecho_con_lateral {
                izq_panel + 16.0
            } else {
                izq_panel + (l.panel - ancho_aviso).max(0.0) * 0.5
            };
            if buscar::en_portada(s) && !crate::continuar::a_la_vista(s).is_empty() {
                // La portada no se mueve: con algo que continuar abajo, el aviso baja del borde de arriba.
                pastilla.pin(Some(x), Some(CABECERA + 12.0), None, None)
            } else {
                pastilla.pin(Some(x), None, None, Some(abajo))
            }
        };
        aviso_flotante = Some(colocado);
    }
    let abajo = if hay_muelle {
        marco::MUELLE + 22.0
    } else {
        musica::borde(&l)
    };
    let mut sobre_la_barra = Vec::new();
    let barra =
        // Lo que se ve ahora en la tele, antes que una cola de música en pausa.
        tele::barra(s, &l, abajo).or_else(|| musica::barra(s, &l, abajo, &mut sobre_la_barra));
    raiz = raiz.child(
        el().key("sitio-barra-musica")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .children(barra.map(musica::con_entrada))
            .children(sobre_la_barra),
    );
    let mut capas = de_la_musica;
    if !crate::musica::en_su_seccion(s) || tapada(s) {
        musica::cuadros(s, &l, &mut capas);
    }
    if !tapada(s) && s.dialogo.is_none() {
        capas.extend(web_escrita::capa(s, &l).or_else(|| web_escrita::sugeridas(s, &l)));
    }
    if s.dialogo.is_some() {
        // Con un cuadro delante solo vale el suyo.
        s.campo_de_aqui.set(None);
    }
    capas.extend(hojear::capa(s, &l).filter(|_| !tapada(s) && s.dialogo.is_none()));
    dialogos::capa(s, &l, &mut capas);
    pagina::capas(s, &l, &mut capas);
    ajustes::capas(s, &l, &mut capas);
    explorar::capas(s, &l, &mut capas);
    capas.extend(filtros::capa(s, &l));
    detalle::capas(s, &l, &mut capas);
    if let Some(v) = en_la_ventana(s) {
        v.entera.set(cx.is_full_screen());
    }
    s.visor.entero.set(cx.is_full_screen());
    let botones = cx.titlebar_inset();
    let mut desplegadas = Vec::new();
    let sala =
        reproductor::capa(s, &l, botones, &mut desplegadas).or_else(|| visor::capa(s, &l, botones));
    let (telon, sala) = sala.map(|(sala, fondo)| (telon(fondo), sala)).unzip();
    // Por debajo del aviso, que se tiene que leer; el de instalar va sobre su diálogo.
    let momento = momentos::capa(s, &l, cx);
    let (debajo, encima) = if s.dialogo.is_none() {
        (momento, None)
    } else {
        (None, momento)
    };
    raiz = raiz
        .children(telon)
        .children(sala)
        .children(desplegadas)
        .children(debajo)
        .children(tsunami::capa(s, &l))
        .children(aviso_flotante);
    raiz = raiz
        .on_drop_files(|s: &mut State, rutas: &[std::path::PathBuf], tx: &mut Tx| {
            // Lo soltado cae en el agua justo ahí.
            if let Some(donde) = tx.drop_point() {
                s.brillos.apuntar(donde.window_x, donde.window_y);
                s.estallar();
            }
            // Lo que salió de la Biblioteca y se suelta sin llegar a ningún sitio se queda como estaba.
            if s.pantalla == Pantalla::Biblioteca
                && !crate::biblioteca::acciones::conocidos(s, rutas).is_empty()
            {
                s.arrastrando = false;
                return;
            }
            if crate::reproduccion::ajenos::soltar(s, rutas) {
                return;
            }
            match s.pantalla {
                Pantalla::Compartir => crate::runtime::recibir_para_compartir(s, rutas),
                _ => crate::runtime::recibir_archivos(s, rutas),
            }
        })
        // Un enlace arrastrado desde el navegador, o un texto que los lleve, es como pegarlo.
        .on_drop_text(|s: &mut State, texto, _: &mut Tx| crate::runtime::pegar(s, texto))
        .on_drop_move_within(|s: &mut State, donde, tx: &mut Tx| {
            undine::viene_por(s, donde.window_x, donde.window_y);
            tx.live_only();
        })
        .children(capas)
        .children(encima)
        .on_any_press(|s: &mut State, boton, donde, _: &mut Tx| {
            crate::menus::con_el_raton(s, boton);
            s.brillos.pulsar(donde.window_x, donde.window_y);
            s.momentos.tocar();
            s.celebra.tocar();
            s.sonidos.tocar();
            undine::que_acabe(s);
        })
        // Los botones laterales del ratón, como en un navegador.
        .on_button(|s: &mut State, boton, tx: &mut Tx| match boton {
            rune::PointerButton::Back => crate::donde::pedir_atras(s, tx),
            rune::PointerButton::Forward => crate::donde::pedir_adelante(s, tx),
            _ => false,
        });
    if s.arrastrando {
        raiz = raiz
            .child(dialogos::velo(s, &l))
            .children(undine::sobre_el_velo(s, &l));
    }
    raiz = raiz.children(brillos::capa_onda(&l, &s.brillos));
    let menu = menu::capa(s, &l, cx.window_key());
    raiz = raiz.children(menu);
    if !cx.is_full_screen() {
        raiz = raiz.children(escritorio::botones(crate::SEMAFOROS));
    }
    // Un visor coloca lo suyo según la ventana, y eso lo hace la siguiente vuelta.
    if s.sale_algo() || s.visor.cambia_de_tamano([l.ancho, l.alto]) {
        cx.wake_at_wall_time(std::time::SystemTime::now());
    }
    raiz
}

/// El fondo de lo que se ve entero, detrás de ello. Al cerrarlo se va primero lo de dentro, sobre este fondo, y después el
/// fondo, que descubre la app: lo mismo que al abrirse, al revés, y sin que se lean dos cosas a la vez.
fn telon(fondo: Color) -> El {
    /// Lo que tarda en ponerse el de delante, que es quien se ve al abrir.
    const PUESTO: f32 = 0.12;
    el().key("telon")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert()
        .a11y_hidden()
        .fill(fondo)
        .transition(Transition::opacity())
        .transition_motion(rune::Anim::INSTANT, Curve::tween(0.16, Easing::EASE_OUT))
        .enter_delay(PUESTO)
        .exit_delay(SALIR)
}

/// Algo que se ve entero tapa la app: el reproductor o un visor.
pub(crate) fn tapada(s: &State) -> bool {
    en_la_ventana(s).is_some() || s.visor.abierto.is_some()
}

/// La ficha que se está mirando, sea un resultado o un modelo del muro.
pub(crate) fn ficha_a_la_vista(s: &State) -> Option<String> {
    let del_muro = || {
        let a = s.explorar.ficha.as_ref().filter(|_| en_explorar(s))?;
        Some(a.tarjeta.clave())
    };
    s.ficha()
        .map(crate::state::Resultado::clave)
        .or_else(del_muro)
}

/// Qué ocupa el panel dentro de su sección: lo que cambia entero, como la portada o una ficha sin
/// sitio al lado, se turna igual que una sección.
fn que_se_ve(s: &State, l: &Lienzo) -> &'static str {
    let ficha = match s.pantalla {
        Pantalla::Buscar => s.ficha().is_some() || en_explorar(s) && s.explorar.ficha.is_some(),
        Pantalla::Asistente => s.ficha().is_some() && !s.conversaciones.a_la_vista,
        Pantalla::Descargas => s.descarga_abierta.is_some() || s.ficha().is_some(),
        Pantalla::Biblioteca => biblioteca::solo_ficha(s, l),
        Pantalla::Compartir => s.carpetas.abierta.is_some(),
        _ => false,
    };
    if ficha && (l.ancho < resultados::DOS_COLUMNAS || s.ficha_sola() || s.ficha_entera()) {
        crate::donde::FICHA
    } else if s.pantalla == Pantalla::Buscar && s.busqueda.is_none() {
        "portada"
    } else {
        "lista"
    }
}

/// El agua llega hasta la ficha abierta al lado de la conversación o de Descargas: por detrás de sus datos no pasa.
fn sin_pasar_por_la_ficha(s: &State, l: &Lienzo, mar: El) -> El {
    let ficha = piezas::lo_que_quita_la_ficha(s, l);
    let mar = match s.recogida.paso().muelle() {
        Some(muelle) => mar.frame_motion(muelle),
        None => mar,
    };
    let se_ve = match s.pantalla {
        Pantalla::Asistente => !s.conversaciones.a_la_vista,
        Pantalla::Descargas => true,
        // En Buscar se retira entera.
        _ => false,
    };
    if ficha <= 0.0 || !se_ve {
        return mar;
    }
    let esquina = l.tk.r_panel;
    mar.w((l.panel - ficha).max(0.0))
        .clip_corners([0.0, 0.0, 0.0, esquina])
}

/// El nivel del agua al pie del panel. En una pantalla sin nada no llega a lo que se dice, mida lo que mida la ventana.
fn agua(s: &State, l: &Lienzo) -> marea::Mar {
    let mar = agua_de_la_seccion(s, l);
    // En Modelos lo mide su orilla, que cuenta con los filtros de encima.
    if en_explorar(s) {
        return mar;
    }
    match piezas::bajo_lo_dicho(s, l).map(marea::la_que_cabe) {
        Some(cabe) if cabe.nivel() < mar.nivel() => cabe,
        _ => mar,
    }
}

/// La que pone cada sección; retirada donde no la enseña.
fn agua_de_la_seccion(s: &State, l: &Lienzo) -> marea::Mar {
    if s.pantalla != Pantalla::Descargas {
        s.lista_puesta.set(false);
    }
    match s.pantalla {
        _ if que_se_ve(s, l) == crate::donde::FICHA => marea::Mar::Bajamar,
        Pantalla::Buscar => {
            s.oceano.orilla.set(if en_explorar(s) {
                explorar::orilla(s, l)
            } else if en_escaparate(s) {
                juegos::orilla(s, l)
            } else {
                resultados::orilla(s, l)
            });
            buscar::mar(s)
        }
        Pantalla::Asistente => asistente::mar_que_cabe(s, l),
        Pantalla::Descargas if descargas::vacia(s) => siguiendo::mar(s, l),
        Pantalla::Biblioteca if biblioteca::en_la_papelera(s) => biblioteca::papelera::mar(s, l),
        Pantalla::Biblioteca if biblioteca::con_agua(s) => {
            // En estrecho lleva además la tira de apartados.
            let mar = marea::bajo_el_mensaje(l, if l.compacto { 134.0 } else { 106.0 });
            if biblioteca::papelera::sin_leer(s) {
                mar.en_bajamar()
            } else {
                mar
            }
        }
        Pantalla::Ajustes => ajustes::orilla(s, l),
        Pantalla::Compartir => carpetas::mar(s, l),
        _ => marea::Mar::Bajamar,
    }
}

/// Lo que tarda en irse lo que sale, y en apartarse lo que se queda.
const SALIR: f32 = 0.06;
const APARTARSE: f32 = 0.2;

/// Lo que está siempre pero cambia de sitio o de tamaño cuando algo sale o entra a su lado: espera a que
/// lo que sale se haya ido.
pub(crate) fn al_paso(pieza: El, quieto: bool) -> El {
    if quieto {
        return pieza;
    }
    pieza.frame_motion(Curve::tween(APARTARSE, Easing::EASE_IN_OUT).delay(SALIR))
}

/// Cómo entra algo que puede ir donde ahora hay otra cosa.
#[derive(Clone, Copy)]
pub(crate) enum Turno {
    /// Ocupa el sitio de otra: espera a que se vaya.
    Releva,
    /// Se hace sitio entre las de al lado: espera a que se aparten.
    Aparta,
    /// Como `Aparta`, dentro de algo que crece hacia arriba: las demás se quedan donde se ven.
    Aupa,
}

/// Nunca se leen dos cosas en el mismo sitio: lo que sale se va antes de que nada se mueva, y lo que
/// entra espera a tener su hueco. La misma regla para las secciones del panel, lo que pasa en el
/// lateral y el muelle.
pub(crate) fn por_turnos(pieza: El, turno: Turno, quieto: bool) -> El {
    if quieto {
        return pieza.transition(Transition::none());
    }
    let pieza = pieza.transition(Transition::opacity()).transition_motion(
        Curve::tween(0.16, Easing::EASE_OUT),
        Curve::tween(SALIR, Easing::EASE_IN),
    );
    match turno {
        Turno::Releva => pieza.enter_delay(SALIR),
        Turno::Aparta => al_paso(pieza.enter_delay(SALIR + APARTARSE), quieto),
        Turno::Aupa => pieza.enter_delay(SALIR + APARTARSE),
    }
}

/// El filo de luz de una hoja de vidrio, de fuerza `cuanto`.
pub(crate) fn canto(l: &Lienzo, clave: &'static str, cuanto: f32) -> El {
    let [luz, sombra] = l.tk.canto().map(|c| Color {
        a: c.a * cuanto,
        ..c
    });
    el().key(clave)
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert()
        .a11y_hidden()
        .radius(l.tk.r_panel)
        .continuous_corners()
        .border_gradient(1.0, luz, sombra)
}

/// Todos los sombreadores propios.
pub fn sombreadores() -> impl Iterator<Item = &'static rune::ShaderSpec> {
    marea::sombreadores()
        .into_iter()
        .chain(brillos::sombreadores())
        .chain([
            &*momentos::MOMENTOS,
            &*ola::OLA,
            &*undine::UNDINE,
            &*portadas::PORTADA,
            &*trama::TRAMA,
            &*paso::PASO,
            &*crate::visor::LUZ,
            &*crate::visor::HOJA,
        ])
        .chain([&*musica::MAREJADA, &*musica::SONIDO])
}

/// Los que casi nunca hacen falta. Se compilan al abrir, y no se les espera para nada.
pub(crate) fn de_paso() -> impl Iterator<Item = &'static rune::ShaderSpec> {
    [&*delfin::DELFIN, &*celebra::CELEBRA, &*portadas::LADOS]
        .into_iter()
        .chain(tsunami::sombreadores())
}

/// ¿Ha salido limpia del análisis, sin nada pendiente?
pub(crate) fn es_limpia(v: &crate::state::Verificacion) -> bool {
    crate::descarga::es_limpia(v)
}

fn navegacion_compacta(s: &State, l: &Lienzo) -> El {
    row()
        .key("secciones")
        .role("navigation")
        .label(t!("Secciones"))
        .w_full()
        .h(CABECERA)
        .pl(92.0)
        .pr(8.0)
        .gap(2.0)
        .items_center()
        .justify_end()
        .window_drag()
        .on_key_preview(|_: &mut State, ev, tx| mover_seccion(ev, tx, true))
        .children(
            Pantalla::TODAS
                .into_iter()
                .filter(|p| !EN_MAS.contains(p))
                .map(|p| seccion(s, l, p, false)),
        )
        .child(mas(s, l))
}

/// Las que en estrecho van detrás de «Más»: siete no caben con el nombre debajo.
const EN_MAS: [Pantalla; 3] = [Pantalla::Compartir, Pantalla::Fuentes, Pantalla::Ajustes];

/// La de los nombres de la barra estrecha. Van uno pegado a otro: más grande, se pisarían.
fn letra_de_barra(l: &Lienzo) -> TextStyle {
    TextStyle::new(10.0 * l.k.text_scale().min(1.02), 500.0)
}

fn mas(s: &State, l: &Lienzo) -> El {
    let puesta = EN_MAS.contains(&s.pantalla);
    let tinta = if puesta {
        l.tk.tinta[0]
    } else {
        l.tk.tinta_ventana()
    };
    let fila = col()
        .key("seccion-mas")
        .role("button")
        .label(t!("Más: Compartir, Fuentes y Ajustes"))
        .w(48.0)
        .h(l.k.text_size(42.0))
        .gap(3.0)
        .center()
        .radius(l.tk.r_ctl)
        .press_scale(0.98)
        .on_press(|s: &mut State, tx: &mut Tx| {
            let lineas = EN_MAS.into_iter().map(|p| {
                Linea::nueva(p.id(), p.titulo())
                    .icono(icono_de(p))
                    .marcada(s.pantalla == p)
            });
            let hoja = Hoja::de(lineas.collect());
            crate::menus::abrir_hoja(s, hoja, "seccion-mas", tx, |s: &mut State, elegida, _| {
                if let Some(p) = EN_MAS.into_iter().find(|p| p.id() == elegida) {
                    s.ir_a(p);
                }
            });
        })
        .child(icon(&icons::MAS_OPCIONES, 18.0).color(tinta))
        .child(text(t!("Más")).font(letra_de_barra(l)).color(tinta));
    if puesta {
        fila.fill(l.tk.sel_bg()).border(1.0, l.tk.line[0])
    } else {
        fila.hover_fill(l.tk.fill[1])
    }
}

/// Permite recorrer las secciones con las flechas sin quitarles su parada propia de Tab.
pub(super) fn mover_seccion(ev: &KeyEvent, tx: &mut Tx, horizontal: bool) -> bool {
    let paso = match (horizontal, &ev.key) {
        (true, rune::Key::Right) | (false, rune::Key::Down) => 1_isize,
        (true, rune::Key::Left) | (false, rune::Key::Up) => -1_isize,
        _ => return false,
    };
    let Some(actual) = tx.focused() else {
        return false;
    };
    // Solo las que se ven: en estrecho las demás van en «Más», y Compartir está siempre en la barra de arriba.
    let hay: Vec<Pantalla> = Pantalla::TODAS
        .into_iter()
        .filter(|p| {
            if horizontal {
                !EN_MAS.contains(p)
            } else {
                *p != Pantalla::Compartir
            }
        })
        .collect();
    let Some(i) = hay
        .iter()
        .position(|p| format!("seccion-{}", p.titulo()) == actual)
    else {
        return false;
    };
    let sig = (i as isize + paso).rem_euclid(hay.len() as isize) as usize;
    tx.focus(format!("seccion-{}", hay[sig].titulo()), true);
    true
}

pub(crate) fn icono_de(pantalla: Pantalla) -> &'static rune::Icon {
    match pantalla {
        Pantalla::Buscar => &icons::LUPA,
        Pantalla::Asistente => &icons::ASISTENTE,
        Pantalla::Descargas => &icons::DESCARGA,
        Pantalla::Biblioteca => &icons::BIBLIOTECA,
        Pantalla::Compartir => &icons::COMPARTIR,
        Pantalla::Fuentes => &icons::FUENTE,
        Pantalla::Ajustes => &icons::AJUSTES,
    }
}

/// El icono de una sección. Al elegirla, el agua sube y la llena; en Descargas, cada descarga nueva hace
/// caer la flecha.
fn icono_de_seccion(s: &State, pantalla: Pantalla, elegida: bool, tinta: Color) -> El {
    const LADO: f32 = 18.0;
    let quieto = s.oceano.quieto.get();
    let dibujo = |i: &'static rune::Icon| icon(i, LADO).color(tinta).absolute(0.0, 0.0);
    let (linea, relleno) = match pantalla {
        Pantalla::Buscar => (&icons::LUPA, &icons::lleno::LUPA),
        Pantalla::Asistente => (&icons::ASISTENTE, &icons::lleno::ASISTENTE),
        Pantalla::Descargas => (&icons::DESCARGA_CUBETA, &icons::lleno::DESCARGA_CUBETA),
        Pantalla::Biblioteca => (&icons::BIBLIOTECA, &icons::lleno::BIBLIOTECA),
        Pantalla::Compartir => (&icons::COMPARTIR, &icons::lleno::COMPARTIR),
        Pantalla::Fuentes => (&icons::FUENTE, &icons::lleno::FUENTE),
        Pantalla::Ajustes => (&icons::AJUSTES, &icons::lleno::AJUSTES),
    };
    let sube = |pieza: El, transicion: Transition| {
        if quieto {
            pieza.transition(Transition::none())
        } else {
            pieza.transition(transicion).transition_motion(
                Curve::tween(0.26, Easing::EASE_OUT),
                Curve::tween(SALIR, Easing::EASE_IN),
            )
        }
    };
    let cuerpo = if elegida {
        sube(
            dibujo(relleno).key("lleno"),
            Transition::reveal(rune::Edge::Bottom),
        )
    } else {
        sube(dibujo(linea).key("linea"), Transition::opacity())
    };
    let flecha = (pantalla == Pantalla::Descargas).then(|| {
        dibujo(&icons::DESCARGA_FLECHA)
            .key("flecha")
            .live_offset(&s.caida.sitio)
            .live_opacity(&s.caida.tinta)
    });
    el().key("icono")
        .size(LADO, LADO)
        .child(cuerpo)
        .children(flecha)
}

fn seccion(s: &State, l: &Lienzo, pantalla: Pantalla, con_nombre: bool) -> El {
    let elegida = s.pantalla == pantalla
        && (pantalla != Pantalla::Biblioteca || !con_nombre || biblioteca::lateral::es_la_fila(s));
    let tinta = if elegida {
        l.tk.tinta[0]
    } else {
        l.tk.tinta_ventana()
    };
    let activas = if pantalla == Pantalla::Descargas {
        s.activas()
    } else {
        0
    };
    // La app tiene algo que contar y no se está mirando el asistente.
    let avisa = pantalla == Pantalla::Asistente && !elegida && crate::avisos::actual(s).is_some();
    let nombre = if activas > 0 {
        tf!("{}, {activas} en marcha", pantalla.titulo())
    } else if avisa {
        tf!("{}, hay un aviso", pantalla.titulo())
    } else {
        pantalla.titulo().to_owned()
    };
    let mut fila = row()
        .key(format!("seccion-{}", pantalla.titulo()))
        .items_center()
        .gap(10.0)
        .h(if con_nombre {
            l.fila(32.0)
        } else {
            l.k.text_size(42.0)
        })
        .radius(l.tk.r_ctl)
        .role("button")
        .label(crate::idioma::dicho(nombre))
        .press_scale(0.98)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            crate::donde::pulsar_seccion(s, pantalla, true, tx);
        })
        .on_secondary_press(crate::menus::al_pulsar(Sobre::Fondo(pantalla)));
    fila = if con_nombre {
        fila.w_full().px(10.0)
    } else {
        // En la columna estrecha el nombre va debajo: un icono solo obliga a adivinar.
        fila.w(54.0).justify_center()
    };
    // El hueco de la placa ocupa siempre el primer puesto: al cambiar de sección ni el icono ni el
    // nombre cambian de índice y se quedan quietos. La placa activa se monta y desmonta dentro del
    // hueco para que `matched` la haga viajar con un muelle real entre secciones.
    let mut hueco_placa = el()
        .key("placa-hueco")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert();
    if elegida {
        hueco_placa = hueco_placa.child(
            el().key("placa-activa")
                .w_full()
                .h_full()
                .radius(l.tk.r_ctl)
                .fill(l.tk.sel_bg())
                .border(1.0, l.tk.line[0])
                .motion_snaps()
                // La del lateral asomado es otra: vendría volando desde el recogido.
                .matched(if s.asomo_puesto.is_some() {
                    "seccion-asomada"
                } else {
                    "seccion-elegida"
                })
                .matched_motion(rune::Spring::new(0.24, 0.0)),
        );
    }
    fila = fila.child(hueco_placa);
    fila = if elegida {
        fila.current(rune::Current::Page)
    } else {
        fila.hover_fill(l.tk.fill[1])
    };
    let icono = icono_de_seccion(s, pantalla, elegida, tinta);
    if !con_nombre {
        // El punto de aviso y la cuenta de descargas se anclan al propio icono para no flotar
        // sueltos en el borde de la pestaña.
        let mut icono_marco = el().key("icono-marco").w(18.0).h(18.0).child(icono);
        if activas > 0 {
            let cuenta = el()
                .key("cuenta")
                .absolute(10.0, -5.0)
                .min_w(14.0)
                .h(14.0)
                .px(3.0)
                .radius(7.0)
                .fill(l.tk.accent_fill)
                .center()
                .a11y_hidden()
                .child(
                    text(activas.to_string())
                        .font(l.k.text(TextStyle::new(9.0, 600.0)))
                        .color(rune::Color::WHITE),
                );
            icono_marco = icono_marco.child(cuenta);
        } else if avisa {
            icono_marco =
                icono_marco.child(punto(l).key("aviso").absolute(13.0, -2.0).a11y_hidden());
        }
        return fila.child(
            col()
                .key("contenido")
                .gap(3.0)
                .items_center()
                .child(icono_marco)
                .child(
                    text(pantalla.titulo())
                        .key("nombre")
                        .font(letra_de_barra(l))
                        .color(tinta),
                ),
        );
    }
    fila = fila.child(icono).child(
        text(pantalla.titulo())
            .key("nombre")
            .font(l.k.ty.ui)
            .color(tinta)
            .truncate()
            .grow(1.0),
    );
    if activas > 0 {
        fila = fila.child(
            text(activas.to_string())
                .key("cuenta")
                .font(l.k.ty.text_small_medium)
                .color(l.tk.en_ventana(l.tk.accent)),
        );
    }
    fila.children(avisa.then(|| punto(l).key("aviso").a11y_hidden()))
}

/// Marca de «hay algo que contarte».
fn punto(l: &Lienzo) -> El {
    el().w(7.0).h(7.0).radius(3.5).fill(l.tk.accent)
}

/// La que ha puesto la vista; hasta que la pinte, que haya con qué despertarla.
fn despierta(s: &State) -> marea::Mar {
    match s.oceano.puesta.get() {
        marea::Mar::Bajamar => marea::Mar::Calma,
        puesta => puesta,
    }
}

/// Cómo está el mar en la pantalla visible; `None` si no hay agua en ella.
pub fn mar(s: &State) -> Option<marea::Mar> {
    if matches!(s.dialogo, Some(crate::state::Dialogo::Estreno)) {
        return Some(marea::Mar::Calma);
    }
    if let Some(v) = en_la_ventana(s) {
        if matches!(v.fase, Fase::Fallo(_)) {
            return Some(marea::Mar::Calma);
        }
        // La música tiene su propio mar.
        if v.tema.is_some() {
            return None;
        }
        // El reproductor lo tapa todo; con un audio, el mar es lo que se ve.
        let suena = v.fase == Fase::Abierto && !v.con_imagen() && !v.pausa;
        return suena.then_some(marea::Mar::Calma);
    }
    if let Some(a) = &s.visor.abierto {
        return a.visor.agua(s).then_some(marea::Mar::Calma);
    }
    match s.pantalla {
        Pantalla::Buscar => Some(buscar::mar(s)),
        Pantalla::Asistente => Some(match asistente::mar(s) {
            // En calma, cuánta cabe debajo de la portada también lo sabe la vista.
            marea::Mar::Calma => despierta(s),
            otro => otro,
        }),
        // Cuánta cabe debajo de lo que se lee solo lo sabe la vista.
        Pantalla::Descargas if descargas::vacia(s) => Some(despierta(s)),
        Pantalla::Biblioteca if biblioteca::con_agua(s) => Some(despierta(s)),
        Pantalla::Descargas if s.activas() > 0 => Some(marea::Mar::Orilla),
        Pantalla::Compartir if s.carpetas.abierta.is_some() => None,
        // Cuánta cabe solo lo sabe la vista; hasta que la pinte, que haya con qué despertarla.
        Pantalla::Compartir => Some(match s.oceano.puesta.get() {
            marea::Mar::Bajamar => marea::Mar::Orilla,
            puesta => puesta,
        }),
        // Solo hay agua si lo que se busca no está en ningún ajuste, y eso lo sabe la vista.
        Pantalla::Ajustes => {
            Some(s.oceano.puesta.get()).filter(|puesta| *puesta != marea::Mar::Bajamar)
        }
        _ => None,
    }
}

/// Las que no pueden llegar a lo que tenga el foco.
pub(crate) fn tecla_antes_del_foco(s: &State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    matches!(s.dialogo, Some(crate::state::Dialogo::Estreno)) && estreno::espacio(s, ev, tx)
}

/// Atajos: ⌘1–⌘6 cambian de sección, ⌘F va al campo de donde se está o al buscador, ⌘K abre la paleta, ⌘N añade, ⇧⌘N comparte y Escape cierra el detalle.
pub fn tecla(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    /// Las órdenes que valen también con un visor delante. Las demás esperan a que la pantalla no use su tecla.
    const DE_CUALQUIER_PANTALLA: [&str; 15] = [
        "ampliar",
        "reducir",
        "sin-ampliar",
        "lateral",
        "ver-buscar",
        "ver-asistente",
        "ver-descargas",
        "ver-biblioteca",
        "ver-fuentes",
        "ver-ajustes",
        "ver-compartir",
        "paleta",
        "anadir",
        "compartir",
        "buscar-todo",
    ];
    // Sin poder registrarlo para todo el Mac, al menos desde aquí.
    if matches!(ev.key, rune::Key::Escape) && crate::manejo::parar(s) {
        return true;
    }
    // Lo que se ha asomado se esconde antes que nada.
    if matches!(ev.key, rune::Key::Escape) && marco::esconder(s) {
        tx.request_poll();
        return true;
    }
    if matches!(s.dialogo, Some(crate::state::Dialogo::Estreno)) {
        return estreno::tecla(s, ev, tx);
    }
    if crate::teclas::apagada(s, ev, tx) {
        return false;
    }
    // En la app de verdad casi todos llegan por el menú; aquí, cuando macOS no los ha cogido.
    let orden = crate::llegar::atajos::orden_de(&s.preferencias, ev);
    if let Some(o) = orden.filter(|o| DE_CUALQUIER_PANTALLA.contains(&o.id)) {
        (o.hacer)(s, tx);
        return true;
    }
    if s.visor.abierto.is_some() {
        return crate::visor::tecla_sobrante(s, ev, tx);
    }
    if s.pantalla == Pantalla::Biblioteca && biblioteca::atajos(s, ev, tx) {
        return true;
    }
    if let Some(o) = orden {
        (o.hacer)(s, tx);
        return true;
    }
    if s.pantalla == Pantalla::Descargas && crate::elegidas::atajos(s, ev, tx) {
        return true;
    }
    if crate::marcados::atajos(s, ev, tx) {
        return true;
    }
    // Escribiendo, ⌘Z es del texto.
    if ev.is_command('z')
        && !ev.mods.shift
        && s.dialogo.is_none()
        && !tx.text_focused()
        && crate::biblioteca::acciones::deshacer_aqui(s)
    {
        return true;
    }
    // Con la ficha de una terminada abierta, Espacio la enseña aunque no tenga el foco.
    if s.pantalla == Pantalla::Descargas
        && let Some(id) = s.descarga_abierta.clone()
        && crate::entregar::espacio(s, &id, ev, tx)
    {
        return true;
    }
    // Lo que esté haciendo el asistente se para con Escape, si se le está mirando y nada más la quería.
    if matches!(ev.key, rune::Key::Escape)
        && s.dialogo.is_none()
        && s.pantalla == Pantalla::Asistente
        && crate::agente::parar_lo_que_hace(s)
    {
        return true;
    }
    // Si nada más lo ha querido, Escape quita el aviso.
    if matches!(ev.key, rune::Key::Escape) && s.dialogo.is_none() && s.aviso.is_some() {
        s.cerrar_aviso();
        return true;
    }
    false
}
