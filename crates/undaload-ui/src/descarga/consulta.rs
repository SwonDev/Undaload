//! Lo que se escribe en el buscador de Descargas, con la misma gramática que la Biblioteca:
//! palabras, comillas, `-texto`, `|`, `estado:`, `tipo:`, `motor:`, `ext:` y `tamaño:>1gb`.

use std::path::Path;

use undaload_engines::{EngineKind, EstadoDescarga};

use crate::biblioteca::consulta::{RangoTamano, Trozo, es_orden, trozos};
use crate::biblioteca::{Clase, Lectura};
use crate::formato;
use crate::state::{Fila, Grupo};

/// Una consulta sobre Descargas: basta con que se cumpla una de sus alternativas, y de ella, todo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Consulta {
    alternativas: Vec<Vec<Condicion>>,
}

#[derive(Clone, Debug, PartialEq)]
struct Condicion {
    /// «-algo»: que no lo cumpla.
    no: bool,
    que: Que,
}

#[derive(Clone, Debug, PartialEq)]
enum EstadoFiltro {
    Bajando,
    Cola,
    Pausa,
    Error,
    Parada,
    Terminada,
    Falta,
    Suya,
    Comprobando,
    Malware,
    SinMotor,
}

#[derive(Clone, Debug, PartialEq)]
enum Que {
    Palabra(String),
    Estado(EstadoFiltro),
    Clase(Clase),
    Motor(EngineKind),
    Extension(String),
    Tamano(RangoTamano),
}

/// Lo que se mira de una descarga al filtrarla.
pub struct Mirada<'a> {
    pub f: &'a Fila,
    pub falta: bool,
    pub propia: bool,
    pub malware: bool,
}

impl Consulta {
    pub fn leer(texto: &str) -> Self {
        let trozos = trozos(texto);
        let mut alternativas = vec![Vec::new()];
        let mut i = 0;
        let con_ordenes = trozos.iter().any(es_orden);
        while i < trozos.len() {
            let t = &trozos[i];
            if !t.literal && (t.texto == "|" || con_ordenes && t.texto == "o") {
                alternativas.push(Vec::new());
                i += 1;
                continue;
            }
            let (no, resto) = match t.texto.strip_prefix('-') {
                Some(r) if !t.literal && !r.is_empty() => (true, r),
                _ => (false, t.texto.as_str()),
            };
            let (que, gasta) = if t.literal {
                (Some(Que::Palabra(resto.to_owned())), 1)
            } else {
                condicion(resto, &trozos[i + 1..])
            };
            if let (Some(ultima), Some(que)) = (alternativas.last_mut(), que) {
                ultima.push(Condicion { no, que });
            }
            i += gasta;
        }
        alternativas.retain(|a| !a.is_empty());
        Self { alternativas }
    }

    pub fn vacia(&self) -> bool {
        self.alternativas.is_empty()
    }

    pub fn cumple(&self, m: &Mirada<'_>) -> bool {
        self.vacia()
            || self
                .alternativas
                .iter()
                .any(|a| a.iter().all(|c| c.que.cumple(m) != c.no))
    }
}

fn condicion(palabra: &str, siguen: &[Trozo]) -> (Option<Que>, usize) {
    let mas = |n: usize| {
        siguen
            .get(n)
            .filter(|t| !t.literal)
            .map(|t| t.texto.as_str())
    };
    if let Some((campo, valor)) = palabra.split_once(':') {
        let (valor, gasta) = if valor.is_empty() {
            match siguen.first() {
                Some(t) => (t.texto.as_str(), 2),
                None => return (None, 1),
            }
        } else {
            (valor, 1)
        };
        if let Some(que) = de_campo(campo, valor) {
            return (Some(que), gasta);
        }
        return (Some(Que::Palabra(palabra.to_owned())), 1);
    }
    if let Some((op, cifra)) = palabra
        .strip_prefix(">=")
        .map(|c| (">=", c))
        .or_else(|| palabra.strip_prefix("<=").map(|c| ("<=", c)))
        .or_else(|| palabra.strip_prefix('>').map(|c| (">", c)))
        .or_else(|| palabra.strip_prefix('<').map(|c| ("<", c)))
    {
        let intentos = [
            (cifra.to_owned(), 1),
            (format!("{cifra}{}", mas(0).unwrap_or_default()), 2),
            (
                format!(
                    "{cifra}{}{}",
                    mas(0).unwrap_or_default(),
                    mas(1).unwrap_or_default()
                ),
                3,
            ),
        ];
        for (texto, gasta) in intentos {
            if gasta <= siguen.len() + 1
                && let Some(rango) = RangoTamano::leer(&format!("{op}{texto}"))
            {
                return (Some(Que::Tamano(rango)), gasta);
            }
        }
    }
    (Some(Que::Palabra(palabra.to_owned())), 1)
}

fn de_campo(campo: &str, valor: &str) -> Option<Que> {
    Some(match campo {
        "estado" => Que::Estado(match valor {
            "bajando" | "descargando" | "enmarcha" | "activa" | "activas" => EstadoFiltro::Bajando,
            "cola" | "encola" => EstadoFiltro::Cola,
            "pausa" | "pausada" | "pausadas" | "enpausa" => EstadoFiltro::Pausa,
            "error" | "errores" | "fallo" | "fallida" | "fallidas" => EstadoFiltro::Error,
            "parada" | "paradas" => EstadoFiltro::Parada,
            "terminada" | "terminadas" | "completada" | "completadas" | "hecha" | "hechas"
            | "lista" | "listas" => EstadoFiltro::Terminada,
            "falta" | "faltan" | "sinarchivo" => EstadoFiltro::Falta,
            "suya" | "suyas" | "propia" | "propias" | "compartiendo" => EstadoFiltro::Suya,
            "comprobando" => EstadoFiltro::Comprobando,
            "malware" => EstadoFiltro::Malware,
            "sinmotor" => EstadoFiltro::SinMotor,
            _ => return None,
        }),
        "tipo" | "clase" => Que::Clase(clase_de_valor(valor)?),
        "motor" => Que::Motor(match valor {
            "torrent" | "torrents" | "rqbit" | "magnet" | "bt" => EngineKind::Rqbit,
            "ed2k" | "amule" | "emule" => EngineKind::Amule,
            "directa" | "directo" | "web" | "http" | "https" => EngineKind::Directa,
            "video" | "videos" | "pagina" | "yt" => EngineKind::Video,
            _ => return None,
        }),
        "ext" | "extension" | "formato" => Que::Extension(valor.trim_start_matches('.').to_owned()),
        "tamaño" | "tamano" => Que::Tamano(RangoTamano::leer(valor)?),
        _ => return None,
    })
}

fn clase_de_valor(valor: &str) -> Option<Clase> {
    match valor {
        "audio" | "sonido" => Some(Clase::Musica),
        "app" | "apps" => Some(Clase::Programas),
        _ => Clase::TODAS
            .into_iter()
            .find(|c| c.id().starts_with(valor) && valor.len() > 2),
    }
}

fn clase_de_fila(f: &Fila) -> Clase {
    let por_nombre = Lectura::de(Path::new(&f.nombre), false, &[]).clase;
    if por_nombre != Clase::Otros {
        return por_nombre;
    }
    f.ruta.as_deref().map_or(Clase::Otros, |r| {
        Lectura::de(Path::new(r), false, &[]).clase
    })
}

fn tiene_extension(f: &Fila, ext: &str) -> bool {
    let coincide = |r: &Path| r.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext));
    f.ruta.as_deref().is_some_and(|r| coincide(Path::new(r))) || coincide(Path::new(&f.nombre))
}

impl Que {
    fn cumple(&self, m: &Mirada<'_>) -> bool {
        let f = m.f;
        match self {
            Self::Palabra(p) => {
                let suyo = formato::llano(&format!("{} {}", f.nombre, f.titulo()));
                suyo.contains(p.as_str())
            }
            Self::Estado(estado) => match estado {
                EstadoFiltro::Bajando => {
                    !f.terminada()
                        && f.viva
                        && !f.comprobando
                        && !m.malware
                        && f.estado == EstadoDescarga::Descargando
                }
                EstadoFiltro::Cola => {
                    !f.terminada()
                        && f.viva
                        && !f.comprobando
                        && !m.malware
                        && f.estado == EstadoDescarga::EnCola
                }
                EstadoFiltro::Pausa => {
                    !f.terminada()
                        && f.viva
                        && !f.comprobando
                        && !m.malware
                        && f.estado == EstadoDescarga::Pausada
                }
                EstadoFiltro::Error => {
                    (!f.terminada()
                        && f.viva
                        && !f.comprobando
                        && f.estado == EstadoDescarga::Error)
                        || m.malware
                }
                EstadoFiltro::Parada => Grupo::de(f) == Grupo::Paradas,
                EstadoFiltro::Terminada => f.terminada(),
                EstadoFiltro::Falta => m.falta,
                EstadoFiltro::Suya => m.propia,
                EstadoFiltro::Comprobando => !f.terminada() && f.viva && f.comprobando,
                EstadoFiltro::Malware => m.malware,
                EstadoFiltro::SinMotor => !f.terminada() && !f.viva,
            },
            Self::Clase(c) => clase_de_fila(f) == *c,
            Self::Motor(motor) => f.motor == *motor,
            Self::Extension(ext) => tiene_extension(f, ext),
            Self::Tamano(rango) => f.tamano.is_some_and(|t| rango.cumple(t)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fila(
        id: &str,
        nombre: &str,
        estado: EstadoDescarga,
        motor: EngineKind,
        tamano: Option<u64>,
    ) -> Fila {
        Fila {
            id: id.to_owned(),
            nombre: nombre.to_owned(),
            con_su_nombre: false,
            proyecto: None,
            dice: None,
            progreso: if estado == EstadoDescarga::Completada {
                100.0
            } else {
                40.0
            },
            estado,
            tamano,
            velocidad: None,
            subida: None,
            subido: None,
            pares: None,
            restante: None,
            comprobando: false,
            motor,
            ruta: None,
            viva: true,
            espera_turno: false,
        }
    }

    #[test]
    fn entiende_filtros_de_descargas() {
        let filas = [
            fila(
                "1",
                "Blade.Runner.1982.1080p.mkv",
                EstadoDescarga::Completada,
                EngineKind::Rqbit,
                Some(9_000_000_000),
            ),
            fila(
                "2",
                "Don Quijote.epub",
                EstadoDescarga::Completada,
                EngineKind::Amule,
                Some(2_000_000),
            ),
            fila(
                "3",
                "Falta la copia.mp4",
                EstadoDescarga::Descargando,
                EngineKind::Directa,
                Some(500_000_000),
            ),
            fila(
                "4",
                "Ubuntu.iso",
                EstadoDescarga::Error,
                EngineKind::Rqbit,
                Some(4_000_000_000),
            ),
            fila(
                "5",
                "Concierto.flac",
                EstadoDescarga::Pausada,
                EngineKind::Video,
                None,
            ),
        ];
        let salen = |texto: &str| -> Vec<&str> {
            let c = Consulta::leer(texto);
            filas
                .iter()
                .filter(|f| {
                    c.cumple(&Mirada {
                        f,
                        falta: f.id == "2",
                        propia: f.id == "5",
                        malware: f.id == "4",
                    })
                })
                .map(|f| f.id.as_str())
                .collect()
        };
        assert_eq!(salen(""), ["1", "2", "3", "4", "5"]);
        assert_eq!(salen("estado:terminada"), ["1", "2"]);
        assert_eq!(salen("estado:falta"), ["2"]);
        assert_eq!(salen("falta"), ["3"], "palabra suelta no se secuestra");
        assert_eq!(salen("estado:bajando"), ["3"]);
        assert_eq!(salen("estado:error"), ["4"]);
        assert_eq!(salen("estado:malware"), ["4"]);
        assert_eq!(salen("estado:suya"), ["5"]);
        assert_eq!(salen("tamaño:>1gb"), ["1", "4"]);
        assert_eq!(salen("tamano:>=4gb -ubuntu"), ["1"]);
        assert_eq!(salen(">1 GB"), ["1", "4"]);
        assert_eq!(salen("<10mb"), ["2"]);
        assert_eq!(salen("tipo:libro"), ["2"]);
        assert_eq!(salen("tipo:musica | ext:mkv"), ["1", "5"]);
        assert_eq!(salen("motor:ed2k o motor:directa"), ["2", "3"]);
        assert_eq!(salen("\"don quijote\""), ["2"]);
        assert_eq!(salen("nada:raro"), Vec::<&str>::new());
    }
}
