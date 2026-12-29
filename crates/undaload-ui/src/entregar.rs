//! El menú de una descarga y llevarse una terminada fuera de Undaload: echarle un vistazo, abrirla
//! con su app, enviarla a alguien o arrastrarla. Nada de lo que toca el archivo se ofrece hasta que
//! el análisis la da por limpia.

use std::path::{Path, PathBuf};

use rune::{DragItem, Key, KeyEvent, PopupAnchor, Share, ShareError, Tx};
use rune_objc::foundation::NSString;
use rune_objc::{AnyObject, Retained, class, msg_send};
use undaload_brain::acciones::Faena;
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::politica::TipoArchivo;
use undaload_engines::salud;
use undaload_engines::{EngineKind, EstadoDescarga};

use crate::descarga::{self, Acceso, Opcion, Que, Situacion};
use crate::errores::{Aviso, Lleva, Sujeto};
use crate::menus;
use crate::runtime::{self, Evento, Orden};
use crate::state::{Dialogo, Fila, Luego, State, Tono};
use crate::visor::{self, Cosa};

/// Archivos que se miran de una carpeta para saber cuál es el principal.
const MAX_MIRADOS: usize = 5_000;
const MAX_HONDO: usize = 6;

/// Algo pedido, con lo que se ha encontrado en el disco.
#[derive(Debug)]
pub struct Entrega {
    que: Que,
    /// De qué descarga: la hoja de compartir sale de su botón.
    id: String,
    /// Dónde se guardó.
    rutas: Vec<PathBuf>,
    /// Lo que hay que enseñar o abrir; nada si ya no está.
    hallado: Vec<PathBuf>,
    /// De qué botón sale la hoja de compartir, si no es del suyo.
    ancla: Option<&'static str>,
}

/// Clave del botón que abre el menú de una descarga.
pub fn clave_menu(id: &str) -> String {
    format!("mas-{id}")
}

fn fila(s: &State, id: &str) -> Option<Fila> {
    s.filas().into_iter().find(|f| f.id == id)
}

/// aMule borra lo que lleva una descarga a medias al quitarla.
pub(crate) fn borra_al_quitar(f: &Fila) -> bool {
    f.motor == EngineKind::Amule && !f.terminada()
}

/// El diálogo que pregunta antes de quitarla.
pub fn quitar(s: &State, f: &Fila) -> Dialogo {
    // Plegados, sus trozos son una sola cosa y se van todos: se dice.
    let trozos = crate::comprimidos::con_ella(s, &f.id).len();
    let entero = undaload_engines::trozos::entero(Path::new(&f.nombre));
    Dialogo::Quitar {
        id: f.id.clone(),
        nombre: match entero {
            Some(entero) if trozos > 1 => {
                tf!("{}, con sus {trozos} trozos", entero.display())
            }
            _ => f.nombre.clone(),
        },
        trozos,
        borra: borra_al_quitar(f),
        propia: s.propias.contains(&f.id),
    }
}

/// Lo que va en el menú y no tiene botón propio en la fila.
fn solo_en_el_menu(que: Que) -> bool {
    matches!(
        que,
        Que::QueEs
            | Que::Ultima
            | Que::Pausa
            | Que::Orden
            | Que::Version
            | Que::Dentro
            | Que::Mirar
            | Que::Abrir
            | Que::Enviar
            | Que::Publicar
            | Que::Compartir
            | Que::Nombre
            | Que::Mover
            | Que::Senalar
            | Que::Descomprimir
            | Que::Rehacer
            | Que::Salvar
            | Que::Trozo
            | Que::Ordenar
            | Que::Convertir
            | Que::Formato
            | Que::Enteros
            | Que::Epub
            | Que::Lector
            | Que::Montar
            | Que::Comprobar
            | Que::Analizar
            | Que::Duplicar
            | Que::Comprimir
            | Que::Favorito
            | Que::Adultos
            | Que::Coleccion
            | Que::AbrirApp
            | Que::Conseguir
            | Que::AlMovil
    )
}

/// ¿Tiene botón de más opciones? Si el menú solo dijera lo que ya está en la fila, no hace falta.
pub fn tiene_menu(opciones: &[Opcion]) -> bool {
    solo_del_menu(opciones).next().is_some()
}

/// Como [`tiene_menu`], cuando no sobra el sitio: por lo que también está en la ficha no se le quita a lo que se lee
/// de ella.
pub fn tiene_menu_en_estrecho(opciones: &[Opcion]) -> bool {
    solo_del_menu(opciones).any(|que| !matches!(que, Que::Orden | Que::Comprobar))
}

fn solo_del_menu(opciones: &[Opcion]) -> impl Iterator<Item = Que> + '_ {
    let ofrecidas = opciones.iter().filter(|o| o.no.is_none());
    ofrecidas.map(|o| o.que).filter(|q| solo_en_el_menu(*q))
}

/// Lo que se lleva al arrastrarla fuera de la ventana: una copia de lo que haya en el disco.
pub fn arrastre(s: &State, id: &str) -> Option<DragItem> {
    let rutas = descarga::a_mano(s, &fila(s, id)?)?;
    let hay: Vec<PathBuf> = rutas.into_iter().filter(|r| r.exists()).collect();
    (!hay.is_empty()).then(|| hay.into_iter().fold(DragItem::new(), DragItem::file))
}

/// Abre el menú de una descarga.
pub fn abrir_menu(s: &mut State, id: &str, ancla: impl Into<PopupAnchor>, tx: &mut Tx) {
    menus::abrir(s, menus::Sobre::Descarga(id.to_owned()), ancla, tx);
}

/// «Abrir con IINA», o lo que toque.
pub(crate) fn abrir_con(s: &State, f: &Fila) -> String {
    match &descarga::lo_suyo(s, f)[..] {
        [una] => con_su_app(una),
        // De varios sueltos, el principal.
        _ => t!("Abrir").to_owned(),
    }
}

/// Lo mismo, de una ruta.
pub(crate) fn con_su_app(ruta: &Path) -> String {
    if ruta.is_dir() && app_para(ruta).is_none_or(|a| a.nombre == "Finder") {
        return t!("Abrir la carpeta").to_owned();
    }
    app_para(ruta).map_or_else(
        || t!("Abrir con su app").to_owned(),
        |a| tf!("Abrir con {}", a.nombre),
    )
}

/// Hace algo con una descarga, o dice por qué todavía no.
pub fn hacer(s: &mut State, id: &str, que: Que, tx: &mut Tx) {
    let Some(f) = fila(s, id) else { return };
    let opciones = descarga::opciones(s, &f);
    if descarga::ofrece(&opciones, que).is_none() {
        let no = opciones.into_iter().find(|o| o.que == que);
        return negar(s, f, no.and_then(|o| o.no));
    }
    crate::sin_ver::visto(s, id);
    match que {
        Que::Ver => visor::abrir(s, Cosa::Descarga(&f), tx),
        Que::Continuacion => {
            let suyos = crate::reproduccion::detras::de_descarga(s, id);
            crate::reproduccion::detras::a_continuacion(s, suyos);
        }
        Que::EnOtra => crate::reproduccion::ver_en_otra(s, Some(id), None),
        Que::SinApuntar => {
            visor::abrir(s, Cosa::Descarga(&f), tx);
            crate::reproduccion::sin_apuntar(s);
        }
        Que::Jugar if crate::jugar::se_juega(s, id) => crate::jugar::otra_vez(s, id),
        Que::Jugar => match crate::jugar::en_su_carpeta(s, id).map(std::path::Path::to_owned) {
            Some(carpeta) => crate::jugar::de_una_carpeta(s, carpeta),
            None => crate::de_windows::jugar(s, id),
        },
        Que::Instalar => crate::programas::preparar(s, id),
        Que::AbrirApp => crate::programas::visto::abrir_puesta(s, id, tx),
        Que::Conseguir => crate::programas::visto::conseguir(s, id, tx),
        Que::AlMovil => crate::programas::visto::al_movil(s, id),
        Que::Encender => runtime::activar_ed2k(s),
        Que::Primera => {
            crate::voz::al_ordenar(s, Orden::Primera, &f);
            runtime::ordenar(s, Orden::Primera, id);
        }
        Que::Ultima => crate::elegidas::mover(s, &[id.to_owned()], None),
        Que::Pausa => {
            crate::voz::al_ordenar(s, Orden::Pausar, &f);
            runtime::ordenar(s, Orden::Pausar, id);
        }
        Que::Orden => crate::a_fondo::alternar_orden(s, id),
        Que::Version => crate::a_fondo::buscar_version(s, id),
        Que::Noche => crate::noche::apuntar_descarga(s, id),
        Que::Arreglar => descarga::salida::arreglar(s, &f, tx),
        Que::Web => {
            if let Some(pagina) = s.paginas_del_fallo.get(id).cloned() {
                crate::navegador::puente::abrir_web(s, &pagina, tx);
            }
        }
        Que::Marcha => {
            if let Some((_, orden)) = descarga::marcha(s, &f) {
                s.sin_viaje();
                crate::voz::al_ordenar(s, orden, &f);
                for suya in crate::comprimidos::con_ella(s, id) {
                    let admite = fila(s, &suya)
                        .and_then(|f| descarga::marcha(s, &f))
                        .is_some_and(|(_, o)| o == orden);
                    if admite {
                        runtime::ordenar(s, orden, &suya);
                    }
                }
            }
        }
        Que::OtroEnlace => crate::relevo::pegar(s, id, tx),
        Que::HacerSitio => crate::sitio::hacer(s),
        Que::Cuenta => {
            if let Some((falta, pagina)) = s.faltas.get(id).cloned() {
                crate::cuentas::arreglar(s, falta, pagina.as_deref(), tx);
            } else if s.en_la_puerta.contains_key(id) {
                crate::accesos::pedir(s, id);
            } else {
                crate::cuentas_web::desde_descarga(s, id);
            }
        }
        Que::OtraVez => crate::torrents::bajar_otra_vez(s, id),
        Que::Compartir if f.estado == EstadoDescarga::Pausada => {
            crate::torrents::volver_a_compartir(s, id);
        }
        Que::Compartir => crate::torrents::parar_de_compartir(s, id),
        Que::Nombre => crate::nombres::pedir_de(s, id),
        Que::Mover => crate::torrents::mover(tx, f.id),
        Que::Senalar => crate::torrents::senalar(tx, f.id),
        Que::Descomprimir => {
            crate::comprimidos::descomprimir(s, id, crate::comprimidos::Saca::Pedido);
        }
        Que::Dentro => {
            if let Some(ruta) = &f.ruta {
                crate::que_es::ver_lo_que_trae(s, Some(&f.id), Path::new(ruta));
            }
        }
        Que::QueEs => crate::que_es::de_descarga(s, &f),
        Que::Clave | Que::Rehacer | Que::Salvar | Que::Trozo => {
            crate::comprimidos::hacer(s, id, que);
        }
        Que::Ordenar => a_mano(s, &f, Faena::Ordenar),
        Que::Convertir => a_mano(s, &f, Faena::Convertir(None)),
        Que::Montar => a_mano(s, &f, Faena::Montar),
        Que::Comprobar => crate::torrents::comprobar(s, id),
        Que::Analizar => {
            runtime::analizar_otra_vez(s, id);
            // Solo se ve en su fila, y con ⌘K se pide desde cualquier sitio.
            if s.pantalla != crate::state::Pantalla::Descargas {
                s.avisar_de(Tono::Bien, t!("Analizando"), &f.nombre);
            }
        }
        Que::Cuarentena => crate::cuarentena::abrir(s),
        Que::Quitar => {
            let pregunta = quitar(s, &f);
            s.abrir(pregunta);
        }
        // Con ninguno o con varios no se ofrece, y se dice por qué.
        Que::Publicar => {
            if let [una] = &descarga::lo_suyo(s, &f)[..] {
                runtime::proponer_compartir(s, una.clone());
            }
        }
        Que::Finder if descarga::acceso(s, &f) == Acceso::ConCuidado => negar(s, f, None),
        Que::Mirar | Que::Abrir | Que::Finder | Que::Enviar => mirar_y_entregar(s, &f, que, tx),
        Que::Tele => crate::reproduccion::ver_descarga(s, id, true),
        Que::Duplicar
        | Que::Comprimir
        | Que::Formato
        | Que::Enteros
        | Que::Sonido
        | Que::Epub
        | Que::Lector
        | Que::Visto
        | Que::Favorito
        | Que::Adultos
        | Que::Coleccion
        | Que::Etiquetas
        | Que::Obra
        | Que::Papelera => {
            let suyos: Vec<i64> = s
                .biblioteca
                .de_la_descarga(id)
                .iter()
                .map(|e| e.id)
                .collect();
            crate::biblioteca::acciones::hacer(s, &suyos, que, tx);
        }
    }
}

/// Un trabajo de los del asistente, pedido con el dedo: se ve y se para en la ficha de su descarga.
pub(crate) fn a_mano(s: &mut State, f: &Fila, que: Faena) {
    let sobre = (f.id.clone(), f.nombre.clone());
    match crate::encargo::proponer(s, &[(sobre, que)]) {
        Ok(encargo) => {
            crate::encargo::aceptar(s, encargo);
            if s.descarga_abierta.as_ref() != Some(&f.id) {
                runtime::mirar(s, Some(f.id.clone()));
            }
        }
        Err(motivo) => s.avisar(Tono::Mal(Sujeto::descarga(&f.id)), motivo),
    }
}

fn mirar_y_entregar(s: &mut State, f: &Fila, que: Que, tx: &mut Tx) {
    let buzon = s.entorno.buzon();
    let (id, rutas) = (f.id.clone(), descarga::lo_suyo(s, f));
    // El disco puede ser de red o estar dormido: no se espera por él aquí.
    s.entorno.lanzar(async move {
        let mirada = tokio::task::spawn_blocking(move || {
            let hay = rutas.iter().filter(|r| r.exists());
            let hallado = match que {
                Que::Mirar => principal_de(hay).into_iter().collect(),
                // Una carpeta se abre entera; de unos archivos sueltos, el principal.
                Que::Abrir if rutas.len() > 1 => principal_de(hay).into_iter().collect(),
                _ => hay.cloned().collect(),
            };
            Entrega {
                que,
                id,
                rutas,
                hallado,
                ancla: None,
            }
        });
        if let Ok(entrega) = mirada.await {
            buzon.enviar(Evento::Entrega(entrega));
        }
    });
    tx.request_poll();
}

/// Lo mismo con un solo archivo del que ya se sabe que se puede enseñar. Lo que puede ejecutar código no se
/// abre: se enseña en el Finder.
pub(crate) fn entregar_archivo(s: &mut State, ruta: &Path, que: Que, tx: &mut Tx) {
    let que = if que == Que::Abrir && TipoArchivo::de(ruta).alto_riesgo() {
        Que::Finder
    } else {
        que
    };
    let (buzon, ruta) = (s.entorno.buzon(), ruta.to_owned());
    s.entorno.lanzar(async move {
        let mirada = tokio::task::spawn_blocking(move || Entrega {
            que,
            id: String::new(),
            hallado: Some(ruta.clone())
                .filter(|r| r.exists())
                .into_iter()
                .collect(),
            rutas: vec![ruta],
            ancla: None,
        });
        if let Ok(entrega) = mirada.await {
            buzon.enviar(Evento::Entrega(entrega));
        }
    });
    tx.request_poll();
}

/// Enseña una copia de usar y tirar que acaba de sacar la app.
pub(crate) fn ensenar_copia(s: &mut State, ruta: PathBuf) {
    s.entregas.push(Entrega {
        que: Que::Mirar,
        id: String::new(),
        hallado: vec![ruta.clone()],
        rutas: vec![ruta],
        ancla: None,
    });
}

/// La hoja de compartir con los archivos de varias.
pub(crate) fn enviar_varias(s: &mut State, filas: &[Fila], tx: &mut Tx) {
    let rutas: Vec<PathBuf> = filas.iter().flat_map(|f| descarga::lo_suyo(s, f)).collect();
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let mirada = tokio::task::spawn_blocking(move || Entrega {
            que: Que::Enviar,
            id: String::new(),
            hallado: rutas.iter().filter(|r| r.exists()).cloned().collect(),
            rutas,
            ancla: Some(crate::vista::descargas::MAS_ELEGIDAS),
        });
        if let Ok(entrega) = mirada.await {
            buzon.enviar(Evento::Entrega(entrega));
        }
    });
    tx.request_poll();
}

/// Explica lo que no se pudo mirar entero antes de dejar llegar a ello; `luego` es lo que se pedía.
pub fn sin_garantias(s: &mut State, id: String, nombre: String, luego: Luego) {
    // Lo que no cabe en el antivirus seguirá sin caber, y lo que ya se ha visto seguirá ahí.
    let repetir = !matches!(
        s.verificaciones.get(&id),
        Some(crate::state::Verificacion::Hecha(r))
            if !r.grandes.is_empty()
                || !r.parcial && !(r.dudosos.is_empty() && r.recuperados.is_empty())
    );
    s.abrir(Dialogo::SinGarantias {
        id,
        nombre,
        repetir,
        luego,
    });
}

/// Se ha dicho que sí a llegar a lo que no se pudo dar por bueno: a sus archivos, no a la carpeta en la que
/// estén con los de otros.
pub fn mostrar_a_sabiendas(s: &mut State, id: &str, tx: &mut Tx) {
    if let Some(f) = fila(s, id) {
        mirar_y_entregar(s, &f, Que::Finder, tx);
    }
}

/// Por qué no se hace. A lo que no se pudo dar por bueno se llega igual, después de explicarlo.
fn negar(s: &mut State, f: Fila, no: Option<String>) {
    if descarga::acceso(s, &f) == Acceso::ConCuidado && !descarga::lo_suyo(s, &f).is_empty() {
        return sin_garantias(s, f.id, f.nombre, Luego::Finder);
    }
    let motivo = match descarga::situacion(s, &f) {
        Situacion::ConMalware => t!("El análisis encontró malware: no se abre").to_owned(),
        Situacion::Terminada if descarga::acceso(s, &f) == Acceso::No => {
            t!("Se podrá abrir cuando el análisis la dé por limpia").to_owned()
        }
        _ if !f.terminada() => t!("Aún no ha terminado de descargarse").to_owned(),
        _ => no.map_or_else(
            || t!("No se sabe dónde está el archivo").to_owned(),
            |no| tf!("Ahora no se puede: {no}"),
        ),
    };
    s.avisar(Tono::Mal(Sujeto::descarga(&f.id)), motivo);
}

/// Lo que ya se ha mirado en el disco se entrega al sistema, que lo pide desde la ventana.
pub fn atender(s: &mut State, tx: &mut Tx) {
    for e in std::mem::take(&mut s.entregas) {
        let Some(primero) = e.hallado.first() else {
            let descarga = Some(e.id.as_str()).filter(|id| !id.is_empty());
            if let Some(ruta) = e.rutas.first() {
                crate::movido::decir(s, descarga, ruta);
            }
            continue;
        };
        let titulo = fila(s, &e.id).map_or_else(
            || {
                let nombre = primero.file_name().unwrap_or_default();
                nombre.to_string_lossy().into_owned()
            },
            |f| f.titulo(),
        );
        let suyo = Sujeto::descarga_o(s, &e.id, &titulo);
        let pedido = match e.que {
            Que::Mirar => tx.quick_look_path(primero),
            Que::Finder => tx.reveal_path(primero),
            Que::Abrir => abrir(s, primero, tx),
            Que::Enviar => {
                let bytes = fila(s, &e.id).and_then(|f| f.tamano);
                let ancla = e.ancla.map_or_else(|| clave_menu(&e.id), str::to_owned);
                crate::casa::proponer_enviar(s, e.hallado, bytes, Some(ancla));
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(e) = pedido {
            s.avisar(Tono::Mal(suyo), sin_abrir(&e));
        }
    }
}

/// La hoja de compartir de macOS, que sale del botón `ancla`.
pub(crate) fn con_macos(tx: &mut Tx, rutas: Vec<PathBuf>, ancla: String, titulo: String) {
    let compartir = rutas.into_iter().fold(Share::new(), Share::file);
    tx.share(compartir, ancla, move |s: &mut State, fin, _| {
        // Cerrar la hoja sin elegir no es un fallo.
        if let Err(e) = fin {
            s.avisar(Tono::Mal(Sujeto::llamado(&titulo)), sin_enviar(&e));
        }
    });
}

/// Por qué macOS no lo abre ni lo enseña, y qué se puede hacer. Lo que diga él, en inglés, va al diario.
pub(crate) fn sin_abrir(e: &rune::OpenPathError) -> &'static str {
    undaload_sistema::diario::anotar("macOS", e);
    match e {
        rune::OpenPathError::Empty | rune::OpenPathError::Invalid => {
            t!(
                "macOS no lo ha abierto: su nombre o su carpeta tienen algo que no admite. Cámbiale el nombre"
            )
        }
        rune::OpenPathError::Unsupported => t!("Este macOS no deja abrirlo desde aquí"),
        rune::OpenPathError::Failed(_) => {
            t!(
                "macOS no lo ha abierto. Mira que siga en su carpeta y que tengas permiso para leerlo"
            )
        }
    }
}

pub(crate) fn sin_enviar(e: &ShareError) -> &'static str {
    undaload_sistema::diario::anotar("macOS", e);
    match e {
        ShareError::Empty => t!("No hay nada que enviar"),
        ShareError::Busy => t!("Ya hay algo enviándose: termínalo o ciérralo antes"),
        ShareError::Unsupported(_) => t!("Este macOS no deja enviarlo desde aquí"),
        ShareError::Failed(_) => {
            t!("macOS no lo ha enviado. Prueba otra vez o elige otra forma de enviarlo")
        }
    }
}

/// Abre una carpeta en el Finder, o dice por qué no.
pub(crate) fn abrir_carpeta(s: &mut State, carpeta: &Path, tx: &mut Tx) {
    if let Err(e) = tx.open_path(carpeta) {
        carpeta_sin_abrir(s, carpeta, &e);
    }
}

/// Lo mismo, señalándola en la que está.
pub(crate) fn senalar_carpeta(s: &mut State, carpeta: &Path, tx: &mut Tx) {
    if let Err(e) = tx.reveal_path(carpeta) {
        carpeta_sin_abrir(s, carpeta, &e);
    }
}

/// Por qué no se abre una carpeta, cuál es y qué se puede hacer. Si es la de descargas, elegir otra.
fn carpeta_sin_abrir(s: &mut State, carpeta: &Path, e: &rune::OpenPathError) {
    let disco = salud::volumen_ausente(carpeta);
    let no_esta = disco.is_some() || salud::ya_no_esta(carpeta);
    // De la que no está no sirve de nada ofrecer enseñarla.
    let de = if no_esta {
        Sujeto::llamado(
            carpeta
                .file_name()
                .unwrap_or(carpeta.as_os_str())
                .to_string_lossy(),
        )
    } else {
        Sujeto::archivo(carpeta)
    };
    let general = s.entorno.descargas.as_deref() == Some(carpeta);
    s.poner_aviso(Aviso {
        texto: if disco.is_some() {
            t!("Su disco no está conectado").to_owned()
        } else if no_esta {
            t!("No se encuentra la carpeta").to_owned()
        } else {
            sin_abrir(e).to_owned()
        },
        detalle: disco.unwrap_or_default(),
        tono: Tono::Mal(de),
        hasta: None,
        lleva: general.then_some(Lleva::OtraCarpeta),
    });
}

textos! {
    pub(crate) const ES_UN_PROGRAMA: &str =
        t!("Es un programa o puede ejecutar código: ábrelo desde el Finder si te fías de su autor");
    pub(crate) const SIN_APP: &str = t!("Ninguna app de este Mac lo abre");
}

/// Abre algo ya analizado con su app; lo que puede ejecutar código, no.
pub(crate) fn abrir_limpio(s: &mut State, ruta: &Path, tx: &mut Tx) -> Result<(), String> {
    if !ruta.exists() {
        return Err(t!("Ya no está donde se guardó").to_owned());
    }
    if TipoArchivo::de(ruta).alto_riesgo() {
        return Err((*ES_UN_PROGRAMA).to_owned());
    }
    if !ruta.is_dir() && app_para(ruta).is_none() {
        return Err((*SIN_APP).to_owned());
    }
    abrir(s, ruta, tx).map_err(|e| sin_abrir(&e).to_owned())
}

fn abrir(s: &mut State, ruta: &Path, tx: &mut Tx) -> Result<(), rune::OpenPathError> {
    if ruta.is_dir() {
        return tx.open_path(ruta);
    }
    let Some(app) = app_para(ruta) else {
        let que = ruta.extension().map_or_else(
            || t!("este archivo, que no dice de qué tipo es").to_owned(),
            |e| tf!("archivos «.{}»", e.to_string_lossy()),
        );
        s.avisar(
            Tono::Mal(Sujeto::archivo(ruta)),
            tf!(
                "Ninguna app de este Mac abre {que}. Te lo enseño en el Finder para que elijas una"
            ),
        );
        return tx.reveal_path(ruta);
    };
    let (nombre, suyo) = (app.nombre, Sujeto::archivo(ruta));
    tx.open_paths_with_then(&app.ruta, [ruta], move |s: &mut State, fin, _| {
        if fin.ha_fallado("macOS") {
            s.avisar(
                Tono::Mal(suyo),
                tf!("{nombre} no ha podido abrirlo. Prueba a abrirlo desde el Finder con otra app"),
            );
        }
    })
}

/// Espacio o ⌘Y sobre una descarga terminada: vista rápida, como en el Finder. En sus botones, Espacio sigue
/// siendo pulsarlos.
pub fn espacio(s: &mut State, id: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let con_algo = ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.shift;
    let es_espacio = matches!(&ev.key, Key::Text(t) if t.as_str() == " ") && !con_algo;
    let pide =
        es_espacio && !en_un_boton(tx) || ev.is_command('y') && !ev.mods.shift && !ev.mods.alt;
    let terminada = || fila(s, id).is_some_and(|f| f.terminada());
    if !pide || s.dialogo.is_some() || !terminada() {
        return false;
    }
    hacer(s, id, Que::Mirar, tx);
    true
}

fn en_un_boton(tx: &Tx) -> bool {
    tx.focused_path()
        .is_some_and(|p| p.split('/').any(|parte| parte == ACCIONES))
}

/// Abre una descarga por lo que es: lo mismo que su botón grande. Dice si había con qué.
pub fn abrir_lo_suyo(s: &mut State, id: &str, tx: &mut Tx) -> bool {
    let Some(f) = fila(s, id) else { return false };
    let opciones = descarga::opciones(s, &f);
    // Dos pulsaciones usan lo que hay; parar, quitar o repetir algo se hace con su botón.
    let como = descarga::lo_que_toca(s, &f, &opciones).filter(|que| {
        matches!(
            que,
            Que::Ver
                | Que::Jugar
                | Que::Instalar
                | Que::AbrirApp
                | Que::Abrir
                | Que::AlMovil
                | Que::Conseguir
                | Que::Clave
                | Que::Mirar
        )
    });
    let como = como.or_else(|| {
        [Que::Ver, Que::Mirar]
            .into_iter()
            .find(|que| descarga::ofrece(&opciones, *que).is_some())
    });
    if let Some(que) = como {
        hacer(s, id, que, tx);
    }
    como.is_some()
}

/// Clave del grupo de botones de una fila.
pub const ACCIONES: &str = "acciones";

/// Lo que se enseña de una descarga con varias cosas sueltas: la más grande.
fn principal_de<'a>(rutas: impl Iterator<Item = &'a PathBuf>) -> Option<PathBuf> {
    rutas
        .map(|r| principal(r))
        .max_by_key(|r| r.metadata().map_or(0, |m| m.len()))
}

/// Lo que se enseña de una descarga: de una carpeta, su archivo más grande.
fn principal(ruta: &Path) -> PathBuf {
    if !ruta.is_dir() {
        return ruta.to_owned();
    }
    let mut mayor: Option<(u64, PathBuf)> = None;
    let mut pendientes = vec![(ruta.to_owned(), 0)];
    let mut mirados = 0;
    while let Some((carpeta, hondo)) = pendientes.pop() {
        for e in std::fs::read_dir(carpeta).into_iter().flatten().flatten() {
            mirados += 1;
            if mirados > MAX_MIRADOS {
                break;
            }
            // `metadata` de una entrada no sigue los enlaces.
            let Ok(m) = e.metadata() else { continue };
            if e.file_name().to_string_lossy().starts_with('.')
                || undaload_engines::restos::es_resto(&m)
            {
                continue;
            }
            if m.is_dir() && hondo < MAX_HONDO {
                pendientes.push((e.path(), hondo + 1));
            } else if m.is_file() && mayor.as_ref().is_none_or(|(t, _)| m.len() > *t) {
                mayor = Some((m.len(), e.path()));
            }
        }
    }
    mayor.map_or_else(|| ruta.to_owned(), |(_, r)| r)
}

/// Una app instalada.
#[derive(Debug, PartialEq)]
struct App {
    ruta: PathBuf,
    nombre: String,
}

/// Cómo se llama la app con la que macOS abre un archivo, si hay alguna.
pub(crate) fn nombre_de_app(ruta: &Path) -> Option<String> {
    app_para(ruta).map(|a| a.nombre)
}

/// La app con la que macOS abre un archivo, si hay alguna.
fn app_para(ruta: &Path) -> Option<App> {
    let texto = |cadena: *mut AnyObject| {
        // SAFETY: es un `NSString` que acaba de dar el sistema, o nulo.
        let cadena = unsafe { NSString::retain_ptr(cadena.cast_const()) }?;
        Some(cadena.to_string())
    };
    // SAFETY: son mensajes de NSURL, NSWorkspace y NSFileManager; los que pueden devolver nulo se
    // comprueban y los objetos viven lo que esta función.
    unsafe {
        let archivo = NSString::from_str(ruta.to_str()?);
        let url: *mut AnyObject = msg_send![class!(NSURL), fileURLWithPath: archivo.as_objc_ptr()];
        let mesa: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: *mut AnyObject = msg_send![mesa, URLForApplicationToOpenURL: url];
        let app: Retained<AnyObject> = Retained::retain_raw(app)?;
        let mut ruta = texto(msg_send![&*app, path])?;
        // Si la que lo abre es esta, abrirlo con ella lo traería de vuelta: vale la siguiente.
        let esta: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
        let esta = texto(msg_send![esta, bundlePath])?;
        if ruta == esta {
            let todas: *mut AnyObject = msg_send![mesa, URLsForApplicationsToOpenURL: url];
            let cuantas: usize = msg_send![todas, count];
            ruta = (0..cuantas).find_map(|i| {
                let otra: *mut AnyObject = msg_send![todas, objectAtIndex: i];
                texto(msg_send![otra, path]).filter(|r| *r != esta)
            })?;
        }
        let gestor: *mut AnyObject = msg_send![class!(NSFileManager), defaultManager];
        let suya = NSString::from_str(&ruta);
        let nombre = texto(msg_send![gestor, displayNameAtPath: suya.as_objc_ptr()])?;
        Some(App {
            nombre: undaload_sistema::sin_app(&nombre)
                .unwrap_or(&nombre)
                .to_owned(),
            ruta: ruta.into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Verificacion;
    use rune::{App, Env, Mods, Runtime};
    use std::time::{Duration, Instant};
    use undaload_engines::store::Descarga;
    use undaload_engines::verificacion::Resumen;

    const ID: &str = "aa";

    struct Banco {
        rt: Runtime<State>,
        base: PathBuf,
    }

    impl Drop for Banco {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    /// La pantalla de Descargas con una terminada, que está de verdad en el disco.
    fn banco(que: &str, nombre: &str, motor: EngineKind, veredicto: Verificacion) -> Banco {
        let base =
            std::env::temp_dir().join(format!("undaload-entregar-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        std::fs::write(base.join(nombre), "algo").expect("archivo");
        let descarga = Descarga {
            infohash: ID.into(),
            nombre: nombre.into(),
            motor,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(4),
            ruta: Some(base.join(nombre).display().to_string()),
        };
        let app = App::new(crate::app_spec_aislada());
        let mut rt = app.headless_runtime((1120.0, 740.0), Env::default());
        rt.update(move |s, _| {
            s.foco = None;
            s.pantalla = crate::state::Pantalla::Descargas;
            s.registro = vec![descarga];
            s.verificaciones.insert(ID.into(), veredicto);
        });
        for _ in 0..3 {
            rt.frame(0.1);
        }
        Banco { rt, base }
    }

    fn limpio() -> Verificacion {
        Verificacion::Hecha(Resumen::default())
    }

    /// Deja que se mire el disco y llegue a la ventana.
    fn hasta<T>(rt: &mut Runtime<State>, que: impl Fn(&mut Runtime<State>) -> Option<T>) -> T {
        let limite = Instant::now() + Duration::from_secs(10);
        loop {
            rt.update(|_, tx| tx.request_poll());
            rt.frame(0.02);
            if let Some(t) = que(rt) {
                return t;
            }
            assert!(Instant::now() < limite, "no llega");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn espacio(rt: &mut Runtime<State>) {
        rt.key(KeyEvent {
            key: Key::Text(" ".into()),
            mods: Mods::default(),
        });
        rt.frame(0.02);
    }

    fn entradas(rt: &Runtime<State>) -> Vec<String> {
        menus::elegibles(rt.popup_menu().expect("menú"))
    }

    fn uno<T>(mut v: Vec<T>) -> Option<T> {
        assert!(v.len() < 2);
        v.pop()
    }

    #[test]
    fn el_menu_lleva_a_cada_sitio_y_separa_enviar_de_compartir() {
        let mut b = banco("menu", "nota.txt", EngineKind::Directa, limpio());
        let donde = b.base.join("nota.txt");
        let clave = clave_menu(ID);
        b.rt.click(&clave);
        b.rt.frame(0.02);
        let hay = entradas(&b.rt);
        assert_eq!(hay[0], "Leer", "{hay:?}");
        assert!(hay.iter().any(|t| t.starts_with("Abrir con ")), "{hay:?}");
        let envia = hay
            .iter()
            .position(|t| t == "Enviar por AirDrop, Mensajes o Correo…");
        let publica = hay
            .iter()
            .position(|t| t == "Compartir con cualquiera por torrent y eD2k…");
        assert!(envia.is_some() && envia < publica, "{hay:?}");
        b.rt.resolve_popup(Some("mirar")).expect("elegido");
        assert_eq!(
            hasta(&mut b.rt, |rt| uno(rt.take_quick_look_requests())),
            donde
        );

        b.rt.click(&clave);
        b.rt.resolve_popup(Some("abrir")).expect("elegido");
        let pedido = hasta(&mut b.rt, |rt| uno(rt.take_open_with_requests()));
        assert!(format!("{pedido:?}").contains("nota.txt"), "{pedido:?}");

        b.rt.click(&clave);
        b.rt.resolve_popup(Some("publicar")).expect("elegido");
        assert!(matches!(b.rt.state.dialogo, Some(Dialogo::Compartir(_))));
    }

    #[test]
    fn un_video_se_ve_en_undaload_desde_lo_primero_del_menu() {
        let mut b = banco("ver", "corto.mp4", EngineKind::Directa, limpio());
        b.rt.click(&clave_menu(ID));
        b.rt.frame(0.02);
        assert_eq!(entradas(&b.rt)[..2], ["Ver", "Poner a continuación"]);
        b.rt.resolve_popup(Some("ver")).expect("elegido");
        assert_eq!(b.rt.state.viendo.as_ref().map(|v| v.id.as_str()), Some(ID));
    }

    #[test]
    fn lo_que_llego_por_torrent_no_ofrece_compartirlo_otra_vez() {
        let mut b = banco("torrent", "nota.txt", EngineKind::Rqbit, limpio());
        b.rt.click(&clave_menu(ID));
        b.rt.frame(0.02);
        let hay = entradas(&b.rt);
        let otra_vez = |t: &String| t.starts_with("Compartir con cualquiera");
        assert!(!hay.iter().any(otra_vez), "{hay:?}");
    }

    #[test]
    fn espacio_ensena_la_que_tiene_el_foco_y_en_sus_botones_los_pulsa() {
        let mut b = banco("espacio", "nota.txt", EngineKind::Rqbit, limpio());
        let fila = format!("descarga-{ID}");
        b.rt.update({
            let fila = fila.clone();
            move |_, tx| tx.focus(fila, true)
        });
        b.rt.frame(0.02);
        espacio(&mut b.rt);
        let visto = hasta(&mut b.rt, |rt| uno(rt.take_quick_look_requests()));
        assert_eq!(visto, b.base.join("nota.txt"));
        assert!(b.rt.state.descarga_abierta.is_none(), "no abre la ficha");

        b.rt.update(|_, tx| tx.focus(clave_menu(ID), true));
        b.rt.frame(0.02);
        espacio(&mut b.rt);
        b.rt.frame(0.02);
        assert!(b.rt.popup_menu().is_some(), "abre el menú");
    }

    /// Mientras se analiza se puede ver, en el reproductor encerrado; lo que no se pudo dar por bueno pasa
    /// antes por el mismo aviso que el Finder; con malware, nada.
    #[test]
    fn ver_pide_las_mismas_garantias_que_el_finder() {
        let dudoso = Verificacion::Fallo("sin antivirus".into());
        let mut b = banco("ver-dudoso", "corto.mp4", EngineKind::Video, dudoso);
        let ver = |b: &mut Banco| {
            b.rt.update(|s, tx| hacer(s, ID, Que::Ver, tx));
            b.rt.frame(0.02);
        };
        let viendo = |b: &Banco| b.rt.state.viendo.as_ref().map(|v| v.id.clone());
        ver(&mut b);
        assert_eq!(viendo(&b), None);
        assert!(matches!(
            b.rt.state.dialogo,
            Some(Dialogo::SinGarantias {
                luego: Luego::Ver { .. },
                ..
            })
        ));
        b.rt.click("mostrar-de-todos-modos");
        b.rt.frame(0.02);
        assert!(b.rt.state.dialogo.is_none());
        assert_eq!(viendo(&b).as_deref(), Some(ID));
        // Ya se ha dicho que sí: el capítulo siguiente no lo pregunta otra vez.
        ver(&mut b);
        assert!(b.rt.state.dialogo.is_none());

        let analizando = Verificacion::Analizando;
        let mut b = banco("ver-ya", "corto.mp4", EngineKind::Video, analizando);
        ver(&mut b);
        assert_eq!(viendo(&b).as_deref(), Some(ID));

        let malo = Verificacion::Hecha(Resumen {
            aislados: vec!["a".into()],
            ..Resumen::default()
        });
        let mut b = banco("ver-malo", "corto.mp4", EngineKind::Video, malo);
        ver(&mut b);
        assert_eq!(viendo(&b), None);
        assert!(b.rt.state.dialogo.is_none() && b.rt.state.aviso.is_some());
    }

    #[test]
    fn sin_un_analisis_limpio_no_sale_nada() {
        let malo = Verificacion::Hecha(Resumen {
            aislados: vec!["a".into()],
            ..Resumen::default()
        });
        for (que, veredicto) in [("mirando", Verificacion::Analizando), ("malo", malo)] {
            let mut b = banco(que, "nota.txt", EngineKind::Rqbit, veredicto);
            assert!(b.rt.find(&clave_menu(ID)).is_none());
            assert!(arrastre(&b.rt.state, ID).is_none());
            for q in [
                Que::Mirar,
                Que::Abrir,
                Que::Finder,
                Que::Enviar,
                Que::Publicar,
            ] {
                b.rt.update(move |s, tx| hacer(s, ID, q, tx));
                assert!(b.rt.state.aviso.take().is_some(), "{q:?} dice por qué no");
            }
            std::thread::sleep(Duration::from_millis(50));
            b.rt.frame(0.02);
            assert!(b.rt.take_quick_look_requests().is_empty());
            assert!(b.rt.take_open_with_requests().is_empty());
            assert!(b.rt.take_path_requests().is_empty());
        }
        // Lo que no se pudo mirar entero se explica antes.
        let dudoso = Verificacion::Fallo("sin antivirus".into());
        let mut b = banco("dudoso", "nota.txt", EngineKind::Rqbit, dudoso);
        b.rt.update(|s, tx| hacer(s, ID, Que::Mirar, tx));
        assert!(matches!(
            b.rt.state.dialogo,
            Some(Dialogo::SinGarantias { .. })
        ));
    }

    /// De una carpeta que no se abre se dice cuál es y por qué, y si es la de descargas se puede elegir otra. Lo que no está no
    /// se ofrece enseñarlo.
    #[test]
    fn de_una_carpeta_que_no_se_abre_se_dice_cual_y_que_hacer() {
        let base = std::env::temp_dir().join(format!("undaload-sin-abrir-{}", std::process::id()));
        std::fs::create_dir_all(base.join("Cine")).unwrap();
        let mut s = State::default();
        s.entorno.descargas = Some(base.join("Descargas mías"));
        let mut de = |carpeta: &Path| {
            s.aviso = None;
            carpeta_sin_abrir(&mut s, carpeta, &rune::OpenPathError::Invalid);
            let a = s.aviso.clone().expect("se dice");
            let hay = s.acciones_del_aviso(&a);
            let botones: Vec<String> = hay.iter().map(|b| b.nombre().to_owned()).collect();
            (a.texto, a.detalle, botones)
        };
        let (texto, detalle, botones) = de(&base.join("Descargas mías"));
        assert_eq!(texto, "No se encuentra la carpeta");
        assert_eq!(detalle, "Descargas mías");
        assert_eq!(botones, ["Elegir otra carpeta"]);
        let (texto, detalle, botones) = de(Path::new("/Volumes/Undaload no está/Cine"));
        assert_eq!(texto, "Su disco no está conectado");
        assert!(detalle.contains("Undaload no está") && botones.is_empty());
        let (texto, detalle, botones) = de(&base.join("Cine"));
        assert!(texto.starts_with("macOS no lo ha abierto"), "{texto}");
        assert_eq!(
            (&*detalle, &botones[..]),
            ("Cine", &["Mostrar en el Finder".to_owned()][..])
        );
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// Varios archivos no se comparten de una vez con cualquiera: ni se ofrece ni se calla por qué.
    #[test]
    fn compartir_con_cualquiera_es_de_un_archivo() {
        let limpio = Verificacion::Hecha(Resumen {
            analizados: 2,
            motores: vec!["clamscan".into()],
            ..Resumen::default()
        });
        let mut b = banco("varios", "uno.txt", EngineKind::Directa, limpio);
        let s = &mut b.rt.state;
        let se_ofrece = |s: &State| {
            let f = s.fila_por_id(ID).expect("está");
            let hay = descarga::opciones(s, &f);
            let suya = hay.iter().find(|o| o.que == Que::Publicar).expect("sale");
            (
                descarga::ofrece(&hay, Que::Publicar).is_some(),
                format!("{suya:?}"),
            )
        };
        assert!(se_ofrece(s).0);
        let dos = ["uno.txt", "dos.txt"].map(|n| b.base.join(n)).to_vec();
        s.sueltos.insert(ID.into(), dos);
        let (si, como) = se_ofrece(s);
        assert!(!si && como.contains("son varios archivos"), "{como}");
    }

    /// De lo que se recuperó de la cuarentena no se dice que no lleve malware, ni que repetirlo lo cambie.
    #[test]
    fn lo_recuperado_dice_que_salio_peligroso() {
        let recuperado = Verificacion::Hecha(Resumen {
            analizados: 1,
            recuperados: vec!["nota.txt".into()],
            ..Resumen::default()
        });
        let mut b = banco("recuperado", "nota.txt", EngineKind::Rqbit, recuperado);
        b.rt.update(|s, tx| hacer(s, ID, Que::Mirar, tx));
        b.rt.frame(0.1);
        assert!(b.rt.find("dejarlo").is_some() && b.rt.find("analizar-otra-vez").is_none());
        let dicho = format!("{:?}", b.rt.elements());
        assert!(dicho.contains("lo dio por peligroso"));
        assert!(!dicho.contains("No lleva malware conocido"));
        assert!(!dicho.contains("Nadie lo ha comprobado"));
    }

    /// Diciendo que sí se llega a su archivo, no a la carpeta que comparte con otros.
    #[test]
    fn de_uno_suelto_sin_garantias_se_muestra_su_archivo() {
        let dudoso = Verificacion::Fallo("sin antivirus".into());
        let mut b = banco("suelto", "suyo.txt", EngineKind::Rqbit, dudoso);
        let (carpeta, suyo) = (b.base.clone(), b.base.join("suyo.txt"));
        let suelto = suyo.clone();
        b.rt.update(move |s, tx| {
            s.registro[0].ruta = Some(carpeta.display().to_string());
            s.sueltos.insert(ID.into(), vec![suelto]);
            hacer(s, ID, Que::Finder, tx);
        });
        b.rt.frame(0.1);
        b.rt.click("mostrar-de-todos-modos");
        let pedidas = hasta(&mut b.rt, |rt| {
            Some(rt.take_path_requests()).filter(|p| !p.is_empty())
        });
        assert!(
            pedidas
                .iter()
                .all(|p| format!("{p:?}").contains("suyo.txt")),
            "{pedidas:?}"
        );
    }

    /// Cada fallo de macOS se dice con lo que se puede hacer, y lo que cuenta él queda en el diario.
    #[test]
    fn lo_que_macos_no_abre_ni_envia_dice_por_que_y_se_apunta() {
        use rune::OpenPathError as Abrir;
        let mut dichos = std::collections::HashSet::new();
        for e in [
            Abrir::Invalid,
            Abrir::Unsupported,
            Abrir::Failed("not permitted".into()),
        ] {
            let detalle = e.to_string();
            let apuntado = undaload_sistema::diario::recoger(|| {
                assert!(dichos.insert(sin_abrir(&e)), "cada uno, su frase");
            });
            assert_eq!(apuntado, [format!("macOS: {detalle}")]);
        }
        for e in [
            ShareError::Busy,
            ShareError::Unsupported("no sheet".into()),
            ShareError::Failed("denied".into()),
        ] {
            let apuntado = undaload_sistema::diario::recoger(|| {
                assert!(dichos.insert(sin_enviar(&e)));
            });
            assert_eq!(apuntado.len(), 1);
        }
        assert!(
            dichos
                .iter()
                .all(|d| !d.contains("denied") && !d.contains("permitted"))
        );
    }

    #[test]
    fn se_dice_si_ninguna_app_lo_abre_si_ya_no_esta_y_si_es_un_programa() {
        let aviso = |b: &mut Banco, que| {
            b.rt.update(move |s, tx| hacer(s, ID, que, tx));
            hasta(&mut b.rt, |rt| rt.state.aviso.take()).texto
        };
        let mut b = banco("nadie", "dato.undaload-nada", EngineKind::Rqbit, limpio());
        let dicho = aviso(&mut b, Que::Abrir);
        assert!(dicho.contains("Ninguna app de este Mac abre archivos «.undaload-nada»"));
        std::fs::remove_file(b.base.join("dato.undaload-nada")).expect("borrar");
        assert!(aviso(&mut b, Que::Mirar).contains("Ya no está"));
        assert!(arrastre(&b.rt.state, ID).is_none());

        let mut b = banco("programa", "instala.pkg", EngineKind::Rqbit, limpio());
        b.rt.click(&clave_menu(ID));
        b.rt.frame(0.02);
        let menu = b.rt.popup_menu().expect("menú");
        let abrir = menu.find("abrir").expect("sale apagada");
        let porque = abrir.badge_text().unwrap_or_default();
        assert!(!abrir.is_enabled() && porque.contains("desde el Finder"));
        b.rt.resolve_popup(None).expect("cerrar");
        assert!(aviso(&mut b, Que::Abrir).contains("Finder"));
        assert!(b.rt.take_open_with_requests().is_empty());
    }

    #[test]
    fn el_menu_es_el_mismo_para_todas_y_ofrece_lo_que_cada_una_admite() {
        let fila = |id: &str, estado| undaload_engines::Transferencia {
            infohash: id.into(),
            nombre: id.to_uppercase(),
            progreso: 10.0,
            estado,
            tamano: Some(100),
            motor: EngineKind::Rqbit,
            velocidad: None,
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        };
        let mut b = banco("todas", "nota.txt", EngineKind::Rqbit, limpio());
        b.rt.update(move |s, _| {
            s.registro.clear();
            s.transferencias = vec![
                fila("baja", EstadoDescarga::Descargando),
                fila("primera", EstadoDescarga::EnCola),
                fila("detras", EstadoDescarga::EnCola),
                fila("rota", EstadoDescarga::Error),
                fila("sin", EstadoDescarga::Completada),
            ];
            s.cola = vec!["primera".into(), "detras".into()];
        });
        b.rt.frame(0.02);
        for (id, esperado) in [
            (
                "baja",
                &[
                    "Pausar",
                    "Descargar en orden",
                    "Para esta noche",
                    "Copiar el enlace para compartir",
                    "Comprobar los trozos",
                    "Quitar…",
                ][..],
            ),
            (
                "primera",
                &[
                    "Empezar ya",
                    "Poner la última",
                    "Dejar en pausa",
                    "Descargar en orden",
                    "Para esta noche",
                    "Copiar el enlace para compartir",
                    "Comprobar los trozos",
                    "Quitar…",
                ],
            ),
            (
                "detras",
                &[
                    "Empezar ya",
                    "Poner primera",
                    "Dejar en pausa",
                    "Descargar en orden",
                    "Para esta noche",
                    "Copiar el enlace para compartir",
                    "Comprobar los trozos",
                    "Quitar…",
                ],
            ),
            (
                "rota",
                &[
                    "Reintentar",
                    "Copiar el enlace para compartir",
                    "Comprobar los trozos",
                    "Quitar…",
                ],
            ),
            (
                "sin",
                // Lo demás está apagado, y dice que falta analizarla.
                &[
                    "Dejar de compartir",
                    "Copiar el enlace para compartir",
                    "Comprobar los trozos",
                    "Quitar de la lista…",
                ],
            ),
        ] {
            b.rt.update(move |s, tx| abrir_menu(s, id, clave_menu(id), tx));
            b.rt.frame(0.02);
            assert_eq!(entradas(&b.rt), esperado, "{id}");
            b.rt.resolve_popup(None).expect("cerrar");
        }
        b.rt.update(|s, tx| abrir_menu(s, "detras", clave_menu("detras"), tx));
        b.rt.frame(0.02);
        b.rt.resolve_popup(Some("primera")).expect("elegido");
        assert_eq!(b.rt.state.cola, ["detras", "primera"]);
    }

    #[test]
    fn se_arrastra_una_copia_del_archivo() {
        let b = banco("arrastre", "nota.txt", EngineKind::Rqbit, limpio());
        let item = arrastre(&b.rt.state, ID).expect("se lleva");
        assert_eq!(item.paths(), [b.base.join("nota.txt")]);
        assert!(!item.drops_within_app(), "soltarla aquí no la comparte");
    }

    /// Coge una pieza de la fila de una descarga y tira de ella: lo que saldría de la ventana.
    fn sacar(
        rt: &mut Runtime<State>,
        id: &str,
        cual: impl Fn(&rune::ElementInfo) -> bool,
    ) -> Option<Vec<PathBuf>> {
        let fila = format!("descarga-{id}/");
        let elementos = rt.elements();
        let suya = elementos
            .iter()
            .find(|e| e.path.contains(&fila) && cual(e))
            .expect("en la fila");
        let [x, y, w, h] = suya.visible;
        let (x, y) = (x + w.min(40.0) * 0.5, y + h * 0.5);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        // Hacia abajo, hasta salirse: soltar encima de un botón ancho sería pulsarlo.
        rt.pointer_move(x, y + 60.0);
        let sale = rt.take_drag_out().map(|d| {
            let fin = (d.path.clone(), rune::DragOutcome::Cancelled);
            rt.drag_end_sink().borrow_mut().push(fin);
            d.item.paths().to_vec()
        });
        rt.pointer_up(x, y + 60.0);
        rt.frame(0.1);
        sale
    }

    /// Quien arrastra coge por el nombre. De una terminada sale su archivo y, si hay varias elegidas, los de todas; de
    /// un botón no sale nada.
    #[test]
    fn por_el_nombre_tambien_se_saca_el_archivo() {
        const OTRA: &str = "2222222222222222222222222222222222222222";
        let titulo = |e: &rune::ElementInfo| e.key.as_deref() == Some("abrir-ficha");
        let boton = |e: &rune::ElementInfo| e.role == "button" && !titulo(e);
        let mut b = banco("nombre", "nota.txt", EngineKind::Rqbit, limpio());
        let (una, otra) = (b.base.join("nota.txt"), b.base.join("otra.txt"));
        assert_eq!(sacar(&mut b.rt, ID, titulo), Some(vec![una.clone()]));
        assert_eq!(b.rt.state.descarga_abierta, None, "sacarla no es pulsarla");
        assert_eq!(sacar(&mut b.rt, ID, boton), None);
        let s = &b.rt.state;
        assert!(s.viendo.is_none() && s.por_abrir.is_none() && s.dialogo.is_none());
        assert_eq!(sacar(&mut b.rt, ID, titulo), Some(vec![una.clone()]));
        std::fs::write(&otra, "algo").expect("archivo");
        let ruta = otra.display().to_string();
        b.rt.update(move |s, _| {
            let mut suya = s.registro[0].clone();
            (suya.infohash, suya.nombre) = (OTRA.into(), "otra.txt".into());
            suya.ruta = Some(ruta);
            s.registro.push(suya);
            s.verificaciones.insert(OTRA.into(), limpio());
        });
        b.rt.frame(0.1);
        b.rt.update(|s, _| {
            for id in [ID, OTRA] {
                crate::elegidas::tocar(s, id, crate::biblioteca::Toque::Suma);
            }
        });
        // La recién llegada entra deslizándose: se espera a que esté en su sitio.
        b.rt.frame(0.1);
        b.rt.settle_all();
        assert_eq!(crate::elegidas::elegidas(&b.rt.state).len(), 2);
        assert!(crate::elegidas::arrastre(&b.rt.state).is_some());
        let mut salen = sacar(&mut b.rt, OTRA, titulo).expect("salen");
        salen.sort();
        assert_eq!(salen, [una, otra]);
    }

    /// Pulsar el nombre de una terminada sigue abriendo su ficha.
    #[test]
    fn pulsar_el_nombre_de_una_terminada_abre_su_ficha() {
        let mut b = banco("pulsar", "nota.txt", EngineKind::Rqbit, limpio());
        b.rt.click("abrir-ficha");
        b.rt.frame(0.1);
        assert_eq!(b.rt.state.descarga_abierta.as_deref(), Some(ID));
    }

    #[test]
    fn de_una_carpeta_se_ensena_lo_mas_grande_que_no_este_escondido() {
        let base = std::env::temp_dir().join(format!("undaload-principal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Disco 1")).expect("carpeta");
        assert_eq!(principal(&base), base, "vacía, la propia carpeta");
        std::fs::write(base.join("leeme.txt"), "poco").expect("archivo");
        std::fs::write(base.join("Disco 1/tema.flac"), vec![0; 900]).expect("archivo");
        std::fs::write(base.join(".oculto"), vec![0; 5_000]).expect("archivo");
        std::os::unix::fs::symlink("/usr/bin/true", base.join("enlace")).expect("enlace");
        assert_eq!(principal(&base), base.join("Disco 1/tema.flac"));
        std::fs::remove_dir_all(&base).expect("borrar");
    }
}
