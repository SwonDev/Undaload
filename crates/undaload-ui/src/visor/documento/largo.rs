//! Lo que no cabe de una vez: un registro o una tabla de gigas se ve por partes, y en memoria está solo la que se
//! mira. El visor es el de siempre; aquí van los mandos para pasar de una a otra y buscar en las demás.

use crate::errores::Sujeto;
use crate::idioma::text;
use rune::{El, Tx, row};
use rune_kit::Button;
use undaload_engines::taller::lectura::Lectura;
use undaload_engines::taller::{Documento, Fallo, ParteLarga};

use super::tablas::Tablas;
use super::texto::Texto;
use crate::formato;
use crate::icons;
use crate::state::{State, Tono};
use crate::visor::{Noticia, Pase, Visor, avisar, con, mandos};
use crate::vista::Lienzo;

/// De dónde salen las partes.
#[derive(Clone, Debug)]
pub(super) enum Origen {
    Archivo(Documento),
    /// Las escenas no abren ningún archivo.
    Inventado(fn(u32) -> ParteLarga),
}

/// De qué texto largo es una parte, y cuál.
#[derive(Clone, Debug)]
pub(super) struct Largo {
    de: Origen,
    nombre: String,
    cual: u32,
    partes: u32,
    /// Líneas que van delante.
    pub antes: u64,
}

/// Ha llegado otra parte, y con qué búsqueda se pidió.
struct Otra(Result<ParteLarga, Fallo>, Option<String>);

/// ¿Se ha quedado algo fuera? Un comprimido o un libro no se parten así.
pub(super) fn lo_es(l: &Lectura, nombre: &str) -> bool {
    match l {
        // De un JSON por líneas, cada una vale por sí sola; uno entero cortado no se entendería.
        Lectura::Json(j) => {
            let bajo = nombre.to_ascii_lowercase();
            j.recortado && [".jsonl", ".ndjson"].iter().any(|e| bajo.ends_with(e))
        }
        Lectura::Texto(t) => t.recortado,
        // Las hojas de cálculo llevan nombre; la tabla de un CSV, no.
        Lectura::Hojas(h) => {
            matches!(&h[..], [una] if una.nombre.is_empty() && una.tabla.recortada)
        }
        _ => false,
    }
}

/// El visor de una parte.
pub(super) fn visor(
    s: &mut State,
    pase: &Pase,
    de: Origen,
    nombre: String,
    tramo: ParteLarga,
    buscando: bool,
) -> Option<Box<dyn Visor>> {
    let largo = Largo {
        de,
        nombre,
        cual: tramo.cual,
        partes: tramo.partes,
        antes: tramo.antes,
    };
    Some(match tramo.lectura {
        Lectura::Texto(t) => Box::new(Texto::nuevo(s, pase, t).parte_de(largo, buscando)),
        Lectura::Hojas(h) => Box::new(Tablas::nuevas(h).parte_de(largo, buscando)),
        _ => return None,
    })
}

impl Largo {
    fn ir(&self, s: &mut State, pase: &Pase, cual: u32, que: Option<String>) {
        match &self.de {
            Origen::Archivo(doc) => {
                let espera = doc.tramo(&self.nombre, cual, que.clone());
                avisar(s, move || Box::new(Otra(espera.esperar(), que)));
            }
            Origen::Inventado(hacer) => self.poner(s, pase, Otra(Ok(hacer(cual)), que)),
        }
    }

    /// Los mandos de abajo. Con algo escrito para buscar, ofrece seguir por las demás partes.
    pub fn capsula<V: Visor>(&self, l: &Lienzo, que: &str) -> El {
        let l = &l.en_vidrio();
        let boton = |icono, dicho: &str, clave: &'static str, va: Option<u32>| {
            let suyo = self.clone();
            mandos::boton(icono, dicho)
                .disabled(va.is_none())
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    con::<V>(s, tx, |_, s, pase, _| {
                        if let Some(cual) = va {
                            suyo.ir(s, pase, cual, None);
                        }
                    });
                })
                .build(&l.k)
                .key(clave)
        };
        let ultima = self.partes.saturating_sub(1);
        let mut fila = row()
            .gap(4.0)
            .items_center()
            .justify_center()
            .role("toolbar")
            .label(t!("Partes"))
            .on_background_press(|_: &mut State| {})
            .child(boton(
                &icons::ANTERIOR,
                t!("Parte anterior"),
                "parte-anterior",
                self.cual.checked_sub(1),
            ))
            .child(
                text(tf!(
                    "Parte {} de {}",
                    formato::cantidad(u64::from(self.cual) + 1),
                    formato::cantidad(u64::from(self.partes))
                ))
                .font(l.k.ty.ui)
                .font_features([(*b"tnum", 1)])
                .color(l.tk.tinta[0])
                .px(8.0),
            )
            .child(boton(
                &icons::DESPLEGAR,
                t!("Parte siguiente"),
                "parte-siguiente",
                (self.cual < ultima).then_some(self.cual + 1),
            ))
            .child(boton(
                &icons::PUNTA_ABAJO,
                t!("Ir al final"),
                "parte-ultima",
                (self.cual < ultima).then_some(ultima),
            ));
        let que = que.trim();
        if !que.is_empty() && self.partes > 1 {
            let (suyo, que) = (self.clone(), que.to_owned());
            fila = fila.child(
                Button::new(crate::idioma::dicho(if l.compacto {
                    t!("Buscar en las demás")
                } else {
                    t!("Buscar en las demás partes")
                }))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    con::<V>(s, tx, |_, s, pase, _| {
                        suyo.ir(s, pase, (suyo.cual + 1) % suyo.partes, Some(que.clone()));
                    });
                })
                .build(&l.k)
                .key("buscar-en-las-demas"),
            );
        }
        fila
    }

    /// Si `noticia` es otra parte, le deja el sitio. Si no, la devuelve.
    pub fn recibir(&self, s: &mut State, pase: &Pase, noticia: Noticia) -> Option<Noticia> {
        match noticia.downcast::<Otra>() {
            Ok(otra) => self.poner(s, pase, *otra),
            Err(n) => return Some(n),
        }
        None
    }

    fn poner(&self, s: &mut State, pase: &Pase, otra: Otra) {
        match otra.0 {
            Ok(t) if t.cual == self.cual && otra.1.is_some() => {
                s.avisar(Tono::Bien, t!("Solo está en esta parte"));
            }
            Ok(t) => {
                let suyo = visor(
                    s,
                    pase,
                    self.de.clone(),
                    self.nombre.clone(),
                    t,
                    otra.1.is_some(),
                );
                s.visor.relevo = suyo;
            }
            Err(Fallo::NoEsta) => s.avisar(
                Tono::Mal(Sujeto::archivo(pase.ruta())),
                t!("No está en ninguna parte"),
            ),
            Err(e) => s.avisar(
                Tono::Mal(Sujeto::archivo(pase.ruta())),
                tf!("No se ha podido leer esa parte: {e}"),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use undaload_engines::taller::lectura::{Hoja, Json, Tabla, Texto as Plano};

    use super::*;

    #[test]
    fn solo_va_por_partes_lo_que_se_ha_quedado_a_medias() {
        let texto = |recortado| {
            Lectura::Texto(Plano {
                contenido: "a".into(),
                codificacion: "UTF-8".into(),
                lengua: None,
                recortado,
            })
        };
        assert!(lo_es(&texto(true), "a.log") && !lo_es(&texto(false), "a.log"));
        let json = Lectura::Json(Json {
            nudos: Vec::new(),
            recortado: true,
        });
        assert!(lo_es(&json, "a.JSONL") && !lo_es(&json, "a.json"));
        let hojas = |nombre: &str| {
            Lectura::Hojas(vec![Hoja {
                nombre: nombre.into(),
                tabla: Tabla {
                    recortada: true,
                    ..Tabla::default()
                },
            }])
        };
        assert!(lo_es(&hojas(""), "a.csv") && !lo_es(&hojas("Ventas"), "a.xlsx"));
    }
}
