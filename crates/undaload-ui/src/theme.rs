//! Tema de Undaload: neutros con una gota de mar y el verde azulado de la ola como único acento,
//! sobre la gramática de superficies de Tern (docs/diseno.md) y las primitivas de `rune-kit`.
//!
//! Dos piezas:
//! - las semillas `PaletteSeed` de docs/diseno.md §3 (bg-2 de página, t1 de tinta, `--accent`), que
//!   [`Kit::from_palette`] deriva en OKLab con pisos de contraste;
//! - [`Tokens`], la struct de tokens Tern completa (escalera bg de 6 niveles, fills de tinta
//!   3/6/10/15 %, líneas l1–l4, tinta t1–t4, gradiente de marca, semánticos, geometría r-chip/r-ctl/
//!   r-card/r-panel, gramática de controles 24/28/32 y métricas de shell) que la `view` consume.
//!
//! [`kit`] fusiona las dos: deriva la paleta de las semillas y sobreescribe los tokens del Kit que
//! la `view` no toca directamente (superficies `bg_base`/`bg_deep`/`layer_02`/`border_muted`,
//! radios, tabla de botones 24/28/32 sin cápsula y métricas del segmentado).

use std::cell::RefCell;
use std::rc::Rc;

use rune::{Color, Family, MaterialParams, Shadow};
use rune_kit::{
    ButtonMetrics, BySize, CheckboxColors, IconButtonMetrics, Kit, PaletteSeed, RadioLook, Radius,
    SegmentedLook, SegmentedMetrics, SwitchLook, SwitchMetrics,
};

use crate::apariencia::Cual;
use crate::icons;
use crate::temas::suyo::Cara;
use crate::temas::{Identidad, Paleta};
use crate::transparencia::{
    DE_SERIE, ESQUINAS, MINIMO, Peor, Reparto, en_srgb, legible, limite, sobre,
};
use crate::vista::Vidrio;

/// Tema de appearance elegido en Ajustes (§12.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tema {
    /// Sigue el appearance del sistema (`cx.system_dark()`).
    #[default]
    Auto,
    /// Fuerza la semilla dark.
    Oscuro,
    /// Fuerza la semilla light.
    Claro,
}

impl Tema {
    /// Las tres opciones del segmentado de Apariencia, en orden.
    pub const ALL: [Self; 3] = [Self::Auto, Self::Oscuro, Self::Claro];

    /// ¿Toca oscuro, con el sistema en `del_sistema`?
    pub fn oscuro(self, del_sistema: bool) -> bool {
        match self {
            Self::Auto => del_sistema,
            Self::Oscuro => true,
            Self::Claro => false,
        }
    }

    /// Identificador con que se guarda.
    pub fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Oscuro => "oscuro",
            Self::Claro => "claro",
        }
    }

    /// Tema guardado con ese identificador.
    pub fn de_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tema| tema.id() == id)
    }

    /// Índice en el segmentado de Apariencia (Auto=0, Oscuro=1, Claro=2).
    pub fn indice(self) -> usize {
        match self {
            Self::Auto => 0,
            Self::Oscuro => 1,
            Self::Claro => 2,
        }
    }
}

/// Un velo de tinta: rellenos y líneas.
fn velo_de(tinta: Color, a: f32) -> Color {
    Color { a, ..tinta }
}

/// Lo elegido en Ajustes, ya resuelto: los colores (a medio camino, si se está cambiando de tema)
/// y cuánto se transparenta.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aspecto {
    pub paleta: Paleta,
    /// De 0, sutil, a 1, muy transparente.
    pub nivel: f32,
    /// La ventana tiene el foco; sin él, el vidrio se esmerila más.
    pub activa: bool,
    /// Cuántas veces el tamaño de siempre mide el texto.
    pub escala: f32,
    /// Por cuánto se multiplican las esquinas.
    pub esquinas: f32,
    pub letra: Cara,
}

impl Aspecto {
    /// El de una identidad en su nivel de serie.
    pub fn de(identidad: Identidad, dark: bool) -> Self {
        Self::con(&identidad.into(), dark)
    }

    /// El de cualquiera, con la transparencia de serie si no trae la suya.
    pub fn con(cual: &Cual, dark: bool) -> Self {
        let mandos = cual.mandos();
        Self {
            paleta: cual.paleta(dark),
            nivel: mandos.transparencia.unwrap_or(DE_SERIE),
            activa: true,
            escala: 1.0,
            esquinas: mandos.esquinas,
            letra: mandos.letra,
        }
    }
}

/// El relleno del botón que confirma que algo se quita, con el texto en blanco. El mismo en claro y en oscuro:
/// sobre el vidrio, un rótulo rojo que se lea acaba siendo rosa.
pub fn relleno_mal() -> Color {
    Color::srgb_u8(196, 49, 56)
}

/// Lo que la persona ha pedido al sistema para ver mejor (Accesibilidad > Pantalla).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Vista {
    /// Reducir transparencia.
    pub opaca: bool,
    /// Aumentar contraste.
    pub contraste: bool,
}

/// Los colores y rellenos de una apariencia, ya resueltos.
#[derive(Clone)]
pub struct Tokens {
    /// Appearance resuelto (Auto → el del sistema).
    pub dark: bool,
    /// Ajustes de visión del sistema.
    pub vista: Vista,
    /// Colores y transparencia de los que salen estos tokens.
    pub aspecto: Aspecto,
    /// Superficies opacas `bg-1..bg-6`: campo hundido, página, contenido del panel, card sobre
    /// panel, card elevada/hover y cara flotante opaca.
    pub bg: [Color; 6],
    /// Fills de tinta `fill-1..fill-4` (3/6/10/15 %): light `rgb(24 26 44)`, dark `rgb(255 255 255)`.
    pub fill: [Color; 4],
    /// Líneas `l1..l4` (hairlines 6/9/14/22 % de la tinta): rules, dividers y anillos.
    pub line: [Color; 4],
    /// Tinta `t1..t4`: primario, secundario, meta y deshabilitado.
    pub tinta: [Color; 4],
    /// Tintas de la marea, de izquierda a derecha: amanecer sobre el agua. Solo para la firma
    /// visual, nunca para controles ni estados.
    pub marea: [Color; 4],
    /// Tintas de los puntos de la marca y del progreso, del haz y de la curva de velocidad.
    pub puntos: [Color; 4],
    pub haz: [Color; 4],
    pub curva: [Color; 4],
    /// `--accent`: links, focus, activo.
    pub accent: Color,
    /// `--accent-fill`: bajo tinta blanca (la única hero action).
    pub accent_fill: Color,
    /// `--ok`.
    pub ok: Color,
    /// `--warn`.
    pub warn: Color,
    /// `--bad`.
    pub bad: Color,
    /// `--r-chip` 6 pt.
    pub r_chip: f32,
    /// `--r-ctl` 8 pt.
    pub r_ctl: f32,
    /// `--r-card` 12 pt.
    pub r_card: f32,
    /// `--r-panel` 16 pt (también `--win-r`).
    pub r_panel: f32,
    /// La de [`Self::tinta_ventana`]: sale de comparar dieciséis fondos, y la pide cada fila del lateral.
    ventana: std::sync::OnceLock<Color>,
}

impl Tokens {
    /// Tokens de un appearance con la identidad y la transparencia de serie.
    pub fn nuevo(dark: bool) -> Self {
        Self::para(dark, Vista::default())
    }

    /// Los mismos con los ajustes de visión del sistema.
    pub fn para(dark: bool, vista: Vista) -> Self {
        Self::con(dark, vista, Aspecto::de(Identidad::default(), dark))
    }

    /// Los tokens de un aspecto. Con más contraste, tintas, líneas y rellenos se separan del fondo;
    /// con menos transparencia o más contraste, nada deja ver lo que tiene detrás.
    pub fn con(dark: bool, vista: Vista, aspecto: Aspecto) -> Self {
        let p = &aspecto.paleta;
        let [ok, warn, bad, _] = p.estados;
        let mut tk = Self {
            dark,
            vista,
            aspecto,
            bg: p.fondos,
            fill: [0.03, 0.06, 0.10, 0.15].map(|a| velo_de(p.lavado, a)),
            line: [0.06, 0.09, 0.14, 0.22].map(|a| velo_de(p.lavado, a)),
            tinta: p.tintas,
            marea: p.ola,
            puntos: p.puntos,
            haz: p.haz,
            curva: p.curva,
            accent: p.acento,
            accent_fill: p.relleno,
            ok,
            warn,
            bad,
            r_chip: 6.0 * aspecto.esquinas,
            r_ctl: 8.0 * aspecto.esquinas,
            r_card: 12.0 * aspecto.esquinas,
            r_panel: 16.0 * aspecto.esquinas,
            ventana: std::sync::OnceLock::new(),
        };
        if vista.contraste {
            let [fuerte, media, meta, apagada] = tk.tinta;
            tk.tinta = [
                fuerte,
                media.mix(fuerte, 0.6),
                meta.mix(fuerte, 0.5),
                apagada.mix(media, 0.6),
            ];
            let marcar = |c: Color, veces: f32| Color {
                a: (c.a * veces).min(0.75),
                ..c
            };
            tk.line = tk.line.map(|c| marcar(c, 4.0));
            tk.fill = tk.fill.map(|c| marcar(c, 1.6));
        }
        tk.asegurar_lectura();
        tk
    }

    /// Mueve las tintas lo justo para que se lean con el peor escritorio posible detrás.
    fn asegurar_lectura(&mut self) {
        let [fondo, control, elegida] = self.bajo_el_panel();
        // Quien pide más contraste o menos transparencia lee también así lo de una fila elegida.
        let firme = self.vista.opaca || self.vista.contraste;
        let marcado = if firme { elegida } else { control };
        let fondo = if firme { elegida } else { fondo };
        let ventana = self.bajo_el_lateral();
        // El detalle, sobre un control en reposo; lo secundario algo por encima, para que la
        // jerarquía no se pierda al aclararlas.
        let [_, media, meta, _] = self.tinta;
        self.tinta[2] = legible(meta, &marcado, MINIMO, self.dark);
        self.tinta[1] = legible(media, &marcado, MINIMO * 1.22, self.dark);
        self.tinta[0] = legible(self.tinta[0], &marcado, 7.0, self.dark);
        let elegida = Peor::de(self.ventanas().map(|v| sobre(self.fill[1], v)));
        self.tinta[0] = legible(self.tinta[0], &elegida, MINIMO, self.dark);
        // Sobre la ventana son marcas e iconos: les basta 3:1. Lo que se lee pasa por `en_ventana`.
        let todo = [(fondo, MINIMO), (ventana, 3.1)];
        for c in [
            &mut self.accent,
            &mut self.ok,
            &mut self.warn,
            &mut self.bad,
        ] {
            for (peor, minimo) in &todo {
                *c = legible(*c, peor, *minimo, self.dark);
            }
        }
    }

    /// Lo que puede haber bajo un texto del panel: tal cual, con un control en reposo y con una
    /// fila elegida.
    pub fn bajo_el_panel(&self) -> [Peor; 3] {
        let panel = self.ventanas().map(|v| sobre(self.panel(), v));
        [None, Some(self.fill[1]), Some(self.fill[2])]
            .map(|r| Peor::de(panel.map(|p| r.map_or(p, |r| sobre(r, p)))))
    }

    /// Lo que puede haber bajo un texto puesto directamente sobre la ventana.
    pub fn bajo_el_lateral(&self) -> Peor {
        Peor::de(self.ventanas())
    }

    /// La ventana, con y sin su luz, sobre los escritorios extremos.
    fn ventanas(&self) -> [[f32; 3]; 16] {
        let r = self.reparto();
        std::array::from_fn(|i| {
            let v = sobre(self.pagina(), r.escritorio(ESQUINAS[i % 8]));
            if i < 8 { v } else { sobre(self.brillo(), v) }
        })
    }

    /// La luz propia de la ventana en lo más alto; hacia abajo se pierde.
    pub fn brillo(&self) -> Color {
        velo_de(
            Color::WHITE,
            if self.translucido() {
                self.reparto().brillo
            } else {
                0.0
            },
        )
    }

    /// El canto de la ventana y el del panel: más luz arriba, casi nada abajo.
    pub fn canto(&self) -> [Color; 2] {
        if self.dark {
            [velo_de(Color::WHITE, 0.30), velo_de(Color::WHITE, 0.10)]
        } else {
            [velo_de(Color::WHITE, 0.90), velo_de(Color::WHITE, 0.35)]
        }
    }

    /// Cuánto pone cada capa de la ventana.
    pub fn reparto(&self) -> Reparto {
        Reparto::de(self.dark, self.aspecto.nivel, self.aspecto.activa)
    }

    /// Opacidad de una superficie que normalmente deja ver lo de detrás, o de un texto apagado: entera para quien pide
    /// más contraste o menos transparencia.
    pub(crate) fn velo(&self, a: f32) -> f32 {
        if self.vista.opaca || self.vista.contraste {
            1.0
        } else {
            a
        }
    }

    /// Tinte de la ventana sobre el escritorio esmerilado: vidrio ahumado, no una pared.
    pub fn pagina(&self) -> Color {
        Color {
            a: self.velo(self.reparto().ventana),
            ..self.aspecto.paleta.ventana
        }
    }

    /// Cómo se trata lo que hay detrás de la ventana: desenfocado, con su color y con la luz que
    /// el texto necesita, sea cual sea el escritorio.
    pub fn trasluz(&self) -> MaterialParams {
        self.reparto().material()
    }

    /// Tinte del panel de trabajo: el mismo vidrio, más cargado, para leer encima.
    pub fn panel(&self) -> Color {
        Color {
            a: self.velo(self.reparto().panel),
            ..self.aspecto.paleta.panel
        }
    }

    /// Texto secundario directamente sobre la ventana, donde el vidrio deja pasar más luz.
    pub fn tinta_ventana(&self) -> Color {
        if self.vista.contraste {
            return self.tinta[0];
        }
        *self.ventana.get_or_init(|| {
            let base = self.aspecto.paleta.tintas[1].mix(self.aspecto.paleta.tintas[0], 0.45);
            legible(base, &self.bajo_el_lateral(), MINIMO, self.dark)
        })
    }

    /// Un color para escribir directamente sobre la ventana.
    pub fn en_ventana(&self, color: Color) -> Color {
        legible(color, &self.bajo_el_lateral(), MINIMO, self.dark)
    }

    /// Las tintas para lo que se escribe sobre vidrio líquido, que deja pasar más luz que el
    /// panel. El vidrio respeta a cambio [`Self::lectura`].
    pub fn sobre_vidrio(&self) -> Self {
        let mut tk = self.clone();
        if self.vista.opaca || self.vista.contraste {
            // La cara opaca que lo sustituye no es la del panel: en oscuro es más clara, y el detalle se perdía.
            let peor = self.bajo_la_cara();
            tk.tinta[0] = legible(tk.tinta[0], &peor, 7.0, self.dark);
            tk.tinta[1] = legible(tk.tinta[1], &peor, MINIMO * 1.22, self.dark);
            tk.tinta[2] = legible(tk.tinta[2], &peor, MINIMO, self.dark);
            for c in [&mut tk.accent, &mut tk.ok, &mut tk.warn, &mut tk.bad] {
                *c = legible(*c, &peor, MINIMO, self.dark);
            }
            return tk;
        }
        tk.tinta[..3].copy_from_slice(&self.tintas_de_vidrio());
        let peor = self.bajo_el_vidrio(&self.tintas_de_vidrio());
        for c in [&mut tk.accent, &mut tk.ok, &mut tk.warn, &mut tk.bad] {
            *c = legible(*c, &peor, MINIMO, self.dark);
        }
        tk
    }

    /// Texto principal, secundario y de detalle sobre vidrio líquido.
    fn tintas_de_vidrio(&self) -> [Color; 3] {
        let [fuerte, media, ..] = self.aspecto.paleta.tintas;
        let (extremo, segunda, tercera) = if self.dark {
            (Color::WHITE, 0.72, 0.42)
        } else {
            (Color::BLACK, 0.62, 0.30)
        };
        [
            fuerte.mix(extremo, 0.35),
            media.mix(fuerte, segunda),
            media.mix(fuerte, tercera),
        ]
    }

    /// Luz máxima y mínima que el vidrio deja bajo el texto. Un control en reposo encima gasta
    /// parte del margen.
    fn lectura(&self, [_, _, detalle]: &[Color; 3]) -> [f32; 2] {
        let l = limite(*detalle, MINIMO * 1.12, self.dark);
        if self.dark { [l, 0.0] } else { [1.0, l] }
    }

    fn bajo_el_vidrio(&self, tintas: &[Color; 3]) -> Peor {
        Peor::de(self.lectura(tintas).map(|l| {
            en_srgb(Color {
                r: l,
                g: l,
                b: l,
                a: 1.0,
            })
        }))
    }

    /// El vidrio líquido de lo que flota.
    pub fn liquido(&self) -> Vidrio {
        Vidrio {
            // A partir de ½, una pieza grande no deja nada nítido: lo de detrás no se lee.
            escarcha: if self.aspecto.activa {
                0.70 - 0.20 * self.aspecto.nivel
            } else {
                1.0
            },
            cuerpo: if self.aspecto.activa {
                1.0 - 0.52 * self.aspecto.nivel
            } else {
                1.0
            },
            oscuro: self.dark,
            // En oscuro el vidrio es algo más claro que lo que lo rodea: tiene luz propia.
            tinte: en_srgb(if self.dark {
                self.aspecto.paleta.flotante.mix(Color::WHITE, 0.10)
            } else {
                self.aspecto.paleta.flotante
            }),
            lectura: self.lectura(&self.tintas_de_vidrio()),
            escritorio: self.reparto().margen(),
        }
    }

    /// ¿Se puede ver a través de algo? El sistema manda sobre lo elegido en Ajustes.
    pub fn translucido(&self) -> bool {
        !self.vista.opaca && !self.vista.contraste
    }

    /// Lo que puede haber bajo un texto de lo que flota cuando es opaco: su cara, un control y una fila elegida.
    fn bajo_la_cara(&self) -> Peor {
        let [arriba, abajo] = self.vidrio();
        let caras = [arriba, abajo, self.cara()].map(en_srgb);
        Peor::de(
            caras
                .into_iter()
                .flat_map(|cara| [cara, sobre(self.fill[1], cara), sobre(self.fill[2], cara)]),
        )
    }

    /// La cara opaca de lo que flota, cuando el sistema pide menos transparencia.
    pub fn cara(&self) -> Color {
        self.aspecto.paleta.flotante
    }

    /// Tinta del texto de ayuda de los campos vacíos, con contraste >= 4,5:1 sobre todos los
    /// rellenos de campo (barra, portada, diálogos y redactor del asistente) en los dos temas,
    /// con o sin transparencia.
    pub fn tinta_ayuda(&self) -> Color {
        if self.vista.contraste {
            return self.tinta[0];
        }
        let [fuerte, media, ..] = self.aspecto.paleta.tintas;
        let campo = Peor::de(
            self.ventanas()
                .into_iter()
                .chain(self.ventanas().map(|v| sobre(self.panel(), v)))
                .map(|f| sobre(self.relleno_campo(), f)),
        );
        let ayuda = legible(media.mix(fuerte, 0.40), &campo, MINIMO, self.dark);
        // La misma que sobre vidrio, donde el sombreador pone el límite.
        let escrito = self.tintas_de_vidrio();
        legible(ayuda, &self.bajo_el_vidrio(&escrito), MINIMO, self.dark)
    }

    /// Fondo hundido de los campos que flotan sobre la barra o en un diálogo. En oscuro es un velo
    /// ahumado que no se aclara con un escritorio blanco detrás.
    pub fn relleno_campo(&self) -> Color {
        if self.dark {
            Color {
                a: self.velo(0.45),
                ..self.aspecto.paleta.fondos[0]
            }
        } else {
            self.fill[1]
        }
    }

    /// La de los rótulos que salen al señalar: opaca, porque caen sobre texto, y neutra como los menús.
    pub fn cara_de_rotulo(&self) -> Color {
        if self.dark && !self.vista.contraste {
            self.aspecto.paleta.fondos[5].mix(Color::WHITE, 0.08)
        } else {
            self.cara()
        }
    }

    /// Las dos tintas de una pieza de vidrio grueso, arriba y abajo: la luz le entra por arriba.
    pub fn vidrio(&self) -> [Color; 2] {
        let p = &self.aspecto.paleta;
        let tintas = if self.dark && self.vista.contraste {
            // Opaco y hondo: el texto necesita todo el margen.
            [p.fondos[3], p.fondos[2]]
        } else if self.dark {
            [
                velo_de(p.flotante.mix(Color::WHITE, 0.05), 0.72),
                velo_de(p.flotante.mix(p.panel, 0.45), 0.78),
            ]
        } else {
            [
                velo_de(p.flotante, 0.86),
                velo_de(p.panel.mix(p.ventana, 0.5), 0.74),
            ]
        };
        tintas.map(|c| Color {
            a: self.velo(c.a),
            ..c
        })
    }

    /// Filo del vidrio: brillante arriba, casi nada abajo.
    pub fn filo(&self) -> [Color; 2] {
        let blanco = Color::WHITE;
        if self.dark {
            [velo_de(blanco, 0.26), velo_de(blanco, 0.06)]
        } else {
            [blanco, velo_de(self.aspecto.paleta.lavado, 0.10)]
        }
    }

    /// Tinte de la cabecera bajo la que pasan las filas. Apenas: se suma al del panel, y con un escritorio
    /// de otro tono parecería una losa. Lo de debajo lo borra el esmerilado.
    pub fn cristal(&self) -> Color {
        Color {
            a: self.velo(0.10),
            ..self.panel()
        }
    }

    /// `--sel-bg`: card lifted de la fila de navegación activa (blanco en light,
    /// `rgb(255 255 255 / 7%)` en dark).
    pub fn sel_bg(&self) -> Color {
        if self.dark {
            velo_de(self.aspecto.paleta.lavado, 0.07)
        } else {
            // Translúcida igual que en oscuro: al viajar con `matched` dibuja por encima del texto
            // y nunca lo tapa en blanco.
            velo_de(self.aspecto.paleta.lavado, 0.08)
        }
    }
}

/// Unos tokens y su kit, listos para pintar.
#[derive(Clone)]
pub struct Juego {
    pub tk: Rc<Tokens>,
    pub k: Rc<Kit>,
}

impl Juego {
    fn nuevo(tk: Tokens) -> Self {
        Self {
            // Lo último: así crecen también las medidas que pone la app.
            k: Rc::new(con_mandos(
                kit_de(&tk).with_text_scale(tk.aspecto.escala),
                de_los_mandos(tk.aspecto.escala),
            )),
            tk: Rc::new(tk),
        }
    }
}

/// Lo que crecen los mandos y los dibujos con esa letra. Hasta 1,25: más, y pesarían más que el texto.
pub fn de_los_mandos(escala: f32) -> f32 {
    escala.clamp(1.0, 1.25)
}

/// Las casillas, las opciones y los interruptores: rune-kit agranda la letra y a ellos los deja como estaban.
fn con_mandos(mut kit: Kit, crecen: f32) -> Kit {
    if crecen <= 1.0 {
        return kit;
    }
    if let Some(casilla) = &mut kit.metrics.checkbox {
        casilla.size *= crecen;
        casilla.radius *= crecen;
    }
    if let Some(opcion) = &mut kit.metrics.radio_look {
        opcion.size *= crecen;
        opcion.dot_size *= crecen;
    }
    let de = kit.metrics.switch.unwrap_or(SwitchMetrics::NS_SWITCH);
    let uno = |m: SwitchMetrics| SwitchMetrics {
        track_width: m.track_width * crecen,
        track_height: m.track_height * crecen,
        knob_width: m.knob_width * crecen,
        knob_height: m.knob_height * crecen,
        inset: m.inset * crecen,
    };
    kit.metrics.switch = Some(BySize {
        mini: uno(de.mini),
        small: uno(de.small),
        regular: uno(de.regular),
        large: uno(de.large),
        extra_large: uno(de.extra_large),
    });
    kit
}

/// Los juegos de un aspecto: para la ventana y para escribir sobre vidrio. Buscar las tintas que se
/// leen cuesta más que pintar, y casi siempre se pide lo mismo que en el fotograma anterior.
pub fn juegos(dark: bool, vista: Vista, aspecto: Aspecto) -> [Juego; 2] {
    type Hecho = ((bool, Vista, Aspecto), [Juego; 2]);
    /// La ventana, el reproductor y las muestras de Ajustes, con holgura.
    const GUARDADOS: usize = 12;
    thread_local! {
        static HECHOS: RefCell<Vec<Hecho>> = const { RefCell::new(Vec::new()) };
    }
    let clave = (dark, vista, aspecto);
    HECHOS.with_borrow_mut(|hechos| {
        if let Some(i) = hechos.iter().position(|(c, _)| *c == clave) {
            hechos[..=i].rotate_right(1);
        } else {
            let tk = Tokens::con(dark, vista, aspecto);
            // Ya buscada: cada fotograma se lleva una copia.
            tk.tinta_ventana();
            let vidrio = Juego::nuevo(tk.sobre_vidrio());
            hechos.insert(0, (clave, [Juego::nuevo(tk), vidrio]));
            hechos.truncate(GUARDADOS);
        }
        hechos[0].1.clone()
    })
}

/// El [`Kit`] de marca del appearance resuelto (Auto → el del sistema), con la identidad y la
/// transparencia de serie.
pub fn kit(tema: Tema, system_dark: bool, vista: Vista) -> Kit {
    let dark = tema.oscuro(system_dark);
    kit_de(&Tokens::para(dark, vista))
}

/// El [`Kit`] que va con unos tokens: la paleta que rune-kit deriva de sus semillas más todo lo que
/// la app decide.
pub fn kit_de(tk: &Tokens) -> Kit {
    let p = &tk.aspecto.paleta;
    let mut kit = Kit::from_palette(PaletteSeed {
        bg: p.fondos[1],
        fg: p.tintas[0],
        accent: p.acento,
    });
    kit.segments_fit_labels = true;
    // Los que el kit pinta dentro de sus controles, también del set. La marca de una casilla se queda:
    // va en un lienzo de 12, y la nuestra saldría fina.
    kit.glyph.check_small = &icons::HECHO;
    kit.glyph.chevron_down = &icons::PUNTA_ABAJO;
    kit.glyph.chevron_up = &icons::PUNTA_ARRIBA;
    kit.glyph.close = &icons::QUITAR;
    kit.glyph.copy = &icons::COPIAR;
    kit.glyph.search = &icons::LUPA;
    kit.glyph.lock = &icons::PRIVADA;
    let c = &mut kit.c;
    // Superficies: panel de contenido `--bg-3`, página/chrome `--bg-2`, card sobre panel `--bg-4`
    // (callouts) y hairline `--l2` (rim del panel y dividers).
    // Rune pinta con este color el panel; translúcido, deja ver el vidrio de la ventana.
    c.bg_base = tk.panel();
    c.bg_deep = tk.bg[1];
    c.layer_02 = tk.bg[3];
    c.border_muted = tk.line[1];
    c.border_focus = tk.accent;
    // El texto de ayuda de un campo vacío es la única instrucción que hay: se tiene que leer.
    c.text_faint = tk.tinta_ayuda();
    // Las derivadas de la semilla no saben qué hay detrás del vidrio; estas sí.
    [c.text_base, c.text_strong, c.std_text] = [tk.tinta[0]; 3];
    [c.text_muted, c.text_weak] = [tk.tinta[1]; 2];
    [c.text_accent, c.icon_accent] = [tk.accent; 2];
    // Un solo rojo y un solo ámbar: el de los errores es también el de un botón que quita algo.
    c.danger.fg = tk.bad;
    c.warning.fg = tk.warn;
    c.icon_base = tk.tinta[1];
    c.icon_muted = tk.tinta[2];
    // Lo que flota (diálogos, listas) y los botones neutros: los nuestros, porque los derivados
    // de la semilla salen teñidos de celeste en claro.
    let flotante = p.flotante;
    let blanco = Color::WHITE;
    c.knob = blanco;
    c.knob_on = blanco;
    // Carril de un interruptor apagado: un velo, y su borde es lo que lo separa del fondo.
    c.layer_04 = tk.fill[3];
    c.layer_01 = flotante;
    c.surface_raised = flotante;
    c.surface_float = flotante;
    // Sobre vidrio, un relleno opaco parece un agujero: los neutros son un velo de tinta.
    c.bg_button_neutral = tk.fill[2];
    c.surface_base = tk.fill[1];
    // Geometría Tern: xs 4 (ctl-sm), sm 6 (r-chip/r-row), md 8 (r-ctl), lg/xl 16 (r-panel/win-r).
    kit.radius = Radius {
        xs: 4.0,
        sm: 6.0,
        md: 8.0,
        lg: 16.0,
        xl: 16.0,
    };
    // Gramática de controles 24/28/32 sin cápsula: wash de tinta, esquinas 4/6/6 (nunca radio de
    // cápsula). Buscar usa `ControlSize::Large` (32 pt), la única hero action.
    kit.metrics.button = Some(BySize {
        mini: ButtonMetrics {
            height: 20.0,
            padding_x: 8.0,
            radius: 4.0,
            icon: 12.0,
        },
        small: ButtonMetrics {
            height: 24.0,
            padding_x: 12.0,
            radius: 4.0,
            icon: 14.0,
        },
        regular: ButtonMetrics {
            height: 28.0,
            padding_x: 14.0,
            radius: 6.0,
            icon: 16.0,
        },
        large: ButtonMetrics {
            height: 32.0,
            padding_x: 14.0,
            radius: 6.0,
            icon: 16.0,
        },
        extra_large: ButtonMetrics {
            height: 36.0,
            padding_x: 18.0,
            radius: 6.0,
            icon: 16.0,
        },
    });
    // Ningún botón de icono baja de 24 puntos: es lo menos que se acierta con un temblor o con un puntero grueso. El
    // dibujo es el de siempre.
    let de_icono = |size: f32, radius: f32, icon: f32| IconButtonMetrics { size, radius, icon };
    kit.metrics.icon_button = Some(BySize {
        mini: de_icono(24.0, 4.0, 12.0),
        small: de_icono(24.0, 4.0, 16.0),
        regular: de_icono(24.0, 6.0, 16.0),
        large: de_icono(28.0, 6.0, 16.0),
        extra_large: de_icono(36.0, 8.0, 18.0),
    });
    // Una opción larga al lado de otras cortas se queda con lo que necesita, en vez de cortarse.
    kit.segments_fit_labels = true;
    // Segmentado de 28 pt (r6): groove de wash de tinta `fill-2` sin outline y indicador de cara
    // flotante `bg-6` con rim `l2`; inks t1 (activo) y t2 (inactivo).
    kit.metrics.segmented = Some(SegmentedMetrics {
        height: 28.0,
        padding_x: 12.0,
        radius: 6.0,
        inset: 0.0,
        gap: 0.0,
    });
    // Los de fábrica no se distinguen del vidrio. Sin marcar, el borde lleva la tinta de detalle, que
    // se lee en cualquier sitio; marcados, van llenos del acento.
    let marca = if tk.dark { p.fondos[1] } else { blanco };
    kit.metrics.checkbox = Some(CheckboxColors {
        fill: tk.accent,
        border: tk.accent,
        mark: marca,
        unchecked_border: Some(tk.tinta[2]),
        ..CheckboxColors::kit(&kit)
    });
    kit.metrics.switch_look = Some(SwitchLook {
        track_border: 1.0,
        track_border_off: tk.tinta[2],
        track_border_on: tk.accent_fill,
        ..SwitchLook::flat(&kit)
    });
    kit.metrics.radio_look = Some(RadioLook {
        border_width: 1.0,
        unchecked_border: Some(tk.tinta[2]),
        checked_fill: Some(tk.accent),
        checked_border: Some(tk.accent),
        dot_fill: Some(marca),
        ..RadioLook::kit(&kit)
    });
    // El contorno de fábrica del campo se pierde sobre el panel oscuro.
    kit.elevation = kit.elevation.with_input(vec![Shadow {
        spread: 1.0,
        // Con más contraste, lo que rodea un campo tiene que distinguirse como un dibujo, 3 a 1.
        color: if tk.vista.contraste {
            tk.tinta[2]
        } else {
            tk.line[2]
        },
        ..Shadow::default()
    }]);
    kit.metrics.segmented_look = Some(SegmentedLook {
        track_fill: tk.fill[1],
        track_border_width: 0.0,
        track_border_color: tk.line[0],
        // Sobre el vidrio, una pastilla opaca y oscura parecería un agujero.
        indicator_fill: if tk.dark { tk.fill[3] } else { tk.bg[5] },
        indicator_border_width: 0.5,
        indicator_border_color: tk.line[1],
        indicator_elevated: false,
        hover_fill: kit.c.hover,
        active_ink: tk.tinta[0],
        inactive_ink: tk.tinta[1],
        flat: false,
    });
    con_letra(con_esquinas(kit, tk.aspecto.esquinas), tk.aspecto.letra)
}

/// Las esquinas de los mandos, con las del tema. Las cápsulas y los círculos se quedan: son lo que son.
fn con_esquinas(mut kit: Kit, veces: f32) -> Kit {
    if veces == 1.0 {
        return kit;
    }
    let r = &mut kit.radius;
    for lado in [&mut r.xs, &mut r.sm, &mut r.md, &mut r.lg, &mut r.xl] {
        *lado *= veces;
    }
    if let Some(b) = &mut kit.metrics.button {
        let todos = [
            &mut b.mini,
            &mut b.small,
            &mut b.regular,
            &mut b.large,
            &mut b.extra_large,
        ];
        todos.into_iter().for_each(|m| m.radius *= veces);
    }
    if let Some(b) = &mut kit.metrics.icon_button {
        let todos = [
            &mut b.mini,
            &mut b.small,
            &mut b.regular,
            &mut b.large,
            &mut b.extra_large,
        ];
        todos.into_iter().for_each(|m| m.radius *= veces);
    }
    if let Some(s) = &mut kit.metrics.segmented {
        s.radius *= veces;
    }
    kit
}

/// La familia con que macOS tiene guardada cada letra suya.
fn familia(cara: Cara) -> Option<Family> {
    match cara {
        Cara::Sistema => None,
        Cara::Redonda => Some(Family::Named(".SF NS Rounded, SF Pro Rounded")),
        Cara::Remates => Some(Family::Named(".New York, New York")),
        Cara::Fija => Some(Family::SystemMono),
    }
}

fn con_letra(mut kit: Kit, cara: Cara) -> Kit {
    let Some(familia) = familia(cara) else {
        return kit;
    };
    let t = &mut kit.ty;
    for estilo in [
        &mut t.ui,
        &mut t.ui_medium,
        &mut t.ui_compact,
        &mut t.small,
        &mut t.small_medium,
        &mut t.body,
        &mut t.body_medium,
        &mut t.text_small,
        &mut t.text_small_medium,
        &mut t.text_xsmall,
        &mut t.text_xsmall_medium,
    ] {
        *estilo = estilo.family(familia);
    }
    kit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transparencia::contraste;

    /// Todas las identidades, en claro y en oscuro, a todos los niveles, con foco y sin él.
    fn aspectos() -> impl Iterator<Item = (String, Tokens)> {
        Identidad::TODAS.into_iter().flat_map(|identidad| {
            [true, false].into_iter().flat_map(move |dark| {
                [0.0, 0.25, 0.5, DE_SERIE, 0.75, 1.0]
                    .into_iter()
                    .flat_map(move |nivel| {
                        [true, false].map(|activa| {
                            let aspecto = Aspecto {
                                nivel,
                                activa,
                                ..Aspecto::de(identidad, dark)
                            };
                            (
                                format!(
                                    "{identidad:?}, oscuro {dark}, nivel {nivel}, activa {activa}"
                                ),
                                Tokens::con(dark, Vista::default(), aspecto),
                            )
                        })
                    })
            })
        })
    }

    /// Escritorios de sobra: una rejilla de todo el cubo de color, no solo las esquinas.
    fn escritorios() -> impl Iterator<Item = [f32; 3]> {
        const PASOS: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
        PASOS.into_iter().flat_map(|r| {
            PASOS
                .into_iter()
                .flat_map(move |g| PASOS.map(|b| [r, g, b]))
        })
    }

    #[test]
    fn el_tema_elegido_gana_al_del_sistema() {
        assert!(kit(Tema::Oscuro, false, Vista::default()).dark);
        assert!(!kit(Tema::Claro, true, Vista::default()).dark);
        assert!(kit(Tema::Auto, true, Vista::default()).dark);
        for tema in Tema::ALL {
            assert_eq!(Tema::de_id(tema.id()), Some(tema));
        }
    }

    #[test]
    fn todo_texto_se_lee_sobre_las_superficies_opacas() {
        for (cual, tk) in aspectos() {
            for (i, fondo) in tk.bg.map(en_srgb).into_iter().enumerate() {
                for (j, tinta) in tk.tinta[..3].iter().enumerate() {
                    let c = contraste(*tinta, fondo);
                    assert!(
                        c >= 4.5,
                        "{cual}: tinta {} sobre bg {}: {c:.2}",
                        j + 1,
                        i + 1
                    );
                }
            }
            for (nombre, color) in [
                ("acento", tk.accent),
                ("bien", tk.ok),
                ("aviso", tk.warn),
                ("mal", tk.bad),
            ] {
                let c = contraste(color, en_srgb(tk.bg[2]));
                assert!(c >= 4.5, "{cual}: {nombre} sobre el panel: {c:.2}");
            }
            let c = contraste(Color::WHITE, en_srgb(tk.accent_fill));
            assert!(c >= 4.5, "{cual}: botón principal: {c:.2}");
            let c = contraste(Color::WHITE, en_srgb(relleno_mal()));
            assert!(c >= 4.5, "{cual}: botón que quita: {c:.2}");
        }
    }

    #[test]
    fn se_lee_con_cualquier_escritorio_detras() {
        for (cual, tk) in aspectos() {
            let r = tk.reparto();
            for color in escritorios() {
                for con_luz in [false, true] {
                    let mut ventana = sobre(tk.pagina(), r.escritorio(color));
                    if con_luz {
                        ventana = sobre(tk.brillo(), ventana);
                    }
                    let panel = sobre(tk.panel(), ventana);
                    let control = sobre(tk.fill[1], panel);
                    for (donde, tinta, fondo) in [
                        ("lateral", tk.tinta_ventana(), ventana),
                        ("lateral, elegida", tk.tinta[0], sobre(tk.fill[1], ventana)),
                        (
                            "barra, ayuda",
                            tk.tinta_ayuda(),
                            sobre(tk.relleno_campo(), ventana),
                        ),
                        (
                            "campo del panel, ayuda",
                            tk.tinta_ayuda(),
                            sobre(tk.relleno_campo(), panel),
                        ),
                        ("lateral, acento", tk.en_ventana(tk.accent), ventana),
                        ("lateral, bien", tk.en_ventana(tk.ok), ventana),
                        ("lateral, aviso", tk.en_ventana(tk.warn), ventana),
                        ("panel, principal", tk.tinta[0], control),
                        ("panel, elegida", tk.tinta[0], sobre(tk.fill[2], panel)),
                        ("panel, secundario", tk.tinta[1], control),
                        ("panel, detalle", tk.tinta[2], control),
                        ("panel, acento", tk.accent, panel),
                        ("panel, bien", tk.ok, panel),
                        ("panel, aviso", tk.warn, panel),
                        ("panel, mal", tk.bad, panel),
                    ] {
                        let c = contraste(tinta, fondo);
                        assert!(c >= 4.5, "{cual}: {donde} sobre {color:?}: {c:.2}");
                    }
                    for marca in [tk.accent, tk.ok, tk.warn, tk.bad] {
                        let c = contraste(marca, ventana);
                        assert!(
                            c >= 3.0,
                            "{cual}: marca del lateral sobre {color:?}: {c:.2}"
                        );
                    }
                }
            }
        }
    }

    /// Con «Reducir transparencia», en claro, el detalle de la fila elegida bajaba a 4,3, y en oscuro el de los cuadros, a
    /// 3,5; con «Aumentar contraste», el rojo, a 3,8.
    #[test]
    fn con_los_ajustes_de_vision_se_lee_todo_tambien_en_la_fila_elegida() {
        let vistas = [
            (
                "opaca",
                Vista {
                    opaca: true,
                    ..Vista::default()
                },
            ),
            (
                "contraste",
                Vista {
                    contraste: true,
                    ..Vista::default()
                },
            ),
        ];
        for (cual, tk) in aspectos() {
            for (que, vista) in vistas {
                let tk = Tokens::con(tk.dark, vista, tk.aspecto);
                assert_eq!(tk.velo(0.7), 1.0, "nada se apaga");
                let [_, media, detalle, _] = tk.tinta;
                for (nombre, color) in [
                    ("principal", tk.tinta[0]),
                    ("secundario", media),
                    ("detalle", detalle),
                    ("acento", tk.accent),
                    ("bien", tk.ok),
                    ("aviso", tk.warn),
                    ("mal", tk.bad),
                ] {
                    for peor in tk.bajo_el_panel() {
                        let c = peor.contraste(color);
                        assert!(c >= 4.5, "{cual}, {que}: {nombre}: {c:.2}");
                    }
                }
                // En los cuadros y los menús, que son de otra cara.
                let (cara, tk) = (tk.bajo_la_cara(), tk.sobre_vidrio());
                let [fuerte, media, detalle, _] = tk.tinta;
                for color in [fuerte, media, detalle, tk.accent, tk.ok, tk.warn, tk.bad] {
                    let c = cara.contraste(color);
                    assert!(c >= 4.5, "{cual}, {que}, en un cuadro: {color:?}: {c:.2}");
                }
            }
        }
    }

    #[test]
    fn casillas_y_opciones_se_distinguen_marcadas_y_sin_marcar() {
        for (cual, tk) in aspectos() {
            for (donde, tk) in [("panel", tk.clone()), ("vidrio", tk.sobre_vidrio())] {
                let kit = kit_de(&tk);
                let casilla = kit.metrics.checkbox.expect("casilla propia");
                let opcion = kit.metrics.radio_look.expect("opción propia");
                let interruptor = kit.metrics.switch_look.expect("interruptor propio");
                assert!(interruptor.track_border >= 1.0);
                let peor = if donde == "vidrio" {
                    tk.bajo_el_vidrio(&tk.tintas_de_vidrio())
                } else {
                    let [fondo, ..] = tk.bajo_el_panel();
                    fondo
                };
                for (que, color) in [
                    ("casilla vacía", casilla.unchecked_border.expect("borde")),
                    ("casilla marcada", casilla.fill),
                    ("opción vacía", opcion.unchecked_border.expect("borde")),
                    ("opción elegida", opcion.checked_fill.expect("relleno")),
                    ("interruptor apagado", interruptor.track_border_off),
                ] {
                    let c = peor.contraste(color);
                    assert!(c >= 3.0, "{cual}, {donde}: {que}: {c:.2}");
                }
                let c = contraste(casilla.mark, en_srgb(casilla.fill));
                assert!(c >= 3.0, "{cual}, {donde}: la marca: {c:.2}");
            }
        }
    }

    /// Distancia entre dos colores tal como se ven (OKLab).
    fn distancia(a: Color, b: Color) -> f32 {
        let lab = |c: Color| {
            let raiz = |x: f32, y: f32, z: f32| (x * c.r + y * c.g + z * c.b).cbrt();
            let l = raiz(0.412_221_46, 0.536_332_55, 0.051_445_995);
            let m = raiz(0.211_903_5, 0.680_699_5, 0.107_396_96);
            let s = raiz(0.088_302_46, 0.281_718_85, 0.629_978_7);
            [
                0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
                1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
                0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
            ]
        };
        let (a, b) = (lab(a), lab(b));
        (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
    }

    #[test]
    fn ir_bien_y_fallar_no_tienen_el_mismo_color_en_ningun_tema() {
        for (cual, tk) in aspectos() {
            // Muy transparentes, todas las tintas se aclaran y se acercan; ahí separan los trozos de la
            // barra, el icono y la frase.
            let (mal, atencion) = (distancia(tk.accent, tk.bad), distancia(tk.accent, tk.warn));
            assert!(mal >= 0.045, "{cual}: {mal:.3}");
            assert!(atencion >= 0.045, "{cual}, atención: {atencion:.3}");
        }
    }

    /// El agua de los iconos es su misma tinta, más clara: el trazo se tiene que separar de ella, y ella
    /// del fondo, sea cual sea el escritorio.
    #[test]
    fn el_agua_de_un_icono_no_ensucia_su_silueta() {
        let svg = crate::icons::LUPA.body;
        let tono = svg
            .split("opacity=\"")
            .nth(1)
            .and_then(|r| r.split('"').next());
        let tono: f32 = tono.and_then(|t| t.parse().ok()).expect("el tono del agua");
        let separacion = |a, b| {
            let [a, b] = [a, b].map(|c| crate::transparencia::luz(c) + 0.05);
            a.max(b) / a.min(b)
        };
        let mut peores = [[f32::MAX; 2]; 3];
        for (cual, tk) in aspectos() {
            let ventana = tk.ventanas();
            let panel = ventana.map(|v| sobre(tk.panel(), v));
            let elegida = ventana.map(|v| sobre(tk.sel_bg(), v));
            let estados = [tk.accent, tk.ok, tk.warn, tk.bad];
            let casos = [
                (0, vec![tk.tinta_ventana()], ventana),
                (0, vec![tk.tinta[0]], elegida),
                (0, tk.tinta[..3].to_vec(), panel),
                (1, estados.to_vec(), panel),
                (2, estados.to_vec(), ventana),
            ];
            for (clase, tintas, fondos) in casos {
                for (tinta, fondo) in tintas.iter().flat_map(|t| fondos.map(|f| (*t, f))) {
                    let agua = sobre(tinta.alpha(tono), fondo);
                    let nuevo = [contraste(tinta, agua), separacion(agua, fondo)];
                    for (peor, c) in peores[clase].iter_mut().zip(nuevo) {
                        assert!(c.is_finite(), "{cual}");
                        *peor = peor.min(c);
                    }
                }
            }
        }
        // Lo de siempre, lo que dice cómo va algo y eso mismo sobre la ventana, donde la tinta parte de 3:1.
        for ([trazo, agua], [minimo, se_ve]) in
            peores.iter().zip([[2.7, 1.4], [2.7, 1.25], [2.1, 1.0]])
        {
            assert!(*trazo >= minimo && *agua >= se_ve, "{peores:.2?}");
        }
    }

    #[test]
    fn la_jerarquia_del_texto_no_se_pierde_al_aclararlo() {
        for (cual, tk) in aspectos() {
            let [fondo, ..] = tk.bajo_el_panel();
            let [a, b, c] = [0, 1, 2].map(|i| fondo.contraste(tk.tinta[i]));
            assert!(a > b && b > c, "{cual}: {a:.2} {b:.2} {c:.2}");
        }
    }

    #[test]
    fn con_los_ajustes_del_sistema_nada_se_transparenta_y_todo_se_marca_mas() {
        for dark in [true, false] {
            let normal = Tokens::nuevo(dark);
            for vista in [
                Vista {
                    opaca: true,
                    contraste: false,
                },
                Vista {
                    opaca: false,
                    contraste: true,
                },
            ] {
                let tk = Tokens::para(dark, vista);
                let [arriba, abajo] = tk.vidrio();
                for color in [tk.pagina(), tk.panel(), tk.cristal(), arriba, abajo] {
                    assert_eq!(color.a, 1.0, "{vista:?}");
                }
            }
            let alto = Tokens::para(
                dark,
                Vista {
                    opaca: false,
                    contraste: true,
                },
            );
            // Cada una sobre lo suyo: el panel opaco y el de vidrio en su peor caso.
            let [vidrio, ..] = normal.bajo_el_panel();
            for i in 1..3 {
                assert!(
                    contraste(alto.tinta[i], en_srgb(alto.panel()))
                        > vidrio.contraste(normal.tinta[i]) * 1.2
                );
            }
            assert!(alto.line[0].a > normal.line[0].a * 3.0);
            assert!(
                contraste(alto.tinta[2], en_srgb(alto.bg[2])) >= 7.0,
                "oscuro {dark}"
            );
        }
    }

    #[test]
    fn con_aumentar_contraste_la_ayuda_de_los_campos_llega_a_7() {
        for identidad in Identidad::TODAS {
            for dark in [true, false] {
                let vista = Vista {
                    opaca: false,
                    contraste: true,
                };
                let tk = Tokens::con(dark, vista, Aspecto::de(identidad, dark));
                for fondo in [tk.pagina(), tk.panel(), tk.cara()] {
                    let campo = sobre(tk.relleno_campo(), en_srgb(fondo));
                    let c = contraste(tk.tinta_ayuda(), campo);
                    assert!(c >= 7.0, "{identidad:?}, oscuro {dark}: {c:.2}");
                }
            }
        }
    }

    #[test]
    fn el_kit_usa_las_superficies_de_la_app() {
        for dark in [true, false] {
            let tk = Tokens::nuevo(dark);
            let tema = if dark { Tema::Oscuro } else { Tema::Claro };
            let k = kit(tema, false, Vista::default());
            assert_eq!(k.c.bg_base, tk.panel());
            assert_eq!(k.c.bg_deep, tk.bg[1]);
            assert_eq!(k.radius.xl, tk.r_panel);
        }
    }
}
