//! Programas de código abierto: qué se baja de un proyecto y cómo se instala.
//!
//! Instalar siempre pasa por lo mismo: descargar, comprobar la huella que publica la forja, analizar,
//! mirar quién firma la app y preguntar. Ni la persona ni el asistente pueden saltarse un paso.

pub(crate) mod de_paso;
#[cfg(test)]
mod pruebas;
pub mod visto;

use std::path::{Path, PathBuf};

use undaload_engines::directa;
use undaload_engines::fallos::{Motivo, Sirve};
use undaload_engines::instalar::{self, Paquete, Preparada};
use undaload_sources::SourceKind;
use undaload_sources::abierto::{self, Adjunto, Proyecto, Version};
use undaload_sources::explorar::{Equipo, Opcion};
use undaload_sources::huggingface::{self, Elegido};

use crate::altas::Pedido;
use crate::consultor;
use crate::errores::Sujeto;
use crate::explorar;
use crate::runtime::{self, Evento};
use crate::sitio;
use crate::state::{Alta, Dialogo, Resultado, State, Tono};

/// Dónde buscar programas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origen {
    /// En todas partes.
    #[default]
    Todo,
    /// Solo proyectos de código abierto.
    Abierto,
    /// Solo redes P2P.
    P2p,
}

impl Origen {
    /// Todos, en el orden en que se ofrecen.
    pub const TODOS: [Self; 3] = [Self::Todo, Self::Abierto, Self::P2p];
    /// Nombres visibles, en el mismo orden.
    pub const NOMBRES: [&str; 3] = ["Todo", "Código abierto", "De otras personas"];

    /// ¿Se pregunta a esta fuente?
    pub fn incluye(self, kind: undaload_sources::SourceKind) -> bool {
        match self {
            Self::Todo => true,
            // Casks incluye programas comerciales y sin licencia; solo «Todo» debe enseñarlos.
            Self::Abierto => abierto::es_forja(kind) && kind != SourceKind::HomebrewCasks,
            Self::P2p => !abierto::es_forja(kind),
        }
    }
}

/// Qué se baja de un proyecto.
#[derive(Clone, Debug, PartialEq)]
pub enum Que {
    /// El programa para este Mac.
    ParaMac,
    /// Lo mismo, si además se puede instalar desde aquí.
    ParaInstalar,
    /// El código fuente.
    Codigo,
    /// Un archivo concreto de la versión.
    Archivo(Adjunto),
}

/// Lo que se sabe de la última versión de un proyecto; `None` mientras se pregunta.
pub type Consulta = Option<Result<Option<Version>, String>>;

/// En qué punto está una instalación.
#[derive(Clone, Debug)]
pub enum Instalacion {
    /// Abriendo el paquete y comprobando la firma.
    Mirando,
    /// Falta que la persona diga que sí.
    Lista(Box<Preparada>),
    /// Es un paquete que tiene que abrir el Instalador de macOS.
    Paquete(Paquete),
    /// Copiando a Aplicaciones.
    Copiando,
    /// Instalada, y dónde.
    Hecha(PathBuf),
    /// No se pudo, y por qué.
    Fallo(Motivo),
}

/// Pregunta por la versión del proyecto abierto, si no se sabe ya.
pub fn pedir_version(s: &mut State) {
    let Some(abierto) = s.ficha() else { return };
    let (Some(proyecto), clave) = (abierto.proyecto.clone(), abierto.clave()) else {
        return;
    };
    if s.versiones.contains_key(&clave) {
        s.programas.de_paso.abierto(&clave);
        return;
    }
    s.versiones.insert(clave.clone(), None);
    let infra = s.entorno.infra();
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let version = consultor::version_de_hoy(&proyecto, &infra).await;
        buzon.enviar(Evento::Version(clave, version));
    });
}

/// Con qué se conoce el alta de `que`: varios archivos de una misma versión se pueden pedir a la vez.
pub(crate) fn clave_de_alta(r: &Resultado, que: &Que) -> String {
    match que {
        Que::Archivo(a) => format!("{} {}", r.clave(), a.url),
        _ => r.clave(),
    }
}

/// Baja algo de un proyecto. Con `instalar`, al terminar y salir limpio propone instalarlo.
pub fn bajar(s: &mut State, r: &Resultado, que: Que, instalar: bool) {
    // Con la versión sabida se sabe también cuánto ocupa.
    let tamano = match (&r.proyecto, s.versiones.get(&r.clave())) {
        (Some(p), Some(Some(Ok(v)))) => elegir(p, v.as_ref(), que.clone(), explorar::equipo(s))
            .ok()
            .and_then(|e| e.tamano()),
        _ => None,
    };
    let ya_esta = s.descarga_de(r).is_some_and(|f| f.terminada());
    if let Some(libre) = sitio::no_cabe(s, tamano.filter(|_| !ya_esta), None) {
        let titulo = r.proyecto.as_ref().map(|p| p.nombre.clone());
        let pendiente = sitio::Pendiente::Programa(Box::new(r.clone()), Box::new(que), instalar);
        sitio::preguntar(
            s,
            titulo.unwrap_or_default(),
            tamano.unwrap_or_default(),
            libre,
            pendiente,
        );
        return;
    }
    bajar_en(s, r, que, instalar, None);
}

/// Como [`bajar`], sin preguntar ya por el sitio y, si se da, en `destino`.
pub(crate) fn bajar_en(
    s: &mut State,
    r: &Resultado,
    que: Que,
    instalar: bool,
    destino: Option<PathBuf>,
) {
    if pedir(s, r, que, instalar, destino) {
        s.estallar();
    }
}

/// Da de alta algo de un proyecto; `false` si no se puede o ya se estaba añadiendo.
pub(crate) fn pedir(
    s: &mut State,
    r: &Resultado,
    que: Que,
    instalar: bool,
    destino: Option<PathBuf>,
) -> bool {
    let Some(proyecto) = r.proyecto.clone() else {
        return false;
    };
    let (clave, del_proyecto) = (clave_de_alta(r, &que), r.clave());
    if s.altas.get(&clave).is_some_and(|a| a.fallo.is_none()) {
        return false;
    }
    let pedido = Pedido::de_programa(r, &proyecto, &que, instalar, destino.clone());
    let decidido = runtime::decidir(s, &crate::reglas::Cosa::de_resultado(r), destino);
    let (decidido, contra) = match decidido {
        Ok(decidido) => (decidido, None),
        Err(motivo) => (crate::reglas::Decidido::default(), Some(motivo)),
    };
    let destino = decidido.carpeta.clone();
    let suya = clave.clone();
    let alta = Alta {
        titulo: proyecto.nombre.clone(),
        fallo: None,
        de_la_web: true,
        consulta: None,
        recibo: crate::procedencia::recibo(r),
        decidido,
        ..Alta::default()
    };
    let que_instala = que == Que::ParaInstalar;
    let sabida = s.versiones.get(&del_proyecto).cloned().flatten();
    // Los modelos van a su carpeta y los programas, a la suya.
    let tipo = runtime::tipo_de(r.hit.category);
    let infra = s.entorno.infra();
    let motores = s.entorno.motores();
    let buzon = s.entorno.buzon();
    let de = clave.clone();
    // Si la versión no se sabía, tampoco lo que ocupa: se mira en cuanto se sepa.
    let queda = destino.is_none().then(|| sitio::libre(s, None)).flatten();
    let sin_saber = !matches!(sabida, Some(Ok(_)));
    let equipo = explorar::equipo(s);
    runtime::dar_de_alta(s, clave, alta, None, async move {
        if let Some(motivo) = contra {
            return Err(motivo);
        }
        let version = match sabida {
            Some(Ok(v)) => Ok(v),
            _ => consultor::version(&proyecto, &infra).await,
        };
        // Uno que va entero, con sus carpetas, lo baja y lo coloca lo mismo que en Explorar.
        let mut entero = None;
        let fin = version
            .and_then(|v| elegir(&proyecto, v.as_ref(), que, equipo))
            .and_then(|e| {
                let a = &e.archivos[0];
                // Mejor saberlo antes de bajarlo.
                let nombre = Path::new(&a.nombre);
                let abre =
                    instalar::instalable(nombre) || que_instala && instalar::de_instalador(nombre);
                if (instalar || que_instala) && !abre {
                    return Err(tf!(
                        "Se publica como «{}», que tienes que abrir tú: descárgalo desde su ficha",
                        a.nombre
                    ));
                }
                Ok(e)
            })
            .and_then(|e| match (e.tamano(), queda) {
                (Some(ocupa), Some(queda)) if sin_saber && ocupa > queda => {
                    Err(sitio::frase(ocupa, queda))
                }
                _ => Ok(e),
            })
            .and_then(|e| {
                let juntos = e.archivos;
                let carpeta = destino.or_else(|| motores.carpeta_para(tipo).ok());
                if let Some(opcion) = e.entero {
                    let raiz = carpeta.ok_or_else(|| t!("No hay dónde dejarlo").to_owned())?;
                    let a = &juntos[0];
                    let id = directa::id_con_huella(&a.url, a.sha256.as_deref());
                    entero = Some(Box::new((proyecto.clone(), opcion, raiz)));
                    return Ok(id);
                }
                let baja = |a: &Adjunto| {
                    motores
                        .agregar_directa_con_huella(
                            &a.url,
                            Some(&a.nombre),
                            carpeta.clone(),
                            a.sha256.as_deref(),
                        )
                        .map_err(undaload_engines::fallos::en_frase)
                };
                // Lo principal al final: si falla lo de al lado, no queda un modelo a medias que parezca entero.
                for a in &juntos[1..] {
                    baja(a)?;
                }
                baja(&juntos[0])
            });
        if let Ok(id) = &fin {
            buzon.enviar(Evento::ProyectoBajado {
                clave: de,
                del_proyecto,
                id: id.clone(),
                instalar,
            });
            if let Some(modelo) = entero {
                buzon.enviar(Evento::ModeloEntero(modelo));
            }
        }
        fin
    });
    crate::altas::recordar(s, &suya, pedido);
    true
}

/// Lo que conviene bajar de un modelo en este Mac, si no hay que elegirlo a mano.
pub(crate) fn de_modelo(s: &State, p: &Proyecto, version: &Version) -> Option<Elegido> {
    (p.forja == SourceKind::HuggingFace)
        .then(|| huggingface::elegido(p, version, explorar::equipo(s)))
        .flatten()
}

/// Lo que se baja de un proyecto.
#[derive(Debug)]
struct Escogido {
    /// Nunca ninguno, y casi siempre uno. Un modelo puede ir en partes o necesitar otro al lado.
    archivos: Vec<Adjunto>,
    /// Es un repositorio entero: sus archivos tienen que quedar juntos y con sus carpetas.
    entero: Option<Opcion>,
}

impl Escogido {
    fn uno(a: Adjunto) -> Self {
        Self {
            archivos: vec![a],
            entero: None,
        }
    }

    /// Lo que ocupa todo, si se sabe.
    fn tamano(&self) -> Option<u64> {
        self.archivos.iter().map(|a| a.tamano).sum()
    }
}

fn elegir(
    p: &Proyecto,
    version: Option<&Version>,
    que: Que,
    equipo: Option<Equipo>,
) -> Result<Escogido, String> {
    match que {
        Que::Archivo(a) => Ok(Escogido::uno(a)),
        Que::ParaMac | Que::ParaInstalar if p.forja == SourceKind::HuggingFace => version
            .and_then(|v| huggingface::elegido(p, v, equipo))
            .map(|e| Escogido {
                archivos: e.archivos,
                entero: Some(e.opcion).filter(|o| o.juntos),
            })
            .ok_or_else(|| {
                t!("Este modelo tiene varios archivos: elige cuál en su ficha").to_owned()
            }),
        Que::Codigo => abierto::codigo_fuente(p, version)
            .map(Escogido::uno)
            .ok_or_else(|| t!("De este no hay código que descargar").to_owned()),
        Que::ParaMac | Que::ParaInstalar => version
            .and_then(|v| abierto::para_este_mac(p, v))
            .map(|a| Escogido::uno(a.clone()))
            .ok_or_else(|| {
                if matches!(p.forja, SourceKind::Homebrew | SourceKind::HomebrewCasks) {
                    t!("Ahora mismo no publica un instalador para Mac que se pueda comprobar")
                } else if version.is_some_and(|v| abierto::solo_intel(p, v)) {
                    t!("Para Mac solo publica una versión de Intel; la tienes en su ficha")
                } else {
                    t!("No publica una versión para Mac; en su ficha puedes descargar el código fuente")
                }
                .to_owned()
            }),
    }
}

/// Abre el paquete, mira la firma y pregunta. Da igual por dónde haya llegado: lo que decide es el análisis y quien
/// lo firma, y eso se mira aquí siempre.
pub fn preparar(s: &mut State, id: &str) {
    let Some(ruta) = visto::ruta_de(s, id) else {
        return;
    };
    let nombre = s.fila_por_id(id).map_or_else(
        || {
            let suyo = ruta.file_name().unwrap_or_default();
            suyo.to_string_lossy().into_owned()
        },
        |f| f.nombre,
    );
    let mirado = visto::mirado(s, id).cloned();
    // El Instalador de macOS cambia el sistema y pide la contraseña: se sigue paso a paso en su ficha.
    if mirado
        .as_ref()
        .is_some_and(|m| matches!(m.trae, undaload_engines::programa::Trae::Paquete(_)))
        && let Some(f) = s.fila_por_id(id)
    {
        return crate::entregar::a_mano(s, &f, undaload_brain::acciones::Faena::Instalar);
    }
    let paquete = mirado.map_or_else(|| ruta.clone(), |m| m.en(&ruta));
    s.abrir(Dialogo::Instalar {
        id: id.to_owned(),
        nombre,
        paso: Instalacion::Mirando,
    });
    s.entorno.preparar(id.to_owned(), paquete);
}

/// Quién firma una app, para la persona, y si Apple la ha revisado.
pub fn dicho_de_firma(firma: &instalar::Firma) -> (bool, String) {
    match firma {
        instalar::Firma::Notarizada(autor) => {
            (true, tf!("Lo firma {autor} y Apple lo ha revisado"))
        }
        instalar::Firma::Identificada(autor) => {
            (false, tf!("Lo firma {autor}, pero Apple no lo ha revisado"))
        }
        instalar::Firma::Anonima => (false, t!("No se sabe quién lo firma").to_owned()),
    }
}

/// Apple no conoce esa app y macOS la va a parar: qué pulsar, con el botón que lleva allí.
pub(crate) fn por_si_no_abre(s: &mut State, app: &Path) {
    let nombre = app.file_stem().unwrap_or_default().to_string_lossy();
    s.poner_aviso(crate::errores::Aviso {
        texto: t!("Si macOS no la abre, pulsa «Abrir igualmente» en Privacidad y seguridad")
            .to_owned(),
        detalle: crate::formato::titulo(&nombre),
        tono: Tono::Ojo,
        hasta: None,
        lleva: Some(crate::errores::Lleva::DelMac(
            crate::sistema::Rincon::AbrirIgualmente,
        )),
    });
}

/// De dónde ha salido una descarga: por dónde llegó, de qué fuente y si su huella es la que se publica.
pub fn de_donde(s: &State, id: &str) -> Option<String> {
    let f = s.fila_por_id(id)?;
    let recibo = s.entorno.motores().store().recibo(id).ok().flatten();
    let por = match f.motor {
        undaload_engines::EngineKind::Rqbit => {
            t!("Llegó por torrent, compartido por otras personas")
        }
        undaload_engines::EngineKind::Amule => t!("Llegó por eD2k, compartido por otras personas"),
        undaload_engines::EngineKind::Directa | undaload_engines::EngineKind::Video => {
            t!("Se descargó de una web")
        }
    };
    let Some(r) = recibo else {
        return Some(format!("{por}."));
    };
    let huella = match r.coincide {
        Some(true) => t!(". Es el mismo archivo que se publicó: su huella coincide."),
        Some(false) => t!(". Su huella no es la que se publicó."),
        None => ".",
    };
    Some(tf!("{por}. Salía en {}{huella}", r.fuente))
}

/// Por qué hay que preguntar antes de instalar algo que la persona ya ha pedido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Duda {
    /// Apple no lo ha revisado.
    Firma,
    /// Otra opinión pide cuidado.
    Analisis,
    /// Cambia una que ya hay, y no se puede saber si es del mismo autor.
    Autor,
    /// Nadie publica una huella con la que compararlo.
    SinHuella,
    /// La publica, y es otra.
    OtraHuella,
}

impl Duda {
    /// Lo que falta, si no lo dice ya el cuadro.
    pub fn dicho(self) -> Option<&'static str> {
        match self {
            Self::Firma | Self::Autor => None,
            Self::Analisis => Some(t!("Se pregunta porque el análisis pide cuidado con él")),
            Self::SinHuella => Some(t!(
                "Se pregunta porque nadie publica su huella: no se puede saber si es el mismo archivo"
            )),
            Self::OtraHuella => Some(t!("No es el archivo que se publicó: su huella es otra")),
        }
    }
}

/// La huella que publica el autor de lo que trajo esa descarga, si publica alguna.
fn huella_publicada(s: &State, id: &str) -> Option<String> {
    let motores = s.entorno.motores();
    motores.huella_pedida(id).or_else(|| {
        let recibo = motores.store().recibo(id).ok().flatten();
        recibo?.huella_publicada
    })
}

/// Un paso de lo que instala la propia app: el asistente, «Jugar», los rehechos y Mast. Si se publica una huella y es otra, no
/// se instala. Si no se publica ninguna, sigue como estaba.
pub(crate) fn con_su_huella(s: &State, id: &str, paso: &Instalacion) -> Instalacion {
    if let Instalacion::Lista(p) = paso
        && huella_publicada(s, id).is_some_and(|h| h.len() == 64 && !p.es_la_publicada(&h))
    {
        let motivo = t!("no es el archivo que se publicó, su huella es otra");
        return Instalacion::Fallo(motivo.to_owned().into());
    }
    paso.clone()
}

/// Lo primero que falta para instalarlo sin preguntar otra vez. Sin nada que falte, ya está todo dicho: es el archivo que
/// publica su autor, ha salido limpio y Apple lo ha revisado.
pub fn duda(s: &State, id: &str, p: &Preparada) -> Option<Duda> {
    let publicada = huella_publicada(s, id);
    match &publicada {
        // Lo más grave, delante.
        Some(h) if h.len() == 64 && !p.es_la_publicada(h) => return Some(Duda::OtraHuella),
        _ if !matches!(p.firma, instalar::Firma::Notarizada(_)) => return Some(Duda::Firma),
        _ => {}
    }
    let limpia = s
        .verificaciones
        .get(id)
        .is_some_and(crate::vista::es_limpia);
    if !limpia || crate::opinion::alerta(s, id) {
        return Some(Duda::Analisis);
    }
    if p.anterior.is_some() && !p.mismo_autor {
        return Some(Duda::Autor);
    }
    // Con una huella vieja, como MD5, tampoco se sabe: se pueden fabricar dos archivos con la misma.
    let consta = publicada.is_some_and(|h| p.es_la_publicada(&h));
    (!consta).then_some(Duda::SinHuella)
}

/// La persona ha dicho que sí.
pub fn instalar_ya(s: &mut State) {
    let Some(Dialogo::Instalar { id, paso, .. }) = &mut s.dialogo else {
        return;
    };
    let Instalacion::Lista(preparada) = std::mem::replace(paso, Instalacion::Copiando) else {
        return;
    };
    let id = id.clone();
    crate::encargo::copiando(s, &id);
    apuntar_firma(s, &id, &preparada);
    copiar(s, id, preparada);
}

fn apuntar_firma(s: &mut State, id: &str, p: &Preparada) {
    let (revisada, dicho) = dicho_de_firma(&p.firma);
    s.programas.firmas.insert(id.to_owned(), dicho);
    if revisada {
        s.programas.revisadas.insert(id.to_owned());
    } else {
        s.programas.revisadas.remove(id);
    }
}

/// Pone en Aplicaciones una app ya comprobada.
pub(crate) fn copiar(s: &State, id: String, preparada: Box<Preparada>) {
    let (buzon, motores) = (s.entorno.buzon(), s.entorno.motores());
    s.entorno.lanzar(async move {
        let paso = match instalar::instalar(&preparada).await {
            Ok(puesta) => {
                let titulo = tf!("Cambiar «{}» por otra versión", preparada.nombre);
                let anterior = Vec::from_iter(puesta.anterior);
                crate::biblioteca::acciones::apuntar_tirados(&motores, &buzon, &titulo, anterior);
                // Para poder quitarla: solo se ofrece con lo que consta que puso la app.
                let app = preparada.como_instalada(&id);
                let apuntadas = tokio::task::spawn_blocking(move || {
                    let almacen = motores.store();
                    almacen
                        .apuntar_instalada(&app)
                        .and_then(|()| almacen.instaladas())
                });
                if let Ok(Ok(instaladas)) = apuntadas.await {
                    buzon.enviar(Evento::Instaladas(instaladas));
                }
                Instalacion::Hecha(puesta.ruta)
            }
            Err(e) => Instalacion::Fallo(e.into()),
        };
        buzon.enviar(Evento::Instalacion(id, paso));
    });
}

/// Llega el resultado de un paso. Si se cerró el diálogo, solo se cuenta el final.
pub fn recibir_paso(s: &mut State, id: &str, nuevo: Instalacion) {
    if matches!(nuevo, Instalacion::Hecha(_)) {
        crate::momentos::al_instalar(s);
    }
    let suyo = s.cuadros_mut().find_map(|d| match d {
        Dialogo::Instalar { id: suyo, paso, .. } if suyo == id => Some(paso),
        _ => None,
    });
    let puesta = match &nuevo {
        Instalacion::Hecha(ruta) => Some(ruta.clone()),
        _ => None,
    };
    if suyo.is_some()
        && let Instalacion::Lista(p) = &nuevo
        && duda(s, id, p).is_none()
    {
        // Ya ha pulsado «Instalar», y no hay nada que no supiera entonces. Si ha cerrado el cuadro, no se instala.
        let p = p.clone();
        for d in s.cuadros_mut() {
            if let Dialogo::Instalar { id: suyo, paso, .. } = d
                && suyo == id
            {
                *paso = Instalacion::Copiando;
            }
        }
        apuntar_firma(s, id, &p);
        return copiar(s, id.to_owned(), p);
    }
    let suyo = s.cuadros_mut().find_map(|d| match d {
        Dialogo::Instalar { id: suyo, paso, .. } if suyo == id => Some(paso),
        _ => None,
    });
    if let Some(paso) = suyo {
        // Este cuadro solo copia apps; los pasos de un paquete los sigue el asistente.
        *paso = match nuevo {
            Instalacion::Paquete(p) => Instalacion::Fallo(Motivo::con(
                Sirve::AMano,
                tf!(
                    "Dentro viene un paquete del Instalador, firmado por {}. Ábrelo desde el Finder o pídeselo a Undine.",
                    p.autor
                ),
            )),
            otro => otro,
        };
        if let Some(app) = puesta {
            crate::llegar::iconos::pedir_el_de(s, &app);
        }
        return;
    }
    match nuevo {
        Instalacion::Hecha(ruta) => {
            let nombre = ruta.file_stem().unwrap_or_default().to_string_lossy();
            let dicho = match visto::quien_la_firma(s, id) {
                Some(firma) => format!("{nombre}. {firma}"),
                None => nombre.into_owned(),
            };
            s.avisar_de(Tono::Bien, t!("Instalada en Aplicaciones"), &dicho);
        }
        Instalacion::Fallo(motivo) => s.avisar_de(
            Tono::Mal(Sujeto::descarga(id)),
            t!("No se pudo instalar"),
            &motivo,
        ),
        _ => {}
    }
}

/// La carpeta Aplicaciones del Mac, o la de la persona si no puede escribir en la general.
pub(crate) fn aplicaciones(trabajo: &Path) -> PathBuf {
    if cfg!(test) {
        // Una prueba no puede tocar las apps de nadie.
        let suya = trabajo.with_file_name("Aplicaciones");
        let _ = std::fs::create_dir_all(&suya);
        return suya;
    }
    let general = PathBuf::from("/Applications");
    let prueba = general.join(format!(".undaload-permiso-{}", std::process::id()));
    if std::fs::create_dir(&prueba).is_ok() {
        let _ = std::fs::remove_dir(&prueba);
        return general;
    }
    let Some(casa) = std::env::var_os("HOME") else {
        return general;
    };
    let suya = PathBuf::from(casa).join("Applications");
    let _ = std::fs::create_dir_all(&suya);
    suya
}

#[cfg(test)]
mod tests {
    use super::*;
    use undaload_sources::SourceKind;

    #[test]
    fn sin_un_archivo_claro_de_un_modelo_lo_elige_la_persona() {
        let modelo = Proyecto {
            forja: SourceKind::HuggingFace,
            id: "a/b".to_owned(),
            autor: "a".to_owned(),
            nombre: "b".to_owned(),
            descripcion: String::new(),
            estrellas: 0,
            licencia: None,
            lenguaje: None,
            actualizado: None,
            archivado: false,
            web: "https://huggingface.co/a/b".to_owned(),
            rama: "c".repeat(40),
        };
        let fallo = elegir(&modelo, None, Que::ParaMac, None).unwrap_err();
        assert!(fallo.contains("elige cuál"), "{fallo}");
        assert!(elegir(&modelo, None, Que::Codigo, None).is_err());
    }
}
