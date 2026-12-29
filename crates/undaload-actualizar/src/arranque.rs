//! Lo primero que hace la app al abrirse: saber si se estrena una versión, si hay que volver a la de
//! antes o si acaba de volver.
//!
//! La copia de los datos se hace aquí, en la versión nueva y antes de abrir nada, y no al cerrar la
//! vieja: cerrar tiene los segundos contados, y así también vale para otra cuenta del Mac, que se
//! encuentra la app ya cambiada y tiene sus propios datos.

use std::path::PathBuf;

use rune_update::macos::receipt;
use rune_update::store::ApplyFailureKind;

use crate::anotar;
use crate::origen::secuencia;
use crate::registro::{Descartada, Entrega, Estreno, Fallida, Registro, Via, Vuelta};
use crate::vigia::{self, Dicho, Orden};
use crate::{Cerrojo, Sitio, copia, mac};

/// Arranques que se le dan a una versión nueva. Al primero que falla con alguien mirando ya se vuelve;
/// el segundo es para cuando se fue la luz y no se sabe si falló.
const ARRANQUES: u32 = 2;

/// Cómo empieza la app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comienzo {
    /// Una versión que no ha podido quedarse, sin contar todavía.
    pub vuelta: Option<Vuelta>,
    /// La ventana estaba cerrada al ponerse al día: sigue cerrada.
    pub sin_ventana: bool,
    /// Hay novedades que enseñar.
    pub novedades: bool,
    /// La persona aún no ha visto la app nunca: en lugar de lo nuevo se le enseña lo primero.
    pub primera: bool,
    /// Se estrena y hay quien reponga la de antes: si no puede con los datos, tiene que salir con un fallo.
    pub vigilada: bool,
    /// La firma ha cambiado: lo que guarda el Llavero hay que volver a guardarlo a su nombre.
    pub otra_firma: bool,
    /// Los datos son de una versión posterior y no se han podido reponer los de esta. No se pueden usar.
    pub sin_reponer: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Paso {
    /// Todo como siempre.
    Normal,
    /// Primer arranque de esta versión; cuántos lleva con este.
    Estrenar(u32),
    /// Esta versión no arranca: que vuelva la de antes.
    Volver,
    /// Acaba de volver esta porque la otra no arrancó.
    HaVuelto(String),
    /// Se entregó otra, pero sigue esta.
    NoSeInstalo(String),
}

fn decidir(r: &Registro, mia: &str) -> Paso {
    let confirmada = |v: &str| r.confirmada.as_deref() == Some(v);
    if let Some(e) = r.estreno.as_ref().filter(|e| !confirmada(&e.version)) {
        if e.version == mia {
            return match e.intentos {
                n if e.cerrado => Paso::Estrenar(n.max(1)),
                n if n >= ARRANQUES => Paso::Volver,
                n => Paso::Estrenar(n + 1),
            };
        }
        if secuencia(&e.version) > secuencia(mia) {
            return Paso::HaVuelto(e.version.clone());
        }
    }
    if let Some(e) = r.entrega.as_ref().filter(|e| e.de == mia && e.a != mia) {
        return Paso::NoSeInstalo(e.a.clone());
    }
    if confirmada(mia) {
        Paso::Normal
    } else {
        Paso::Estrenar(1)
    }
}

/// Prepara el arranque. Va antes de abrir la base o los ajustes. Sin nada que devolver, este proceso
/// tiene que terminar: otro repone la versión de antes y la abre.
///
/// Pide el cerrojo de los datos porque los copia y los repone enteros: con otra app escribiendo en ellos
/// se perdería lo suyo. Contar los arranques tampoco vale si la que cuenta no es la única.
#[must_use]
pub fn preparar(sitio: &Sitio, los_datos_son_mios: &Cerrojo) -> Option<Comienzo> {
    undaload_sistema::diario::abrir(&sitio.datos.carpeta);
    let mut r = Registro::leer(&sitio.carpeta);
    if let Some(app) = que_siga(sitio, &mut r) {
        los_datos_son_mios.cerrando();
        mac::dar_paso(&app, &sitio.ejecutable, sitio.reabrir);
        return None;
    }
    recordar_el_estreno(&mut r, sitio);
    let mia = sitio.version.as_str();
    // Lo que ha dejado dicho quien esperaba a que se pusiera. Se quita aquí, que es donde se tienen los datos.
    let la_piden = quitar(&sitio.carpeta.join(CON_VENTANA));
    if quitar(&sitio.carpeta.join(SIN_ESPERAR))
        && let Some(e) = &mut r.entrega
    {
        // Ni se le espera ni se le pide otra vez: se sigue con lo que hay, y se bajará de nuevo.
        (e.quien, e.desde, e.retomada) = (0, 0, true);
    }
    let paso = decidir(&r, mia);
    let sin_ventana = std::mem::take(&mut r.sin_ventana) && !la_piden;
    let mut comienzo = Comienzo {
        sin_ventana,
        ..Comienzo::default()
    };
    let hay_datos = sitio.datos.carpeta.join(&sitio.datos.base).exists();
    match paso {
        Paso::Normal => {
            r.entrega = None;
            r.estreno = None;
        }
        Paso::Estrenar(_) if !hay_datos => {
            // Recién instalada: ni hay nada que guardar ni nada que contarle de otra versión.
            r.confirmada = Some(mia.to_owned());
            r.entrega = None;
            r.estreno = None;
        }
        Paso::Estrenar(intentos) => {
            let guardada = copia::guardar(&sitio.datos, &sitio.copia(), mia);
            r.estreno = Some(estreno(mia, intentos));
            // Sin copia no se dejan los datos en manos de una versión nueva, si se puede volver.
            if guardada.is_err() {
                r.sin_ventana = sin_ventana;
                // Quien repone comprueba que se está estrenando: tiene que estar escrito antes.
                apuntar(&r, sitio);
                if encargar(sitio, &r, true) {
                    return None;
                }
                r.sin_ventana = false;
            }
            let firma = sitio.app.as_deref().and_then(mac::requisito);
            comienzo.otra_firma = firma.is_some() && firma != r.firma;
            r.firma = firma;
            // Quien vigila lee el registro: tiene que estar escrito antes de que empiece.
            if apuntar(&r, sitio) {
                comienzo.vigilada = encargar(sitio, &r, false);
            } else if encargar(sitio, &r, true) {
                // Sin poder apuntarlo nadie sabría que esta falla: se queda la de antes, que aún tiene sus datos.
                return None;
            }
        }
        Paso::Volver => {
            r.sin_ventana = sin_ventana;
            apuntar(&r, sitio);
            if encargar(sitio, &r, true) {
                return None;
            }
            r.sin_ventana = false;
            // No queda copia de la de antes: se sigue intentando con esta.
        }
        Paso::HaVuelto(otra) => {
            // Sin copia no los llegó a tocar: la hace antes que nada.
            if let Err(e) = copia::reponer(&sitio.datos, &sitio.copia()) {
                anotar(format_args!(
                    "no se pudieron reponer los datos de antes: {e}"
                ));
                // Se vuelve a intentar la próxima vez. La copia no se toca.
                r.sin_ventana = false;
                apuntar(&r, sitio);
                comienzo.sin_reponer = true;
                return Some(comienzo);
            }
            asentar(&mut r, mia);
            r.vuelta = Some(Vuelta {
                de: otra,
                a: mia.to_owned(),
                abierta: true,
            });
        }
        // Se cerró para cambiarse y nadie la cambió: que no se quede en nada.
        Paso::NoSeInstalo(_) if vigia::retomar(sitio, &mut r) => {
            los_datos_son_mios.cerrando();
            return None;
        }
        Paso::NoSeInstalo(otra) => {
            // Si solo la han vuelto a abrir antes de tiempo, no es un fallo.
            let fallo = receipt::peek_apply_failure_info(&sitio.carpeta);
            if let Some(e) = r.entrega.take()
                && fallo.is_some_and(|f| {
                    f.version == e.a && f.kind != ApplyFailureKind::ReplacementCrashed
                })
            {
                // Contado: otra vez que solo la abran antes de tiempo no puede contar por este.
                receipt::clear_apply_failure(&sitio.carpeta);
                r.fallida = Some(Fallida::otra_vez(r.fallida.take(), &e.a, &e.huella));
            }
            asentar(&mut r, mia);
            r.vuelta = Some(Vuelta {
                de: otra,
                a: mia.to_owned(),
                abierta: false,
            });
        }
    }
    comienzo.vuelta.clone_from(&r.vuelta);
    comienzo.primera = r.vuelta.is_none() && r.novedades.is_none();
    comienzo.novedades = r.vuelta.is_none()
        && r.novedades.as_deref().is_some_and(|vistas| {
            vistas != mia && secuencia(vistas).is_none_or(|v| Some(v) < secuencia(mia))
        });
    apuntar(&r, sitio);
    if r.estreno.is_none() {
        limpiar(sitio);
    }
    Some(comienzo)
}

/// ¿Se está cambiando esta versión por otra ahora mismo? Aún está puesta esta, o quien la cambia tiene todavía los datos: abrirlos
/// no se puede, y esta ya no es la que tiene que abrirlos. Solo mira.
#[must_use]
pub fn se_esta_poniendo(sitio: &Sitio) -> bool {
    // Ya se esperó bastante una vez.
    if sitio.carpeta.join(SIN_ESPERAR).exists() {
        return false;
    }
    let pedida = Registro::leer(&sitio.carpeta)
        .entrega
        .is_some_and(|e| e.de == sitio.version && e.hay_quien());
    let sigue_puesta = || {
        let puesta = sitio.app.as_deref().and_then(mac::version_de);
        puesta.as_ref() == Some(&sitio.version)
    };
    pedida && (undaload_sistema::unico::se_van_a_dejar(&sitio.datos.carpeta) || sigue_puesta())
}

/// Lo que deja dicho quien espera. Cada cosa en su archivo: `arranque.json` solo lo escribe quien tiene los datos, y si no
/// se pisarían.
const CON_VENTANA: &str = "con-ventana";
const SIN_ESPERAR: &str = "sin-esperar";

fn dejar_dicho(sitio: &Sitio, cual: &str, que: &str) -> bool {
    let hecho = std::fs::create_dir_all(&sitio.carpeta)
        .and_then(|()| std::fs::write(sitio.carpeta.join(cual), que));
    if let Err(e) = &hecho {
        anotar(format_args!("no se pudo dejar dicho «{cual}»: {e}"));
    }
    hecho.is_ok()
}

/// Quita ese archivo, y dice si estaba.
fn quitar(ruta: &std::path::Path) -> bool {
    std::fs::remove_file(ruta).is_ok()
}

/// La persona ha abierto la app mientras se cambia: la nueva sale con su ventana, aunque se pusiera con ella cerrada.
pub fn la_quieren_ver(sitio: &Sitio) {
    dejar_dicho(sitio, CON_VENTANA, "");
}

/// ¿Tiene que salir la app sin ventana?
pub(crate) fn sale_sin_ventana(carpeta: &std::path::Path) -> bool {
    Registro::leer(carpeta).sin_ventana && !carpeta.join(CON_VENTANA).exists()
}

/// Ha pasado demasiado sin que cambie nada: se deja de esperar a quien la pone, y al abrir la app se olvida. Si aún estuviera en
/// ello no pasa nada, que sin los datos no cambia la app. Dice si se ha podido apuntar.
pub fn no_esperar_mas(sitio: &Sitio) -> bool {
    dejar_dicho(sitio, SIN_ESPERAR, "")
}

/// La app que tiene que seguir en vez de este proceso, si no es este el que toca: un corte dejó la app fuera de su sitio,
/// o la han cambiado mientras este esperaba a que se cerrara la otra. Con la de antes en marcha y el paquete de la nueva,
/// lo que cargase después sería de otra versión.
fn que_siga(sitio: &Sitio, r: &mut Registro) -> Option<PathBuf> {
    let esta = sitio.app.as_deref()?;
    if let Some(m) = r.mudanza.take() {
        let otra = mac::acabar_la_mudanza(&m, esta);
        // La que se abre tira la apartada; y si no ha podido volver a su sitio, se prueba otra vez.
        if m.aparte.exists() && (otra.is_some() || !m.sitio.exists()) {
            r.mudanza = Some(m);
        }
        apuntar(r, sitio);
        if let Some(otra) = otra {
            mac::dar_de_alta(&otra);
            return Some(otra);
        }
    }
    let puesta = mac::version_de(esta).filter(|v| *v != sitio.version);
    let cambiada =
        puesta.is_some_and(|v| r.entrega.as_ref().is_some_and(|e| v == e.a || v == e.de));
    let ya = std::mem::replace(&mut r.relevo, cambiada);
    // Sin poder apuntarlo podría repetirse sin fin.
    (cambiada && !ya && apuntar(r, sitio)).then(|| esta.to_path_buf())
}

/// Lo apuntado se ha perdido y hay una copia de los datos: solo la hay mientras se estrena una versión. Sin esto, la
/// de antes no sabría que ha vuelto: seguiría con los datos que cambió la otra y tiraría los suyos.
fn recordar_el_estreno(r: &mut Registro, sitio: &Sitio) {
    if r.confirmada.is_some() || r.estreno.is_some() {
        return;
    }
    if let Some(version) = copia::para(&sitio.copia()) {
        anotar(format_args!("por la copia, se estrenaba la {version}"));
        r.estreno = Some(estreno(&version, 1));
    }
}

/// Guarda el registro y dice si ha podido.
fn apuntar(r: &Registro, sitio: &Sitio) -> bool {
    let guardado = r.guardar(&sitio.carpeta);
    if let Err(e) = &guardado {
        anotar(format_args!("no se pudo apuntar el arranque: {e}"));
    }
    guardado.is_ok()
}

/// Cambia lo apuntado; si no puede, consta en el diario.
fn cambiar(sitio: &Sitio, como: impl FnOnce(&mut Registro)) {
    if let Err(e) = Registro::cambiar(&sitio.carpeta, como) {
        anotar(format_args!("no se pudo cambiar lo apuntado: {e}"));
    }
}

/// ¿Se puede escribir el registro? Sin él no hay vuelta atrás, así que tampoco se cambia de versión.
pub(crate) fn se_puede_apuntar(sitio: &Sitio) -> bool {
    let hecho = Registro::repasar(&sitio.carpeta);
    if let Err(e) = &hecho {
        anotar(format_args!("no se puede apuntar: {e}"));
    }
    hecho.is_ok()
}

fn estreno(version: &str, intentos: u32) -> Estreno {
    Estreno {
        version: version.to_owned(),
        intentos,
        visto: false,
        cerrado: false,
    }
}

fn asentar(r: &mut Registro, version: &str) {
    r.confirmada = Some(version.to_owned());
    r.estreno = None;
    r.entrega = None;
}

/// Lanza la versión de antes para que vigile a esta, o para que la reponga ya. Dice si lo ha hecho.
fn encargar(sitio: &Sitio, r: &Registro, reponer: bool) -> bool {
    let Some(app) = &sitio.app else {
        return false;
    };
    let anterior = sitio.anterior(app);
    let suya = mac::version_de(&anterior);
    if suya.is_none_or(|v| secuencia(&v) >= secuencia(&sitio.version)) {
        return false;
    }
    // A quien la está usando en otra cuenta no se le cambia: se sigue con esta.
    if reponer && mac::abierta_en_otra_cuenta(&app.join(&sitio.ejecutable), sitio.cuenta) {
        anotar("no se vuelve a la de antes: otra cuenta tiene abierta la app");
        return false;
    }
    // Lo último: ahí puede escribir cualquier programa de la persona. Tiene que estar en ese sitio, que es donde la busca la
    // versión de antes, y por eso no se lanza una copia recién hecha. Tampoco se le presta nada: responde de sí misma.
    if let Err(e) = mac::es_de_las_mias(&anterior) {
        anotar(format_args!("lo guardado para volver no vale: {e}"));
        return false;
    }
    let entrega = r.entrega.as_ref().filter(|e| e.a == sitio.version);
    Orden {
        carpeta: sitio.carpeta.clone(),
        ejecutable: anterior.join(&sitio.ejecutable),
        anterior,
        app: app.clone(),
        proceso: std::process::id(),
        version: sitio.version.clone(),
        huella: entrega.map(|e| e.huella.clone()).unwrap_or_default(),
        // `rune-update` solo mira el primer arranque.
        via: entrega
            .filter(|_| r.estreno.as_ref().is_none_or(|e| e.intentos <= 1))
            .map_or(Via::AlCerrar, |e| e.via),
        reponer,
        reabrir: sitio.reabrir,
        paciencia: sitio.paciencia,
        cuenta: sitio.cuenta,
    }
    .lanzar()
}

/// Borra lo guardado para volver, cuando ya no hace falta.
fn limpiar(sitio: &Sitio) {
    let anterior = sitio.app.as_deref().map(|app| sitio.anterior(app));
    for sobra in std::iter::once(sitio.copia()).chain(anterior) {
        // Se vuelve a intentar en el próximo arranque.
        if let Err(e) = copia::borrar(&sobra) {
            anotar(format_args!("no se pudo borrar {}: {e}", sobra.display()));
        }
    }
}

/// Se ha visto la ventana, o se ha dado una vuelta sin ella.
pub(crate) fn se_ve(sitio: &Sitio) {
    vigia::decir(Dicho::Vista);
    con_estreno(sitio, |e| e.visto = true);
}

/// Se cierra bien antes de darse por buena: no es un fallo.
pub(crate) fn se_cierra(sitio: &Sitio) {
    vigia::decir(Dicho::Cerrada);
    con_estreno(sitio, |e| e.cerrado = true);
}

fn con_estreno(sitio: &Sitio, como: impl FnOnce(&mut Estreno)) {
    cambiar(sitio, |r| {
        if let Some(e) = r.estreno.as_mut().filter(|e| e.version == sitio.version) {
            como(e);
        }
    });
}

/// Esta versión funciona. Desde aquí ya no se vuelve sola a la de antes, se pueda apuntar o no.
///
/// # Errors
/// Si no se puede apuntar: hay que volver a intentarlo.
pub(crate) fn confirmar(sitio: &Sitio) -> std::io::Result<()> {
    vigia::decir(Dicho::Buena);
    let apuntado = Registro::cambiar(&sitio.carpeta, |r| asentar(r, &sitio.version));
    // Con el disco lleno no se puede escribir, pero borrar sí: sin lo guardado para volver, nadie pisa ya lo que haga hoy
    // la persona.
    limpiar(sitio);
    apuntado
}

/// Apunta que se va a instalar `a`.
pub(crate) fn entregar(sitio: &Sitio, a: &str, huella: &str, via: Via, sin_ventana: bool) {
    cambiar(sitio, |r| {
        r.entrega = Some(Entrega {
            de: sitio.version.clone(),
            a: a.to_owned(),
            via,
            huella: huella.to_owned(),
            quien: 0,
            desde: 0,
            retomada: false,
        });
        r.sin_ventana = sin_ventana;
    });
}

/// Ese paquete no va en este Mac: no se vuelve a bajar.
pub(crate) fn descartar(sitio: &Sitio, version: &str, huella: &str, pide: Option<String>) {
    let suya = Descartada::ahora(version, huella, pide);
    cambiar(sitio, |r| r.descartada = Some(suya));
}

/// Otra oportunidad para la que se descartó.
pub(crate) fn perdonar(sitio: &Sitio) {
    cambiar(sitio, |r| {
        r.descartada = None;
        r.fallida = None;
    });
}

/// Ya se ha contado la vuelta.
pub(crate) fn contada(sitio: &Sitio) {
    cambiar(sitio, |r| r.vuelta = None);
}

/// Ya se han visto las novedades.
pub(crate) fn novedades_vistas(sitio: &Sitio) {
    cambiar(sitio, |r| r.novedades = Some(sitio.version.clone()));
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::pruebas::{cerrojo, temporal};
    use crate::{Datos, Reabrir};
    use std::path::{Path, PathBuf};

    fn sitio(raiz: &Path, version: &str) -> Sitio {
        Sitio {
            version: version.to_owned(),
            app: None,
            ejecutable: PathBuf::new(),
            carpeta: raiz.join("actualizaciones"),
            datos: Datos {
                carpeta: raiz.to_path_buf(),
                base: "undaload.db".to_owned(),
                con_estado: Vec::new(),
            },
            reabrir: Reabrir::Directo,
            paciencia: std::time::Duration::from_secs(90),
            cuenta: mac::esta_cuenta(),
        }
    }

    fn preparar(sitio: &Sitio) -> Option<Comienzo> {
        super::preparar(sitio, &cerrojo(&sitio.datos.carpeta))
    }

    fn base(raiz: &Path) -> String {
        std::fs::read_to_string(raiz.join("undaload.db")).unwrap_or_default()
    }

    /// Lo dice solo a la versión que se está cambiando, y solo mientras quien la cambia sigue en ello: a la nueva, que se abre
    /// con él todavía mirando, la dejaría sin arrancar.
    #[test]
    fn se_sabe_que_se_esta_poniendo_otra_version() {
        use undaload_sistema::unico::{Toma, tomar_de_paso};
        let t = temporal("poniendose");
        let (vieja, nueva) = (sitio(&t, "1.0.0"), sitio(&t, "1.1.0"));
        assert!(!se_esta_poniendo(&vieja), "nadie la cambia");
        // Quien la pone se reconoce por su orden.
        let mut suyo_es = std::process::Command::new("/bin/sh")
            .args(["-c", "sleep 60; :", "sh", "--poner-1"])
            .spawn()
            .expect("arranca");
        let desde = undaload_sistema::procesos::empezo(suyo_es.id()).expect("vive");
        let pedir = |quien| {
            Registro::cambiar(&vieja.carpeta, |r| {
                r.entrega = Some(Entrega {
                    de: "1.0.0".to_owned(),
                    a: "1.1.0".to_owned(),
                    via: Via::AlCerrar,
                    huella: String::new(),
                    quien,
                    desde: if quien == suyo_es.id() { desde } else { 0 },
                    retomada: false,
                });
            })
            .expect("se apunta");
        };
        pedir(suyo_es.id());
        assert!(!se_esta_poniendo(&vieja), "aún no ha cogido los datos");
        let Ok(Toma::Mia(suyo)) = tomar_de_paso(&t, None) else {
            panic!("son de otro");
        };
        assert!(se_esta_poniendo(&vieja) && !se_esta_poniendo(&nueva));
        pedir(0);
        assert!(!se_esta_poniendo(&vieja), "no hay quien la ponga");
        pedir(suyo_es.id());
        drop(suyo);
        assert!(!se_esta_poniendo(&vieja), "ha acabado");

        // Entre que se cierra la de antes y se cogen los datos no los tiene nadie, y sigue puesta esta.
        let app = t.join("Prueba.app");
        let poner = |version: &str| {
            std::fs::create_dir_all(app.join("Contents")).expect("carpeta");
            let plist = format!(
                "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict>\
                 <key>CFBundleIdentifier</key><string>es.undaload.prueba</string>\
                 <key>CFBundleExecutable</key><string>prueba</string>\
                 <key>CFBundleShortVersionString</key><string>{version}</string>\
                 <key>CFBundleVersion</key><string>{version}</string></dict></plist>"
            );
            std::fs::write(app.join("Contents/Info.plist"), plist).expect("ficha");
        };
        let con_app = Sitio {
            app: Some(app.clone()),
            ..vieja.clone()
        };
        poner("1.0.0");
        assert!(se_esta_poniendo(&con_app));
        poner("1.1.0");
        assert!(!se_esta_poniendo(&con_app), "ya está puesta la otra");
        // Sin saber quién la cambia, o con lo apuntado ilegible, no se inventa.
        poner("1.0.0");
        pedir(0);
        assert!(!se_esta_poniendo(&con_app));
        std::fs::write(vieja.carpeta.join("arranque.json"), "{").expect("roto");
        assert!(!se_esta_poniendo(&con_app));

        // El Mac se apagó a medias, y ahora ese número es de otro. Da igual que se apuntara cuándo empezó o no.
        pedir(suyo_es.id());
        assert!(se_esta_poniendo(&con_app));
        Registro::cambiar(&vieja.carpeta, |r| {
            r.entrega.as_mut().expect("pedida").desde += 1;
        })
        .expect("se apunta");
        assert!(!se_esta_poniendo(&con_app), "empezó en otro momento");
        pedir(std::process::id());
        assert!(!se_esta_poniendo(&con_app), "no es quien la pone");
        // El tope: ya no se le espera aunque siga ahí, y al abrir se olvida.
        pedir(suyo_es.id());
        assert!(se_esta_poniendo(&con_app) && no_esperar_mas(&con_app));
        assert!(!se_esta_poniendo(&con_app));
        std::fs::write(t.join("undaload.db"), "datos").expect("base");
        assert!(preparar(&vieja).is_some(), "se abre como siempre");
        let r = Registro::leer(&vieja.carpeta);
        assert!(r.entrega.is_none() && !vieja.carpeta.join(SIN_ESPERAR).exists());
        suyo_es.kill().expect("matar");
        suyo_es.wait().expect("fin");
    }

    /// Se puso con la ventana cerrada, pero la persona la ha abierto entretanto.
    #[test]
    fn si_la_abren_mientras_se_pone_sale_con_ventana() {
        let t = temporal("con-ventana");
        let vieja = sitio(&t, "1.0.0");
        Registro::cambiar(&vieja.carpeta, |r| r.sin_ventana = true).expect("se apunta");
        let antes = std::fs::read(vieja.carpeta.join("arranque.json")).expect("registro");
        assert!(sale_sin_ventana(&vieja.carpeta));
        la_quieren_ver(&vieja);
        assert!(!sale_sin_ventana(&vieja.carpeta));
        let ahora = std::fs::read(vieja.carpeta.join("arranque.json")).expect("registro");
        assert_eq!(antes, ahora, "solo lo escribe quien tiene los datos");
        assert!(preparar(&vieja).is_some_and(|c| !c.sin_ventana));
        assert!(!vieja.carpeta.join(CON_VENTANA).exists(), "vale una vez");
    }

    #[test]
    fn recien_instalada_ni_copia_ni_cuenta_novedades() {
        let t = temporal("nueva");
        let s = sitio(&t, "0.2.0");
        let primera = Some(Comienzo {
            primera: true,
            ..Comienzo::default()
        });
        assert_eq!(preparar(&s), primera);
        assert!(!s.copia().exists());
        std::fs::write(t.join("undaload.db"), "1").expect("base");
        assert_eq!(preparar(&s), primera, "se cerró sin verlo");
        novedades_vistas(&s);
        assert_eq!(preparar(&s), Some(Comienzo::default()));
        let _ = std::fs::remove_dir_all(t);
    }

    #[test]
    fn al_estrenar_guarda_los_datos_y_al_confirmar_los_suelta() {
        let t = temporal("estreno");
        std::fs::write(t.join("undaload.db"), "1").expect("base");
        let s = sitio(&t, "0.2.0");
        Registro::cambiar(&s.carpeta, |r| r.novedades = Some("0.1.0".to_owned())).expect("vista");
        let comienzo = preparar(&s).expect("sigue");
        assert!(comienzo.novedades && comienzo.vuelta.is_none());
        assert!(s.copia().join("datos/undaload.db").exists());
        confirmar(&s).expect("confirmada");
        assert!(!s.copia().exists());
        assert!(preparar(&s).expect("sigue").novedades, "aún sin ver");
        novedades_vistas(&s);
        assert!(!preparar(&s).expect("sigue").novedades);
        let _ = std::fs::remove_dir_all(t);
    }

    /// Una copia vieja abierta a mano no cuenta como nuevo lo que ya se vio en una posterior.
    #[test]
    fn la_de_antes_no_ensena_novedades_que_ya_no_lo_son() {
        let t = temporal("novedades");
        std::fs::write(t.join("undaload.db"), "1").expect("base");
        let s = sitio(&t, "0.1.0");
        for (vistas, nuevas) in [("0.2.0", false), ("0.1.0", false), ("0.0.9", true)] {
            Registro::cambiar(&s.carpeta, |r| r.novedades = Some(vistas.to_owned())).expect("ya");
            assert_eq!(preparar(&s).expect("sigue").novedades, nuevas, "{vistas}");
        }
        let _ = std::fs::remove_dir_all(t);
    }

    /// Es lo que se encuentra la de antes cuando la nueva se cae después de haber cambiado la base.
    #[test]
    fn la_que_vuelve_recupera_sus_datos_y_lo_cuenta_hasta_que_se_lee() {
        let t = temporal("vuelve");
        std::fs::write(t.join("undaload.db"), "de la 1").expect("base");
        let vieja = sitio(&t, "0.1.0");
        preparar(&vieja).expect("sigue");
        confirmar(&vieja).expect("confirmada");
        let nueva = sitio(&t, "0.2.0");
        preparar(&nueva).expect("sigue");
        std::fs::write(t.join("undaload.db"), "cambiada por la 2").expect("base");
        for _ in 0..2 {
            let vuelta = preparar(&vieja).expect("sigue").vuelta.expect("vuelta");
            assert_eq!((vuelta.de.as_str(), vuelta.abierta), ("0.2.0", true));
            assert_eq!(base(&t), "de la 1");
        }
        // Lo que se haga después ya no se deshace.
        std::fs::write(t.join("undaload.db"), "sigo con la 1").expect("base");
        contada(&vieja);
        assert_eq!(preparar(&vieja).expect("sigue").vuelta, None);
        assert_eq!(base(&t), "sigo con la 1");
        let _ = std::fs::remove_dir_all(t);
    }

    /// El registro se estropea o se pierde justo cuando la nueva se cae: la de antes volvía sin saberlo, se quedaba
    /// con la base cambiada por la otra y tiraba la buena.
    #[test]
    fn sin_registro_la_que_vuelve_tambien_recupera_sus_datos() {
        for roto in [Some("{a medias"), None] {
            let t = temporal("vuelve-sin-registro");
            std::fs::write(t.join("undaload.db"), "de la 1").expect("base");
            let vieja = sitio(&t, "0.1.0");
            preparar(&vieja).expect("sigue");
            confirmar(&vieja).expect("confirmada");
            preparar(&sitio(&t, "0.2.0")).expect("sigue");
            std::fs::write(t.join("undaload.db"), "cambiada por la 2").expect("base");
            let registro = vieja.carpeta.join("arranque.json");
            match roto {
                Some(roto) => std::fs::write(registro, roto).expect("registro"),
                None => std::fs::remove_file(registro).expect("registro"),
            }
            let vuelta = preparar(&vieja).expect("sigue").vuelta.expect("vuelta");
            assert_eq!((vuelta.de.as_str(), vuelta.abierta), ("0.2.0", true));
            assert_eq!(base(&t), "de la 1", "{roto:?}");
            let _ = std::fs::remove_dir_all(t);
        }
    }

    /// Y si la que se abre es la nueva, ese arranque cuenta: si no, no se volvería nunca.
    #[test]
    fn sin_registro_la_nueva_no_empieza_a_contar_de_cero() {
        let t = temporal("cuenta-sin-registro");
        std::fs::write(t.join("undaload.db"), "de la 1").expect("base");
        let nueva = sitio(&t, "0.2.0");
        preparar(&nueva).expect("sigue");
        std::fs::write(nueva.carpeta.join("arranque.json"), "{a medias").expect("registro");
        preparar(&nueva).expect("sigue");
        let estreno = Registro::leer(&nueva.carpeta).estreno.expect("se estrena");
        assert_eq!((estreno.version.as_str(), estreno.intentos), ("0.2.0", 2));
        let _ = std::fs::remove_dir_all(t);
    }

    #[test]
    fn si_no_se_puede_apuntar_se_sabe_antes_de_cambiar_de_version() {
        let t = temporal("sin-apuntar");
        let s = sitio(&t, "0.1.0");
        assert!(se_puede_apuntar(&s));
        std::fs::remove_file(s.carpeta.join("arranque.json")).expect("registro");
        std::fs::create_dir_all(s.carpeta.join("arranque.json/dentro")).expect("estorbo");
        assert!(!se_puede_apuntar(&s));
        let _ = std::fs::remove_dir_all(t);
    }

    /// Con el disco lleno o sin permiso no se puede seguir con los datos de otra versión ni perder la copia.
    #[test]
    fn si_no_se_pueden_reponer_se_dice_y_se_reintenta() {
        let t = temporal("sin-reponer");
        std::fs::write(t.join("undaload.db"), "de la 1").expect("base");
        let vieja = sitio(&t, "0.1.0");
        preparar(&vieja).expect("sigue");
        confirmar(&vieja).expect("confirmada");
        preparar(&sitio(&t, "0.2.0")).expect("sigue");
        std::fs::write(t.join("undaload.db"), "cambiada por la 2").expect("base");
        // En el sitio de la copia provisional hay una carpeta: no se puede escribir.
        let estorbo = t.join("undaload.db.repuesto");
        std::fs::create_dir_all(estorbo.join("dentro")).expect("carpeta");
        let comienzo = preparar(&vieja).expect("sigue");
        assert!(comienzo.sin_reponer && comienzo.vuelta.is_none());
        assert!(vieja.copia().exists());
        std::fs::remove_dir_all(estorbo).expect("carpeta");
        let comienzo = preparar(&vieja).expect("sigue");
        assert!(!comienzo.sin_reponer && comienzo.vuelta.is_some());
        assert_eq!(base(&t), "de la 1");
        let _ = std::fs::remove_dir_all(t);
    }

    #[test]
    fn cada_situacion_tiene_su_paso() {
        let con = |estreno: Option<(&str, u32, bool)>, confirmada: Option<&str>| Registro {
            confirmada: confirmada.map(str::to_owned),
            estreno: estreno.map(|(v, intentos, cerrado)| Estreno {
                version: v.to_owned(),
                intentos,
                visto: false,
                cerrado,
            }),
            ..Registro::default()
        };
        let casos = [
            (con(None, Some("0.2.0")), Paso::Normal),
            (con(None, Some("0.1.0")), Paso::Estrenar(1)),
            (con(None, None), Paso::Estrenar(1)),
            // Se fue la luz: otra oportunidad, y solo otra.
            (con(Some(("0.2.0", 1, false)), None), Paso::Estrenar(2)),
            (con(Some(("0.2.0", 2, false)), None), Paso::Volver),
            // Cerrarla enseguida no es que falle.
            (con(Some(("0.2.0", 1, true)), None), Paso::Estrenar(1)),
            (con(Some(("0.2.0", 2, true)), None), Paso::Estrenar(2)),
            (
                con(Some(("0.3.0", 1, false)), Some("0.2.0")),
                Paso::HaVuelto("0.3.0".to_owned()),
            ),
            // Otra más nueva encima de una que no llegó a darse por buena.
            (con(Some(("0.1.5", 1, false)), None), Paso::Estrenar(1)),
        ];
        for (registro, paso) in casos {
            assert_eq!(decidir(&registro, "0.2.0"), paso, "{registro:?}");
        }
        let mut entregada = con(None, Some("0.2.0"));
        entregada.entrega = Some(Entrega {
            de: "0.2.0".to_owned(),
            a: "0.3.0".to_owned(),
            via: Via::AlCerrar,
            huella: String::new(),
            quien: 0,
            desde: 0,
            retomada: false,
        });
        assert_eq!(
            decidir(&entregada, "0.2.0"),
            Paso::NoSeInstalo("0.3.0".to_owned())
        );
        assert_eq!(decidir(&entregada, "0.3.0"), Paso::Estrenar(1));
    }

    #[test]
    fn un_registro_de_otra_version_conserva_lo_que_no_se_entiende() {
        let t = temporal("registro");
        std::fs::write(
            t.join("arranque.json"),
            r#"{"confirmada":"0.1.0","del_futuro":{"a":1}}"#,
        )
        .expect("registro");
        Registro::cambiar(&t, |r| r.sin_ventana = true).expect("cambio");
        let r = Registro::leer(&t);
        assert_eq!(r.confirmada.as_deref(), Some("0.1.0"));
        assert!(r.otras.contains_key("del_futuro"));
        std::fs::write(t.join("arranque.json"), "{a medias").expect("registro");
        assert_eq!(Registro::leer(&t), Registro::default());
        let _ = std::fs::remove_dir_all(t);
    }
}
