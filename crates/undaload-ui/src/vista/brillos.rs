//! Respuestas de luz: el haz que recorre el buscador y la onda que nace donde se pulsa. No son
//! adorno suelto. El haz dice «aquí se escribe» y se aviva al teclear y al buscar; la onda
//! confirma que algo ha empezado y sale del punto exacto en que se pidió.

use std::cell::Cell;
use std::sync::LazyLock;

use rune::{El, ElementShader, Live, ShaderSpec, ShaderUniforms, el};

use super::Lienzo;
use super::tinta::{Ajustes, con_tinta};

/// Los sombreadores de los brillos.
pub(crate) fn sombreadores() -> [&'static ShaderSpec; 2] {
    [&HAZ, &ONDA]
}

static HAZ: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(include_str!("haz.wgsl")));
static ONDA: LazyLock<ShaderSpec> = LazyLock::new(|| ShaderSpec::new(include_str!("onda.wgsl")));

/// Lado de los puntos, más finos que los del mar: están cerca del texto.
const PUNTO: f32 = 3.0;
/// Puntos ligeramente más finos en la barra para que quepan varias hileras alrededor de la pastilla.
const PUNTO_BARRA: f32 = 2.6;
/// Cuánto sobresale la luz del borde en la portada.
const MARGEN: f32 = 16.0;
/// Cuánto sobresale la luz del borde en la barra superior: con la pastilla de 36 puntos, a 3 del canto
/// de la ventana.
const MARGEN_BARRA: f32 = 7.0;
/// Segundos que tarda la onda en cruzar la ventana.
const DURACION: f32 = 0.95;
/// Segundos que dura una gota.
const DURACION_GOTA: f32 = 0.5;

/// Una onda en curso. La gota es la misma agua en pequeño: se queda alrededor de lo que se tocó.
struct Ola {
    origen: [f32; 2],
    avance: f32,
    gota: bool,
}

/// Estado de los brillos.
pub struct Brillos {
    haz: Live<[f32; 4]>,
    onda: Live<[f32; 4]>,
    posicion: f32,
    energia: f32,
    doble: f32,
    /// El buscador está ahora en la barra superior (reposo más tranquilo).
    pub en_barra: Cell<bool>,
    /// El campo del buscador tiene el foco del teclado o del ratón.
    enfocado: Cell<bool>,
    /// Origen y avance de la onda en curso.
    ola: Option<Ola>,
    /// Su capa está en la ventana. Es tan grande como ella y se pinta en cada fotograma, así que solo se pone
    /// mientras hay onda.
    puesta: bool,
    antes: Option<f64>,
    /// Último punto en que estuvo el puntero, en la ventana.
    puntero: Option<[f32; 2]>,
    /// Dónde se pulsó con el ratón, si lo último que se tocó no fue una tecla.
    pulsado: Option<[f32; 2]>,
}

impl Default for Brillos {
    fn default() -> Self {
        Self {
            haz: Live::new([0.12, 0.22, 0.0, 0.0]),
            onda: Live::new([0.0; 4]),
            posicion: 0.12,
            energia: 0.22,
            doble: 0.0,
            en_barra: Cell::new(false),
            enfocado: Cell::new(false),
            ola: None,
            puesta: false,
            antes: None,
            puntero: None,
            pulsado: None,
        }
    }
}

impl Brillos {
    /// El puntero está en este punto de la ventana.
    pub fn apuntar(&mut self, x: f32, y: f32) {
        self.puntero = Some([x, y]);
    }

    /// El campo del buscador ha ganado o perdido el foco.
    pub fn enfocar(&self, si: bool) {
        self.enfocado.set(si);
    }

    /// Dónde está el puntero, en la ventana.
    pub(crate) fn puntero(&self) -> Option<[f32; 2]> {
        self.puntero
    }

    /// De dónde sale la onda que hay en marcha.
    #[cfg(test)]
    pub(crate) fn origen(&self) -> Option<[f32; 2]> {
        self.ola.as_ref().map(|o| o.origen)
    }

    /// Se ha escrito algo: el haz se aviva un poco con cada tecla.
    pub fn teclear(&mut self) {
        self.energia = (self.energia + 0.22).min(1.0);
    }

    /// Algo ha empezado. Con ratón, la onda sale del puntero; con teclado, de `foco`.
    pub fn estallar(&mut self, foco: Option<[f32; 2]>) {
        if let Some(origen) = foco.or(self.puntero) {
            self.ola = Some(Ola {
                origen,
                avance: 0.0,
                gota: false,
            });
        }
    }

    /// Se ha pulsado con el ratón en este punto de la ventana.
    pub fn pulsar(&mut self, x: f32, y: f32) {
        self.pulsado = Some([x, y]);
    }

    /// Lo último ha sido una tecla: no hay punto en que responder.
    pub fn sin_raton(&mut self) {
        self.pulsado = None;
    }

    /// Responde a un gesto pequeño allí donde se pulsó. Una onda grande en curso ya responde.
    pub fn gotear(&mut self) {
        if self.ola.as_ref().is_some_and(|o| !o.gota) {
            return;
        }
        if let Some(origen) = self.pulsado {
            self.ola = Some(Ola {
                origen,
                avance: 0.0,
                gota: true,
            });
        }
    }

    /// Pone la capa de la onda si acaba de nacer y la quita si ya ha pasado. Devuelve si hay que volver a montar la vista.
    #[must_use]
    pub fn poner_la_onda(&mut self) -> bool {
        std::mem::replace(&mut self.puesta, self.ola.is_some()) != self.puesta
    }

    /// Detiene el avance de reloj mientras la ventana está oculta, minimizada o tapada.
    pub fn pausar(&mut self) {
        self.antes = None;
    }

    /// Energía objetivo según si se está buscando, si el campo tiene el foco o si está en reposo.
    fn reposo(&self, buscando: bool) -> f32 {
        if buscando {
            1.0
        } else if self.enfocado.get() {
            0.62
        } else if self.en_barra.get() {
            0.24
        } else {
            0.20
        }
    }

    /// Se nota que acaba de pasar algo: va al ritmo de la pantalla hasta que vuelve a su paso.
    pub fn vivo(&self, buscando: bool) -> bool {
        self.ola.is_some()
            || self.doble > 0.02
            || (self.energia - self.reposo(buscando)).abs() > 0.02
    }

    /// Avanza hasta `ahora`. `visible`: el haz está en pantalla. `buscando`: van dos y deprisa.
    /// Devuelve si hace falta otro fotograma.
    #[must_use]
    pub fn avanzar(&mut self, ahora: f64, visible: bool, buscando: bool, quieto: bool) -> bool {
        if quieto {
            self.ola = None;
            self.antes = None;
            self.onda.set([0.0; 4]);
            let mut actual = self.haz.get();
            if actual[3] != 1.0 {
                actual[3] = 1.0;
                self.haz.set(actual);
            }
            return false;
        }
        if !visible && self.ola.is_none() {
            self.antes = None;
            return false;
        }
        let dt = self
            .antes
            .replace(ahora)
            .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
        let meta = if buscando { 1.0 } else { 0.0 };
        self.doble += (meta - self.doble) * (1.0 - (-4.0 * dt).exp());
        let reposo = self.reposo(buscando);
        self.energia += (reposo - self.energia) * (1.0 - (-1.6 * dt).exp());
        let ritmo = if self.en_barra.get() && !buscando && !self.enfocado.get() {
            0.050
        } else {
            0.055
        };
        self.posicion = (self.posicion + dt * (ritmo + 0.42 * self.energia)).fract();
        self.haz.set([self.posicion, self.energia, self.doble, 0.0]);
        if let Some(ola) = &mut self.ola {
            let dura = if ola.gota { DURACION_GOTA } else { DURACION };
            ola.avance += dt / dura;
            if ola.avance >= 1.0 {
                self.ola = None;
                self.onda.set([0.0; 4]);
            } else {
                // Sale deprisa y se frena, como el agua al extenderse.
                let suave = 1.0 - (1.0 - ola.avance).powi(3);
                let fuerza = (1.0 - ola.avance).powf(0.7);
                // El signo le dice al sombreador que es una gota.
                let fuerza = if ola.gota { -fuerza } else { fuerza };
                self.onda.set([ola.origen[0], ola.origen[1], suave, fuerza]);
            }
        }
        true
    }
}

/// Rodea `pieza`, de esquinas `radio`, con el haz amplio de la portada.
pub(crate) fn con_haz(l: &Lienzo, brillos: &Brillos, radio: f32, pieza: El) -> El {
    con_haz_en(l, brillos, radio, PUNTO, MARGEN, 0.0, pieza)
}

/// Rodea el buscador de la barra superior con el mismo haz de colores, ceñido a sus 56 pt.
pub(crate) fn con_haz_barra(l: &Lienzo, brillos: &Brillos, radio: f32, pieza: El) -> El {
    con_haz_en(l, brillos, radio, PUNTO_BARRA, MARGEN_BARRA, 1.0, pieza).w_full()
}

fn con_haz_en(
    l: &Lienzo,
    brillos: &Brillos,
    radio: f32,
    punto: f32,
    margen: f32,
    modo_barra: f32,
    pieza: El,
) -> El {
    let ajustes = l.tk.haz.iter().fold(
        Ajustes::new()
            .f32(punto)
            .f32(margen)
            .f32(radio)
            .f32(modo_barra),
        |a, tinta| a.color(*tinta),
    );
    el().key("con-haz")
        .padding(margen)
        .mx(-margen)
        .my(-margen)
        .child(pieza)
        .child(con_tinta(
            // Rodea a su caja, que puede estar llegando: la espera.
            el().key("haz")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .inert()
                .a11y_hidden()
                .enter_delay(0.24),
            &HAZ,
            ajustes.live_vec4(&brillos.haz),
            None,
        ))
}

/// La onda, como capa sobre toda la ventana, mientras hay una en curso.
pub(crate) fn capa_onda(l: &Lienzo, brillos: &Brillos) -> Option<El> {
    if !brillos.puesta {
        return None;
    }
    let ajustes =
        l.tk.haz
            .iter()
            .fold(
                ShaderUniforms::new().f32(3.5).f32(0.0).f32(0.0).f32(0.0),
                |a, tinta| a.color(*tinta),
            )
            .live_vec4(&brillos.onda);
    Some(
        el().key("onda")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .inert()
            .a11y_hidden()
            .shader(
                ElementShader::new(&*ONDA)
                    .uniforms(ajustes)
                    .hide_while_compiling(),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pasar(b: &mut Brillos, t: &mut f64, segundos: f64, visible: bool, buscando: bool) -> bool {
        let fin = *t + segundos;
        let mut sigue = false;
        while *t < fin {
            *t += 1.0 / 120.0;
            sigue = b.avanzar(*t, visible, buscando, false);
        }
        sigue
    }

    #[test]
    fn el_haz_se_aviva_al_teclear_y_vuelve_a_su_paso() {
        let (mut b, mut t) = (Brillos::default(), 0.0);
        pasar(&mut b, &mut t, 5.0, true, false);
        let reposo = b.energia;
        for _ in 0..4 {
            b.teclear();
        }
        assert!(b.energia > reposo + 0.5);
        pasar(&mut b, &mut t, 5.0, true, false);
        assert!((b.energia - reposo).abs() < 0.02);
    }

    #[test]
    fn la_onda_nace_donde_se_pulso_y_se_acaba() {
        let (mut b, mut t) = (Brillos::default(), 0.0);
        b.apuntar(300.0, 200.0);
        b.estallar(None);
        assert!(pasar(&mut b, &mut t, 0.3, false, false));
        let [x, y, avance, fuerza] = b.onda.get();
        assert_eq!([x, y], [300.0, 200.0]);
        assert!(avance > 0.0 && fuerza > 0.0);
        assert!(
            !pasar(&mut b, &mut t, 1.0, false, false),
            "al acabar, reposo"
        );
        assert_eq!(b.onda.get()[3], 0.0);
    }

    /// Su capa se monta cuando nace: no puede llegar un fotograma tarde.
    #[test]
    fn la_onda_se_ve_en_su_primer_fotograma_y_luego_no_queda_nada() {
        use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
        let ajustes = HeadlessStepperConfig::default()
            .size(1120.0, 740.0)
            .fps(60.0)
            .scene("descargas")
            .gpu_timestamps(false);
        let mut v = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
        v.step_frames(90).expect("asentar");
        assert!(!v.state().brillos.puesta);
        v.update(|s, _| s.brillos.estallar(Some([560.0, 400.0])));
        v.step_frames(1).expect("nace");
        let b = &v.state().brillos;
        assert!(b.puesta && b.ola.is_some() && b.onda.get()[3] > 0.0);
        v.step_frames(70).expect("pasa");
        let b = &v.state().brillos;
        assert!(!b.puesta && b.ola.is_none());
    }

    #[test]
    fn la_gota_sale_de_donde_se_pulso_y_no_pisa_una_onda() {
        let (mut b, mut t) = (Brillos::default(), 0.0);
        b.apuntar(300.0, 200.0);
        b.gotear();
        assert!(b.ola.is_none(), "con el teclado no hay dónde");
        b.pulsar(40.0, 50.0);
        b.gotear();
        assert!(pasar(&mut b, &mut t, 0.2, false, false));
        let [x, y, _, fuerza] = b.onda.get();
        assert!([x, y] == [40.0, 50.0] && fuerza < 0.0, "{fuerza}");
        assert!(!pasar(&mut b, &mut t, 0.5, false, false), "es corta");
        b.estallar(None);
        b.gotear();
        assert!(b.ola.as_ref().is_some_and(|o| !o.gota));
        b.sin_raton();
        b.ola = None;
        b.gotear();
        assert!(b.ola.is_none());
    }

    #[test]
    fn en_la_barra_el_haz_reposa_mas_calmado_y_despierta_al_enfocar() {
        let (mut b, mut t) = (Brillos::default(), 0.0);
        b.en_barra.set(true);
        pasar(&mut b, &mut t, 5.0, true, false);
        let barra_reposo = b.energia;
        assert!(
            (0.20..=0.30).contains(&barra_reposo),
            "en barra reposa visible y suave: {barra_reposo}"
        );
        b.enfocar(true);
        pasar(&mut b, &mut t, 5.0, true, false);
        let enfocado = b.energia;
        assert!(
            enfocado > barra_reposo + 0.30,
            "al enfocar se aviva: {enfocado}"
        );
        b.enfocar(false);
        let mut t2 = t;
        assert!(pasar(&mut b, &mut t2, 3.0, true, true));
        assert!(
            b.energia > 0.98 && b.doble > 0.98,
            "buscando van dos y a tope"
        );
        assert!(
            !b.avanzar(t2 + 0.1, false, false, false),
            "oculta no trabaja"
        );
    }

    #[test]
    fn con_movimiento_reducido_muestra_borde_quieto_y_no_anima() {
        let mut b = Brillos::default();
        b.estallar(Some([1.0, 1.0]));
        assert!(!b.avanzar(1.0, true, true, true));
        assert_eq!(b.onda.get(), [0.0; 4]);
        assert_eq!(b.haz.get()[3], 1.0, "el sombreador pinta el borde quieto");
    }

    /// Espejo exacto de la densidad de `haz.wgsl` en la barra para impedir que vuelva a quedarse
    /// en cuatro puntos sueltos.
    fn fraccion_encendida_barra(energia: f32, doble: f32, quieto: bool) -> f32 {
        let (w, h, margen, radio, lado) =
            (426.0_f32, 50.0_f32, MARGEN_BARRA, 18.0_f32, PUNTO_BARRA);
        let medio = [w * 0.5 - margen, h * 0.5 - margen];
        let total = 4.0 * (medio[0] + medio[1]);
        let bayer8 = |x: u32, y: u32| -> f32 {
            let a = x ^ y;
            let b = y;
            let v = ((a & 1) << 5)
                | ((b & 1) << 4)
                | (((a >> 1) & 1) << 3)
                | (((b >> 1) & 1) << 2)
                | (((a >> 2) & 1) << 1)
                | ((b >> 2) & 1);
            (v as f32 + 0.5) / 64.0
        };
        let cometa = |s: f32, cabeza: f32, cola: f32| -> f32 {
            let detras = ((cabeza - s) / total).rem_euclid(1.0) * total;
            let delante = total - detras;
            (-detras / cola).exp().max((-delante / 14.0).exp())
        };
        let smoothstep = |e0: f32, e1: f32, x: f32| -> f32 {
            let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let (mut dentro_franja, mut encendidas) = (0_u32, 0_u32);
        let cols = (w / lado).floor() as u32;
        let filas = (h / lado).floor() as u32;
        for cy in 0..filas {
            for cx in 0..cols {
                let qx = (cx as f32 + 0.5) * lado - w * 0.5;
                let qy = (cy as f32 + 0.5) * lado - h * 0.5;
                let rx = qx.abs() - medio[0] + radio;
                let ry = qy.abs() - medio[1] + radio;
                let d = rx.max(0.0).hypot(ry.max(0.0)) + rx.max(ry).min(0.0) - radio;
                if !(-3.2..=margen).contains(&d) {
                    continue;
                }
                dentro_franja += 1;
                let dx = qx.abs() - medio[0];
                let dy = qy.abs() - medio[1];
                let s = if dy >= dx {
                    if qy < 0.0 {
                        qx + medio[0]
                    } else {
                        2.0 * medio[0] + 2.0 * medio[1] + (medio[0] - qx)
                    }
                } else if qx > 0.0 {
                    2.0 * medio[0] + qy + medio[1]
                } else {
                    4.0 * medio[0] + 2.0 * medio[1] + (medio[1] - qy)
                };
                let cola = total * (0.24 + (0.34 - 0.24) * energia);
                let luz = if quieto {
                    0.62
                } else {
                    let c1 = cometa(s, 0.12 * total, cola);
                    let c2 = doble * cometa(s, 0.62 * total, cola);
                    c1.max(c2).max(0.20)
                };
                let ancho = 3.4 + (6.2 - 3.4) * (luz * (0.45 + 0.55 * energia));
                let suavizado = smoothstep(margen, margen - 1.8, d) * smoothstep(-3.2, -1.0, d);
                let densidad = luz
                    * (0.76 + (1.18 - 0.76) * energia)
                    * (-(d.abs() - 0.8).max(0.0) / ancho).exp()
                    * suavizado;
                let fuerza = smoothstep(-0.05, 0.14, densidad - 0.82 * bayer8(cx, cy));
                if fuerza > 0.08 {
                    encendidas += 1;
                }
            }
        }
        encendidas as f32 / dentro_franja.max(1) as f32
    }

    #[test]
    fn el_borde_de_la_barra_tiene_color_visible_en_reposo_foco_busqueda_y_quieto() {
        let reposo = fraccion_encendida_barra(0.24, 0.0, false);
        let enfocado = fraccion_encendida_barra(0.62, 0.0, false);
        let buscando = fraccion_encendida_barra(1.0, 1.0, false);
        let quieto = fraccion_encendida_barra(0.24, 0.0, true);
        assert!(
            reposo >= 0.20,
            "en reposo debe recorrerse el borde: {reposo:.3}"
        );
        assert!(
            enfocado > reposo + 0.03,
            "enfocado brilla más: {enfocado:.3} vs {reposo:.3}"
        );
        assert!(
            buscando > enfocado + 0.15,
            "buscando brilla más (doble haz): {buscando:.3} vs {enfocado:.3}"
        );
        assert!(
            quieto >= 0.35,
            "movimiento reducido deja un borde visible: {quieto:.3}"
        );
    }
}
