//! El muro: dónde va cada tarjeta. Cada una cae en la columna más corta, con el alto que le toca por la
//! proporción que ya se sabe antes de bajar su imagen, así que nada se mueve cuando llega.
//!
//! Se reparte en bandas horizontales, y solo se montan las que se ven. Es una cuenta sin dibujar nada:
//! diez mil tarjetas se colocan en un momento, y al llegar más solo se colocan las nuevas.

/// Alto de una banda. Las tarjetas empiezan en una y pueden acabar en la siguiente.
pub const BANDA: f32 = 480.0;
/// Separación entre tarjetas.
pub const HUECO: f32 = 14.0;
/// Lo que ocupa de alto lo escrito bajo una imagen, con el texto a su tamaño.
pub const PIE: f32 = 62.0;
/// Y bajo una portada nuestra, que ya lleva dentro el nombre.
pub const PIE_DE_PORTADA: f32 = 43.0;
/// Lo ancha que es una portada nuestra por cada punto de alto.
const DE_PORTADA: f32 = 1.42;
/// Entre qué proporciones se enseña una imagen: más alargada, se recorta.
const PROPORCIONES: (f32, f32) = (0.6, 1.85);

/// Una tarjeta en su sitio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Puesta {
    /// Esquina.
    pub x: f32,
    /// Esquina.
    pub y: f32,
    /// Alto de la imagen o de su portada.
    pub imagen: f32,
    /// Alto entero.
    pub alto: f32,
}

/// Lo que se le dice de cada una.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Forma {
    /// Con imagen, de esta proporción.
    Imagen(f32),
    /// Sin ninguna: con una portada nuestra.
    Portada,
}

/// Dónde va todo.
#[derive(Clone, Debug, Default)]
pub struct Muro {
    /// Cuántas columnas.
    pub columnas: usize,
    /// Lo que mide cada una.
    pub ancho: f32,
    escala: f32,
    sitio: f32,
    puestas: Vec<Puesta>,
    /// Hasta dónde llega cada columna.
    fondos: Vec<f32>,
    /// Qué tarjetas empiezan en cada banda.
    bandas: Vec<Vec<usize>>,
    /// Cambia cada vez que se vuelve a colocar.
    pub version: u64,
}

/// Cuántas columnas caben y cuánto mide cada una. En estrecho siempre dos.
pub fn columnas(sitio: f32) -> (usize, f32) {
    const MINIMO: f32 = 196.0;
    let caben = ((sitio + HUECO) / (MINIMO + HUECO)).floor();
    let columnas = caben.clamp(2.0, 6.0) as usize;
    let ancho = (sitio - HUECO * (columnas - 1) as f32) / columnas as f32;
    (columnas, ancho.floor().max(1.0))
}

impl Muro {
    /// Coloca las que falten, o todas si ha cambiado el sitio o el tamaño del texto. `formas` da la de
    /// cada una por su puesto; `rehacer`, que no son las mismas de antes.
    pub fn poner(
        &mut self,
        cuantas: usize,
        sitio: f32,
        escala: f32,
        rehacer: bool,
        forma: impl Fn(usize) -> Forma,
    ) {
        let sitio = sitio.max(1.0).round();
        if rehacer || self.sitio != sitio || self.escala != escala || cuantas < self.puestas.len() {
            let (columnas, ancho) = columnas(sitio);
            *self = Self {
                columnas,
                ancho,
                escala,
                sitio,
                puestas: Vec::with_capacity(cuantas),
                fondos: vec![0.0; columnas],
                bandas: Vec::new(),
                version: self.version + 1,
            };
        }
        if self.puestas.len() == cuantas {
            return;
        }
        self.version += 1;
        for i in self.puestas.len()..cuantas {
            let (imagen, alto) = match forma(i) {
                Forma::Imagen(p) => {
                    let p = if p.is_finite() { p } else { 1.0 };
                    let imagen = (self.ancho / p.clamp(PROPORCIONES.0, PROPORCIONES.1)).round();
                    (imagen, imagen + (PIE * escala).round())
                }
                Forma::Portada => {
                    let imagen = (self.ancho / DE_PORTADA).round();
                    (imagen, imagen + (PIE_DE_PORTADA * escala).round())
                }
            };
            let mut columna = 0;
            for (c, fondo) in self.fondos.iter().enumerate() {
                if *fondo < self.fondos[columna] {
                    columna = c;
                }
            }
            let y = self.fondos[columna];
            self.fondos[columna] = y + alto + HUECO;
            self.puestas.push(Puesta {
                x: columna as f32 * (self.ancho + HUECO),
                y,
                imagen,
                alto,
            });
            let banda = (y / BANDA).floor() as usize;
            if self.bandas.len() <= banda {
                self.bandas.resize(banda + 1, Vec::new());
            }
            self.bandas[banda].push(i);
        }
    }

    /// Alto de todo.
    pub fn alto(&self) -> f32 {
        let fondo = self.fondos.iter().copied().fold(0.0, f32::max);
        (fondo - HUECO).max(0.0)
    }

    /// Cuántas bandas hay.
    pub fn bandas(&self) -> usize {
        (self.alto() / BANDA).ceil().max(self.bandas.len() as f32) as usize
    }

    /// Lo que mide una: todas igual menos la última.
    pub fn alto_de(&self, banda: usize) -> f32 {
        if banda + 1 < self.bandas() {
            BANDA
        } else {
            (self.alto() - banda as f32 * BANDA).max(1.0)
        }
    }

    /// Las tarjetas que empiezan en una banda, con su sitio dentro de ella.
    pub fn en_banda(&self, banda: usize) -> impl Iterator<Item = (usize, Puesta)> {
        let desde = banda as f32 * BANDA;
        self.bandas.get(banda).into_iter().flatten().map(move |&i| {
            let p = self.puestas[i];
            (
                i,
                Puesta {
                    y: p.y - desde,
                    ..p
                },
            )
        })
    }

    /// Dónde está una.
    pub fn puesta(&self, i: usize) -> Option<Puesta> {
        self.puestas.get(i).copied()
    }

    /// La que hay al lado de `desde` yendo hacia allí, la más cercana a su centro.
    pub fn vecina(&self, desde: usize, hacia: Hacia) -> Option<usize> {
        let de = self.puesta(desde)?;
        let centro = |p: &Puesta| (p.x + self.ancho / 2.0, p.y + p.alto / 2.0);
        let (x, y) = centro(&de);
        let banda = (de.y / BANDA) as usize;
        // Lejos de aquí no puede estar: una tarjeta no mide más de una banda y media.
        let cerca = banda.saturating_sub(2)..=(banda + 3);
        cerca
            .filter_map(|b| self.bandas.get(b))
            .flatten()
            .filter(|&&i| i != desde)
            .filter_map(|&i| {
                let (ox, oy) = centro(&self.puestas[i]);
                let (dx, dy) = (ox - x, oy - y);
                let mismo = dx.abs() < 1.0;
                let vale = match hacia {
                    Hacia::Izquierda => dx < -1.0,
                    Hacia::Derecha => dx > 1.0,
                    Hacia::Arriba => mismo && dy < 0.0,
                    Hacia::Abajo => mismo && dy > 0.0,
                };
                vale.then(|| (i, dx.abs() * 4.0 + dy.abs()))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
}

/// Hacia dónde se va con las flechas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hacia {
    /// ←
    Izquierda,
    /// →
    Derecha,
    /// ↑
    Arriba,
    /// ↓
    Abajo,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formas(i: usize) -> Forma {
        match i % 5 {
            0 => Forma::Imagen(0.75),
            1 => Forma::Imagen(1.5),
            2 => Forma::Portada,
            3 => Forma::Imagen(9.0),
            _ => Forma::Imagen(f32::NAN),
        }
    }

    fn muro(cuantas: usize, sitio: f32) -> Muro {
        let mut m = Muro::default();
        m.poner(cuantas, sitio, 1.0, true, formas);
        m
    }

    #[test]
    fn ninguna_pisa_a_otra_ni_se_sale() {
        for sitio in [358.0, 520.0, 860.0, 1240.0] {
            let m = muro(300, sitio);
            for i in 0..300 {
                let a = m.puesta(i).unwrap();
                assert!(a.x >= 0.0 && a.x + m.ancho <= sitio + 0.5, "{sitio}");
                for j in 0..i {
                    let b = m.puesta(j).unwrap();
                    let aparte =
                        (a.x - b.x).abs() >= m.ancho || a.y >= b.y + b.alto || b.y >= a.y + a.alto;
                    assert!(aparte, "{i} pisa a {j} con {sitio}");
                }
            }
        }
    }

    #[test]
    fn cada_una_esta_en_una_banda_y_solo_en_una() {
        let m = muro(1_000, 860.0);
        let mut vistas = vec![0; 1_000];
        for b in 0..m.bandas() {
            for (i, p) in m.en_banda(b) {
                vistas[i] += 1;
                assert!((0.0..BANDA).contains(&p.y));
            }
        }
        assert!(vistas.iter().all(|v| *v == 1));
        let suma: f32 = (0..m.bandas()).map(|b| m.alto_de(b)).sum();
        assert!((suma - m.alto()).abs() < 1.5, "{suma} {}", m.alto());
    }

    #[test]
    fn las_que_llegan_no_mueven_a_las_que_estan() {
        let mut m = muro(40, 860.0);
        let antes: Vec<_> = (0..40).map(|i| m.puesta(i)).collect();
        let version = m.version;
        m.poner(80, 860.0, 1.0, false, formas);
        assert_ne!(m.version, version);
        assert_eq!(antes, (0..40).map(|i| m.puesta(i)).collect::<Vec<_>>());
        // Lo mismo otra vez no cuesta nada, y con otro ancho se recoloca.
        let version = m.version;
        m.poner(80, 860.0, 1.0, false, formas);
        assert_eq!(m.version, version);
        m.poner(80, 500.0, 1.0, false, formas);
        assert_eq!(m.columnas, 2);
    }

    #[test]
    fn las_columnas_segun_el_sitio() {
        assert_eq!(columnas(358.0).0, 2);
        assert_eq!(columnas(500.0).0, 2);
        assert_eq!(columnas(860.0).0, 4);
        assert_eq!(columnas(1_240.0).0, 5);
        assert_eq!(columnas(10.0).0, 2);
    }

    #[test]
    fn con_las_flechas_se_llega_a_la_de_al_lado() {
        let m = muro(60, 860.0);
        assert_eq!(m.vecina(0, Hacia::Derecha), Some(1));
        assert_eq!(m.vecina(1, Hacia::Izquierda), Some(0));
        assert_eq!(m.vecina(0, Hacia::Izquierda), None);
        assert_eq!(m.vecina(0, Hacia::Arriba), None);
        let abajo = m.vecina(0, Hacia::Abajo).unwrap();
        assert_eq!(m.puesta(abajo).unwrap().x, m.puesta(0).unwrap().x);
        assert_eq!(m.vecina(abajo, Hacia::Arriba), Some(0));
        assert_eq!(m.vecina(99, Hacia::Abajo), None);
    }

    #[test]
    fn de_diez_mil_cada_una_se_mira_una_vez_y_despues_solo_las_nuevas() {
        let miradas = std::cell::Cell::new(0);
        let forma = |i| {
            miradas.set(miradas.get() + 1);
            formas(i)
        };
        let mut m = Muro::default();
        m.poner(10_000, 1_240.0, 1.0, true, forma);
        assert!(m.bandas() > 100);
        assert_eq!(miradas.take(), 10_000);
        m.poner(10_060, 1_240.0, 1.0, false, forma);
        assert_eq!(miradas.take(), 60);
    }
}
