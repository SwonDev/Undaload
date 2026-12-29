//! El lápiz: escribe en SVG las formas con las que se dibuja todo, en cinco tonos.

use std::fmt::Write as _;

/// Cuántos puntos lleva una forma, de más a menos. Con [`Tono::Nada`] se recorta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tono {
    Lleno,
    Medio,
    Suave,
    Leve,
    Nada,
}

impl Tono {
    pub(crate) fn color(self) -> &'static str {
        match self {
            Self::Lleno => "#fff",
            Self::Medio => "#7c7c7c",
            Self::Suave => "#505050",
            Self::Leve => "#2a2a2a",
            Self::Nada => "#000",
        }
    }

    fn de(letra: &str) -> Option<Self> {
        Some(match letra {
            "A" => Self::Lleno,
            "B" => Self::Medio,
            "C" => Self::Suave,
            "D" => Self::Leve,
            "N" => Self::Nada,
            _ => return None,
        })
    }
}

/// Un dibujo a medio hacer.
#[derive(Clone, Debug, Default)]
pub(crate) struct Lapiz {
    svg: String,
}

impl Lapiz {
    pub(crate) fn relleno(&mut self, tono: Tono, camino: &str) {
        let _ = write!(self.svg, r#"<path d="{camino}" fill="{}"/>"#, tono.color());
    }

    pub(crate) fn linea(&mut self, tono: Tono, grosor: f32, camino: &str) {
        let _ = write!(
            self.svg,
            r#"<path d="{camino}" fill="none" stroke="{}" stroke-width="{grosor}" stroke-linecap="round" stroke-linejoin="round"/>"#,
            tono.color()
        );
    }

    pub(crate) fn circulo(&mut self, tono: Tono, [x, y]: [f32; 2], radio: f32) {
        let _ = write!(
            self.svg,
            r#"<circle cx="{x}" cy="{y}" r="{radio}" fill="{}"/>"#,
            tono.color()
        );
    }

    pub(crate) fn aro(&mut self, tono: Tono, [x, y]: [f32; 2], radio: f32, grosor: f32) {
        let _ = write!(
            self.svg,
            r#"<circle cx="{x}" cy="{y}" r="{radio}" fill="none" stroke="{}" stroke-width="{grosor}"/>"#,
            tono.color()
        );
    }

    pub(crate) fn elipse(&mut self, tono: Tono, [x, y]: [f32; 2], [rx, ry]: [f32; 2]) {
        let _ = write!(
            self.svg,
            r#"<ellipse cx="{x}" cy="{y}" rx="{rx}" ry="{ry}" fill="{}"/>"#,
            tono.color()
        );
    }

    pub(crate) fn caja(&mut self, tono: Tono, [x, y, ancho, alto]: [f32; 4], esquina: f32) {
        let _ = write!(
            self.svg,
            r#"<rect x="{x}" y="{y}" width="{ancho}" height="{alto}" rx="{esquina}" fill="{}"/>"#,
            tono.color()
        );
    }

    /// Una estrella de tantas puntas, con una hacia arriba.
    pub(crate) fn estrella(
        &mut self,
        tono: Tono,
        [x, y]: [f32; 2],
        [fuera, dentro]: [f32; 2],
        puntas: usize,
    ) {
        let mut camino = String::new();
        for k in 0..puntas * 2 {
            let r = if k % 2 == 0 { fuera } else { dentro };
            let (s, c) = (k as f32 * std::f32::consts::PI / puntas as f32).sin_cos();
            let letra = if k == 0 { 'M' } else { 'L' };
            let _ = write!(camino, "{letra}{:.2} {:.2}", x + r * s, y - r * c);
        }
        camino.push('Z');
        self.relleno(tono, &camino);
    }

    /// Lo que se dibuje dentro sale movido, girado o a otro tamaño, según `como`.
    pub(crate) fn grupo(&mut self, como: &str, dentro: impl FnOnce(&mut Self)) {
        let _ = write!(self.svg, r#"<g transform="{como}">"#);
        dentro(self);
        self.svg.push_str("</g>");
    }

    /// Pone encima otro dibujo ya hecho.
    pub(crate) fn poner(&mut self, svg: &str) {
        self.svg.push_str(svg);
    }

    pub(crate) fn svg(&self) -> &str {
        &self.svg
    }

    /// Un trazo como se escribe en `datos/sujetos.txt`.
    fn trazo(&mut self, que: &str) -> Result<(), String> {
        let mal = || format!("no se entiende el trazo «{que}»");
        let que = que.trim();
        if que == ")" {
            self.svg.push_str("</g>");
            return Ok(());
        }
        let (cabeza, resto) = que.split_once(' ').ok_or_else(mal)?;
        let numeros = |t: &str| -> Result<Vec<f32>, String> {
            t.split_whitespace()
                .map(|n| n.parse().map_err(|_| mal()))
                .collect()
        };
        if cabeza == "(" {
            let [giro, x, y] = numeros(resto)?[..] else {
                return Err(mal());
            };
            let _ = write!(self.svg, r#"<g transform="rotate({giro} {x} {y})">"#);
            return Ok(());
        }
        let tono = Tono::de(cabeza).ok_or_else(mal)?;
        let (forma, resto) = resto.split_once(' ').ok_or_else(mal)?;
        match forma {
            "p" => self.relleno(tono, resto),
            "l" => {
                let (grosor, camino) = resto.split_once(' ').ok_or_else(mal)?;
                self.linea(tono, grosor.parse().map_err(|_| mal())?, camino);
            }
            _ => match (forma, &numeros(resto)?[..]) {
                ("c", &[x, y, r]) => self.circulo(tono, [x, y], r),
                ("o", &[x, y, r, g]) => self.aro(tono, [x, y], r, g),
                ("e", &[x, y, rx, ry]) => self.elipse(tono, [x, y], [rx, ry]),
                ("e", &[x, y, rx, ry, g]) => {
                    let camino = format!(
                        "M{:.2} {y}A{rx} {ry} 0 1 0 {:.2} {y}A{rx} {ry} 0 1 0 {:.2} {y}Z",
                        x - rx,
                        x + rx,
                        x - rx
                    );
                    self.linea(tono, g, &camino);
                }
                ("r", &[x, y, w, h]) => self.caja(tono, [x, y, w, h], 0.0),
                ("r", &[x, y, w, h, e]) => self.caja(tono, [x, y, w, h], e),
                ("*", &[x, y, r, d, n]) => self.estrella(tono, [x, y], [r, d], n as usize),
                _ => return Err(mal()),
            },
        }
        Ok(())
    }

    /// Un dibujo entero como se escribe en `datos/sujetos.txt`.
    pub(crate) fn leer(texto: &str) -> Result<Self, String> {
        let mut l = Self::default();
        for t in texto.split(" ; ") {
            l.trazo(t)?;
        }
        Ok(l)
    }
}
