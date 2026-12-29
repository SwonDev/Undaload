//! Descargas: lo que se añade, lo que baja y lo terminado, en una sola lista.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::idioma::text;
use rune::{Color, El, Shape, TextStyle, Transition, Tx, col, el, icon, row};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Progress, TextInput,
};
use undaload_engines::estadisticas::dia_de_aqui;
use undaload_engines::{EngineKind, EstadoDescarga};
use undaload_sources::texto::al_derecho;

use super::Lienzo;
use super::detalle;
use super::marea::{olita, tramar};
use super::piezas::{
    ANCHO_LISTA, Diana as _, ancho_panel, apagada, cabecera_en, con_ficha, cristal, cuerpo, dato,
    estado, estado_corto, letra_grande, leyendo, linea, margen, paso_de_la_ficha, principal,
    sin_verse, vacio, ver,
};
use super::{Turno, por_turnos};
use crate::biblioteca::Toque;
use crate::candado;
use crate::comprimidos::Juntas;
use crate::descarga::{self, Acceso, Frase, Hueco, Que, Tinte};
use crate::elegidas::{self, EnLaMano, Obra};
use crate::entregar;
use crate::formato;
use crate::icons;
use crate::lista::{Entrando, Puesto, Quieta, Segun};
use crate::novedades;
use crate::relevo;
use crate::runtime::{self, Orden};
use crate::state::{Alta, Fila, Grupo, MUESTRAS, Pantalla, Paso, Resultado, State, Tono};
use crate::vista::piezas::Dice as _;
use crate::vista::tira::{self, Cabida};
use crate::voz;

mod columnas;
mod orden;

/// Ancho de ventana a partir del cual caben los dos.
const DOS_COLUMNAS: f32 = 980.0;
/// A partir de este número de descargas se virtualizan las filas para mantener 60 fps.
const UMBRAL_VIRTUAL: usize = 80;
/// Con menos que esto la lista se ve casi entera: elegir un grupo no ahorra nada.
const MUCHAS: usize = 12;
/// Con más que esto se puede buscar en ella.
const PARA_BUSCAR: usize = 20;
/// Lo que ocupa la barra de lo elegido, con su aire.
pub(super) const BARRA: f32 = 74.0;
/// Clave del botón de más opciones de la barra de lo elegido.
pub(crate) const MAS_ELEGIDAS: &str = "elegidas-mas";
/// Y la del campo que busca en la lista.
pub(crate) const FILTRO: &str = "filtro-descargas";

pub fn pantalla(s: &State, l: &Lienzo) -> El {
    let r = crate::lista::reparto(s);
    // La de una novedad: un resultado, que aún no es una descarga.
    if let Some(nueva) = s.ficha() {
        if l.ancho < DOS_COLUMNAS {
            return super::buscar::ella_sola(s, l, nueva);
        }
        let ficha = super::buscar::detalle(s, l, nueva, false);
        paso_de_la_ficha(s, true);
        return con_ficha(s, l, ancho_panel(s, l), lista(s, l, &r), Some(ficha));
    }
    let abierta = s
        .descarga_abierta
        .as_ref()
        .and_then(|id| r.todas.iter().find(|f| f.id == *id));
    if let Some(abierta) = abierta
        && l.ancho < DOS_COLUMNAS
    {
        return detalle::columna(s, l, abierta, true, true);
    }
    let ficha = abierta.map(|abierta| {
        let falta = matches!(
            s.en_disco.get(&abierta.id),
            Some(undaload_engines::manager::EnDisco::Falta)
        );
        let sin_fila = r.filtro.is_some_and(|g| g != Grupo::de(abierta))
            || (r.solo_faltan && !falta)
            || (r.solo_con_error && !r.ensena(&abierta.id))
            || !r.filas.iter().any(|f| f.id == abierta.id);
        detalle::columna(s, l, abierta, false, sin_fila)
    });
    paso_de_la_ficha(s, ficha.is_some());
    if !vacia(s) {
        // Sin descargas lo que hay son resultados, que se arman de otra manera.
        s.recogida.que_corra();
    }
    con_ficha(s, l, ancho_panel(s, l), lista(s, l, &r), ficha)
}

/// Con el candado echado, que falta algo y cómo verlo. Sin decir cuántas ni de qué.
fn lo_tapado(s: &State, l: &Lienzo, se_ven: usize) -> Option<El> {
    let falta = candado::cerrado(s)
        && (crate::lista::a_la_vista(s).len() > se_ven
            || s.altas
                .iter()
                .any(|(clave, a)| !candado::deja_ver_el_alta(s, clave, a)));
    falta.then(|| {
        row()
            .key("descargas-tapadas")
            .w_full()
            .py(12.0)
            .gap(12.0)
            .items_center()
            .child(
                dato(l, t!("Hay algo más, guardado con Touch ID"))
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                Button::new(t!("Ver"))
                    .on_press(|s: &mut State| candado::pedir(s, candado::Para::Ver))
                    .build(&l.k)
                    .label(t!("Ver lo que está guardado con Touch ID"))
                    .key("ver-lo-tapado"),
            )
    })
}

/// Las que cumplen lo que se escribe en la lista, si se escribe algo.
fn buscadas(segun: &Segun) -> Rc<[Fila]> {
    let consulta = descarga::consulta::Consulta::leer(&segun.buscado);
    if consulta.vacia() {
        return Rc::clone(&segun.visibles);
    }
    segun
        .visibles
        .iter()
        .filter(|f| {
            consulta.cumple(&descarga::consulta::Mirada {
                f,
                falta: segun.faltan.contains(&f.id),
                propia: segun.propias.contains(&f.id),
                malware: segun.malware.contains(&f.id),
            })
        })
        .cloned()
        .collect()
}

/// Un renglón de los que se pueden elegir.
pub(crate) struct Visible {
    /// Su clave en la lista.
    pub clave: String,
    /// De qué descargas es: los trozos de un comprimido van juntos.
    pub ids: Vec<String>,
}

/// La clave del renglón en el que va una descarga, si se ve.
pub(crate) fn clave_de_fila(s: &State, id: &str) -> Option<String> {
    let suyo = |r: &Visible| r.ids.iter().any(|i| i == id);
    en_orden(s).into_iter().find(suyo).map(|r| r.clave)
}

/// Los renglones que se ven, en su orden y sin títulos.
pub(crate) fn en_orden(s: &State) -> Vec<Visible> {
    let r = crate::lista::reparto(s);
    let suyo = |i: &usize| r.filas[*i].id.clone();
    r.renglones
        .iter()
        .filter_map(|renglon| {
            let ids = match renglon {
                Renglon::Fila(i) => vec![suyo(i)],
                Renglon::Conjunto(j) => j.filas.iter().map(suyo).collect(),
                Renglon::Titulo { .. } | Renglon::Alta(_) => return None,
            };
            // Las que se están yendo se ven, pero ya no se pueden elegir.
            let ids: Vec<String> = ids
                .into_iter()
                .filter(|id| !s.tsunami.retiene_la_fila(id) && !s.yendose.se_va(id))
                .collect();
            (!ids.is_empty()).then(|| Visible {
                clave: renglon.clave(&r.filas),
                ids,
            })
        })
        .collect()
}

/// Lleva a lo que se ha tirado, con cuántas cosas hay. Se busca justo después de tirar algo: si no se ve el lateral, está
/// aquí.
fn papelera(s: &State, l: &Lienzo) -> El {
    let ir = |s: &mut State| crate::biblioteca::ir(s, crate::biblioteca::Sitio::Papelera);
    let hay = match s.biblioteca.papelera.len() {
        0 => {
            return IconButton::new(&icons::PAPELERA)
                .variant(IconButtonVariant::GhostMuted)
                .dice(t!("Ver la Papelera"))
                .on_press(ir)
                .build(&l.k)
                .key("ver-papelera");
        }
        n => n,
    };
    let dicho = match hay {
        1 => t!("Ver la Papelera: 1 archivo").to_owned(),
        n => tf!("Ver la Papelera: {} archivos", formato::cantidad(n as u64)),
    };
    let boton = Button::new(formato::cantidad(hay as u64))
        .icon(&icons::PAPELERA)
        .variant(ButtonVariant::Ghost)
        .on_press(ir)
        .build(&l.k);
    // El número acaba donde las equis de las filas.
    boton
        .mr(-7.0)
        .label(crate::idioma::dicho(dicho.clone()))
        .help(crate::idioma::dicho(dicho))
        .key("ver-papelera")
}

fn lista(s: &State, l: &Lienzo, r: &Rc<Reparto>) -> El {
    s.lista.caben_columnas.set(en_un_renglon(l));
    let todas = &r.todas;
    let (izquierda, _) = sitio(s, l);
    let (barra_ext, mut barra) = cabecera_en(l, t!("Descargas"), ANCHO_LISTA);
    if l.compacto {
        // En ancho, estos dos están en la barra superior.
        barra = barra
            .child(
                IconButton::new(&icons::COMPARTIR)
                    .variant(IconButtonVariant::GhostMuted)
                    .control_size(rune_kit::ControlSize::Large)
                    .dice(t!("Ir a Compartir"))
                    .on_press(|s: &mut State| s.ir_a(crate::state::Pantalla::Compartir))
                    .build(&l.k)
                    .key("compartir"),
            )
            .child(
                IconButton::new(&icons::MAS)
                    .variant(IconButtonVariant::GhostMuted)
                    .control_size(rune_kit::ControlSize::Large)
                    .dice(t!("Añadir una descarga"))
                    .on_press(|s: &mut State| runtime::abrir_anadir(s))
                    .build(&l.k)
                    .key("abrir-anadir"),
            );
    }
    if !l.compacto && se_busca(s, todas) {
        barra = barra.child(buscador(
            s,
            l,
            Some(
                l.k.text_size(if l.panel < 760.0 { 130.0 } else { 190.0 })
                    .min(l.panel * 0.4),
            ),
        ));
    }
    if let Some(carpeta) = s.entorno.descargas.clone() {
        barra = barra.child(
            IconButton::new(&icons::CARPETA)
                .variant(IconButtonVariant::GhostMuted)
                .dice(t!("Abrir la carpeta de descargas"))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    crate::entregar::abrir_carpeta(s, &carpeta, tx);
                })
                .build(&l.k)
                .key("abrir-carpeta"),
        );
    }
    // Con el lateral a la vista ya está ahí, con las que hay: dos veces sobra.
    if l.compacto || !s.lateral.is_open() {
        barra = barra.child(papelera(s, l));
    }
    let esta_vacia = vacia(s);
    let otra_vez = || {
        Button::new(t!("Reintentar"))
            .on_press(|s: &mut State| {
                s.entorno.volver_a_mirar();
                s.avisar(Tono::Bien, t!("Leyendo otra vez la lista"));
            })
            .build(&l.k)
            .label(t!("Volver a leer la lista de descargas"))
            .key("releer-descargas")
    };
    let contenido = if let (true, Some(motivo)) = (esta_vacia, &s.lista_fallo) {
        vacio(
            s,
            l,
            t!("No se ha podido leer tu lista de descargas"),
            &tf!(
                "Tus archivos siguen donde estaban: {}.",
                formato::minuscula(motivo)
            ),
            Some(otra_vez()),
        )
    } else if esta_vacia && s.sin_listar {
        leyendo(s, l, "descargas-leyendo", t!("Leyendo tus descargas"))
    } else if esta_vacia && let Some(suyo) = siguiendo(s, l) {
        // Sin nada que descargar todavía, lo que sale y lo que falta es lo que hay que ver.
        cuerpo(l, "lista-descargas")
            .pl(margen(l) + izquierda)
            .pb(24.0)
            .child(col().w_full().max_w(ANCHO_LISTA).children(suyo))
    } else if esta_vacia {
        vacio(
            s,
            l,
            t!("Aquí verás lo que descargues"),
            t!("Al terminar, cada descarga se analiza en busca de malware."),
            Some(
                row()
                    .gap(8.0)
                    .flex_wrap()
                    .justify_center()
                    .child(
                        Button::new(t!("Buscar algo"))
                            .control_size(ControlSize::Large)
                            .skin(principal(&l.k, &l.tk))
                            .on_press(|s: &mut State| s.pantalla = Pantalla::Buscar)
                            .build(&l.k)
                            .key("ir-a-buscar"),
                    )
                    .child(
                        Button::new(t!("Traer de otro programa…"))
                            .variant(ButtonVariant::Ghost)
                            .control_size(ControlSize::Large)
                            .on_press(crate::torrents::abrir_traer)
                            .build(&l.k)
                            .key("ir-a-traer"),
                    ),
            ),
        )
    } else {
        let mut lista = col().w_full().max_w(ANCHO_LISTA);
        let por_elegir = s.preferencias.interfaz == undaload_engines::rqbit::RED_POR_ELEGIR;
        if por_elegir {
            let dicho = t!("Todo espera a que digas si descargas por una VPN");
            lista = lista.child(aviso_de_la_lista(
                s,
                l,
                "sin-red-elegida",
                [dicho, t!("Todo espera")],
                Some(t!("Elegir la VPN")),
            ));
        }
        if let Some(motivo) = &s.lista_fallo {
            let dicho = tf!(
                "Esto es de hace un rato, y sin velocidades: {}",
                formato::minuscula(motivo)
            );
            lista = lista.child(super::piezas::percance(
                l,
                "descargas-sin-leer",
                dicho,
                [otra_vez()],
            ));
        }
        for (motor, motivo) in s.fallos_motor.iter().filter(|_| !por_elegir) {
            let entero = super::ajustes::sin_motor(*motor, motivo);
            // Con su VPN caída no hay nada que arreglar en la app, salvo que se use otra.
            let sin_vpn = *motor == EngineKind::Rqbit
                && !s.preferencias.interfaz.is_empty()
                && motivo.contains("no está conectada");
            let (dichos, salida) = if sin_vpn {
                let dicho = t!("Tu VPN está desconectada: los torrents esperan");
                ([dicho, t!("Sin tu VPN")], Some(t!("Elegir otra…")))
            } else {
                ([&*entero; 2], None)
            };
            let clave = format!("sin-motor-{motor:?}");
            let aviso = aviso_de_la_lista(s, l, &clave, dichos, salida);
            lista = lista.child(if sin_vpn {
                aviso.help(crate::idioma::dicho(entero))
            } else {
                aviso
            });
        }
        lista = lista
            .children(
                se_mueve_algo(s, todas)
                    .then(|| por_turnos(franja(s, l, todas), Turno::Aparta, s.oceano.quieto.get())),
            )
            .children(super::extensiones::medidores(s, l))
            .children(super::noche::apartado(s, l));
        if !s.estrenos.is_empty() {
            lista = lista.child(encabezado(
                l,
                t!("Obras nuevas"),
                l.tk.marea[1],
                s.estrenos.len().to_string(),
            ));
            lista = lista.child(
                col()
                    .w_full()
                    .children(s.estrenos.iter().map(|e| super::seguir::aviso(l, e))),
            );
        }
        lista = lista.children(siguiendo(s, l).into_iter().flatten());
        if !s.novedades.is_empty() {
            lista = lista.child(encabezado(
                l,
                t!("Novedades"; "de lo que sigues"),
                l.tk.marea[1],
                s.novedades.len().to_string(),
            ));
            let caben = if s.apuntes.todas {
                s.novedades.len()
            } else {
                novedades::A_LA_VISTA
            };
            lista = lista
                .children(super::resultados::leyenda(l, s.novedades.iter()))
                // Con la ficha y sin ella llevan otras columnas: si corrieran, sus botones cruzarían por encima de las cifras.
                .child(
                    s.recogida.fija(
                        col()
                            .w_full()
                            .children(s.novedades.iter().take(caben).map(|r| novedad(s, l, r))),
                    ),
                )
                .children(las_demas_novedades(l, s.novedades.len(), caben));
        }
        lista = lista
            .children(
                (l.compacto && se_busca(s, todas))
                    .then(|| row().w_full().pt(16.0).child(buscador(s, l, None))),
            )
            .children(elegir_grupo(s, l, r));
        if r.filas.is_empty() && !todas.is_empty() {
            lista = lista.child(
                dato(l, t!("Ninguna coincide"))
                    .key("ninguna-asi")
                    .role("status")
                    .py(24.0),
            );
        }
        lista = lista.children(lo_tapado(s, l, todas.len())).children(
            (columnas::puestas(s, l) && !r.filas.is_empty()).then(|| columnas::cabeceras(s, l)),
        );
        if r.filas.len() > UMBRAL_VIRTUAL {
            let lienzo = l.clone();
            let (claves, suyo) = (Rc::clone(r), Rc::clone(r));
            lista = lista.child(
                col()
                    .w_full()
                    .growth(rune::GrowthSpec::default())
                    .virtual_rows(
                        r.renglones.len(),
                        if columnas::puestas(s, l) {
                            columnas::alto(l)
                        } else {
                            l.fila(72.0)
                        },
                        move |_: &State, i| claves.renglones[i].clave(&claves.filas).into(),
                        move |s: &State, i| renglon(s, &lienzo, &suyo, i),
                    )
                    // Con el mismo reparto las claves son las mismas: no hay que pedir las mil.
                    .virtual_rows_version(r.vuelta),
            );
        } else {
            let quieto = s.oceano.quieto.get();
            // Al entrar en la sección van con ella; solo espera la que llega a una lista ya puesta.
            let puesta = s.lista_puesta.replace(true);
            lista = lista.children((0..r.renglones.len()).map(|i| {
                let fila = renglon(s, l, r, i);
                if puesta {
                    por_turnos(fila, Turno::Aparta, quieto)
                } else {
                    fila.transition(Transition::none())
                }
            }));
        }
        cuerpo(l, "lista-descargas")
            .role("list")
            .label(t!("Descargas"))
            .pl(margen(l) + izquierda)
            .pb(24.0)
            .child(lista.children(
                historial(s, l).map(|h| por_turnos(h, Turno::Aparta, s.oceano.quieto.get())),
            ))
    };
    let barra_eleg = barra_de_elegidas(s, l, todas);
    let pie_eleg = if barra_eleg.is_some() { BARRA } else { 0.0 };
    col()
        .w_full()
        .h_full()
        .child(
            barra_ext
                .justify_start()
                .pl(margen(l) + izquierda)
                .child(barra),
        )
        .child(por_turnos(
            col()
                .key(if esta_vacia {
                    "sin-descargas"
                } else {
                    "con-descargas"
                })
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .pb(pie_eleg)
                .child(contenido),
            Turno::Releva,
            s.oceano.quieto.get(),
        ))
        .children(barra_eleg)
}

/// Donde no hay lateral, lo que sale y lo que falta de lo que se sigue.
fn siguiendo(s: &State, l: &Lienzo) -> Option<[El; 2]> {
    let (cuantas, filas) = super::siguiendo::sin_lateral(s, l)?;
    let cuantas = cuantas.to_string();
    Some([
        encabezado(l, t!("Siguiendo"), l.tk.marea[1], cuantas),
        col().key("siguiendo").w_full().children(filas),
    ])
}

/// ¿Son tantas como para buscar entre ellas? Con pocas se ven todas, salvo que se esté buscando o se haya pedido.
pub(crate) fn se_busca(s: &State, todas: &[Fila]) -> bool {
    todas.len() > PARA_BUSCAR || s.busca_en_descargas || !s.filtro_descargas.text.trim().is_empty()
}

/// Buscar en una lista larga.
fn buscador(s: &State, l: &Lienzo, ancho: Option<f32>) -> El {
    let campo = TextInput::new(&s.filtro_descargas)
        .label(t!("Buscar en Descargas"))
        .placeholder(super::piezas::ayuda(t!("Filtrar aquí")))
        .width(ancho)
        .on_edit(|s: &mut State| &mut s.filtro_descargas)
        .build(&l.k);
    let mas = t!("También: estado:, tipo:, motor:, ext:, tamaño:>1gb, -texto o |");
    super::campo::de_aqui(s, campo, FILTRO, &s.filtro_descargas, Some(mas))
}

/// Uno de los botones de la barra de lo elegido. Sin sitio, solo su dibujo.
pub(super) fn boton_de_la_barra(
    v: &Lienzo,
    estrecha: bool,
    clave: &'static str,
    nombre: &'static str,
    icono: &'static rune::Icon,
    hacer: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    if estrecha {
        IconButton::new(icono)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Large)
            .dice(tf!("{nombre} lo elegido"))
            .on_press(hacer)
            .build(&v.k)
    } else {
        Button::new(crate::idioma::dicho(nombre))
            .icon(icono)
            .variant(ButtonVariant::Ghost)
            .on_press(hacer)
            .build(&v.k)
            .label(crate::idioma::dicho(tf!("{nombre} lo elegido")))
    }
    .key(clave)
}

/// La barra de lo elegido, sobre su lista: cuántos son, lo que se puede hacer con ellos y soltarlos. Al estrecharse o
/// ensancharse cambia entera lo de dentro: si cada botón fuera a su sitio con su nombre, se pisarían por el camino.
pub(super) fn barra_de_lo_elegido(
    s: &State,
    v: &Lienzo,
    estrecha: bool,
    cuantos: String,
    dicho: String,
    botones: Vec<El>,
    soltar: impl Fn(&mut State) + 'static,
) -> El {
    let soltar = IconButton::new(&icons::QUITAR)
        .variant(IconButtonVariant::GhostMuted)
        .dice(t!("Soltar lo elegido (Esc)"))
        .on_press(soltar)
        .build(&v.k)
        .key("elegidas-soltar");
    let dentro = row()
        .key(if estrecha {
            "elegidas-sin-nombres"
        } else {
            "elegidas-con-nombres"
        })
        .gap(4.0)
        .items_center()
        .child(
            text(cuantos)
                .key("elegidas-cuenta")
                .label(crate::idioma::dicho(dicho))
                .font(v.k.ty.ui_medium)
                .font_features([(*b"tnum", 1)])
                .color(v.tk.tinta[0])
                .pr(8.0),
        )
        .children(botones)
        .child(soltar);
    let barra = cristal(
        v,
        row()
            .h(46.0)
            .pl(16.0)
            .pr(8.0)
            .items_center()
            .child(por_turnos(dentro, Turno::Releva, s.oceano.quieto.get())),
    )
    .role("toolbar")
    .label(t!("Lo elegido"));
    por_turnos(
        row()
            .key("barra-de-elegidas")
            .pin(Some(0.0), None, Some(0.0), Some(18.0))
            .justify_center()
            .child(barra),
        Turno::Aupa,
        true,
    )
}

/// Lo que se puede hacer con lo elegido, sobre la lista.
fn barra_de_elegidas(s: &State, l: &Lienzo, todas: &[Fila]) -> Option<El> {
    if !s.elegidas.hay() {
        return None;
    }
    let v = &l.en_vidrio();
    let filas: Vec<&Fila> = todas.iter().filter(|f| s.elegidas.tiene(&f.id)).collect();
    let bytes: u64 = filas.iter().filter_map(|f| f.tamano).sum();
    let estrecha = l.panel < 700.0 || s.descarga_abierta.is_some() && l.panel < 1100.0;
    let boton = |obra: Obra, icono: &'static rune::Icon| {
        let nombre = obra.nombre().trim_end_matches('…');
        let hacer = move |s: &mut State, tx: &mut Tx| elegidas::hacer(s, obra, tx);
        elegidas::alguna_admite(s, &filas, obra)
            .then(|| boton_de_la_barra(v, estrecha, obra.clave(), nombre, icono, hacer))
    };
    let mas = IconButton::new(&icons::MAS_OPCIONES)
        .variant(IconButtonVariant::Ghost)
        .dice(t!("Más opciones para lo elegido"))
        .on_press(|s: &mut State, tx: &mut Tx| elegidas::abrir_menu(s, MAS_ELEGIDAS, tx))
        .build(&v.k)
        .key(MAS_ELEGIDAS);
    let dicho = elegidas::cuenta(filas.len());
    let cuantas = if estrecha {
        formato::cantidad(filas.len() as u64)
    } else {
        format!("{dicho} · {}", formato::tamano(bytes))
    };
    let botones = [
        boton(Obra::Pausar, &icons::PAUSAR),
        boton(Obra::Seguir, &icons::SEGUIR),
        boton(Obra::Primeras, &icons::PRIMERO),
        boton(Obra::Quitar, &icons::PAPELERA),
        Some(mas),
    ];
    let botones = botones.into_iter().flatten().collect();
    let soltar = |s: &mut State| {
        elegidas::soltar(s);
    };
    Some(barra_de_lo_elegido(
        s, v, estrecha, cuantas, dicho, botones, soltar,
    ))
}

/// Dónde va la lista dentro de su sitio y lo que mide: cuánto se aparta del margen y su anchura.
/// Con la ficha al lado se queda donde estaba mientras quepa; si no, se arrima lo justo.
fn sitio(s: &State, l: &Lienzo) -> (f32, f32) {
    let panel = ancho_panel(s, l) - 2.0 * margen(l);
    let hay_ficha = s.descarga_abierta.is_some() || s.ficha().is_some();
    let libre = if hay_ficha && l.ancho >= DOS_COLUMNAS {
        panel - s.ancho_detalle
    } else {
        panel
    };
    let ancho = libre.min(ANCHO_LISTA);
    let centrada = ((panel - ANCHO_LISTA) / 2.0).max(0.0);
    (centrada.min(libre - ancho), ancho)
}

/// Con sitio para la ficha al lado, abrirla no puede mover la fila que se ha pulsado: cada una mide lo
/// mismo con ficha y sin ella, y lo que se cuenta de ella va siempre en un renglón. Un aviso no se corta: se dice con
/// menos palabras.
fn en_un_renglon(l: &Lienzo) -> bool {
    l.ancho >= DOS_COLUMNAS
}

/// Lo que hay que saber de toda la lista, encima de ella, y con qué botón se arregla. Donde la ficha se abre al lado va en un
/// renglón con ficha y sin ella: si creciera al estrecharse, bajarían todas las filas. De `dichos` va el primero que quepa,
/// y entero se lee siempre al dejar el puntero encima y en alto.
fn aviso_de_la_lista(
    s: &State,
    l: &Lienzo,
    clave: &str,
    dichos: [&str; 2],
    salida: Option<&'static str>,
) -> El {
    let boton = salida.map(|nombre| elegir_vpn(l, nombre));
    let [entero, corto] = dichos;
    if !en_un_renglon(l) {
        return super::piezas::percance(l, clave, entero.to_owned(), boton);
    }
    let del_boton = salida.map_or(0.0, |nombre| lo_que_ocupa_un_boton(l, nombre));
    // El icono y lo que lo separa de la frase.
    let queda = sitio(s, l).1 - del_boton - l.k.text_size(22.0);
    let cabe = mide(&crate::idioma::dicho(entero), l.k.ty.text_small) <= queda;
    let dicho = if cabe { entero } else { corto };
    row()
        .key(clave.to_owned())
        .role("alert")
        .label(crate::idioma::dicho(entero))
        .w_full()
        .py(8.0)
        .gap(8.0)
        .items_center()
        .child(
            estado_corto(l, &icons::ALERTA, dicho, l.tk.warn)
                .grow(1.0)
                .flex_basis(0.0)
                .help(crate::idioma::dicho(entero)),
        )
        .children(boton)
}

/// En una lista estrecha no cabe todo en una línea.
fn apretada(s: &State, l: &Lienzo) -> bool {
    sitio(s, l).1 < 560.0
}

/// Lo que se pinta en cada renglón de la lista.
#[derive(Clone)]
enum Renglon {
    /// El título de un grupo: cuántas lleva, cuántas de ellas esperan turno y cuántas han fallado.
    Titulo {
        grupo: Grupo,
        cuantas: usize,
        en_cola: usize,
        fallidas: usize,
    },
    /// Una que el motor aún no ha aceptado, por su clave.
    Alta(String),
    /// Una descarga, por su posición.
    Fila(usize),
    /// Los trozos de un comprimido, cada uno en su descarga.
    Conjunto(Juntas),
}

impl Renglon {
    fn clave(&self, filas: &[Fila]) -> String {
        match self {
            Self::Titulo { grupo, .. } => format!("renglon-{}", grupo.nombre()),
            Self::Alta(clave) => format!("renglon-alta-{clave}"),
            Self::Fila(i) => format!("renglon-{}", filas[*i].id),
            Self::Conjunto(j) => format!("renglon-de-{}", j.nombre),
        }
    }
}

/// La lista ya repartida: lo que va en cada renglón y lo que hay que saber de todas para pintar uno.
pub(crate) struct Reparto {
    /// Distinta en cada uno.
    vuelta: u64,
    /// Las que se pueden enseñar, también las que no llevan lo que se busca.
    todas: Rc<[Fila]>,
    /// Las que se enseñan.
    filas: Rc<[Fila]>,
    /// Cuántos renglones tiene cada grupo, se enseñe o no.
    cuantos: [usize; 3],
    /// Cuántas de las visibles no tienen su archivo en el disco.
    faltan: usize,
    /// El único grupo que se enseña, si se ha elegido.
    filtro: Option<Grupo>,
    /// Si se enseñan solo las que no tienen su archivo en el disco.
    solo_faltan: bool,
    /// Se enseñan solo las que tienen un error.
    pub(crate) solo_con_error: bool,
    renglones: Vec<Renglon>,
    parecidas: Parecidas,
}

impl Reparto {
    pub(crate) fn nuevo(segun: &Segun) -> Self {
        static VUELTA: AtomicU64 = AtomicU64::new(0);
        let filas = buscadas(segun);
        let grupos = repartir(&segun.altas, &filas, segun.quieta.as_ref());
        let cuantos = grupos.each_ref().map(Vec::len);
        let faltan = filas
            .iter()
            .filter(|f| segun.faltan.contains(&f.id))
            .count();
        // Si no queda ninguna con error, se ven todas.
        let solo_con_error = segun.solo_con_error
            && Grupo::TODOS.into_iter().zip(&grupos).any(|(de, suyos)| {
                let mal = |r: &Renglon| con_error(r, de, &segun.propias, &filas);
                suyos.iter().any(mal)
            });
        let solo_faltan = segun.solo_faltan && faltan > 0 && !solo_con_error;
        // Mientras se pueda cambiar y tenga algo: si no, se ven todos.
        let filtro = (!solo_faltan && !solo_con_error)
            .then_some(segun.grupo)
            .flatten()
            .filter(|g| se_elige(cuantos) && cuantos[*g as usize] > 0);
        let cuales_faltan = solo_faltan.then_some(&segun.faltan);
        let mut renglones = en_renglones(&segun.propias, grupos, &filas, filtro, cuales_faltan);
        if solo_con_error {
            renglones = solo_los_errores(renglones, &segun.propias, &filas);
        }
        if segun.orden.0 != crate::lista::Orden::Estado {
            // Con solo unas pocas elegidas, el título de su grupo es por donde se vuelve a todas.
            if !solo_con_error && !solo_faltan {
                renglones.retain(|r| !matches!(r, Renglon::Titulo { .. }));
            }
            for tramo in renglones.split_mut(|r| matches!(r, Renglon::Titulo { .. })) {
                orden::ordenar(tramo, &filas, segun);
            }
        }
        Self {
            vuelta: VUELTA.fetch_add(1, Ordering::Relaxed),
            todas: Rc::clone(&segun.visibles),
            cuantos,
            faltan,
            filtro,
            solo_faltan,
            solo_con_error,
            renglones,
            parecidas: Parecidas::entre(&filas),
            filas,
        }
    }

    /// Las claves de sus renglones, en su orden.
    pub(crate) fn claves(&self) -> Vec<String> {
        self.renglones
            .iter()
            .map(|r| r.clave(&self.filas))
            .collect()
    }

    /// Dónde está esa descarga. Nada si no se ve o va dentro de otra.
    pub(crate) fn puesto(&self, id: &str) -> Option<Puesto> {
        let mut en = None;
        for r in &self.renglones {
            match (r, &mut en) {
                (Renglon::Titulo { grupo, .. }, _) => {
                    en = Some(Puesto {
                        grupo: *grupo,
                        delante: 0,
                    });
                }
                (Renglon::Fila(i), Some(_)) if self.filas[*i].id == id => return en,
                (_, Some(puesto)) => puesto.delante += 1,
                (_, None) => {}
            }
        }
        None
    }

    /// ¿Tiene esa descarga su renglón?
    fn ensena(&self, id: &str) -> bool {
        self.renglones.iter().any(|r| match r {
            Renglon::Fila(i) => self.filas[*i].id == id,
            Renglon::Conjunto(j) => j.filas.iter().any(|i| self.filas[*i].id == id),
            Renglon::Titulo { .. } | Renglon::Alta(_) => false,
        })
    }
}

/// Cada cosa en su grupo, en el orden de [`Grupo::TODOS`].
fn repartir(
    altas: &[(String, Entrando)],
    filas: &[Fila],
    quieta: Option<&Quieta>,
) -> [Vec<Renglon>; 3] {
    let mut sujeta = None;
    let mut grupos: [Vec<Renglon>; 3] = Default::default();
    for (clave, como) in altas {
        let grupo = match como {
            Entrando::Entra => Grupo::EnMarcha,
            Entrando::Falla => Grupo::Paradas,
            Entrando::Sigue => continue,
        };
        grupos[grupo as usize].push(Renglon::Alta(clave.clone()));
    }
    let juntas = crate::comprimidos::juntar(filas);
    let mut suya = vec![None; filas.len()];
    for (cual, j) in juntas.iter().enumerate() {
        j.filas.iter().for_each(|i| suya[*i] = Some(cual));
    }
    for (i, fila) in filas.iter().enumerate() {
        match suya[i].map(|cual| &juntas[cual]) {
            None => match quieta.and_then(|q| q.puesto_de(fila)) {
                Some(puesto) => sujeta = Some((puesto, i)),
                None => grupos[Grupo::de(fila) as usize].push(Renglon::Fila(i)),
            },
            // Van todos donde el que menos avanzado va, que es el que los hace esperar.
            Some(j) if j.filas.iter().min() == Some(&i) => {
                let grupo = j.filas.iter().map(|i| Grupo::de(&filas[*i]) as usize).min();
                grupos[grupo.unwrap_or(0)].push(Renglon::Conjunto(j.clone()));
            }
            Some(_) => {}
        }
    }
    if let Some((puesto, i)) = sujeta {
        let suyo = &mut grupos[puesto.grupo as usize];
        suyo.insert(puesto.delante.min(suyo.len()), Renglon::Fila(i));
    }
    // Pueden pasar días así: detrás de lo que sí baja.
    let siguen = altas.iter().filter(|(_, como)| *como == Entrando::Sigue);
    grupos[Grupo::EnMarcha as usize].extend(siguen.map(|(k, _)| Renglon::Alta(k.clone())));
    grupos
}

/// ¿Son tantas, y de tantas clases, como para elegir qué grupo se ve?
fn se_elige(cuantos: [usize; 3]) -> bool {
    cuantos.iter().sum::<usize>() >= MUCHAS && cuantos.iter().filter(|n| **n > 0).count() > 1
}

/// Todos los grupos seguidos, con su título, o uno solo si se ha elegido.
fn en_renglones(
    propias: &HashSet<String>,
    grupos: [Vec<Renglon>; 3],
    filas: &[Fila],
    filtro: Option<Grupo>,
    faltan: Option<&HashSet<String>>,
) -> Vec<Renglon> {
    let mut lista = Vec::new();
    for (grupo, mut suyos) in Grupo::TODOS.into_iter().zip(grupos) {
        if let Some(faltan) = faltan {
            suyos.retain(|r| match r {
                Renglon::Fila(i) => faltan.contains(&filas[*i].id),
                Renglon::Conjunto(j) => j.filas.iter().any(|i| faltan.contains(&filas[*i].id)),
                Renglon::Alta(_) | Renglon::Titulo { .. } => false,
            });
        }
        if suyos.is_empty() || filtro.is_some_and(|f| f != grupo) {
            continue;
        }
        let fallidas = suyos
            .iter()
            .filter(|r| con_error(r, grupo, propias, filas))
            .count();
        let espera = |i: &usize| filas[*i].estado == EstadoDescarga::EnCola;
        let en_cola = suyos
            .iter()
            .filter(|r| match r {
                Renglon::Fila(i) => espera(i),
                Renglon::Conjunto(j) => j.filas.iter().all(espera),
                Renglon::Alta(_) | Renglon::Titulo { .. } => false,
            })
            .count();
        lista.push(Renglon::Titulo {
            grupo,
            cuantas: suyos.len(),
            en_cola,
            fallidas,
        });
        lista.extend(suyos);
    }
    lista
}

fn con_error(r: &Renglon, grupo: Grupo, propias: &HashSet<String>, filas: &[Fila]) -> bool {
    match r {
        // Un alta parada es siempre un fallo.
        Renglon::Alta(_) => grupo == Grupo::Paradas,
        // Que lo suyo haya cambiado no es un error.
        Renglon::Fila(i) => {
            filas[*i].estado == EstadoDescarga::Error && !propias.contains(&filas[*i].id)
        }
        Renglon::Conjunto(j) => j
            .filas
            .iter()
            .any(|i| filas[*i].estado == EstadoDescarga::Error),
        Renglon::Titulo { .. } => false,
    }
}

/// De todos los renglones, los que tienen un error, con el título de su grupo.
fn solo_los_errores(
    renglones: Vec<Renglon>,
    propias: &HashSet<String>,
    filas: &[Fila],
) -> Vec<Renglon> {
    let mut de = Grupo::EnMarcha;
    renglones
        .into_iter()
        .filter(|r| match r {
            Renglon::Titulo {
                grupo, fallidas, ..
            } => {
                de = *grupo;
                *fallidas > 0
            }
            r => con_error(r, de, propias, filas),
        })
        .collect()
}

/// Quedarse con un solo grupo cuando la lista es larga, o con las que no tienen archivo.
fn elegir_grupo(s: &State, l: &Lienzo, r: &Reparto) -> Option<El> {
    textos! { const QUE_SE_VE: &str = t!("Qué descargas se ven"); }
    let (cuantos, faltan) = (r.cuantos, r.faltan);
    let por_grupo = se_elige(cuantos);
    let gustos = &s.preferencias.lista_descargas;
    if !por_grupo && faltan == 0 {
        // Con pocas se ven todas de una vez. Si no van como siempre, se dice cómo; en columnas ya lo dicen las suyas.
        let se_dice = gustos.orden != crate::lista::Orden::Estado && !columnas::puestas(s, l);
        let fila = || row().w_full().pt(16.0).justify_end();
        return se_dice.then(|| fila().key("solo-el-orden").child(como_se_ordena(s, l)));
    }
    let llenos: Vec<Grupo> = if por_grupo {
        Grupo::TODOS
            .into_iter()
            .filter(|g| cuantos[*g as usize] > 0)
            .collect()
    } else {
        Vec::new()
    };
    let total: usize = cuantos.iter().sum();
    let con_cuenta = |nombre: &str, n: usize| format!("{nombre} {}", formato::cantidad(n as u64));
    // Con algo escrito, la cuenta es la de lo que coincide.
    let filtrando = !s.filtro_descargas.text.trim().is_empty();
    let mut nombres = vec![con_cuenta(
        if filtrando {
            t!("Coinciden")
        } else {
            t!("Todas")
        },
        total,
    )];
    nombres.extend(
        llenos
            .iter()
            .map(|g| con_cuenta(g.nombre(), cuantos[*g as usize])),
    );
    let indice_faltan = (faltan > 0).then(|| {
        nombres.push(con_cuenta(t!("Faltan archivos"), faltan));
        nombres.len() - 1
    });
    let puesto = match r.filtro {
        // Con solo los errores no se ve ningún grupo entero, y «Todas» es cómo volver.
        _ if r.solo_con_error => None,
        _ if r.solo_faltan => indice_faltan,
        None => Some(0),
        Some(f) => llenos.iter().position(|g| *g == f).map(|i| i + 1),
    };
    let elegir = move |s: &mut State, i: usize| {
        s.solo_con_error = false;
        if indice_faltan == Some(i) {
            s.grupo = None;
            s.solo_faltan = true;
        } else {
            s.solo_faltan = false;
            s.grupo = i.checked_sub(1).and_then(|i| llenos.get(i).copied());
        }
    };
    let caja = row()
        .key("elegir-grupo")
        .w_full()
        .pt(16.0)
        .gap(8.0)
        .items_center()
        .justify_between();
    let nombres: Vec<&str> = nombres.iter().map(String::as_str).collect();
    let del_boton = 8.0 + lo_que_ocupa_ordenar(s, l);
    let ancho = (sitio(s, l).1 - del_boton).min(l.k.text_size(540.0));
    let grupos = tira::elegir(
        l,
        *QUE_SE_VE,
        &nombres,
        None,
        puesto,
        Cabida::Todo(ancho),
        move |s, i, _| elegir(s, i),
    );
    Some(
        caja.child(el().w(ancho).child(grupos))
            .child(como_se_ordena(s, l)),
    )
}

/// En estrecho va solo su dibujo.
fn lo_que_ocupa_ordenar(s: &State, l: &Lienzo) -> f32 {
    if l.compacto {
        return l.k.text_size(28.0);
    }
    let puesto = s.preferencias.lista_descargas.orden.nombre();
    mide(&crate::idioma::dicho(puesto), l.k.ty.ui_medium) + l.k.text_size(44.0)
}

/// Dice cómo está ordenada la lista y lo cambia, con el mismo menú que el fondo: como en la Biblioteca.
fn como_se_ordena(s: &State, l: &Lienzo) -> El {
    let puesto = s.preferencias.lista_descargas.orden.nombre();
    let dicho = tf!("Ordenado por {}", formato::minuscula(puesto));
    let abrir = |s: &mut State, tx: &mut Tx| {
        crate::menus::abrir(
            s,
            crate::menus::Sobre::OrdenDeDescargas,
            "orden-descargas",
            tx,
        );
    };
    if l.compacto {
        return boton(&icons::ORDENAR, &dicho)
            .on_press(abrir)
            .build(&l.k)
            .key("orden-descargas");
    }
    Button::new(crate::idioma::dicho(puesto))
        .icon(&icons::ORDENAR)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .on_press(abrir)
        .build(&l.k)
        .label(crate::idioma::dicho(dicho))
        .key("orden-descargas")
}

fn renglon(s: &State, l: &Lienzo, r: &Reparto, i: usize) -> El {
    let (filas, parecidas, renglones) = (&r.filas, &r.parecidas, &r.renglones);
    let elegida = |r: &Renglon| match r {
        Renglon::Fila(i) => s.descarga_abierta.as_ref() == Some(&filas[*i].id),
        Renglon::Conjunto(j) => j
            .filas
            .iter()
            .any(|i| s.descarga_abierta.as_ref() == Some(&filas[*i].id)),
        Renglon::Titulo { .. } | Renglon::Alta(_) => false,
    };
    let este = &renglones[i];
    let raya = match i.checked_sub(1).map(|i| &renglones[i]) {
        None | Some(Renglon::Titulo { .. }) => None,
        // La placa elegida no pisa ni toca las rayas de arriba ni de abajo.
        Some(anterior) if elegida(anterior) || elegida(este) => Some(el().w_full().h(1.0)),
        Some(_) => Some(linea(l)),
    };
    let (raya, contenido) = match este {
        Renglon::Titulo {
            grupo,
            cuantas,
            en_cola,
            fallidas,
        } => {
            let cuentas = [*cuantas, *en_cola, *fallidas];
            (None, encabezado_de(l, *grupo, cuentas, r.solo_con_error))
        }
        Renglon::Alta(clave) => (
            raya,
            s.altas
                .get(clave)
                .map_or_else(el, |alta| fila_alta(s, l, clave, alta)),
        ),
        Renglon::Fila(i) if columnas::puestas(s, l) => {
            (raya, columnas::fila(s, l, filas, parecidas, &filas[*i]))
        }
        Renglon::Fila(i) => (raya, fila_descarga(s, l, filas, parecidas, &filas[*i])),
        Renglon::Conjunto(j) => (
            raya,
            super::comprimidos::conjunto(s, l, filas, parecidas, j),
        ),
    };
    let suya = match este {
        Renglon::Fila(i) => s.tsunami.se_lleva_la_descarga([filas[*i].id.as_str()]),
        Renglon::Conjunto(j) => {
            let suyas = j.filas.iter().map(|i| filas[*i].id.as_str());
            s.tsunami.se_lleva_la_descarga(suyas)
        }
        Renglon::Titulo { .. } | Renglon::Alta(_) => None,
    };
    // La que se lleva en la mano se queda en su sitio, a media luz, hasta que se suelta. Lo de dentro, y no el renglón: al
    // soltarla, su placa tapa ya del todo lo que tiene debajo.
    let contenido = match este {
        Renglon::Fila(i) if s.elegidas.se_lleva(&filas[*i].id) => contenido.opacity(EN_LA_MANO),
        _ => contenido,
    };
    let se_va = match este {
        Renglon::Fila(i) => {
            let id = &filas[*i].id;
            s.yendose.se_va(id) || crate::lista::sujeta_ya_quitada(s, id)
        }
        Renglon::Conjunto(j) => j.filas.iter().all(|i| s.yendose.se_va(&filas[*i].id)),
        Renglon::Titulo { .. } | Renglon::Alta(_) => false,
    };
    // Lo de dentro, y no el renglón: apagado también tiene que saber si el puntero sigue encima.
    let renglon = col()
        .key(este.clave(filas))
        .w_full()
        .children(raya.map(|r| apagada(r, se_va)))
        .child(apagada(contenido, se_va));
    let renglon = match este {
        Renglon::Fila(i) => bajo_el_puntero(renglon, &filas[*i].id),
        _ => renglon,
    };
    let borde = margen(l) + sitio(s, l).0;
    let esquina = suya
        .as_ref()
        .and_then(|_| s.tsunami.esquina([este.clave(filas)]));
    let renglon = super::tsunami::arrastrar(s, l, renglon, suya, Some(borde), esquina, false);
    // La que cambia de grupo pasa por encima de las demás sin dejar que se lean a través.
    match este {
        Renglon::Fila(i) if se_muda(s, &filas[*i]) => renglon
            .paint_order(1)
            .backdrop_blur(24.0)
            .fill(l.tk.cristal()),
        _ => renglon,
    }
}

/// Sabe si tiene el puntero encima, y si se mueve: la que se pausa o se quita así no se va de debajo de él.
fn bajo_el_puntero(renglon: El, id: &str) -> El {
    let suya = id.to_owned();
    renglon
        .on_hover_change(move |s: &mut State, dentro, tx: &mut Tx| {
            if crate::lista::anda_el_puntero(s, &suya, dentro, tx.clock()) {
                tx.animated();
            } else {
                tx.live_only();
            }
        })
        .on_pointer_move_local(|s: &mut State, _, tx: &mut Tx| {
            crate::lista::se_mueve_el_puntero(s, tx.clock());
            tx.live_only();
        })
}

/// La luz que le queda a una fila mientras se lleva a otro sitio.
const EN_LA_MANO: f32 = 0.36;

/// ¿Va esta descarga camino de otro grupo, o del puesto en que se ha soltado?
fn se_muda(s: &State, f: &Fila) -> bool {
    if crate::lista::sujeta(s, &f.id) {
        return false;
    }
    let ahora = Grupo::de(f);
    let mut mudanzas = s.mudanzas.borrow_mut();
    let (grupo, paso) = mudanzas
        .entry(f.id.clone())
        .or_insert((ahora, Paso::Quieto));
    if *grupo != ahora {
        (*grupo, *paso) = (ahora, Paso::Sale);
    }
    paso.en_curso()
}

/// `cuentas`: cuántas son, cuántas esperan en la cola y cuántas han fallado.
fn encabezado_de(
    l: &Lienzo,
    grupo: Grupo,
    [cuantas, en_cola, fallidas]: [usize; 3],
    solo_con_error: bool,
) -> El {
    let color = match grupo {
        Grupo::EnMarcha => l.tk.accent,
        Grupo::Paradas => l.tk.warn,
        Grupo::Terminadas => l.tk.ok,
    };
    let esperan = formato::cantidad(en_cola as u64);
    // Las que esperan no están en marcha: cada una se cuenta una vez.
    let (nombre, cuantas) = match (cuantas.saturating_sub(en_cola), en_cola) {
        (todas, 0) => (grupo.nombre().to_owned(), formato::cantidad(todas as u64)),
        (0, _) => (tf!("{} en cola", esperan), String::new()),
        (van, _) => (
            tf!("{} en marcha", formato::cantidad(van as u64)),
            tf!(" · {} en cola", esperan).trim_start().to_owned(),
        ),
    };
    // Se oye de una vez, «En marcha, 3», y no un título y, más allá, un tres.
    let entero = match cuantas.trim_start_matches("· ") {
        "" => nombre.clone(),
        dichas => format!("{nombre}, {dichas}"),
    };
    let dato_fijo = |que: String| dato(l, que).font_features([(*b"tnum", 1)]).a11y_hidden();
    // La cuenta es siempre la misma pieza: así, al arreglarse el último, no se ve la de antes debajo de la nueva.
    let cuenta = row()
        .key("cuenta")
        .gap(4.0)
        .items_center()
        .children((!cuantas.is_empty()).then(|| dato_fijo(cuantas).key("cuantas")));
    let titulo = [grupo.nombre(), &nombre];
    if fallidas == 0 {
        return encabezado_con(l, titulo, entero, color, cuenta);
    }
    let dicho = tf!("{} con error", formato::cantidad(fallidas as u64));
    let nombre = if solo_con_error {
        tf!("{dicho}: volver a ver todas")
    } else {
        tf!("{dicho}: ver solo esas")
    };
    let mut errores = row()
        .key(format!("con-error-{}", grupo.nombre()))
        .role("button")
        .label(crate::idioma::dicho(nombre))
        .checked(solo_con_error)
        .diana()
        .px(6.0)
        // Sin fondo, se arrima a su punto; con él, lo pisaría.
        .mx(if solo_con_error { 0.0 } else { -6.0 })
        .gap(4.0)
        .items_center()
        .radius(l.tk.r_chip)
        .hover_fill(l.tk.fill[1])
        .on_press(|s: &mut State| s.solo_con_error = !s.solo_con_error)
        // Con el peso de lo que se pulsa.
        .child(
            text(dicho)
                .font(l.k.ty.text_small_medium)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[1]),
        );
    if solo_con_error {
        errores = errores
            .fill(l.tk.fill[2])
            .child(icon(&icons::QUITAR, 10.0).color(l.tk.tinta[1]));
    }
    encabezado_con(
        l,
        titulo,
        entero,
        color,
        cuenta
            .child(dato_fijo("·".to_owned()).key("punto"))
            .child(errores),
    )
}

/// Lo que mide la columna del mejor día.
const ALTO_DIAS: f32 = 72.0;

/// El contorno de una columna, con las esquinas de tres puntos.
fn redondeado(x: f32, y: f32, ancho: f32, alto: f32) -> Vec<[f32; 2]> {
    let r = 3.0_f32.min(ancho / 2.0).min(alto / 2.0);
    let esquinas = [
        (x + ancho - r, y + r, -0.25),
        (x + ancho - r, y + alto - r, 0.0),
        (x + r, y + alto - r, 0.25),
        (x + r, y + r, 0.5),
    ];
    esquinas
        .into_iter()
        .flat_map(|(cx, cy, vuelta)| {
            (0..=4).map(move |i| {
                let a = std::f32::consts::TAU * (vuelta + i as f32 / 16.0);
                [cx + r * a.cos(), cy + r * a.sin()]
            })
        })
        .collect()
}

/// Las dos últimas semanas en columnas de agua y lo conseguido desde el primer día.
fn historial(s: &State, l: &Lienzo) -> Option<El> {
    let (puntos, totales) = s.historial.as_ref()?;
    if totales.bajado == 0 {
        return None;
    }
    let hoy = dia_de_aqui(crate::consultor::ahora());
    let dias: Vec<(i64, u64)> = (0..14)
        .rev()
        .map(|atras| {
            let dia = hoy - atras * 86_400;
            let bajado = puntos
                .iter()
                .find(|p| p.inicio == dia)
                .map_or(0, |p| p.bajado);
            (dia, bajado)
        })
        .collect();
    let mayor = dias.iter().map(|d| d.1).max().unwrap_or(0);
    let techo = mayor.max(1) as f32;
    let hueco = if l.compacto { 4.0 } else { 6.0 };
    let paso = (sitio(s, l).1 + hueco) / dias.len() as f32;
    let alto = move |bajado: u64| match bajado {
        0 => 3.0,
        n => (n as f32 / techo * ALTO_DIAS).max(6.0),
    };
    // Una sola capa de agua para las catorce: las tintas se reparten a lo ancho de todas.
    let llenos: Vec<(usize, f32, bool)> = dias
        .iter()
        .enumerate()
        .filter(|(_, d)| d.1 > 0)
        .map(|(i, d)| (i, alto(d.1), d.0 == hoy))
        .collect();
    let cuantos = dias.len() as f32;
    let acento = l.tk.accent;
    let agua = tramar(
        &l.tk.curva,
        &s.oceano,
        el().absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .inert()
            .a11y_hidden()
            .shape_with(move |[w, h], _| {
                let ancho = (w - hueco * (cuantos - 1.0)) / cuantos;
                llenos.iter().fold(Shape::new(), |forma, (i, alto, hoy)| {
                    let x = *i as f32 * (ancho + hueco);
                    let a = if *hoy { 0.95 } else { 0.6 };
                    forma.fill(redondeado(x, h - alto, ancho, *alto), Color { a, ..acento })
                })
            }),
        3.0,
    );
    let columnas = dias.iter().map(|(dia, bajado)| {
        let cuanto = if *bajado == 0 {
            t!("nada"; "lo que se bajó un día").to_owned()
        } else {
            formato::tamano(*bajado)
        };
        let que = format!("{}: {cuanto}", formato::fecha_sin_hora(*dia));
        let corto = format!("{} · {cuanto}", formato::dia_sin_hora(*dia));
        col()
            .key(format!("dia-{dia}"))
            .grow(1.0)
            .h_full()
            .justify_end()
            .role("img")
            .label(crate::idioma::dicho(que))
            .help(crate::idioma::dicho(corto))
            .child(
                el().w_full()
                    .h(alto(*bajado))
                    .radius(3.0)
                    .fill(l.tk.fill[2]),
            )
    });
    // Lo que se bajó el mejor día, sobre su columna y hacia el lado en que cabe.
    let cima = dias.iter().position(|d| d.1 == mayor).unwrap_or(0);
    let mut letrero = row().key("dia-mayor").w_full().h(16.0).a11y_hidden();
    let cuanto = dato(l, formato::tamano(mayor)).font_features([(*b"tnum", 1)]);
    letrero = if cima < dias.len() / 2 {
        letrero.pl(cima as f32 * paso).child(cuanto)
    } else {
        letrero
            .pr((dias.len() - 1 - cima) as f32 * paso)
            .justify_end()
            .child(cuanto)
    };
    let cifras = [
        tf!("{} descargados", formato::tamano(totales.bajado)),
        tf!("{} compartidos", formato::tamano(totales.subido)),
        match totales.terminadas {
            1 => t!("1 terminada").to_owned(),
            n => tf!("{} terminadas", formato::cantidad(n)),
        },
    ];
    Some(
        col()
            .key("historial")
            .role("group")
            .label(crate::idioma::dicho(tf!(
                "Últimas dos semanas. {}",
                cifras.join(", ")
            )))
            .w_full()
            .pt(if l.compacto { 16.0 } else { 20.0 })
            .gap(if l.compacto { 0.0 } else { 4.0 })
            .child(
                row()
                    .key("abrir-totales")
                    .role("button")
                    .label(t!("Últimas dos semanas: ver los totales y los meses"))
                    .on_press(runtime::ver_totales)
                    .radius(l.tk.r_chip)
                    .w_full()
                    .min_h(if l.compacto { 44.0 } else { 36.0 })
                    .gap(6.0)
                    .items_center()
                    .child(
                        text(t!("Últimas dos semanas"))
                            .role("heading")
                            .font(l.k.ty.ui_medium)
                            .color(l.tk.tinta[0]),
                    )
                    .child(icon(&icons::DESPLEGAR, 14.0).color(l.tk.tinta[2])),
            )
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .children((mayor > 0).then_some(letrero))
                    .child(
                        el().w_full()
                            .h(ALTO_DIAS)
                            .child(row().w_full().h_full().gap(hueco).children(columnas))
                            .child(agua),
                    )
                    .child(
                        row()
                            .w_full()
                            .justify_between()
                            .a11y_hidden()
                            .child(dato(l, formato::dia_sin_hora(dias[0].0)))
                            .child(dato(l, t!("hoy"))),
                    ),
            )
            .child(dato(l, cifras.join(" · ")).max_lines(0)),
    )
}

/// Un episodio o una entrega nueva: al abrirla deja de serlo, y también se puede descartar.
pub(super) fn novedad(s: &State, l: &Lienzo, r: &Resultado) -> El {
    let (abrir, clave) = (r.clone(), r.clave());
    let demas = crate::faltan::las_demas_de(s, r);
    let porque = super::siguiendo::no_elegidas(s, l, format!("n-{clave}"), &demas, true);
    let fila = row()
        .key(format!("novedad-{clave}"))
        .w_full()
        .gap(4.0)
        .items_center()
        .child(
            super::buscar::fila(s, l, r, l.fila(48.0), sitio(s, l).1 - 24.0, !l.compacto)
                .key("abrir-novedad")
                .grow(1.0)
                .min_w(0.0)
                .ml(-12.0)
                .px(12.0)
                .on_press(move |s: &mut State| {
                    let fila = format!("novedad-{}", abrir.clave());
                    s.abrir_ficha_de(&abrir, &fila);
                }),
        )
        .child(
            IconButton::new(&icons::QUITAR)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(rune_kit::ControlSize::Small)
                .dice_corto(t!("Descartar"), tf!("Descartar «{}»", r.hit.title))
                .on_press(move |s: &mut State| novedades::descartar(s, &clave))
                .build(&l.k)
                .key("descartar-novedad"),
        );
    match porque {
        // Debajo del nombre, que empieza detrás de la portada.
        Some(porque) => col().w_full().child(fila).child(porque.pl(l.fila(48.0))),
        None => fila,
    }
}

/// Las que no caben a la primera y descartarlas de una vez, que se puede deshacer.
fn las_demas_novedades(l: &Lienzo, hay: usize, caben: usize) -> Option<El> {
    let boton = |nombre: String| {
        Button::new(crate::idioma::dicho(nombre))
            .variant(ButtonVariant::Ghost)
            .control_size(rune_kit::ControlSize::Small)
    };
    (hay > novedades::A_LA_VISTA).then(|| {
        row()
            .key("demas-novedades")
            .w_full()
            .pt(4.0)
            .gap(8.0)
            .children((hay > caben).then(|| {
                boton(tf!("Ver las {} que faltan", hay - caben))
                    .on_press(|s: &mut State| s.apuntes.todas = true)
                    .build(&l.k)
                    .key("ver-novedades-que-faltan")
            }))
            .child(
                boton(tf!("Descartar las {hay}"))
                    .on_press(novedades::descartar_todas)
                    .build(&l.k)
                    .label(crate::idioma::dicho(tf!("Descartar las {hay} novedades")))
                    .key("descartar-novedades"),
            )
    })
}

/// Título de un grupo, con su cuenta y una línea que se apaga.
pub(super) fn encabezado(l: &Lienzo, nombre: &str, color: Color, cuenta: String) -> El {
    let entero = format!("{nombre}, {}", cuenta.replace(" · ", ", "));
    let cuenta = dato(l, cuenta).font_features([(*b"tnum", 1)]).a11y_hidden();
    encabezado_con(l, [nombre, nombre], entero, color, cuenta)
}

/// `clave` es siempre la misma aunque el nombre lleve una cuenta. `dicho` es lo que se oye: el nombre y su cuenta.
fn encabezado_con(
    l: &Lienzo,
    [clave, nombre]: [&str; 2],
    dicho: String,
    color: Color,
    cuenta: El,
) -> El {
    row()
        .key(format!("grupo-{clave}"))
        .w_full()
        .pt(20.0)
        .pb(4.0)
        .gap(8.0)
        .items_center()
        .child(el().w(8.0).h(8.0).radius(2.0).fill(color))
        .child(
            text(nombre)
                .role("heading")
                .label(crate::idioma::dicho(dicho))
                .font(l.k.ty.ui_medium)
                .color(l.tk.tinta[0]),
        )
        .child(cuenta)
        .child(
            el().grow(1.0)
                .h(1.0)
                .fill(Color { a: 0.35, ..color })
                .mask_fade_x(0.0, 0.9),
        )
}

/// Margen interior de la tarjeta de velocidad.
const MARGEN_FRANJA: f32 = 20.0;
/// Entre un número y su unidad.
const AIRE_UNIDAD: f32 = 5.0;
/// Lo que puede fallar la medida de una cifra: la fuente no se deja medir con cifras iguales.
const HOLGURA: f32 = 2.0;
/// Lo que separa la última cifra de donde empieza a verse la curva: nunca menos de 16.
const AIRE_CURVA: f32 = 16.0 + HOLGURA;

/// Una de las cifras de la tarjeta.
struct Cifra {
    nombre: &'static str,
    n: String,
    unidad: String,
    cuerpo: f32,
    ancho: f32,
}

impl Cifra {
    /// Lo que ocupa escrita, con su etiqueta encima.
    fn escrita(&self, letra: TextStyle) -> f32 {
        let mide = |texto: &str, letra| rune::text::measure(texto, &[], letra, None).0;
        // Todas las cifras miden lo mismo que un cero.
        let numero = self.n.replace(|c: char| c.is_ascii_digit(), "0");
        let valor = mide(&numero, TextStyle::new(self.cuerpo, 350.0))
            + AIRE_UNIDAD
            + mide(&self.unidad, letra);
        valor.max(mide(self.nombre, letra))
    }
}

/// Con menos ancho que este la curva no se dibuja.
const LO_MENOS_DE_CURVA: f32 = 64.0;

/// ¿Hay algo que contar en la tarjeta? Que algo conste como bajando no basta: si en el último minuto no ha entrado ni
/// salido nada, sería un cero enorme. Lo mismo al acabar lo último, aunque la curva aún guarde lo que bajó.
fn se_mueve_algo(s: &State, filas: &[Fila]) -> bool {
    let bajando = filas
        .iter()
        .any(|f| f.estado == EstadoDescarga::Descargando);
    s.lista_fallo.is_some()
        || s.velocidad() > 0
        || (bajando && s.velocidades.iter().any(|v| *v > 0.0))
        || s.subida_aparte > 0
        || filas
            .iter()
            .any(|f| f.subida.is_some_and(|subida| subida > 0))
}

/// Resumen con cifras grandes y la velocidad del último minuto dibujada como una ola.
fn franja(s: &State, l: &Lienzo, filas: &[Fila]) -> El {
    let velocidad = s.velocidad();
    let (cifra, unidad) = if velocidad > 0 {
        let texto = formato::velocidad(velocidad);
        let (n, u) = texto.split_once(' ').unwrap_or((&texto, ""));
        (n.to_owned(), u.to_owned())
    } else if s.lista_fallo.is_some() {
        (s.velocidad_dicha(), String::new())
    } else {
        ("0".to_owned(), "MB/s".to_owned())
    };
    let falta: u64 = filas
        .iter()
        .filter(|f| f.estado == EstadoDescarga::Descargando && !f.comprobando)
        .filter_map(|f| {
            let total = f.tamano? as f64;
            Some((total * (1.0 - f.progreso / 100.0)) as u64)
        })
        .sum();
    let mut tarjeta = el()
        .key("franja")
        .w_full()
        .h(l.k.text_size(112.0))
        .radius(l.tk.r_card)
        .gradient(l.tk.fill[2], l.tk.fill[0])
        .border_gradient(1.0, l.tk.filo()[0], l.tk.filo()[1])
        .clip_rounded(l.tk.r_card);
    let mut items: Vec<Cifra> = vec![Cifra {
        nombre: t!("Bajando a"),
        n: cifra,
        unidad,
        cuerpo: l.k.text_size(34.0),
        ancho: l.k.text_size(if l.compacto { 126.0 } else { 142.0 }),
    }];
    if falta > 0 {
        let texto = formato::tamano(falta);
        let (n, u) = texto.split_once(' ').unwrap_or((&texto, ""));
        items.push(Cifra {
            nombre: t!("Por descargar"),
            n: n.to_owned(),
            unidad: u.to_owned(),
            cuerpo: l.k.text_size(22.0),
            ancho: l.k.text_size(if l.compacto { 104.0 } else { 112.0 }),
        });
    }
    let subida = filas.iter().filter_map(|f| f.subida).sum::<u64>() + s.subida_aparte;
    if apretada(s, l) {
        // Sin sitio para una tercera cifra: la curva pasaría por encima.
    } else if subida > 0 {
        let texto = formato::velocidad(subida);
        let (n, u) = texto.split_once(' ').unwrap_or((&texto, ""));
        items.push(Cifra {
            nombre: t!("Subiendo a otros"),
            n: n.to_owned(),
            unidad: u.to_owned(),
            cuerpo: l.k.text_size(22.0),
            ancho: l.k.text_size(116.0),
        });
    } else if let Some((libre, _)) = s.disco {
        // La misma cifra que enseña el lateral: dos distintas a la vez no se creen.
        let texto = formato::tamano(libre);
        let (n, u) = texto.split_once(' ').unwrap_or((&texto, ""));
        items.push(Cifra {
            nombre: t!("Libre en disco"),
            n: n.to_owned(),
            unidad: u.to_owned(),
            cuerpo: l.k.text_size(22.0),
            ancho: l.k.text_size(116.0),
        });
    }
    let separacion = if l.compacto { 20.0 } else { 28.0 };
    if s.velocidades.len() > 1 {
        let antes: f32 = items[..items.len() - 1]
            .iter()
            .map(|c| c.ancho + separacion)
            .sum();
        let ultima = items.last().map_or(0.0, |c| c.escrita(l.k.ty.text_small));
        let desde = MARGEN_FRANJA + antes + ultima + AIRE_CURVA;
        let pico = s.velocidades.iter().copied().fold(0.0_f32, f32::max);
        // Con la letra grande y poco ancho, lo que queda es una astilla que no dice nada.
        let cabe = sitio(s, l).1 - desde >= LO_MENOS_DE_CURVA;
        tarjeta = tarjeta
            .children(cabe.then(|| ola_de_velocidad(s, l, desde)))
            .help(crate::idioma::dicho(tf!(
                "El último minuto: como mucho, {}",
                formato::velocidad(pico.round() as u64)
            )));
    }
    // Dos filas compartidas alineadas por la línea base real de la letra, sin números mágicos.
    let mut etiquetas = row().gap(separacion).items_baseline();
    let mut valores = row().gap(separacion).items_baseline();
    for Cifra {
        nombre,
        n,
        unidad: u,
        cuerpo,
        ancho,
    } in items
    {
        etiquetas = etiquetas.child(dato(l, nombre).color(l.tk.tinta[1]).w(ancho));
        valores = valores.child(por_turnos(
            row()
                .key(format!("cifra-{nombre}"))
                // La cifra y su unidad, a la vez: si no, al alargarse una pisa a la otra.
                .instant_changes()
                .w(ancho)
                .gap(AIRE_UNIDAD)
                .items_baseline()
                .label(crate::idioma::dicho(format!("{nombre}: {n} {u}")))
                .child(
                    text(n)
                        .font(TextStyle::new(cuerpo, 350.0))
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[0]),
                )
                .child(dato(l, u)),
            Turno::Releva,
            s.oceano.quieto.get(),
        ));
    }
    tarjeta.child(
        col()
            .w_full()
            .h_full()
            .px(MARGEN_FRANJA)
            .gap(2.0)
            .justify_center()
            .child(etiquetas)
            .child(valores),
    )
}

/// La curva ocupa toda la tarjeta y se apaga hacia la izquierda: no se ve nada de ella antes del
/// punto `desde`, donde acaban las cifras.
fn ola_de_velocidad(s: &State, l: &Lienzo, desde: f32) -> El {
    let tarjeta = sitio(s, l).1;
    let desde = (desde / tarjeta).min(1.0);
    // En estrecho aparece en menos trecho, para que llegue a verse entera.
    let entera = desde + 0.28_f32.min((1.0 - desde) * 0.6);
    s.paso_curva.set(tarjeta / (MUESTRAS - 1) as f32);
    let muestras: Vec<f32> = s.velocidades.iter().copied().collect();
    let acento = l.tk.accent;
    let curva = move |w: f32, h: f32| {
        let techo = muestras.iter().copied().fold(1.0_f32, f32::max) * 1.25;
        // La última muestra va al borde derecho; con pocas, la curva empieza a media tarjeta.
        let paso = w / (MUESTRAS - 1) as f32;
        // La última muestra entra desde fuera por la derecha mientras la curva se desliza.
        let inicio = w + paso - paso * (muestras.len() - 1) as f32;
        let punto = |i: usize| h - 1.0 - (h - 14.0) * muestras[i] / techo;
        let mut filo: Vec<[f32; 2]> = Vec::new();
        for i in 0..muestras.len() - 1 {
            // Catmull-Rom: pasa por las muestras sin esquinas.
            let (a, b) = (punto(i), punto(i + 1));
            let antes = punto(i.saturating_sub(1));
            let luego = punto((i + 2).min(muestras.len() - 1));
            for k in 0..6 {
                let t = k as f32 / 6.0;
                let y = 0.5
                    * (2.0 * a
                        + (b - antes) * t
                        + (2.0 * antes - 5.0 * a + 4.0 * b - luego) * t * t
                        + (3.0 * a - antes - 3.0 * b + luego) * t * t * t);
                filo.push([inicio + paso * (i as f32 + t), y.clamp(1.0, h)]);
            }
        }
        filo.push([w + paso, punto(muestras.len() - 1)]);
        filo
    };
    let otra = curva.clone();
    let agua = tramar(
        &l.tk.curva,
        &s.oceano,
        el().absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .shape_with(move |[w, h], _| {
                let mut agua = curva(w, h);
                let inicio = agua[0][0];
                agua.extend([[w + w / (MUESTRAS - 1) as f32, h], [inicio, h]]);
                Shape::new().fill(agua, Color { a: 0.34, ..acento })
            }),
        4.0,
    );
    let filo = el()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .shape_with(move |[w, h], _| Shape::new().stroke(otra(w, h), 1.75, acento));
    el().key("curva")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert()
        .a11y_hidden()
        // En radianes: de izquierda a derecha.
        .mask_linear(std::f32::consts::FRAC_PI_2, [(desde, 0.0), (entera, 1.0)])
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .live_offset(&s.desliz)
                .child(agua)
                .child(filo),
        )
}

/// ¿No hay nada que enseñar?
pub fn vacia(s: &State) -> bool {
    s.transferencias.is_empty()
        && !s.tsunami.retiene_descargas()
        && s.registro.is_empty()
        && s.altas.is_empty()
        && s.fallos_motor.is_empty()
}

fn titulo_de(l: &Lienzo, nombre: String) -> El {
    text(nombre)
        .font(l.k.ty.ui_medium)
        .color(l.tk.tinta[0])
        // Lo que distingue a dos capítulos o a dos trozos va al final.
        .truncate_middle()
}

/// La miniatura de algo que se está añadiendo: vacía, que aún no hay nada bajado.
pub(super) fn que_se_anade(s: &State, l: &Lienzo, clave: &str, alta: &Alta, alto: f32) -> El {
    let leida = crate::obra::leer(&alta.titulo, None);
    let clase = crate::casa::movil::clase_del_alta(s, clave, leida.clase);
    let tema = super::portadas::Tema {
        lleno: 0.0,
        ..super::portadas::Tema::de(crate::estampas::obra(clase, &leida.titulo), clave)
    };
    super::portadas::portada(s, l, tema, [ancho_de_que_es(alto), alto], l.tk.r_chip)
}

/// Que nadie la comparta no es un fallo: se busca otra.
pub(super) fn color_del_fallo(l: &Lienzo, alta: &Alta) -> Color {
    match crate::altas::salida(alta) {
        Some(crate::altas::Salida::BuscarOtra(_)) => l.tk.warn,
        _ if alta.sigue => l.tk.warn,
        _ => l.tk.bad,
    }
}

/// Por qué no ha entrado todavía, si se sabe, y qué está pasando, para quien lo oye.
fn como_esta(alta: &Alta) -> String {
    let va = || crate::altas::como_va(alta);
    let porque = crate::altas::por_que_no_entra(alta, false);
    let mut partes: Vec<String> = porque.into_iter().collect();
    if alta.fallo.is_none() || alta.sigue {
        partes.push(va());
    }
    partes.extend(crate::altas::con_detalle(alta));
    partes.join(". ")
}

/// Lo que está pasando con ella. En estrecho, con menos palabras: con el nombre y el porqué, la fila no pasa de tres
/// renglones.
fn como_va(l: &Lienzo, alta: &Alta) -> El {
    let dicho = if l.compacto {
        crate::altas::como_va_en_corto(alta)
    } else {
        crate::altas::como_va(alta)
    };
    let va = dato(l, dicho).key("como-va-el-alta");
    // Con la ficha al lado la lista se estrecha, y otro renglón movería las filas de debajo.
    if l.compacto { va.max_lines(0) } else { va }
}

/// Al señalarla, a cuántos se ha preguntado, qué contestan y cuánto lleva.
fn ayuda_de_alta(alta: &Alta, pieza: El) -> El {
    match crate::altas::con_detalle(alta) {
        Some(detalle) => pieza.help(crate::idioma::dicho(detalle)),
        None => pieza,
    }
}

fn fila_alta(s: &State, l: &Lienzo, clave: &str, alta: &Alta) -> El {
    let quitar = clave.to_owned();
    let mut fila = row()
        .key(format!("alta-{clave}"))
        .role("listitem")
        .label(crate::idioma::dicho(format!(
            "{}: {}",
            alta.nombre(),
            formato::minuscula(&como_esta(alta))
        )))
        .w_full()
        .py(l.aire(12.0))
        .gap(16.0)
        .items_center()
        // Aún no hay nada bajado: vacío.
        .children(cabe_el_dibujo(s, l).then(|| que_se_anade(s, l, clave, alta, QUE_ES)))
        .child(ayuda_de_alta(
            alta,
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(titulo_de(l, alta.nombre()))
                .child(match crate::altas::por_que_no_entra(alta, l.compacto) {
                    Some(porque) => {
                        let color = color_del_fallo(l, alta);
                        if en_un_renglon(l) {
                            fallo_de_alta(s, l, alta, &porque, color)
                        } else {
                            estado(l, &icons::ALERTA, porque, color)
                        }
                    }
                    None => como_va(l, alta),
                })
                .children(alta.sigue.then(|| como_va(l, alta))),
        ));
    let titulo = alta.nombre();
    let otra_vez = clave.to_owned();
    fila = fila.children(match crate::altas::salida(alta) {
        None => Some(olita(l)),
        Some(crate::altas::Salida::HacerSitio) => Some(
            Button::new(t!("Hacer sitio"))
                .on_press(crate::sitio::hacer)
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Hacer sitio para {titulo}")))
                .key("hacer-sitio-alta"),
        ),
        Some(crate::altas::Salida::OtraCopia(gente)) => Some(bajar_otra(l, clave, alta, gente)),
        Some(crate::altas::Salida::BuscarOtra(consulta)) => Some(buscar_otra(l, &titulo, consulta)),
        Some(crate::altas::Salida::Reintentar) => Some(
            Button::new(t!("Reintentar"))
                .on_press(move |s: &mut State| crate::altas::reintentar(s, &otra_vez))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Reintentar {titulo}")))
                .key("reintentar-alta"),
        ),
        Some(crate::altas::Salida::SinCifrar) => Some(
            Button::new(t!("Seguir sin cifrar"))
                .on_press(move |s: &mut State| crate::altas::seguir_sin_cifrar(s, &otra_vez))
                .build(&l.k)
                .label(crate::idioma::dicho(tf!("Seguir sin cifrar: {titulo}")))
                .key("seguir-sin-cifrar"),
        ),
        Some(crate::altas::Salida::PorLaNormal) => Some(
            Button::new(if l.compacto {
                t!("Por mi conexión")
            } else {
                t!("Descargar por mi conexión")
            })
            .on_press(move |s: &mut State| crate::altas::seguir_por_la_normal(s, &otra_vez))
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "Descargar por mi conexión: {titulo}"
            )))
            .key("por-la-normal-alta"),
        ),
        Some(crate::altas::Salida::Enlace(nombre, enlace)) => Some(
            Button::new(crate::idioma::dicho(nombre))
                .on_press(move |s: &mut State| runtime::abrir_enlace(s, &enlace))
                .build(&l.k)
                .label(crate::idioma::dicho(format!("{nombre}: {titulo}")))
                .key("enlace-alta"),
        ),
        // La cruz de al lado ya lo hace.
        Some(crate::altas::Salida::Descartar) => None,
    });
    let nombre = if alta.fallo.is_some() && !alta.sigue {
        tf!("Descartar {titulo}")
    } else {
        tf!("Cancelar {titulo}")
    };
    fila.child(
        boton(&icons::QUITAR, &nombre)
            .on_press(move |s: &mut State| runtime::cancelar_alta(s, &quitar))
            .build(&l.k)
            .key("cancelar-alta"),
    )
}

/// Por qué no ha entrado una, en el renglón que le dejan sus botones.
fn fallo_de_alta(s: &State, l: &Lienzo, alta: &Alta, fallo: &str, color: Color) -> El {
    let salida = crate::altas::salida(alta);
    let salida = salida.filter(|s| !matches!(s, crate::altas::Salida::Descartar));
    let boton = salida.map_or(0.0, |s| lo_que_ocupa_un_boton(l, s.nombre()) + ENTRE);
    let dibujo = if cabe_el_dibujo(s, l) {
        ancho_de_que_es(QUE_ES) + ENTRE
    } else {
        0.0
    };
    let mut frase = Frase::de(Tinte::Aviso, fallo);
    let cabe = sitio(s, l).1 - dibujo - boton - ENTRE - ICONO;
    acortar(
        l,
        &mut frase,
        &[descarga::por_que_en_dos_palabras(fallo)],
        cabe,
    );
    let pieza = estado_corto(l, &icons::ALERTA, frase.texto, color);
    con_lo_que_decia(pieza, frase.ayuda, frase.entera)
}

/// Al señalarlo, lo que se explica; y si se ha acortado, se oye como era.
fn con_lo_que_decia(pieza: El, ayuda: Option<String>, entera: Option<String>) -> El {
    let pieza = match ayuda {
        Some(ayuda) => pieza.help(crate::idioma::dicho(ayuda)),
        None => pieza,
    };
    match entera {
        Some(entera) => pieza.role("group").label(entera),
        None => pieza,
    }
}

/// Lleva a donde se dice por qué red se descarga.
fn elegir_vpn(l: &Lienzo, nombre: &'static str) -> El {
    Button::new(crate::idioma::dicho(nombre))
        .on_press(crate::percances::elegir_vpn)
        .build(&l.k)
        .key("elegir-vpn")
}

/// Descarga otra copia de lo mismo que sí tiene gente, y deja de buscar esta. Al señalarlo se lee cuál es.
fn bajar_otra(l: &Lienzo, clave: &str, alta: &Alta, gente: u64) -> El {
    let suya = clave.to_owned();
    let cual = alta
        .otra
        .as_ref()
        .map_or_else(String::new, |r| super::elegida::como_y_cuanto(r));
    let gente = crate::recuento::unos(gente);
    let ayuda =
        tf!("{cual}. La comparten {gente}, preguntado hace un momento. Esta se deja de buscar");
    Button::new(t!("Descargar otra"))
        .on_press(move |s: &mut State| crate::altas::bajar_la_otra(s, &suya))
        .build(&l.k)
        .label(crate::idioma::dicho(tf!(
            "Descargar otra copia de {}: {ayuda}",
            alta.nombre()
        )))
        .help(crate::idioma::dicho(ayuda))
        .key("bajar-otra-copia")
}

/// Lleva al buscador con la misma obra: esta copia no la tiene nadie.
fn buscar_otra(l: &Lienzo, titulo: &str, consulta: String) -> El {
    Button::new(t!("Buscar otra"))
        .on_press(move |s: &mut State| runtime::buscar_otra(s, &consulta))
        .build(&l.k)
        .label(crate::idioma::dicho(tf!("Buscar otra copia de {titulo}")))
        .key("buscar-otra")
}

/// El dibujo de lo que hace [`descarga::marcha`] con ella.
pub(super) fn icono_de_marcha(nombre: &str, orden: Orden) -> &'static rune::Icon {
    if nombre == *crate::grabar::TERMINAR {
        &icons::HECHO
    } else if orden == Orden::Pausar {
        &icons::PAUSAR
    } else {
        &icons::SEGUIR
    }
}

/// Un botón de icono de una fila de Descargas.
pub(super) fn boton(icono: &'static rune::Icon, nombre: &str) -> IconButton {
    IconButton::new(icono)
        .variant(IconButtonVariant::GhostMuted)
        .dice(nombre)
}

/// Con qué nombra un lector de pantalla los botones de una fila: si hay otra copia que se lee igual,
/// también su nombre original, que es lo que las distingue.
fn cual(filas: &[Fila], parecidas: &Parecidas, f: &Fila) -> String {
    let titulo = f.titulo();
    let repetida = titulo != f.nombre
        && parecidas
            .de(f)
            .iter()
            .map(|i| &filas[*i])
            .any(|o| o.id != f.id && o.titulo() == titulo);
    if repetida {
        tf!("{titulo}, la copia {}", al_derecho(&f.nombre))
    } else {
        titulo
    }
}

/// Las filas por cómo empieza su nombre. Leer un nombre entero cuesta, y así cada fila solo mira las que
/// podrían llamarse igual y no las mil.
pub(super) struct Parecidas(HashMap<String, Vec<usize>>);

impl Parecidas {
    fn entre(filas: &[Fila]) -> Self {
        let mut suyas: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, f) in filas.iter().enumerate() {
            suyas.entry(Self::principio(&f.nombre)).or_default().push(i);
        }
        Self(suyas)
    }

    fn principio(nombre: &str) -> String {
        let mut suyo = String::with_capacity(12);
        for c in nombre.chars().filter(|c| c.is_alphanumeric()).take(6) {
            if c.is_ascii() {
                suyo.push(c.to_ascii_lowercase());
            } else {
                suyo.extend(c.to_lowercase());
            }
        }
        suyo
    }

    fn de(&self, f: &Fila) -> &[usize] {
        self.0
            .get(&Self::principio(&f.nombre))
            .map_or(&[], Vec::as_slice)
    }
}

/// Por dónde va el juego que hay detrás de una descarga, si se está preparando o está abierto.
fn del_juego(s: &State, f: &Fila) -> Option<String> {
    if descarga::acceso(s, f) != Acceso::Libre {
        return None;
    }
    crate::jugar::marcha_de_descarga(s, &f.id)
        .map(|m| m.dicho)
        .or_else(|| Some(crate::de_windows::en_su_fila(s, &f.id)?.to_owned()))
}

/// Lo que se dice al lado: que es para adultos, si se pidió así a Civitai, y por dónde va su juego.
fn al_lado(s: &State, f: &Fila) -> Option<String> {
    let marca =
        crate::continuar::se_pidio_a_civitai(s, &f.id).then(|| t!("Para adultos").to_owned());
    marca.or_else(|| del_juego(s, f))
}

/// Lo que hay entre el dibujo, el texto y los botones de una fila.
const ENTRE: f32 = 16.0;
/// Un botón de icono, con lo que lo separa del siguiente.
const ICONO: f32 = 26.0;

/// Con la ficha muy ancha al lado, el sitio del dibujo es para el nombre, como en estrecho.
fn cabe_el_dibujo(s: &State, l: &Lienzo) -> bool {
    !l.compacto && sitio(s, l).1 >= 330.0
}

pub(super) fn mide(texto: &str, letra: TextStyle) -> f32 {
    rune::text::measure(texto, &[], letra, None).0
}

/// Uno con palabras, con sus márgenes, su dibujo si lo lleva y lo que lo separa del siguiente.
fn lo_que_ocupa_un_boton(l: &Lienzo, palabra: &str) -> f32 {
    let dibujo = if super::piezas::suena_o_se_ve(palabra) {
        22.0
    } else {
        0.0
    };
    mide(&crate::idioma::dicho(palabra), l.k.ty.ui_medium) + l.k.text_size(28.0) + dibujo + 8.0
}

fn es_aviso(frase: &Frase) -> bool {
    matches!(frase.tinte, Tinte::Aviso | Tinte::Atasco | Tinte::Mal)
}

/// Lo que ocupa una frase con su icono delante.
fn con_su_icono(l: &Lienzo, texto: &str) -> f32 {
    mide(texto, l.k.ty.text_small) + 22.0
}

/// De las maneras de decirlo, la más larga que cabe. Si no cabe ni la última, queda su icono, que lo dice al señalarlo.
fn la_que_cabe(l: &Lienzo, formas: Vec<String>, cabe: f32) -> String {
    let dicha = formas.into_iter().find(|t| con_su_icono(l, t) <= cabe);
    dicha.unwrap_or_default()
}

/// Dice un aviso con las palabras que caben en `cabe`. Entero se lee al señalarlo.
fn acortar(l: &Lienzo, frase: &mut Frase, en_pocas_palabras: &[&str], cabe: f32) {
    let entero = crate::idioma::dicho(frase.texto.clone());
    let formas = match &frase.llana {
        // Lo que va delante sobra antes que nada de lo que dice.
        Some(llana) => {
            let mut formas = vec![entero.clone()];
            formas.extend(descarga::cada_vez_mas_corto(llana, en_pocas_palabras));
            formas
        }
        None => descarga::cada_vez_mas_corto(&entero, en_pocas_palabras),
    };
    let dicha = la_que_cabe(l, formas, cabe);
    if dicha != entero {
        let ayuda = [Some(entero.clone()), frase.ayuda.take()];
        let ayuda: Vec<String> = ayuda.into_iter().flatten().collect();
        frase.ayuda = Some(ayuda.join("\n\n"));
        frase.entera = Some(entero);
    }
    frase.texto = dicha;
}

pub(super) fn fila_descarga(
    s: &State,
    l: &Lienzo,
    filas: &[Fila],
    parecidas: &Parecidas,
    f: &Fila,
) -> El {
    let opciones = descarga::opciones(s, f);
    // Cada botón dice de qué descarga es: «Pausar» a secas, diez veces, no se distingue.
    let cual = cual(filas, parecidas, f);
    let ofrecida = descarga::ofrece(&opciones, Que::Mirar).is_some();
    let titulo = titulo_pulsable(s, l, f, &cual, &opciones, ofrecida);
    let mut info = col().grow(1.0).min_w(0.0).gap(6.0).child(titulo);
    if descarga::con_avance(s, f) {
        info = info.child(barra(l, f));
    }
    // Con la ficha al lado queda poco: si avisa de algo, eso va antes que la carpeta, que está en su menú.
    let avisa = en_un_renglon(l)
        && apretada(s, l)
        && descarga::frases(s, f, Hueco::Breve).iter().any(es_aviso);
    // Lo que ocupan los botones: lo que queda es para decir cómo va.
    let ocupan = std::cell::Cell::new(0.0_f32);
    let icono = |dibujo: &'static rune::Icon, nombre: &str| {
        ocupan.set(ocupan.get() + ICONO);
        boton(dibujo, nombre)
    };
    let con_letras = |palabra: &str| ocupan.set(ocupan.get() + lo_que_ocupa_un_boton(l, palabra));

    if apretada(s, l) {
        info = info.children(al_lado(s, f).map(|dicho| dato(l, dicho)));
    }

    let hace = |que: Que| {
        let id = f.id.clone();
        move |s: &mut State, tx: &mut Tx| entregar::hacer(s, &id, que, tx)
    };
    // Cada botón, con la suya: al irse uno, los demás siguen siendo los que eran.
    let clave = |que: Que| format!("{}-{}", que.clave(), f.id);
    // Con palabras lo que un icono no distingue. Se cuentan para saber si caben al lado del título.
    let palabras = std::cell::Cell::new(0_usize);
    let con_palabras = |que: Que, etiqueta: &str| {
        let o = descarga::ofrece(&opciones, que)?;
        palabras.set(palabras.get() + 1);
        let nombre = o.nombre.trim_end_matches('…').to_owned();
        // «Conseguir Blender» o «Abrir con LM Studio» dejarían el título en tres letras.
        let corto = descarga::boton_corto(o)
            .filter(|_| apretada(s, l) && nombre.chars().count() > CABE_AL_LADO);
        let palabra = corto.map_or_else(|| nombre.clone(), str::to_owned);
        con_letras(&palabra);
        let boton = ver(palabra).on_press(hace(que)).build(&l.k);
        let boton = match corto {
            Some(_) => boton.help(crate::idioma::dicho(nombre.clone())),
            None => boton,
        };
        Some(
            boton
                .label(crate::idioma::dicho(format!(
                    "{} {cual}",
                    etiqueta.replace("{}", &nombre)
                )))
                .key(clave(que))
                .mr(6.0),
        )
    };
    // El primero es lo que se querría hacer con ella, y el mismo que en su ficha.
    let usa = descarga::como_se_usa(s, f, &opciones);
    // Cada botón dice de qué fila es: sin ver la pantalla, «Pausar» siete veces no sirve.
    // Al pausar o terminar cambian de una vez: a medio fundir, dos iconos se verían en el mismo sitio.
    let acciones = row().key(entregar::ACCIONES).gap(2.0).items_center();
    let mut acciones = s
        .recogida
        .de_una_vez(acciones)
        .children(usa.and_then(|q| con_palabras(q, if q == Que::Ver { "{}" } else { "{}:" })))
        .children(con_palabras(Que::Encender, t!("Encender eD2k para")))
        .children(con_palabras(Que::OtraVez, "{}"))
        .children(super::comprimidos::salida(&opciones).and_then(|q| con_palabras(q, "{}:")))
        .children(super::comprimidos::pausa(s, l, f, &cual).inspect(|_| {
            ocupan.set(ocupan.get() + ICONO);
        }))
        // De lo que no se abre aquí, el botón es saber qué es: sin él la fila no diría cómo seguir.
        .children(
            (usa.is_none()
                && !s.comprimidos.en_marcha.contains_key(&f.id)
                && super::comprimidos::salida(&opciones).is_none()
                && f.ruta
                    .as_deref()
                    .is_some_and(|r| crate::que_es::hace_falta(std::path::Path::new(r))))
            .then(|| con_palabras(Que::QueEs, "{}"))
            .flatten(),
        );
    if descarga::ofrece(&opciones, Que::Primera).is_some() {
        acciones = acciones.child(
            icono(&icons::PRIMERO, &tf!("Poner primera {cual}"))
                .on_press(hace(Que::Primera))
                .build(&l.k)
                .key(clave(Que::Primera)),
        );
    }
    acciones = acciones
        .children(con_palabras(Que::HacerSitio, t!("Hacer sitio para")))
        .children(con_palabras(Que::Cuenta, t!("{} para")))
        .children(con_palabras(Que::Arreglar, t!("{} para")))
        .children(con_palabras(Que::Web, t!("{} de")));
    let salida = descarga::salida(s, f);
    if salida == Some(Que::Analizar) {
        acciones = acciones.children(con_palabras(Que::Analizar, "{}"));
    }
    acciones = acciones.children(con_palabras(Que::Cuarentena, t!("{} de")));
    if descarga::sin_apartar(s, &f.id) {
        // Una equis no dice que con ella se va del disco, y es lo único que hay que hacer.
        acciones = acciones.children(con_palabras(Que::Quitar, t!("Mandar a la Papelera")));
    }
    if s.caducadas.contains(&f.id)
        && let Some(otro) = con_palabras(Que::OtroEnlace, t!("Pegar otro enlace para"))
    {
        // Repetirlo con el mismo enlace no arregla nada: eso queda en el menú.
        acciones = acciones.child(otro);
    } else if let Some((nombre, orden)) = descarga::marcha(s, f)
        // Con un botón que arregla la causa, repetirlo igual queda en su ficha.
        && (f.estado != EstadoDescarga::Error || descarga::salida::con_reintentar(s, f))
    {
        let etiqueta = format!("{nombre} {cual}");
        // Reintentar es lo único que se dice con palabras: un icono no lo distingue de continuar.
        acciones = acciones.child(if f.estado == EstadoDescarga::Error {
            con_letras(nombre);
            Button::new(crate::idioma::dicho(nombre))
                .on_press(hace(Que::Marcha))
                .build(&l.k)
                .label(crate::idioma::dicho(etiqueta))
                .key(clave(Que::Marcha))
                .mr(6.0)
        } else {
            icono(icono_de_marcha(nombre, orden), &etiqueta)
                .on_press(hace(Que::Marcha))
                .build(&l.k)
                .key(clave(Que::Marcha))
        });
    }
    // En estrecho va debajo del nombre: al lado lo dejaría en una letra.
    if !apretada(s, l) {
        acciones =
            acciones.children(al_lado(s, f).map(|dicho| dato(l, dicho).key("del-juego").mr(6.0)));
    }
    if descarga::ofrece(&opciones, Que::Finder).is_some() && !(avisa && palabras.get() > 0) {
        let con_cuidado = descarga::acceso(s, f) == Acceso::ConCuidado;
        acciones = acciones.child(
            icono(
                &icons::CARPETA,
                &if con_cuidado {
                    tf!("{cual} no se ha podido analizar del todo: ver opciones")
                } else {
                    tf!("Mostrar {cual} en el Finder")
                },
            )
            .on_press(hace(Que::Finder))
            .build(&l.k)
            .key(clave(Que::Finder)),
        );
    } else if f.terminada() && usa.is_some() && !avisa {
        // Mientras se analiza no se ofrece: su sitio se guarda, y «Ver» cae donde en las demás.
        let hueco = icono(&icons::CARPETA, &cual).build(&l.k);
        acciones = acciones.child(sin_verse(hueco, true).a11y_hidden().key(clave(Que::Finder)));
    }
    let con_menu = if apretada(s, l) {
        entregar::tiene_menu_en_estrecho(&opciones)
    } else {
        entregar::tiene_menu(&opciones)
    };
    if con_menu {
        let id = f.id.clone();
        acciones = acciones.child(
            icono(&icons::MAS_OPCIONES, &tf!("Más opciones de {cual}"))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    entregar::abrir_menu(s, &id, entregar::clave_menu(&id), tx);
                })
                .build(&l.k)
                .key(entregar::clave_menu(&f.id)),
        );
    }
    let borra = entregar::borra_al_quitar(f);
    let propia = s.propias.contains(&f.id);
    // La equis es una sola y siempre la última: mientras se descomprime, la de dejarlo. Quitarla sigue en el menú.
    let dejarlo = super::comprimidos::dejarlo(s, l, f, &cual);
    let ocupada = dejarlo.is_some();
    // Con malware sin apartar ya se quita con un botón que lo dice.
    let sobra = !ocupada && descarga::sin_apartar(s, &f.id);
    acciones = acciones.children((!sobra).then(|| {
        dejarlo.unwrap_or_else(|| {
            // Una equis no dice qué será de los archivos, y es lo que se teme al pulsarla.
            let (que_hace, entero) = if propia {
                (
                    t!("Dejar de compartir. Tus archivos se quedan"),
                    tf!("Dejar de compartir {cual}"),
                )
            } else if borra {
                (
                    t!("Quitar y borrar lo descargado. Antes se pregunta"),
                    tf!("Quitar {cual} y borrar lo descargado"),
                )
            } else {
                (
                    t!("Quitar. Antes eliges si se quedan los archivos"),
                    tf!("Quitar {cual}"),
                )
            };
            icono(&icons::QUITAR, &entero)
                .dice_corto(que_hace, entero.clone())
                .on_press(hace(Que::Quitar))
                .build(&l.k)
                .key(clave(Que::Quitar))
        })
    }));
    // Lo que dicen de ella las extensiones de la persona, si hay sitio.
    let suyas = (!apretada(s, l))
        .then(|| super::extensiones::columnas(s, l, &f.id))
        .flatten()
        .map(|(columnas, ancho)| {
            ocupan.set(ocupan.get() + ancho + ENTRE);
            columnas
        });
    let acciones = sin_verse(
        acciones,
        s.yendose.se_va(&f.id) || crate::lista::sujeta_ya_quitada(s, &f.id),
    );
    // Con dos o más botones con palabras en una lista estrecha, el título se quedaba sin sitio: van debajo.
    // Y con un aviso que leer, uno solo ya lo estrecha demasiado.
    let con_aviso = super::comprimidos::salida(&opciones).is_some() || ocupada;
    // Con la letra grande basta uno con palabras para que el estado se lea a una por renglón.
    let grande = palabras.get() > 0 && letra_grande(l);
    let debajo = (palabras.get() > 1 || con_aviso || grande) && apretada(s, l);
    let con_dibujo = cabe_el_dibujo(s, l);
    let cabe = en_un_renglon(l).then(|| {
        let al_lado = if debajo { 0.0 } else { ENTRE + ocupan.get() };
        let cabeza = if con_dibujo || s.elegidas.hay() {
            ancho_de_que_es(QUE_ES) + ENTRE
        } else {
            0.0
        };
        sitio(s, l).1 - cabeza - al_lado
    });
    let info = info.child(por_turnos(
        el().key(format!("situacion-{:?}", f.estado))
            .w_full()
            .child(situacion_de_fila(s, l, f, cabe).w_full()),
        Turno::Releva,
        s.oceano.quieto.get(),
    ));
    let (fila, info, acciones) = if debajo {
        (
            col().gap(8.0).items_start(),
            info.w_full(),
            acciones.flex_wrap(),
        )
    } else {
        (row().gap(ENTRE).items_center(), info, acciones)
    };
    // Al señalar, en la esquina de su dibujo, que sigue con su ola y su imagen; con algo elegido, en su sitio, como en la
    // Biblioteca. En estrecho no hay dibujo y solo sale con algo elegido.
    let escogida = s.elegidas.tiene(&f.id);
    let hay = s.elegidas.hay();
    let casilla = |fija| {
        let suya = f.id.clone();
        super::biblioteca::casilla_de(l, escogida, fija, true, move |s, toque, tx| {
            elegidas::tocar_a_la_vista(s, &suya, toque, tx);
        })
    };
    let cabeza = if !con_dibujo {
        hay.then(|| casilla(true))
    } else if hay {
        Some(
            el().shrink_by(0.0)
                .w(ancho_de_que_es(QUE_ES))
                .h(QUE_ES)
                .center()
                .child(casilla(true)),
        )
    } else {
        Some(
            el().shrink()
                .child(que_es_y_se_hojea(s, l, f))
                .child(casilla(false).absolute(-8.0, -8.0)),
        )
    };
    let fila = fila
        .py(l.aire(12.0))
        .children(cabeza)
        .child(info)
        .children(suyas)
        // Eligiendo en estrecho, lo que se hace está en la barra de abajo y los nombres necesitan el sitio.
        .children((!(l.compacto && hay)).then_some(acciones));
    con_lo_suyo(s, l, f, &opciones, ofrecida, fila)
}

/// El nombre de una descarga, que abre su ficha.
fn titulo_pulsable(
    s: &State,
    l: &Lienzo,
    f: &Fila,
    cual: &str,
    opciones: &[descarga::Opcion],
    ofrecida: bool,
) -> El {
    let (desde_titulo, con_teclas) = (f.id.clone(), f.id.clone());
    let titulo = titulo_de(l, f.titulo())
        .key("abrir-ficha")
        .diana()
        .role("button")
        .label(crate::idioma::dicho(tf!("Ver la ficha de {cual}")))
        .on_press(move |s: &mut State, tx: &mut Tx| pulsar(s, &desde_titulo, tx))
        .on_key(move |s: &mut State, ev, tx| elegidas::tecla(s, &con_teclas, ev, tx));
    let titulo = voz::con_acciones(titulo, &f.id, opciones);
    // El título se pulsa por su cuenta y se queda el puntero: sin esto no se podría coger la fila por el nombre.
    que_se_coge(s, l, titulo, f, ofrecida)
}

/// Todo lo que se hace con una fila, se dibuje como se dibuje: abrirla, elegirla, cogerla, su menú y sus teclas.
fn con_lo_suyo(
    s: &State,
    l: &Lienzo,
    f: &Fila,
    opciones: &[descarga::Opcion],
    ofrecida: bool,
    fila: El,
) -> El {
    let abrir = f.id.clone();
    let elegida = s.descarga_abierta.as_ref() == Some(&f.id);
    let escogida = s.elegidas.tiene(&f.id);
    let fila = fila
        .key(format!("descarga-{}", f.id))
        .role("listitem")
        .self_stretch()
        .mx(-12.0)
        .px(12.0)
        .radius(l.tk.r_ctl)
        .label(voz::nombre(s, f))
        .description(voz::detalle(s, f))
        .on_press(move |s: &mut State, tx: &mut Tx| pulsar(s, &abrir, tx))
        .focusable(false);
    let fila = voz::con_acciones(fila, &f.id, opciones);
    // El menú del botón derecho es el mismo para todas: cambia lo que cada una admite.
    let suya = f.id.clone();
    let fila = fila.on_secondary_press(move |s: &mut State, donde, tx| {
        // Sobre una de las elegidas, el menú es de todas.
        if s.elegidas.tiene(&suya) && s.elegidas.cuantas() > 1 {
            elegidas::abrir_menu(s, donde, tx);
        } else {
            entregar::abrir_menu(s, &suya, donde, tx);
        }
    });
    let fila = que_se_coge(s, l, fila, f, ofrecida);
    let fila = if s.cola.contains(&f.id) {
        que_se_ordena(s, l, fila, f)
    } else {
        fila
    };
    // Y se ve con Espacio.
    let fila = if ofrecida {
        let suya = f.id.clone();
        fila.on_key(move |s: &mut State, ev, tx| entregar::espacio(s, &suya, ev, tx))
    } else {
        fila
    };
    let fila = fila
        .children(super::momentos::repaso(s, l, &f.id))
        .press_fill(l.tk.fill[2]);
    let fila = if f.motor == EngineKind::Directa {
        let (aqui, encima) = (f.id.clone(), f.id.clone());
        fila.on_drop_text(move |s: &mut State, texto, _: &mut Tx| relevo::soltar(s, &aqui, texto))
            .on_drop_hover(move |s: &mut State, dentro, _: &mut Tx| {
                s.soltando_en = dentro.then(|| encima.clone());
            })
    } else {
        fila
    };
    if s.soltando_en.as_ref() == Some(&f.id) {
        fila.fill(l.tk.accent.alpha(0.16))
    } else if escogida {
        fila.fill(l.tk.accent.alpha(0.12))
    } else if elegida {
        fila.fill(l.tk.fill[2])
    } else {
        fila.hover_fill(l.tk.fill[1])
    }
}

/// Una que espera se lleva a otro puesto de la cola arrastrándola; con ella van las demás elegidas que esperan.
fn que_se_ordena(s: &State, l: &Lienzo, fila: El, f: &Fila) -> El {
    let (encima, cae) = (f.id.clone(), f.id.clone());
    let detras = |p: rune::PointerEvent| p.y > p.h / 2.0;
    let hueco = s
        .elegidas
        .hueco
        .as_ref()
        .filter(|(id, _)| *id == f.id)
        .map(|(_, detras)| {
            // Una por lado, y sin camino: la misma pieza de un borde al otro tacharía el nombre.
            let raya = el()
                .key(if *detras {
                    "hueco-detras"
                } else {
                    "hueco-delante"
                })
                .h(3.0)
                .radius(1.5)
                .inert()
                .transition(Transition::none())
                .fill(l.tk.accent);
            if *detras {
                raya.pin(Some(0.0), None, Some(0.0), Some(-2.0))
            } else {
                raya.pin(Some(0.0), Some(-2.0), Some(0.0), None)
            }
        });
    // En el margen de la fila: dentro le quitaría sitio al texto y movería la equis.
    let asa = el()
        .key("asa")
        .w(16.0)
        .pin(Some(-2.0), Some(0.0), None, Some(0.0))
        .center()
        .a11y_hidden()
        .group_opacity(0.0, 0.7)
        .child(icon(&icons::ASA, 16.0).color(l.tk.tinta[1]));
    fila.on_payload_hover(move |s: &mut State, h, _: &mut Tx| {
        if !h.payload().is::<EnLaMano>() {
            return;
        }
        match h.point().filter(|_| !h.left()) {
            Some(p) => s.elegidas.hueco = Some((encima.clone(), detras(p))),
            // Al pasar a otra, la suya ya ha podido decir dónde cae.
            None if s
                .elegidas
                .hueco
                .as_ref()
                .is_some_and(|(id, _)| *id == encima) =>
            {
                s.elegidas.hueco = None;
            }
            None => {}
        }
    })
    .on_payload_drop_as(move |s: &mut State, lleva: &EnLaMano, p, _: &mut Tx| {
        // El anillo, donde cae: si no, saldría donde se cogió.
        s.brillos.pulsar(p.window_x, p.window_y);
        elegidas::caer(s, lleva, &cae, detras(p));
    })
    .child(asa)
    .children(hueco)
}

/// Por donde se coge una descarga: la fila y su título. La que espera va a otro puesto de la cola, y lo que va con el
/// puntero dice qué se lleva; la terminada y limpia (`ofrecida`) se lleva a otra app.
fn que_se_coge(s: &State, l: &Lienzo, pieza: El, f: &Fila, ofrecida: bool) -> El {
    let pieza = if ofrecida {
        let suya = f.id.clone();
        pieza.drag_out(move |s: &State| {
            if s.elegidas.tiene(&suya) && s.elegidas.cuantas() > 1 {
                elegidas::arrastre(s)
            } else {
                entregar::arrastre(s, &suya)
            }
        })
    } else {
        pieza
    };
    if !s.cola.contains(&f.id) {
        return pieza;
    }
    let titulo = f.titulo();
    let nombre = move |s: &State, id: &str| {
        let van = s.cola.iter().filter(|h| s.elegidas.tiene(h)).count();
        if s.elegidas.tiene(id) && van > 1 {
            tf!("{} descargas", formato::cantidad(van as u64))
        } else {
            titulo.clone()
        }
    };
    let (lienzo, lleva, suya) = (l.clone(), f.id.clone(), f.id.clone());
    pieza
        .on_drag_payload(move |s: &State| elegidas::en_la_mano(s, &lleva))
        .on_payload_drag_start(|s: &mut State, lleva, _: &mut Tx| elegidas::coger(s, lleva))
        .on_payload_drag_end(|s: &mut State, _, _: &mut Tx| elegidas::dejar(s))
        .drag_preview(move |s: &State| {
            row()
                .h(36.0)
                .px(14.0)
                .items_center()
                .radius(lienzo.tk.r_ctl)
                .fill(lienzo.tk.bg[2])
                .border(1.0, lienzo.tk.accent)
                .shadow(6.0, 18.0, Color::BLACK.alpha(0.35))
                .child(titulo_de(&lienzo, nombre(s, &suya)).max_w(280.0))
        })
}

/// Lado del icono que dice qué es.
pub(super) const QUE_ES: f32 = 40.0;

/// Qué clase de cosa es, con tanta agua como lleva: llena, si ya está.
pub(super) fn que_es(s: &State, l: &Lienzo, f: &Fila, alto: f32) -> El {
    super::vistazo::de_fila_de_descarga(s, l, f, [ancho_de_que_es(alto), alto])
}

/// Lo mismo, y al señalarla enseña los momentos del vídeo que lleva bajado.
fn que_es_y_se_hojea(s: &State, l: &Lienzo, f: &Fila) -> El {
    let clave = format!("que-es-{}", f.id);
    let cual =
        crate::hojear::se_hojea_la_fila(s, f).then(|| crate::hojear::Cual::Descarga(f.id.clone()));
    let pieza = que_es(s, l, f, QUE_ES);
    if cual.is_none() {
        return pieza;
    }
    super::hojear::fila(s, el().key(clave).child(pieza), cual, "descargas")
}

/// Lo ancha que es la miniatura de una descarga de ese alto: con la forma de las de Buscar.
pub(super) fn ancho_de_que_es(alto: f32) -> f32 {
    (alto * 1.4).round()
}

/// Lo que lleva hecho. La de una que ha fallado va a trozos: se distingue sin depender del color, que
/// en un tema cálido se parece al de las que van bien.
pub(super) fn barra(l: &Lienzo, f: &Fila) -> El {
    const ALTO: f32 = 4.0;
    let hecho = (f.progreso / 100.0).clamp(0.0, 1.0) as f32;
    let fallo = f.estado == EstadoDescarga::Error;
    let color = match f.estado {
        EstadoDescarga::Descargando => l.tk.accent,
        EstadoDescarga::Error => Color::TRANSPARENT,
        _ => l.tk.tinta[2],
    };
    let mal = l.tk.bad;
    Progress::new(Some(hecho))
        .height(ALTO)
        .color(color)
        .build(&l.k)
        .label(crate::idioma::dicho(tf!(
            "{} de {}",
            if f.comprobando {
                t!("Comprobación")
            } else {
                t!("Progreso")
            },
            f.titulo()
        )))
        .w_full()
        .children(fallo.then(|| {
            el().key("a-trozos")
                .absolute(0.0, 0.0)
                .w_full()
                .h(ALTO)
                .inert()
                .a11y_hidden()
                .shape_with(move |[w, h], _| {
                    const TROZO: f32 = 9.0;
                    const HUECO: f32 = 4.0;
                    let fin = w * hecho;
                    let mut dibujo = Shape::new();
                    let mut x = 0.0;
                    while x < fin {
                        let hasta = (x + TROZO).min(fin);
                        dibujo = dibujo.fill(vec![[x, 0.0], [hasta, 0.0], [hasta, h], [x, h]], mal);
                        x += TROZO + HUECO;
                    }
                    dibujo
                })
        }))
}

/// Letras del botón que caben junto al nombre en una lista estrecha: las de «Actualizar».
const CABE_AL_LADO: usize = 10;

/// Pulsar una fila abre su ficha; con ⌘ o ⇧ la elige, y con dos pulsaciones se abre, como en el Finder.
fn pulsar(s: &mut State, id: &str, tx: &mut Tx) {
    let mods = tx.mods();
    if mods.shift {
        elegidas::tocar_a_la_vista(s, id, Toque::Hasta, tx);
    } else if mods.cmd {
        elegidas::tocar_a_la_vista(s, id, Toque::Suma, tx);
    } else if tx.press_clicks() == 2 {
        // La ficha se queda como la ha dejado la primera.
        entregar::abrir_lo_suyo(s, id, tx);
    } else if tx.press_clicks() < 2 {
        elegidas::soltar(s);
        alternar_ficha(s, id);
    }
}

/// Abre la ficha de una descarga, o la cierra si ya es la que se ve.
pub(crate) fn alternar_ficha(s: &mut State, id: &str) {
    let otra = s.descarga_abierta.as_deref() != Some(id);
    runtime::mirar(s, otra.then(|| id.to_owned()));
}

fn hueco_de(s: &State, l: &Lienzo, una: bool) -> Hueco {
    match (una, apretada(s, l)) {
        (true, true) => Hueco::Breve,
        (_, false) => Hueco::Renglon,
        (false, true) => Hueco::Columna,
    }
}

/// Cómo va, en su fila. En un renglón de `cabe` no crece ni se corta: un aviso se dice con las palabras que caben.
fn situacion_de_fila(s: &State, l: &Lienzo, f: &Fila, cabe: Option<f32>) -> El {
    let hueco = hueco_de(s, l, cabe.is_some());
    let mut frases = descarga::frases(s, f, hueco);
    if descarga::salida(s, f).is_some() {
        frases.iter_mut().for_each(sin_mandar_reintentar);
    }
    if let Some(mut queda) = cabe {
        // Lo que ocupa cede antes que un aviso: si no caben los dos enteros, va al señalarlo.
        let ocupan: f32 = frases
            .iter()
            .map(|f| con_su_icono(l, &crate::idioma::dicho(f.texto.clone())) + 8.0)
            .sum();
        if ocupan > queda && frases.len() > 1 && frases.iter().any(es_aviso) {
            let dichos: Vec<String> = frases
                .extract_if(.., |frase| !es_aviso(frase))
                .map(|frase| frase.texto)
                .collect();
            if let Some(aviso) = frases.first_mut() {
                let ayuda = aviso.ayuda.take().into_iter().chain([dichos.join(" · ")]);
                aviso.ayuda = Some(ayuda.collect::<Vec<_>>().join("\n\n"));
            }
        }
        for frase in &mut frases {
            if es_aviso(frase) {
                acortar(l, frase, &descarga::en_pocas_palabras(s, f), queda);
            }
            queda -= con_su_icono(l, &frase.texto) + 8.0;
        }
    }
    juntas(l, frases, |_| cabe.is_some(), hueco)
}

/// Lo mismo en el panel de la barra, donde solo hay `cabe` de ancho: de lo que va separado por puntos, lo que cabe entero, y no una palabra a
/// medias. Un aviso puede crecer.
pub(super) fn situacion_hasta(s: &State, l: &Lienzo, f: &Fila, cabe: f32) -> El {
    situacion_en(s, l, f, hueco_de(s, l, true), cabe, false)
}

/// Lo mismo, diciendo cuánto se cuenta: en la ficha hay sitio para decir de cuánto aunque en su fila no lo haya. Con `en_dos`,
/// lo que queda baja a otro renglón antes que perderse.
pub(super) fn situacion_en(
    s: &State,
    l: &Lienzo,
    f: &Fila,
    hueco: Hueco,
    cabe: f32,
    en_dos: bool,
) -> El {
    let mut frases = descarga::frases(s, f, hueco);
    if descarga::salida(s, f).is_some() {
        frases.iter_mut().for_each(sin_mandar_reintentar);
    }
    let resto = f.restante.map(descarga::lo_que_queda);
    let tamano = f.tamano.map(descarga::de_cuanto);
    for frase in frases.iter_mut().filter(|frase| !es_aviso(frase)) {
        let entero = crate::idioma::dicho(frase.texto.clone());
        let cede = Cede {
            tamano: tamano.as_deref(),
            resto: resto.as_deref(),
            en_dos,
        };
        let corto = lo_que_cabe_entero(&entero, &cede, |t| {
            // Se pinta con las cifras de un mismo ancho, que es el del cero.
            let t = t.replace(|c: char| c.is_ascii_digit(), "0");
            mide(&t, l.k.ty.text_small) + 1.0 <= cabe
        });
        if corto != entero {
            frase.ayuda.get_or_insert_with(|| entero.clone());
            frase.entera = Some(entero);
            frase.texto = corto;
        }
    }
    juntas(l, frases, |frase| !es_aviso(frase), hueco)
}

/// Lo que cede cuando no cabe todo.
#[derive(Default)]
struct Cede<'a> {
    /// De cuánto, que va pegado a lo que lleva.
    tamano: Option<&'a str>,
    /// Lo que le queda.
    resto: Option<&'a str>,
    /// Lo que le queda puede ir debajo.
    en_dos: bool,
}

/// Quita partes por el final hasta que quepa: a cuánto van entre todas ya lo dice la cabecera. Después cede de cuánto es, y
/// lo último, lo que le queda. Cuánto lleva se dice siempre.
fn lo_que_cabe_entero(texto: &str, cede: &Cede<'_>, cabe: impl Fn(&str) -> bool) -> String {
    let mut partes: Vec<&str> = texto.split(" · ").collect();
    loop {
        let dicho = partes.join(" · ");
        if partes.len() < 2 || cabe(&dicho) {
            return dicho;
        }
        if let Some(sobra) = (1..partes.len()).rfind(|i| Some(partes[*i]) != cede.resto) {
            partes.remove(sobra);
            continue;
        }
        // Solo quedan lo que lleva y lo que le queda.
        let [lleva, resto] = partes[..] else {
            return dicho;
        };
        let solo = cede.tamano.and_then(|t| lleva.strip_suffix(t));
        let sin_tamano = format!("{} · {resto}", solo.unwrap_or(lleva).trim_end());
        return if cabe(&sin_tamano) {
            sin_tamano
        } else if cede.en_dos {
            format!("{lleva}\n{resto}")
        } else {
            lleva.to_owned()
        };
    }
}

/// Lo mismo entero, una cosa debajo de otra: donde no hay ancho para ponerlas al lado.
pub(super) fn situacion_en_columna(s: &State, l: &Lienzo, f: &Fila) -> El {
    let mut frases = descarga::frases_en_ficha(s, f, Hueco::Columna);
    if descarga::salida(s, f).is_some() {
        frases.iter_mut().for_each(sin_mandar_reintentar);
    }
    let base = juntas(l, frases, |_| false, Hueco::Columna);
    if !f.terminada() {
        return base;
    }
    let Some(op) = crate::opinion::si_avisa(s.opiniones.get(&f.id)) else {
        return base;
    };
    col()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(base)
        .child(opinion_linea(l, op))
}

/// Pone las frases seguidas. En un renglón, las que digan `una`.
fn juntas(l: &Lienzo, mut frases: Vec<Frase>, una: impl Fn(&Frase) -> bool, hueco: Hueco) -> El {
    if frases.len() == 1
        && let Some(sola) = frases.pop()
    {
        let una = una(&sola);
        return pintar(l, sola, una);
    }
    // En estrecho no caben el tamaño y el análisis en la misma línea.
    let caja = if hueco == Hueco::Columna {
        col().gap(4.0)
    } else {
        row().gap(8.0).items_center()
    };
    caja.w_full()
        .min_w(0.0)
        .children(frases.into_iter().enumerate().map(|(i, frase)| {
            let una = una(&frase);
            let pieza = pintar(l, frase, una);
            // La primera es lo que ocupa: corta, y a medias no dice nada.
            if i == 0 && una {
                pieza.shrink_by(0.0)
            } else if i == 0 {
                pieza
            } else {
                pieza.shrink()
            }
        }))
}

/// El botón que lo arregla está a su lado, en la fila y en la ficha, y puede llamarse de otra manera: la frase dice qué
/// ha pasado, y no qué pulsar. Solo al pintarla: por la entera se sabe qué tiene arreglo.
fn sin_mandar_reintentar(frase: &mut Frase) {
    let cortas = [
        (
            t!("Se ha parado sin decir por qué. Pulsa Reintentar"),
            t!("Se ha parado"),
        ),
        (
            t!("Se cortó la conexión. Pulsa Reintentar"),
            t!("Se cortó la conexión"),
        ),
        (
            t!("Falló el disco o la conexión. Pulsa Reintentar"),
            t!("Falló el disco o la conexión"),
        ),
    ];
    let dicha = undaload_idioma::frase(&frase.texto).into_owned();
    if let Some((_, corta)) = cortas.into_iter().find(|(entera, _)| *entera == dicha) {
        frase.texto = corta.to_owned();
        // Que no se sabe por qué también es saber algo.
        if corta == t!("Se ha parado") {
            frase.ayuda = Some(t!("Se ha parado sin decir por qué").to_owned());
        }
    }
}

/// Línea breve con la opinión de Undine; ámbar con icono si sube la cautela, neutra si encaja.
pub(super) fn opinion_linea(l: &Lienzo, op: &undaload_brain::opinar::Opinion) -> El {
    if op.veredicto.escala() {
        estado(l, &icons::DUDOSO, op.frase(), l.tk.warn).key("opinion-undine")
    } else {
        estado(l, &icons::ASISTENTE, op.frase(), l.tk.tinta[2]).key("opinion-undine")
    }
}

fn pintar(l: &Lienzo, frase: Frase, una: bool) -> El {
    let suyo = frase.icono;
    let con_icono = |de_serie: &'static rune::Icon, texto: String| {
        let icono = suyo.unwrap_or(de_serie);
        let pieza = if una { estado_corto } else { estado };
        pieza(l, icono, texto, color(l, frase.tinte))
    };
    let pieza = match frase.tinte {
        Tinte::Dato if frase.texto.contains('\n') => text(formato::juntas(&frase.texto))
            .font(l.k.ty.text_small)
            .color(l.tk.tinta[2])
            .wrap()
            .font_features([(*b"tnum", 1)]),
        Tinte::Dato => {
            let pieza = dato(l, frase.texto).font_features([(*b"tnum", 1)]);
            if una { pieza } else { pieza.wrap() }
        }
        Tinte::EnMarcha => row()
            .gap(8.0)
            .items_center()
            .child(olita(l))
            .child(dato(l, frase.texto)),
        Tinte::Bien => con_icono(&icons::SALUD, frase.texto),
        Tinte::Atasco => con_icono(&icons::EN_COLA, frase.texto),
        Tinte::Aviso | Tinte::Mal => con_icono(&icons::ALERTA, frase.texto),
    };
    con_lo_que_decia(pieza, frase.ayuda, frase.entera)
}

pub(super) fn color(l: &Lienzo, tinte: Tinte) -> Color {
    match tinte {
        Tinte::Dato => l.tk.tinta[1],
        Tinte::EnMarcha => l.tk.accent,
        Tinte::Bien => l.tk.ok,
        Tinte::Aviso | Tinte::Atasco => l.tk.warn,
        Tinte::Mal => l.tk.bad,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// En el panel de la barra se leía «En pausa · 32 % · Muy buena · 10…».
    #[test]
    fn lo_que_no_cabe_se_quita_por_partes_y_no_a_media_palabra() {
        let hasta = |n: usize| {
            let nada = Cede::default();
            lo_que_cabe_entero("En pausa · 32 % · Muy buena · 1080p", &nada, |t| {
                t.chars().count() <= n
            })
        };
        assert_eq!(hasta(40), "En pausa · 32 % · Muy buena · 1080p");
        assert_eq!(hasta(30), "En pausa · 32 % · Muy buena");
        assert_eq!(hasta(20), "En pausa · 32 %");
        assert_eq!(hasta(3), "En pausa", "algo hay que decir");
        // Lo que queda se lee aunque no quepa a cuánto va.
        let mut cede = Cede {
            resto: Some("quedan 4 min"),
            ..Cede::default()
        };
        let bajando = |n: usize| {
            lo_que_cabe_entero("64 % · 8,6 MB/s · quedan 4 min", &cede, |t| {
                t.chars().count() <= n
            })
        };
        assert_eq!(bajando(40), "64 % · 8,6 MB/s · quedan 4 min");
        assert_eq!(bajando(25), "64 % · quedan 4 min");
        assert_eq!(bajando(10), "64 %");
        // En la ficha ceden la velocidad y luego de cuánto; lo que queda, debajo antes que perderse.
        cede.tamano = Some("de 6,4 GB");
        cede.en_dos = true;
        let en_ficha = |n: usize| {
            let entero = "64 % de 6,4 GB · 8,6 MB/s · quedan 4 min";
            lo_que_cabe_entero(entero, &cede, |t| t.chars().count() <= n)
        };
        assert_eq!(en_ficha(40), "64 % de 6,4 GB · 8,6 MB/s · quedan 4 min");
        assert_eq!(en_ficha(30), "64 % de 6,4 GB · quedan 4 min");
        assert_eq!(en_ficha(20), "64 % · quedan 4 min");
        assert_eq!(en_ficha(15), "64 % de 6,4 GB\nquedan 4 min");
    }

    /// La curva empieza después de lo que dice `escrita`: tiene que ser verdad.
    #[test]
    fn la_curva_empieza_despues_de_la_ultima_cifra() {
        use crate::theme;
        use rune::{App, Env};
        for velocidad in [0, 999, 1_250_000, 80_000_000, 1_020_000_000_u64] {
            for ancho in [390.0, 720.0, 1120.0, 2560.0] {
                let app = App::new(crate::app_spec_aislada());
                let mut rt = app.headless_runtime((ancho, 740.0), Env::new(true, 1.0));
                let escena = crate::escenas::ESCENAS.iter().find(|e| e.0 == "descargas");
                escena.expect("escena").1(&mut rt.state);
                for t in &mut rt.state.transferencias {
                    t.velocidad = t.velocidad.map(|_| velocidad / 2);
                    t.subida = t.subida.map(|_| velocidad / 3);
                }
                for _ in 0..2 {
                    rt.frame(0.0);
                    rt.settle_all();
                }
                let letra = theme::kit(theme::Tema::Claro, false, Default::default())
                    .ty
                    .text_small;
                for e in rt.elements() {
                    let Some(nombre) = e.key.as_deref().and_then(|k| k.strip_prefix("cifra-"))
                    else {
                        continue;
                    };
                    let dentro = format!("{}/", e.path);
                    let elementos = rt.elements();
                    let textos: Vec<_> = elementos
                        .iter()
                        .filter(|x| x.path.starts_with(&dentro) && x.text.is_some())
                        .collect();
                    let [n, unidad] = textos[..] else {
                        panic!("{nombre}: {} textos", textos.len())
                    };
                    let cifra = Cifra {
                        nombre: "",
                        n: n.text.clone().unwrap_or_default(),
                        unidad: unidad.text.clone().unwrap_or_default(),
                        cuerpo: if nombre == "Bajando a" { 34.0 } else { 22.0 },
                        ancho: 0.0,
                    };
                    let real = unidad.rect[0] + unidad.rect[2] - e.rect[0];
                    let sobra = cifra.escrita(letra) - real;
                    assert!(
                        sobra.abs() <= HOLGURA,
                        "{nombre} {} {}: sobran {sobra}",
                        cifra.n,
                        cifra.unidad
                    );
                }
            }
        }
    }
}
