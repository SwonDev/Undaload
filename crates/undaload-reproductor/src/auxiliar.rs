//! El proceso que decodifica. Es otro programa (`undaload-reproductor`), dentro de una caja de arena: un
//! vídeo preparado para romper el decodificador se queda aquí, sin tus archivos, sin Internet y sin poder
//! lanzar nada.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use rune_objc::app_kit::{NSApplication, NSApplicationActivationPolicy};

use crate::dolby::{self, Dolby};
use crate::exposicion::Exposicion;
use crate::letras::Letras;
use crate::lienzo::{Contexto, Lienzo};
use crate::medidas;
use crate::mensajes::{
    Orden, Repeticion, Sentido, Suceso, TeclaMenu, leer_capitulos, leer_montajes, leer_pistas,
};
use crate::mpv::{self, FIN_POR_ERROR, Mpv, formato, suceso};
use crate::revelado::Laboratorio;
use crate::rotulos::{HASTA_LLEGAR, Rotulos, SI_LLEGA};
use crate::sonido::Mesa;

/// Argumento con el que se arranca. Detrás va la biblioteca.
pub(crate) const ARGUMENTO: &str = "--reproductor-aislado";
/// Con esto detrás, no abre ningún dispositivo de sonido.
pub(crate) const MUDO: &str = "--mudo";
/// Con esto detrás, solo saca fotogramas sueltos para la vista previa: sin sonido y gastando lo mínimo.
pub(crate) const MUESTRA: &str = "--muestra";
/// Detrás de esto va el nombre de la carpeta en la que macOS le guarda lo que prepara para la tarjeta gráfica.
pub(crate) const TARJETA: &str = "--tarjeta";
/// Con esto detrás, lee él mismo un disco de la persona (un DVD o un Blu-ray): lo demás se lo sirve la app.
pub(crate) const LEE_DISCO: &str = "--lee-disco";
/// El tiempo se cuenta con esta finura: más no se nota y despierta a la app para nada.
const PASO_TIEMPO: f64 = 0.2;
/// Lo mismo, tal como lo ha pedido la app: los bits de un `f64`.
static CADENCIA: AtomicU64 = AtomicU64::new(PASO_TIEMPO.to_bits());

/// Todo lo que hace `undaload-reproductor`, y con qué código sale. Solo atiende a la app que tiene al lado, y sin los permisos
/// de ella: para macOS, de lo que hace un proceso responde quien lo lanza si nadie dice otra cosa.
///
/// Con [`LEE_DISCO`] sí los tiene: el disco puede estar en Descargas o en uno externo, y a él macOS no se lo dejaría leer.
#[must_use]
pub fn atender_a_la_app() -> i32 {
    const NO: i32 = 2;
    if !undaload_engines::quien_reproduce::lo_lanza_la_app() {
        return NO;
    }
    let lee_disco = std::env::args_os().any(|a| a == LEE_DISCO);
    if !lee_disco && undaload_sistema::ajeno::responder_por_mi().is_err() {
        return NO;
    }
    atender().unwrap_or(NO)
}

/// Si a este proceso le toca hacer de reproductor, o pedir que se revise la libmpv, lo hace y devuelve con qué código
/// salir. Va lo primero en `main`, antes de que exista ninguna ventana. La app no lo llama: quien lo llama carga la
/// biblioteca que le digan.
#[must_use]
pub fn atender() -> Option<i32> {
    undaload_engines::quien_reproduce::lo_hace_este();
    let mut argumentos = std::env::args_os().skip(1);
    let que = argumentos.next()?;
    if que == undaload_engines::revision::ARGUMENTO {
        undaload_sistema::callado::morir_callado();
        undaload_engines::revision::atender(Path::new(&argumentos.next()?));
        return Some(0);
    }
    if que != ARGUMENTO {
        return None;
    }
    undaload_sistema::callado::morir_callado();
    let biblioteca = argumentos.next()?;
    let resto: Vec<_> = argumentos.collect();
    let con = |cual: &str| resto.iter().any(|a| a == cual);
    if let Some(nombre) = resto.iter().skip_while(|a| *a != TARJETA).nth(1) {
        // Si no se puede, se ve igual y los saltos de un Dolby Vision tardan más.
        let _ = undaload_engines::de_rato::usar_la_de(nombre);
    }
    let mut opciones = OPCIONES.to_vec();
    if con(MUDO) {
        // La salida nula consume el sonido a su ritmo, así que todo lo demás va igual.
        opciones.push(("ao", "null"));
    }
    if con(MUESTRA) {
        opciones.extend(DE_MUESTRA);
    }
    sin_icono_en_el_dock();
    Some(
        match trabajar(Path::new(&biblioteca), &opciones, con(MUDO), con(MUESTRA)) {
            Ok(()) => 0,
            Err(motivo) => {
                contar(&Suceso::Fallo(motivo));
                1
            }
        },
    )
}

/// Este proceso va dentro del paquete de la app: sin decirlo, macOS lo da de alta como otra app
/// más, con su icono en el Dock y su sitio en ⌘Tab.
fn sin_icono_en_el_dock() {
    // SAFETY: `atender` es lo primero de `main`, así que este es el hilo principal.
    let app = unsafe { NSApplication::shared_application() };
    let _ = app.set_activation_policy(NSApplicationActivationPolicy::Prohibited);
}

/// Lo que despierta al hilo que pinta.
#[derive(Default)]
struct Pendiente {
    cuadro: bool,
    tamano: Option<(u32, u32)>,
    captura: Option<(u32, u32)>,
    libres: Vec<u32>,
    /// Ha cambiado la luz con la que se pinta.
    luz: bool,
    salir: bool,
}

#[derive(Default)]
struct Aviso(Mutex<Pendiente>, Condvar);

impl Aviso {
    fn cambiar(&self, cambio: impl FnOnce(&mut Pendiente)) {
        cambio(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner));
        self.1.notify_one();
    }

    fn esperar(&self) -> Pendiente {
        let nada = |p: &mut Pendiente| {
            !p.cuadro
                && p.tamano.is_none()
                && p.captura.is_none()
                && p.libres.is_empty()
                && !p.luz
                && !p.salir
        };
        let mut p: MutexGuard<'_, Pendiente> = self
            .1
            .wait_while(self.0.lock().unwrap_or_else(PoisonError::into_inner), nada)
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut p)
    }
}

unsafe extern "C" fn hay_que_pintar(aviso: *mut c_void) {
    // SAFETY: es el `Aviso` filtrado en `trabajar`, que vale hasta el final del proceso.
    let aviso = unsafe { &*aviso.cast::<Aviso>() };
    aviso.cambiar(|p| p.cuadro = true);
}

fn trabajar(
    biblioteca: &Path,
    opciones: &[(&str, &str)],
    mudo: bool,
    muestra: bool,
) -> Result<(), String> {
    Dolby::preparar(biblioteca);
    let mpv = Mpv::cargar(biblioteca, opciones)?;
    let contexto = Contexto::nuevo()?;
    let mpv: &'static Mpv = Box::leak(Box::new(mpv));
    let aviso: &'static Aviso = Box::leak(Box::default());
    let exposicion: &'static Exposicion = Box::leak(Box::default());
    let rotulos: &'static Rotulos = Box::leak(Box::new(Rotulos::nuevos(mpv)));
    let dolby: &'static Dolby = Box::leak(Box::new(Dolby::nuevo(muestra)));
    // Sin él se ve todo menos el perfil 5 con sus colores: no es para dejar de abrir.
    let _ = Dolby::avisarse(mpv);
    let pintor = mpv.pintor()?;
    // SAFETY: `aviso` está filtrado y es `Sync`.
    unsafe { pintor.al_cambiar(hay_que_pintar, std::ptr::from_ref(aviso).cast_mut().cast()) };
    for (nombre, formato) in [
        ("time-pos", formato::NUMERO),
        ("duration", formato::NUMERO),
        ("demuxer-cache-time", formato::NUMERO),
        ("volume", formato::NUMERO),
        ("video-out-params/aspect", formato::NUMERO),
        ("pause", formato::SI_O_NO),
        ("paused-for-cache", formato::SI_O_NO),
        ("seeking", formato::SI_O_NO),
        ("eof-reached", formato::SI_O_NO),
        ("mute", formato::SI_O_NO),
        ("track-list", formato::TEXTO),
        ("chapter-list", formato::TEXTO),
        ("edition-list", formato::TEXTO),
        ("current-edition", formato::TEXTO),
        ("disc-menu-active", formato::SI_O_NO),
        ("video-params", formato::TEXTO),
    ] {
        mpv.observar(nombre, formato)?;
    }
    contar(&Suceso::Listo);
    std::thread::spawn(move || {
        atender_ordenes(mpv, aviso, exposicion, rotulos, mudo);
        aviso.cambiar(|p| p.salir = true);
    });
    std::thread::spawn(move || {
        contar_sucesos(mpv, aviso, exposicion, rotulos, dolby);
        aviso.cambiar(|p| p.salir = true);
    });

    let mut lienzo: Option<Lienzo> = None;
    // Queda algo por pintar: llegó sin sitio, o cambió el tamaño.
    let mut debe = false;
    // La última copia pedida: se tiene hasta la siguiente, que la app la lee cuando puede.
    let mut _captura: Option<Lienzo> = None;
    loop {
        let p = aviso.esperar();
        if p.salir {
            return Ok(());
        }
        let quieta = exposicion.quieta();
        let formato = quieta.formato();
        let mide = p.tamano.or_else(|| lienzo.as_ref().map(Lienzo::mide));
        if let Some(mide) = mide
            && lienzo.as_ref().map(|l| (l.mide(), l.formato())) != Some((mide, formato))
        {
            // Primero se suelta el anterior: a pantalla completa ocupan mucho.
            drop(lienzo.take());
            let nuevo = Lienzo::nuevo(&contexto, mide, formato)?;
            contar(&Suceso::Superficies(nuevo.numeros()));
            lienzo = Some(nuevo);
            debe = true;
        }
        if let Some(mide) = p.captura {
            let mut hoja = Lienzo::de_una(&contexto, mide, formato)?;
            if let Some(numero) = hoja.pintar(|destino| pintor.pintar(destino))? {
                _captura = Some(hoja);
                contar(&Suceso::Captura(numero));
            }
        }
        debe |= p.cuadro && pintor.hay_cuadro();
        let Some(lienzo) = &mut lienzo else {
            continue;
        };
        for numero in p.libres {
            lienzo.liberar(numero);
        }
        if debe
            && lienzo.hay_sitio()
            && let Some(numero) = lienzo.pintar(|destino| pintor.pintar(destino))?
        {
            debe = false;
            contar(&Suceso::Cuadro(numero));
        }
    }
}

/// Solo este vídeo: ni configuración, ni guiones, ni páginas, ni listas que pidan cosas a otros
/// sitios, ni teclas, ni letreros suyos.
const OPCIONES: &[(&str, &str)] = &[
    ("config", "no"),
    ("load-scripts", "no"),
    ("ytdl", "no"),
    ("access-references", "no"),
    ("load-unsafe-playlists", "no"),
    ("input-default-bindings", "no"),
    ("osc", "no"),
    ("osd-level", "0"),
    ("terminal", "no"),
    ("vo", "libmpv"),
    ("hwdec", dolby::DESCODIFICA),
    ("idle", "yes"),
    ("keep-open", "yes"),
    ("audio-client-name", "Undaload"),
    ("volume-max", "100"),
    ("alang", "es,spa,esp"),
    ("slang", "es,spa,esp"),
    ("sub-auto", "no"),
    ("deinterlace", "auto"),
    // Un trozo que aún no ha bajado puede tardar: la app ya dice que se está esperando.
    ("network-timeout", "3600"),
    // Entre dos canciones seguidas de un disco no hay silencio, y la de detrás se va leyendo antes.
    ("gapless-audio", "weak"),
    ("prefetch-playlist", "yes"),
    ("cache", "yes"),
    ("demuxer-max-bytes", "96MiB"),
    ("demuxer-max-back-bytes", "32MiB"),
];

/// Lo que se lee por delante, y lo que se guarda de lo ya visto, si el archivo está entero en el disco del Mac y hay poca
/// memoria. Con 88 Mb/s son tres segundos, y un disco de dentro contesta en milésimas.
const POCO: [(&str, &str); 2] = [
    ("demuxer-max-bytes", "32MiB"),
    ("demuxer-max-back-bytes", "8MiB"),
];

/// Para sacar fotogramas sueltos mientras otro proceso reproduce: ni sonido, ni subtítulos, ni leer por
/// delante, y con dos hilos, para no quitarle nada. Lo que no llegue pronto no se espera.
const DE_MUESTRA: &[(&str, &str)] = &[
    ("aid", "no"),
    ("sid", "no"),
    ("hr-seek", "no"),
    ("demuxer-readahead-secs", "0"),
    ("demuxer-max-bytes", "8MiB"),
    ("demuxer-max-back-bytes", "0"),
    ("vd-lavc-threads", "2"),
    ("vd-lavc-skiploopfilter", "all"),
    ("vd-lavc-fast", "yes"),
    ("network-timeout", "5"),
];

/// Lo que recuerda lo que se le ha pedido.
struct Mandos {
    mesa: Mesa,
    letras: Letras,
    laboratorio: Laboratorio,
    exposicion: &'static Exposicion,
    rotulos: &'static Rotulos,
    /// No suena por ningún sitio, se pida lo que se pida.
    mudo: bool,
}

fn atender_ordenes(
    mpv: &'static Mpv,
    aviso: &Aviso,
    exposicion: &'static Exposicion,
    rotulos: &'static Rotulos,
    mudo: bool,
) {
    let mut mandos = Mandos {
        mesa: Mesa::nueva(mpv),
        letras: Letras::nuevas(mpv, rotulos),
        laboratorio: Laboratorio::nuevo(mpv),
        exposicion,
        rotulos,
        mudo,
    };
    // Al cerrarse la entrada, la app ya no está o no quiere más: se acaba.
    for linea in std::io::stdin().lock().lines() {
        let Ok(linea) = linea else { return };
        let Ok(orden) = serde_json::from_str::<Orden>(&linea) else {
            continue;
        };
        // Sin abrirlo no hay nada que ver; que falle un ajuste no es para dejar de verlo.
        let abre = matches!(orden, Orden::Abrir { .. } | Orden::AbrirDisco { .. });
        if let Err(motivo) = cumplir(mpv, aviso, &mut mandos, orden) {
            contar(&if abre {
                Suceso::Fallo(motivo)
            } else {
                Suceso::SinHacer(motivo)
            });
        }
    }
}

fn cumplir(
    mpv: &'static Mpv,
    aviso: &Aviso,
    mandos: &mut Mandos,
    orden: Orden,
) -> Result<(), String> {
    let Mandos {
        mesa,
        letras,
        laboratorio,
        exposicion,
        rotulos,
        mudo,
    } = mandos;
    let si_o_no = |v: bool| if v { "yes" } else { "no" };
    match orden {
        Orden::AntesDeAbrir {
            sonido,
            a_medias,
            leer_poco,
        } => {
            if leer_poco {
                for (nombre, cuanto) in POCO {
                    mpv.poner(nombre, cuanto)?;
                }
            }
            if let Some(sonido) = sonido {
                mpv.ordenar(&["change-list", "audio-files", "append", solo_local(&sonido)?])?;
            }
            if a_medias {
                mpv.ordenar(&["set", "rebase-start-time", "no"])?;
            }
            Ok(())
        }
        Orden::Abrir {
            url,
            desde,
            volumen,
            pausa,
            lista,
            de_audio,
        } => {
            mpv.ordenar(&["set", "pause", si_o_no(pausa)])?;
            mesa.volumen(volumen)?;
            let desde = if desde.is_finite() {
                desde.max(0.0)
            } else {
                0.0
            };
            mpv.ordenar(&["set", "start", &format!("{desde:.3}")])?;
            // Solo la lista propia puede pedir sus trozos, y se empieza por el principio y no por lo
            // último que ha llegado. Cada proceso abre una sola cosa: a un archivo no se le toca nada.
            if lista {
                mpv.ordenar(&["set", "access-references", "yes"])?;
                mpv.ordenar(&["set", "demuxer-lavf-o", "live_start_index=0"])?;
            }
            if de_audio {
                mpv.ordenar(&["set", "audio-display", "no"])?;
            }
            // Una ristra de JPEG sin envoltorio se toma por una sola foto si no se dice que es un vídeo.
            if es_mjpeg(&url) {
                mpv.ordenar(&["set", "demuxer", "lavf"])?;
                mpv.ordenar(&["set", "demuxer-lavf-format", "mjpeg"])?;
            }
            mpv.ordenar(&["loadfile", solo_local(&url)?])
        }
        Orden::AbrirDisco {
            ruta,
            bluray,
            desde,
            volumen,
            pausa,
        } => {
            mpv.ordenar(&["set", "pause", si_o_no(pausa)])?;
            mesa.volumen(volumen)?;
            let desde = if desde.is_finite() {
                desde.max(0.0)
            } else {
                0.0
            };
            mpv.ordenar(&["set", "start", &format!("{desde:.3}")])?;
            let ruta = ruta
                .to_str()
                .ok_or("ese disco tiene un nombre que no se entiende")?;
            let (donde, que) = if bluray {
                ("bluray-device", "bd://")
            } else {
                ("dvd-device", "dvd://")
            };
            mpv.ordenar(&["set", donde, ruta])?;
            mpv.ordenar(&["loadfile", que])
        }
        Orden::Montaje(id) => {
            // Cada uno empieza por su principio.
            mpv.ordenar(&["set", "start", "0"])?;
            mpv.ordenar(&["set", "edition", &id.to_string()])
        }
        Orden::Menu(tecla) => mpv.ordenar(&[
            "discnav",
            match tecla {
                TeclaMenu::Arriba => "up",
                TeclaMenu::Abajo => "down",
                TeclaMenu::Izquierda => "left",
                TeclaMenu::Derecha => "right",
                TeclaMenu::Elegir => "select",
                TeclaMenu::Volver => "menu",
            },
        ]),
        Orden::Despues { url } => {
            let url = solo_local(&url)?;
            mpv.ordenar(&["playlist-clear"])?;
            // El segundo en el que empieza lo primero no vale para lo demás.
            mpv.ordenar(&["loadfile", url, "append", "-1", "start=0"])
        }
        Orden::SinDespues => mpv.ordenar(&["playlist-clear"]),
        Orden::Pasar => {
            mesa.de_golpe(1.0);
            mpv.ordenar(&["playlist-next", "weak"])
        }
        Orden::Fundir { hasta, segundos } => {
            mesa.fundir(hasta, segundos);
            Ok(())
        }
        Orden::Nivelar(como) => mesa.nivelar(como),
        Orden::Ecualizar(bandas) => mesa.ecualizar(&bandas),
        Orden::Cadencia(s) if s.is_finite() => {
            CADENCIA.store(s.clamp(0.05, 5.0).to_bits(), Ordering::Relaxed);
            Ok(())
        }
        Orden::Cadencia(_) => Ok(()),
        Orden::Pausa(v) => mpv.ordenar(&["set", "pause", si_o_no(v)]),
        Orden::Ir { segundo, exacto } if segundo.is_finite() => {
            rotulos.al_saltar(HASTA_LLEGAR)?;
            mpv.ordenar(&[
                "seek",
                &format!("{:.3}", segundo.max(0.0)),
                if exacto {
                    "absolute+exact"
                } else {
                    "absolute+keyframes"
                },
            ])
        }
        Orden::Ir { .. } => Ok(()),
        Orden::Frase(sentido) => {
            /// Con menos vista de una frase, volver es ir a la anterior.
            const RECIEN: f64 = 1.2;
            let numero = |que: &str| mpv.leer(que)?.parse::<f64>().ok();
            let cuantas = match sentido {
                Sentido::Adelante => "1",
                Sentido::Atras => match (numero("sub-start"), numero("time-pos")) {
                    (Some(sale), Some(va)) if va - sale > RECIEN => "0",
                    _ => "-1",
                },
            };
            rotulos.al_saltar(SI_LLEGA)?;
            mpv.ordenar(&["sub-seek", cuantas])
        }
        Orden::Volumen(v) => mesa.volumen(v),
        Orden::Silencio(v) => mpv.ordenar(&["set", "mute", si_o_no(v)]),
        Orden::Audio(id) => mpv.ordenar(&["set", "aid", &id.to_string()]),
        Orden::Subtitulos(id) => mpv.ordenar(&[
            "set",
            "sid",
            &id.map_or_else(|| "no".to_owned(), |id| id.to_string()),
        ]),
        Orden::SegundosSubtitulos(id) => mpv.ordenar(&[
            "set",
            "secondary-sid",
            &id.map_or_else(|| "no".to_owned(), |id| id.to_string()),
        ]),
        Orden::AspectoSubtitulos(aspecto) => letras.aplicar(aspecto),
        Orden::ProbarSubtitulos(si) => letras.probar(si),
        Orden::ApartarSubtitulos { parte, de_golpe } => letras.apartar(parte, de_golpe),
        Orden::Fotograma(Sentido::Adelante) => mpv.ordenar(&["frame-step"]),
        Orden::Fotograma(Sentido::Atras) => {
            rotulos.al_saltar(SI_LLEGA)?;
            mpv.ordenar(&["frame-back-step"])
        }
        Orden::Revelar(como) => laboratorio.revelar(como),
        Orden::Capturar => {
            let lado = |que: &str| mpv.leer(que)?.parse::<u32>().ok().filter(|n| *n > 1);
            let (Some(ancho), Some(alto)) = (lado("dwidth"), lado("dheight")) else {
                return Err("no hay imagen que copiar".to_owned());
            };
            aviso.cambiar(|p| p.captura = Some((ancho, alto)));
            Ok(())
        }
        Orden::Voces(como) => mesa.voces(como),
        Orden::SinTocar(_) if *mudo => Ok(()),
        Orden::SinTocar(si) => mesa.sin_tocar(si),
        Orden::Repetir(que) => repetir(mpv, que),
        // Elegir una salida pondría en marcha la de verdad.
        Orden::Salida(_) if *mudo => Ok(()),
        Orden::Salida(cual) => mpv.ordenar(&["set", "audio-device", &salida(cual.as_deref())]),
        Orden::Medir(si) => {
            medidas::medir(mpv, si, contar);
            Ok(())
        }
        Orden::AnadirSubtitulos {
            url,
            titulo,
            idioma,
            elegir,
        } => mpv.ordenar(&[
            "sub-add",
            solo_local(&url)?,
            if elegir { "select" } else { "auto" },
            &titulo,
            idioma.as_deref().unwrap_or(""),
        ]),
        Orden::AnadirSonido {
            url,
            titulo,
            elegir,
        } => mpv.ordenar(&[
            "audio-add",
            solo_local(&url)?,
            if elegir { "select" } else { "auto" },
            &titulo,
        ]),
        Orden::QuitarSubtitulos(id) => mpv.ordenar(&["sub-remove", &id.to_string()]),
        Orden::Retraso(s) if s.is_finite() => {
            mpv.ordenar(&["set", "sub-delay", &format!("{s:.3}")])
        }
        Orden::EscalaSubtitulos(e) => letras.escalar(e),
        Orden::Desfase(s) if s.is_finite() => {
            mpv.ordenar(&["set", "audio-delay", &format!("{s:.3}")])
        }
        Orden::Velocidad(v) if v.is_finite() => {
            mpv.ordenar(&["set", "speed", &format!("{:.2}", v.clamp(0.25, 4.0))])
        }
        Orden::Retraso(_) | Orden::Desfase(_) | Orden::Velocidad(_) => Ok(()),
        Orden::Tamano { ancho, alto } => {
            aviso.cambiar(|p| p.tamano = Some((ancho, alto)));
            Ok(())
        }
        Orden::Libre(numero) => {
            aviso.cambiar(|p| p.libres.push(numero));
            Ok(())
        }
        Orden::Amplia(si) => {
            if exposicion.permitir(si, &|que, valor| mpv.poner(que, valor))? {
                aviso.cambiar(|p| p.luz = true);
            }
            Ok(())
        }
    }
}

fn repetir(mpv: &Mpv, que: Repeticion) -> Result<(), String> {
    let (entero, desde, hasta) = match que {
        Repeticion::Trozo { desde, hasta }
            if desde.is_finite() && hasta.is_finite() && desde < hasta =>
        {
            (
                "no",
                format!("{:.3}", desde.max(0.0)),
                format!("{hasta:.3}"),
            )
        }
        Repeticion::Entero => ("inf", "no".to_owned(), "no".to_owned()),
        Repeticion::No | Repeticion::Trozo { .. } => ("no", "no".to_owned(), "no".to_owned()),
    };
    mpv.ordenar(&["set", "loop-file", entero])?;
    mpv.ordenar(&["set", "ab-loop-a", &desde])?;
    mpv.ordenar(&["set", "ab-loop-b", &hasta])
}

/// Como llama mpv a una salida de sonido de macOS.
fn salida(cual: Option<&str>) -> String {
    cual.filter(|id| !id.is_empty() && !id.chars().any(char::is_control))
        .map_or_else(|| "auto".to_owned(), |id| format!("coreaudio/{id}"))
}

fn es_mjpeg(url: &str) -> bool {
    [".mjpg", ".mjpeg"].iter().any(|e| url.ends_with(e))
}

fn solo_local(url: &str) -> Result<&str, String> {
    if undaload_engines::salida::es_de_este_mac(url) {
        Ok(url)
    } else {
        Err("dirección ajena".to_owned())
    }
}

fn contar_sucesos(
    mpv: &Mpv,
    aviso: &Aviso,
    exposicion: &Exposicion,
    rotulos: &Rotulos,
    dolby: &Dolby,
) {
    let mut contado = f64::NEG_INFINITY;
    // Lo que se está abriendo, y si ya se ha abierto algo: que falle lo de detrás no acaba con lo demás.
    let mut abriendo: Option<String> = None;
    let mut alguno = false;
    loop {
        let e = mpv.esperar();
        match e.id {
            suceso::CERRAR => return,
            suceso::RESPUESTA => {
                if let Some(que) = mpv.respuesta(e) {
                    contar(&Suceso::SinHacer(que));
                    // Si era un salto, no se va a llegar a ningún sitio.
                    let _ = rotulos.al_llegar();
                }
            }
            suceso::ENGANCHE => mpv.en_el_enganche(e, || dolby.al_saberlo(mpv)),
            suceso::EMPIEZA => {
                contado = f64::NEG_INFINITY;
                exposicion.al_abrir();
                abriendo = Some(mpv.leer("path").unwrap_or_default());
            }
            suceso::ABIERTO => {
                let url = abriendo.take().unwrap_or_default();
                alguno = true;
                contar(&Suceso::Abierto(url));
                if dolby.sin_sus_colores(mpv) {
                    contar(&Suceso::SinSusColores);
                }
            }
            // Tras un salto se cuenta el tiempo aunque se haya movido poco.
            suceso::COLOCADO => {
                contado = f64::NEG_INFINITY;
                dolby.al_saltar();
                if let Err(motivo) = rotulos.al_llegar() {
                    contar(&Suceso::SinHacer(motivo));
                }
            }
            suceso::FIN if !e.datos.is_null() => {
                // SAFETY: con este suceso, `datos` es un `mpv_event_end_file`, que empieza así.
                let fin = unsafe { &*e.datos.cast::<mpv::Fin>() };
                if fin.motivo == FIN_POR_ERROR
                    && let Some(url) = &abriendo
                    && dolby.otra_vez_sin_el(mpv)
                    && mpv.ordenar(&["loadfile", url]).is_ok()
                {
                    continue;
                }
                if fin.motivo == FIN_POR_ERROR {
                    let motivo = mpv.comprobar(fin.error).err().unwrap_or_default();
                    contar(&match abriendo.take() {
                        Some(url) if alguno => Suceso::NoAbre { url, motivo },
                        _ => Suceso::Fallo(motivo),
                    });
                }
            }
            suceso::PROPIEDAD if !e.datos.is_null() => {
                // SAFETY: con este suceso, `datos` es un `mpv_event_property`.
                let p = unsafe { &*e.datos.cast::<mpv::Propiedad>() };
                // SAFETY: `p` lo acaba de dar mpv y no se guarda.
                if let Some(parametros) = unsafe { leer_texto(p, "video-params") } {
                    let poner = |que: &str, valor: &str| mpv.poner(que, valor);
                    match exposicion.de_la_imagen(&parametros, &poner) {
                        Ok((brillo, repintar)) => {
                            if repintar {
                                aviso.cambiar(|p| p.luz = true);
                            }
                            if let Some(brillo) = brillo {
                                contar(&Suceso::Brillo(brillo));
                            }
                        }
                        Err(motivo) => contar(&Suceso::SinHacer(motivo)),
                    }
                    continue;
                }
                // SAFETY: lo mismo.
                let Some(que) = (unsafe { leer_propiedad(p) }) else {
                    continue;
                };
                // Mientras se abre lo siguiente, lo que se cuenta aún puede ser de lo anterior.
                if abriendo.is_some()
                    && matches!(
                        que,
                        Suceso::Tiempo(_) | Suceso::Duracion(_) | Suceso::Final(_)
                    )
                {
                    continue;
                }
                if let Suceso::Tiempo(t) = que {
                    if (t - contado).abs() < f64::from_bits(CADENCIA.load(Ordering::Relaxed)) {
                        continue;
                    }
                    contado = t;
                    if dolby.vigilar(mpv) {
                        contar(&Suceso::SinSusColores);
                    }
                }
                contar(&que);
            }
            _ => {}
        }
    }
}

/// Lo que vale la propiedad `cual`, si es esa y es un texto.
///
/// SAFETY: `p` tiene que ser la propiedad de un suceso que mpv acabe de dar.
unsafe fn leer_texto(p: &mpv::Propiedad, cual: &str) -> Option<String> {
    if p.formato != formato::TEXTO || p.datos.is_null() || p.nombre.is_null() {
        return None;
    }
    // SAFETY: mpv da el nombre terminado en cero y, con este formato, `datos` apunta a un puntero a un texto que
    // también lo está.
    unsafe {
        if CStr::from_ptr(p.nombre).to_bytes() != cual.as_bytes() {
            return None;
        }
        let texto = *p.datos.cast::<*const c_char>();
        (!texto.is_null()).then(|| CStr::from_ptr(texto).to_string_lossy().into_owned())
    }
}

/// SAFETY: `p` tiene que ser la propiedad de un suceso que mpv acabe de dar.
unsafe fn leer_propiedad(p: &mpv::Propiedad) -> Option<Suceso> {
    if p.datos.is_null() || p.nombre.is_null() {
        return None;
    }
    // SAFETY: mpv da el nombre terminado en cero.
    let nombre = unsafe { CStr::from_ptr(p.nombre) }.to_str().ok()?;
    match p.formato {
        formato::NUMERO => {
            // SAFETY: con este formato, `datos` apunta a un número.
            let v = unsafe { *p.datos.cast::<f64>() };
            Some(match nombre {
                "time-pos" => Suceso::Tiempo(v),
                "duration" => Suceso::Duracion(v),
                "demuxer-cache-time" => Suceso::Leido(v),
                "volume" => Suceso::Volumen(v),
                "video-out-params/aspect" => Suceso::Proporcion(v),
                _ => return None,
            })
        }
        formato::SI_O_NO => {
            // SAFETY: con este formato, `datos` apunta a un entero.
            let v = unsafe { *p.datos.cast::<c_int>() } != 0;
            Some(match nombre {
                "pause" => Suceso::Pausa(v),
                "paused-for-cache" => Suceso::Esperando(v),
                "seeking" => Suceso::Saltando(v),
                "eof-reached" => Suceso::Final(v),
                "mute" => Suceso::Silencio(v),
                "disc-menu-active" => Suceso::EnElMenu(v),
                _ => return None,
            })
        }
        formato::TEXTO => {
            // SAFETY: con este formato, `datos` apunta a un puntero a texto.
            let texto = unsafe { *p.datos.cast::<*const c_char>() };
            if texto.is_null() {
                return None;
            }
            // SAFETY: mpv da el texto terminado en cero.
            let texto = unsafe { CStr::from_ptr(texto) }.to_string_lossy();
            match nombre {
                "track-list" => Some(Suceso::Pistas(leer_pistas(&texto))),
                "current-edition" => texto.parse().ok().map(Suceso::Montaje),
                "edition-list" => Some(Suceso::Montajes(leer_montajes(&texto))),
                "chapter-list" => Some(Suceso::Capitulos(leer_capitulos(&texto))),
                _ => None,
            }
        }
        _ => None,
    }
}

fn contar(suceso: &Suceso) {
    let Ok(mut linea) = serde_json::to_vec(suceso) else {
        return;
    };
    linea.push(b'\n');
    // Con la salida cerrada la app ya no está, y la entrada lo dirá enseguida.
    let mut salida = std::io::stdout().lock();
    let _ = salida.write_all(&linea).and_then(|()| salida.flush());
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn solo_lo_que_es_una_ristra_de_jpeg_se_abre_como_tal() {
        assert!(
            es_mjpeg("http://127.0.0.1:80/x/a.mjpeg") && es_mjpeg("http://127.0.0.1:80/x/a.mjpg")
        );
        assert!(
            !es_mjpeg("http://127.0.0.1:80/x/a.jpg")
                && !es_mjpeg("http://127.0.0.1:80/mjpeg/a.mkv")
        );
    }

    #[test]
    fn el_hilo_que_pinta_no_pierde_avisos() {
        let aviso = Arc::new(Aviso::default());
        aviso.cambiar(|p| p.libres.push(3));
        aviso.cambiar(|p| p.tamano = Some((10, 20)));
        let p = aviso.esperar();
        assert_eq!(
            (p.libres, p.tamano, p.cuadro),
            (vec![3], Some((10, 20)), false)
        );
        let otro = aviso.clone();
        let hilo = std::thread::spawn(move || otro.esperar().salir);
        aviso.cambiar(|p| p.salir = true);
        assert!(hilo.join().expect("acaba"));
    }

    #[test]
    fn una_salida_es_la_del_mac_o_una_suya() {
        assert_eq!(salida(None), "auto");
        assert_eq!(salida(Some("")), "auto");
        assert_eq!(salida(Some("a\nb")), "auto");
        assert_eq!(
            salida(Some("AirPods-1:output")),
            "coreaudio/AirPods-1:output"
        );
    }

    #[test]
    fn solo_se_abre_lo_que_sirve_la_app() {
        assert!(solo_local("http://127.0.0.1:80/a").is_ok());
        for ajena in [
            "https://example.com/a",
            "file:///etc/passwd",
            "http://127.0.0.1.example.com:1/",
        ] {
            assert!(solo_local(ajena).is_err(), "{ajena}");
        }
    }
}
