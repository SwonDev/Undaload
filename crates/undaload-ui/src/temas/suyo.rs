//! Un tema de la persona: un archivo de texto con siete colores en claro, siete en oscuro y cinco mandos. Solo datos: nada
//! de lo que lleve se ejecuta ni se busca fuera.

use rune::Color;
use serde::{Deserialize, Serialize};

use super::Paleta;
use super::deriva::{self, Siete};

/// Cómo acaba su archivo.
pub const EXTENSION: &str = "tema";
/// Más no es un tema.
pub const TOPE: u64 = 16 * 1024;
/// La versión de lo que se escribe aquí.
const VERSION: u32 = 1;
const MAX_NOMBRE: usize = 32;

/// Con qué letra se escribe la app. Son las cuatro de macOS: no se admiten de fuera.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cara {
    #[default]
    Sistema,
    Redonda,
    /// Con remates, como un libro.
    Remates,
    /// Todas las letras del mismo ancho.
    Fija,
}

/// Lo que un tema cambia además del color. Lo que no diga se queda como en los de serie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mandos {
    /// Lo bravo que está el mar: por cuánto se multiplica lo de siempre.
    pub olas: f32,
    /// Lo deprisa que va. Nunca del todo quieto: para eso está «Agua viva» en Ajustes, que además deja de gastar.
    pub movimiento: f32,
    /// Cuánto se ve lo de detrás. Sin decirlo, lo que tenga puesto la persona.
    pub transparencia: Option<f32>,
    /// Por cuánto se multiplican las esquinas. A cero, rectas.
    pub esquinas: f32,
    pub letra: Cara,
}

impl Mandos {
    /// Los de los temas de serie.
    pub const DE_SERIE: Self = Self {
        olas: 1.0,
        movimiento: 1.0,
        transparencia: None,
        esquinas: 1.0,
        letra: Cara::Sistema,
    };
}

impl Default for Mandos {
    fn default() -> Self {
        Self::DE_SERIE
    }
}

/// El archivo, tal como se escribe. Lo que esta versión no conozca se deja estar.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Escrito {
    undaload: String,
    nombre: String,
    oscura: Colores,
    clara: Colores,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    olas: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    movimiento: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    transparencia: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    esquinas: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    letra: Option<Cara>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Colores {
    pagina: String,
    tinta: String,
    acento: String,
    aguas: [String; 4],
}

/// Uno de la persona, comprobado y con sus colores ya hechos.
#[derive(Clone, Debug, PartialEq)]
pub struct TemaSuyo {
    /// Con qué se guarda: el nombre de su archivo, sin lo de detrás.
    pub id: String,
    pub nombre: String,
    /// En claro y en oscuro.
    pub siete: [Siete; 2],
    pub mandos: Mandos,
    paletas: [Paleta; 2],
}

/// Por qué no vale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum No {
    /// No es un tema, o está a medias.
    NoSeEntiende(String),
    /// Lo ha escrito una versión de Undaload posterior a esta.
    DeOtraVersion,
    /// Esto no es un color.
    Color(String),
    SinNombre,
}

impl std::fmt::Display for No {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&match self {
            Self::NoSeEntiende(_) => t!("No es un tema de Undaload, o está a medias").to_owned(),
            Self::DeOtraVersion => {
                t!("Este tema pide una versión más nueva de Undaload. Actualiza Undaload y abre el tema otra vez")
                    .to_owned()
            }
            Self::Color(cual) => tf!("«{cual}» no es un color. Se escriben así: #0a7072"),
            Self::SinNombre => t!("Al tema le falta el nombre").to_owned(),
        })
    }
}

impl std::error::Error for No {}

impl TemaSuyo {
    /// Uno nuevo, con sus colores ya calculados.
    pub fn nuevo(id: &str, nombre: &str, siete: [Siete; 2], mandos: Mandos) -> Result<Self, No> {
        let [claro, oscuro] = siete.map(como_se_guarda);
        let nombre = presentable(nombre).ok_or(No::SinNombre)?;
        let entre = |v: f32, menos: f32, mas: f32, si_no: f32| {
            if v.is_finite() {
                v.clamp(menos, mas)
            } else {
                si_no
            }
        };
        Ok(Self {
            id: id.to_owned(),
            nombre,
            siete: [claro, oscuro],
            mandos: Mandos {
                olas: entre(mandos.olas, 0.0, 2.0, 1.0),
                movimiento: entre(mandos.movimiento, 0.15, 1.5, 1.0),
                transparencia: mandos
                    .transparencia
                    .filter(|t| t.is_finite())
                    .map(|t| t.clamp(0.0, 1.0)),
                esquinas: entre(mandos.esquinas, 0.0, 1.5, 1.0),
                letra: mandos.letra,
            },
            paletas: [deriva::paleta(&claro, false), deriva::paleta(&oscuro, true)],
        })
    }

    /// Lee uno de un archivo.
    pub fn leer(id: &str, texto: &str) -> Result<Self, No> {
        let e: Escrito =
            serde_json::from_str(texto).map_err(|e| No::NoSeEntiende(e.to_string()))?;
        let version = e
            .undaload
            .strip_prefix("tema ")
            .and_then(|v| v.trim().parse::<u32>().ok())
            .ok_or_else(|| No::NoSeEntiende(e.undaload.clone()))?;
        if version > VERSION {
            return Err(No::DeOtraVersion);
        }
        // En el archivo van de 0 a 1 y a la mitad están las de siempre, que es como se piensa en ellas.
        let doble = |v: Option<f32>| v.map_or(1.0, |v| v * 2.0);
        Self::nuevo(
            id,
            &e.nombre,
            [e.clara.leer()?, e.oscura.leer()?],
            Mandos {
                olas: doble(e.olas),
                movimiento: doble(e.movimiento).min(1.5),
                transparencia: e.transparencia,
                esquinas: e.esquinas.unwrap_or(1.0),
                letra: e.letra.unwrap_or_default(),
            },
        )
    }

    /// Cómo se escribe, para guardarlo y para pasárselo a otro.
    pub fn escribir(&self) -> String {
        let [claro, oscuro] = &self.siete;
        let m = &self.mandos;
        let redondo = |v: f32| (v * 100.0).round() / 100.0;
        let e = Escrito {
            undaload: format!("tema {VERSION}"),
            nombre: self.nombre.clone(),
            oscura: Colores::de(oscuro),
            clara: Colores::de(claro),
            olas: Some(redondo(m.olas / 2.0)),
            movimiento: Some(redondo(m.movimiento / 2.0)),
            transparencia: m.transparencia.map(redondo),
            esquinas: Some(redondo(m.esquinas)),
            letra: Some(m.letra),
        };
        let mut texto = serde_json::to_string_pretty(&e).expect("son textos y números");
        texto.push('\n');
        texto
    }

    pub fn paleta(&self, oscuro: bool) -> Paleta {
        self.paletas[usize::from(oscuro)]
    }
}

impl Colores {
    fn leer(&self) -> Result<Siete, No> {
        let uno = |c: &String| {
            // Solo `#rrggbb`: `rune::hex` admite además los cortos y los que se transparentan.
            let vale = c.len() == 7 && c.starts_with('#');
            vale.then(|| rune::hex(c))
                .flatten()
                .ok_or_else(|| No::Color(c.chars().take(12).collect()))
        };
        let [a, b, c, d] = &self.aguas;
        Ok(Siete {
            pagina: uno(&self.pagina)?,
            tinta: uno(&self.tinta)?,
            acento: uno(&self.acento)?,
            aguas: [uno(a)?, uno(b)?, uno(c)?, uno(d)?],
        })
    }

    fn de(s: &Siete) -> Self {
        Self {
            pagina: escrito(s.pagina),
            tinta: escrito(s.tinta),
            acento: escrito(s.acento),
            aguas: s.aguas.map(escrito),
        }
    }
}

/// Un color como va en el archivo: `#rrggbb`. Rune le pone detrás lo que se transparenta, y aquí ninguno lo hace.
pub fn escrito(c: Color) -> String {
    c.hex().chars().take(7).collect()
}

/// Los colores tal como van a volver del archivo. Uno calculado cae entre dos de los que se pueden escribir, y al cambiarle otra cosa
/// al tema parecía que también se había cambiado ese.
fn como_se_guarda(s: Siete) -> Siete {
    let uno = |c: Color| rune::hex(&escrito(c)).unwrap_or(c);
    Siete {
        pagina: uno(s.pagina),
        tinta: uno(s.tinta),
        acento: uno(s.acento),
        aguas: s.aguas.map(uno),
    }
}

/// El nombre como se va a leer: una línea, corta y sin signos que cambien el sentido de lo que hay al lado.
fn presentable(nombre: &str) -> Option<String> {
    let limpio: String = nombre
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !undaload_sistema::letras::no_se_dibuja(*c))
        .collect();
    let limpio = limpio.split_whitespace().collect::<Vec<_>>().join(" ");
    let corto: String = limpio.chars().take(MAX_NOMBRE).collect();
    let corto = corto.trim().to_owned();
    corto.chars().any(char::is_alphanumeric).then_some(corto)
}

/// El nombre que se le pone si otro ya se llama así: «Brasa», «Brasa 2».
pub fn nombre_libre<'a>(nombre: &str, hay: impl Iterator<Item = &'a str> + Clone) -> String {
    let igual = |a: &str, b: &str| crate::formato::llano(a) == crate::formato::llano(b);
    let libre = |n: &str| !hay.clone().any(|h| igual(h, n));
    if libre(nombre) {
        return nombre.to_owned();
    }
    (2..)
        .map(|i| format!("{nombre} {i}"))
        .find(|n| libre(n))
        .expect("no hay infinitos temas")
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOSQUE: &str = r##"{ "undaload": "tema 1", "nombre": "Bosque de noche",
      "oscura": { "pagina": "#0a120c", "tinta": "#e6efe2", "acento": "#9fd37a", "aguas": ["#c9a45a", "#6fae5c", "#2f8f7a", "#4b7fb0"] },
      "clara":  { "pagina": "#e3ecd8", "tinta": "#17241a", "acento": "#35691f", "aguas": ["#9a6f1c", "#4a8a35", "#1f7a68", "#2f6796"] },
      "olas": 0.35, "movimiento": 0.6, "transparencia": 0.5, "esquinas": 1.0, "letra": "sistema" }"##;

    #[test]
    fn se_lee_se_escribe_y_se_vuelve_a_leer_igual() {
        let t = TemaSuyo::leer("bosque", BOSQUE).expect("vale");
        assert_eq!(t.nombre, "Bosque de noche");
        assert_eq!(t.mandos.olas, 0.7);
        assert_eq!(t.mandos.transparencia, Some(0.5));
        assert!(t.escribir().contains("\"#0a120c\""), "{}", t.escribir());
        assert_eq!(TemaSuyo::leer("bosque", &t.escribir()).as_ref(), Ok(&t));
    }

    #[test]
    fn un_color_calculado_es_el_mismo_al_volver_del_archivo() {
        let [mut claro, oscuro] = TemaSuyo::leer("b", BOSQUE).expect("vale").siete;
        claro.pagina = Color::from_oklab_mapped([0.93, -0.021_37, 0.029_11, 1.0]);
        let t = TemaSuyo::nuevo("b", "Bosque", [claro, oscuro], Mandos::DE_SERIE).expect("vale");
        assert_eq!(TemaSuyo::leer("b", &t.escribir()).as_ref(), Ok(&t));
    }

    #[test]
    fn lo_que_no_dice_va_como_en_los_de_serie_y_lo_que_no_se_conoce_no_estorba() {
        let mut v: serde_json::Value = serde_json::from_str(BOSQUE).unwrap();
        let o = v.as_object_mut().unwrap();
        for k in ["olas", "movimiento", "transparencia", "esquinas", "letra"] {
            o.remove(k);
        }
        o.insert("sonido".into(), "lluvia".into());
        let t = TemaSuyo::leer("b", &v.to_string()).expect("vale");
        assert_eq!(t.mandos, Mandos::DE_SERIE);
    }

    #[test]
    fn lo_que_no_vale_dice_por_que() {
        let con = |de: &str, a: &str| TemaSuyo::leer("b", &BOSQUE.replace(de, a));
        assert_eq!(con("#0a120c", "#8a9baw"), Err(No::Color("#8a9baw".into())));
        assert_eq!(con("#0a120c", "#abc"), Err(No::Color("#abc".into())));
        assert_eq!(con("tema 1", "tema 2"), Err(No::DeOtraVersion));
        assert_eq!(con("Bosque de noche", " \u{202e} "), Err(No::SinNombre));
        for roto in ["", "{}", "[]", &BOSQUE[..200], "hola"] {
            assert!(matches!(
                TemaSuyo::leer("b", roto),
                Err(No::NoSeEntiende(_))
            ));
        }
    }

    #[test]
    fn un_nombre_no_puede_escribir_en_otra_linea_ni_al_reves() {
        let t = TemaSuyo::leer(
            "b",
            &BOSQUE.replace(
                "Bosque de noche",
                "Bosque\\n\\u202Ede   noche y muchas palabras más",
            ),
        )
        .expect("vale");
        assert_eq!(t.nombre, "Bosque de noche y muchas palabra");
    }

    #[test]
    fn dos_no_se_llaman_igual() {
        let hay = ["Brasa", "Ámbar", "brasa 2"];
        assert_eq!(nombre_libre("BRASA", hay.into_iter()), "BRASA 3");
        assert_eq!(nombre_libre("ambar", hay.into_iter()), "ambar 2");
        assert_eq!(nombre_libre("Rescoldo", hay.into_iter()), "Rescoldo");
    }
}
