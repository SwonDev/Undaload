//! Traducir lo seleccionado, en un libro y en un PDF. Lo hace macOS en este Mac, con los idiomas que la persona ya
//! tiene: el texto no sale. Va al idioma de la app o al que se elija, que se recuerda.

use rune::{Align, El, ScrollSpec, Side, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize};
use undaload_engines::lengua::{MAX_TRADUCIR, NoTraduce, Traducido};

use crate::formato;
use crate::idioma::text;
use crate::lengua::{a_cual, por_que_no};
use crate::menus::{self, Hoja, Linea};
use crate::reproduccion::{idioma, idioma_en_frase, nombre_de_idioma};
use crate::runtime::{Evento, preferir};
use crate::state::State;
use crate::visor::{Visor, con, llegar, sin_despertar};
use crate::vista::{Lienzo, cristal};

const A_CUAL: &str = "traducir-a";

/// Lo que se ha pedido traducir, y en qué ha quedado.
#[derive(Clone, Debug)]
pub(in crate::visor) struct Traduccion {
    pub que: String,
    /// Dónde estaba lo seleccionado: sale ahí.
    pub donde: [f32; 2],
    /// El idioma del libro, por si el trozo es muy corto para saberlo.
    pub parece: Option<String>,
    pub sale: Option<Result<Traducido, NoTraduce>>,
    pide: u64,
}

/// Lo que ha contestado macOS a la petición con ese número.
pub(in crate::visor) struct Llega {
    pide: u64,
    sale: Result<Traducido, NoTraduce>,
}

/// Un visor en el que se traduce lo seleccionado.
pub(in crate::visor) trait Traduce: Visor {
    fn traduccion(&mut self) -> &mut Option<Traduccion>;
}

impl Traduccion {
    pub fn nueva(que: &str, donde: [f32; 2], parece: Option<&str>) -> Self {
        let parece = parece.and_then(|p| idioma(p.split(['-', '_']).next()?));
        Self {
            que: que.trim().chars().take(MAX_TRADUCIR).collect(),
            donde,
            parece: parece.map(str::to_owned),
            sale: None,
            pide: 0,
        }
    }

    /// La pide a macOS. Lo que llegue de una petición anterior ya no vale.
    pub fn pedir(&mut self, s: &mut State) {
        self.sale = None;
        crate::lengua::preguntar(s);
        let Some(programa) = crate::lengua::programa(s) else {
            return;
        };
        self.pide = s.entorno.numero();
        let (que, parece, a, pide) = (self.que.clone(), self.parece.clone(), a_cual(s), self.pide);
        let (numero, buzon) = (s.visor.numero, s.entorno.buzon());
        s.entorno.lanzar(async move {
            let sale = programa.traducir(&que, &a, parece.as_deref()).await;
            if let Err(NoTraduce::Fallo(motivo)) = &sale {
                undaload_sistema::diario::anotar("traducir", motivo);
            }
            buzon.enviar(Evento::DeVisor(numero, Box::new(Llega { pide, sale })));
        });
    }

    pub fn recibir(&mut self, llega: Llega) {
        if llega.pide == self.pide {
            self.sale = Some(llega.sale);
        }
    }
}

/// El menú con los idiomas a los que se traduce.
fn elegir<V: Traduce>(s: &mut State, tx: &mut Tx) {
    const A: &str = "a:";
    let va = a_cual(s);
    let hay = s.lengua.idiomas.as_ref().map(|i| i.traduce.clone());
    // Uno por idioma: el español de México y el de España se traducen igual. El chino, según con qué letras.
    let mut suyos: Vec<(String, String)> = Vec::new();
    for c in hay.unwrap_or_default() {
        let c = match c.as_str() {
            "zh-TW" => c.clone(),
            _ => c.split('-').next().unwrap_or(&c).to_owned(),
        };
        if !suyos.iter().any(|(x, _)| *x == c) {
            suyos.push((c.clone(), nombre_de_idioma(&c)));
        }
    }
    suyos.sort_by_key(|(_, nombre)| formato::llano(nombre));
    let lineas = suyos
        .into_iter()
        .map(|(c, n)| Linea::nueva(format!("{A}{c}"), n).marcada(c == va));
    let hoja = Hoja::de(lineas.collect());
    menus::abrir_hoja(
        s,
        hoja,
        A_CUAL.to_owned(),
        tx,
        |s: &mut State, elegido, _| {
            if let Some(c) = elegido.strip_prefix(A) {
                let c = c.to_owned();
                preferir(s, |p| p.traducir_a = c);
                llegar::<V>(s, |v, s, _| {
                    if let Some(t) = v.traduccion() {
                        let mut suya = t.clone();
                        suya.pedir(s);
                        *t = suya;
                    }
                });
            }
        },
    );
}

/// La traducción, encima de lo que se ha seleccionado.
pub(in crate::visor) fn ver<V: Traduce>(s: &State, l: &Lienzo, t: &Traduccion) -> El {
    let a = a_cual(s);
    let (arriba, dice, ajustes) = match &t.sale {
        None => (None, None, false),
        Some(Ok(x)) => (
            Some(tf!("Del {}", idioma_en_frase(&x.de))),
            Some(x.texto.clone()),
            false,
        ),
        Some(Err(no)) => {
            let (dice, ajustes) = por_que_no(no, &a);
            (None, Some(dice), ajustes)
        }
    };
    let bien = matches!(&t.sale, Some(Ok(_)));
    let cuerpo = match dice {
        Some(dice) => rune::text(dice)
            .key("texto-traducido")
            .font(l.k.ty.body)
            .color(l.tk.tinta[0])
            .wrap()
            .selectable(bien)
            .live_region(rune::LiveRegion::Polite),
        None => row()
            .gap(10.0)
            .items_center()
            .child(crate::vista::marea::olita(l))
            .child(text(t!("Traduciendo")).font(l.k.ty.ui).color(l.tk.tinta[1])),
    };
    let mut pie = row().w_full().gap(8.0).items_center().child(
        Button::new(crate::idioma::dicho(tf!("Al {}", idioma_en_frase(&a))))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(elegir::<V>)
            .build(&l.k)
            .label(crate::idioma::dicho(tf!(
                "Traducir al {}. Cambiar de idioma",
                idioma_en_frase(&a)
            )))
            .key(A_CUAL),
    );
    pie = pie.child(el().grow(1.0));
    if ajustes {
        pie = pie.child(
            Button::new(t!("Abrir Ajustes"))
                .control_size(ControlSize::Small)
                .on_press(|_: &mut State| {
                    crate::sistema::abrir_idiomas_del_mac();
                })
                .build(&l.k)
                .key("ajustes-de-idioma"),
        );
    }
    if bien {
        pie = pie.child(
            Button::new(t!("Copiar"))
                .control_size(ControlSize::Small)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    con::<V>(s, tx, |v, _, _, tx| {
                        if let Some(Traduccion {
                            sale: Some(Ok(x)), ..
                        }) = v.traduccion()
                        {
                            tx.copy(x.texto.clone());
                        }
                    });
                })
                .build(&l.k)
                .key("copiar-traduccion"),
        );
    }
    let caja = col()
        .w(380.0_f32.min(l.ancho - 24.0))
        .px(18.0)
        .py(14.0)
        .gap(10.0)
        .children(arriba.map(|a| text(a).font(l.k.ty.text_small).color(l.tk.tinta[1])))
        .child(
            col()
                .w_full()
                .max_h((l.alto * 0.42).max(120.0))
                .scroll(ScrollSpec::default())
                .child(cuerpo),
        )
        .child(pie);
    cristal(l, caja)
        .key("traduccion")
        .role("dialog")
        .label(t!("Traducción"))
        .anchored_rect(
            [t.donde[0], t.donde[1] - 22.0, 1.0, 34.0],
            Side::Bottom,
            Align::Center,
            8.0,
        )
        .modal_tx(true, |s: &mut State, tx: &mut Tx| {
            sin_despertar::<V>(s, tx, |v, _, _, _| *v.traduccion() = None);
        })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn se_traduce_al_de_la_app_o_al_que_se_elija() {
        let mut s = State::default();
        assert_eq!(a_cual(&s), "es");
        undaload_idioma::con(undaload_idioma::Idioma::Chino, || {
            assert_eq!(a_cual(&s), "zh")
        });
        s.preferencias.traducir_a = "fr".to_owned();
        assert_eq!(a_cual(&s), "fr");
    }

    #[test]
    fn se_dice_que_falta_y_donde_se_pone() {
        let (dice, ajustes) = por_que_no(&NoTraduce::Falta("sv".into()), "es");
        assert!(
            ajustes && dice.contains("sueco") && dice.contains("español"),
            "{dice}"
        );
        assert!(!por_que_no(&NoTraduce::Igual, "es").1);
        let t = Traduccion::nueva("  whale \n", [0.0; 2], Some("en-GB"));
        assert_eq!((t.que.as_str(), t.parece.as_deref()), ("whale", Some("en")));
    }
}
