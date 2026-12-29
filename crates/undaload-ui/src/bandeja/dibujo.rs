//! La ola de la barra de menús, dibujada para cada cosa que puede estar pasando.
//!
//! Sale de la marca en plantilla: una sola tinta, y lo que cambia es la opacidad, que es lo que macOS tiñe
//! en una barra clara, oscura o transparente. Cada dibujo se hace a la medida exacta de las dos densidades.

use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;

/// Puntos que mide el icono.
pub const LADO: f32 = 22.0;
/// Lo que se ve de la parte de la ola a la que no ha llegado el agua.
const SECO: f32 = 0.38;

/// Qué está pasando.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Fase {
    /// Nada que contar: la marca, entera.
    #[default]
    Calma,
    /// El agua, hasta donde va el conjunto, y se mece.
    Bajando(u8),
    /// Una luz lenta cruza la ola.
    Compartiendo,
    /// El agua, quieta.
    EnPausa(u8),
    /// Una luz va y viene: se comprueba o se analiza algo.
    Mirando,
    /// La ola, seca y tachada.
    SinRed,
    /// La ola rompe, una vez.
    Rompe,
}

/// Lo que enseña el icono.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Ola {
    pub fase: Fase,
    /// Algo pide atención: un punto arriba a la derecha.
    pub punto: bool,
    /// Lo que ha terminado sin que nadie lo haya visto: su cifra, abajo a la derecha, como en el Dock.
    pub sin_ver: u8,
}

/// Las cifras, de tres por cinco puntos, y el «+» de cuando no caben.
const CIFRAS: [[u8; 5]; 11] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 2, 2, 2],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
    [0, 2, 7, 2, 0],
];
/// La más alta que se escribe entera.
const TOPE: u8 = 99;
/// Alto de la chapa que lleva la cifra, y lo que se aparta la ola de ella.
const CHAPA: f32 = 7.0;
const APARTE: f32 = 1.0;
/// Desde aquí, a la derecha y hacia abajo, solo asomaría una esquirla de la punta de la ola: se quita.
const ESQUIRLA: [f32; 2] = [18.0, 12.0];

/// Una marca de `lado` píxeles, con su opacidad de 0 a 1.
struct Marca {
    lado: usize,
    tinta: Vec<f32>,
    /// Dónde hay tinta, en píxeles: izquierda, arriba, derecha y abajo, sin incluir los dos últimos.
    caja: [f32; 4],
}

static MARCAS: LazyLock<[Marca; 2]> = LazyLock::new(|| {
    [
        Marca::leer(include_bytes!("../../../../assets/ola-barra.png")),
        Marca::leer(include_bytes!("../../../../assets/ola-barra@2x.png")),
    ]
});

impl Marca {
    fn leer(png: &[u8]) -> Self {
        let imagen = rune::image::png_rgba8(png).expect("la marca es un PNG de la app");
        let lado = imagen.width() as usize;
        let tinta: Vec<f32> = imagen
            .into_raw()
            .chunks(4)
            .map(|p| f32::from(p[3]) / 255.0)
            .collect();
        let hay = |x: usize, y: usize| tinta[y * lado + x] > 0.0;
        let columnas: Vec<usize> = (0..lado)
            .filter(|x| (0..lado).any(|y| hay(*x, y)))
            .collect();
        let filas: Vec<usize> = (0..lado)
            .filter(|y| (0..lado).any(|x| hay(x, *y)))
            .collect();
        let bordes = |v: &[usize]| {
            let (a, b) = (v.first(), v.last());
            (*a.expect("tinta") as f32, *b.expect("tinta") as f32 + 1.0)
        };
        let ((x0, x1), (y0, y1)) = (bordes(&columnas), bordes(&filas));
        Self {
            lado,
            tinta,
            caja: [x0, y0, x1, y1],
        }
    }
}

/// Un dibujo y, si se mueve, los velos que lo aclaran en cada momento de la vuelta. Así macOS lo tiñe una vez
/// y lo que se mueve lo pinta su compositor, sin que trabaje la app.
#[derive(Clone, Debug, PartialEq)]
pub struct Tira {
    /// A las dos densidades, en RGBA.
    pub base: [Vec<u8>; 2],
    /// Lo que deja ver cada uno, a la densidad fina: es una luz suave, y la forma la pone la base.
    pub velos: Vec<Vec<u8>>,
    /// Velos por segundo.
    pub por_segundo: f64,
    /// Se ve una vez y se queda en el último.
    pub una_vez: bool,
}

impl Fase {
    /// Cuántos dibujos tiene su vuelta y cuántos por segundo. Nunca más de ocho.
    fn ritmo(self) -> (usize, f64) {
        match self {
            Self::Calma | Self::EnPausa(_) | Self::SinRed => (1, 0.0),
            Self::Bajando(_) => (12, 6.0),
            Self::Compartiendo => (16, 4.0),
            Self::Mirando => (12, 5.0),
            Self::Rompe => (10, 8.0),
        }
    }
}

impl Fase {
    pub fn se_mueve(self) -> bool {
        self.ritmo().0 > 1
    }
}

impl Ola {
    /// La cifra que cabe: de cien en adelante es «más de las que se escriben».
    pub fn cuenta(cuantas: usize) -> u8 {
        u8::try_from(cuantas).unwrap_or(u8::MAX).min(TOPE + 1)
    }

    /// Los dibujos de la cifra, de izquierda a derecha.
    fn cifras(self) -> impl Iterator<Item = [u8; 5]> {
        let n = usize::from(self.sin_ver);
        let (decenas, unidades) = if self.sin_ver > TOPE {
            (0, 10)
        } else {
            (n / 10, n % 10)
        };
        [
            (decenas > 0).then_some(decenas),
            (n > 0).then_some(unidades),
        ]
        .into_iter()
        .flatten()
        .map(|i| CIFRAS[i])
    }

    /// A qué distancia queda un sitio, en puntos, del borde de la chapa: negativa, dentro. Nada si no hay.
    fn lejos_de_la_chapa(self, x: f32, y: f32) -> Option<f32> {
        let ancho = match self.cifras().count() {
            0 => return None,
            n => 4.0 * n as f32 + 3.0,
        };
        let radio = CHAPA / 2.0;
        let dx = (x - (LADO - ancho / 2.0)).abs() - (ancho / 2.0 - radio);
        Some(dx.max(0.0).hypot(y - (LADO - radio)) - radio)
    }

    /// ¿Cae ahí el trazo de una cifra? Va calado en la chapa.
    fn en_la_cifra(self, x: f32, y: f32) -> bool {
        let cuantas = self.cifras().count() as f32;
        let (x, y) = (x - (LADO - 4.0 * cuantas - 1.0), y - (LADO - CHAPA + 1.0));
        if x < 0.0 || !(0.0..5.0).contains(&y) {
            return false;
        }
        let (columna, fila) = (x as usize, y as usize);
        self.cifras()
            .nth(columna / 4)
            .is_some_and(|c| columna % 4 < 3 && c[fila] >> (2 - columna % 4) & 1 == 1)
    }

    /// Sus dibujos. `quieta` es sin movimiento: uno solo que dice lo mismo.
    pub fn tira(self, quieta: bool) -> Tira {
        let (cuantos, por_segundo) = self.fase.ritmo();
        if quieta || cuantos == 1 {
            return Tira {
                base: self.cuadro(None),
                velos: Vec::new(),
                por_segundo: 0.0,
                una_vez: false,
            };
        }
        let entera = Self {
            fase: Fase::Calma,
            ..self
        };
        Tira {
            base: entera.cuadro(None),
            velos: (0..cuantos)
                .map(|i| self.velo(i as f32 / cuantos as f32))
                .collect(),
            por_segundo,
            una_vez: self.fase == Fase::Rompe,
        }
    }

    /// El dibujo entero, sin movimiento.
    fn cuadro(self, t: Option<f32>) -> [Vec<u8>; 2] {
        [0, 1].map(|i| {
            let marca = &MARCAS[i];
            pintar(marca.lado, |x, y| self.alfa(marca, x, y, t))
        })
    }

    /// Cuánto deja ver de la base en el momento `t` de la vuelta, de 0 a 1.
    fn velo(self, t: f32) -> Vec<u8> {
        let marca = &MARCAS[1];
        pintar(marca.lado, |x, y| {
            let escala = marca.lado as f32 / LADO;
            let (px, py) = ((x as f32 + 0.5) / escala, (y as f32 + 0.5) / escala);
            let chapa = self.lejos_de_la_chapa(px, py);
            if self.punto && lejos_del_punto(px, py) < 4.0 || chapa.is_some_and(|d| d < APARTE) {
                return 1.0;
            }
            self.luz(marca, x, y, Some(t))
        })
    }

    /// La opacidad de un píxel del dibujo entero.
    fn alfa(self, marca: &Marca, columna: usize, fila: usize, t: Option<f32>) -> f32 {
        let escala = marca.lado as f32 / LADO;
        let (px, py) = (columna as f32 + 0.5, fila as f32 + 0.5);
        let tinta = marca.tinta[fila * marca.lado + columna];
        let alfa = if self.fase == Fase::SinRed {
            // De abajo a la izquierda a arriba a la derecha, con hueco a los lados para que se lea.
            let raya = ((px + py) / escala - LADO).abs() / std::f32::consts::SQRT_2;
            let largo = ((px - py) / escala).abs() / std::f32::consts::SQRT_2;
            let punta = (10.5 - largo).clamp(0.0, 1.0 / escala) * escala;
            let trazo = ((0.85 - raya) * escala + 0.5).clamp(0.0, 1.0) * punta;
            let hueco = ((2.1 - raya) * escala + 0.5).clamp(0.0, 1.0) * punta;
            trazo.max(tinta * SECO * (1.0 - hueco))
        } else {
            tinta * self.luz(marca, columna, fila, t)
        };
        let alfa = match self.lejos_de_la_chapa(px / escala, py / escala) {
            None => alfa,
            Some(_) if self.en_la_cifra(px / escala, py / escala) => 0.0,
            Some(lejos)
                if lejos > 0.5 && px / escala > ESQUIRLA[0] && py / escala > ESQUIRLA[1] =>
            {
                0.0
            }
            Some(lejos) => {
                let borde = |hasta: f32| ((hasta - lejos) * escala + 0.5).clamp(0.0, 1.0);
                borde(0.0).max(alfa * (1.0 - borde(APARTE)))
            }
        };
        if !self.punto {
            return alfa;
        }
        let lejos = lejos_del_punto(px / escala, py / escala);
        let borde = |radio: f32| ((radio - lejos) * escala + 0.5).clamp(0.0, 1.0);
        borde(2.6).max(alfa * (1.0 - borde(4.0)))
    }

    /// Cuánto se ve la tinta en un píxel. Sin `t`, el momento que mejor dice lo que pasa.
    fn luz(self, marca: &Marca, columna: usize, fila: usize, t: Option<f32>) -> f32 {
        let [x0, y0, x1, y1] = marca.caja;
        // Dentro de la ola, de 0 a 1.
        let x = (columna as f32 + 0.5 - x0) / (x1 - x0);
        let y = (fila as f32 + 0.5 - y0) / (y1 - y0);
        let mojada = |superficie: f32| {
            let dentro = ((y - superficie) * (y1 - y0) + 0.5).clamp(0.0, 1.0);
            SECO + (1.0 - SECO) * dentro
        };
        let agua = |nivel: u8, vaiven: f32| {
            let nivel = f32::from(nivel.min(100)) / 100.0;
            if nivel >= 1.0 {
                return 1.0;
            }
            // Sin agua, o casi llena, no hay nada que se mueva.
            let amplitud = vaiven * (nivel * 8.0).min((1.0 - nivel) * 8.0).clamp(0.0, 1.0);
            let onda = t.map_or(0.0, |t| amplitud * (TAU * (x * 1.2 - t)).sin());
            mojada(1.0 - nivel + onda)
        };
        match self.fase {
            Fase::Calma | Fase::SinRed => 1.0,
            Fase::Bajando(nivel) => agua(nivel, 0.075),
            Fase::EnPausa(nivel) => agua(nivel, 0.0),
            Fase::Compartiendo => {
                let luz = 0.5 + 0.5 * (TAU * (x * 0.8 - t.unwrap_or(0.4))).cos();
                0.5 + 0.5 * luz
            }
            Fase::Mirando => {
                let centro = t.map_or(0.5, |t| 0.5 - 0.42 * (TAU * t).cos());
                let lejos = (x - centro) / 0.2;
                0.45 + 0.55 * (-lejos * lejos).exp()
            }
            // El agua se retira de golpe y vuelve, cada vez con menos vaivén, hasta llenarla.
            Fase::Rompe => t.map_or(1.0, |t| {
                let cae = 0.72 * (PI * t.sqrt()).sin();
                let onda = 0.16 * (1.0 - t) * (TAU * (x * 1.1 - 1.5 * t)).sin();
                mojada(cae + onda)
            }),
        }
    }
}

/// A qué distancia queda un sitio del icono del centro del punto de aviso, en puntos.
fn lejos_del_punto(x: f32, y: f32) -> f32 {
    (x - 18.6).hypot(y - 4.4)
}

/// Un cuadrado de `lado` píxeles en negro, con la opacidad que diga `alfa`.
fn pintar(lado: usize, alfa: impl Fn(usize, usize) -> f32) -> Vec<u8> {
    let mut puntos = Vec::with_capacity(lado * lado * 4);
    for y in 0..lado {
        for x in 0..lado {
            let a = alfa(x, y).clamp(0.0, 1.0);
            puntos.extend([0, 0, 0, (a * 255.0).round() as u8]);
        }
    }
    puntos
}

#[cfg(test)]
mod tests {
    use super::*;

    const FASES: [Fase; 8] = [
        Fase::Calma,
        Fase::Bajando(40),
        Fase::Compartiendo,
        Fase::EnPausa(40),
        Fase::Mirando,
        Fase::SinRed,
        Fase::Rompe,
        Fase::Bajando(100),
    ];

    fn sola(fase: Fase) -> Ola {
        Ola {
            fase,
            ..Ola::default()
        }
    }

    /// Lo que se ve en cada momento: la base con cada velo encima.
    fn vistos(tira: &Tira) -> Vec<[Vec<u8>; 2]> {
        if tira.velos.is_empty() {
            return vec![tira.base.clone()];
        }
        let tapar = |base: &[u8], velo: &dyn Fn(usize) -> u8| {
            let mut puntos = base.to_vec();
            for (i, p) in puntos.chunks_mut(4).enumerate() {
                p[3] = (u16::from(p[3]) * u16::from(velo(i)) / 255) as u8;
            }
            puntos
        };
        tira.velos
            .iter()
            .map(|v| {
                let llano = |i: usize| v[((i / 22 * 2) * 44 + i % 22 * 2) * 4 + 3];
                [
                    tapar(&tira.base[0], &llano),
                    tapar(&tira.base[1], &|i| v[i * 4 + 3]),
                ]
            })
            .collect()
    }

    /// Lo que cubre cada fila del dibujo fino.
    fn por_filas(cuadro: &[Vec<u8>; 2]) -> Vec<u32> {
        cuadro[1]
            .chunks(44 * 4)
            .map(|f| f.chunks(4).map(|p| u32::from(p[3])).sum())
            .collect()
    }

    /// La plantilla lleva una sola tinta: lo que cambia es la opacidad, que es lo que mira macOS.
    #[test]
    fn todo_es_de_un_solo_color_y_a_su_medida() {
        for fase in FASES {
            for punto in [false, true] {
                let tira = Ola {
                    punto,
                    ..sola(fase)
                }
                .tira(false);
                assert!(tira.por_segundo <= 8.0 && tira.velos.len() <= 16);
                for cuadro in &vistos(&tira) {
                    for (datos, lado) in cuadro.iter().zip([22, 44]) {
                        assert_eq!(datos.len(), lado * lado * 4);
                        assert!(datos.chunks(4).all(|p| p[..3] == [0, 0, 0]));
                        assert!(datos.chunks(4).any(|p| p[3] > 200), "{fase:?} no se ve");
                    }
                }
            }
        }
    }

    #[test]
    fn en_calma_es_la_marca_tal_cual() {
        let calma = &sola(Fase::Calma).tira(false).base;
        for (hecho, png) in calma.iter().zip([
            &include_bytes!("../../../../assets/ola-barra.png")[..],
            include_bytes!("../../../../assets/ola-barra@2x.png"),
        ]) {
            let suya = rune::image::png_rgba8(png).expect("png").into_raw();
            let alfas = |d: &[u8]| d.chunks(4).map(|p| p[3]).collect::<Vec<_>>();
            assert_eq!(alfas(hecho), alfas(&suya));
        }
    }

    /// El alto de la ola cae en píxeles enteros: la fila de fuera está vacía y la suya, llena.
    #[test]
    fn la_marca_es_nitida_a_las_dos_densidades() {
        for marca in MARCAS.iter() {
            let borde = (marca.lado - marca.lado * 9 / 11) / 2;
            let fila = |y: usize| {
                let suya = &marca.tinta[y * marca.lado..(y + 1) * marca.lado];
                suya.iter().copied().fold(0.0, f32::max)
            };
            assert_eq!([fila(borde - 1), fila(marca.lado - borde)], [0.0, 0.0]);
            assert!(fila(borde) > 0.78 && fila(marca.lado - borde - 1) > 0.78);
        }
    }

    #[test]
    fn el_agua_sube_por_la_ola() {
        let entera = por_filas(&sola(Fase::Calma).cuadro(None));
        let llenas = |avance: u8| {
            let filas = por_filas(&sola(Fase::EnPausa(avance)).cuadro(None));
            let igual = filas.iter().zip(&entera).filter(|(a, b)| **b > 0 && a == b);
            igual.count()
        };
        let con_tinta = entera.iter().filter(|f| **f > 0).count();
        assert_eq!([llenas(0), llenas(100)], [0, con_tinta]);
        assert!(llenas(30) < llenas(60));
    }

    #[test]
    fn lo_que_se_mueve_se_mueve_y_el_bucle_no_da_saltos() {
        for fase in [Fase::Bajando(40), Fase::Compartiendo, Fase::Mirando] {
            let cuadros = vistos(&sola(fase).tira(false));
            let salto = |a: &[Vec<u8>; 2], b: &[Vec<u8>; 2]| -> u64 {
                a[1].iter()
                    .zip(&b[1])
                    .map(|(a, b)| u64::from(a.abs_diff(*b)))
                    .sum()
            };
            let pasos: Vec<u64> = cuadros.windows(2).map(|p| salto(&p[0], &p[1])).collect();
            assert!(pasos.iter().all(|p| *p > 0), "{fase:?} se para");
            let mayor = pasos.iter().max().expect("pasos");
            let vuelta = salto(cuadros.last().expect("último"), &cuadros[0]);
            assert!(vuelta <= mayor * 5 / 4, "{fase:?}: {vuelta} de {mayor}");
        }
    }

    #[test]
    fn al_romper_acaba_como_en_calma() {
        let fin = sola(Fase::Rompe).cuadro(None);
        assert_eq!(fin, sola(Fase::Calma).cuadro(None));
        assert!(sola(Fase::Rompe).tira(false).una_vez);
    }

    #[test]
    fn sin_movimiento_hay_un_dibujo_y_cada_estado_se_distingue() {
        let quietos: Vec<_> = FASES[..6]
            .iter()
            .map(|f| {
                let tira = sola(*f).tira(true);
                assert_eq!((tira.velos.len(), tira.por_segundo), (0, 0.0));
                tira.base
            })
            .collect();
        for (i, a) in quietos.iter().enumerate() {
            for (j, b) in quietos.iter().enumerate().skip(i + 1) {
                // En pausa y bajando, sin moverse, es la misma agua: lo dice la velocidad de al lado.
                if [i, j] != [1, 3] {
                    assert_ne!(a, b, "{:?} y {:?}", FASES[i], FASES[j]);
                }
            }
        }
        let con_punto = Ola {
            fase: Fase::Calma,
            punto: true,
            sin_ver: 0,
        };
        assert_ne!(con_punto.cuadro(None), quietos[0]);
    }

    #[test]
    fn la_cifra_se_lee_y_no_se_mueve_con_el_agua() {
        let con = |cuantas| Ola {
            sin_ver: Ola::cuenta(cuantas),
            ..sola(Fase::Bajando(50))
        };
        let hojas: Vec<_> = [0, 1, 3, 12, 99, 100, 5_000]
            .map(|n| con(n).cuadro(None))
            .into();
        for (i, a) in hojas.iter().enumerate() {
            for (j, b) in hojas.iter().enumerate().skip(i + 1) {
                assert_eq!(a == b, [i, j] == [5, 6], "{i} y {j}");
            }
        }
        // A la densidad llana cada trazo es un píxel entero: el palo del 1, calado en su chapa.
        let en = |x: usize, y: usize| hojas[1][0][(y * 22 + x) * 4 + 3];
        assert_eq!([en(17, 17), en(18, 18), en(20, 18)], [0, 0, 255]);
        for velo in con(3).tira(false).velos {
            assert_eq!(velo[(36 * 44 + 36) * 4 + 3], 255, "el agua no la apaga");
        }
    }

    /// Una hoja con cada estado y cada momento, en barra clara y oscura, para mirarla:
    /// `UNDALOAD_HOJA=/tmp/hoja.png`.
    #[test]
    fn hoja_para_mirar() {
        let Some(ruta) = std::env::var_os("UNDALOAD_HOJA") else {
            return;
        };
        const PASO: usize = 52;
        let tiras: Vec<_> = FASES
            .iter()
            .map(|f| (sola(*f), false))
            .chain([(sola(Fase::Compartiendo), true)])
            .chain([(
                Ola {
                    fase: Fase::Bajando(70),
                    punto: true,
                    sin_ver: 0,
                },
                false,
            )])
            .chain([1, 3, 12, 250].map(|n| {
                let ola = Ola {
                    sin_ver: Ola::cuenta(n),
                    punto: n == 3,
                    ..sola(Fase::Bajando(70))
                };
                (ola, false)
            }))
            .map(|(o, quieta)| vistos(&o.tira(quieta)))
            .collect();
        // A 2x y, a la derecha, a 1x; arriba en claro y abajo en oscuro.
        let (ancho, alto) = (PASO * 17 + 32, PASO * tiras.len());
        let mut hoja = vec![0_u8; ancho * alto * 2 * 4];
        for (mitad, (papel, tinta)) in [(0, (232.0, 20.0)), (1, (34.0, 245.0))] {
            for p in hoja[mitad * ancho * alto * 4..][..ancho * alto * 4].chunks_mut(4) {
                p.copy_from_slice(&[papel as u8, papel as u8, papel as u8, 255]);
            }
            let mut pegar = |datos: &[u8], lado: usize, x0: usize, y0: usize| {
                for (i, p) in datos.chunks(4).enumerate() {
                    let (x, y) = (x0 + i % lado, y0 + i / lado + mitad * alto);
                    let a = f32::from(p[3]) / 255.0;
                    let v = (papel * (1.0 - a) + tinta * a) as u8;
                    hoja[(y * ancho + x) * 4..][..3].copy_from_slice(&[v, v, v]);
                }
            };
            for (fila, cuadros) in tiras.iter().enumerate() {
                for (i, c) in cuadros.iter().enumerate() {
                    pegar(&c[1], 44, 4 + i * PASO, 4 + fila * PASO);
                }
                pegar(&cuadros[0][0], 22, 4 + 17 * PASO, 14 + fila * PASO);
            }
        }
        let png = rune::encode_png_rgba8(ancho as u32, alto as u32 * 2, &hoja).expect("png");
        std::fs::write(ruta, png).expect("hoja");
    }
}
