//! Qué arregla cada fallo. De todo lo que se dice que va mal sale un botón, y es el que lo arregla: ninguno
//! se queda sin salida (`matriz.rs` lo comprueba con todas las combinaciones y todas las causas).

use std::path::{Path, PathBuf};

use undaload_engines::EngineKind;
use undaload_engines::manager::EnDisco;
use undaload_engines::salud::{self, CausaFallo};

use super::{Acceso, Que, Situacion, acceso, motivo, ofrece, opciones, situacion};
use crate::errores::Sujeto;
use crate::runtime::{self, Orden};
use crate::state::{Fila, State, Tono, Verificacion};

/// Lo que hace el botón «Arreglar» de cada caso, con el nombre de lo que hace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arreglo {
    /// El disco vuelve a estar, o la red: que lo compruebe ya y no cuando le toque.
    Comprobar(&'static str),
    /// Ver la carpeta en el Finder, para darle permiso.
    VerCarpeta(PathBuf),
    /// Volver a hacer su carpeta, y que siga.
    CrearCarpeta(PathBuf),
    /// Buscar otra copia de lo mismo.
    BuscarOtra(String),
    /// Que la app repase sus motores ahora.
    Motor,
    /// Pedirla de nuevo desde cero: lo que lleva no se puede leer.
    PedirDeNuevo,
}

impl Arreglo {
    pub fn nombre(&self) -> &'static str {
        match self {
            Self::Comprobar(nombre) => nombre,
            Self::VerCarpeta(_) => t!("Ver la carpeta"),
            Self::CrearCarpeta(_) => t!("Crear la carpeta y seguir"),
            Self::BuscarOtra(_) => t!("Buscar otra"),
            Self::Motor => t!("Arreglar"),
            Self::PedirDeNuevo => t!("Pedirla de nuevo"),
        }
    }
}

textos! { const YA_CONECTADO: &str = t!("Ya está conectado"); }
textos! { const PROBAR: &str = t!("Probar ahora"); }
textos! { const MIRAR: &str = t!("Mirar otra vez"); }

/// Por qué está parada o atascada, con tipo. Lo dice su motor; de lo que no, se lee en lo que se ha contado.
pub fn causa(s: &State, f: &Fila) -> Option<CausaFallo> {
    let dicho = motivo(s, f).filter(|m| !m.is_empty())?;
    let sabida = s.causas.get(&f.id).copied();
    Some(sabida.unwrap_or_else(|| CausaFallo::clasificar_texto(&dicho, None)))
}

/// Lo que la arregla, si no es ninguna de las órdenes que ya tiene por otro motivo.
pub fn arreglo(s: &State, f: &Fila) -> Option<Arreglo> {
    let de_disco = |falta: &EnDisco| match falta {
        EnDisco::SinDisco(_) => Some(Arreglo::Comprobar(*YA_CONECTADO)),
        EnDisco::SinPoderMirar(_) => Some(Arreglo::Comprobar(*MIRAR)),
        EnDisco::Falta | EnDisco::Buscando => None,
    };
    match situacion(s, f) {
        Situacion::Parada(_) | Situacion::Bajando => de_su_causa(s, f, causa(s, f)?),
        Situacion::SinArchivo(falta) | Situacion::SinNoticias(Some(falta)) => de_disco(&falta),
        Situacion::SuyaParada(_) => s.en_disco.get(&f.id).and_then(de_disco),
        Situacion::SinMotor(Some(_)) => Some(Arreglo::Motor),
        Situacion::ConMalware
        | Situacion::Suya { .. }
        | Situacion::SinNoticias(None)
        | Situacion::Ed2kApagado
        | Situacion::SinMotor(None)
        | Situacion::Comprobando
        | Situacion::EnCola(_)
        | Situacion::EnPausa
        | Situacion::Terminada => None,
    }
}

fn de_su_causa(s: &State, f: &Fila, causa: CausaFallo) -> Option<Arreglo> {
    let ruta = f.ruta.as_deref().filter(|r| !r.is_empty()).map(Path::new);
    let de_torrent = f.motor == EngineKind::Rqbit;
    // La suya, si la tiene, o la que la contiene.
    let carpeta = ruta.map(|r| {
        if de_torrent {
            r.to_owned()
        } else {
            r.parent().unwrap_or(r).to_owned()
        }
    });
    let otra = || crate::obra::consulta(&f.nombre, f.ruta.as_deref()).map(Arreglo::BuscarOtra);
    match causa {
        // Con «Hacer sitio», que ya está.
        CausaFallo::DiscoLleno => None,
        CausaFallo::VolumenDesconectado => Some(Arreglo::Comprobar(*YA_CONECTADO)),
        CausaFallo::RedCaida | CausaFallo::Servidor => Some(Arreglo::Comprobar(*PROBAR)),
        CausaFallo::CarpetaSoloLectura => {
            Some(carpeta.map_or(Arreglo::Comprobar(*PROBAR), Arreglo::VerCarpeta))
        }
        CausaFallo::CarpetaAusente => {
            Some(carpeta.map_or(Arreglo::Comprobar(*PROBAR), Arreglo::CrearCarpeta))
        }
        CausaFallo::AtascadoMetadatos | CausaFallo::AtascadoUltimoTrozo => {
            Some(otra().unwrap_or(Arreglo::Comprobar(*PROBAR)))
        }
        // aMule no sabe seguir con lo que no puede leer.
        CausaFallo::Otro if f.motor == EngineKind::Amule && no_se_lee(s, f) => {
            Some(Arreglo::PedirDeNuevo)
        }
        // Lo que va, pero mal, y no se sabe por qué: otra copia es lo único que lo cambia.
        CausaFallo::Otro if situacion(s, f) == Situacion::Bajando => {
            Some(otra().unwrap_or(Arreglo::Comprobar(*PROBAR)))
        }
        // La que se pedía ya no está. De lo de adultos no se busca: iría a las fuentes de todo.
        CausaFallo::Otro if se_ha_quitado(s, f) => {
            let de_adultos = s
                .paginas_del_fallo
                .get(&f.id)
                .is_some_and(|p| undaload_engines::video::web_de_adultos(p))
                || undaload_sources::rank::es_adulto(undaload_sources::Category::Otros, &f.nombre);
            otra().filter(|_| !de_adultos)
        }
        // Reintentar, otro enlace, la cuenta o su página: cada uno tiene ya su botón.
        CausaFallo::Otro => None,
    }
}

/// Se ha parado porque su disco no admite un archivo tan grande.
pub(crate) fn pide_otro_disco(s: &State, f: &Fila) -> bool {
    matches!(situacion(s, f), Situacion::Parada(m) if undaload_engines::fallos::pide_otro_disco(&m))
}

/// Es un vídeo, y su web lo ha retirado.
fn se_ha_quitado(s: &State, f: &Fila) -> bool {
    matches!(situacion(s, f), Situacion::Parada(m) if undaload_engines::video::ya_no_esta(&m))
}

fn no_se_lee(s: &State, f: &Fila) -> bool {
    let fase = s.ed2k.get(&f.id).and_then(|d| d.fase);
    fase == Some(undaload_engines::amule::FaseEd2k::Averiada)
}

/// El botón que arregla lo que se dice que va mal. Nada si no va mal nada: lo que espera, está en pausa o solo
/// informa no necesita salida.
pub fn salida(s: &State, f: &Fila) -> Option<Que> {
    let hay = opciones(s, f);
    let ofrecida = |que: Que| ofrece(&hay, que).map(|o| o.que);
    let primera = |cuales: &[Que]| cuales.iter().find_map(|q| ofrecida(*q));
    match situacion(s, f) {
        Situacion::ConMalware => primera(&[Que::Cuarentena, Que::Quitar]),
        // Si no es cosa de un disco, lo que queda es dejar de compartirlo.
        Situacion::SuyaParada(_) => primera(&[Que::Arreglar, Que::Quitar]),
        Situacion::SinArchivo(EnDisco::Buscando) | Situacion::SinNoticias(None) => None,
        Situacion::SinNoticias(Some(EnDisco::Buscando)) | Situacion::SinMotor(None) => None,
        Situacion::SinArchivo(_) => primera(&[Que::OtraVez, Que::Arreglar]),
        Situacion::SinNoticias(Some(_)) => primera(&[Que::Arreglar, Que::Marcha]),
        Situacion::Ed2kApagado => ofrecida(Que::Encender),
        Situacion::SinMotor(Some(_)) => ofrecida(Que::Arreglar),
        Situacion::Bajando => primera(&[Que::HacerSitio, Que::Arreglar]),
        // Ir a su página no hace que quepa.
        Situacion::Parada(_) if pide_otro_disco(s, f) => ofrecida(Que::Marcha),
        Situacion::Parada(_) if se_ha_quitado(s, f) => primera(&[Que::Arreglar, Que::Quitar]),
        Situacion::Parada(_) => {
            // Repetirlo con el mismo enlace no arregla nada.
            let caducada = s.caducadas.contains(&f.id).then_some(Que::OtroEnlace);
            let caducada = caducada.and_then(ofrecida);
            caducada.or_else(|| {
                primera(&[
                    Que::HacerSitio,
                    Que::Cuenta,
                    Que::Arreglar,
                    Que::Web,
                    Que::Marcha,
                ])
            })
        }
        Situacion::Terminada => del_analisis(s, f, &ofrecida),
        Situacion::Suya { .. }
        | Situacion::Comprobando
        | Situacion::EnCola(_)
        | Situacion::EnPausa => None,
    }
}

/// Lo que se hace con lo que el análisis no da por bueno. Repetirlo solo sirve si no llegó a mirarlo.
fn del_analisis(s: &State, f: &Fila, ofrecida: &impl Fn(Que) -> Option<Que>) -> Option<Que> {
    let repetir = || ofrecida(Que::Analizar).or_else(|| ofrecida(Que::Quitar));
    match s.verificaciones.get(&f.id)? {
        Verificacion::Analizando => None,
        Verificacion::Fallo(_) => repetir(),
        Verificacion::Hecha(r) => {
            // Al enseñarlo se explica antes qué se arriesga, con sus dos caminos.
            let ya_visto = !r.recuperados.is_empty()
                || !r.grandes.is_empty()
                || !r.dudosos.is_empty()
                || crate::opinion::alerta(s, &f.id);
            if ya_visto {
                return ofrecida(Que::Finder).or_else(repetir);
            }
            if acceso(s, f) != Acceso::Libre {
                return repetir();
            }
            // Limpio, pero con unas firmas de hace semanas.
            let viejas = super::en_corto(&Verificacion::Hecha(r.clone()), false).tinte
                == super::Tinte::Aviso;
            viejas.then(repetir).flatten()
        }
    }
}

/// ¿Conviene además tener a mano repetirla? Un límite se pasa solo, un permiso no avisa cuando se da y quien la
/// tenga puede volver. Los demás arreglos ya la repiten.
pub fn con_reintentar(s: &State, f: &Fila) -> bool {
    match salida(s, f) {
        Some(Que::Marcha | Que::Web) => true,
        Some(Que::Arreglar) => matches!(
            arreglo(s, f),
            Some(Arreglo::VerCarpeta(_) | Arreglo::BuscarOtra(_))
        ),
        _ => false,
    }
}

/// Hace lo que dice el botón.
pub(crate) fn arreglar(s: &mut State, f: &Fila, tx: &mut rune::Tx) {
    let Some(que) = arreglo(s, f) else { return };
    let id = f.id.clone();
    match que {
        Arreglo::Comprobar(_) => {
            s.entorno.volver_a_mirar();
            // Lo parado se pide otra vez; a lo que solo falta de su sitio basta con mirarlo.
            if matches!(situacion(s, f), Situacion::Parada(_) | Situacion::Bajando) {
                runtime::ordenar(s, Orden::Seguir, &id);
            }
            s.avisar(Tono::Bien, t!("Comprobándolo ahora"));
        }
        Arreglo::VerCarpeta(carpeta) => {
            crate::entregar::abrir_carpeta(s, &carpeta, tx);
        }
        Arreglo::CrearCarpeta(carpeta) => {
            // Si su disco no está no se crea en este: se dice.
            match salud::crear_carpeta_segura(&carpeta) {
                Ok(()) => {
                    runtime::ordenar(s, Orden::Seguir, &id);
                    s.avisar(Tono::Bien, t!("Carpeta creada: se sigue descargando"));
                }
                Err(e) => {
                    let motivo = undaload_engines::fallos::causa(&e);
                    s.avisar(
                        Tono::Mal(Sujeto::descarga(&id)),
                        tf!("No se pudo crear la carpeta: {motivo}"),
                    );
                }
            }
        }
        Arreglo::BuscarOtra(consulta) => runtime::buscar_otra(s, &consulta),
        Arreglo::Motor => {
            runtime::arreglar_ya(s);
            s.avisar(Tono::Bien, t!("Repasando lo que descarga"));
        }
        Arreglo::PedirDeNuevo => crate::torrents::pedir_de_nuevo(s, &id),
    }
}
