//! Las identidades de Undaload: cada una con sus neutros, su acento y sus aguas.
//!
//! **Para añadir otra** basta con una variante en [`Identidad`], su ficha en [`Identidad::ficha`]
//! y sus dos [`Semillas`] (oscura y clara). Todo lo demás sale de ahí: la muestra de Ajustes, la
//! transición, lo guardado y la prueba de contraste, que recorre todas.
//!
//! Las tintas de las semillas son las de fondos opacos. Sobre el vidrio las ajusta
//! [`crate::transparencia`] hasta que se leen con cualquier escritorio detrás.

use rune::Color;

pub mod deriva;
pub mod suyo;

/// Una identidad completa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Identidad {
    /// Verde azulado con un amanecer sobre el agua. La de siempre.
    #[default]
    Marea,
    /// Azul de gran profundidad con luz propia.
    Abisal,
    /// Atardecer cálido sobre el arrecife.
    Coral,
    /// Aguas someras de colores vivos.
    Arrecife,
    /// Noche polar: verdes que suben y se vuelven violeta.
    Aurora,
    /// Pétalos sobre el agua: rosas, melocotón y lavanda.
    Cerezo,
    /// Luz viva en aguas negras: magenta, violeta y cian.
    Medusa,
    /// Oro viejo sobre negro: lo que el mar deja en la orilla.
    Ambar,
    /// Papel, tinta azul y un sello rojo.
    Tinta,
    /// Sin color: grises y luz.
    Grafito,
}

/// Lo que la distingue, para guardarla y nombrarla.
struct Ficha {
    id: &'static str,
    nombre: &'static str,
    oscura: Semillas,
    clara: Semillas,
}

type Hex = u32;

/// Los colores de los que sale una apariencia.
#[derive(Clone, Copy)]
struct Semillas {
    /// De lo más hundido a lo más alto: campo, página, panel, tarjeta, tarjeta elevada, flotante.
    fondos: [Hex; 6],
    /// Tinte de la ventana y del panel sobre el escritorio.
    ventana: Hex,
    panel: Hex,
    /// Tinta de rellenos y líneas.
    lavado: Hex,
    /// Texto principal, secundario, de detalle y apagado.
    tintas: [Hex; 4],
    /// Cara de lo que flota.
    flotante: Hex,
    acento: Hex,
    /// Acento bajo texto blanco.
    relleno: Hex,
    /// Bien, atención, mal y en directo.
    estados: [Hex; 4],
    /// La ola, de izquierda a derecha.
    ola: [Hex; 4],
    /// Los puntos de la marca y del progreso.
    puntos: [Hex; 4],
    /// El haz del buscador y la onda al pulsar.
    haz: [Hex; 4],
    /// La curva de velocidad y las columnas de los días.
    curva: [Hex; 4],
}

/// Los colores de una identidad en claro o en oscuro, listos para usar y para mezclarse con otros.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paleta {
    pub fondos: [Color; 6],
    pub ventana: Color,
    pub panel: Color,
    pub lavado: Color,
    pub tintas: [Color; 4],
    pub flotante: Color,
    pub acento: Color,
    pub relleno: Color,
    pub estados: [Color; 4],
    pub ola: [Color; 4],
    pub puntos: [Color; 4],
    pub haz: [Color; 4],
    pub curva: [Color; 4],
}

const ESTADOS_OSCURO: [Hex; 4] = [0x3ecf8e, 0xf5a524, 0xff6166, 0xa86af4];
const ESTADOS_CLARO: [Hex; 4] = [0x1a7f4f, 0x955c04, 0xc43138, 0x7c45c8];

impl Identidad {
    /// Todas, en el orden en que se ofrecen.
    pub const TODAS: [Self; 10] = [
        Self::Marea,
        Self::Abisal,
        Self::Coral,
        Self::Arrecife,
        Self::Aurora,
        Self::Cerezo,
        Self::Medusa,
        Self::Ambar,
        Self::Tinta,
        Self::Grafito,
    ];

    fn ficha(self) -> &'static Ficha {
        match self {
            Self::Marea => &MAREA,
            Self::Abisal => &ABISAL,
            Self::Coral => &CORAL,
            Self::Arrecife => &ARRECIFE,
            Self::Aurora => &AURORA,
            Self::Cerezo => &CEREZO,
            Self::Medusa => &MEDUSA,
            Self::Ambar => &AMBAR,
            Self::Tinta => &TINTA,
            Self::Grafito => &GRAFITO,
        }
    }

    /// Nombre visible.
    pub fn nombre(self) -> &'static str {
        undaload_idioma::texto(self.ficha().nombre)
    }

    /// Identificador con que se guarda.
    pub fn id(self) -> &'static str {
        self.ficha().id
    }

    /// El color con que se la reconoce sobre claro y sobre oscuro, como se escribe en un dibujo.
    pub(crate) fn tinte(self) -> String {
        format!("#{:06x}", self.ficha().oscura.relleno)
    }

    /// La guardada con ese identificador.
    pub fn de_id(id: &str) -> Option<Self> {
        Self::TODAS.into_iter().find(|i| i.id() == id)
    }

    /// Sus colores en una apariencia.
    pub fn paleta(self, oscuro: bool) -> Paleta {
        let ficha = self.ficha();
        let s = if oscuro { ficha.oscura } else { ficha.clara };
        Paleta {
            fondos: s.fondos.map(hex),
            ventana: hex(s.ventana),
            panel: hex(s.panel),
            lavado: hex(s.lavado),
            tintas: s.tintas.map(hex),
            flotante: hex(s.flotante),
            acento: hex(s.acento),
            relleno: hex(s.relleno),
            estados: s.estados.map(hex),
            ola: s.ola.map(hex),
            puntos: s.puntos.map(hex),
            haz: s.haz.map(hex),
            curva: s.curva.map(hex),
        }
    }
}

impl Paleta {
    /// La paleta a medio camino hacia `otra`; en los extremos, exacta.
    pub fn hacia(&self, otra: &Self, t: f32) -> Self {
        if t <= 0.0 {
            return *self;
        }
        if t >= 1.0 {
            return *otra;
        }
        let m = |a: Color, b: Color| a.mix(b, t);
        fn varios<const N: usize>(
            a: &[Color; N],
            b: &[Color; N],
            m: impl Fn(Color, Color) -> Color,
        ) -> [Color; N] {
            std::array::from_fn(|i| m(a[i], b[i]))
        }
        Self {
            fondos: varios(&self.fondos, &otra.fondos, m),
            ventana: m(self.ventana, otra.ventana),
            panel: m(self.panel, otra.panel),
            lavado: m(self.lavado, otra.lavado),
            tintas: varios(&self.tintas, &otra.tintas, m),
            flotante: m(self.flotante, otra.flotante),
            acento: m(self.acento, otra.acento),
            relleno: m(self.relleno, otra.relleno),
            estados: varios(&self.estados, &otra.estados, m),
            ola: varios(&self.ola, &otra.ola, m),
            puntos: varios(&self.puntos, &otra.puntos, m),
            haz: varios(&self.haz, &otra.haz, m),
            curva: varios(&self.curva, &otra.curva, m),
        }
    }
}

fn hex(h: Hex) -> Color {
    let [_, r, g, b] = h.to_be_bytes();
    Color::srgb_u8(r, g, b)
}

const AMANECER: [Hex; 4] = [0xff8f8a, 0xb38cf2, 0x58a6f5, 0x4fe0cf];
const AMANECER_CLARO: [Hex; 4] = [0xe85d5a, 0x8a5cd6, 0x2b7fd9, 0x0b9a92];

static MAREA: Ficha = Ficha {
    id: "marea",
    nombre: "Marea",
    oscura: Semillas {
        fondos: [0x05080a, 0x070b0d, 0x0c1214, 0x131a1d, 0x192124, 0x1f282b],
        ventana: 0x0f161b,
        panel: 0x0e1417,
        lavado: 0xe2f6f4,
        tintas: [0xe9f0ef, 0x9dabac, 0x849395, 0x505c5e],
        flotante: 0x27313a,
        acento: 0x4fd8c9,
        relleno: 0x0b7a7c,
        estados: ESTADOS_OSCURO,
        ola: AMANECER,
        puntos: AMANECER,
        haz: AMANECER,
        curva: AMANECER,
    },
    clara: Semillas {
        fondos: [0xe6eceb, 0xeaefee, 0xfafcfb, 0xf3f7f6, 0xecf1f0, 0xffffff],
        ventana: 0xe2f0f3,
        panel: 0xfafcfb,
        lavado: 0x0e282e,
        tintas: [0x121f22, 0x47595c, 0x5c6d70, 0xa9b6b8],
        flotante: 0xffffff,
        acento: 0x087375,
        relleno: 0x0a7072,
        estados: ESTADOS_CLARO,
        ola: AMANECER_CLARO,
        puntos: AMANECER_CLARO,
        haz: AMANECER_CLARO,
        curva: AMANECER_CLARO,
    },
};

static ABISAL: Ficha = Ficha {
    id: "abisal",
    nombre: "Abisal",
    oscura: Semillas {
        fondos: [0x03050f, 0x050817, 0x0a0f24, 0x111733, 0x171e3f, 0x1d254a],
        ventana: 0x0c1230,
        panel: 0x0a1026,
        lavado: 0xd6e2ff,
        tintas: [0xe9edfd, 0x9fabd2, 0x8591bd, 0x4e5985],
        flotante: 0x222b57,
        acento: 0x8fa8ff,
        relleno: 0x4257d8,
        estados: [0x46d3a5, 0xf2ae3d, 0xff6b7d, 0xb68bff],
        ola: [0x5a34f0, 0x3b74ff, 0x1fc3ff, 0x9affea],
        puntos: [0x7d5cff, 0x4c86ff, 0x2bd0ff, 0xb4fff0],
        haz: [0x1fc3ff, 0x9affea, 0x7d5cff, 0x3b74ff],
        curva: [0x6a48ff, 0x3b74ff, 0x1fc3ff, 0x9affea],
    },
    clara: Semillas {
        fondos: [0xdfe4f4, 0xe6eaf7, 0xfafbff, 0xf1f4fd, 0xe8ecf9, 0xffffff],
        ventana: 0xdde5fb,
        panel: 0xfafbff,
        lavado: 0x121a42,
        tintas: [0x121938, 0x444e78, 0x58628c, 0xa7aecb],
        flotante: 0xffffff,
        acento: 0x3146c4,
        relleno: 0x3a4fd0,
        estados: [0x15784f, 0x905a05, 0xc22f45, 0x6f42cf],
        ola: [0x5836e0, 0x2c60e8, 0x0a8fd4, 0x0fa79c],
        puntos: [0x5836e0, 0x2c60e8, 0x0a8fd4, 0x0fa79c],
        haz: [0x0a8fd4, 0x0fa79c, 0x7a4cf0, 0x2c60e8],
        curva: [0x5836e0, 0x2c60e8, 0x0a8fd4, 0x0fa79c],
    },
};

static CORAL: Ficha = Ficha {
    id: "coral",
    nombre: "Coral",
    oscura: Semillas {
        fondos: [0x0d0707, 0x120a0a, 0x1b1111, 0x251818, 0x2e1f1f, 0x382727],
        ventana: 0x201314,
        panel: 0x191010,
        lavado: 0xffe8e2,
        tintas: [0xf8edea, 0xc0a9a6, 0xa78f8c, 0x6b5553],
        flotante: 0x412e2e,
        acento: 0xffb98f,
        relleno: 0xb8423a,
        estados: [0x5fcf8f, 0xf6b13c, 0xff6b74, 0xd98bf0],
        ola: [0xffd28a, 0xff9f6b, 0xff6f7d, 0xd673cf],
        puntos: [0xffdf9e, 0xffa97a, 0xff7a86, 0xe58adf],
        haz: [0xff9f6b, 0xffd28a, 0xff6f7d, 0xd673cf],
        curva: [0xd673cf, 0xff6f7d, 0xff9f6b, 0xffd28a],
    },
    clara: Semillas {
        fondos: [0xf0e4e0, 0xf5ebe7, 0xfffbfa, 0xfbf3f1, 0xf6ebe8, 0xffffff],
        ventana: 0xf9e8e2,
        panel: 0xfffbfa,
        lavado: 0x3e1610,
        tintas: [0x2a1512, 0x6a4b46, 0x7a5b56, 0xc4b0ac],
        flotante: 0xffffff,
        acento: 0x9a4020,
        relleno: 0xb8423a,
        estados: [0x1c7a48, 0x8f5a03, 0xbb2338, 0x9a3fb0],
        ola: [0xf0a02e, 0xf0703c, 0xe2475c, 0xac48a4],
        puntos: [0xe9962a, 0xe9683a, 0xdb4257, 0xa8449f],
        haz: [0xf0703c, 0xf0a02e, 0xe2475c, 0xac48a4],
        curva: [0xac48a4, 0xe2475c, 0xf0703c, 0xf0a02e],
    },
};

static ARRECIFE: Ficha = Ficha {
    id: "arrecife",
    nombre: "Arrecife",
    oscura: Semillas {
        fondos: [0x050b07, 0x070f0a, 0x0d1811, 0x14211a, 0x1a2921, 0x213229],
        ventana: 0x0f1d15,
        panel: 0x0c1711,
        lavado: 0xe6fbe4,
        tintas: [0xebf4ea, 0xa2b3a5, 0x88998b, 0x4f6054],
        flotante: 0x293d32,
        acento: 0xb2e35c,
        relleno: 0x3f7a1c,
        estados: [0x45d6a0, 0xf7b32b, 0xff6b7a, 0xf07ac8],
        ola: [0xffd84d, 0x7be36b, 0x1fd1b8, 0xff6fb5],
        puntos: [0xffe06a, 0x8fec7c, 0x35dcc4, 0xff84c2],
        haz: [0x1fd1b8, 0xffd84d, 0xff6fb5, 0x7be36b],
        curva: [0xff6fb5, 0xffd84d, 0x7be36b, 0x1fd1b8],
    },
    clara: Semillas {
        fondos: [0xe2ebdf, 0xe9f1e6, 0xfbfefa, 0xf3f8f1, 0xebf2e8, 0xffffff],
        ventana: 0xe2f3de,
        panel: 0xfbfefa,
        lavado: 0x12301c,
        tintas: [0x14201a, 0x46594d, 0x586b5f, 0xa9b8ae],
        flotante: 0xffffff,
        acento: 0x356b12,
        relleno: 0x3f7a1c,
        estados: [0x0f7a58, 0x8d5c00, 0xc22c44, 0xb03a86],
        ola: [0xdca400, 0x4faa2c, 0x0a9f8c, 0xe0488f],
        puntos: [0xd39c00, 0x48a127, 0x0a9684, 0xd84288],
        haz: [0x0a9f8c, 0xdca400, 0xe0488f, 0x4faa2c],
        curva: [0xe0488f, 0xdca400, 0x4faa2c, 0x0a9f8c],
    },
};

static GRAFITO: Ficha = Ficha {
    id: "grafito",
    nombre: "Grafito",
    oscura: Semillas {
        fondos: [0x080809, 0x0b0b0c, 0x131315, 0x1b1b1e, 0x222225, 0x2a2a2e],
        ventana: 0x17171a,
        panel: 0x121215,
        lavado: 0xffffff,
        tintas: [0xeeeef0, 0xa9a9af, 0x909096, 0x5a5a60],
        flotante: 0x333338,
        acento: 0xd3d5dc,
        relleno: 0x5c5f6b,
        estados: ESTADOS_OSCURO,
        ola: [0x5d6069, 0x8f929c, 0xc3c6cf, 0xf4f5f8],
        puntos: [0x7a7d87, 0xa3a6b0, 0xd0d2da, 0xffffff],
        haz: [0xf4f5f8, 0x8f929c, 0xc3c6cf, 0x5d6069],
        curva: [0x6d707a, 0x9a9da7, 0xc9ccd4, 0xf4f5f8],
    },
    clara: Semillas {
        fondos: [0xe6e6e8, 0xececee, 0xfcfcfd, 0xf5f5f6, 0xeeeeef, 0xffffff],
        ventana: 0xededf1,
        panel: 0xfcfcfd,
        lavado: 0x18181e,
        tintas: [0x1a1a1d, 0x54545a, 0x66666c, 0xb0b0b6],
        flotante: 0xffffff,
        acento: 0x3a3c45,
        relleno: 0x3f414b,
        estados: ESTADOS_CLARO,
        ola: [0x26272d, 0x4d4f58, 0x7a7d87, 0xa6a9b3],
        puntos: [0x26272d, 0x474952, 0x6d707a, 0x9396a0],
        haz: [0x26272d, 0x7a7d87, 0x4d4f58, 0xa6a9b3],
        curva: [0xa6a9b3, 0x7a7d87, 0x4d4f58, 0x26272d],
    },
};

static AURORA: Ficha = Ficha {
    id: "aurora",
    nombre: "Aurora",
    oscura: Semillas {
        fondos: [0x04090b, 0x060d10, 0x0b1518, 0x111e22, 0x17272b, 0x1e3035],
        ventana: 0x0c181d,
        panel: 0x0b1619,
        lavado: 0xdcfbea,
        tintas: [0xe8f5ef, 0x9bb3ad, 0x829b96, 0x4d625f],
        flotante: 0x23373d,
        acento: 0x7ef0a6,
        relleno: 0x1a7a4c,
        estados: [0x5fd39a, 0xf2b13f, 0xff6b74, 0xb98cff],
        ola: [0x3ef08a, 0x35d6b4, 0x6f8dff, 0xd06bff],
        puntos: [0x57f59b, 0x3fdcc0, 0x7f9aff, 0xda82ff],
        haz: [0x6f8dff, 0xd06bff, 0x3ef08a, 0x35d6b4],
        curva: [0xb765ff, 0x6f8dff, 0x35d6b4, 0x57f59b],
    },
    clara: Semillas {
        fondos: [0xe2ebe8, 0xe8f0ed, 0xfafdfb, 0xf2f7f5, 0xeaf2ef, 0xffffff],
        ventana: 0xddf0ea,
        panel: 0xfafdfb,
        lavado: 0x0d2a24,
        tintas: [0x10221e, 0x43594f, 0x566c63, 0xa6b8b1],
        flotante: 0xffffff,
        acento: 0x14703f,
        relleno: 0x17754a,
        estados: [0x147a48, 0x925a04, 0xc1303a, 0x7340cc],
        ola: [0x16a35a, 0x0c9488, 0x4a63e0, 0x9a3fd6],
        puntos: [0x16a35a, 0x0c9488, 0x4a63e0, 0x9a3fd6],
        haz: [0x4a63e0, 0x9a3fd6, 0x16a35a, 0x0c9488],
        curva: [0x9a3fd6, 0x4a63e0, 0x0c9488, 0x16a35a],
    },
};

static CEREZO: Ficha = Ficha {
    id: "cerezo",
    nombre: "Cerezo",
    oscura: Semillas {
        fondos: [0x0c070b, 0x110a10, 0x1a1118, 0x241822, 0x2d202b, 0x372835],
        ventana: 0x1c1119,
        panel: 0x1a1017,
        lavado: 0xffe4f0,
        tintas: [0xf7eaf1, 0xbfa4b2, 0xa78b9a, 0x6b5562],
        flotante: 0x3f2c3b,
        acento: 0xffa2d0,
        relleno: 0xb03a70,
        estados: [0x57cd96, 0xf0b04a, 0xff5434, 0xc08cff],
        ola: [0xffc2d9, 0xff8fb8, 0xe59bf0, 0xb7b4ff],
        puntos: [0xffcfe0, 0xff9cc1, 0xe9a8f3, 0xc3c0ff],
        haz: [0xffb38f, 0xff8fb8, 0xe59bf0, 0xffc2d9],
        curva: [0xb7b4ff, 0xe59bf0, 0xff8fb8, 0xffc7a8],
    },
    clara: Semillas {
        fondos: [0xf3e5ea, 0xf8ecf0, 0xfffbfc, 0xfcf3f6, 0xf8edf1, 0xffffff],
        ventana: 0xfbe4ec,
        panel: 0xfffbfc,
        lavado: 0x3a1428,
        tintas: [0x2b1420, 0x6b4757, 0x7a5666, 0xc4a9b5],
        flotante: 0xffffff,
        acento: 0xa82a62,
        relleno: 0xb03468,
        estados: [0x1d7a4d, 0x925a04, 0xbd2b2b, 0x7f42cc],
        ola: [0xf07aa6, 0xd9468a, 0xb04fc9, 0x7a68dd],
        puntos: [0xf07aa6, 0xd9468a, 0xb04fc9, 0x7a68dd],
        haz: [0xee8055, 0xd9468a, 0xb04fc9, 0xf07aa6],
        curva: [0x7a68dd, 0xb04fc9, 0xd9468a, 0xee8055],
    },
};

static MEDUSA: Ficha = Ficha {
    id: "medusa",
    nombre: "Medusa",
    oscura: Semillas {
        fondos: [0x07040f, 0x0a0616, 0x120c22, 0x1a122f, 0x22193c, 0x2b2049],
        ventana: 0x140c2a,
        panel: 0x110a22,
        lavado: 0xeadcff,
        tintas: [0xf2ecff, 0xb0a3d0, 0x988abb, 0x5c5080],
        flotante: 0x32255a,
        acento: 0xff7ae0,
        relleno: 0xa92c94,
        estados: [0x3fd8a8, 0xffb545, 0xff6a80, 0x8f9bff],
        ola: [0xff3fb4, 0xb14cff, 0x5a6bff, 0x25e6ff],
        puntos: [0xff5cc2, 0xbd65ff, 0x7080ff, 0x4deeff],
        haz: [0x25e6ff, 0x5a6bff, 0xb14cff, 0xff3fb4],
        curva: [0x5a6bff, 0xb14cff, 0xff3fb4, 0xffa6e8],
    },
    clara: Semillas {
        fondos: [0xe9e3f6, 0xefeafa, 0xfdfbff, 0xf6f2fd, 0xf0ebfa, 0xffffff],
        ventana: 0xebe2fc,
        panel: 0xfdfbff,
        lavado: 0x24104a,
        tintas: [0x1d1138, 0x54467a, 0x64568c, 0xb1a6cb],
        flotante: 0xffffff,
        acento: 0x9c1f88,
        relleno: 0xa52a91,
        estados: [0x12784f, 0x935a03, 0xc02c48, 0x5a47d2],
        ola: [0xd61f94, 0x8f35e0, 0x4752e6, 0x0a90b8],
        puntos: [0xd61f94, 0x8f35e0, 0x4752e6, 0x0a90b8],
        haz: [0x0a90b8, 0x4752e6, 0x8f35e0, 0xd61f94],
        curva: [0x4752e6, 0x8f35e0, 0xd61f94, 0xe65fb8],
    },
};

static AMBAR: Ficha = Ficha {
    id: "ambar",
    nombre: "Ámbar",
    oscura: Semillas {
        fondos: [0x080705, 0x0c0a07, 0x15120d, 0x1e1a14, 0x27221a, 0x302a21],
        ventana: 0x181410,
        panel: 0x15110c,
        lavado: 0xfff0d6,
        tintas: [0xf5eddf, 0xb8aa94, 0x9f917c, 0x645a4b],
        flotante: 0x3a3227,
        acento: 0xf4d08a,
        relleno: 0x85601a,
        estados: [0x5ecb8f, 0xff8433, 0xff5f7a, 0xb48cf0],
        ola: [0x9c6a2e, 0xd79a45, 0xf4cf86, 0xfff3d8],
        puntos: [0xb57f3c, 0xe0a855, 0xf7d797, 0xfff6e2],
        haz: [0xfff3d8, 0xf4cf86, 0xd79a45, 0xc9785a],
        curva: [0x9c6a2e, 0xd79a45, 0xf4cf86, 0xfff3d8],
    },
    clara: Semillas {
        fondos: [0xeee7da, 0xf3ede2, 0xfffdf8, 0xf9f5ec, 0xf4eee2, 0xffffff],
        ventana: 0xf6ecd8,
        panel: 0xfffdf8,
        lavado: 0x33240c,
        tintas: [0x261c0c, 0x5e503a, 0x6d5f48, 0xbbae98],
        flotante: 0xffffff,
        acento: 0x7d5406,
        relleno: 0x85600f,
        estados: [0x1c7a4b, 0xa34a06, 0xbf3030, 0x7443c4],
        ola: [0x6b4310, 0x9c6a17, 0xc98f2b, 0xe0b45c],
        puntos: [0x6b4310, 0x96640f, 0xbf8622, 0xd9a848],
        haz: [0xc98f2b, 0x9c6a17, 0x6b4310, 0xb0583a],
        curva: [0xe0b45c, 0xc98f2b, 0x9c6a17, 0x6b4310],
    },
};

static TINTA: Ficha = Ficha {
    id: "tinta",
    nombre: "Tinta",
    oscura: Semillas {
        fondos: [0x090a0e, 0x0d0f14, 0x15181f, 0x1d212a, 0x252a35, 0x2e3440],
        ventana: 0x161a22,
        panel: 0x14171e,
        lavado: 0xf4ecdc,
        tintas: [0xf2ecdf, 0xb4b2aa, 0x9f9e98, 0x5c5d60],
        flotante: 0x363d4b,
        acento: 0x9dbcf5,
        relleno: 0x3b5fae,
        estados: [0x58c993, 0xefad45, 0xff6f66, 0xb294f2],
        ola: [0x5273b8, 0x6f92dc, 0xa6c1f2, 0xff8a72],
        puntos: [0x5f80c4, 0x7c9de2, 0xb0c9f6, 0xff957e],
        haz: [0xff7f66, 0x93b3ee, 0x5478c2, 0xf2ecdf],
        curva: [0x5273b8, 0x6f92dc, 0xa6c1f2, 0xf2ecdf],
    },
    clara: Semillas {
        fondos: [0xe9e2d2, 0xefe9db, 0xfcf9f1, 0xf6f1e6, 0xf0eadc, 0xfffdf8],
        ventana: 0xefe7d5,
        panel: 0xfcf9f1,
        lavado: 0x1c2338,
        tintas: [0x191d2b, 0x4d4f59, 0x5e6068, 0xb3aea1],
        flotante: 0xfffdf8,
        acento: 0x2a4a96,
        relleno: 0x31519e,
        estados: [0x1a7345, 0x8f5705, 0xb82f28, 0x6e46bd],
        ola: [0x16244f, 0x2f4f9e, 0x6d8fd2, 0xd2402c],
        puntos: [0x16244f, 0x2f4f9e, 0x5e82c9, 0xd2402c],
        haz: [0xd2402c, 0x6d8fd2, 0x2f4f9e, 0x16244f],
        curva: [0x6d8fd2, 0x4166b4, 0x2f4f9e, 0x16244f],
    },
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_identidad_se_guarda_y_se_nombra() {
        for i in Identidad::TODAS {
            assert_eq!(Identidad::de_id(i.id()), Some(i));
            assert!(!i.nombre().is_empty());
        }
        assert_eq!(Identidad::de_id("otra"), None);
    }

    #[test]
    fn son_identidades_distintas_y_no_solo_otro_acento() {
        for oscuro in [true, false] {
            for (n, a) in Identidad::TODAS.iter().enumerate() {
                for b in &Identidad::TODAS[n + 1..] {
                    let (x, y) = (a.paleta(oscuro), b.paleta(oscuro));
                    let quienes = format!("{} y {}, oscuro {oscuro}", a.nombre(), b.nombre());
                    assert_ne!(x.acento, y.acento, "{quienes}");
                    assert_ne!(x.fondos, y.fondos, "{quienes}");
                    assert_ne!(x.tintas, y.tintas, "{quienes}");
                    for (p, q) in [
                        (x.ola, y.ola),
                        (x.puntos, y.puntos),
                        (x.haz, y.haz),
                        (x.curva, y.curva),
                    ] {
                        assert_ne!(p, q, "{quienes}");
                    }
                }
            }
        }
    }

    #[test]
    fn la_transicion_empieza_y_acaba_exacta() {
        let (a, b) = (
            Identidad::Marea.paleta(true),
            Identidad::Coral.paleta(false),
        );
        assert_eq!(a.hacia(&b, 0.0), a);
        assert_eq!(a.hacia(&b, 1.0), b);
        let medio = a.hacia(&b, 0.5);
        assert!(medio.fondos[1].r > a.fondos[1].r && medio.fondos[1].r < b.fondos[1].r);
    }
}
