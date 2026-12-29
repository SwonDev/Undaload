//! Lo que se ve de las extensiones de la persona: sus piezas, la columna de cada descarga, el cuadro que se lee antes de
//! ponerlas y su lista en Ajustes.
//!
//! Ellas no pintan: dicen qué cifra o qué barras, y aquí se dibujan con lo de la app. Sin ninguna puesta no sale nada.

use crate::idioma::text;
use rune::{El, TextStyle, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Switch, TextArea};
use undaload_extensiones::trato::{Formato, Orden, Pieza, Valor};
use undaload_extensiones::{Clase, Hace};

use super::Lienzo;
use super::ajustes::{self, Ajuste, Mando};
use super::bloques::superficie;
use super::dialogos::{self, Partes, con_tope, hueco};
use super::piezas::{DIANA, Dice as _, dato, estado, linea, principal};
use crate::formato;
use crate::icons;
use crate::menus::{self, Sobre};
use crate::mis_extensiones::{self, Cuadro, Paso, Puesta};
use crate::state::{Dialogo, State};

/// Lo que ocupa la columna de una extensión en la lista de Descargas.
pub(super) const COLUMNA: f32 = 92.0;
/// Alto de las barras de una pieza.
const BARRAS: f32 = 56.0;
/// Con más, sus nombres no caben debajo y se leen al señalarlas.
const CON_NOMBRE: usize = 8;
/// Filas de una lista que se ven sin deslizar.
const LISTA: f32 = 260.0;
/// Descargas de ejemplo que se enseñan en el cuadro.
const EJEMPLOS: usize = 4;

/// Un valor, escrito por la app en el idioma de la persona.
pub(super) fn escrito(valor: &Valor, como: Formato) -> String {
    let n = match valor {
        Valor::Texto(t) => return t.clone(),
        Valor::Numero(n) => *n,
    };
    let entero = n.max(0.0) as u64;
    match como {
        Formato::Bytes => formato::tamano(entero),
        Formato::BytesPorSegundo => formato::velocidad(entero),
        Formato::Porcentaje => tf!("{} %", formato::decimal(n)),
        Formato::Segundos => formato::duracion(entero),
        Formato::Numero | Formato::Texto if n >= 0.0 && n.fract() == 0.0 => {
            formato::cantidad(entero)
        }
        Formato::Numero | Formato::Texto => formato::decimal(n),
    }
}

/// Todas las piezas de una, una debajo de otra.
pub(super) fn piezas(l: &Lienzo, suyas: &[Pieza]) -> El {
    col()
        .w_full()
        .gap(16.0)
        .children(suyas.iter().enumerate().map(|(i, p)| {
            let hecha = match p {
                Pieza::Cifra {
                    titulo,
                    valor,
                    formato,
                } => cifra(l, titulo, &escrito(valor, *formato)),
                Pieza::Barras {
                    titulo,
                    formato,
                    datos,
                } => barras(l, titulo, *formato, datos),
                Pieza::Lista { titulo, filas } => lista(l, titulo, filas),
                Pieza::Texto(t) => text(t.clone())
                    .font(l.k.ty.ui)
                    .color(l.tk.tinta[1])
                    .wrap()
                    .w_full(),
            };
            hecha.key(format!("pieza-{i}"))
        }))
}

fn rotulo(l: &Lienzo, titulo: &str) -> El {
    text(titulo.to_owned())
        .font(l.k.ty.text_small)
        .color(l.tk.tinta[1])
        .truncate()
}

fn cifra(l: &Lienzo, titulo: &str, valor: &str) -> El {
    // La cifra y su unidad, como en la tarjeta de velocidad.
    let (n, unidad) = match valor.split_once(' ') {
        Some((n, u)) if n.starts_with(|c: char| c.is_ascii_digit()) => (n, u),
        _ => (valor, ""),
    };
    col()
        .w_full()
        .min_w(0.0)
        .gap(2.0)
        .label(crate::idioma::dicho(format!("{titulo}: {valor}")))
        .child(rotulo(l, titulo))
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(5.0)
                .items_baseline()
                .instant_changes()
                .child(
                    text(n.to_owned())
                        .font(TextStyle::new(l.k.text_size(22.0), 350.0))
                        .font_features([(*b"tnum", 1)])
                        .color(l.tk.tinta[0])
                        .truncate(),
                )
                .children((!unidad.is_empty()).then(|| dato(l, unidad))),
        )
}

/// Barras de agua: el color va de una a otra como en la ola.
fn barras(l: &Lienzo, titulo: &str, como: Formato, datos: &[(String, f64)]) -> El {
    let techo = datos
        .iter()
        .map(|d| d.1)
        .fold(0.0, f64::max)
        .max(f64::MIN_POSITIVE);
    let color = |i: usize| {
        let por = i as f32 / (datos.len().max(2) - 1) as f32 * 3.0;
        let desde = (por as usize).min(2);
        l.tk.curva[desde].mix(l.tk.curva[desde + 1], por - desde as f32)
    };
    let con_nombre = datos.len() <= CON_NOMBRE;
    let dicho =
        |(nombre, v): &(String, f64)| format!("{nombre}: {}", escrito(&Valor::Numero(*v), como));
    let columnas = datos.iter().enumerate().map(|(i, d)| {
        let alto = ((d.1 / techo) as f32 * BARRAS).max(3.0);
        let suyo = if d.1 > 0.0 { color(i) } else { l.tk.fill[3] };
        col()
            .grow(1.0)
            .flex_basis(0.0)
            .min_w(2.0)
            .gap(6.0)
            .help(crate::idioma::dicho(dicho(d)))
            .child(
                col()
                    .w_full()
                    .h(BARRAS)
                    .justify_end()
                    .child(el().w_full().h(alto).radius(2.0).fill(suyo)),
            )
            .children(con_nombre.then(|| dato(l, d.0.clone()).w_full().align(rune::Align::Center)))
    });
    let todas: Vec<String> = datos.iter().map(dicho).collect();
    col().w_full().gap(8.0).child(rotulo(l, titulo)).child(
        row()
            .role("img")
            .label(crate::idioma::dicho(format!(
                "{titulo}. {}",
                todas.join(", ")
            )))
            .w_full()
            .gap(if datos.len() > 20 { 2.0 } else { 6.0 })
            .items_end()
            .children(columnas),
    )
}

/// Una línea: el nombre, recortado si no cabe, y su dato. Sin dato se lee entera.
fn si_cabe(l: &Lienzo, nombre: &str, detalle: &str) -> Vec<El> {
    let nombre = text(nombre.to_owned())
        .font(l.k.ty.ui)
        .color(l.tk.tinta[0])
        .grow(1.0)
        .min_w(0.0);
    if detalle.is_empty() {
        return vec![nombre.wrap()];
    }
    let detalle = dato(l, detalle.to_owned()).font_features([(*b"tnum", 1)]);
    vec![nombre.truncate(), detalle]
}

fn lista(l: &Lienzo, titulo: &str, filas: &[(String, String)]) -> El {
    let mut dentro = col().w_full();
    for (i, (nombre, detalle)) in filas.iter().enumerate() {
        if i > 0 {
            dentro = dentro.child(linea(l));
        }
        dentro = dentro.child(
            row()
                .key(format!("linea-{i}"))
                .role("listitem")
                .w_full()
                .py(7.0)
                .gap(12.0)
                .items_center()
                .children(si_cabe(l, nombre, detalle)),
        );
    }
    col()
        .w_full()
        .gap(6.0)
        .child(rotulo(l, titulo))
        .child(if filas.is_empty() {
            dato(l, t!("Nada por ahora"))
        } else {
            con_tope(l, dentro, LISTA)
                .role("list")
                .label(crate::idioma::dicho(titulo.to_owned()))
        })
}

/// Los medidores encendidos, bajo la tarjeta de velocidad.
pub(super) fn medidores(s: &State, l: &Lienzo) -> Option<El> {
    let hay: Vec<&Puesta> = s
        .mis_extensiones
        .de(Clase::Medidor)
        .filter(|p| !p.piezas.is_empty())
        .collect();
    if hay.is_empty() {
        return None;
    }
    let uno = |p: &Puesta| {
        col()
            .key(format!("medidor-{}", p.id))
            .role("group")
            .label(crate::idioma::dicho(p.nombre().to_owned()))
            .grow(1.0)
            .flex_basis(l.k.text_size(240.0))
            .min_w(0.0)
            .px(16.0)
            .py(16.0)
            .radius(l.tk.r_card)
            .fill(l.tk.fill[0])
            .border(1.0, l.tk.line[0])
            .on_secondary_press(menus::al_pulsar(Sobre::MiExtension(p.id.clone())))
            .child(piezas(l, &p.piezas))
    };
    Some(
        row()
            .key("medidores")
            .w_full()
            .mt(12.0)
            .gap(12.0)
            .flex_wrap()
            .children(hay.into_iter().map(uno)),
    )
}

/// Lo que dicen las columnas de esa descarga, y lo que ocupan.
pub(super) fn columnas(s: &State, l: &Lienzo, fila: &str) -> Option<(El, f32)> {
    let hay: Vec<&Puesta> = s.mis_extensiones.de(Clase::Columna).collect();
    if hay.is_empty() {
        return None;
    }
    let ancho = l.k.text_size(COLUMNA);
    let ocupan = hay.len() as f32 * ancho;
    let una = |p: &Puesta| {
        let dice = p.columna.get(fila).map(|(v, como)| escrito(v, *como));
        let dice = dice.unwrap_or_default();
        dato(l, dice.clone())
            .key(format!("columna-{}", p.id))
            .label(crate::idioma::dicho(format!("{}: {dice}", p.nombre())))
            .help(crate::idioma::dicho(p.nombre().to_owned()))
            .font_features([(*b"tnum", 1)])
            .align(rune::Align::End)
            .w(ancho)
            .pr(8.0)
    };
    let todas = row()
        .key("columnas-suyas")
        .w(ocupan)
        .shrink_by(0.0)
        .children(hay.into_iter().map(una));
    Some((todas, ocupan))
}

/// La hoja de un panel.
pub(super) fn panel(s: &State, l: &Lienzo, id: &str) -> Option<Partes> {
    let p = s.mis_extensiones.una(id)?;
    let dentro = if p.piezas.is_empty() {
        super::piezas::esperando(l, t!("Haciendo cuentas"))
    } else {
        piezas(l, &p.piezas)
    };
    Some(("", "", dentro, el()))
}

/// El cuadro que se lee antes de ponerla: cómo queda, qué va a poder hacer y, si se quiere, su código.
pub(super) fn cuadro(l: &Lienzo, c: &Cuadro) -> Partes {
    let titulo = if c.cambia.is_some() {
        t!("Así queda tu extensión")
    } else {
        t!("¿Pones esta extensión?")
    };
    let mut cuerpo = col().w_full().gap(16.0);
    if let Some(x) = &c.x {
        cuerpo = cuerpo.child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text(x.ficha.nombre.clone())
                        .font(l.k.ty.body_medium)
                        .color(l.tk.tinta[0])
                        .wrap(),
                )
                .child(dato(l, donde_sale(x.ficha.clase)).max_lines(0)),
        );
    }
    // Con sus palabras, y nada más, se ha hecho: si no son las suyas, se ve.
    cuerpo = cuerpo.children(c.pedido.as_ref().map(|dicho| {
        dato(l, tf!("Hecha con lo que has escrito: «{dicho}»"))
            .max_lines(3)
            .key("con-que-se-ha-hecho")
    }));
    cuerpo = cuerpo.child(match &c.paso {
        Paso::Probando => super::piezas::esperando(l, t!("Probándola con datos de ejemplo")),
        Paso::Falla(motivo) => estado(l, &icons::ALERTA, tf!("No va: {motivo}"), l.tk.warn),
        Paso::Lista(muestras) => col()
            .w_full()
            .gap(6.0)
            .child(superficie(l).py(14.0).child(de_muestra(l, c, muestras)))
            .child(dato(l, t!("Con datos de ejemplo")).px(4.0)),
    });
    if let Some(x) = &c.x {
        let f = x.ficha.frase();
        cuerpo = cuerpo.child(
            col()
                .key("lo-que-puede")
                .w_full()
                .gap(4.0)
                .children(
                    f.importa
                        .map(|que| text(que).font(l.k.ty.ui_medium).color(l.tk.tinta[0]).wrap()),
                )
                .child(text(f.resto).font(l.k.ty.ui).color(l.tk.tinta[1]).wrap()),
        );
    }
    if mis_extensiones::falta_escribirla(c) {
        cuerpo = cuerpo.child(estado(
            l,
            &icons::ALERTA,
            t!("Habla con un aparato de tu casa. Si es tuyo, abre el código y escribe tú su dirección"),
            l.tk.warn,
        ));
    }
    if c.codigo {
        let fija = l.de_maquina();
        let area = TextArea::new(&c.texto)
            .plain()
            .label(t!("El código de la extensión"))
            .auto_grow(6, 14)
            .width(None)
            .return_inserts_newline(true)
            .on_submit(|s: &mut State, _: &mut Tx| mis_extensiones::probar_lo_escrito(s))
            .on_edit(|s: &mut State| match &mut s.dialogo {
                Some(Dialogo::Extension(c)) => &mut c.texto,
                _ => &mut s.consulta,
            })
            .build(&fija.k)
            .key("codigo-de-la-extension");
        cuerpo = cuerpo.child(hueco(l, area));
    }
    let ver = Button::new(if c.codigo {
        t!("Esconder el código")
    } else {
        t!("Leer el código")
    })
    .icon(&icons::CODIGO)
    .variant(ButtonVariant::Ghost)
    .on_press(|s: &mut State| {
        if let Some(Dialogo::Extension(c)) = &mut s.dialogo {
            c.codigo = !c.codigo;
        }
    })
    .build(&l.k)
    .key("ver-el-codigo");
    cuerpo = cuerpo.child(row().w_full().child(ver));
    let igual =
        |x: &undaload_extensiones::Extension| c.texto.text.trim_end() == x.escribir().trim_end();
    // Lo que se ha tocado se prueba antes de poder ponerlo: se acepta lo que se ha visto.
    let tocada = !c.x.as_ref().is_some_and(igual);
    let boton = if tocada {
        Button::new(t!("Probar"))
            .skin(principal(&l.k, &l.tk))
            .on_press(mis_extensiones::probar_lo_escrito)
            .build(&l.k)
            .key("probar-extension")
    } else {
        let dice = if c.cambia.is_some() {
            t!("Usar esta")
        } else {
            t!("Ponerla")
        };
        Button::new(dice)
            .skin(principal(&l.k, &l.tk))
            .disabled(!mis_extensiones::se_puede_poner(c))
            .on_press(mis_extensiones::poner)
            .build(&l.k)
            .key("poner-extension")
    };
    (titulo, "", cuerpo, dialogos::botones(l, boton))
}

/// Dónde va a salir, en una frase.
fn donde_sale(clase: Clase) -> &'static str {
    match clase {
        Clase::Medidor => t!("Un medidor. Sale en Descargas, debajo de la velocidad"),
        Clase::Panel => t!("Un panel. Se abre desde Ajustes, con sus tres puntos"),
        Clase::Columna => t!("Una columna. Sale en cada descarga"),
        Clase::Accion => t!("Una acción. Sale en el menú de cada descarga"),
        Clase::Regla => t!("Una regla. Actúa sola cuando pasa algo"),
        Clase::Verbo => t!("Algo que preguntarle a Undine"),
        Clase::Fuente => t!("Una fuente. Sale al buscar"),
    }
}

/// Cómo queda con los datos de ejemplo.
fn de_muestra(l: &Lienzo, c: &Cuadro, muestras: &[undaload_extensiones::ensayo::Muestra]) -> El {
    let clase = c.x.as_ref().map(|x| x.ficha.clase);
    let nombre = |m: &undaload_extensiones::ensayo::Muestra| {
        m.entrada.fila.as_ref().map(|f| f.nombre.clone())
    };
    match clase {
        Some(Clase::Columna) => {
            let suyas = muestras.iter().take(EJEMPLOS).filter_map(|m| {
                let (v, como) = m.salida.columna.as_ref()?;
                Some((nombre(m)?, escrito(v, *como)))
            });
            lista(l, t!("En la lista"), &suyas.collect::<Vec<_>>())
        }
        Some(Clase::Fuente) => {
            let pide = |m: &undaload_extensiones::ensayo::Muestra| {
                Some((m.salida.pide.clone()?, m.entrada.busca.clone()?))
            };
            let suyas: Vec<_> = muestras.iter().filter_map(pide).collect();
            lista(l, t!("Lo que pediría"), &suyas)
        }
        Some(Clase::Accion | Clase::Regla) => {
            // Solo lo que hace, una vez: con qué descarga de ejemplo ha saltado no le dice nada a quien lo lee.
            let mut hace: Vec<(String, String)> = Vec::new();
            for m in muestras {
                for o in &m.salida.ordenes {
                    let suya = (que_manda(o, m), String::new());
                    if !hace.contains(&suya) {
                        hace.push(suya);
                    }
                }
            }
            hace.truncate(EJEMPLOS);
            if hace.is_empty() {
                return text(t!(
                    "Con estos datos no hace nada: espera a que pase lo que tiene que pasar."
                ))
                .font(l.k.ty.ui)
                .color(l.tk.tinta[1])
                .wrap();
            }
            lista(l, t!("Lo que haría"), &hace)
        }
        _ => {
            let suyas = muestras.first().map_or(&[][..], |m| &m.salida.piezas);
            piezas(l, suyas)
        }
    }
}

/// Una orden, dicha.
fn que_manda(o: &Orden, m: &undaload_extensiones::ensayo::Muestra) -> String {
    let de = |id: &str| {
        let todas = m.entrada.descargas.iter().flatten().chain(&m.entrada.fila);
        let suya = todas.into_iter().find(|d| d.id == id);
        suya.map_or_else(String::new, |d| d.nombre.clone())
    };
    match o {
        Orden::Con(Hace::Pausar, id) => tf!("Pausar «{}»", de(id)),
        Orden::Con(Hace::Seguir, id) => tf!("Poner en marcha «{}»", de(id)),
        Orden::Con(Hace::Primero, id) => tf!("Poner la primera «{}»", de(id)),
        Orden::Con(_, id) => tf!("Mandar al final «{}»", de(id)),
        Orden::Etiquetar(id, cual) => tf!("Etiquetar «{}» con «{cual}»", de(id)),
        Orden::Avisar(que) => tf!("Avisarte: «{que}»"),
        Orden::Copiar(que) => tf!("Copiar «{que}»"),
        Orden::Limitar(0) => t!("Quitar el límite de velocidad").to_owned(),
        Orden::Limitar(n) => tf!("Limitar a {}", formato::velocidad(*n)),
        Orden::Tema(cual) => tf!("Poner el tema «{cual}»"),
    }
}

/// Las que tiene, en Ajustes. Sin ninguna, no hay bloque.
pub(super) fn en_ajustes(s: &State, l: &Lienzo) -> Vec<Ajuste> {
    s.mis_extensiones.todas.iter().map(|p| una(l, p)).collect()
}

fn una(l: &Lienzo, p: &Puesta) -> Ajuste {
    let nombre = p.nombre().to_owned();
    let f = p.x.ficha.frase();
    let nota = match &p.motivo {
        Some(motivo) => tf!("Apagada: {}", formato::minuscula(motivo)),
        None => f
            .importa
            .map_or(f.resto.clone(), |que| format!("{que} {}", f.resto)),
    };
    let (suya, del_menu) = (p.id.clone(), p.id.clone());
    let clave = format!("opciones-extension-{}", p.id);
    let mas = IconButton::new(&icons::MAS_OPCIONES)
        .variant(IconButtonVariant::GhostMuted)
        .dice(tf!("Más opciones de {nombre}"))
        .on_press({
            let ancla = clave.clone();
            move |s: &mut State, tx: &mut Tx| {
                menus::abrir(s, Sobre::MiExtension(del_menu.clone()), ancla.clone(), tx);
            }
        })
        .build(&l.k)
        .key(clave);
    let interruptor = Switch::new(p.encendida)
        .flat()
        .track_on_color(l.tk.accent_fill)
        .on_toggle(move |s: &mut State| mis_extensiones::alternar(s, &suya))
        .build(&l.k)
        .min_h(DIANA)
        .label(crate::idioma::dicho(nombre.clone()))
        .key(format!("interruptor-extension-{}", p.id));
    let mando = Mando::pequeno(row().gap(8.0).items_center().child(mas).child(interruptor));
    let sobre = Sobre::MiExtension(p.id.clone());
    ajustes::fila(l, &nombre, &nota, mando)
        .tambien(t!(
            "extensión extensiones plugin complemento medidor regla panel"
        ))
        .con(|fila| fila.on_secondary_press(menus::al_pulsar(sobre)))
}
