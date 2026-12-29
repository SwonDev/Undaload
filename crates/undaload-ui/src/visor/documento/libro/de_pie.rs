//! Pintar una página de arriba abajo. Lo compuesto viene tumbado ([`super::super::de_pie`]): aquí se pone de pie.

use std::f32::consts::FRAC_PI_2;
use std::ops::Range;

use rune::{Align, Color, El, PositionedText, Span, el, positioned_text, rich};
use undaload_engines::taller::lectura::Clase;

use super::super::de_pie::{Casilla, dibujo_de, en_columna};
use super::super::pagina::{Dibujo, Escrito, Pieza, Renglon};
use super::vista::{Donde, Tinta};
use super::{Lector, clave_de};
use crate::vista::Lienzo;

impl Lector {
    /// Una pieza puesta de pie: mide de ancho lo que avanza y de alto, la página.
    pub(super) fn de_pie(&self, l: &Lienzo, t: Tinta, p: &Pieza, donde: &Donde, alto: f32) -> El {
        let caja = el().w(p.alto).h(alto);
        match &p.dibujo {
            Dibujo::Escrito(e) => caja.child(self.columnas(t, p, e, donde).absolute(0.0, p.x)),
            Dibujo::Raya => {
                let raya = el()
                    .absolute((p.alto - 1.0) / 2.0, p.x)
                    .w(1.0)
                    .h(p.ancho)
                    .role("separator")
                    .fill(Color {
                        a: 0.35,
                        ..t.hoja.tinta
                    });
                caja.child(raya)
            }
            Dibujo::Imagen { .. } | Dibujo::Medio(_) | Dibujo::Rejilla(_) => {
                let suya = Pieza {
                    x: 0.0,
                    y: 0.0,
                    ancho: p.alto,
                    alto: p.ancho,
                    dibujo: p.dibujo.clone(),
                };
                let suya = self.pieza(l, t, &suya, donde);
                caja.child(suya.absolute(0.0, p.x).w(p.alto))
            }
        }
    }

    /// Los renglones de un párrafo que se ven en esta página. Lo que se señala, se busca o se subraya va en una capa sin
    /// dibujo que sabe dónde está cada letra, y las letras, encima.
    fn columnas(&self, t: Tinta, p: &Pieza, e: &Escrito, donde: &Donde) -> El {
        let tinta = match e.clase {
            Clase::Cita | Clase::Nota => t.hoja.suave,
            _ => t.hoja.tinta,
        };
        let se_ve = |r: &&Renglon| donde.se_ve.contains(&((r.arriba + r.abajo) / 2.0));
        let visibles: Vec<&Renglon> = e.renglones.iter().filter(se_ve).collect();
        let las_de = |r: &Renglon| -> &[Casilla] {
            let de = e.casillas.partition_point(|c| c.pintada < r.letras.start);
            let a = e.casillas.partition_point(|c| c.pintada < r.letras.end);
            &e.casillas[de..a]
        };
        // La primera, a la derecha.
        let x = |r: &Renglon| p.alto - r.abajo;
        let mut cajas = vec![[0.0; 4]; e.texto.chars().count()];
        let mut dicho = String::new();
        let mut letras = e.texto.char_indices().enumerate().peekable();
        for r in &visibles {
            let ancho = r.abajo - r.arriba;
            for c in las_de(r) {
                let suyo = c.pintada..c.pintada + c.del_libro.len();
                let texto = &e.texto[suyo.clone()];
                dicho.push_str(texto);
                let baja = c.mide / texto.chars().count().max(1) as f32;
                let mut van = 0.0;
                while let Some((n, (byte, _))) = letras.next_if(|(_, (b, _))| *b < suyo.end) {
                    if byte >= suyo.start {
                        // Un número de dos cifras se señala entero.
                        cajas[n] = if c.tumbada {
                            [x(r), c.y + baja * van, ancho, baja]
                        } else {
                            [x(r), c.y, ancho, c.mide]
                        };
                        van += 1.0;
                    }
                }
            }
        }
        let clave = clave_de(donde.capitulo, donde.bloque, donde.columna);
        let texto = PositionedText::new(e.texto.clone(), cajas).view_box(p.alto, p.ancho);
        let capa = positioned_text(&texto)
            .font(e.estilo)
            .color(tinta)
            .selection_color(Color {
                a: 0.30,
                ..t.acento
            })
            // Letra a letra no hay quien lo escuche: se dice como está en el libro.
            .label(crate::idioma::dicho(dicho));
        let mut hoja = el().w(p.alto).h(p.ancho).child(
            self.con_lo_suyo(capa, t, e, donde, tinta)
                .key(clave)
                .absolute(0.0, 0.0)
                .w(p.alto)
                .h(p.ancho),
        );
        if let Some((marca, sale)) = &e.marca
            && let Some(primero) = visibles.first().filter(|r| r.arriba <= 0.0)
        {
            hoja = hoja.child(
                rune::text(marca.clone())
                    .font(e.estilo)
                    .color(t.hoja.suave)
                    .absolute(x(primero), -sale)
                    .w(primero.abajo - primero.arriba)
                    .align(Align::Center),
            );
        }
        for r in &visibles {
            hoja = hoja.children(renglon(e, tinta, r, las_de(r), x(r)));
        }
        hoja
    }
}

/// Un renglón: las letras seguidas en un solo texto con una por línea, y cada palabra latina, tumbada.
fn renglon(e: &Escrito, tinta: Color, r: &Renglon, suyas: &[Casilla], x: f32) -> Vec<El> {
    let ancho = r.abajo - r.arriba;
    let mut salen = Vec::new();
    let mut i = 0;
    while let Some(c) = suyas.get(i) {
        let texto = &e.texto[c.pintada..c.pintada + c.del_libro.len()];
        if c.tumbada {
            let alto = e.estilo.line_height;
            let tumbada = rune::text(texto.to_owned())
                .font(e.estilo)
                .color(tinta)
                // Gira por su centro.
                .absolute(x + (ancho - c.mide) / 2.0, c.y + (c.mide - alto) / 2.0)
                .w(c.mide)
                .h(alto)
                .align(Align::Center)
                .rotate(FRAC_PI_2);
            salen.push(tumbada);
            i += 1;
            continue;
        }
        // Las que van a la misma distancia una de otra, juntas: un espacio o una palabra la cambian.
        let baja = suyas.get(i + 1).map_or(c.mide, |s| s.y - c.y);
        let hasta = (i + 1..suyas.len())
            .find(|j| suyas[*j].tumbada || (suyas[*j].y - suyas[*j - 1].y - baja).abs() > 0.05)
            .unwrap_or(suyas.len());
        let (mut columna, mut tramos) = (String::new(), Vec::new());
        for s in &suyas[i..hasta] {
            let de = columna.len();
            let suyo = &e.texto[s.pintada..s.pintada + s.del_libro.len()];
            columna.extend(suyo.chars().filter(|c| *c != '\n').map(dibujo_de));
            tramos.extend(como_va(e, s.pintada, de..columna.len()));
            columna.push('\n');
        }
        columna.pop();
        let alto = baja * (hasta - i) as f32;
        salen.push(
            rich(columna, tramos)
                .font(en_columna(e.estilo, baja))
                // Las que Unicode no tiene de pie, como «ー» o las pequeñas, las tiene la letra.
                .font_features([(*b"vert", 1)])
                .color(tinta)
                .absolute(x, c.y)
                .w(ancho)
                .h(alto)
                .align(Align::Center),
        );
        i = hasta;
    }
    // Lo que se señala y se lee es la capa de debajo.
    salen.into_iter().map(|x| x.a11y_hidden().inert()).collect()
}

/// La negrita o la cursiva de una letra, para el trozo en el que se pinta.
fn como_va(e: &Escrito, pintada: usize, aqui: Range<usize>) -> Option<Span> {
    let suyo = e
        .tramos
        .iter()
        .find(|t| t.start as usize <= pintada && pintada < t.end as usize)?;
    let mut s = Span::new(aqui.start, aqui.end);
    s.weight = suyo.weight;
    s.size = suyo.size;
    s.italic = suyo.italic;
    s.mono = suyo.mono;
    Some(s)
}
