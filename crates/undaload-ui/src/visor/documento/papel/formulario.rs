//! El formulario de un PDF, relleno sobre su página. Lo que se escribe se guarda con las notas del PDF; en el archivo no se toca
//! nada, y se saca una copia cuando se pide.

use rune::{Color, El, Key, KeyEvent, TextEdit, Tx, el};
use rune_kit::{TextArea, TextInput};
use undaload_engines::taller::{CampoPdf, ClaseCampo, Rellenos};

use super::{Panel, Papel};
use crate::menus::{Hoja, Linea};
use crate::state::{State, Tono};
use crate::visor::{con, de_abierto, llegar, otras};
use crate::vista::Lienzo;

/// Lo que se escribe a mano mide al menos esto, por pequeño que sea su hueco.
const ANCHO: f32 = 120.0;
const ALTO: f32 = 30.0;
/// Una casilla es pequeña: se acierta también al lado.
const HOLGURA: f32 = 3.0;

/// Cuál: su página y su puesto en ella.
pub(super) type Cual = (u32, usize);

fn clave((pagina, i): Cual) -> String {
    format!("campo-{pagina}-{i}")
}

fn clave_abierto(cual: Cual) -> String {
    format!("{}-escrito", clave(cual))
}

/// Cómo se llama: lo que diga quien hizo el formulario o, si no dijo nada, el final de su nombre.
fn como_se_llama(c: &CampoPdf) -> &str {
    if c.dice.is_empty() {
        c.nombre.rsplit('.').next().unwrap_or(&c.nombre)
    } else {
        &c.dice
    }
}

impl Papel {
    fn campo(&self, (pagina, i): Cual) -> Option<&CampoPdf> {
        self.textos.get(&pagina)?.campos.get(i)
    }

    /// Lo que hay en un campo: lo escrito aquí o, si no se ha tocado, lo que traía.
    fn vale<'a>(&'a self, c: &'a CampoPdf) -> &'a str {
        self.notas.rellenos.get(&c.nombre).unwrap_or(&c.vale)
    }

    fn rellenar(&mut self, s: &mut State, cual: Cual, vale: String) {
        let Some(c) = self.campo(cual).filter(|c| self.vale(c) != vale) else {
            return;
        };
        let nombre = c.nombre.clone();
        if self.notas.rellenos.is_empty() {
            s.avisar(
                Tono::Bien,
                t!("Queda guardado aquí y el archivo no cambia. Para mandarlo, saca una copia en Más opciones"),
            );
        }
        self.notas.rellenos.insert(nombre, vale);
        self.vez += 1;
        if self.doc.is_some() {
            self.minis.clear();
        }
        self.guardar(s);
        self.pedir(s);
    }

    /// Se ha pulsado un campo: una casilla cambia, y en lo demás se escribe. Los de una lista van en [`elegir`].
    fn abrir_campo(&mut self, s: &mut State, tx: &mut Tx, cual: Cual) {
        self.dejar_campo(s, None);
        self.acabar_nota(s);
        self.seleccion = None;
        let Some(c) = self.campo(cual) else { return };
        match &c.clase {
            ClaseCampo::Letras { .. } => {
                let escrito = TextEdit::new(self.vale(c));
                // Lo que se pregunta se escribe en el mismo sitio.
                self.panel = self.panel.filter(|p| *p != Panel::Preguntar);
                s.visor.escribe = escrito;
                self.escrito_en = Some(cual);
                tx.focus_when_shown(clave_abierto(cual), true);
            }
            ClaseCampo::Casilla { marca } => {
                let vale = if self.vale(c) == marca {
                    String::new()
                } else {
                    marca.clone()
                };
                self.rellenar(s, cual, vale);
            }
            ClaseCampo::Una { marca } => {
                let marca = marca.clone();
                self.rellenar(s, cual, marca);
            }
            ClaseCampo::Lista { .. } => {}
        }
    }

    /// Guarda lo que se estuviera escribiendo y lo cierra. Con `cual`, solo si es ese: el que se cierra al pasar a otro avisa tarde.
    /// Dice si había algo.
    pub(super) fn dejar_campo(&mut self, s: &mut State, cual: Option<Cual>) -> bool {
        let Some(suyo) = self
            .escrito_en
            .take_if(|c| cual.is_none_or(|cual| cual == *c))
        else {
            return false;
        };
        let clase = self.campo(suyo).map(|c| c.clase.clone());
        if let Some(ClaseCampo::Letras { renglones, tope }) = clase {
            let mut vale = s.visor.escribe.text.clone();
            if !renglones {
                vale = vale.replace(['\n', '\r'], " ");
            }
            if tope > 0 {
                vale = vale.chars().take(tope as usize).collect();
            }
            self.rellenar(s, suyo, vale);
        }
        true
    }

    /// Con el tabulador, al campo de al lado. Dice si lo había.
    fn al_de_al_lado(&mut self, s: &mut State, tx: &mut Tx, cual: Cual, atras: bool) -> bool {
        let i = if atras {
            cual.1.checked_sub(1)
        } else {
            Some(cual.1 + 1)
        };
        let otro = i.map(|i| (cual.0, i));
        let Some((otro, c)) = otro.and_then(|o| Some((o, self.campo(o)?))) else {
            return false;
        };
        if matches!(c.clase, ClaseCampo::Letras { .. }) {
            self.abrir_campo(s, tx, otro);
            // Al llegar con el teclado, lo que se escriba va en vez de lo que hubiera.
            let e = &mut s.visor.escribe;
            (e.anchor, e.focus) = (0, e.text.len());
        } else {
            self.dejar_campo(s, None);
            tx.focus(clave(otro), true);
        }
        true
    }

    /// Los campos de una página, en su sitio. `caja` pone algo donde dice el PDF.
    pub(super) fn campos(
        &self,
        s: &State,
        l: &Lienzo,
        pagina: u32,
        caja: impl Fn([f32; 4]) -> [f32; 4],
    ) -> Vec<El> {
        let Some(t) = self.texto(pagina) else {
            return Vec::new();
        };
        let uno = |(i, c): (usize, &CampoPdf)| {
            let (cual, donde) = ((pagina, i), caja(c.caja));
            if self.escrito_en == Some(cual) {
                self.escribiendolo(s, l, cual, c, donde)
            } else {
                self.puesto(l, cual, c, donde)
            }
        };
        t.campos.iter().enumerate().map(uno).collect()
    }

    fn puesto(&self, l: &Lienzo, cual: Cual, c: &CampoPdf, [x, y, w, h]: [f32; 4]) -> El {
        let (vale, nombre) = (self.vale(c), como_se_llama(c));
        // El acento del tema oscuro es muy claro: sobre el papel blanco, con lo mismo no se vería.
        let (quieto, encima) = if l.tk.dark && !self.notas.noche {
            (0.28, 0.46)
        } else {
            (0.10, 0.22)
        };
        let tinte = |a| Color { a, ..l.tk.accent };
        let de_mas = match c.clase {
            ClaseCampo::Casilla { .. } | ClaseCampo::Una { .. } => HOLGURA,
            _ => 0.0,
        };
        let suyo = el()
            .key(clave(cual))
            .absolute(x - de_mas, y - de_mas)
            .w(w + 2.0 * de_mas)
            .h(h + 2.0 * de_mas)
            .radius(2.0)
            .fill(tinte(quieto))
            .hover_fill(tinte(encima))
            .focusable(true)
            .focus_ring(2.0, 1.0, l.tk.accent);
        let dicho = |lee: &str| {
            crate::idioma::dicho(if lee.is_empty() {
                tf!("Rellenar {nombre}")
            } else {
                format!("{nombre}: {lee}")
            })
        };
        let suyo = match &c.clase {
            ClaseCampo::Letras { .. } => suyo.role("button").label(dicho(vale)),
            ClaseCampo::Casilla { marca } => suyo
                .role("checkbox")
                .checked(vale == marca)
                .label(nombre.to_owned()),
            ClaseCampo::Una { marca } => suyo
                .role("radio")
                .checked(vale == marca)
                .label(format!("{nombre}: {marca}")),
            ClaseCampo::Lista { opciones } => {
                let lee = opciones.iter().find(|(guarda, _)| guarda == vale);
                return suyo
                    .role("button")
                    .label(dicho(lee.map_or(vale, |(_, lee)| lee)))
                    .on_press(move |s: &mut State, tx: &mut Tx| elegir(s, tx, cual));
            }
        };
        suyo.on_press(move |s: &mut State, tx: &mut Tx| {
            con::<Self>(s, tx, |v, s, _, tx| v.abrir_campo(s, tx, cual));
        })
    }

    fn escribiendolo(
        &self,
        s: &State,
        l: &Lienzo,
        cual: Cual,
        c: &CampoPdf,
        [x, y, w, h]: [f32; 4],
    ) -> El {
        let varios = matches!(
            c.clase,
            ClaseCampo::Letras {
                renglones: true,
                ..
            }
        );
        let nombre = crate::idioma::dicho(como_se_llama(c));
        let campo = if varios {
            TextArea::new(&crate::visor::otras::este(s).escribe)
                .plain()
                .label(nombre)
                .auto_grow(2, 8)
                .width(None)
                .on_edit(crate::visor::otras::campo(s, |v| &mut v.escribe))
                .on_blur(move |s: &mut State, tx: &mut Tx| dejar(s, tx, cual))
                .build(&l.k)
        } else {
            TextInput::new(&crate::visor::otras::este(s).escribe)
                .label(nombre)
                .width(None)
                .on_edit(crate::visor::otras::campo(s, |v| &mut v.escribe))
                .on_submit(move |s: &mut State, tx: &mut Tx| dejar(s, tx, cual))
                .on_blur(move |s: &mut State, tx: &mut Tx| dejar(s, tx, cual))
                .build(&l.k)
        };
        // Sobre el papel no se vería: el campo es translúcido.
        let caja = el()
            .key(format!("{}-caja", clave(cual)))
            .absolute(x, if varios { y } else { y + (h - ALTO) / 2.0 })
            .w(w.max(ANCHO))
            .radius(l.tk.r_ctl)
            .fill(l.tk.bg[1])
            .on_key_preview(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
                if ev.key != Key::Tab || ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
                    return false;
                }
                let mut suya = false;
                con::<Self>(s, tx, |v, s, _, tx| {
                    suya = v.al_de_al_lado(s, tx, cual, ev.mods.shift);
                });
                suya
            });
        // El de varios renglones no dice por su cuenta que es en el que se escribe.
        let caja = if varios {
            caja.border(1.0, l.tk.accent)
        } else {
            caja
        };
        caja.child(campo.key(clave_abierto(cual)))
    }
}

fn dejar(s: &mut State, tx: &mut Tx, cual: Cual) {
    con::<Papel>(s, tx, |v, s, _, _| {
        v.dejar_campo(s, Some(cual));
    });
}

/// Las opciones de una lista, en un menú como los demás.
fn elegir(s: &mut State, tx: &mut Tx, cual: Cual) {
    otras::con_la_suya(s, tx, |s, tx| elegir_en_este(s, tx, cual));
}

fn elegir_en_este(s: &mut State, tx: &mut Tx, cual: Cual) {
    con::<Papel>(s, tx, |v, s, _, _| {
        v.dejar_campo(s, None);
    });
    let Some(v) = de_abierto::<Papel>(s) else {
        return;
    };
    let Some(c) = v.campo(cual) else { return };
    let ClaseCampo::Lista { opciones } = &c.clase else {
        return;
    };
    let vale = v.vale(c);
    let lineas = opciones.iter().enumerate().map(|(i, (guarda, lee))| {
        Linea::nueva(i.to_string(), lee.as_str()).marcada(guarda == vale)
    });
    let hoja = Hoja::de(lineas.collect());
    crate::menus::abrir_hoja(
        s,
        hoja,
        clave(cual),
        tx,
        move |s: &mut State, elegida, _| {
            let elegida = elegida.parse::<usize>().ok();
            llegar::<Papel>(s, |v, s, _| {
                let suya = v.campo(cual).and_then(|c| match &c.clase {
                    ClaseCampo::Lista { opciones } => Some(opciones.get(elegida?)?.0.clone()),
                    _ => None,
                });
                if let Some(suya) = suya {
                    v.rellenar(s, cual, suya);
                }
            });
        },
    );
}

/// Los de la escena: uno de cada clase, debajo de lo escrito.
pub(super) fn de_muestra() -> Vec<CampoPdf> {
    let uno = |caja, dice: &str, clase, vale: &str| CampoPdf {
        caja,
        nombre: dice.to_owned(),
        dice: dice.to_owned(),
        clase,
        vale: vale.to_owned(),
    };
    let marca = || "Sí".to_owned();
    let puertos = ["Ribadeo", "Burela", "Foz"].map(|p| (p.to_owned(), p.to_owned()));
    let letras = |renglones| ClaseCampo::Letras { renglones, tope: 0 };
    vec![
        uno(
            [0.12, 0.70, 0.36, 0.02],
            "Nombre y apellidos",
            letras(false),
            "",
        ),
        uno([0.52, 0.70, 0.36, 0.02], "Dirección", letras(false), ""),
        uno(
            [0.12, 0.75, 0.018, 0.013],
            "Vive en el puerto",
            ClaseCampo::Casilla { marca: marca() },
            "Sí",
        ),
        uno(
            [0.52, 0.745, 0.20, 0.02],
            "Puerto",
            ClaseCampo::Lista {
                opciones: puertos.into(),
            },
            "Foz",
        ),
        uno([0.12, 0.79, 0.76, 0.07], "Qué ha visto", letras(true), ""),
    ]
}

/// Lo escrito en los dos sitios, junto. Donde no coinciden, manda lo de aquí.
pub(in crate::visor::documento) fn juntar(aqui: &mut Rellenos, alli: Rellenos) {
    for (nombre, vale) in alli {
        aqui.entry(nombre).or_insert(vale);
    }
}
