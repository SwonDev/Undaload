//! Portadas propias: la escena que dice el título de una obra, o su imagen de verdad pasada a puntos, que asoma
//! del agua con las tintas del tema.
//!
//! La escena la compone `undaload-estampas` y la guarda [`crate::estampas`]; aquí solo se le da el acabado.
//! Quietas no piden ni un fotograma; al llegar, y al pasar el puntero, una ola las recorre una vez.

use std::sync::LazyLock;

use crate::idioma::text;
use rune::{Color, El, Live, Pixels, ShaderSpec, SurfaceFit, TextStyle, Tx};
use rune::{col, el, row};
use undaload_estampas::acabado::{Aspecto, acabar};
pub(crate) use undaload_estampas::semilla;
use undaload_estampas::{Clase, Obra, Tinta, ano, familia};

use super::Lienzo;
use super::tinta::{Ajustes, con_tinta};
use crate::estampas::{Estampa, Foto};
use crate::state::State;
use crate::transparencia::en_srgb;

pub(crate) static PORTADA: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("portadas.wgsl")));

/// Los lados que deja una imagen en un hueco de otra forma.
pub(crate) static LADOS: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("lados.wgsl")));

/// El fondo de una imagen que no llena su hueco: puntos con sus propios colores, que siguen donde ella acaba. Quieto.
pub(crate) fn lados(l: &Lienzo, orillas: &Pixels, alto: f32, radio: f32) -> El {
    let lado = lado_de_un_punto(alto);
    let oscuro = if l.tk.dark { 1.0 } else { 0.0 };
    el().key("lados")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .radius(radio)
        .clip_rounded(radio)
        .fill(l.tk.bg[1])
        .a11y_hidden()
        .inert()
        .child(con_tinta(
            el().absolute(0.0, 0.0).w_full().h_full(),
            &LADOS,
            Ajustes::new().f32(lado).f32(oscuro),
            Some(orillas),
        ))
}

/// En medios puntos: en Retina, píxeles enteros. Una miniatura lleva puntos más finos.
fn lado_de_un_punto(alto: f32) -> f32 {
    ((alto / 20.0).round() / 2.0).clamp(1.5, 4.0)
}

/// Las tres de «Continuar viendo», que va en la portada de Buscar: ahí no se cambia ni un punto.
static DE_CONTINUAR: LazyLock<[Pixels; 3]> = LazyLock::new(|| {
    let lamina = rune::image::png_rgba8(include_bytes!("../../../../assets/continuar.png"))
        .expect("la lámina es un PNG");
    let (ancho, alto) = lamina.dimensions();
    let una = ancho / 3;
    let todas = lamina.into_raw();
    [0, 1, 2].map(|k| {
        let fila = |y: u32| {
            let de = ((y * ancho + k * una) * 4) as usize;
            &todas[de..de + una as usize * 4]
        };
        Pixels::from_rgba(una, alto, (0..alto).flat_map(fila).copied().collect())
    })
});

static DE_BOTON: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("boton.wgsl")));

/// Lo que miden los botones de una portada, y los puntos que tienen de lado a lado: cada uno, cinco píxeles en Retina.
pub(crate) const BOTON: f32 = 37.5;
const PUNTOS: f32 = 15.0;

/// Lo que dice un botón de una portada.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Signo {
    Ver,
    Corazon,
    CorazonLleno,
}

/// El dibujo de un botón que sale al señalar una portada, con las tintas de ella. Al señalarlo se llena de agua.
pub(crate) fn boton(l: &Lienzo, obra: &Obra<'_>, signo: Signo) -> El {
    let suyo = camino(obra, Tinta::Cualquiera);
    let capa = |clave: &'static str, lleno: f32, de: f32, a: f32| {
        let ajustes =
            Ajustes::new().vec4([PUNTOS, lleno, signo as u8 as f32, f32::from(!l.tk.dark)]);
        let ajustes =
            l.tk.marea
                .iter()
                .fold(ajustes, |a, tinta: &Color| a.color(*tinta))
                .vec2(suyo);
        let toda = || el().absolute(0.0, 0.0).w_full().h_full();
        toda()
            .group_opacity(de, a)
            .child(con_tinta(toda().key(clave), &DE_BOTON, ajustes, None))
    };
    el().absolute(0.0, 0.0)
        .w(BOTON)
        .h(BOTON)
        .radius(BOTON / 2.0)
        .inert()
        // Tapa la portada: entre los puntos del botón no asoman los de ella.
        .fill(if l.tk.dark {
            Color::srgb_u8(14, 17, 24).alpha(0.92)
        } else {
            Color::srgb_u8(250, 252, 253).alpha(0.94)
        })
        .child(capa("quieto", 0.0, 1.0, 0.0))
        .child(capa("lleno", 1.0, 0.0, 1.0))
}

/// Segundos que tarda la ola en recorrer una portada.
const PASO: f32 = 1.3;

/// La ola que recorre la portada que se señala. Solo hay una.
pub struct Recorrido {
    cual: Option<u64>,
    /// De 0 a 1; en 1 ya ha pasado.
    avance: Live<f32>,
    antes: Option<f64>,
}

impl Default for Recorrido {
    fn default() -> Self {
        Self {
            cual: None,
            avance: Live::new(1.0),
            antes: None,
        }
    }
}

impl Recorrido {
    pub(crate) fn empezar(&mut self, cual: u64) {
        self.cual = Some(cual);
        self.antes = None;
        self.avance.set(0.0);
    }

    /// ¿Es esa la que se recorre?
    pub(crate) fn va_por(&self, cual: u64) -> bool {
        self.cual == Some(cual)
    }

    pub(crate) fn avance(&self) -> &Live<f32> {
        &self.avance
    }

    /// Avanza hasta `ahora`; con `calma` no llega a salir. Devuelve si hace falta otro fotograma.
    #[must_use]
    pub fn avanzar(&mut self, ahora: f64, visible: bool, calma: bool) -> bool {
        if self.avance.get() >= 1.0 {
            return false;
        }
        if calma || !visible {
            self.avance.set(1.0);
            return false;
        }
        let dt = self
            .antes
            .replace(ahora)
            .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
        self.avance.set((self.avance.get() + dt / PASO).min(1.0));
        true
    }
}

/// De qué va una portada.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tema<'a> {
    pub obra: Obra<'a>,
    /// Su imagen de verdad, si la tiene.
    pub foto: Foto<'a>,
    /// Lo que distingue a esta de las demás que se ven: por ella va la ola, aunque haya dos de la misma obra.
    pub de: &'a str,
    /// Qué par de tintas lleva; las de una misma familia, el mismo. Sin decirlo, según la obra.
    pub familia: Option<usize>,
    /// Dos datos en las esquinas de arriba; el que esté vacío no se pone.
    pub arriba: Option<[&'a str; 2]>,
    /// El nombre, abajo: solo donde no esté ya escrito al lado.
    pub titulo: Option<&'a str>,
    /// Lo que lleva bajado, de 0 a 1: el resto apenas se adivina.
    pub lleno: f32,
    /// El radio de lo que lleva siempre encima, en medio; cero, nada. El dibujo se aparta si así no tapa a quien sale.
    pub tapada: f32,
}

impl<'a> Tema<'a> {
    /// La de una obra, sin nada escrito encima.
    pub(crate) fn de(obra: Obra<'a>, de: &'a str) -> Self {
        Self {
            obra,
            foto: Foto::No,
            de,
            familia: None,
            arriba: None,
            titulo: None,
            lleno: 1.0,
            tapada: 0.0,
        }
    }
}

/// La portada. Con título, los puntos se apagan abajo para que se lea encima.
pub(crate) fn portada(s: &State, l: &Lienzo, tema: Tema<'_>, medidas: [f32; 2], radio: f32) -> El {
    let estampa = s.estampas.de(&tema.obra, tema.foto, medidas[1]);
    let camino = match tema.familia {
        Some(familia) => CAMINOS[familia % CAMINOS.len()],
        None => camino(&tema.obra, estampa.tinta),
    };
    let suya = semilla_de(&tema.obra);
    dibujo(s, l, &tema, (&estampa, camino, suya), medidas, radio)
}

/// Una portada para dibujarla fuera de la ventana, sin nada escrito encima.
#[derive(Debug)]
pub struct Suelta {
    puntos: Pixels,
    ocupa: f32,
    camino: [f32; 2],
    semilla: u64,
}

/// La misma que se ve en la app a ese alto. Nada si aún se está componiendo.
pub(crate) fn suelta(s: &State, obra: &Obra<'_>, foto: Foto<'_>, alto: f32) -> Option<Suelta> {
    let estampa = s.estampas.hecha(obra, foto, alto)?;
    Some(Suelta {
        ocupa: estampa.ocupa,
        camino: camino(obra, estampa.tinta),
        semilla: semilla_de(obra),
        puntos: estampa.puntos,
    })
}

impl Suelta {
    /// En RGB, a tantos píxeles por punto y con los colores de ese tema. Tarda unos milisegundos.
    pub(crate) fn acabar(
        &self,
        paleta: &crate::temas::Paleta,
        oscuro: bool,
        medidas: [f32; 2],
        escala: f32,
    ) -> Option<(u32, u32, Vec<u8>)> {
        let (ancho, alto, rgba) = self.puntos.to_rgba()?;
        let mapa = undaload_estampas::Mapa::de_rgba(ancho, alto, &rgba, self.ocupa)?;
        let aspecto = Aspecto {
            medidas,
            oscuro,
            con_titulo: false,
            tintas: paleta.ola.map(en_srgb),
            fondo: en_srgb(paleta.fondos[1]),
            camino: self.camino,
        };
        Some(acabar(&mapa, self.semilla, &aspecto, escala))
    }
}

/// La de una obra y su temporada.
fn semilla_de(obra: &Obra<'_>) -> u64 {
    let (suya, variacion) = familia(obra);
    suya.wrapping_add(u64::from(variacion) * 7919)
}

/// De «Continuar viendo», sin imagen.
#[derive(Clone, Copy, Debug)]
pub(crate) enum DeContinuar {
    Pelicula,
    Serie,
    Musica,
}

/// La de «Continuar viendo» sin imagen, tal como era.
pub(crate) fn de_continuar(
    s: &State,
    l: &Lienzo,
    que: DeContinuar,
    obra: &str,
    medidas: [f32; 2],
    radio: f32,
) -> El {
    let suya = semilla(obra);
    let estampa = Estampa::fija(&DE_CONTINUAR[que as usize]);
    let tema = Tema::de(
        crate::estampas::obra(undaload_sources::Category::Otros, ""),
        obra,
    );
    let camino = CAMINOS[(suya >> 7) as usize % CAMINOS.len()];
    dibujo(s, l, &tema, (&estampa, camino, suya), medidas, radio)
}

/// La misma sin ola que la recorra ni nada escrito, para el navegador, que no tiene el estado de la app.
pub(crate) fn quieta(
    l: &Lienzo,
    obra: Obra<'_>,
    estampa: &Estampa,
    medidas: [f32; 2],
    radio: f32,
) -> El {
    let como = (estampa, camino(&obra, estampa.tinta), semilla_de(&obra));
    puesta(l, &Tema::de(obra, ""), como, None, medidas, radio)
}

fn dibujo(
    s: &State,
    l: &Lienzo,
    tema: &Tema<'_>,
    como: (&Estampa, [f32; 2], u64),
    medidas: [f32; 2],
    radio: f32,
) -> El {
    let semilla = semilla(tema.de);
    let ola = s.portadas.va_por(semilla).then_some(&s.portadas.avance);
    puesta(l, tema, como, ola, medidas, radio).on_hover_change(
        move |s: &mut State, dentro: bool, _: &mut Tx| {
            if dentro {
                s.portadas.empezar(semilla);
            }
        },
    )
}

/// El dibujo y lo que lleva encima. Con `ola`, la recorre una.
fn puesta(
    l: &Lienzo,
    tema: &Tema<'_>,
    (estampa, [de, a], suya): (&Estampa, [f32; 2], u64),
    ola: Option<&Live<f32>>,
    [ancho, alto]: [f32; 2],
    radio: f32,
) -> El {
    let lado = lado_de_un_punto(alto);
    let (avance, llega) = match (ola, &estampa.llega) {
        (Some(ola), _) => (Some(ola), 0.0),
        (None, Some(llega)) => (Some(llega), 1.0),
        (None, None) => (None, 0.0),
    };
    let corre = match &estampa.figura {
        Some(figura) if tema.tapada > 0.0 => figura.corrida(suya, [ancho, alto], tema.tapada),
        _ => 0.0,
    };
    // Los de un dibujo: el que se ve o, mientras llega, el que la ola se lleva.
    let ajustes = |ocupa: f32, como: f32| {
        let suyos = Ajustes::new()
            .f32(lado)
            .f32(ocupa)
            .f32((suya % 9973) as f32 / 9973.0);
        let suyos = match avance {
            Some(avance) => suyos.live_f32(avance),
            None => suyos.f32(1.0),
        };
        l.tk.marea
            .iter()
            .fold(suyos, |a, tinta: &Color| a.color(*tinta))
            .vec4([
                de,
                a,
                if tema.titulo.is_some() { 0.74 } else { 0.0 },
                // Sobre claro, lo vivo es la tinta entera, no el blanco.
                if l.tk.dark { 0.34 } else { 0.0 },
            ])
            .vec4([como, tema.lleno.clamp(0.0, 1.0), corre, 0.0])
    };
    let agua = if l.tk.dark { 0.20 } else { 0.13 };
    let fondo = |sitio: f32| l.tk.marea[sitio as usize].alpha(agua);
    el().key("portada-propia")
        .hover_group()
        .w(ancho)
        .h(alto)
        .radius(radio)
        .clip_rounded(radio)
        // Opaca: lo que hay detrás de la ventana no se cuela entre los puntos.
        .fill(l.tk.bg[1])
        .a11y_hidden()
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .linear_gradient(2.6, [(0.0, fondo(de)), (1.0, fondo(a))]),
        )
        .child(con_tinta(
            el().key("puntos").absolute(0.0, 0.0).w_full().h_full(),
            &PORTADA,
            ajustes(estampa.ocupa, llega),
            Some(&estampa.puntos),
        ))
        .children(
            estampa
                .antes
                .as_ref()
                .filter(|_| llega > 0.5)
                .map(|(puntos, ocupa)| {
                    con_tinta(
                        el().key("antes").absolute(0.0, 0.0).w_full().h_full(),
                        &PORTADA,
                        ajustes(*ocupa, 2.0),
                        Some(puntos),
                    )
                }),
        )
        .children(match tema.foto {
            // Al señalarla se ve la de verdad.
            Foto::Lista(suya, _) => Some(
                el().key("de-verdad")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .inert()
                    .group_opacity(0.0, 1.0)
                    .pixels_fit(suya.pixels(), SurfaceFit::Fill),
            ),
            _ => None,
        })
        .children(
            (tema.arriba.is_some() || tema.titulo.is_some()).then(|| rotulos(l, *tema, ancho)),
        )
}

/// Con qué tintas va una obra: las del color que nombra o, si no, las suyas. Las de su familia, vecinas.
fn camino(obra: &Obra<'_>, tinta: Tinta) -> [f32; 2] {
    match tinta {
        Tinta::Rojo => [0.0, 1.0],
        Tinta::Violeta => [1.0, 2.0],
        Tinta::Azul => [2.0, 1.0],
        Tinta::Verde => [3.0, 2.0],
        Tinta::Cualquiera => {
            let (suya, variacion) = familia(obra);
            // Dos que se llaman igual y son de años distintos: el mismo dibujo con otras tintas.
            let ano = match obra.clase {
                Clase::Adultos => 0,
                _ => ano(obra.titulo).map_or(0, |a| usize::from(a) * 7 % 11 + 1),
            };
            // Las temporadas avanzan por la marea, cada una un paso.
            CAMINOS[((suya >> 7) as usize + ano) % CAMINOS.len()]
                .map(|t| (t + f32::from(variacion)) % 4.0)
        }
    }
}

/// Lo que va escrito encima.
fn rotulos(l: &Lienzo, tema: Tema<'_>, ancho: f32) -> El {
    let menor = |que: &str| {
        text(que.to_owned())
            .font(l.k.ty.text_small_medium)
            .color(l.tk.tinta[0])
            .truncate()
    };
    // Detrás de cada letra, un poco del fondo: los puntos no se meten entre ellas.
    let placa = |que: El| {
        row()
            .px(7.0)
            .py(2.0)
            .min_w(0.0)
            .radius(l.tk.r_chip)
            .fill(l.tk.bg[1].alpha(0.66))
            .child(que)
    };
    let cuerpo = if ancho < 200.0 { 15.0 } else { 19.0 };
    col()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .inert()
        .padding(8.0)
        .justify_between()
        .child(
            row().w_full().gap(10.0).justify_between().children(
                tema.arriba
                    .iter()
                    .flatten()
                    .filter(|que| !que.is_empty())
                    .enumerate()
                    // Si no caben los dos, se corta el primero: el año se lee siempre.
                    .map(|(i, que)| match i {
                        0 => placa(menor(que).min_w(0.0).shrink()).shrink(),
                        _ => placa(menor(que)),
                    }),
            ),
        )
        .children(tema.titulo.map(|t| {
            col().w_full().px(6.0).pb(3.0).child(
                text(t.to_owned())
                    .w_full()
                    .font(TextStyle::new(cuerpo, 650.0))
                    .color(l.tk.tinta[0])
                    // Un nombre sin espacios se parte donde haga falta: si no, se saldría.
                    .wrap_anywhere()
                    .max_lines(2)
                    .help_when_truncated(t.to_owned()),
            )
        }))
}

/// De qué tinta a qué tinta va cada familia, por el orden de la marea.
const CAMINOS: [[f32; 2]; 12] = [
    [2.0, 3.0],
    [0.0, 1.0],
    [1.0, 2.0],
    [0.0, 2.0],
    [3.0, 1.0],
    [1.0, 0.0],
    [2.0, 0.0],
    [3.0, 2.0],
    [1.0, 3.0],
    [2.0, 1.0],
    [0.0, 3.0],
    [3.0, 0.0],
];

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_sources::Category;

    #[test]
    fn dos_que_se_llaman_igual_se_distinguen_por_las_tintas() {
        let de = |c, titulo| camino(&crate::estampas::obra(c, titulo), Tinta::Cualquiera);
        let pelicula = |titulo| de(Category::Movies, titulo);
        assert_ne!(pelicula("Nosferatu (1922)"), pelicula("Nosferatu (2024)"));
        assert_eq!(pelicula("Nosferatu (1922)"), pelicula("Nosferatu 1922"));
        // De lo de adultos que no se lee, ni el año.
        let adultos = |titulo| de(Category::Adult, titulo);
        assert_eq!(adultos("Una (1999)"), adultos("Otra (2020)"));
    }

    #[test]
    fn la_ola_pasa_una_vez_y_con_calma_no_sale() {
        let (mut r, mut t) = (Recorrido::default(), 0.0);
        assert!(!r.avanzar(t, true, false), "sin señalar nada, quietas");
        let mut pasar = |r: &mut Recorrido, veces: u32, calma: bool| {
            let mut sigue = false;
            for _ in 0..veces {
                t += 1.0 / 60.0;
                sigue = r.avanzar(t, true, calma);
            }
            sigue
        };
        r.empezar(7);
        assert!(pasar(&mut r, 60, false));
        assert!(!pasar(&mut r, 40, false), "ha pasado y no vuelve");
        r.empezar(7);
        assert!(!pasar(&mut r, 1, true));
        assert_eq!(r.avance.get(), 1.0);
    }

    /// Una descarga con más hecho enseña más de su dibujo, de abajo arriba.
    #[test]
    fn la_miniatura_se_llena_hasta_donde_va_la_descarga() {
        use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
        let ajustes = HeadlessStepperConfig::default()
            .size(1120.0, 740.0)
            .scale(1.0)
            .scene("descargas")
            .gpu_timestamps(false);
        let mut visor = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
        let mut luz = |progreso: f64| {
            visor.update(|s, _| {
                s.tema = crate::theme::Tema::Oscuro;
                for t in &mut s.transferencias {
                    t.progreso = progreso;
                    t.comprobando = false;
                    t.estado = undaload_engines::EstadoDescarga::Descargando;
                }
            });
            // El sombreador se compila aparte la primera vez.
            for _ in 0..200 {
                visor.step_frames(1).expect("fotograma");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let huecos: Vec<_> = visor
                .runtime()
                .elements()
                .into_iter()
                .filter(|e| e.key.as_deref() == Some("portada-propia"))
                // Las que se ven enteras: una lista larga sigue por debajo de la ventana.
                .filter(|e| e.rect[1] > 0.0 && e.rect[1] + e.rect[3] < 700.0)
                .map(|e| e.rect.map(|v| v as usize))
                .collect();
            let (f, _) = visor.step_and_read_rgba().expect("fotograma");
            let suma = |filas: std::ops::Range<usize>, x: usize, ancho: usize| -> u64 {
                filas
                    .flat_map(|y| (x..x + ancho).map(move |x| (y * f.width as usize + x) * 4))
                    .flat_map(|i| &f.bytes[i..i + 3])
                    .map(|v| u64::from(*v))
                    .sum()
            };
            assert!(!huecos.is_empty(), "cada fila lleva su miniatura");
            huecos
                .iter()
                .fold([0; 2], |[arriba, abajo], &[x, y, ancho, alto]| {
                    let medio = y + alto / 2;
                    [
                        arriba + suma(y..medio, x, ancho),
                        abajo + suma(medio..y + alto, x, ancho),
                    ]
                })
        };
        let [nada, media, toda] = [0.0, 50.0, 100.0].map(&mut luz);
        assert!(
            media[1] * 100 > nada[1] * 105,
            "lo de abajo se enciende antes: {nada:?} {media:?}"
        );
        assert!(
            toda[0] * 100 > media[0] * 105,
            "y lo de arriba al final: {media:?} {toda:?}"
        );
    }
}
