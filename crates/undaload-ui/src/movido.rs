//! Lo que la persona ha movido o borrado fuera de Undaload. Se dice cuál es, y desde el mismo aviso se busca en el Mac;
//! si no aparece, se vuelve a bajar o se busca otra copia.

use std::path::{Path, PathBuf};

use rune::Tx;
use undaload_engines::EngineKind;
use undaload_engines::manager::EnDisco;
use undaload_engines::salud;

use crate::errores::{Aviso, Lleva, Sujeto};
use crate::formato;
use crate::runtime::{self, Evento};
use crate::state::{State, Tono};
use crate::visor::{self, Cosa};

/// Los que se recuerdan: los avisos de antes ya no están.
const RECORDADOS: usize = 100;

/// Lo que se hace desde el aviso con uno que no está en su sitio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paso {
    /// Buscarlo en este Mac.
    Buscar,
    /// Abrirlo donde se ha encontrado.
    Abrir,
    /// Bajar otra vez la descarga de la que es.
    BajarOtraVez,
    /// Buscar otra copia en las fuentes.
    BuscarOtra,
}

impl Paso {
    /// Lo que pone en su botón, y su clave.
    pub(crate) fn boton(self) -> (&'static str, &'static str) {
        match self {
            Self::Buscar => (t!("Buscarlo en este Mac"), "aviso-buscarlo"),
            Self::Abrir => (t!("Abrirlo"), "aviso-abrirlo"),
            Self::BajarOtraVez => (t!("Descargar otra vez"), "aviso-otra-vez"),
            Self::BuscarOtra => (t!("Buscar otra"), "aviso-buscar-otra"),
        }
    }
}

/// Uno que no está donde se guardó.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Movido {
    numero: u32,
    /// Dónde estaba o, si ya se ha encontrado, dónde está.
    ruta: PathBuf,
    /// Si es de una descarga, de cuál.
    descarga: Option<String>,
    /// Cómo se nombra a la vista de cualquiera.
    nombre: String,
}

/// Los que han faltado, para que cada aviso sepa del suyo.
#[derive(Debug, Default)]
pub struct Movidos {
    hay: Vec<Movido>,
    ultimo: u32,
}

/// Dice que ya no está donde se guardó, cuál es, y ofrece buscarlo.
pub(crate) fn decir(s: &mut State, descarga: Option<&str>, ruta: &Path) {
    if let Some(disco) = salud::volumen_ausente(ruta) {
        return s.avisar_de(
            Tono::Mal(Sujeto::de_archivo(s, descarga, ruta)),
            t!("Su disco no está conectado"),
            &disco,
        );
    }
    let nombre = nombre_de(s, ruta);
    if undaload_engines::servidores::es_de_servidor(ruta) {
        return s.avisar(
            Tono::Mal(Sujeto::de_archivo(s, descarga, ruta)),
            t!("Ya no está donde se guardó"),
        );
    }
    // Está, y no se deja mirar.
    if !salud::ya_no_esta(ruta) {
        return s.avisar(
            Tono::Mal(Sujeto::de_archivo(s, descarga, ruta)),
            t!("macOS no ha dejado abrirlo"),
        );
    }
    let numero = apuntar(s, descarga, ruta, &nombre);
    avisar(
        s,
        Tono::Mal(Sujeto::de_archivo(s, descarga, ruta)),
        t!("Ya no está donde se guardó"),
        nombre,
        Some(Lleva::Movido(numero, Paso::Buscar)),
    );
}

/// Lo de adultos, sin su título: un aviso se ve desde cualquier pantalla.
fn nombre_de(s: &State, ruta: &Path) -> String {
    let suya = s.biblioteca.fichas.iter().find(|f| f.e.ruta == ruta);
    if suya.is_some_and(|f| f.adulta) {
        return t!("algo de Adultos").to_owned();
    }
    let nombre = ruta.file_name().unwrap_or_default().to_string_lossy();
    formato::titulo(&nombre)
}

fn avisar(s: &mut State, tono: Tono, texto: &str, detalle: String, lleva: Option<Lleva>) {
    s.poner_aviso(Aviso {
        texto: texto.to_owned(),
        detalle,
        tono,
        hasta: None,
        lleva,
    });
}

/// El mismo archivo lleva siempre el mismo número: dicho dos veces, es el mismo aviso.
fn apuntar(s: &mut State, descarga: Option<&str>, ruta: &Path, nombre: &str) -> u32 {
    let m = &mut s.movidos;
    if let Some(ya) = m.hay.iter().find(|x| x.ruta == ruta) {
        return ya.numero;
    }
    m.ultimo += 1;
    if m.hay.len() == RECORDADOS {
        m.hay.remove(0);
    }
    m.hay.push(Movido {
        numero: m.ultimo,
        ruta: ruta.to_owned(),
        descarga: descarga.map(str::to_owned),
        nombre: nombre.to_owned(),
    });
    m.ultimo
}

/// Hace lo que ofrece el aviso.
pub(crate) fn seguir(s: &mut State, numero: u32, paso: Paso, tx: &mut Tx) {
    let Some(m) = s.movidos.hay.iter().find(|m| m.numero == numero).cloned() else {
        return;
    };
    match paso {
        Paso::Buscar => buscar(s, m),
        Paso::Abrir => visor::abrir(s, Cosa::Suya(&m.ruta), tx),
        Paso::BajarOtraVez => {
            if let Some(id) = &m.descarga {
                crate::torrents::bajar_otra_vez(s, id);
            }
        }
        Paso::BuscarOtra => {
            if let Some(consulta) = consulta(&m) {
                runtime::buscar_otra(s, &consulta);
            }
        }
    }
}

fn buscar(s: &mut State, m: Movido) {
    s.avisar_de(Tono::Bien, t!("Buscándolo en este Mac"), &m.nombre);
    let suya = s.biblioteca.fichas.iter().find(|f| f.e.ruta == m.ruta);
    let tamano = suya.map(|f| f.e.tamano).filter(|t| *t > 0);
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let donde = undaload_engines::movido::buscar(m.ruta, tamano).await;
        buzon.enviar(Evento::Buscado(m.numero, donde));
    });
}

/// Ya se sabe si está en el Mac.
pub(crate) fn recibir(s: &mut State, numero: u32, donde: Option<PathBuf>) {
    let Some(i) = s.movidos.hay.iter().position(|m| m.numero == numero) else {
        return;
    };
    let m = s.movidos.hay[i].clone();
    let Some(nueva) = donde else {
        return sin_encontrar(s, m);
    };
    if let Some(id) = &m.descarga
        && let Some(carpeta) = carpeta_nueva(s, id, &m.ruta, &nueva)
    {
        // Lo comprueba con sus huellas, y lo que falta con ella también sigue.
        return crate::torrents::seguir_desde(s, id, carpeta);
    }
    let donde = formato::ruta_visible(nueva.parent().unwrap_or(&nueva));
    s.movidos.hay[i].ruta = nueva;
    let texto = tf!("Está en {donde}");
    let abrir = Some(Lleva::Movido(numero, Paso::Abrir));
    avisar(s, Tono::Bien, &texto, m.nombre, abrir);
}

fn sin_encontrar(s: &mut State, m: Movido) {
    let falta_entera =
        |id: &String| s.fila_por_id(id).is_some() && s.en_disco.get(id) == Some(&EnDisco::Falta);
    let paso = if m.descarga.as_ref().is_some_and(falta_entera) {
        Some(Paso::BajarOtraVez)
    } else {
        consulta(&m).map(|_| Paso::BuscarOtra)
    };
    let lleva = paso.map(|p| Lleva::Movido(m.numero, p));
    let texto = t!("No se ha encontrado en este Mac");
    let de = Sujeto::de_archivo(s, m.descarga.as_deref(), &m.ruta);
    avisar(s, Tono::Mal(de), texto, m.nombre, lleva);
}

fn consulta(m: &Movido) -> Option<String> {
    let nombre = m.ruta.file_name()?.to_string_lossy();
    crate::obra::consulta(&nombre, None)
}

/// La carpeta desde la que sigue una descarga si uno de sus archivos, que estaba en `antes`, está ahora en `nueva`. Nada si
/// lo de dentro ya no va en el mismo orden, o si no se sigue así.
fn carpeta_nueva(s: &State, id: &str, antes: &Path, nueva: &Path) -> Option<PathBuf> {
    let f = s
        .fila_por_id(id)
        .filter(|f| f.motor != EngineKind::Amule && !s.propias.contains(&f.id))?;
    let raiz = PathBuf::from(f.ruta.as_deref()?);
    let dentro = antes.strip_prefix(&raiz).ok()?;
    if dentro.as_os_str().is_empty() {
        return nueva.parent().map(Path::to_owned);
    }
    if !nueva.ends_with(dentro) {
        return None;
    }
    let raiz = nueva.ancestors().nth(dentro.components().count())?;
    // Un torrent sigue desde su carpeta; lo demás, desde la que la contiene.
    if f.motor == EngineKind::Rqbit {
        Some(raiz.to_owned())
    } else {
        raiz.parent().map(Path::to_owned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Fila, Pantalla};
    use undaload_engines::EstadoDescarga;
    use undaload_engines::store::Descarga;

    const ANTES: &str = "/tmp/undaload-no-esta/Metropolis.1927.1080p.mkv";

    fn con(motor: EngineKind, ruta: &str) -> State {
        let mut s = State::default();
        s.registro.push(Descarga {
            infohash: "aa".into(),
            nombre: "Metropolis.1927.1080p".into(),
            motor,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(9),
            ruta: Some(ruta.into()),
        });
        s
    }

    fn aviso(s: &State) -> (String, String, Option<Lleva>) {
        let a = s.aviso.clone().expect("un aviso");
        (a.texto, a.detalle, a.lleva)
    }

    /// El aviso dice cuál es, y su botón sirve hasta el final: se busca, y si no aparece se busca otra copia.
    #[test]
    fn se_dice_cual_es_y_que_hacer() {
        let mut s = State::default();
        decir(&mut s, None, Path::new(ANTES));
        let (texto, detalle, lleva) = aviso(&s);
        assert_eq!(texto, "Ya no está donde se guardó");
        assert!(detalle.contains("Metropolis"), "{detalle}");
        let Some(Lleva::Movido(n, Paso::Buscar)) = lleva else {
            panic!("{lleva:?}");
        };
        // Dicho otra vez, es el mismo.
        decir(&mut s, None, Path::new(ANTES));
        assert_eq!(aviso(&s).2, lleva);
        assert!(s.avisos_detras.is_empty());
        // En la lista de errores también se puede buscar.
        assert_eq!(s.por_leer.back().and_then(|p| p.lleva), lleva);

        s.cerrar_aviso();
        recibir(&mut s, n, None);
        let (texto, detalle, lleva) = aviso(&s);
        assert_eq!(texto, "No se ha encontrado en este Mac");
        assert!(detalle.contains("Metropolis"), "{detalle}");
        assert_eq!(lleva, Some(Lleva::Movido(n, Paso::BuscarOtra)));
        seguir(&mut s, n, Paso::BuscarOtra, &mut Tx::default());
        assert_eq!(s.pantalla, Pantalla::Buscar);
    }

    #[test]
    fn lo_encontrado_se_abre_desde_su_sitio_nuevo() {
        let mut s = State::default();
        decir(&mut s, None, Path::new(ANTES));
        s.cerrar_aviso();
        let nueva = Path::new("/tmp/undaload-cine/Metropolis.1927.1080p.mkv");
        recibir(&mut s, 1, Some(nueva.into()));
        let (texto, _, lleva) = aviso(&s);
        assert_eq!(texto, "Está en /tmp/undaload-cine");
        assert_eq!(lleva, Some(Lleva::Movido(1, Paso::Abrir)));
        assert_eq!(s.movidos.hay[0].ruta, nueva);
    }

    #[test]
    fn una_descarga_que_falta_entera_se_baja_otra_vez() {
        let mut s = con(EngineKind::Directa, ANTES);
        s.en_disco.insert("aa".into(), EnDisco::Falta);
        decir(&mut s, Some("aa"), Path::new(ANTES));
        s.cerrar_aviso();
        recibir(&mut s, 1, None);
        assert_eq!(aviso(&s).2, Some(Lleva::Movido(1, Paso::BajarOtraVez)));
    }

    /// Una descarga sigue desde la carpeta a la que se ha llevado, si dentro va todo igual.
    #[test]
    fn se_deduce_a_que_carpeta_se_ha_llevado() {
        let de = |motor, ruta: &str, antes: &str, nueva: &str| {
            let s = con(motor, ruta);
            assert!(s.fila_por_id("aa").is_some_and(|f: Fila| f.terminada()));
            carpeta_nueva(&s, "aa", Path::new(antes), Path::new(nueva))
        };
        let a = |r: &str| Some(PathBuf::from(r));
        let suelta = de(EngineKind::Directa, "/d/a.mkv", "/d/a.mkv", "/cine/a.mkv");
        assert_eq!(suelta, a("/cine"));
        let (vieja, nueva) = ("/d/Serie/T1/a.mkv", "/cine/Serie/T1/a.mkv");
        assert_eq!(
            de(EngineKind::Rqbit, "/d/Serie", vieja, nueva),
            a("/cine/Serie")
        );
        assert_eq!(
            de(EngineKind::Directa, "/d/Serie", vieja, nueva),
            a("/cine")
        );
        assert_eq!(
            de(EngineKind::Rqbit, "/d/Serie", vieja, "/cine/a.mkv"),
            None,
            "se ha sacado uno solo"
        );
        assert_eq!(
            de(EngineKind::Amule, "/d/a.mkv", "/d/a.mkv", "/c/a.mkv"),
            None
        );
    }
}
