//! El delfín: muy de vez en cuando sale del mar en calma, salta y vuelve a entrar. Aquí se decide cuándo, desde
//! dónde y cómo se mueve; el dibujo está en `vista/delfin.rs`.
//!
//! Cuenta el tiempo que se lleva viendo el agua, no el de reloj, y no tiene temporizador: mira cuando el mar ya
//! ha pedido un fotograma. Si algo no acompaña (se escribe, la ventana está sin foco, el Mac ahorra energía),
//! espera.

use std::cell::Cell;
use std::f32::consts::PI;
use std::hash::{BuildHasher as _, RandomState};

use rune::Live;

use crate::state::State;
use crate::vista::Mar;

/// Entre uno y otro, en segundos de ver el agua.
const ENTRE: [f32; 2] = [4.0 * 60.0, 10.0 * 60.0];
/// Segundos que se deja para otro rato si ahora no puede ser.
const OTRO_RATO: f32 = 45.0;
/// Segundos sin escribir para que salga.
const SIN_ESCRIBIR: f64 = 8.0;
/// Lo lejos que cae del anterior, en partes del ancho; y lo menos, si el agua es tan estrecha que no da para más.
const LEJOS: f32 = 0.22;
const APARTE: f32 = 0.11;
/// Segundos que tarda en irse si el mar cambia con él en el aire.
const APARTARSE: f32 = 0.15;
/// Segundos de más después de entrar, hasta que el agua se calma.
const CALMARSE: f32 = 1.35;
/// Segundos que el agua avisa antes de que asome.
const AVISO: f32 = 0.2;
/// El punto del cuerpo que sigue la parábola, desde el morro. El mismo que en `delfin.wgsl`.
const CENTRO: f32 = 0.42;
/// A qué altura está cada ola, desde lo alto del agua, como en `marea.wgsl`; y detrás, el agua de aquí delante.
const OLAS: [f32; 5] = [52.0, 90.0, 130.0, 172.0, 212.0];
/// Lo que puede medir, en puntos. Más pequeño, con tan pocos puntos, dejaría de parecer un delfín.
const LARGO: [f32; 2] = [118.0, 164.0];
/// Lo que queda libre entre el buscador y su cima: caben el lomo y la aleta.
const LOMO: f32 = 24.0;
/// Lo que cae por segundo al cuadrado, en largos: un mular mide 2,7 metros.
const GRAVEDAD: f32 = 9.8 / 2.7;

/// Dónde hay agua y qué tiene delante. Lo apunta la vista.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sitio {
    /// Ancho del agua.
    pub ancho: f32,
    /// Solo asoma la ola del fondo: debajo del buscador hay algo que continuar, y ahí no se salta.
    pub baja: bool,
    /// El buscador de la portada: de qué x a qué x, y dónde acaba, desde lo alto del agua.
    pub estorbo: Option<[f32; 3]>,
}

/// Un salto, de la ola de la que sale a la misma ola.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Salto {
    /// Dónde rompe el agua al salir.
    x: f32,
    /// Hacia la derecha, 1; hacia la izquierda, -1.
    hacia: f32,
    /// La ola de la que sale, de 0, la del fondo, a 3; 4 es el agua de aquí delante.
    pub ola: usize,
    /// Lo que mide.
    pub largo: f32,
    gravedad: f32,
    /// Con cuánta velocidad sale, a lo ancho y a lo alto.
    v: [f32; 2],
}

/// Cómo está el cuerpo en un instante.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Postura {
    /// Su centro, desde lo alto del agua.
    x: f32,
    y: f32,
    /// Hacia dónde apunta, en radianes: hacia arriba, positivo.
    angulo: f32,
    /// Lo que se dobla de morro a cola.
    curva: f32,
    /// Lo que se aparta la cola del lomo, en largos.
    coletazo: f32,
}

fn suave(desde: f32, hasta: f32, x: f32) -> f32 {
    let u = ((x - desde) / (hasta - desde)).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

impl Salto {
    /// Uno que sube `alto` y avanza `ancho`.
    fn nuevo(x: f32, hacia: f32, ola: usize, largo: f32, alto: f32, ancho: f32) -> Self {
        let gravedad = GRAVEDAD * largo;
        let sube = (2.0 * gravedad * alto).sqrt();
        let vuela = 2.0 * sube / gravedad;
        Self {
            x,
            hacia,
            ola,
            largo,
            gravedad,
            v: [ancho / vuela, sube],
        }
    }

    /// Segundos que pasa su centro en el aire.
    fn vuela(&self) -> f32 {
        2.0 * self.v[1] / self.gravedad
    }

    /// Lo que tarda el morro en ir por delante del centro.
    fn adelanto(&self) -> f32 {
        CENTRO * self.largo / self.v[0].hypot(self.v[1])
    }

    /// Los instantes en que empieza y acaba todo, contando el agua.
    fn dura(&self) -> [f32; 2] {
        [-self.adelanto() - AVISO, self.vuela() + CALMARSE]
    }

    /// Dónde entra.
    fn entra(&self) -> f32 {
        self.x + self.hacia * self.v[0] * self.vuela()
    }

    /// Entre qué dos x se le ve.
    fn ocupa(&self) -> [f32; 2] {
        let (a, b) = (self.x, self.entra());
        // Sale y entra casi de pie; tendido solo está arriba, en medio.
        let aire = 0.24 * self.largo;
        let medio = (a + b) / 2.0;
        let tendido = 0.52 * self.largo;
        [
            (a.min(b) - aire).min(medio - tendido),
            (a.max(b) + aire).max(medio + tendido),
        ]
    }

    /// Una parábola, con el cuerpo girando casi a ritmo constante: en el aire no hay de qué empujarse.
    fn postura(&self, t: f32) -> Postura {
        let vuela = self.vuela();
        let [vx, vy] = self.v;
        let (x, sube) = if t < 0.0 {
            (vx * t, vy * t)
        } else if t < vuela {
            (vx * t, vy * t - 0.5 * self.gravedad * t * t)
        } else {
            // Dentro, el agua lo frena.
            let hondo = (1.0 - (-2.2 * (t - vuela)).exp()) / 2.2;
            (vx * (vuela + hondo), -vy * hondo)
        };
        let u = (t / vuela).clamp(0.0, 1.0);
        let gira = 0.82 * u + 0.18 * u * u * (3.0 - 2.0 * u);
        // Sin el tope, al final sale un seno negativo de nada, y elevado no es un número.
        let arco = (PI * ((t / vuela + 0.12) / 1.42).clamp(0.0, 1.0))
            .sin()
            .max(0.0);
        // Al salir acaba de dar el golpe; al entrar, la cola llega la última.
        let golpe = t + 0.1;
        let coletazo = -0.055 * (-3.2 * golpe.max(0.0)).exp() * (8.5 * golpe).cos()
            + 0.05 * suave(0.72, 1.0, t / vuela);
        Postura {
            x: self.x + self.hacia * x,
            y: OLAS[self.ola] - sube,
            angulo: vy.atan2(vx) * (1.0 - 2.0 * gira),
            curva: (10.0 + 50.0 * arco.powf(1.2)).to_radians(),
            coletazo,
        }
    }
}

/// Lo que lee el sombreador, fotograma a fotograma.
#[derive(Clone)]
pub(crate) struct Vivo {
    pub cuerpo: Live<[f32; 4]>,
    pub gesto: Live<[f32; 4]>,
    pub salida: Live<[f32; 4]>,
    pub entrada: Live<[f32; 4]>,
}

/// Cuándo sale el siguiente, y el que esté saltando.
pub struct Delfin {
    /// Segundos viendo el agua desde el último.
    visto: f32,
    /// A cuántos sale.
    toca: f32,
    /// Dónde saltó el último, en partes del ancho.
    ultimo: Option<f32>,
    /// Por dónde va el salto: sus segundos y cuánto se ve.
    salto: Option<(Salto, f32, f32)>,
    antes: Option<f64>,
    azar: Azar,
    /// El mar en el que ha saltado el que está en el aire.
    en: Mar,
    pub(crate) vivo: Vivo,
    /// Dónde podría saltar ahora. Sin sitio, no hay agua en calma a la vista.
    pub(crate) sitio: Cell<Option<Sitio>>,
    /// El sombreador está compilado.
    pub(crate) listo: Cell<bool>,
}

impl Default for Delfin {
    fn default() -> Self {
        let nada = || Live::new([0.0; 4]);
        let mut azar = Azar::default();
        Self {
            visto: 0.0,
            toca: azar.entre(ENTRE),
            ultimo: None,
            salto: None,
            antes: None,
            azar,
            en: Mar::Calma,
            vivo: Vivo {
                cuerpo: nada(),
                gesto: nada(),
                salida: nada(),
                entrada: nada(),
            },
            sitio: Cell::new(None),
            listo: Cell::new(false),
        }
    }
}

/// De qué x a qué x hay sitio y, debajo del buscador, desde qué ola y dónde acaba él.
type Zona = ([f32; 2], Option<(usize, f32)>);

/// Números sin orden, para que nadie pueda esperarlo.
#[derive(Default)]
struct Azar {
    semilla: RandomState,
    van: u64,
}

impl Azar {
    fn entre(&mut self, [de, a]: [f32; 2]) -> f32 {
        self.van += 1;
        let parte = (self.semilla.hash_one(self.van) >> 40) as f32 / (1_u64 << 24) as f32;
        de + (a - de) * parte
    }
}

impl Delfin {
    /// El que está saltando.
    pub fn salto(&self) -> Option<&Salto> {
        self.salto.as_ref().map(|(salto, ..)| salto)
    }

    /// Busca un salto que se vea y que no caiga donde el anterior. Si ninguno cae lejos, vale el que más se aparta:
    /// en una ventana estrecha, con el anterior en medio, no hay otra cosa, y no volvería a salir.
    fn elegir(&mut self, sitio: Sitio) -> Option<Salto> {
        const INTENTOS: usize = 64;
        let mut mejor: Option<(f32, Salto)> = None;
        for _ in 0..INTENTOS {
            let Some(salto) = self.probar(sitio) else {
                continue;
            };
            let [a, b] = salto.ocupa();
            if a < 0.0 || b > sitio.ancho {
                continue;
            }
            let centro = (a + b) / 2.0 / sitio.ancho;
            let aparta = self.ultimo.map_or(1.0, |u| (u - centro).abs());
            if aparta >= LEJOS {
                return Some(salto);
            }
            if aparta >= mejor.map_or(APARTE, |(hasta, _)| hasta) {
                mejor = Some((aparta, salto));
            }
        }
        mejor.map(|(_, salto)| salto)
    }

    fn probar(&mut self, sitio: Sitio) -> Option<Salto> {
        let hacia = if self.azar.entre([0.0, 1.0]) < 0.5 {
            -1.0
        } else {
            1.0
        };
        let zonas: Vec<Zona> = match sitio.estorbo {
            None => vec![([0.0, sitio.ancho], None)],
            // A los lados del buscador hay cielo; debajo, solo lo que queda hasta la ola de delante.
            Some([x0, x1, _]) if sitio.baja => {
                vec![([0.0, x0], None), ([x1, sitio.ancho], None)]
            }
            Some([x0, x1, pie]) => vec![
                ([0.0, x0], None),
                ([x1, sitio.ancho], None),
                ([0.0, sitio.ancho], Some((3, pie))),
                ([0.0, sitio.ancho], Some((4, pie))),
            ],
        };
        let cual = self.azar.entre([0.0, zonas.len() as f32]) as usize;
        let ([a, b], techo) = zonas[cual.min(zonas.len() - 1)];
        let hueco = b - a;
        let (ola, largo, alto) = match techo {
            None => {
                // Desde la del fondo, uno grande se saldría de su cielo.
                let (ola, tope) = if sitio.baja {
                    (0, 140.0)
                } else {
                    (1, LARGO[1])
                };
                let largo = tope.min(0.62 * hueco);
                (ola, largo, 0.84 * largo)
            }
            Some((ola, pie)) => {
                let alto = (OLAS[ola] - pie - LOMO).min(78.0);
                (ola, 1.55 * alto + 24.0, alto)
            }
        };
        if largo < LARGO[0] {
            return None;
        }
        // Todo lo que avance sin salirse de su hueco, con un ángulo de delfín.
        let avanza = (1.25 * largo).min(hueco - 0.52 * largo);
        let sobra = hueco - avanza - 0.48 * largo;
        let desde = a + 0.24 * largo + self.azar.entre([0.0, sobra.max(0.0)]);
        let x = if hacia > 0.0 { desde } else { desde + avanza };
        Some(Salto::nuevo(x, hacia, ola, largo, alto, avanza))
    }

    fn empezar(&mut self, salto: Salto, sitio: Sitio) {
        let [a, b] = salto.ocupa();
        self.ultimo = Some((a + b) / 2.0 / sitio.ancho);
        self.visto = 0.0;
        self.toca = self.azar.entre(ENTRE);
        self.salto = Some((salto, salto.dura()[0], 1.0));
        self.poner();
    }

    fn poner(&self) {
        let Some((salto, t, fuerza)) = &self.salto else {
            return;
        };
        let p = salto.postura(*t);
        let v = &self.vivo;
        v.cuerpo.set([p.x, p.y, p.angulo, p.curva]);
        v.gesto
            .set([p.coletazo, salto.hacia, *fuerza, salto.gravedad]);
        let (adelanto, vx) = (salto.adelanto(), salto.hacia * salto.v[0]);
        v.salida.set([salto.x, t + adelanto - 0.04, 0.8, 0.55 * vx]);
        v.entrada.set([
            salto.entra(),
            t - salto.vuela() + adelanto - 0.05,
            1.0,
            0.2 * vx,
        ]);
    }

    /// Avanza `dt` el que esté en el aire. Si ya no está el mar en calma o no se mira, se aparta. Devuelve si sigue.
    fn volar(&mut self, dt: f32, en_calma: bool) -> bool {
        let Some((salto, t, fuerza)) = &mut self.salto else {
            return false;
        };
        *t += dt;
        if !en_calma {
            *fuerza -= dt / APARTARSE;
        }
        if *fuerza <= 0.0 || *t >= salto.dura()[1] {
            self.salto = None;
            return false;
        }
        self.poner();
        true
    }
}

/// Lo que hay que hacer después de una vuelta.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Vuelta {
    /// Hay que volver a montar la pantalla: ha salido o se ha ido.
    pub cambia: bool,
    /// Está en el aire: hace falta otro fotograma.
    pub sigue: bool,
}

/// Avanza hasta `ahora`. `mar` es el que se ve, si se ve alguno.
pub(crate) fn latir(s: &mut State, ahora: f64, mar: Option<Mar>) -> Vuelta {
    let quieto = s.oceano.quieto.get() || s.tranquilo;
    let volaba = s.delfin.salto.is_some();
    if quieto || mar.is_none() {
        s.delfin.antes = None;
        s.delfin.salto = None;
        return Vuelta {
            cambia: volaba,
            sigue: false,
        };
    }
    let dt = s
        .delfin
        .antes
        .replace(ahora)
        .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
    let puesta = s.oceano.puesta.get();
    let delante = s.oceano.en_foco.get() && s.dialogo.is_none() && !crate::vista::tapada(s);
    if volaba {
        // Con otra app o un cuadro delante, se aparta igual que si cambia el mar.
        let en_calma = delante && mar == Some(puesta) && puesta == s.delfin.en;
        let sigue = s.delfin.volar(dt, en_calma);
        return Vuelta {
            cambia: !sigue,
            sigue,
        };
    }
    if mar != Some(puesta) || s.delfin.sitio.get().is_none() || !delante {
        return Vuelta::default();
    }
    s.delfin.visto += dt;
    if s.delfin.visto < s.delfin.toca || s.momentos.escribe(ahora, SIN_ESCRIBIR) {
        return Vuelta::default();
    }
    if crate::bandeja::vivo::ahorra_energia() || !lanzar(s) {
        s.delfin.visto = s.delfin.toca - OTRO_RATO;
        return Vuelta::default();
    }
    Vuelta {
        cambia: true,
        sigue: true,
    }
}

/// Que salte ahora, si hay agua donde hacerlo. Devuelve si ha salido.
pub(crate) fn lanzar(s: &mut State) -> bool {
    let Some(sitio) = s.delfin.sitio.get().filter(|_| s.delfin.listo.get()) else {
        return false;
    };
    let Some(salto) = s.delfin.elegir(sitio) else {
        return false;
    };
    s.delfin.en = s.oceano.puesta.get();
    s.delfin.empezar(salto, sitio);
    true
}

#[cfg(test)]
impl Delfin {
    /// Uno elegido a mano, para mirarlo: el hueco, hacia dónde y desde qué ola. Con `fuerza` cero no se le ve.
    pub(crate) fn a_mano(&mut self, salto: Salto, en: Mar, fuerza: f32) {
        self.en = en;
        self.salto = Some((salto, salto.dura()[0], fuerza));
        self.poner();
    }
}

#[cfg(test)]
impl Salto {
    pub(crate) fn de_prueba(x: f32, hacia: f32, ola: usize, largo: f32, alto: f32) -> Self {
        Self::nuevo(x, hacia, ola, largo, alto, 1.1 * largo)
    }

    pub(crate) fn cuadros(&self, por_segundo: f32) -> (f32, usize) {
        let [de, a] = self.dura();
        (self.entra(), ((a - de) * por_segundo) as usize)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const ANCHA: Sitio = Sitio {
        ancho: 1270.0,
        baja: false,
        estorbo: Some([226.0, 1045.0, 60.0]),
    };
    const ESTRECHA: Sitio = Sitio {
        ancho: 390.0,
        baja: false,
        estorbo: Some([16.0, 374.0, 100.0]),
    };
    const SOLA: Sitio = Sitio {
        ancho: 700.0,
        baja: false,
        estorbo: None,
    };

    /// La portada con algo que continuar.
    const CON_TIRA: Sitio = Sitio {
        ancho: 1270.0,
        baja: true,
        estorbo: Some([226.0, 1045.0, -250.0]),
    };

    fn con_agua() -> State {
        let s = State::default();
        s.oceano.puesta.set(Mar::Calma);
        s.delfin.sitio.set(Some(ANCHA));
        s.delfin.listo.set(true);
        s
    }

    /// Mira el agua `segundos`. Devuelve en cuáles ha salido uno.
    fn mirar(s: &mut State, t: &mut f64, segundos: f64) -> Vec<f64> {
        let fin = *t + segundos;
        let mut salidas = Vec::new();
        while *t < fin {
            *t += 1.0 / 30.0;
            let v = latir(s, *t, Some(Mar::Calma));
            if v.cambia && v.sigue {
                salidas.push(*t);
            }
        }
        salidas
    }

    #[test]
    fn sale_entre_los_cuatro_y_los_diez_minutos_y_nunca_al_abrir() {
        let (mut s, mut t) = (con_agua(), 0.0);
        let salidas = mirar(&mut s, &mut t, 3600.0);
        assert!((5..=15).contains(&salidas.len()), "{salidas:?}");
        let mut antes = 0.0;
        for sale in salidas {
            let espera = sale - antes;
            assert!((239.0..=610.0).contains(&espera), "{espera}");
            antes = sale;
        }
    }

    #[test]
    fn nunca_dos_seguidos_en_el_mismo_sitio_ni_fuera_del_agua() {
        for sitio in [ANCHA, ESTRECHA, SOLA, CON_TIRA] {
            let mut d = Delfin::default();
            let mut antes: Option<f32> = None;
            let mut han_salido = 0;
            for _ in 0..200 {
                let Some(salto) = d.elegir(sitio) else {
                    continue;
                };
                d.empezar(salto, sitio);
                let [a, b] = salto.ocupa();
                assert!(a >= 0.0 && b <= sitio.ancho, "{salto:?} en {sitio:?}");
                let centro = (a + b) / 2.0 / sitio.ancho;
                if let Some(antes) = antes {
                    assert!((centro - antes).abs() >= APARTE, "{centro} tras {antes}");
                }
                antes = Some(centro);
                han_salido += 1;
            }
            assert!(han_salido > 195, "{han_salido} en {sitio:?}");
        }
    }

    #[test]
    fn el_salto_es_una_parabola_y_entra_de_cabeza() {
        for sitio in [ANCHA, ESTRECHA, SOLA, CON_TIRA] {
            let mut d = Delfin::default();
            let salto = d.elegir(sitio).expect("cabe");
            let vuela = salto.vuela();
            assert!((0.95..1.5).contains(&vuela), "{vuela}");
            let (sale, arriba, entra) = (
                salto.postura(0.0),
                salto.postura(vuela / 2.0),
                salto.postura(vuela),
            );
            assert!(
                (sale.y - entra.y).abs() < 0.5,
                "sale y entra a la misma altura"
            );
            assert!(arriba.y < sale.y - 45.0);
            assert!(sale.angulo > 0.8, "sale empinado: {}", sale.angulo);
            assert!(arriba.angulo.abs() < 0.1, "arriba va tendido");
            assert!(entra.angulo < -0.8 && entra.angulo > -PI / 2.0);
            assert!(arriba.curva > sale.curva, "se arquea arriba");
            assert!(entra.coletazo > arriba.coletazo, "la cola llega la última");
            assert_eq!((entra.x - sale.x).signum(), salto.hacia);
            // Al acabar está entero debajo del agua, cola incluida.
            let [empieza, acaba] = salto.dura();
            for i in 0..=400 {
                let t = empieza + (acaba - empieza) * i as f32 / 400.0;
                let p = salto.postura(t);
                let cifras = [p.x, p.y, p.angulo, p.curva, p.coletazo];
                assert!(cifras.iter().all(|c| c.is_finite()), "{t}: {p:?}");
            }
            let cola = |p: Postura| p.y - 0.7 * salto.largo;
            assert!(cola(salto.postura(vuela + 0.45)) > sale.y - 30.0);
            // Lo que se le ve, del morro a la cola.
            let visible = vuela + 2.0 * salto.adelanto();
            assert!((1.1..2.0).contains(&visible), "{visible}");
        }
    }

    #[test]
    fn debajo_del_buscador_salta_sin_taparse() {
        let mut d = Delfin::default();
        for _ in 0..100 {
            let Some(salto) = d.elegir(ANCHA) else {
                continue;
            };
            let [a, b] = salto.ocupa();
            let [x0, x1, pie] = ANCHA.estorbo.expect("lo hay");
            if b > x0 && a < x1 {
                let arriba = salto.postura(salto.vuela() / 2.0).y;
                assert!(arriba - 0.12 * salto.largo > pie, "{salto:?}");
            }
        }
        let sin_sitio = Sitio {
            ancho: 390.0,
            baja: false,
            estorbo: Some([16.0, 374.0, 150.0]),
        };
        assert_eq!(d.elegir(sin_sitio), None, "si no se le va a ver, no sale");
        // Con la tira de «Continuar viendo», solo a los lados y sin salirse de su cielo.
        for _ in 0..100 {
            let Some(salto) = d.elegir(CON_TIRA) else {
                continue;
            };
            let [a, b] = salto.ocupa();
            assert!(b <= 226.0 || a >= 1045.0, "{salto:?}");
            assert!(salto.postura(salto.vuela() / 2.0).y - 0.24 * salto.largo > -112.0);
        }
    }

    #[test]
    fn no_sale_escribiendo_sin_foco_con_calma_ni_con_algo_delante() {
        type Estorbo = fn(&mut State);
        let estorbos: [(&str, Estorbo); 6] = [
            ("sin foco", |s| s.oceano.en_foco.set(false)),
            ("quieto", |s| s.oceano.quieto.set(true)),
            ("tranquilo", |s| s.tranquilo = true),
            ("otro mar", |s| s.oceano.puesta.set(Mar::Orilla)),
            ("sin sitio", |s| s.delfin.sitio.set(None)),
            ("diálogo", |s| {
                s.abrir(crate::state::Dialogo::Puertos { comprobado: false });
            }),
        ];
        for (nombre, estorbar) in estorbos {
            let (mut s, mut t) = (con_agua(), 0.0);
            estorbar(&mut s);
            assert!(mirar(&mut s, &mut t, 700.0).is_empty(), "{nombre}");
        }
        let (mut s, mut t) = (con_agua(), 0.0);
        s.delfin.visto = s.delfin.toca;
        for _ in 0..200 {
            s.momentos.teclear();
            s.momentos.apuntar_tecla(t);
            assert!(mirar(&mut s, &mut t, 0.5).is_empty(), "escribiendo");
        }
        assert_eq!(mirar(&mut s, &mut t, 10.0).len(), 1, "al dejar de escribir");
    }

    #[test]
    fn si_el_mar_cambia_o_no_se_mira_se_aparta_y_si_se_tapa_desaparece() {
        type Motivo = fn(&mut State);
        let motivos: [(&str, Motivo); 3] = [
            ("otro mar", |s| s.oceano.puesta.set(Mar::Oleaje)),
            ("sin foco", |s| s.oceano.en_foco.set(false)),
            ("diálogo", |s| {
                s.abrir(crate::state::Dialogo::Puertos { comprobado: false });
            }),
        ];
        for (nombre, apartar) in motivos {
            let (mut s, mut t) = (con_agua(), 0.0);
            assert!(lanzar(&mut s));
            mirar(&mut s, &mut t, 0.5);
            apartar(&mut s);
            mirar(&mut s, &mut t, 0.1);
            assert!(s.delfin.salto.is_some(), "se va, no se corta: {nombre}");
            mirar(&mut s, &mut t, 0.2);
            assert!(s.delfin.salto.is_none(), "{nombre}");
        }

        let (mut s, mut t) = (con_agua(), 0.0);
        mirar(&mut s, &mut t, 0.1);
        assert!(lanzar(&mut s));
        let v = latir(&mut s, t + 0.1, None);
        assert!(v.cambia && !v.sigue && s.delfin.salto.is_none());
    }
}
