//! Recortar y retocar: proporción fija, enderezar, luz y color. Lo que se ve es lo que se guardará en la copia; al
//! salir sin guardar, la foto está como estaba.

use rune::{El, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Slider};
use undaload_engines::taller::Retoque;

use super::super::con;
use super::super::mandos;
use super::{Asa, ENTERA, Imagen};
use crate::formato;
use crate::idioma::text;
use crate::state::State;
use crate::vista::Lienzo;
use crate::vista::tira::{self, Cabida};

/// La clave de su panel.
pub(super) const CLAVE: &str = "retocar-imagen";
/// Lo que ocupa abajo en una ventana estrecha, para que no tape la foto.
pub(super) const ALTO: f32 = 214.0;
/// En una ancha va pegado a la derecha, y esto es lo que le quita a la foto: tapaba una esquina del recorte.
pub(super) const DE_LADO: f32 = mandos::PANEL + BORDE + 16.0;
pub(super) const BORDE: f32 = 20.0;
/// Pasos que se pueden deshacer.
const VUELTAS: usize = 50;

textos! { /// Las proporciones que se ofrecen, de ancho por alto. La primera es la de la foto.
const PROPORCIONES: [(&str, Option<f32>); 5] = [
    (t!("Original"), None),
    ("1:1", Some(1.0)),
    ("4:3", Some(4.0 / 3.0)),
    ("3:2", Some(1.5)),
    ("16:9", Some(16.0 / 9.0)),
]; }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Pestana {
    #[default]
    Recorte,
    Color,
}

/// Lo que se le está cambiando a la que se ve.
#[derive(Clone, Debug, Default)]
pub(super) struct Retocando {
    /// Tal como está la foto guardada: en espejo, los grados van al revés de como se ven.
    pub retoque: Retoque,
    /// Lo de antes de cada cambio.
    vueltas: Vec<Retoque>,
    /// Se está arrastrando un mando: todo él es un solo cambio.
    en_marcha: bool,
    pub pestana: Pestana,
    /// Cuál de [`PROPORCIONES`]. Nada, libre.
    proporcion: Option<usize>,
    /// La proporción va tumbada: «3:4» en vez de «4:3».
    de_pie: bool,
}

impl Imagen {
    /// Deja la foto como estaba.
    pub(super) fn sin_retocar(&mut self) {
        let pestana = self.retocando.pestana;
        self.recorte = None;
        self.retocando = Retocando {
            pestana,
            ..Retocando::default()
        };
        self.mesa.revisar = true;
    }

    fn retocar(&mut self, suelta: bool, cambio: impl FnOnce(&mut Retoque)) {
        let r = &mut self.retocando;
        let antes = r.retoque;
        cambio(&mut r.retoque);
        if r.retoque != antes && !std::mem::replace(&mut r.en_marcha, !suelta) {
            r.vueltas.push(antes);
            if r.vueltas.len() > VUELTAS {
                r.vueltas.remove(0);
            }
        }
        r.en_marcha = !suelta;
        self.mesa.revisar = true;
    }

    pub(super) fn deshacer(&mut self) -> bool {
        let Some(antes) = self.retocando.vueltas.pop() else {
            return false;
        };
        self.retocando.retoque = antes;
        self.retocando.en_marcha = false;
        self.mesa.revisar = true;
        true
    }

    /// Enseña lo último que se ha cambiado, cuando ya ha llegado lo de antes: pidiendo a cada paso no llegaría nada
    /// mientras se arrastra.
    pub(super) fn ensenar_retoque(&mut self) {
        let suyo = (self.va, self.retocando.retoque);
        if self.mesa.retoque != suyo && !self.mesa.pidiendo_de(self.va) {
            self.mesa.retoque = suyo;
            self.mesa.revisar = true;
        }
    }

    /// Lo que mide un recorte de esa proporción en partes de la foto: ancho entre alto.
    fn razon(&self) -> Option<f32> {
        let (_, proporcion) = PROPORCIONES[self.retocando.proporcion?];
        let [w, h] = self.mesa.mide(self.va, ENTERA, self.giro)?;
        let suya = w / h;
        let quiere = proporcion.map_or(suya, |p| if self.retocando.de_pie { 1.0 / p } else { p });
        Some(quiere / suya)
    }

    fn elegir_proporcion(&mut self, cual: Option<usize>) {
        let r = &mut self.retocando;
        // Pulsar otra vez la misma la pone de pie, o la tumba.
        let otra_vez = cual.is_some() && cual == r.proporcion;
        r.de_pie = otra_vez && !r.de_pie;
        r.proporcion = cual;
        self.a_su_proporcion(Asa::Dentro);
    }

    /// Ajusta el recorte a la proporción elegida, sin que se salga. `asa` es la que se acaba de mover.
    pub(super) fn a_su_proporcion(&mut self, asa: Asa) {
        if let (Some(razon), Some(r)) = (self.razon(), &mut self.recorte) {
            *r = ajustado(*r, asa, razon);
        }
    }
}

/// El recorte con esa razón de ancho a alto. El lado contrario al que se mueve no se mueve; lo que no se mueve de lado
/// crece desde el medio.
fn ajustado([x, y, w, h]: [f32; 4], asa: Asa, razon: f32) -> [f32; 4] {
    let (ancho, alto, de_lado, de_alto) = match asa {
        // Cabe dentro del que había.
        Asa::Dentro => {
            let ancho = w.min(h * razon);
            (ancho, ancho / razon, 0, 0)
        }
        Asa::Borde(0, b) => (h * razon, h, 0, b),
        Asa::Borde(a, b) => (w, w / razon, a, b),
    };
    let sitio = |de: f32, mide: f32, hacia: i8| match hacia {
        1 => 1.0 - de,
        -1 => de + mide,
        _ => 2.0 * (de + mide / 2.0).min(1.0 - de - mide / 2.0),
    };
    let k = (sitio(x, w, de_lado) / ancho)
        .min(sitio(y, h, de_alto) / alto)
        .min(1.0);
    let (ancho, alto) = (ancho * k, alto * k);
    let empieza = |de: f32, mide: f32, nuevo: f32, hacia: i8| match hacia {
        1 => de,
        -1 => de + mide - nuevo,
        _ => de + (mide - nuevo) / 2.0,
    };
    [
        empieza(x, w, ancho, de_lado).max(0.0),
        empieza(y, h, alto, de_alto).max(0.0),
        ancho,
        alto,
    ]
}

/// Un cambio de un mando, con lo que vale y si ya se ha soltado.
type Cambio = fn(&mut Imagen, f32, bool);

struct Mando {
    clave: &'static str,
    nombre: &'static str,
    vale: f32,
    dicho: String,
    tope: f32,
    paso: f32,
    cambiar: Cambio,
}

fn mando(l: &Lienzo, m: Mando) -> El {
    let cambiar = m.cambiar;
    let regulador = Slider::new(m.clave, m.vale)
        .control_size(ControlSize::Small)
        .range(-m.tope..=m.tope)
        .keyboard_step(m.paso)
        .label(crate::idioma::dicho(m.nombre))
        .hide_label()
        .value_text(m.dicho.clone())
        .on_change_tx(move |s: &mut State, valor: f32, suelta, tx: &mut Tx| {
            // Cerca de cero, cero: con el ratón cuesta acertar.
            let valor = if valor.abs() < m.tope * 0.015 {
                0.0
            } else {
                valor
            };
            con::<Imagen>(s, tx, |v, _, _, _| cambiar(v, valor, suelta));
        })
        .build(&mandos::sin_carril(l))
        .w_full();
    let carril = mandos::desde_el_centro(l, m.vale / m.tope);
    row()
        .w_full()
        .gap(10.0)
        .items_center()
        .child(
            text(m.nombre)
                .font(l.k.ty.text_small)
                .color(l.tk.tinta[1])
                .w(l.k.text_size(64.0))
                .a11y_hidden(),
        )
        .child(el().grow(1.0).min_w(0.0).child(carril).child(regulador))
        .child(
            text(m.dicho)
                .font(l.k.ty.text_small)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[0])
                .w(l.k.text_size(40.0))
                .a11y_hidden(),
        )
}

pub(super) fn panel(v: &Imagen, l: &Lienzo) -> El {
    let r = &v.retocando;
    let ancho = mandos::PANEL.min(l.ancho - 20.0) - 32.0;
    // Un dibujo por trazos solo se recorta.
    let foto = !v.mesa.hojas[v.va].trazos;
    let mut hay = col().w_full().gap(10.0);
    if foto {
        let cual = usize::from(r.pestana == Pestana::Color);
        hay = hay.child(
            tira::elegir(
                l,
                t!("Qué se retoca"),
                &[t!("Recortar"), t!("Luz y color")],
                None,
                Some(cual),
                Cabida::Todo(ancho),
                |s, i, tx| {
                    con::<Imagen>(s, tx, |v, _, _, _| {
                        v.retocando.pestana = [Pestana::Recorte, Pestana::Color][i];
                    });
                },
            )
            .key("que-se-retoca"),
        );
    }
    if foto && r.pestana == Pestana::Color {
        let tanto = |n: f32| {
            format!("{:+.0}", n * 100.0)
                .replace("+0", "0")
                .replace("-0", "0")
        };
        let uno = |clave, nombre, vale, cambiar| Mando {
            clave,
            nombre,
            vale,
            dicho: tanto(vale),
            tope: 1.0,
            paso: 0.05,
            cambiar,
        };
        let c = &r.retoque;
        let suyos = [
            uno("luz-de-foto", t!("Luz"), c.luz, |v, n, x| {
                v.retocar(x, |r| r.luz = n)
            }),
            uno(
                "contraste-de-foto",
                t!("Contraste"),
                c.contraste,
                |v, n, x| {
                    v.retocar(x, |r| r.contraste = n);
                },
            ),
            uno("color-de-foto", t!("Color"), c.color, |v, n, x| {
                v.retocar(x, |r| r.color = n);
            }),
            uno("calidez-de-foto", t!("Calidez"), c.calidez, |v, n, x| {
                v.retocar(x, |r| r.calidez = n);
            }),
        ];
        hay = hay.children(suyos.map(|m| mando(l, m)));
    } else {
        let de_numeros: [String; 4] = std::array::from_fn(|i| {
            let n = PROPORCIONES[i + 1].0;
            match n.split_once(':') {
                Some((a, b)) if r.de_pie => format!("{b}:{a}"),
                _ => n.to_owned(),
            }
        });
        // Las que tienen nombre, en su fila: con las otras cuatro no se leía ninguna.
        hay = hay
            .child(
                tira::elegir(
                    l,
                    t!("Proporción"),
                    &[t!("Libre"), PROPORCIONES[0].0],
                    None,
                    r.proporcion.map_or(Some(0), |p| (p == 0).then_some(1)),
                    Cabida::Todo(ancho),
                    |s, i, tx| {
                        con::<Imagen>(s, tx, |v, _, _, _| v.elegir_proporcion(i.checked_sub(1)));
                    },
                )
                .key("proporcion-del-recorte"),
            )
            .child(
                tira::elegir(
                    l,
                    t!("Proporción. Otra vez la misma, de pie"),
                    &de_numeros.each_ref().map(String::as_str),
                    None,
                    r.proporcion.and_then(|p| p.checked_sub(1)),
                    Cabida::Todo(ancho),
                    |s, i, tx| {
                        con::<Imagen>(s, tx, |v, _, _, _| v.elegir_proporcion(Some(i + 1)));
                    },
                )
                .key("proporcion-en-numeros"),
            );
        if foto {
            let vale = if v.espejo {
                -r.retoque.grados
            } else {
                r.retoque.grados
            };
            hay = hay.child(mando(
                l,
                Mando {
                    clave: "enderezar-foto",
                    nombre: t!("Enderezar"),
                    vale,
                    dicho: format!("{}°", formato::decimal(f64::from(vale))),
                    tope: Retoque::GRADOS,
                    paso: 0.5,
                    cambiar: |v, n, x| {
                        let n = if v.espejo { -n } else { n };
                        v.retocar(x, |r| r.grados = n);
                    },
                },
            ));
        }
    }
    let nada = r.retoque.nada();
    let boton = |nombre: &'static str, clave, apagado, hacer: fn(&mut Imagen)| {
        Button::new(nombre)
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .disabled(apagado)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                con::<Imagen>(s, tx, |v, _, _, _| hacer(v));
            })
            .build(&l.k)
            .key(clave)
    };
    if foto {
        hay = hay.child(
            row()
                .w_full()
                .gap(8.0)
                .child(boton(
                    t!("Deshacer"),
                    "deshacer-retoque",
                    r.vueltas.is_empty(),
                    |v| {
                        v.deshacer();
                    },
                ))
                .child(boton(t!("Como estaba"), "sin-retoque", nada, |v| {
                    v.retocar(true, |r| *r = Retoque::default());
                })),
        );
    }
    hay
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cerca(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
    }

    #[test]
    fn el_recorte_guarda_su_proporcion_y_no_se_sale() {
        // Al elegirla, cabe dentro del que había y por el medio.
        let r = ajustado([0.1, 0.1, 0.8, 0.4], Asa::Dentro, 1.0);
        assert!(cerca(r, [0.3, 0.1, 0.4, 0.4]), "{r:?}");
        // Por un lado, el contrario no se mueve, y crece a lo alto desde el medio.
        let r = ajustado([0.2, 0.4, 0.4, 0.2], Asa::Borde(1, 0), 1.0);
        assert!(cerca(r, [0.2, 0.3, 0.4, 0.4]), "{r:?}");
        // Por una esquina, la contraria no se mueve.
        let r = ajustado([0.5, 0.5, 0.3, 0.1], Asa::Borde(-1, -1), 1.0);
        assert!(cerca(r, [0.5, 0.3, 0.3, 0.3]), "{r:?}");
        for asa in [
            Asa::Dentro,
            Asa::Borde(1, 1),
            Asa::Borde(-1, 0),
            Asa::Borde(0, 1),
        ] {
            for razon in [0.3, 1.0, 2.7] {
                let [x, y, w, h] = ajustado([0.6, 0.55, 0.4, 0.45], asa, razon);
                assert!(
                    x >= 0.0 && y >= 0.0 && x + w <= 1.0001 && y + h <= 1.0001,
                    "{asa:?}"
                );
                assert!((w / h - razon).abs() < 1e-3, "{asa:?} {razon}: {w} {h}");
            }
        }
    }
}
