//! Qué le pasa a una descarga, cómo se dice y qué se puede hacer con ella. Se decide aquí y en ningún otro
//! sitio: la fila, la ficha, el botón derecho, los resultados, los atajos, la barra de menús, la Vista
//! rápida, arrastrar, el asistente y VoiceOver lo preguntan aquí. Las vistas solo pintan.

use std::path::{Path, PathBuf};

pub mod consulta;

use rune::Icon;
use undaload_engines::amule::FaseEd2k;
use undaload_engines::explicacion::{Suerte, explicar};
use undaload_engines::manager::EnDisco;
use undaload_engines::politica::TipoArchivo;
use undaload_engines::{EngineKind, EstadoDescarga, instalar, libros, salud, video};

use crate::biblioteca::{self, Donde, Ficha};
use crate::formato;
use crate::icons;
use crate::programas::visto::{self, Seguir};
use crate::reproduccion::{self, Clase};
use crate::runtime::{self, Orden};
use crate::state::{Fila, Resultado, State, Verificacion};
use crate::visor::{self, Con, Cosa, Especie};

/// Días a partir de los cuales unas firmas de virus se dan por viejas.
const FIRMAS_VIEJAS: u64 = 7;
const DIA: u64 = 24 * 60 * 60;

/// Lo que le pasa, una sola cosa: la que más importa.
#[derive(Clone, Debug, PartialEq)]
pub enum Situacion {
    /// El análisis encontró malware, esté como esté.
    ConMalware,
    /// Es de la persona, que la comparte o la ha dejado parada.
    Suya {
        /// Ahora mismo la puede recibir otro.
        se_comparte: bool,
    },
    /// Es de la persona y ya no es lo que publicó, o no está: por qué.
    SuyaParada(String),
    /// Terminó y su archivo no está a la vista.
    SinArchivo(EnDisco),
    /// aMule no la tiene en su lista, y qué se sabe de su archivo.
    SinNoticias(Option<EnDisco>),
    /// eD2k está apagado y no había terminado.
    Ed2kApagado,
    /// Su motor no contesta: por qué, si lo ha dicho.
    SinMotor(Option<String>),
    /// Se revisa lo que ya hay en el disco.
    Comprobando,
    /// Entra, o busca de dónde.
    Bajando,
    /// Espera a que acabe otra.
    EnCola(Turno),
    /// La paró alguien.
    EnPausa,
    /// No puede seguir: por qué.
    Parada(String),
    /// Entera y en su sitio.
    Terminada,
}

/// A qué espera una que está en cola.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turno {
    /// Es la siguiente.
    Siguiente,
    /// Hay otras delante.
    Detras,
    /// Las descargas de una web y los vídeos van de pocos en pocos: a que acabe uno de esos.
    DeSuMotor,
    /// A la hora a la que se baja.
    OtraHora,
}

/// Si se ofrece llegar al archivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acceso {
    /// Sin preguntar nada.
    Libre,
    /// No se pudo mirar entero: antes de enseñarlo se explica y se ofrece repetir el análisis.
    ConCuidado,
    /// Aún se está mirando, trae malware o no está.
    No,
}

/// Qué le pasa a `f`.
pub fn situacion(s: &State, f: &Fila) -> Situacion {
    if reproduccion::con_malware(s, &f.id) {
        return Situacion::ConMalware;
    }
    let falta = s.en_disco.get(&f.id);
    if s.propias.contains(&f.id) {
        return suya(s, f, falta);
    }
    if f.terminada() {
        // Sin saber cuál es su archivo, lo que se analizó pudo ser otro.
        let sin_saber = f.motor == EngineKind::Amule && f.ruta.is_none();
        return match falta {
            Some(falta) => Situacion::SinArchivo(falta.clone()),
            None if sin_saber => Situacion::SinArchivo(EnDisco::Buscando),
            None => Situacion::Terminada,
        };
    }
    if !f.viva {
        return match f.motor {
            EngineKind::Amule if runtime::ed2k_apagado(s) => Situacion::Ed2kApagado,
            EngineKind::Amule => Situacion::SinNoticias(falta.cloned()),
            _ => Situacion::SinMotor(por_que_no_contesta(s, f)),
        };
    }
    if f.comprobando {
        return Situacion::Comprobando;
    }
    match f.estado {
        EstadoDescarga::Descargando => Situacion::Bajando,
        EstadoDescarga::EnCola => Situacion::EnCola(match s.cola.iter().position(|h| *h == f.id) {
            _ if s.fuera_de_hora => Turno::OtraHora,
            Some(0) => Turno::Siguiente,
            None if matches!(f.motor, EngineKind::Directa | EngineKind::Video) => Turno::DeSuMotor,
            _ => Turno::Detras,
        }),
        EstadoDescarga::Error => {
            Situacion::Parada(motivo(s, f).unwrap_or_else(|| {
                t!("Se ha parado sin decir por qué. Pulsa Reintentar").to_owned()
            }))
        }
        EstadoDescarga::Pausada | EstadoDescarga::Completada => Situacion::EnPausa,
    }
}

fn suya(s: &State, f: &Fila, falta: Option<&EnDisco>) -> Situacion {
    let no_esta = match falta {
        Some(EnDisco::SinDisco(disco)) => Some(tf!(
            "Es tuyo. Conecta el disco «{disco}» para volver a compartirlo"
        )),
        Some(EnDisco::SinPoderMirar(causa)) => Some(sin_poder_mirar(causa)),
        Some(EnDisco::Falta) => Some(
            t!("Es tuyo, y ya no está donde lo compartías. Devuélvelo a su sitio o deja de compartirlo")
                .to_owned(),
        ),
        Some(EnDisco::Buscando) | None => None,
    };
    if let Some(no_esta) = no_esta {
        return Situacion::SuyaParada(no_esta);
    }
    if f.terminada() {
        return Situacion::Suya {
            se_comparte: f.viva && f.estado == EstadoDescarga::Completada,
        };
    }
    if !f.viva {
        return Situacion::SinMotor(por_que_no_contesta(s, f));
    }
    if f.comprobando {
        return Situacion::Comprobando;
    }
    Situacion::SuyaParada(
        motivo(s, f).unwrap_or_else(|| {
            t!("Ha cambiado desde que lo compartes y ya no se comparte").to_owned()
        }),
    )
}

fn motivo(s: &State, f: &Fila) -> Option<String> {
    let motivo = s.motivos.get(&f.id)?;
    // El número del servidor no le dice nada a nadie, y lo que hay que hacer es lo mismo.
    if s.caducadas.contains(&f.id)
        && let Some(codigo) = salud::codigo_en(motivo)
    {
        let sin_numero = if no_lo_tiene(codigo) {
            t!("El archivo no está en ese enlace")
        } else {
            t!("El servidor no deja descargar con ese enlace")
        };
        return Some(sin_numero.to_owned());
    }
    Some(motivo.clone())
}

/// Con ese código un servidor dice que ahí no hay nada; con los demás, que no lo da.
const fn no_lo_tiene(codigo: u16) -> bool {
    matches!(codigo, 404 | 410)
}

/// Qué pasa con el enlace de una que necesita otro, en dos palabras.
fn que_le_pasa_al_enlace(s: &State, f: &Fila) -> &'static str {
    match s.motivos.get(&f.id).and_then(|m| salud::codigo_en(m)) {
        Some(codigo) if no_lo_tiene(codigo) => t!("No está"),
        Some(_) => t!("Sin acceso"),
        None => t!("Otro enlace"),
    }
}

/// ¿Se sabe ya que ese vídeo no está en su web? Por su descarga, o porque se ha querido ver.
pub fn ya_no_esta(s: &State, r: &Resultado) -> bool {
    use video::ya_no_esta as quitado;
    crate::consultor::pagina_de_video(&r.hit).is_some_and(|pagina| {
        s.retirados.contains(pagina)
            || s.descarga_de(r)
                .is_some_and(|f| matches!(situacion(s, &f), Situacion::Parada(m) if quitado(&m)))
    })
}

/// En qué punto está lo que propone el asistente, si ya se ha pedido o no se puede.
pub fn en_que_quedo(s: &State, r: &Resultado) -> Option<String> {
    if ya_no_esta(s, r) {
        return Some(video::YA_NO_ESTA.to_owned());
    }
    match s.descarga_de(r) {
        Some(f) if f.terminada() => Some(t!("Ya lo tienes").to_owned()),
        Some(f) => Some(match situacion(s, &f) {
            Situacion::Parada(motivo) => motivo,
            _ => t!("Descargando").to_owned(),
        }),
        None => s
            .altas
            .get(&r.clave())
            .is_some_and(|a| a.fallo.is_none())
            .then(|| t!("Empezando").to_owned()),
    }
}

fn por_que_no_contesta(s: &State, f: &Fila) -> Option<String> {
    s.fallos_motor
        .iter()
        .find(|(motor, _)| *motor == f.motor)
        .map(|(_, motivo)| formato::mayuscula(motivo))
}

pub fn sin_poder_mirar(causa: &str) -> String {
    tf!("No se ha podido comprobar su archivo: {causa}")
}

/// Lo que dice un análisis de si se puede llegar al archivo.
pub fn de_analisis(v: Option<&Verificacion>) -> Acceso {
    match v {
        None | Some(Verificacion::Analizando) => Acceso::No,
        Some(Verificacion::Fallo(_)) => Acceso::ConCuidado,
        Some(Verificacion::Hecha(r)) if !r.sin_aislar.is_empty() || !r.aislados.is_empty() => {
            Acceso::No
        }
        Some(Verificacion::Hecha(r))
            if r.parcial
                || !r.dudosos.is_empty()
                || !r.recuperados.is_empty()
                || !r.sin_analizar.is_empty() =>
        {
            Acceso::ConCuidado
        }
        Some(Verificacion::Hecha(_)) => Acceso::Libre,
    }
}

/// ¿Salió bien el análisis?
pub fn es_limpia(v: &Verificacion) -> bool {
    de_analisis(Some(v)) == Acceso::Libre
}

/// Si se puede llegar a lo que hay de una descarga.
pub fn acceso(s: &State, f: &Fila) -> Acceso {
    match situacion(s, f) {
        Situacion::ConMalware | Situacion::SinArchivo(_) => Acceso::No,
        Situacion::Suya { .. } => Acceso::Libre,
        // Si ha cambiado, sigue siendo suyo y está donde lo dejó.
        Situacion::SuyaParada(_) => {
            if s.en_disco.contains_key(&f.id) {
                Acceso::No
            } else {
                Acceso::Libre
            }
        }
        Situacion::Terminada => crate::opinion::escalar_acceso(
            de_analisis(s.verificaciones.get(&f.id)),
            s.opiniones.get(&f.id),
        ),
        // Lo que lleva bajado se puede enseñar: aún no se ha analizado porque no está entero.
        _ => match s.verificaciones.get(&f.id) {
            None => Acceso::Libre,
            v => crate::opinion::escalar_acceso(de_analisis(v), s.opiniones.get(&f.id)),
        },
    }
}

/// Como [`acceso`], para trabajar con ella: lo que no está entero o no se ha analizado, espera.
pub fn acceso_para_trabajar(s: &State, f: &Fila) -> Acceso {
    if f.terminada() || s.propias.contains(&f.id) {
        acceso(s, f)
    } else {
        crate::opinion::escalar_acceso(
            de_analisis(s.verificaciones.get(&f.id)),
            s.opiniones.get(&f.id),
        )
    }
}

/// Como [`acceso_para_trabajar`], para uno de sus archivos. De una que trae miles, a los que ya han salido limpios se
/// llega sin esperar a los demás.
pub fn acceso_de(s: &State, f: &Fila, ruta: &Path) -> Acceso {
    let entera = acceso_para_trabajar(s, f);
    if entera == Acceso::Libre {
        return entera;
    }
    let limpio = s.por_tandas.get(&f.id).is_some_and(|t| {
        let suya = f.ruta.as_deref();
        let nombre = suya.and_then(|r| ruta.strip_prefix(r).ok()?.to_str());
        !t.malware && nombre.is_some_and(|n| t.limpios.contains(n))
    });
    // Lo que no está, o tiene malware en algún sitio, sigue sin poder abrirse.
    if limpio && matches!(situacion(s, f), Situacion::Terminada) {
        Acceso::Libre
    } else {
        entera
    }
}

/// Como [`acceso`], para uno de sus archivos: lo que aún baja se puede ver.
pub fn acceso_de_visto(s: &State, f: &Fila, ruta: &Path) -> Acceso {
    match acceso_de(s, f, ruta) {
        Acceso::Libre => Acceso::Libre,
        _ => acceso(s, f),
    }
}

/// «4.000 de 20.000», si se está analizando una de muchos archivos.
pub fn por_donde_va(s: &State, id: &str) -> Option<String> {
    let t = s.por_tandas.get(id)?;
    (s.verificaciones.get(id) == Some(&Verificacion::Analizando)).then(|| {
        let n = |n: usize| formato::cantidad(n as u64);
        tf!("{} de {}", n(t.mirados), n(t.esperados))
    })
}

/// De qué color va lo que se dice, y con qué dibujo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tinte {
    /// Un dato más.
    Dato,
    /// Se está haciendo ahora.
    EnMarcha,
    /// Ha salido bien.
    Bien,
    /// Conviene leerlo.
    Aviso,
    /// Espera a algo de fuera.
    Atasco,
    /// Ha salido mal.
    Mal,
}

/// Una cosa que se dice de ella.
#[derive(Clone, Debug)]
pub struct Frase {
    pub tinte: Tinte,
    pub texto: String,
    /// Lo que se explica al dejar el puntero encima.
    pub ayuda: Option<String>,
    /// Lo que se ve antes de leerla, si no basta con el de su tinte.
    pub icono: Option<&'static Icon>,
    /// La misma sin lo que se puede callar: es lo que se acorta donde no cabe entera.
    pub llana: Option<String>,
    /// Cómo era antes de acortarla para que quepa: es lo que se oye.
    pub entera: Option<String>,
}

impl Frase {
    pub(crate) fn de(tinte: Tinte, texto: impl Into<String>) -> Self {
        Self {
            tinte,
            texto: texto.into(),
            ayuda: None,
            icono: None,
            llana: None,
            entera: None,
        }
    }

    fn con(self, icono: &'static Icon) -> Self {
        Self {
            icono: Some(icono),
            ..self
        }
    }

    fn dato(texto: impl Into<String>) -> Self {
        Self::de(Tinte::Dato, texto)
    }

    fn aviso(texto: impl Into<String>) -> Self {
        Self::de(Tinte::Aviso, texto)
    }
}

/// Cuánto cabe donde se va a decir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hueco {
    /// Un renglón estrecho, con la ficha al lado: el tamaño y la calidad los dice ella.
    Breve,
    /// Un renglón.
    Renglon,
    /// Lo que haga falta, en una columna estrecha.
    Columna,
}

/// Lo que se dice de ella, en orden. Nunca nada. En la ficha se conserva el texto del antivirus
/// junto a la opinión de Undine; en la fila se sustituye si la opinión sube la cautela.
pub fn frases(s: &State, f: &Fila, hueco: Hueco) -> Vec<Frase> {
    frases_con_modo(s, f, hueco, ModoFrases::Fila)
}

/// Igual que [`frases`], pero conservando el texto del antivirus aparte para mostrar la opinión
/// debajo en la ficha.
pub(crate) fn frases_en_ficha(s: &State, f: &Fila, hueco: Hueco) -> Vec<Frase> {
    frases_con_modo(s, f, hueco, ModoFrases::Ficha)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModoFrases {
    Fila,
    Ficha,
}

fn frases_con_modo(s: &State, f: &Fila, hueco: Hueco, modo: ModoFrases) -> Vec<Frase> {
    let sustituir = modo == ModoFrases::Fila;
    let llevado = |que: &str| tf!("{que} · {:.0} %", f.progreso);
    match situacion(s, f) {
        Situacion::ConMalware => vec![s.verificaciones.get(&f.id).map_or_else(
            || Frase::de(Tinte::Mal, t!("Se encontró malware")).con(&icons::MALWARE),
            |v| {
                let mut frase = del_analisis_con_opinion(v, s.opiniones.get(&f.id), sustituir);
                // El único archivo de la descarga ya es el título de su fila.
                if let Verificacion::Hecha(r) = v
                    && r.sin_aislar.is_empty()
                    && matches!(r.aislados.as_slice(), [solo] if *solo == f.nombre)
                {
                    frase.texto = t!("Se apartó por malware").to_owned();
                }
                frase
            },
        )],
        Situacion::Suya { se_comparte: true } => {
            en_su_sitio(f, hueco, Frase::dato(t!("Es tuyo: lo compartes")))
        }
        Situacion::Suya { se_comparte: false } if f.viva => {
            // Donde hay sitio, que no se comparte va ya con lo que ocupa.
            let dicho = hueco != Hueco::Breve && ya_no_se_comparte(f);
            let suyo = if dicho {
                t!("Es tuyo")
            } else {
                t!("Es tuyo: ahora no se comparte")
            };
            en_su_sitio(f, hueco, Frase::dato(suyo))
        }
        Situacion::Suya { se_comparte: false } => en_su_sitio(f, hueco, Frase::dato(t!("Es tuyo"))),
        Situacion::SuyaParada(motivo) => vec![Frase::aviso(motivo).con(&icons::PARADA)],
        Situacion::SinArchivo(falta) => en_su_sitio(
            f,
            hueco,
            match falta {
                EnDisco::Falta => Frase::aviso(t!(
                    "No está en su carpeta: puede que se moviera o se borrara"
                ))
                .con(&icons::FALTA),
                EnDisco::SinDisco(disco) => {
                    Frase::aviso(tf!("Conecta el disco «{disco}»: está en él"))
                        .con(&icons::DISCO_FUERA)
                }
                EnDisco::SinPoderMirar(causa) => Frase::aviso(sin_poder_mirar(&causa)),
                EnDisco::Buscando => Frase::dato(t!("Comprobando cuál es su archivo")),
            },
        ),
        Situacion::SinNoticias(falta) => vec![match falta {
            Some(EnDisco::Falta) if f.estado == EstadoDescarga::Error => {
                Frase::aviso(t!("eD2k ya no la tiene. Búscala y vuelve a pedirla"))
                    .con(&icons::FALTA)
            }
            Some(EnDisco::Falta) => Frase::dato(t!(
                "eD2k la había quitado de su lista: ya se está volviendo a pedir"
            )),
            Some(EnDisco::SinDisco(disco)) => {
                Frase::aviso(llevado(&tf!("Conecta el disco «{disco}»"))).con(&icons::DISCO_FUERA)
            }
            Some(EnDisco::SinPoderMirar(causa)) => Frase::aviso(llevado(&sin_poder_mirar(&causa))),
            Some(EnDisco::Buscando) => Frase::dato(llevado(t!("Mirando si llegó a terminar"))),
            None => Frase::dato(llevado(t!("Esperando a que arranque la red eD2k"))),
        }],
        Situacion::Ed2kApagado => {
            vec![Frase::aviso(llevado(t!("eD2k está apagado"))).con(&icons::ENCHUFE)]
        }
        Situacion::SinMotor(Some(motivo)) => {
            vec![Frase::aviso(llevado(&motivo)).con(&icons::ENCHUFE)]
        }
        Situacion::SinMotor(None) => {
            vec![Frase::dato(llevado(t!("Esperando a que arranque")))]
        }
        Situacion::Comprobando => vec![Frase::dato(llevado(t!(
            "Comprobando lo que ya hay en el disco"
        )))],
        Situacion::Bajando
            if crate::si_tor_falla::por_la_normal(s) && s.van_por_tor.contains(&f.id) =>
        {
            vec![
                Frase::aviso(t!("Por tu conexión: Tor no responde")).con(&icons::RED),
                bajando(s, f, hueco),
            ]
        }
        Situacion::Bajando => vec![bajando(s, f, hueco)],
        Situacion::EnCola(Turno::OtraHora) => vec![Frase::dato(a_su_hora(s, f, hueco))],
        Situacion::EnCola(_) if s.cedieron.contains(&f.id) => vec![Frase::dato(t!(
            "En cola: cedió su sitio por ir muy lenta y volverá sola"
        ))],
        Situacion::EnCola(turno) => {
            let suyo = detras(s, &f.id);
            let dicho = match turno {
                Turno::Detras => suyo.as_str(),
                Turno::OtraHora => t!("En cola"),
                Turno::Siguiente => t!("En cola: es la siguiente"),
                Turno::DeSuMotor if f.motor == EngineKind::Video => {
                    t!("En cola: empezará sola al terminar otro vídeo")
                }
                Turno::DeSuMotor => t!("En cola: empezará sola al terminar otra de las de webs"),
            };
            vec![Frase::dato(con_lo_que_ocupa(dicho, f, hueco))]
        }
        Situacion::EnPausa => {
            let mut partes = vec![llevado(t!("En pausa"))];
            partes.extend(f.como_viene());
            // Aquí van también donde solo cabe un renglón breve.
            vec![segun_su_nombre(f, Hueco::Renglon, partes.join(" · "))]
        }
        Situacion::Parada(motivo) => {
            vec![Frase::de(Tinte::Mal, motivo).con(&icons::PARADA)]
        }
        Situacion::Terminada => {
            let suyo = match s.verificaciones.get(&f.id) {
                _ if s.comprimidos.en_marcha.contains_key(&f.id) => {
                    let obra = &s.comprimidos.en_marcha[&f.id];
                    Frase::de(Tinte::EnMarcha, obra.dicho())
                }
                Some(_) if crate::comprimidos::arreglada(s, &f.id).is_some() => {
                    let dicho = crate::comprimidos::arreglada(s, &f.id).unwrap_or_default();
                    Frase::de(Tinte::Bien, dicho)
                }
                Some(v) if crate::comprimidos::tropiezo(s, &f.id).is_some() => {
                    let dicho = crate::comprimidos::tropiezo(s, &f.id)
                        .map_or_else(String::new, |t| t.dicho());
                    Frase {
                        ayuda: del_analisis_con_opinion(v, s.opiniones.get(&f.id), false).ayuda,
                        ..Frase::aviso(dicho).con(&icons::DUDOSO)
                    }
                }
                Some(v) => match por_donde_va(s, &f.id) {
                    Some(cuantos) => {
                        let dicho = tf!("Buscando malware: {cuantos}");
                        Frase::de(Tinte::EnMarcha, dicho)
                    }
                    None => del_analisis_con_opinion(v, s.opiniones.get(&f.id), sustituir),
                },
                None if f.motor == EngineKind::Rqbit && !f.viva => {
                    Frase::dato(t!("Se analizará cuando arranquen los torrents"))
                }
                None => Frase::dato(t!("Falta analizarla")),
            };
            // Que no vaya en este Mac es lo que hay que saber; que esté limpia ya lo dice el resto.
            let suyo = match visto::aviso(s, &f.id) {
                Some((sirve, dicho)) if suyo.tinte == Tinte::Bien => Frase {
                    ayuda: Some(suyo.texto),
                    ..if sirve {
                        Frase::dato(dicho)
                    } else {
                        Frase::aviso(dicho)
                    }
                },
                _ => suyo,
            };
            let arreglada = crate::comprimidos::arreglada(s, &f.id).is_some();
            if sustituir && suyo.tinte == Tinte::Bien && !arreglada {
                return vec![analizada(f, hueco, suyo)];
            }
            en_su_sitio(f, hueco, suyo)
        }
    }
}

/// Espera detrás de otras, y cuántas tiene delante.
fn detras(s: &State, id: &str) -> String {
    match s.cola.iter().position(|h| h == id) {
        Some(i) => tf!("En cola: la número {}, empezará sola", i + 1),
        None => t!("En cola: empezará sola al terminar otra").to_owned(),
    }
}

/// Lo que espera también dice cuánto ocupa, que es con lo que se decide si dejarlo ahí. En un renglón breve no cabe, y lo
/// dice su ficha.
fn con_lo_que_ocupa(dicho: &str, f: &Fila, hueco: Hueco) -> String {
    let Some(tamano) = f.tamano.filter(|t| *t > 0 && hueco != Hueco::Breve) else {
        return dicho.to_owned();
    };
    let tamano = formato::tamano(tamano);
    // Lo que queda es lo que más se mira: donde no cabe en una línea, empieza la segunda.
    let entre = if hueco == Hueco::Columna {
        "\n"
    } else {
        " · "
    };
    if f.progreso >= 0.5 {
        let lleva = [tf!("{:.0} %", f.progreso), tf!("de {}", tamano)].join(" ");
        format!("{dicho}{entre}{lleva}")
    } else {
        format!("{dicho}{entre}{tamano}")
    }
}

/// Espera a que llegue la hora de bajar.
fn a_su_hora(s: &State, f: &Fila, hueco: Hueco) -> String {
    let cuando = s.preferencias.tramo_de_bajar().map_or_else(
        || t!("En cola").to_owned(),
        |t| tf!("Empezará a las {}:00", t.desde % 24),
    );
    if f.progreso > 0.0 {
        tf!("{cuando} · lleva {:.0} %", f.progreso)
    } else {
        con_lo_que_ocupa(&cuando, f, hueco)
    }
}

/// Lo que ocupa y cómo es una terminada, y detrás lo que haya que decir de ella.
fn en_su_sitio(f: &Fila, hueco: Hueco, suyo: Frase) -> Vec<Frase> {
    let partes = lo_que_ocupa(f, hueco, f.como_viene());
    let datos = (!partes.is_empty()).then(|| segun_su_nombre(f, hueco, partes.join(" · ")));
    datos.into_iter().chain([suyo]).collect()
}

/// Una terminada y limpia, en su fila. Que lo esté es lo normal: no lleva color, y qué se ha mirado se lee al señalarla
/// y en su ficha.
fn analizada(f: &Fila, hueco: Hueco, limpia: Frase) -> Frase {
    let viene = f.como_viene();
    let viene = if hueco == Hueco::Columna {
        lo_ultimo(&viene)
    } else {
        viene
    };
    let mut partes = lo_que_ocupa(f, hueco, viene);
    partes.push(t!("analizado").to_owned());
    let frase = segun_su_nombre(f, hueco, partes.join(" · "));
    let ayuda = [Some(limpia.texto), limpia.ayuda, frase.ayuda];
    let ayuda: Vec<String> = ayuda.into_iter().flatten().collect();
    Frase {
        ayuda: Some(ayuda.join("\n\n")),
        ..frase
    }
}

/// Un dato que lleva la calidad y el idioma, si se saben: al señalarlo se dice que salen del nombre.
fn segun_su_nombre(f: &Fila, hueco: Hueco, dicho: String) -> Frase {
    let los_lleva = hueco != Hueco::Breve && !f.como_viene().is_empty();
    Frase {
        ayuda: los_lleva.then(|| t!("Calidad e idioma, según su nombre").to_owned()),
        ..Frase::dato(dicho)
    }
}

/// De «Muy buena · 1080p» basta lo último, donde no hay sitio.
fn lo_ultimo(viene: &[String]) -> Vec<String> {
    let corto = |como: &String| como.rsplit(" · ").next().map(str::to_owned);
    viene.iter().filter_map(corto).collect()
}

fn lo_que_ocupa(f: &Fila, hueco: Hueco, viene: Vec<String>) -> Vec<String> {
    let mut partes: Vec<String> = f.tamano.map(formato::tamano).into_iter().collect();
    if hueco != Hueco::Breve {
        partes.extend(viene);
        if let Some(v) = f.subida.filter(|v| *v > 0) {
            partes.push(tf!("compartiendo a {}", formato::velocidad(v)));
        }
        if ya_no_se_comparte(f) {
            let dicho = if f.espera_turno {
                t!("espera su turno para compartirse")
            } else {
                t!("ya no se comparte")
            };
            partes.push(dicho.to_owned());
        }
    }
    partes
}

/// ¿Tiene sentido enseñar cuánto lleva? De una terminada, o de lo que es de la persona, no.
pub fn con_avance(s: &State, f: &Fila) -> bool {
    !f.terminada() && !matches!(situacion(s, f), Situacion::SuyaParada(_))
}

/// «de 4,1 GB».
pub(crate) fn de_cuanto(bytes: u64) -> String {
    tf!("de {}", formato::tamano(bytes))
}

/// «quedan 4 min».
pub(crate) fn lo_que_queda(segundos: u64) -> String {
    tf!("quedan {}", formato::duracion(segundos))
}

/// Un torrent terminado que alguien, o su límite, dejó de compartir.
pub fn ya_no_se_comparte(f: &Fila) -> bool {
    f.viva && f.terminada() && f.estado == EstadoDescarga::Pausada
}

fn bajando(s: &State, f: &Fila, hueco: Hueco) -> Frase {
    let fase = match f.motor {
        EngineKind::Video => fase_de_video(s, f),
        EngineKind::Amule => fase_de_ed2k(s, f).map(str::to_owned),
        EngineKind::Rqbit | EngineKind::Directa => None,
    };
    if let Some(fase) = fase {
        return Frase::dato(fase);
    }
    if let Some(atasco) = s.motivos.get(&f.id).filter(|m| !m.is_empty()) {
        return Frase::de(Tinte::Atasco, atasco.clone());
    }
    let breve = hueco == Hueco::Breve;
    let mut partes = vec![tf!("{:.0} %", f.progreso)];
    partes.extend(f.tamano.filter(|_| !breve).map(de_cuanto));
    let mut frase = partes.join(" ");
    match f.velocidad.filter(|v| *v > 0) {
        Some(v) => frase.push_str(&format!(" · {}", formato::velocidad(v))),
        // Sin poder leer la lista no se sabe si espera a alguien.
        None if s.lista_fallo.is_some() => {}
        None if matches!(f.motor, EngineKind::Video | EngineKind::Directa) => {
            frase.push_str(t!(" · conectando"));
        }
        None if crate::lentitud::causa(s, &f.id) == Some(crate::lentitud::Causa::EnSuCola) => {
            frase.push_str(t!(" · esperando turno con quienes la tienen"));
        }
        None => frase.push_str(t!(" · esperando a quien comparta")),
    }
    let mut detras: Vec<String> = f.restante.map(lo_que_queda).into_iter().collect();
    // En su ficha va entera y aparte, y en un renglón breve no cabe.
    let en_su_ficha = s.descarga_abierta.as_deref() == Some(&f.id);
    let lenta = (!breve && !en_su_ficha && f.velocidad.is_some_and(|v| v > 0))
        .then(|| crate::lentitud::en_corto(s, f))
        .flatten();
    if hueco == Hueco::Renglon {
        detras.extend(lenta.clone());
    }
    match hueco {
        Hueco::Breve => {}
        Hueco::Renglon => detras.extend(f.como_viene()),
        Hueco::Columna => detras.extend(lo_ultimo(&f.como_viene())),
    }
    if !detras.is_empty() {
        // Lo que queda es lo que más se mira: donde no cabe en una línea, empieza la segunda.
        frase.push_str(if hueco == Hueco::Columna {
            "\n"
        } else {
            " · "
        });
        frase.push_str(&detras.join(" · "));
    }
    if let Some(lenta) = lenta.filter(|_| hueco == Hueco::Columna) {
        frase.push('\n');
        frase.push_str(&lenta);
    }
    segun_su_nombre(f, hueco, frase)
}

/// Lo que hace un vídeo cuando no está bajando propiamente.
fn fase_de_video(s: &State, f: &Fila) -> Option<String> {
    use video::Fase;
    let fase = s.entorno.motores().videos()?.fase(&f.id)?;
    if let Some(dicho) = crate::grabar::frase(fase, f.tamano, crate::consultor::ahora()) {
        return Some(dicho);
    }
    match fase {
        Fase::Preparando => Some(crate::vista::preparando_videos(s)),
        Fase::Mirando => Some(t!("Leyendo la página").to_owned()),
        Fase::Uniendo if crate::grabar::es_grabacion(s, &f.id) => {
            Some(t!("Guardando lo grabado").to_owned())
        }
        Fase::Uniendo => Some(t!("Uniendo imagen y sonido").to_owned()),
        Fase::Bajando | Fase::Grabando(_) | Fase::Esperando(_) => None,
    }
}

/// Lo que hace aMule cuando no está bajando.
fn fase_de_ed2k(s: &State, f: &Fila) -> Option<&'static str> {
    match s.ed2k.get(&f.id)?.fase? {
        FaseEd2k::HaciendoSitio => Some(t!("Haciéndole sitio en el disco")),
        FaseEd2k::Terminando => Some(t!("Terminando: se lleva a su carpeta")),
        // Con su propia frase, o con la de un error.
        FaseEd2k::Comprobando | FaseEd2k::SinEspacio | FaseEd2k::Averiada | FaseEd2k::SinDecir => {
            None
        }
    }
}

/// Lo que dice el análisis y, al dejar el puntero encima, qué se vio, qué se hizo y qué conviene hacer: lo
/// mismo que cuenta el asistente.
#[cfg(test)]
fn del_analisis(v: &Verificacion) -> Frase {
    del_analisis_con_opinion(v, None, true)
}

/// Igual que `del_analisis`, sumando la opinión de Undine cuando existe: solo sube la cautela.
fn del_analisis_con_opinion(
    v: &Verificacion,
    opinion: Option<&undaload_brain::opinar::Opinion>,
    en_renglon: bool,
) -> Frase {
    let mut frase = en_corto(v, en_renglon);
    if !matches!(v, Verificacion::Analizando)
        && frase.ayuda.is_none()
        && let Verificacion::Hecha(r) = v
    {
        frase.ayuda = Some(explicar(r).entera());
    }
    let Some(op) = crate::opinion::si_avisa(opinion) else {
        return frase;
    };
    let nota = op.frase();
    frase.ayuda = Some(match frase.ayuda.take() {
        Some(previa) => format!("{previa}\n\n{nota}"),
        None => nota.clone(),
    });
    if en_renglon && frase.tinte == Tinte::Bien {
        frase.tinte = Tinte::Aviso;
        frase.icono = Some(&icons::DUDOSO);
        frase.texto = nota;
        // Quién lo dice está en su ficha y al señalarla: aquí importa qué ha visto.
        frase.llana = Some(op.motivo.trim_end_matches('.').to_owned());
    }
    frase
}

/// Lo que dice el análisis. En la fila (`en_fila`) se nombra uno y se cuenta el resto: ahí no se corta nada, y una lista
/// entera la haría crecer sin fin.
pub(crate) fn en_corto(v: &Verificacion, en_fila: bool) -> Frase {
    let nombrados = |cuales: &[String]| match cuales {
        [uno, resto @ ..] if en_fila && !resto.is_empty() => tf!("{} y {} más", uno, resto.len()),
        _ => cuales.join(", "),
    };
    let lista = |que: &str, cuales: &[String]| format!("{que}: {}", nombrados(cuales));
    let r = match v {
        Verificacion::Analizando => return Frase::de(Tinte::EnMarcha, t!("Buscando malware")),
        Verificacion::Fallo(error) => {
            return Frase::aviso(tf!("No se pudo analizar: {error}")).con(&icons::DUDOSO);
        }
        Verificacion::Hecha(r) => r,
    };
    if !r.sin_aislar.is_empty() {
        let dicho = if en_fila {
            // Por qué no se ha podido apartar va detrás de cada nombre: eso lo cuenta la ficha.
            let solo_nombre = |c: &String| c.split(": ").next().unwrap_or_default().to_owned();
            let suyos: Vec<String> = r.sin_aislar.iter().map(solo_nombre).collect();
            tf!("No lo abras: tiene malware. {}", nombrados(&suyos))
        } else {
            tf!(
                "No lo abras: tiene malware y no se ha podido apartar. {}",
                r.sin_aislar.join(", ")
            )
        };
        return Frase::de(Tinte::Mal, dicho).con(&icons::MALWARE);
    }
    if !r.aislados.is_empty() {
        return Frase::de(Tinte::Mal, lista(t!("Se apartó por malware"), &r.aislados))
            .con(&icons::MALWARE);
    }
    if !r.recuperados.is_empty() {
        return Frase::aviso(lista(
            t!("Lo recuperaste tú de la cuarentena, no es de fiar"),
            &r.recuperados,
        ))
        .con(&icons::DUDOSO);
    }
    if !r.grandes.is_empty() {
        return Frase::aviso(lista(
            t!("Demasiado grande para el antivirus: ábrelo solo si viene de su página oficial"),
            &r.grandes,
        ))
        .con(&icons::DUDOSO);
    }
    if !r.dudosos.is_empty() {
        return Frase::aviso(lista(
            t!("Sin garantías, no lo abras a la ligera"),
            &r.dudosos,
        ))
        .con(&icons::DUDOSO);
    }
    if !r.sin_analizar.is_empty() {
        return Frase::aviso(tf!("{} archivos sin analizar", r.sin_analizar.len()))
            .con(&icons::DUDOSO);
    }
    let cuantos = if r.analizados == 1 {
        t!("1 archivo analizado").to_owned()
    } else {
        tf!("{} archivos analizados", r.analizados)
    };
    if r.parcial {
        return Frase::aviso(r.motivo_parcial.as_ref().map_or_else(
            || tf!("Análisis incompleto · {cuantos}"),
            |motivo| tf!("Sin analizar · {motivo}"),
        ))
        .con(&icons::DUDOSO);
    }
    let de_cuando = r.firmas.map(|f| formato::fecha(f as i64));
    // Con unas firmas de hace semanas no se sabe nada de lo de ahora.
    if let (Some(firmas), Some(entonces), Some(dicho)) = (r.firmas, r.mirado, &de_cuando)
        && entonces.saturating_sub(firmas) > FIRMAS_VIEJAS * DIA
    {
        return Frase {
            ayuda: Some(mirado(&r.motores, de_cuando.as_deref())),
            ..Frase::aviso(tf!(
                "Sin malware conocido hasta el {dicho}: la lista de virus era vieja"
            ))
            .con(&icons::DUDOSO)
        };
    }
    // Un comprimido puede salir limpio sin contar ningún archivo suelto: «0 analizados» diría lo contrario.
    let bien = Frase::de(
        Tinte::Bien,
        if r.analizados == 0 {
            t!("Sin malware conocido").to_owned()
        } else {
            tf!("Sin malware conocido · {cuantos}")
        },
    );
    // De lo que no cabe en el antivirus no se puede decir que se haya comparado con sus firmas.
    if r.hallazgos.iter().any(|h| h.suerte == Suerte::SinLista) {
        return bien;
    }
    Frase {
        ayuda: Some(mirado(&r.motores, de_cuando.as_deref())),
        ..bien
    }
}

/// Qué se ha mirado para decir «Sin malware conocido», y hasta dónde llega eso.
fn mirado(motores: &[String], de_cuando: Option<&str>) -> String {
    let con = |nombre: &str| motores.iter().any(|m| m == nombre);
    let firmas = de_cuando.map_or_else(
        || t!("la lista de virus de ClamAV").to_owned(),
        |fecha| tf!("la lista de virus de ClamAV del {fecha}"),
    );
    let contra = match (con("clamscan"), con("yara")) {
        (true, true) => tf!("{firmas} y las reglas de Undaload"),
        (true, false) => firmas,
        _ => t!("las reglas de Undaload").to_owned(),
    };
    let modelo = if con("pesos") {
        t!(" De los modelos de IA se ha leído también, sin ejecutarlo, qué harían al abrirse.")
    } else {
        ""
    };
    tf!(
        "Se han comparado los archivos, y lo que llevan dentro, con {contra}, y se ha mirado que \
         ninguno sea un programa disfrazado.{modelo} Un virus nuevo puede no estar todavía en esas listas."
    )
}

/// Lo mismo en dos o tres palabras, para lo que ya se tiene al buscarlo.
pub fn en_breve(s: &State, f: &Fila) -> (&'static Icon, Tinte, &'static str) {
    use Tinte::{Aviso, Bien, Dato, EnMarcha, Mal};
    match situacion(s, f) {
        Situacion::ConMalware => (&icons::MALWARE, Mal, t!("Con malware")),
        Situacion::Suya { se_comparte: true } => {
            (&icons::COMPARTIENDO, Bien, t!("Es tuyo: lo compartes"))
        }
        Situacion::Suya { se_comparte: false } => (&icons::HECHO, Bien, t!("Es tuyo")),
        Situacion::SuyaParada(_) => (&icons::PARADA, Aviso, t!("Es tuyo, y no se comparte")),
        Situacion::SinArchivo(EnDisco::Buscando) => (
            &icons::RELOJ,
            Dato,
            t!("Descargado, comprobando su archivo"),
        ),
        Situacion::SinArchivo(EnDisco::SinDisco(_)) => (
            &icons::DISCO_FUERA,
            Aviso,
            t!("Descargado, en un disco desconectado"),
        ),
        Situacion::SinArchivo(_) => (&icons::FALTA, Aviso, t!("Descargado, pero no está")),
        Situacion::SinNoticias(_) | Situacion::SinMotor(_) => {
            (&icons::EN_COLA, Dato, t!("Esperando a que arranque"))
        }
        Situacion::Ed2kApagado => (&icons::ENCHUFE, Aviso, t!("Parada: eD2k está apagado")),
        Situacion::Comprobando => (&icons::RELOJ, Dato, t!("Comprobando")),
        Situacion::Bajando => (&icons::BAJANDO, EnMarcha, t!("Descargando")),
        Situacion::EnCola(_) => (&icons::EN_COLA, Dato, t!("En cola")),
        Situacion::EnPausa => (&icons::PAUSAR, Dato, t!("En pausa")),
        Situacion::Parada(motivo) if video::ya_no_esta(&motivo) => {
            (&icons::FALTA, Dato, t!("Ya no está en su web"))
        }
        Situacion::Parada(_) => (&icons::PARADA, Mal, t!("Parada por un error")),
        Situacion::Terminada => match acceso(s, f) {
            Acceso::Libre => (&icons::SALUD, Bien, t!("Descargado")),
            Acceso::ConCuidado => (
                &icons::DUDOSO,
                Aviso,
                t!("Descargado, sin analizar del todo"),
            ),
            Acceso::No => (&icons::PENDIENTE, Dato, t!("Descargado, falta analizarlo")),
        },
    }
}

/// Cómo se le cuenta al modelo.
pub fn para_el_modelo(s: &State, f: &Fila) -> &'static str {
    match situacion(s, f) {
        Situacion::ConMalware if f.terminada() => "terminada",
        Situacion::ConMalware => "parada por malware",
        Situacion::Suya { se_comparte: true } | Situacion::Terminada => "terminada",
        Situacion::Suya { se_comparte: false } => "terminada, sin compartir",
        Situacion::SuyaParada(_) => "parada: es de la persona y ha cambiado o no está",
        Situacion::SinArchivo(EnDisco::Buscando) => "terminada, comprobando su archivo",
        Situacion::SinArchivo(_) => "terminada, pero su archivo no está",
        Situacion::SinNoticias(_) | Situacion::SinMotor(_) => "esperando a su motor",
        Situacion::Ed2kApagado => "parada: eD2k está apagado",
        Situacion::Comprobando => "comprobando lo que ya hay",
        Situacion::Bajando => "bajando",
        Situacion::EnCola(_) => "en cola",
        Situacion::EnPausa => "pausada",
        Situacion::Parada(_)
            if s.faltas.contains_key(&f.id) || crate::cuentas_web::la_pide(s, f) =>
        {
            "parada: su sitio pide la cuenta de la persona"
        }
        Situacion::Parada(_) if s.en_la_puerta.contains_key(&f.id) => {
            "parada: su servidor pide usuario y contraseña"
        }
        Situacion::Parada(_) if s.caducadas.contains(&f.id) => {
            "parada: su enlace no sirve y hace falta otro"
        }
        Situacion::Parada(motivo) if video::ya_no_esta(&motivo) => {
            "parada: su web ha quitado el vídeo, y repetirla no sirve"
        }
        Situacion::Parada(_) => "con error",
    }
}

/// Lo que se puede hacer con una descarga.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Que {
    /// Verla, escucharla o leerla en Undaload.
    Ver,
    /// Jugar al juego que es, o del que es parte.
    Jugar,
    /// Instalar el programa que trae, o ponerlo al día.
    Instalar,
    /// Abrir el programa que trae, que ya está en Aplicaciones.
    AbrirApp,
    /// Ir a por lo que abre esto, o a por lo mismo hecho para Mac.
    Conseguir,
    /// Pasarla a un teléfono o a otro aparato de casa, que es donde sirve.
    AlMovil,
    /// Encender eD2k, que es lo que espera.
    Encender,
    /// Que sea la siguiente de la cola.
    Primera,
    /// Que empiece después de todas.
    Ultima,
    /// Que una que espera no empiece hasta que se diga.
    Pausa,
    /// Pedir sus piezas de la primera a la última, o como siempre.
    Orden,
    /// Tenerla lista para esta noche.
    Noche,
    /// Pausarla, continuarla o reintentarla.
    Marcha,
    /// Seguir con otro enlace.
    OtroEnlace,
    /// Hacer sitio en el disco.
    HacerSitio,
    /// Conectar la cuenta o aceptar las condiciones que pide su sitio.
    Cuenta,
    /// Lo que arregle su causa, con su nombre: probar ahora, otra carpeta, otra copia…
    Arreglar,
    /// Abrir su página, donde se ve lo que aquí no se puede resolver.
    Web,
    /// Mirar si en su web hay otra más nueva, y bajarla.
    Version,
    /// Bajar otra vez lo que ya no está.
    OtraVez,
    /// Decir a qué carpeta se ha movido lo que ya no está, y seguir desde ahí.
    Senalar,
    /// Dejar de compartir un torrent terminado, o volver a hacerlo.
    Compartir,
    /// Vista rápida de macOS.
    Mirar,
    /// Abrirla con la app que le toca.
    Abrir,
    /// Enseñarla en el Finder.
    Finder,
    /// Cambiarle el nombre.
    Nombre,
    /// Llevarla a otra carpeta.
    Mover,
    /// Sacar lo que trae comprimido.
    Descomprimir,
    /// Explicar qué es y con qué se abre.
    QueEs,
    /// Ver lo que lleva dentro un paquete que no se abre aquí.
    Dentro,
    /// Escribir la contraseña del comprimido.
    Clave,
    /// Rehacer lo que falta o está roto con sus PAR2.
    Rehacer,
    /// De uno dañado, quedarse con lo que salga.
    Salvar,
    /// Buscar el trozo que falta, u otra copia.
    Trozo,
    /// Ordenar sus archivos en una carpeta nueva.
    Ordenar,
    /// Pasarla a un formato que entiende cualquier tele.
    Convertir,
    /// Pasarla a HEVC, ProRes o GIF.
    Formato,
    /// Leerla de principio a fin, por si le falta algo.
    Enteros,
    /// Sacar su sonido en otro formato.
    Sonido,
    /// Pasar un libro a EPUB, que se abre en cualquier parte.
    Epub,
    /// Copiarlo al Kindle o al Kobo que hay conectado, en lo que él abra.
    Lector,
    /// Abrir una imagen de disco, solo para leer.
    Montar,
    /// Enviarla con AirDrop, Mensajes, Correo…
    Enviar,
    /// Ofrecerla a cualquiera por torrent y eD2k.
    Publicar,
    /// Mirar pieza a pieza que lo que hay en el disco es lo del torrent.
    Comprobar,
    /// Buscar malware de nuevo.
    Analizar,
    /// Ver lo que se apartó.
    Cuarentena,
    /// Quitarla de la lista.
    Quitar,
    /// Verla en la tele.
    Tele,
    /// Verla detrás de lo que se está viendo.
    Continuacion,
    /// Verla en su propia ventana, a la vez que lo demás.
    EnOtra,
    /// Verla sin que quede apuntado que se ha visto ni por dónde se va.
    SinApuntar,
    /// Marcarla como vista, leída o terminada, o lo contrario.
    Visto,
    /// Dejar al lado una copia que no ocupa.
    Duplicar,
    /// Hacer un `.zip` con ella.
    Comprimir,
    /// Marcarla como favorita, o dejar de hacerlo.
    Favorito,
    /// Decir que es para adultos, o que no.
    Adultos,
    /// Ponerla en una colección.
    Coleccion,
    /// Cambiar sus etiquetas del Finder.
    Etiquetas,
    /// Decir de qué obra es de verdad.
    Obra,
    /// Llevar sus archivos a la Papelera.
    Papelera,
}

textos! { /// Lo mismo en el menú y en la ficha.
pub const COMPROBAR_TROZOS: &str = t!("Comprobar los trozos"); }
textos! { /// Lo que pone el botón cuando aún no lo es.
pub const A_FAVORITOS: &str = t!("Añadir a Favoritos"); }
textos! { /// Lo que pone cuando unos lo están y otros no.
pub const MARCAR_VISTO: &str = t!("Marcar como visto"); }
textos! { /// Como se ofrece llevarlo a la sección de adultos.
pub const ES_PARA_ADULTOS: &str = t!("Es para adultos"); }
textos! { const NO_ES_PARA_ADULTOS: &str = t!("No es para adultos"); }

impl Que {
    pub const TODOS: [Self; 61] = [
        Self::Epub,
        Self::Lector,
        Self::Ultima,
        Self::Pausa,
        Self::Orden,
        Self::Version,
        Self::Ver,
        Self::Jugar,
        Self::Instalar,
        Self::AbrirApp,
        Self::Conseguir,
        Self::AlMovil,
        Self::Encender,
        Self::Primera,
        Self::Noche,
        Self::Marcha,
        Self::OtroEnlace,
        Self::HacerSitio,
        Self::Cuenta,
        Self::Arreglar,
        Self::Web,
        Self::OtraVez,
        Self::Senalar,
        Self::Compartir,
        Self::QueEs,
        Self::Dentro,
        Self::Mirar,
        Self::Abrir,
        Self::Finder,
        Self::Nombre,
        Self::Mover,
        Self::Descomprimir,
        Self::Clave,
        Self::Rehacer,
        Self::Salvar,
        Self::Trozo,
        Self::Ordenar,
        Self::Convertir,
        Self::Formato,
        Self::Enteros,
        Self::Sonido,
        Self::Montar,
        Self::Enviar,
        Self::Publicar,
        Self::Comprobar,
        Self::Analizar,
        Self::Cuarentena,
        Self::Quitar,
        Self::Tele,
        Self::Continuacion,
        Self::EnOtra,
        Self::SinApuntar,
        Self::Visto,
        Self::Duplicar,
        Self::Comprimir,
        Self::Favorito,
        Self::Adultos,
        Self::Coleccion,
        Self::Etiquetas,
        Self::Obra,
        Self::Papelera,
    ];

    /// ¿Tiene sentido hacérselo a varios a la vez?
    pub fn vale_para_varios(self) -> bool {
        matches!(
            self,
            Self::Ver
                | Self::Continuacion
                | Self::Visto
                | Self::Finder
                | Self::Mover
                | Self::Nombre
                | Self::Enteros
                | Self::Duplicar
                | Self::Comprimir
                | Self::Enviar
                | Self::Favorito
                | Self::Adultos
                | Self::Coleccion
                | Self::Etiquetas
                | Self::Obra
                | Self::Papelera
        )
    }

    /// La que se reconoce por esa clave.
    pub fn de_clave(clave: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|q| q.clave() == clave)
    }

    pub fn clave(self) -> &'static str {
        match self {
            Self::Ver => "ver",
            Self::Jugar => "jugar",
            Self::Instalar => "instalar",
            Self::AbrirApp => "abrir-app",
            Self::Conseguir => "conseguir",
            Self::AlMovil => "al-movil",
            Self::Encender => "encender",
            Self::Primera => "primera",
            Self::Ultima => "ultima",
            Self::Pausa => "pausa",
            Self::Orden => "en-orden",
            Self::Version => "version",
            Self::Noche => "noche",
            Self::Marcha => "marcha",
            Self::OtroEnlace => "otro-enlace",
            Self::HacerSitio => "hacer-sitio",
            Self::Cuenta => "cuenta",
            Self::Arreglar => "arreglar",
            Self::Web => "web",
            Self::OtraVez => "otra-vez",
            Self::Senalar => "senalar",
            Self::Compartir => "compartir",
            Self::Mirar => "mirar",
            Self::Abrir => "abrir",
            Self::Finder => "finder",
            Self::Nombre => "nombre",
            Self::Mover => "mover",
            Self::Descomprimir => "descomprimir",
            Self::QueEs => "que-es",
            Self::Dentro => "dentro",
            Self::Clave => "clave",
            Self::Rehacer => "rehacer",
            Self::Salvar => "salvar",
            Self::Trozo => "trozo",
            Self::Ordenar => "ordenar",
            Self::Convertir => "convertir",
            Self::Formato => "formato",
            Self::Enteros => "enteros",
            Self::Sonido => "sonido",
            Self::Epub => "epub",
            Self::Lector => "lector",
            Self::Montar => "montar",
            Self::Enviar => "enviar",
            Self::Publicar => "publicar",
            Self::Comprobar => "comprobar",
            Self::Analizar => "analizar",
            Self::Cuarentena => "cuarentena",
            Self::Quitar => "quitar",
            Self::Tele => "tele",
            Self::Continuacion => "continuacion",
            Self::EnOtra => "en-otra",
            Self::SinApuntar => "sin-apuntar",
            Self::Visto => "visto",
            Self::Duplicar => "duplicar",
            Self::Comprimir => "comprimir",
            Self::Favorito => "favorito",
            Self::Adultos => "adultos",
            Self::Coleccion => "coleccion",
            Self::Etiquetas => "etiquetas",
            Self::Obra => "obra",
            Self::Papelera => "papelera",
        }
    }
}

/// Algo que se puede hacer con ella, o que se podría y ahora no.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opcion {
    pub que: Que,
    /// Lo que dice su botón.
    pub nombre: String,
    /// Por qué ahora no.
    pub no: Option<String>,
}

/// Todo lo que admite, en el orden del menú. Lo que le toca por ser lo que es y ahora no se puede va con su
/// motivo; lo que no tiene sentido para ella no está.
pub fn opciones(s: &State, f: &Fila) -> Vec<Opcion> {
    let estado = situacion(s, f);
    let mut lista: Vec<Opcion> = Vec::new();
    let mut hay = |que: Que, nombre: &str, no: Option<&str>| {
        lista.push(Opcion {
            que,
            nombre: nombre.to_owned(),
            no: no.map(str::to_owned),
        });
    };

    if let Some(clase) = reproduccion::que_ver(s, f) {
        hay(Que::Ver, clase.verbo(), None);
    }
    let llega = acceso(s, f);
    let entera = matches!(
        estado,
        Situacion::Terminada | Situacion::Suya { .. } | Situacion::SuyaParada(_)
    ) && llega != Acceso::No;
    let limpia = entera && llega == Acceso::Libre;
    let ruta = f.ruta.as_deref().filter(|r| !r.is_empty()).map(Path::new);
    if limpia && crate::jugar::se_juega(s, &f.id) {
        let ya = crate::jugar::marcha_de_descarga(s, &f.id).map(|_| t!("ya se está preparando"));
        hay(Que::Jugar, t!("Jugar"), ya);
    } else if limpia && crate::jugar::en_su_carpeta(s, &f.id).is_some() {
        hay(Que::Jugar, t!("Jugar"), None);
    } else if limpia
        && let Some(ruta) = ruta
        && crate::de_windows::se_juega(s, &f.id)
    {
        hay(Que::Jugar, crate::de_windows::verbo(s, &f.id, ruta), None);
    }
    let de_programa = if limpia {
        visto::oferta(s, &f.id)
    } else {
        None
    };
    if let Some(o) = &de_programa {
        if o.abrir {
            hay(Que::AbrirApp, t!("Abrir"), None);
        }
        if let Some((nombre, no)) = &o.instalar {
            hay(Que::Instalar, nombre, no.as_deref());
            if visto::aviso(s, &f.id).is_some_and(|(sirve, _)| !sirve)
                && visto::mirado(s, &f.id).is_some_and(|m| m.app().is_some())
            {
                hay(Que::Conseguir, t!("Buscar otra versión"), None);
            }
        }
    }
    if estado == Situacion::Ed2kApagado {
        hay(Que::Encender, t!("Encender"), None);
    }
    if matches!(estado, Situacion::EnCola(Turno::Detras | Turno::OtraHora))
        && s.cola.iter().skip(1).any(|h| *h == f.id)
    {
        hay(Que::Primera, t!("Poner primera"), None);
    }
    if let Some((nombre, _)) = marcha(s, f) {
        hay(Que::Marcha, nombre, None);
    }
    if s.cola.contains(&f.id) && matches!(estado, Situacion::EnCola(_)) {
        if s.cola.last() != Some(&f.id) {
            hay(Que::Ultima, t!("Poner la última"), None);
        }
        hay(Que::Pausa, t!("Dejar en pausa"), None);
    }
    let por_bajar = matches!(
        estado,
        Situacion::Bajando | Situacion::EnCola(_) | Situacion::EnPausa
    );
    // Una web se baja por partes a la vez para que tarde menos, y en eD2k el orden lo pone aMule.
    if por_bajar && f.viva && f.motor == EngineKind::Rqbit {
        let nombre = if crate::a_fondo::en_orden(s, &f.id) {
            t!("Descargar como siempre, no en orden")
        } else {
            t!("Descargar en orden")
        };
        hay(Que::Orden, nombre, None);
    }
    if por_bajar && !crate::noche::es_de_esta_noche(s, &f.id) {
        hay(Que::Noche, t!("Para esta noche"), None);
    }
    if estado != Situacion::ConMalware && crate::relevo::admite(f) {
        hay(Que::OtroEnlace, t!("Pegar otro enlace…"), None);
    }
    let por_sitio = salida::causa(s, f) == Some(salud::CausaFallo::DiscoLleno);
    if por_sitio && matches!(estado, Situacion::Parada(_) | Situacion::Bajando) {
        hay(Que::HacerSitio, t!("Hacer sitio"), None);
    }
    if matches!(estado, Situacion::Parada(_))
        && let Some((falta, _)) = s.faltas.get(&f.id)
    {
        hay(Que::Cuenta, crate::cuentas::arreglo(*falta), None);
    }
    if matches!(estado, Situacion::Parada(_))
        && let Some(puerta) = s.en_la_puerta.get(&f.id)
    {
        hay(Que::Cuenta, crate::accesos::arreglo(puerta), None);
    }
    if crate::cuentas_web::la_pide(s, f) {
        hay(Que::Cuenta, t!("Entrar con tu cuenta"), None);
    }
    if let Some(arreglo) = salida::arreglo(s, f) {
        hay(Que::Arreglar, arreglo.nombre(), None);
    }
    // En la de un vídeo retirado no hay nada que ver.
    if matches!(&estado, Situacion::Parada(m) if !video::ya_no_esta(m))
        && s.paginas_del_fallo.contains_key(&f.id)
    {
        hay(Que::Web, t!("Abrir su página"), None);
    }
    if estado == Situacion::Terminada {
        for (que, nombre) in crate::comprimidos::salidas(s, f) {
            hay(que, nombre, None);
        }
    }
    // Un torrent y uno de eD2k son siempre el mismo archivo; otra versión es otra descarga.
    if entera && f.motor == EngineKind::Directa {
        hay(Que::Version, t!("Ver si hay una versión nueva"), None);
    }
    if matches!(estado, Situacion::SinArchivo(EnDisco::Falta)) {
        hay(Que::OtraVez, t!("Descargar otra vez"), None);
    }
    // Los de eD2k los busca aMule por su huella.
    if f.motor != EngineKind::Amule
        && matches!(estado, Situacion::SinArchivo(_) | Situacion::Parada(_))
        && s.en_disco.get(&f.id) == Some(&EnDisco::Falta)
    {
        hay(Que::Senalar, t!("Señalar dónde está…"), None);
    }
    if estado == Situacion::Terminada {
        match (f.motor, f.viva) {
            (EngineKind::Rqbit, true) if ya_no_se_comparte(f) => {
                hay(Que::Compartir, t!("Volver a compartir"), None);
            }
            (EngineKind::Rqbit, viva) => hay(
                Que::Compartir,
                t!("Dejar de compartir"),
                (!viva).then_some(t!("los torrents aún no han arrancado")),
            ),
            (EngineKind::Amule, _) => hay(
                Que::Compartir,
                t!("Dejar de compartir"),
                Some(t!("eD2k comparte siempre su carpeta")),
            ),
            (EngineKind::Directa | EngineKind::Video, _) => {}
        }
    } else if estado == (Situacion::Suya { se_comparte: false }) && f.viva {
        hay(Que::Compartir, t!("Volver a compartir"), None);
    }

    // De lo que ha terminado se dice por qué no se puede todavía; de lo que baja ya lo dice su situación.
    let no = match (&estado, llega) {
        _ if limpia => None,
        (Situacion::Terminada, Acceso::ConCuidado) => Some(t!("sin garantías")),
        (Situacion::Terminada, _) => Some(t!("falta analizarla")),
        (Situacion::SinArchivo(EnDisco::Buscando), _) => Some(t!("comprobando su archivo")),
        (Situacion::SinArchivo(EnDisco::SinDisco(_)), _) => Some(t!("su disco no está")),
        (Situacion::SinArchivo(_), _) => Some(t!("no está en su sitio")),
        (Situacion::SuyaParada(_), _) => Some(t!("no está en su sitio")),
        _ => None,
    };
    let acabada = f.terminada() && estado != Situacion::ConMalware || entera;
    // Qué es se puede saber siempre que esté: mirarlo no lo abre.
    let se_mira = acabada && llega != Acceso::No && visor::especie_de(s, f) != Especie::Carpeta;
    // De lo que la app no enseña es lo primero; de lo demás, un dato más.
    let que_es = ruta.filter(|_| se_mira).map(crate::que_es::hace_falta);
    if que_es == Some(true) {
        hay(Que::QueEs, t!("Qué es…"), None);
    }
    // De lo que la app no enseña, lo siguiente es abrirlo con lo suyo o ir a por ello.
    let sigue = ruta
        .filter(|_| limpia && que_es == Some(true) && de_programa.is_none())
        .and_then(|r| visto::seguir(s, r));
    let mut con_la_suya = None;
    match sigue {
        Some(Seguir::Con(nombre)) => con_la_suya = Some(nombre),
        Some(Seguir::Conseguir(nombre)) => hay(Que::Conseguir, &nombre, None),
        Some(Seguir::AlMovil) => hay(Que::AlMovil, *AL_MOVIL, None),
        None => {}
    }
    if acabada && ruta.is_some_and(crate::que_es::trae_cosas) {
        hay(Que::Dentro, t!("Ver lo que trae"), no);
    }
    if acabada && (ruta.is_some() || no.is_some()) {
        hay(Que::Mirar, t!("Vista rápida"), no);
        let programa = (!se_abre(f)).then_some(t!("puede ejecutar código: ábrelo desde el Finder"));
        hay(
            Que::Abrir,
            // Con «Abrir» ya puesto para la app, esto es el archivo que la trae.
            con_la_suya
                .as_deref()
                .unwrap_or(if de_programa.as_ref().is_some_and(|o| o.abrir) {
                    t!("Abrir el archivo")
                } else {
                    t!("Abrir")
                }),
            no.or(programa),
        );
    }
    if reproduccion::que_ver(s, f) == Some(Clase::Video) {
        hay(Que::Continuacion, t!("Poner a continuación"), None);
        hay(Que::EnOtra, t!("Abrir en otra ventana"), None);
        hay(Que::SinApuntar, t!("Ver sin apuntarlo"), None);
    }
    if ruta.is_some() && llega != Acceso::No && estado != Situacion::ConMalware {
        hay(Que::Finder, t!("Mostrar en el Finder"), None);
    } else if acabada {
        hay(Que::Finder, t!("Mostrar en el Finder"), no);
    }
    if que_es == Some(false) {
        hay(Que::QueEs, t!("Qué es…"), None);
    }
    if acabada && !s.propias.contains(&f.id) {
        trabajos(s, f, no, &mut hay);
    }
    if acabada {
        hay(
            Que::Enviar,
            t!("Enviar por AirDrop, Mensajes o Correo…"),
            no,
        );
        // Lo que llegó por torrent o eD2k ya se comparte así.
        if matches!(f.motor, EngineKind::Directa | EngineKind::Video) {
            hay(
                Que::Publicar,
                t!("Compartir con cualquiera por torrent y eD2k…"),
                no.or(match lo_suyo(s, f).len() {
                    0 => Some(t!("no se sabe dónde está el archivo")),
                    1 => None,
                    _ => Some(t!("son varios archivos")),
                }),
            );
        }
    }
    // Lo que falta o se apartó no se mira: volvería a bajarse.
    if f.motor == EngineKind::Rqbit
        && f.viva
        && f.tamano.is_some()
        && !f.comprobando
        && !matches!(estado, Situacion::SinArchivo(_) | Situacion::ConMalware)
    {
        let ocupada = s.cambiando.contains_key(&f.id);
        hay(
            Que::Comprobar,
            *COMPROBAR_TROZOS,
            ocupada.then_some(t!("espera a que acabe lo que está haciendo")),
        );
    }
    if estado == Situacion::Terminada
        && !matches!(
            s.verificaciones.get(&f.id),
            None | Some(Verificacion::Analizando)
        )
    {
        hay(Que::Analizar, t!("Analizar otra vez"), None);
    }
    if estado == Situacion::ConMalware && s.apartados.iter().flatten().any(|a| a.es_de(&f.id)) {
        hay(Que::Cuarentena, t!("Ver lo apartado…"), None);
    }
    hay(
        Que::Quitar,
        if s.propias.contains(&f.id) {
            t!("Dejar de compartir…")
        } else if sin_apartar(s, &f.id) {
            // Lo que se busca con algo así delante es quitarlo del disco: su cuadro lo ofrece.
            t!("A la Papelera…")
        } else if f.terminada() {
            t!("Quitar de la lista…")
        } else {
            t!("Quitar…")
        },
        None,
    );
    // Lo que ya es de la Biblioteca se ordena también desde aquí.
    let suyos = s.biblioteca.de_la_descarga(&f.id);
    if acabada && !suyos.is_empty() {
        let mut hay = |que: Que, nombre: &str, no: Option<&str>| {
            lista.push(Opcion {
                que,
                nombre: nombre.to_owned(),
                no: no.map(str::to_owned),
            });
        };
        hay(Que::Duplicar, t!("Duplicar"), no);
        hay(Que::Comprimir, t!("Comprimir…"), no);
        if let ([_], Some(ruta)) = (&suyos[..], ruta) {
            if libros::se_pasa_a_epub(ruta) {
                hay(Que::Epub, t!("Pasar a EPUB"), no);
            }
            if let Some(nombre) = biblioteca::al_lector::nombre(s, ruta) {
                hay(Que::Lector, &nombre, no);
            }
        }
        // Una temporada se marca entera.
        let fichas = || suyos.iter().filter_map(|e| s.biblioteca.ficha(e.id));
        let avance = |f: &Ficha| biblioteca::avance(s, f);
        if let Some(verbo) = fichas().find_map(|f| crate::vistos::verbo(f, avance(f))) {
            let ya = fichas()
                .filter(|f| crate::vistos::verbo(f, avance(f)).is_some())
                .all(|f| avance(f).is_some_and(|a| a >= 1.0));
            hay(Que::Visto, &crate::vistos::opcion(verbo, ya), None);
        }
        let favorita = suyos.iter().all(|e| e.favorito);
        let adulta = suyos
            .iter()
            .all(|e| s.biblioteca.ficha(e.id).is_some_and(|f| f.adulta));
        hay(Que::Favorito, a_favoritos(favorita), None);
        hay(Que::Coleccion, t!("Añadir a una colección…"), None);
        hay(Que::Adultos, para_adultos(adulta), None);
    }
    // Lo que no es vídeo ni audio se mira en su visor, cuando está entero.
    let especie = visor::especie_de(s, f);
    if acabada && (ruta.is_some() || no.is_some()) && visor::tiene_visor(especie) {
        lista.insert(
            0,
            Opcion {
                que: Que::Ver,
                // Una pieza en tres dimensiones se ve, no se lee.
                nombre: visor::verbo_de(s, f).to_owned(),
                no: no.map(str::to_owned),
            },
        );
    }
    lista
}

textos! { const AL_MOVIL: &str = t!("Pasar a un móvil…"); }

fn para_adultos(ya: bool) -> &'static str {
    if ya {
        *NO_ES_PARA_ADULTOS
    } else {
        *ES_PARA_ADULTOS
    }
}

fn a_favoritos(ya: bool) -> &'static str {
    if ya {
        t!("Quitar de Favoritos")
    } else {
        *A_FAVORITOS
    }
}

/// Lo mismo para un archivo de la Biblioteca, sea o no de una descarga. Lo que es de la descarga entera
/// (jugar, instalar, compartir, convertir) sale de [`opciones`]; lo demás se hace con su archivo.
pub fn opciones_de(s: &State, fila: Option<&Fila>, f: &Ficha) -> Vec<Opcion> {
    let e = &f.e;
    if f.de_servidor() {
        return de_servidor(s, f);
    }
    let mut lista = Vec::new();
    let mut hay = |que: Que, nombre: &str, no: Option<&str>| {
        lista.push(Opcion {
            que,
            nombre: nombre.to_owned(),
            no: no.map(str::to_owned),
        });
    };
    let donde = biblioteca::donde(s, fila, e);
    let llega = biblioteca::acceso(s, fila, e);
    let malo = biblioteca::es_malo(s, fila, e);
    // Por qué no se puede tocar, y por qué no se puede leer.
    let lejos = match &donde {
        Donde::DiscoFuera(disco) => Some(tf!("conecta el disco «{disco}»")),
        Donde::Falta => Some(t!("ya no está donde estaba").to_owned()),
        Donde::Aqui | Donde::EnLaNube | Donde::EnServidor(_) => None,
    };
    let sin_mirar = match llega {
        _ if malo => Some(t!("el análisis encontró malware")),
        Acceso::Libre => None,
        Acceso::ConCuidado => Some(t!("sin garantías")),
        Acceso::No => Some(t!("falta analizarla")),
    };
    let no = lejos.as_deref().or(sin_mirar);
    // Mirarlo por dentro se lo traería entero.
    let en_la_nube = (donde == Donde::EnLaNube).then_some(t!("está en iCloud: ábrelo antes"));
    let sin_bajar = no.or(en_la_nube);
    let fijo = lejos
        .as_deref()
        .or(malo.then_some(t!("el análisis encontró malware")))
        .or(e
            .solo_lectura
            .then_some(t!("su disco no deja cambiar nada")));

    let entera = fila.is_some_and(|d| d.ruta.as_deref().map(Path::new) == Some(e.ruta.as_path()));
    // Lo que se comparte desde donde está no se mueve: se lleva una copia.
    let suya = fila.is_some_and(|d| s.propias.contains(&d.id));
    let se_queda = fila.is_some_and(|d| {
        suya || d.motor == EngineKind::Amule || d.motor == EngineKind::Rqbit && !entera
    });
    let como = match fila {
        Some(d) if e.paquete => visor::como_se_abre(s, Cosa::Descarga(d)),
        Some(d) => visor::como_se_abre(s, Cosa::DeDescarga(d, &e.ruta)),
        None => visor::como_se_abre(s, Cosa::Suya(&e.ruta)),
    };
    let especie = como.especie;
    if matches!(como.con, Con::Reproductor(_) | Con::Visor) {
        hay(Que::Ver, como.verbo, no);
    }
    if matches!(como.con, Con::Reproductor(Clase::Video)) {
        if !undaload_engines::disco::es_imagen(&e.ruta) {
            hay(Que::Tele, t!("Ver en la tele…"), no);
        }
        hay(Que::Continuacion, t!("Poner a continuación"), no);
        hay(Que::EnOtra, t!("Abrir en otra ventana"), no);
        hay(Que::SinApuntar, t!("Ver sin apuntarlo"), no);
    }
    let avance = biblioteca::avance(s, f);
    if let Some(verbo) = crate::vistos::verbo(f, avance) {
        let ya = avance.is_some_and(|a| a >= 1.0);
        hay(Que::Visto, &crate::vistos::opcion(verbo, ya), None);
    }
    let que_es = (!e.paquete).then(|| crate::que_es::hace_falta(&e.ruta));
    if que_es == Some(true) {
        hay(Que::QueEs, t!("Qué es…"), lejos.as_deref().or(en_la_nube));
    }
    if crate::que_es::trae_cosas(&e.ruta) {
        hay(Que::Dentro, t!("Ver lo que trae"), sin_bajar);
    }
    hay(Que::Mirar, t!("Vista rápida"), no);
    // Una imagen de disco puede llevar una película y además un programa.
    let programa = (especie == Especie::Programa || TipoArchivo::de(&e.ruta).alto_riesgo())
        .then_some(t!("puede ejecutar código: ábrelo desde el Finder"));
    // Lo que la app no enseña y es de un solo archivo: se abre con lo suyo, o se va a por ello.
    let sigue = (que_es == Some(true) && no.is_none())
        .then(|| visto::seguir(s, &e.ruta))
        .flatten();
    let con_la_suya = match &sigue {
        Some(Seguir::Con(nombre)) => nombre.as_str(),
        _ => t!("Abrir con su app"),
    };
    hay(Que::Abrir, con_la_suya, no.or(programa));
    // De lo que ya no está en la lista no hay dónde explicar el análisis: se enseña, y se ofrece analizarlo.
    let sin_descarga = fila.is_none();
    let finder = if sin_descarga && !malo {
        lejos.as_deref()
    } else {
        no
    };
    hay(Que::Finder, t!("Mostrar en el Finder"), finder);
    if que_es == Some(false) {
        hay(Que::QueEs, t!("Qué es…"), lejos.as_deref().or(en_la_nube));
    }
    // De lo que no bajó la app no consta nada, y también se puede mirar.
    if sin_descarga && (llega != Acceso::Libre || !e.bajado) {
        let nombre = if llega == Acceso::Libre {
            t!("Analizar")
        } else {
            t!("Analizar ahora")
        };
        hay(Que::Analizar, nombre, lejos.as_deref().or(en_la_nube));
    }

    if !entera {
        let suyo = visto::clave_de_ruta(&e.ruta);
        if no.is_none() && crate::jugar::en_su_carpeta(s, &suyo).is_some() {
            hay(Que::Jugar, t!("Jugar"), None);
        } else if no.is_none() && crate::de_windows::se_juega(s, &suyo) {
            let verbo = crate::de_windows::verbo(s, &suyo, &e.ruta);
            hay(Que::Jugar, verbo, None);
        }
        let de_programa = no.is_none().then(|| visto::oferta(s, &suyo)).flatten();
        if let Some(o) = &de_programa {
            if o.abrir {
                hay(Que::AbrirApp, t!("Abrir"), None);
            }
            if let Some((nombre, no)) = &o.instalar {
                hay(Que::Instalar, nombre, no.as_deref());
            }
        }
        match &sigue {
            _ if de_programa.is_some() => {}
            Some(Seguir::Conseguir(nombre)) => hay(Que::Conseguir, nombre, None),
            Some(Seguir::AlMovil) => hay(Que::AlMovil, *AL_MOVIL, None),
            Some(Seguir::Con(_)) | None => {}
        }
    }

    // Lo que solo tiene sentido con la descarga entera.
    if let Some(d) = fila.filter(|_| entera) {
        let suyas = opciones(s, d);
        lista.extend(suyas.into_iter().filter(|o| {
            matches!(
                o.que,
                Que::Jugar
                    | Que::Instalar
                    | Que::AbrirApp
                    | Que::Conseguir
                    | Que::AlMovil
                    | Que::OtraVez
                    | Que::Compartir
                    | Que::Descomprimir
                    | Que::Clave
                    | Que::Rehacer
                    | Que::Salvar
                    | Que::Trozo
                    | Que::Ordenar
                    | Que::Convertir
                    | Que::Montar
                    | Que::Publicar
                    | Que::Analizar
                    | Que::Cuarentena
            )
        }));
    }
    let mut hay = |que: Que, nombre: &str, no: Option<&str>| {
        lista.push(Opcion {
            que,
            nombre: nombre.to_owned(),
            no: no.map(str::to_owned),
        });
    };
    let sin_sitio = e.solo_lectura.then_some(t!("su disco no deja escribir"));
    // De un disco no se saca un archivo: se ve entero.
    let disco = undaload_engines::disco::es_imagen(&e.ruta);
    if !e.paquete && !disco && especie == Especie::Video {
        hay(
            Que::Formato,
            t!("Convertir a HEVC, ProRes o GIF…"),
            sin_bajar.or(sin_sitio),
        );
    }
    if !e.paquete && !disco && matches!(especie, Especie::Video | Especie::Musica) {
        hay(
            Que::Sonido,
            if especie == Especie::Video {
                t!("Sacar el sonido…")
            } else {
                t!("Convertir a MP3, AAC o FLAC…")
            },
            sin_bajar.or(sin_sitio),
        );
    }
    // Un torrent en marcha compara cada trozo con el suyo, que es más seguro.
    let con_sus_trozos = entera && fila.is_some_and(|d| d.motor == EngineKind::Rqbit && d.viva);
    if !e.paquete && !con_sus_trozos && undaload_engines::enteros::se_puede(&e.ruta) {
        hay(Que::Enteros, t!("Comprobar que está entero"), sin_bajar);
    }
    if !e.paquete {
        if libros::se_pasa_a_epub(&e.ruta) {
            hay(Que::Epub, t!("Pasar a EPUB"), sin_bajar.or(sin_sitio));
        }
        if let Some(nombre) = biblioteca::al_lector::nombre(s, &e.ruta) {
            hay(Que::Lector, &nombre, sin_bajar);
        }
    }
    // De una descarga entera ya se ha dicho. De un archivo suelto, se hace con él.
    if !entera {
        if especie == Especie::Video && !disco {
            hay(
                Que::Convertir,
                t!("Convertir para la tele"),
                sin_bajar.or(sin_sitio),
            );
        }
        if undaload_engines::descomprimir::es_comprimido(&e.ruta) {
            hay(
                Que::Descomprimir,
                t!("Descomprimir"),
                sin_bajar.or(sin_sitio),
            );
        }
    }
    // Dentro de un torrent, el nombre sí se puede cambiar por su motor.
    let copia_al_nombrar = suya || fila.is_some_and(|d| d.motor == EngineKind::Amule);
    if copia_al_nombrar {
        hay(
            Que::Nombre,
            t!("Copiar con otro nombre…"),
            fijo.or(sin_bajar),
        );
    } else {
        hay(Que::Nombre, t!("Cambiar el nombre…"), fijo);
    }
    if se_queda {
        hay(
            Que::Mover,
            t!("Llevar una copia a otra carpeta…"),
            sin_bajar,
        );
    } else {
        hay(Que::Mover, t!("Mover a otra carpeta…"), fijo);
    }
    hay(Que::Duplicar, t!("Duplicar"), sin_bajar.or(sin_sitio));
    hay(Que::Comprimir, t!("Comprimir…"), sin_bajar.or(sin_sitio));
    hay(
        Que::Enviar,
        t!("Enviar por AirDrop, Mensajes o Correo…"),
        sin_bajar,
    );

    // Lo que baja o ya comparte un motor se dice con su descarga.
    if sin_descarga && !e.paquete {
        hay(
            Que::Publicar,
            t!("Compartir con cualquiera por torrent y eD2k…"),
            sin_bajar,
        );
    }

    if especie == Especie::Video && !f.adulta {
        let nombre = if f.obra.is_some() {
            t!("No es esta…")
        } else {
            t!("Decir qué es…")
        };
        hay(Que::Obra, nombre, None);
    } else if biblioteca::suyos::es_de(f.l.clase) && !f.adulta {
        hay(Que::Obra, t!("Corregir título y autor…"), None);
    }
    hay(Que::Favorito, a_favoritos(e.favorito), None);
    hay(Que::Coleccion, t!("Añadir a una colección…"), None);
    hay(Que::Adultos, para_adultos(f.adulta), None);
    hay(Que::Etiquetas, t!("Etiquetas…"), fijo);
    hay(
        Que::Papelera,
        t!("Mover a la Papelera"),
        // Con malware y sin descarga, tirarlo es la salida.
        lejos
            .as_deref()
            .or((malo && !sin_descarga).then_some(t!("el análisis encontró malware")))
            .or(e
                .solo_lectura
                .then_some(t!("su disco no deja cambiar nada")))
            .or(suya.then_some(t!("lo compartes desde ahí: deja antes de compartirlo"))),
    );
    lista
}

/// Lo de un servidor de casa se ve y se marca. Sus archivos son del servidor: ni se mueven, ni se borran, ni se tocan.
fn de_servidor(s: &State, f: &Ficha) -> Vec<Opcion> {
    let visto = biblioteca::avance(s, f).is_some_and(|a| a >= 1.0);
    let visto = crate::vistos::opcion("visto", visto);
    [
        (Que::Ver, Clase::Video.verbo(), None),
        (Que::Tele, t!("Ver en la tele…"), None),
        (Que::Continuacion, t!("Poner a continuación"), None),
        (Que::EnOtra, t!("Abrir en otra ventana"), None),
        (Que::SinApuntar, t!("Ver sin apuntarlo"), None),
        (Que::Visto, &visto, None),
        (Que::Favorito, a_favoritos(f.e.favorito), None),
        (Que::Coleccion, t!("Añadir a una colección…"), None),
    ]
    .map(|(que, nombre, no)| Opcion {
        que,
        nombre: nombre.to_owned(),
        no: no.map(str::to_owned),
    })
    .into()
}

/// Lo que se hace con el archivo de una terminada: cambiarle el nombre, moverlo, sacar lo que trae…
fn trabajos(s: &State, f: &Fila, no: Option<&str>, hay: &mut impl FnMut(Que, &str, Option<&str>)) {
    let ocupada = s
        .cambiando
        .contains_key(&f.id)
        .then_some(t!("hay otro cambio en marcha"));
    let parado = (f.motor == EngineKind::Rqbit && !f.viva)
        .then_some(t!("los torrents aún no han arrancado"));
    let de_ed2k = f.motor == EngineKind::Amule;
    hay(
        Que::Nombre,
        t!("Cambiar el nombre…"),
        no.or(de_ed2k.then_some(t!("eD2k lo comparte por su nombre")))
            .or(parado)
            .or(ocupada),
    );
    hay(
        Que::Mover,
        t!("Mover a otra carpeta…"),
        no.or(de_ed2k.then_some(t!("eD2k lo comparte desde la suya")))
            .or(parado)
            .or(ocupada),
    );
    let ruta = f.ruta.as_deref().map(Path::new);
    match crate::encargo::clase(s, f) {
        // Mientras se descomprime no se ofrece otra vez: quedan la pausa y dejarlo.
        _ if s.comprimidos.en_marcha.contains_key(&f.id) => {}
        "comprimido" => hay(Que::Descomprimir, t!("Descomprimir"), no),
        "carpeta" => {
            hay(Que::Descomprimir, t!("Descomprimir lo que traiga"), no);
            hay(Que::Ordenar, t!("Ordenar en una carpeta nueva"), no);
        }
        "vídeo" => {
            if ruta.is_some_and(|r| Clase::de(r).is_none()) {
                hay(Que::Ordenar, t!("Ordenar en una carpeta nueva"), no);
            }
            hay(Que::Convertir, t!("Convertir para la tele"), no);
        }
        _ => {}
    }
    if ruta.is_some_and(instalar::montable) {
        hay(Que::Montar, t!("Montar, solo para leer"), no);
    }
}

/// Lo siguiente que querría la persona con ella: el botón grande, en cualquier pantalla. Si algo va mal, lo que lo
/// arregla; si no, usarla. Mirar qué lleva un paquete o abrir una explicación es lo que queda cuando no hay más.
pub fn lo_que_toca(s: &State, f: &Fila, opciones: &[Opcion]) -> Option<Que> {
    // De uno con contraseña el análisis no puede decir nada: escribirla es lo que lo arregla.
    let del_comprimido = [Que::Clave, Que::Salvar, Que::Trozo]
        .into_iter()
        .find(|q| ofrece(opciones, *q).is_some());
    let arregla = || {
        salida::salida(s, f).filter(|que| *que != Que::Quitar && ofrece(opciones, *que).is_some())
    };
    del_comprimido.or_else(arregla).or_else(|| {
        let bajando = matches!(situacion(s, f), Situacion::Bajando | Situacion::Comprobando);
        let ruta = Path::new(f.ruta.as_deref().unwrap_or(&f.nombre));
        usarlo(
            s,
            ruta,
            visor::especie_de(s, f),
            opciones,
            |que| match que {
                // Otro enlace arregla uno caducado; si va bien, no hace falta.
                Que::OtroEnlace => s.caducadas.contains(&f.id),
                Que::Marcha => !bajando,
                _ => true,
            },
        )
    })
}

/// Con qué se usa, aunque haya algo que arreglar: su primer botón en la lista. Nada si aún no se puede.
pub fn como_se_usa(s: &State, f: &Fila, opciones: &[Opcion]) -> Option<Que> {
    let ruta = Path::new(f.ruta.as_deref().unwrap_or(&f.nombre));
    usarlo(s, ruta, visor::especie_de(s, f), opciones, |que| {
        matches!(
            que,
            Que::Ver
                | Que::Jugar
                | Que::Instalar
                | Que::AbrirApp
                | Que::Abrir
                | Que::AlMovil
                | Que::Conseguir
                | Que::Descomprimir
        )
    })
    // «Abrir» a secas no dice con qué, y en la lista ya está el Finder.
    .filter(|q| *q != Que::Abrir || matches!(visto::seguir(s, ruta), Some(Seguir::Con(_))))
}

/// Un aviso, cada vez más corto: por donde se puede dejar sin que diga otra cosa y, al final, `en_pocas_palabras`. Un aviso
/// no se corta: donde no cabe, se dice con menos.
pub fn cada_vez_mas_corto(entero: &str, en_pocas_palabras: &[&str]) -> Vec<String> {
    const DONDE: [&str; 9] = [". ", "。", "; ", "；", ": ", "：", " · ", " (", "（"];
    // Lo que va entre comillas es un nombre: por ahí no se deja.
    let suelto = |t: &str| {
        [("«", "»"), ("“", "”")]
            .iter()
            .all(|(abre, cierra)| t.matches(abre).count() == t.matches(cierra).count())
    };
    let mut hay: Vec<String> = DONDE
        .iter()
        .filter_map(|donde| Some(entero.split_once(donde)?.0))
        .filter(|t| !t.is_empty() && suelto(t))
        .chain([entero])
        .map(str::to_owned)
        .collect();
    hay.sort_by_key(|t| std::cmp::Reverse(t.chars().count()));
    hay.dedup();
    hay.extend(en_pocas_palabras.iter().map(|t| (*t).to_owned()));
    hay
}

/// Por qué avisa una, donde no cabe entero: de más a menos largo. Entero va en su ficha y al señalarla.
pub fn en_pocas_palabras(s: &State, f: &Fila) -> Vec<&'static str> {
    if let Some((falta, _)) = s.faltas.get(&f.id)
        && matches!(situacion(s, f), Situacion::Parada(_))
    {
        return por_la_cuenta(*falta);
    }
    if let Some(puerta) = s.en_la_puerta.get(&f.id)
        && matches!(situacion(s, f), Situacion::Parada(_))
    {
        use undaload_engines::directa::Pega;
        return match puerta.que {
            Pega::Faltan => vec![t!("Pide usuario y contraseña"), t!("Pide entrar")],
            Pega::NoValen => vec![t!("La contraseña no vale"), t!("No la acepta")],
            Pega::Callada => vec![t!("En privado no se entra"), t!("Pide entrar")],
        };
    }
    if crate::cuentas_web::la_pide(s, f) {
        return vec![t!("Pide entrar con tu cuenta"), t!("Pide entrar")];
    }
    if matches!(situacion(s, f), Situacion::Parada(m) if video::ya_no_esta(&m)) {
        return vec![t!("Ya no está en su web"), t!("Ya no está")];
    }
    if let Some(op) = crate::opinion::si_avisa(s.opiniones.get(&f.id))
        && situacion(s, f) == Situacion::Terminada
        && !matches!(s.verificaciones.get(&f.id), Some(Verificacion::Hecha(r)) if r.parcial)
    {
        return por_lo_que_opina(op);
    }
    vec![en_dos_palabras(s, f)]
}

/// Lo que pide su sitio.
fn por_la_cuenta(falta: undaload_sources::cuentas::Falta) -> Vec<&'static str> {
    use undaload_sources::cuentas::Que as Pide;
    match falta.que {
        Pide::SinCuenta => vec![t!("Pide una cuenta"), t!("Sin cuenta")],
        Pide::Caducada if falta.sitio.se_entra() => {
            vec![t!("Tu sesión ya no vale"), t!("Sin sesión")]
        }
        Pide::Caducada => vec![t!("Tu clave ya no vale"), t!("Sin clave")],
        Pide::SinPermiso => vec![t!("Tu cuenta no llega a esto"), t!("Sin permiso")],
        Pide::Condiciones => vec![t!("Pide aceptar sus condiciones"), t!("Por aceptar")],
        Pide::PorAprobar => vec![t!("Falta que te den permiso"), t!("Por aprobar")],
        Pide::Callada => vec![t!("En privado no usa tu cuenta"), t!("Sin cuenta")],
    }
}

/// Qué ha visto Undine que no encaja.
fn por_lo_que_opina(op: &undaload_brain::opinar::Opinion) -> Vec<&'static str> {
    let programa = op.motivo.to_lowercase().contains("programa");
    let visto = match op.hecho.as_str() {
        "tipo_real" | "contenido" if programa => t!("Dentro hay un programa"),
        "nombre" | "pedido" => t!("El nombre no encaja"),
        "tamano" => t!("El tamaño no encaja"),
        "tipo_real" => t!("No es lo que dice ser"),
        "contenido" => t!("Lo de dentro no encaja"),
        "firma" => t!("La firma no encaja"),
        "opiniones_red" => t!("Otros avisan de algo"),
        _ => t!("Algo no encaja"),
    };
    vec![visto, t!("Con dudas")]
}

fn en_dos_palabras(s: &State, f: &Fila) -> &'static str {
    match situacion(s, f) {
        Situacion::ConMalware if sin_apartar(s, &f.id) => t!("No lo abras"),
        Situacion::ConMalware => t!("Con malware"),
        Situacion::SinArchivo(falta) | Situacion::SinNoticias(Some(falta)) => match falta {
            EnDisco::Falta => t!("No está"),
            EnDisco::SinDisco(_) => t!("Sin su disco"),
            EnDisco::SinPoderMirar(_) | EnDisco::Buscando => t!("No se ve"),
        },
        Situacion::Ed2kApagado => t!("eD2k apagado"),
        Situacion::SinMotor(_) | Situacion::SinNoticias(None) => t!("Sin arrancar"),
        Situacion::SuyaParada(_) => t!("Parada"),
        Situacion::Parada(_) if s.caducadas.contains(&f.id) => que_le_pasa_al_enlace(s, f),
        Situacion::Parada(motivo) => match s.causas.get(&f.id) {
            Some(causa) => de_su_causa_en_dos_palabras(*causa, &motivo),
            None => por_que_en_dos_palabras(&motivo),
        },
        Situacion::Terminada => match s.verificaciones.get(&f.id) {
            Some(Verificacion::Fallo(_)) => t!("Sin analizar"),
            Some(Verificacion::Hecha(r)) if r.parcial || !r.sin_analizar.is_empty() => {
                t!("Sin analizar")
            }
            _ if visto::aviso(s, &f.id).is_some_and(|(sirve, _)| !sirve) => t!("No va aquí"),
            _ => t!("Con dudas"),
        },
        Situacion::Suya { .. }
        | Situacion::Comprobando
        | Situacion::Bajando
        | Situacion::EnCola(_)
        | Situacion::EnPausa => t!("Esperando"),
    }
}

fn motivo_desconocido(motivo: &str) -> bool {
    let dicho = undaload_idioma::frase(motivo);
    motivo.trim().is_empty() || dicho.starts_with(t!("Se ha parado sin decir por qué"))
}

/// Lo mismo de un motivo.
pub fn por_que_en_dos_palabras(motivo: &str) -> &'static str {
    de_su_causa_en_dos_palabras(salud::CausaFallo::clasificar_texto(motivo, None), motivo)
}

/// Lo mismo, si quien falló ya dijo la causa: por la frase, a un proxy que no se encuentra se le llama su web.
fn de_su_causa_en_dos_palabras(causa: salud::CausaFallo, motivo: &str) -> &'static str {
    use salud::CausaFallo;
    if video::ya_no_esta(motivo) {
        return t!("Ya no está");
    }
    match causa {
        CausaFallo::DiscoLleno => t!("Sin espacio"),
        CausaFallo::VolumenDesconectado => t!("Sin su disco"),
        CausaFallo::CarpetaSoloLectura => t!("Sin permiso"),
        CausaFallo::CarpetaAusente => t!("Sin carpeta"),
        CausaFallo::RedCaida => t!("Sin conexión"),
        CausaFallo::Servidor => t!("Falla su web"),
        CausaFallo::AtascadoMetadatos | CausaFallo::AtascadoUltimoTrozo => t!("Sin nadie"),
        CausaFallo::Otro if undaload_engines::fallos::pide_otro_disco(motivo) => {
            t!("No cabe en su disco")
        }
        // Que se ha parado, a secas, solo si no se sabe más.
        CausaFallo::Otro if motivo_desconocido(motivo) => t!("Se ha parado"),
        CausaFallo::Otro => t!("Con un error"),
    }
}

/// Lo que dice su botón donde el nombre entero no cabe: «Abrir», y con qué se lee al señalarlo.
pub fn boton_corto(o: &Opcion) -> Option<&'static str> {
    match o.que {
        Que::Abrir | Que::AbrirApp => Some(t!("Abrir")),
        Que::Instalar => Some(t!("Instalar")),
        Que::Conseguir if o.nombre == t!("Buscar otra versión") => Some(t!("Buscar otra")),
        Que::Conseguir => Some(t!("Conseguir")),
        Que::AlMovil => Some(t!("Al móvil")),
        _ => None,
    }
}

/// Lo mismo para un archivo de la Biblioteca.
pub fn lo_que_toca_de_suyo(s: &State, ruta: &Path, opciones: &[Opcion]) -> Option<Que> {
    usarlo(s, ruta, Especie::de(ruta), opciones, |que| {
        !matches!(que, Que::OtroEnlace | Que::Marcha)
    })
}

/// Con qué se usa algo de esa especie, de lo que se ofrece y `vale`.
fn usarlo(
    s: &State,
    ruta: &Path,
    especie: Especie,
    opciones: &[Opcion],
    vale: impl Fn(Que) -> bool,
) -> Option<Que> {
    const ORDEN: [Que; 14] = [
        Que::Ver,
        Que::Cuarentena,
        Que::Jugar,
        Que::Instalar,
        Que::AbrirApp,
        Que::Abrir,
        Que::AlMovil,
        Que::Conseguir,
        Que::Descomprimir,
        Que::OtraVez,
        Que::Encender,
        Que::HacerSitio,
        Que::Cuenta,
        Que::OtroEnlace,
    ];
    /// Si no hay nada de lo anterior.
    const SI_NO: [Que; 6] = [
        Que::Marcha,
        Que::Ver,
        Que::Mirar,
        Que::Abrir,
        Que::Finder,
        Que::Analizar,
    ];
    // De un paquete, un comprimido o lo que no se conoce, lo que hay aquí es una lista o una explicación.
    let se_ensena = !matches!(
        especie,
        Especie::Programa | Especie::Comprimido | Especie::Otro | Especie::Modelo
    );
    let en_su_orden = |que: Que| match que {
        Que::Ver => se_ensena,
        // Solo si se sabe con qué.
        Que::Abrir => matches!(visto::seguir(s, ruta), Some(Seguir::Con(_))),
        Que::Descomprimir => especie == Especie::Comprimido,
        _ => true,
    };
    let hay = |que: Que| ofrece(opciones, que).is_some() && vale(que);
    ORDEN
        .into_iter()
        .find(|q| hay(*q) && en_su_orden(*q))
        .or_else(|| SI_NO.into_iter().find(|q| hay(*q)))
}

/// Esa opción, si se puede elegir ahora.
pub fn ofrece(opciones: &[Opcion], que: Que) -> Option<&Opcion> {
    opciones.iter().find(|o| o.que == que && o.no.is_none())
}

/// La orden que la detiene o la reanuda, si la admite, con su nombre.
pub fn marcha(s: &State, f: &Fila) -> Option<(&'static str, Orden)> {
    match situacion(s, f) {
        // Una emisión no espera: al pararla se queda lo grabado.
        Situacion::Bajando if crate::grabar::es_grabacion(s, &f.id) => {
            Some((*crate::grabar::TERMINAR, Orden::Pausar))
        }
        Situacion::Bajando => Some((t!("Pausar"), Orden::Pausar)),
        // Continuarla no la adelanta: espera a que su motor tenga un hueco.
        Situacion::EnCola(Turno::DeSuMotor) => Some((t!("Pausar"), Orden::Pausar)),
        // Y a una que espera en la cola de todas, pulsarlo le da su sitio ya.
        Situacion::EnCola(_) => Some((t!("Empezar ya"), Orden::Seguir)),
        Situacion::EnPausa => Some((t!("Continuar"), Orden::Seguir)),
        // Lo que sigue solo cuando se arregla la causa no hay que reintentarlo.
        Situacion::Parada(motivo) if salud::sigue_sola(&motivo) => None,
        // Lo que su web ha quitado no vuelve por pedirlo otra vez.
        Situacion::Parada(motivo) if video::ya_no_esta(&motivo) => None,
        Situacion::Parada(_) => Some((t!("Reintentar"), Orden::Seguir)),
        // aMule ya no la tiene y no llegó a acabar: se le puede volver a pedir.
        Situacion::SinNoticias(Some(EnDisco::Falta)) => Some((t!("Continuar"), Orden::Seguir)),
        Situacion::Comprobando if f.estado == EstadoDescarga::Descargando => {
            Some((t!("Pausar"), Orden::Pausar))
        }
        _ => None,
    }
}

/// ¿La pararía «Pausar todas»? También lo que espera y lo que seguiría solo.
pub fn se_puede_pausar(s: &State, f: &Fila) -> bool {
    match situacion(s, f) {
        // Lo que no se graba se pierde: «todas» no cuenta las emisiones.
        Situacion::Bajando if crate::grabar::es_grabacion(s, &f.id) => false,
        Situacion::Bajando | Situacion::EnCola(_) => true,
        Situacion::Comprobando => f.estado == EstadoDescarga::Descargando,
        Situacion::Parada(motivo) => salud::sigue_sola(&motivo),
        _ => false,
    }
}

/// ¿La continuaría «Continuar todas»? Lo terminado que alguien paró no vuelve a compartirse.
pub fn se_puede_seguir(s: &State, f: &Fila) -> bool {
    situacion(s, f) == Situacion::EnPausa
}

/// ¿Está para verse u oírse desde aquí? También mientras baja, salvo un vídeo de una página: la imagen y el
/// sonido llegan por separado y se juntan al final.
pub fn se_puede_ver(s: &State, f: &Fila) -> bool {
    match situacion(s, f) {
        Situacion::Terminada | Situacion::Suya { .. } => true,
        Situacion::Bajando => match f.motor {
            EngineKind::Rqbit => true,
            // Hasta que ha llegado algo no se sabe ni lo que mide.
            EngineKind::Directa => f.progreso > 0.0 && f.tamano.is_some(),
            EngineKind::Amule => {
                f.tamano.unwrap_or_default() as f64 * f.progreso / 100.0 >= UN_TROZO as f64
            }
            EngineKind::Video => false,
        },
        _ => false,
    }
}

/// De eD2k no se sabe si algo vale hasta que está entero uno de sus trozos.
const UN_TROZO: u64 = undaload_engines::compartir::ED2K_TAMANO_BLOQUE as u64;

/// ¿Hay una app a la que dársela? Lo que puede ejecutar código solo se enseña en el Finder.
pub fn se_abre(f: &Fila) -> bool {
    f.ruta
        .as_deref()
        .is_some_and(|r| !r.is_empty() && !TipoArchivo::de(Path::new(r)).alto_riesgo())
}

/// Dónde está lo suyo, si ha terminado y no hay nada que preguntar antes de tocarlo. Los de un torrent
/// suelto en una carpeta con cosas de otros son sus archivos, y no la carpeta.
pub fn a_mano(s: &State, f: &Fila) -> Option<Vec<PathBuf>> {
    let lista = opciones(s, f);
    ofrece(&lista, Que::Mirar)?;
    Some(lo_suyo(s, f)).filter(|r| !r.is_empty())
}

/// Lleva malware y sigue en su sitio, porque no se pudo llevar a la cuarentena.
pub fn sin_apartar(s: &State, id: &str) -> bool {
    matches!(s.verificaciones.get(id), Some(Verificacion::Hecha(r)) if !r.sin_aislar.is_empty())
}

/// Lo que hay de ella en el disco.
pub fn lo_suyo(s: &State, f: &Fila) -> Vec<PathBuf> {
    if let Some(sueltos) = s.sueltos.get(&f.id) {
        return sueltos.clone();
    }
    let ruta = f.ruta.as_deref().filter(|r| !r.is_empty());
    ruta.map(PathBuf::from).into_iter().collect()
}

pub mod salida;
pub use salida::salida;

#[cfg(test)]
pub(crate) mod matriz;
#[cfg(test)]
mod salidas;

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_engines::verificacion::Resumen;

    #[test]
    fn solo_lo_limpio_se_abre_sin_preguntar() {
        let limpio = Resumen {
            analizados: 2,
            motores: vec!["clamscan".into()],
            ..Resumen::default()
        };
        let ver = |r: Resumen| de_analisis(Some(&Verificacion::Hecha(r)));
        assert_eq!(ver(limpio.clone()), Acceso::Libre);
        assert_eq!(de_analisis(None), Acceso::No);
        assert_eq!(de_analisis(Some(&Verificacion::Analizando)), Acceso::No);
        let fallo = Verificacion::Fallo("x".into());
        assert_eq!(de_analisis(Some(&fallo)), Acceso::ConCuidado);
        let mut dudoso = limpio.clone();
        dudoso.dudosos.push("a".into());
        assert_eq!(ver(dudoso), Acceso::ConCuidado);
        let sin_av = Resumen {
            parcial: true,
            motivo_parcial: Some("El antivirus (ClamAV 1.5.5) necesita macOS 14.8".into()),
            ..limpio.clone()
        };
        assert_eq!(ver(sin_av), Acceso::ConCuidado);
        let mut malo = limpio;
        malo.aislados.push("a".into());
        assert_eq!(ver(malo), Acceso::No);
    }

    /// Lo que no se da por bueno dice por qué al dejar el puntero, y lo que no cabe en el antivirus no dice que
    /// se haya comparado con sus firmas.
    #[test]
    fn la_explicacion_cuenta_lo_que_se_vio_y_no_mas() {
        use undaload_engines::explicacion::Hallazgo;
        let con = |suerte, cambia: fn(&mut Resumen)| {
            let mut r = Resumen {
                analizados: 1,
                motores: vec!["yara".into()],
                hallazgos: vec![Hallazgo {
                    archivo: "a.exe".into(),
                    suerte,
                    por_que: vec!["Se hace pasar por un vídeo y es un programa".into()],
                }],
                ..Resumen::default()
            };
            cambia(&mut r);
            del_analisis(&Verificacion::Hecha(r))
        };
        for (suerte, cambia) in [
            (
                Suerte::Apartado,
                (|r| r.aislados.push("a.exe".into())) as fn(&mut Resumen),
            ),
            (Suerte::SinApartar, |r| r.sin_aislar.push("a.exe".into())),
            (Suerte::Recuperado, |r| r.recuperados.push("a.exe".into())),
            (Suerte::Dudoso, |r| r.dudosos.push("a.exe".into())),
        ] {
            let frase = con(suerte, cambia);
            assert_ne!(frase.tinte, Tinte::Bien, "{suerte:?}");
            let ayuda = frase.ayuda.expect("ayuda");
            assert!(ayuda.contains("Se hace pasar"), "{suerte:?}: {ayuda}");
            assert!(!ayuda.contains("Ninguno") && !ayuda.contains("No lleva"));
        }
        let grande = con(Suerte::SinLista, |_| {});
        assert_eq!(grande.tinte, Tinte::Bien);
        let ayuda = grande.ayuda.expect("ayuda");
        assert!(ayuda.contains("más de 2 GB"), "{ayuda}");
        assert!(!ayuda.contains("firmas"), "{ayuda}");
    }

    /// C12: con unas firmas de hace un mes no se sabe nada de lo de ahora.
    #[test]
    fn unas_firmas_viejas_se_dicen_y_unas_al_dia_van_en_la_explicacion() {
        let con = |dias: u64| {
            let mirado = 1_798_000_000;
            let v = Verificacion::Hecha(Resumen {
                analizados: 1,
                motores: vec!["clamscan".into(), "yara".into()],
                mirado: Some(mirado),
                firmas: Some(mirado - dias * DIA),
                ..Resumen::default()
            });
            del_analisis(&v)
        };
        let viejas = con(30);
        assert_eq!(viejas.tinte, Tinte::Aviso);
        assert!(viejas.texto.contains("23 nov 2026"), "{}", viejas.texto);
        let al_dia = con(1);
        assert_eq!(al_dia.tinte, Tinte::Bien);
        assert!(al_dia.ayuda.is_some_and(|a| a.contains("22 dic 2026")));
    }
}
