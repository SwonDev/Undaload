//! Cómo se coloca una escena: de cerca o de lejos, a qué lado, suelta o recortada en un marco. Con el mismo
//! dibujo salen miniaturas que no se confunden. Lo decide la propia obra, sin mirar a sus vecinas, y su familia lo
//! comparte.

use crate::azar::Azar;
use crate::escena::{Escena, Gesto, Hora, Lugar};
use crate::sujetos::{Medida, Seccion, medida, seccion, vuela};

/// Dónde va un dibujo: el centro de lo dibujado, a qué tamaño, cuánto sube del suelo y cuánto se inclina.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sitio {
    pub x: f32,
    pub k: f32,
    pub sube: f32,
    pub giro: f32,
    pub espejo: bool,
}

/// Lo que va detrás de quien sale y se lleva la luz: donde se cruzan, él se recorta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Marco {
    Disco,
    Arco,
    Cuadro,
    /// Un sol a medio salir.
    Medio,
    Rombo,
    Franja,
    Torre,
}

/// Lo que acompaña a quien va solo, para que no esté siempre en medio de la nada.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Eco {
    /// Los suyos, a lo lejos.
    Suyos,
    /// Se aleja: tres veces, cada vez más pequeño.
    Lejania,
    /// Su sombra, enorme.
    Sombra,
    /// Un alto en el que está subido.
    Alto,
}

/// Lo que queda más cerca que quien sale, sin taparlo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Delante {
    Hierba,
    Valla,
    Rocas,
    Escalones,
}

#[derive(Clone, Debug)]
pub(crate) struct Encuadre {
    pub suyo: Sitio,
    pub companero: Option<Sitio>,
    /// El compañero va detrás, con menos puntos.
    pub companero_detras: bool,
    /// Y cómo es de grande.
    pub marco: Option<(Marco, f32)>,
    pub delante: Option<Delante>,
    pub eco: Option<Eco>,
    /// Hacia dónde queda el hueco: -1 o 1.
    pub hueco: f32,
    /// Lo alto que es lo de detrás.
    pub relieve: f32,
    pub sitio_en_espejo: bool,
    pub astro: f32,
    /// Lo que se aleja esta entrega de la primera de su familia, y hacia dónde se corre.
    pub paso: [f32; 2],
}

/// Lo que mide el alto del lienzo, del cielo al agua.
const ALTO: f32 = 61.0;

const MARCOS: &[Marco] = &[
    Marco::Disco,
    Marco::Arco,
    Marco::Cuadro,
    Marco::Medio,
    Marco::Rombo,
    Marco::Franja,
    Marco::Torre,
];

/// Lo que inclinado se derramaría o se apagaría.
const DE_PIE: &[&str] = &[
    "vela",
    "lampara",
    "copa",
    "martini",
    "cerveza",
    "botella",
    "taza",
    "olla",
    "tarta",
    "helado",
    "matraz",
    "hoguera",
    "arbol",
    "flor",
    "arbol_navidad",
    "cama",
    "silla",
    "sofa",
    "crucero",
    "barco",
    "submarino",
    "tren_bala",
    "brindis",
    "tetera",
    "tintero",
    "atril",
];

/// Lo que ya es un marco, o lo que se dice con huecos: recortado dentro de otra forma no se entiende.
const CON_DETALLE: &[&str] = &[
    "arco_piedra",
    "atril",
    "azotea",
    "balas",
    "cabeza_dragon",
    "cabina",
    "calavera_lado",
    "camerino",
    "carguero",
    "casa_vuela",
    "clave_sol",
    "collar",
    "cono",
    "cortina",
    "diadema",
    "diana",
    "esfera_malla",
    "estandarte",
    "estanteria",
    "galeon",
    "laboratorio",
    "lacre",
    "luna_ventana",
    "madriguera",
    "maletin",
    "mascara_plumas",
    "mercado",
    "neon",
    "porton",
    "tablilla",
    "terciopelo",
    "tetera",
    "tintero",
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Plano {
    Entero,
    Cerca,
    Lejos,
    Lado,
    Ladeado,
    Recortado,
    ConEco(Eco),
}

impl Encuadre {
    pub(crate) fn de(e: &Escena) -> Self {
        // Un azar propio: lo que cambie en el fondo no mueve a quien sale.
        let mut azar = Azar::nuevo(e.semilla ^ 0xe4c0_adee);
        let lado = azar.uno_de(&[-1.0, 1.0]);
        let mut este = Self {
            suyo: Sitio {
                x: 50.0,
                k: 0.94 + azar.entre(0.0, 0.08),
                sube: 0.0,
                giro: 0.0,
                espejo: azar.toca(2),
            },
            companero: None,
            companero_detras: false,
            marco: None,
            delante: None,
            eco: None,
            hueco: lado,
            relieve: azar.uno_de(&[0.72, 0.9, 1.1, 1.3]),
            sitio_en_espejo: azar.toca(2),
            astro: azar.uno_de(&[0.8, 1.0, 1.25, 1.5]),
            paso: paso(e.variacion),
        };
        let Some(m) = medida(&e.sujeto) else {
            return este;
        };
        if let Some(otro) = e.companero.as_deref().and_then(medida) {
            let vuela = e.companero.as_deref().is_some_and(vuela);
            este.con_companero(&mut azar, lado, [m, otro], vuela);
        } else if e.cuantos <= 1 {
            este.solo(&mut azar, lado, m, e);
        }
        if este.marco.is_none() && este.eco.is_none() && !azar.toca(3) {
            este.delante = delante(e.lugar).map(|hay| azar.uno_de(hay));
        }
        let [lejos, corre] = este.paso;
        este.suyo.k *= lejos;
        este.suyo.x += corre;
        este
    }

    fn solo(&mut self, azar: &mut Azar, lado: f32, m: Medida, e: &Escena) {
        let (ancho, alto) = (m.a - m.de, ALTO - m.arriba);
        let mut planos = vec![Plano::Entero, Plano::Lado, Plano::Lado];
        if ancho < 74.0 && alto > 40.0 {
            planos.extend([Plano::Cerca; 2]);
        }
        // De lejos o en hueco, un dibujo de trazos finos no se ve en pequeño.
        if m.masa > 0.40 {
            planos.extend([Plano::Lejos; 2]);
            planos.push(Plano::ConEco(Eco::Sombra));
        }
        if m.masa > 0.30 {
            planos.extend([Plano::ConEco(Eco::Suyos), Plano::ConEco(Eco::Lejania)]);
            // Lo que ya brilla por detrás no deja sitio a un marco.
            if !matches!(e.gesto, Gesto::Onda | Gesto::Explosion)
                && !matches!(e.lugar, Lugar::Muros | Lugar::Teatro)
                && e.hora != Hora::Eclipse
                && !CON_DETALLE.contains(&e.sujeto.as_str())
            {
                planos.extend([Plano::Recortado; 4]);
            }
        }
        if !e.lugar.cerrado() && ancho < 80.0 {
            planos.push(Plano::ConEco(Eco::Alto));
        }
        let se_inclina = matches!(seccion(&e.sujeto), Seccion::Objetos | Seccion::Vehiculos);
        if se_inclina && !DE_PIE.contains(&e.sujeto.as_str()) {
            planos.extend([Plano::Ladeado; 2]);
        }
        let s = &mut self.suyo;
        let cabe = |k: f32| k.min(97.0 / ancho);
        match azar.uno_de(&planos) {
            Plano::Entero => s.k = cabe(s.k),
            Plano::Cerca => {
                s.k = cabe(azar.entre(1.22, 1.42));
                // Lo que no cabe de alto queda bajo el agua.
                s.sube = -(alto * s.k - ALTO).max(0.0);
                s.x -= lado * azar.entre(0.0, (97.0 - ancho * s.k) * 0.5);
            }
            Plano::Lejos => {
                s.k = azar.entre(0.58, 0.68);
                s.x -= lado * azar.entre(14.0, 24.0);
                self.relieve *= 1.2;
            }
            Plano::Lado => {
                s.k = cabe(azar.entre(0.78, 0.92));
                s.x -= lado * (97.0 - ancho * s.k).max(0.0) * azar.entre(0.36, 0.50);
            }
            Plano::Ladeado => {
                s.k = cabe(azar.entre(0.80, 0.92));
                s.giro = azar.uno_de(&[-1.0, 1.0]) * azar.entre(11.0, 21.0);
                s.sube = 4.0;
                s.x -= lado * azar.entre(0.0, 9.0);
            }
            Plano::Recortado => {
                s.k = cabe(azar.entre(0.66, 0.84));
                // Uno estrecho parte en trozos lo que es ancho.
                let anchos = if ancho * s.k < 40.0 {
                    MARCOS
                } else {
                    &MARCOS[..5]
                };
                self.marco = Some((azar.uno_de(anchos), azar.entre(0.80, 1.12)));
                s.x -= lado * azar.entre(0.0, 16.0);
            }
            Plano::ConEco(eco) => {
                self.eco = Some(eco);
                match eco {
                    Eco::Suyos => s.k = cabe(azar.entre(0.74, 0.84)),
                    Eco::Lejania => {
                        s.k = azar.entre(0.66, 0.78);
                        s.x -= lado * azar.entre(15.0, 21.0);
                    }
                    Eco::Sombra => {
                        s.k = azar.entre(0.54, 0.62);
                        s.x -= lado * azar.entre(16.0, 24.0);
                    }
                    Eco::Alto => {
                        s.sube = azar.entre(11.0, 17.0);
                        s.k = azar.entre(0.60, 0.74).min((ALTO - s.sube) / alto);
                        s.x -= lado * azar.entre(10.0, 20.0);
                    }
                }
            }
        }
        // Que no se salga por los lados: allí se cortaría de golpe.
        let sobra = (100.0 - ancho * s.k).max(0.0) * 0.5;
        s.x = s.x.clamp(50.0 - sobra, 50.0 + sobra);
    }

    fn con_companero(&mut self, azar: &mut Azar, lado: f32, [m, otro]: [Medida; 2], vuela: bool) {
        let (ancho, suyo) = (m.a - m.de, otro.a - otro.de);
        let s = &mut self.suyo;
        let mut o = Sitio {
            x: 50.0 + lado * 31.0,
            k: 0.52,
            sube: 0.0,
            giro: 0.0,
            espejo: lado > 0.0,
        };
        // Pequeño, lo de trazos finos no se ve; y en lo alto solo está lo que vuela.
        let maneras: &[u8] = match (m.masa > 0.28, vuela) {
            (true, true) => &[0, 1, 2, 3, 3, 4],
            (true, false) => &[0, 1, 2, 4],
            (false, true) => &[0, 3, 4],
            (false, false) => &[0, 4],
        };
        match azar.uno_de(maneras) {
            0 => (s.x, s.k) = (50.0 - lado * 13.0, 0.86),
            // De tú a tú.
            1 => {
                (s.x, s.k) = (50.0 - lado * 22.0, 0.70);
                (o.x, o.k) = (50.0 + lado * 25.0, 0.62);
            }
            // El otro, enorme y detrás.
            2 => {
                (s.x, s.k) = (50.0 - lado * 18.0, 0.66);
                (o.x, o.k) = (50.0 + lado * 14.0, 0.98);
                self.companero_detras = true;
            }
            // El otro, en lo alto.
            3 => {
                (s.x, s.k) = (50.0 - lado * 10.0, 0.80);
                (o.x, o.k, o.sube) = (50.0 + lado * 34.0, 0.42, 30.0);
            }
            // El otro, delante de alguien muy cerca.
            _ => {
                (s.x, s.k) = (50.0 - lado * 8.0, (92.0 / ancho).min(1.14));
                s.sube = -((ALTO - m.arriba) * s.k - ALTO).max(0.0);
                (o.x, o.k) = (50.0 + lado * 34.0, 0.44);
            }
        }
        // Cada uno en su mitad: si se tocan, no se sabe cuál es cuál.
        if !self.companero_detras {
            let libre = 97.0 - suyo * o.k;
            s.k = s.k.min(libre.max(40.0) / ancho);
            o.x = 50.0 + lado * (48.5 - suyo * o.k * 0.5);
            s.x = 50.0 - lado * (48.5 - ancho * s.k * 0.5).max(0.0);
        }
        self.companero = Some(o);
    }
}

/// Cada entrega de una familia, a otra distancia y un poco más allá: se reconoce, y no es la misma.
fn paso(variacion: u16) -> [f32; 2] {
    if variacion == 0 {
        return [1.0, 0.0];
    }
    let v = usize::from(variacion);
    [
        [0.96, 0.89, 0.82, 0.93, 0.86][v % 5],
        [0.0, 4.0, -4.0][v % 3],
    ]
}

/// Lo que puede haber en primer término en cada sitio.
fn delante(lugar: Lugar) -> Option<&'static [Delante]> {
    use Delante::{Escalones, Hierba, Rocas, Valla};
    Some(match lugar {
        Lugar::Campo | Lugar::Bosque | Lugar::Montanas | Lugar::Pueblo | Lugar::Jungla => {
            &[Hierba, Valla, Rocas]
        }
        Lugar::Costa | Lugar::Mar | Lugar::Dunas | Lugar::Desierto | Lugar::Nieve => {
            &[Rocas, Hierba]
        }
        Lugar::Ciudad | Lugar::Calle | Lugar::Carretera => &[Valla, Escalones],
        Lugar::Cementerio | Lugar::Ruinas | Lugar::Japon => &[Hierba, Escalones],
        Lugar::Habitacion | Lugar::Muros => &[Escalones],
        Lugar::Nada => &[Rocas, Valla, Hierba, Escalones],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lo_que_no_se_inclina_ni_se_recorta_esta_dibujado() {
        for nombre in DE_PIE.iter().chain(CON_DETALLE) {
            assert!(medida(nombre).is_some(), "{nombre} no es de los nuestros");
        }
    }
}
