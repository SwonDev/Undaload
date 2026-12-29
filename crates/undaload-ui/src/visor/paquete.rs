//! Lo que trae un paquete de macOS: la app, con su icono, su versión, quién la firma, en qué Mac va y qué permisos
//! pedirá, y lo que viene al lado. No se ejecuta nada suyo.
//!
//! Lo que se sabe está en [`crate::programas::visto`], que lo mira una vez: aquí solo se pinta y se instala o se
//! abre con el mismo botón que en todas partes.

use std::path::Path;

use crate::idioma::text;
use rune::{El, KeyEvent, SurfaceFit, TextStyle, Tx, col, el, row};
use rune_kit::{Button, ControlSize};
use undaload_engines::programa::{App, Cosa, Mirado, Trae};
use undaload_engines::store::Marca;

use super::{Partes, Pase, Visor};
use crate::descarga::Que;
use crate::formato;
use crate::icons::{self, grande};
use crate::programas::{self, visto};
use crate::state::State;
use crate::vista::{
    Lienzo, bloque, con_agua_al_pie, espera_de_visor, estado, fallo_de_visor, hoja_sobre_el_agua,
    par_que_se_copia, principal,
};

const CLAVE: &str = "paquete";
const ANCHO: f32 = 560.0;
/// Lado del icono de la app.
const ICONO: f32 = 84.0;

#[derive(Debug)]
struct Paquete {
    /// Con qué se conoce: su descarga o su ruta.
    id: String,
}

/// ¿Es de los que se enseñan así? Los demás programas se explican.
fn lo_es(ruta: &Path) -> bool {
    ruta.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["dmg", "pkg"].iter().any(|t| e.eq_ignore_ascii_case(t)))
}

pub(super) fn nuevo(s: &mut State, pase: &Pase) -> Box<dyn Visor> {
    if !lo_es(pase.ruta()) {
        return super::documento::nuevo(s, pase);
    }
    // De una descarga con varios, el que se ha mirado puede ser otro.
    let suya = pase.descarga.clone().filter(|id| {
        visto::ruta_de(s, id).is_some_and(|r| {
            let suyo = visto::mirado(s, id).map_or_else(|| r.clone(), |m| m.en(&r));
            suyo == pase.ruta()
        })
    });
    let id = suya.unwrap_or_else(|| visto::clave_de_ruta(pase.ruta()));
    visto::pedir(s, &id);
    Box::new(Paquete { id })
}

/// El icono, el nombre y de quién es.
fn cabeza(s: &State, l: &Lienzo, id: &str, titulo: String, debajo: Option<String>) -> El {
    let lado = l.k.text_size(ICONO);
    let dibujo = el().key("icono-del-programa").size(lado, lado);
    let dibujo = match visto::icono(s, id) {
        Some(icono) => dibujo.pixels_fit(icono.pixels(), SurfaceFit::Fit),
        None => dibujo
            .radius(l.tk.r_card)
            .fill(l.tk.fill[1])
            .center()
            .child(rune::icon(&icons::grande::PROGRAMA, lado * 0.5).color(l.tk.tinta[1])),
    };
    row()
        .w_full()
        .gap(16.0)
        .items_center()
        // Al lado va su nombre.
        .child(dibujo.inert().a11y_hidden())
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(
                    text(titulo)
                        .role("heading")
                        .font(l.k.text(TextStyle::new(24.0, 700.0).lh(30.0)))
                        .color(l.tk.tinta[0])
                        .wrap_anywhere(),
                )
                .children(debajo.map(|d| text(d).font(l.k.ty.ui).color(l.tk.tinta[1]).wrap())),
        )
}

/// Lo que toca hacer con él, y enseñar dónde está.
fn botones(s: &State, l: &Lienzo, id: &str) -> El {
    let oferta = visto::oferta(s, id);
    let boton = |nombre: String, que: Que, manda: bool| {
        let id = id.to_owned();
        let mut b = Button::new(crate::idioma::dicho(nombre)).control_size(ControlSize::Large);
        if manda {
            b = b.skin(principal(&l.k, &l.tk));
        }
        b.on_press(move |s: &mut State, tx: &mut Tx| hacer(s, &id, que, tx))
            .build(&l.k)
            .key(format!("paquete-{}", que.clave()))
    };
    let instala = oferta
        .as_ref()
        .and_then(|o| o.instalar.as_ref())
        .filter(|(_, no)| no.is_none())
        .map(|(nombre, _)| boton((*nombre).to_owned(), Que::Instalar, true));
    let abre = oferta
        .as_ref()
        .filter(|o| o.abrir)
        .map(|_| boton(t!("Abrir").to_owned(), Que::AbrirApp, instala.is_none()));
    row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .children(instala)
        .children(abre)
        .child(
            Button::new(t!("Mostrar en el Finder"))
                .control_size(ControlSize::Large)
                .on_press(super::mostrar_en_finder)
                .build(&l.k)
                .key("paquete-finder"),
        )
}

fn hacer(s: &mut State, id: &str, que: Que, tx: &mut Tx) {
    if que == Que::AbrirApp {
        visto::abrir_puesta(s, id, tx);
    } else {
        // Lo que venga se pregunta en su cuadro o en la ficha de la descarga, que están debajo.
        super::cerrar(s);
        programas::preparar(s, id);
    }
}

fn datos(l: &Lienzo, app: &App) -> El {
    let mut hay: Vec<(&str, String)> = Vec::new();
    hay.extend(app.version.clone().map(|v| (t!("Versión"), v)));
    hay.push((
        t!("Firma"),
        match (&app.firma, app.no_cuadra) {
            (_, true) => t!("No corresponde a lo que trae").to_owned(),
            (Some(f), _) => programas::dicho_de_firma(f).1,
            (None, _) => t!("Se mira al instalarla").to_owned(),
        },
    ));
    if let Some(p) = app.procesadores {
        let dicho = match (p.apple, p.intel) {
            (true, true) => t!("Apple Silicon e Intel"),
            (true, false) => t!("Apple Silicon"),
            (false, true) => t!("Intel"),
            (false, false) => t!("Intel de 32 bits"),
        };
        hay.push((t!("Procesador"), dicho.to_owned()));
    }
    hay.extend(
        app.minimo
            .as_ref()
            .map(|m| ("macOS", tf!("{m} o posterior"))),
    );
    hay.push((t!("Ocupa"), formato::tamano(app.ocupa)));
    if !app.identificador.is_empty() {
        hay.push((t!("Identificador"), app.identificador.clone()));
    }
    bloque(
        l,
        t!("Qué es"),
        hay.into_iter().map(|(que, valor)| {
            par_que_se_copia(l, que, &valor)
                .role("listitem")
                .label(crate::idioma::dicho(format!("{que}: {valor}")))
        }),
    )
}

fn renglon(l: &Lienzo, dicho: String, derecha: Option<String>) -> El {
    row()
        .w_full()
        .gap(16.0)
        .py(l.aire(10.0))
        .items_center()
        .role("listitem")
        .child(
            text(dicho)
                .font(l.k.ty.ui)
                .color(l.tk.tinta[0])
                .wrap_anywhere()
                .grow(1.0)
                .min_w(0.0),
        )
        .children(derecha.map(|d| {
            text(d)
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[1])
        }))
}

fn permisos(l: &Lienzo, app: &App) -> El {
    let filas: Vec<El> = if app.permisos.is_empty() {
        vec![renglon(
            l,
            t!("No dice que vaya a pedir ninguno").to_owned(),
            None,
        )]
    } else {
        app.permisos
            .iter()
            .map(|p| renglon(l, p.clone(), None))
            .collect()
    };
    bloque(l, t!("Permisos que puede pedirte"), filas)
}

fn cosas(l: &Lienzo, titulo: &str, cuales: &[Cosa], mas: usize) -> Option<El> {
    let mut filas: Vec<El> = cuales
        .iter()
        .map(|c| renglon(l, c.nombre.clone(), Some(formato::tamano(c.ocupa))))
        .collect();
    if mas > 0 {
        filas.push(renglon(l, tf!("Y {mas} más"), None));
    }
    (!filas.is_empty()).then(|| bloque(l, titulo, filas))
}

fn hoja(s: &State, l: &Lienzo, id: &str, titulo: &str, m: &Mirado) -> El {
    let (nombre, debajo) = match &m.trae {
        Trae::App(app) => (
            app.nombre.clone(),
            Some(match visto::como_esta(s, app) {
                visto::Puesto::No => t!("App para Mac").to_owned(),
                visto::Puesto::AlDia => t!("Ya está en Aplicaciones").to_owned(),
                visto::Puesto::Otra => {
                    match visto::puesta(s, app).and_then(|p| p.version.clone()) {
                        Some(v) => tf!("En Aplicaciones tienes la {v}"),
                        None => t!("En Aplicaciones tienes otra versión").to_owned(),
                    }
                }
            }),
        ),
        Trae::Paquete(autor) => (
            titulo.to_owned(),
            Some(match autor {
                Some(autor) => {
                    tf!("Instalador de macOS. Lo firma {autor} y Apple lo ha revisado")
                }
                None => t!("Instalador de macOS").to_owned(),
            }),
        ),
        Trae::Imagen(dentro) => (titulo.to_owned(), Some(tf!("Dentro viene «{dentro}»"))),
        Trae::Varias(cuales) => (titulo.to_owned(), Some(tf!("Trae {} apps", cuales.len()))),
        Trae::Nada => (
            titulo.to_owned(),
            Some(t!("Imagen de disco, sin ninguna app").to_owned()),
        ),
    };
    let mut cuerpo = col()
        .w_full()
        .max_w(ANCHO)
        .gap(24.0)
        .child(cabeza(s, l, id, nombre, debajo))
        .children(visto::aviso(s, id).map(|(sirve, dicho)| {
            let (icono, color) = if sirve {
                (&icons::INFO, l.tk.tinta[1])
            } else {
                (&icons::ALERTA, l.tk.warn)
            };
            estado(l, icono, dicho, color)
        }))
        .child(botones(s, l, id));
    let al_lado = match &m.trae {
        Trae::App(app) => {
            cuerpo = cuerpo.child(datos(l, app)).child(permisos(l, app));
            t!("También trae")
        }
        Trae::Varias(cuales) => {
            cuerpo = cuerpo.child(bloque(
                l,
                t!("Las apps"),
                cuales.iter().map(|c| renglon(l, c.clone(), None)),
            ));
            t!("También trae")
        }
        Trae::Paquete(_) | Trae::Imagen(_) | Trae::Nada => t!("Lo que trae"),
    };
    cuerpo.children(cosas(l, al_lado, &m.cosas, m.mas))
}

impl Visor for Paquete {
    fn agua(&self, s: &State) -> bool {
        if visto::mirado(s, &self.id).is_some() {
            con_agua_al_pie(s)
        } else {
            visto::fallo(s, &self.id).is_some()
        }
    }

    fn pintar(&self, s: &State, l: &Lienzo, pase: &Pase) -> Partes {
        let dentro = match visto::mirado(s, &self.id) {
            Some(m) => hoja(s, l, &self.id, &pase.titulo, m),
            None => {
                let que = match visto::fallo(s, &self.id) {
                    Some(motivo) => fallo_de_visor(s, l, &grande::PROGRAMA, motivo),
                    None => espera_de_visor(s, l, &grande::PROGRAMA, t!("Mirando lo que trae")),
                };
                return Partes {
                    fijos: true,
                    ..Partes::de(que)
                };
            }
        };
        Partes {
            fijos: true,
            ..Partes::de(hoja_sobre_el_agua(s, l, CLAVE, dentro))
        }
    }

    fn listo(&self) -> bool {
        true
    }

    fn tecla(&mut self, _: &mut State, _: &mut Pase, ev: &KeyEvent, tx: &mut Tx) -> bool {
        super::documento::rodar_con_teclas(CLAVE, ev, tx)
    }

    fn marca(&self) -> Option<Marca> {
        None
    }
}
