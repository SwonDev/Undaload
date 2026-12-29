//! La cuenta de la persona en una web de vídeos: entrar en ella en una ventana aparte, guardar la sesión en
//! el Llavero y borrarla.
//!
//! La sesión va de la ventana al Llavero y al motor de vídeos, que solo la usa con los vídeos de esa web que
//! la piden. En los ajustes queda únicamente de qué webs hay una.

use std::process::Stdio;
use std::sync::Arc;

use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::sync::oneshot;
use undaload_cuenta::{Pedido, Respuesta, Sesion};
use undaload_engines::engine::EngineKind;
use undaload_engines::video::{Videos, pide_cuenta};

use crate::cuentas::CALLADAS;
use crate::descarga::{self, Situacion};
use crate::errores::Sujeto;
use crate::quitadas::{self, Suya};
use crate::runtime::{Evento, LLAVERO, Orden, preferir};
use crate::state::{Dialogo, Fila, State, Tono};

/// Lo más que se lee de la ventana.
const MAX_RESPUESTA: u64 = 4 * 1024 * 1024;

/// Con qué nombre está en el Llavero.
pub(crate) fn en_el_llavero(sitio: &str) -> String {
    format!("cuenta-web:{sitio}")
}

/// Una ventana abierta. Al soltarla se cierra.
#[derive(Clone, Debug)]
pub struct Ventana(#[expect(dead_code, reason = "al soltarlo se avisa")] Arc<oneshot::Sender<()>>);

impl Ventana {
    /// Una abierta y quien se entera de que hay que cerrarla.
    pub(crate) fn nueva() -> (Self, oneshot::Receiver<()>) {
        let (dejar, dejada) = oneshot::channel();
        (Self(Arc::new(dejar)), dejada)
    }
}

/// De qué web es esa dirección, para decirlo.
#[must_use]
pub fn web_de(url: &str) -> Option<String> {
    let servidor =
        undaload_cuenta::servidor_de(url).filter(|_| undaload_cuenta::va_cifrada(url))?;
    let corto = servidor
        .strip_prefix("www.")
        .or_else(|| servidor.strip_prefix("m."));
    Some(corto.unwrap_or(&servidor).to_owned())
}

/// ¿Entra la persona en esa web con su cuenta de Google? Google no suele dejar desde otras apps.
#[must_use]
pub fn es_de_google(web: &str) -> bool {
    ["youtube.com", "google.com"]
        .iter()
        .any(|g| web == *g || web.ends_with(&format!(".{g}")))
}

/// Se ha parado porque su web pide una cuenta.
#[must_use]
pub fn la_pide(s: &State, f: &Fila) -> bool {
    f.motor == EngineKind::Video
        && matches!(descarga::situacion(s, f), Situacion::Parada(motivo) if pide_cuenta(&motivo))
}

fn videos(s: &State) -> Option<Videos> {
    s.entorno.motores().videos()
}

/// Por qué no se puede entrar ahora en ninguna web, si es que no se puede.
fn contra(s: &State) -> Option<&'static str> {
    if s.preferencias.privada {
        Some(*CALLADAS)
    } else if s.preferencias.sale_por_algo() {
        Some(t!(
            "Con una VPN o un proxy elegidos en Ajustes no se puede entrar: esa ventana iría por fuera"
        ))
    } else {
        None
    }
}

/// Se ha elegido una VPN o la búsqueda privada: la ventana que hubiera se cierra, que va por fuera.
pub(crate) fn al_cambiar_de_red(s: &mut State) {
    let Some(no) = contra(s) else { return };
    if let Some(Dialogo::CuentaWeb { ventana, fallo, .. }) = &mut s.dialogo
        && ventana.take().is_some()
    {
        *fallo = Some(no.to_owned());
    }
}

/// Explica qué va a pasar antes de abrir ninguna ventana.
fn explicar(s: &mut State, url: String) -> Option<Dialogo> {
    if let Some(no) = contra(s) {
        s.avisar(Tono::Mal(Sujeto::llamado(&url)), no);
        return None;
    }
    let Some(web) = web_de(&url) else {
        s.avisar(
            Tono::Mal(Sujeto::llamado(&url)),
            t!("Esa página no va cifrada: ahí no se usa tu cuenta"),
        );
        return None;
    };
    Some(Dialogo::CuentaWeb {
        url,
        web,
        ventana: None,
        fallo: None,
    })
}

/// Desde el cuadro de añadir, que vuelve al acabar y mira otra vez la página.
pub fn desde_anadir(s: &mut State) {
    let Some(url) = s.pagina.as_ref().map(|p| p.url.clone()) else {
        return;
    };
    let Some(cuadro) = explicar(s, url) else {
        return;
    };
    if let Some(anadir) = s.dialogo.take() {
        s.cuadros_detras.push_front(anadir);
    }
    s.poner(cuadro);
}

/// Desde una descarga parada, que sigue sola al acabar.
pub fn desde_descarga(s: &mut State, id: &str) {
    let Some(url) = videos(s).and_then(|v| v.pagina(id)) else {
        return;
    };
    if let Some(cuadro) = explicar(s, url) {
        s.abrir(cuadro);
    }
}

/// Abre la ventana con la web.
pub fn entrar(s: &mut State) {
    let no = contra(s);
    let Some(Dialogo::CuentaWeb {
        url,
        ventana,
        fallo,
        ..
    }) = &mut s.dialogo
    else {
        return;
    };
    if ventana.is_some() {
        return;
    }
    if let Some(no) = no {
        *fallo = Some(no.to_owned());
        return;
    }
    let (nueva, dejada) = Ventana::nueva();
    *ventana = Some(nueva);
    *fallo = None;
    let (url, buzon) = (url.clone(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        tokio::select! {
            fin = preguntar(&url) => buzon.enviar(Evento::CuentaWeb(url, fin)),
            // Se cerró el cuadro: al soltarla, la ventana se va con él.
            _ = dejada => {}
        }
    });
}

/// Lo que deja la ventana al cerrarse: nada si la persona no ha terminado.
async fn preguntar(url: &str) -> Result<Option<Sesion>, String> {
    let no_abre = || t!("No se pudo abrir la ventana").to_owned();
    let mut ventana = undaload_cuenta::orden()
        .map(tokio::process::Command::from)
        .and_then(|mut orden| {
            orden
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .spawn()
        })
        .map_err(|_| no_abre())?;
    let (mut entrada, salida) = ventana
        .stdin
        .take()
        .zip(ventana.stdout.take())
        .ok_or_else(no_abre)?;
    let pedido = Pedido {
        url: url.to_owned(),
        a_ciegas: false,
    };
    let mut linea = serde_json::to_string(&pedido).map_err(|_| no_abre())?;
    linea.push('\n');
    entrada
        .write_all(linea.as_bytes())
        .await
        .map_err(|_| no_abre())?;
    let mut dicho = String::new();
    // `entrada` sigue abierta hasta el final: si se cierra, la ventana se va.
    let leido = BufReader::new(salida.take(MAX_RESPUESTA))
        .read_line(&mut dicho)
        .await;
    drop(entrada);
    match leido.ok().and_then(|_| serde_json::from_str(&dicho).ok()) {
        Some(Respuesta::Dentro(sesion)) => Ok(Some(sesion)),
        Some(Respuesta::Dejado) => Ok(None),
        Some(Respuesta::SinSesion) => Err(t!(
            "Esa página no ha dejado ninguna sesión: parece que no llegaste a entrar"
        )
        .to_owned()),
        None => Err(t!("La ventana se ha cerrado de golpe").to_owned()),
    }
}

/// La ventana se ha cerrado.
pub(crate) fn recibir(s: &mut State, url: &str, fin: Result<Option<Sesion>, String>) {
    let Some(Dialogo::CuentaWeb {
        url: suya,
        ventana,
        fallo,
        ..
    }) = &mut s.dialogo
    else {
        return;
    };
    if suya != url || ventana.take().is_none() {
        return;
    }
    let sesion = match fin {
        Ok(Some(sesion)) => sesion,
        Ok(None) => return,
        Err(motivo) => {
            *fallo = Some(motivo);
            return;
        }
    };
    s.dialogo = None;
    let sitio = sesion.sitio.clone();
    if let Some(videos) = videos(s) {
        videos.poner_cuenta(sesion.clone());
    }
    quitadas::soltar(s, &en_el_llavero(&sitio));
    guardar(s, sesion);
    preferir(s, |p| {
        p.cuentas_web.insert(sitio.clone());
    });
    s.avisar_de(
        Tono::Bien,
        t!("Cuenta guardada. Se prueba otra vez con ella"),
        &sitio,
    );
    seguir_con_ella(s);
}

/// Ha dejado de haber búsqueda privada: lo que se paró por ella puede seguir.
pub(crate) fn al_dejar_de_callar(s: &mut State) {
    seguir_con_ella(s);
}

/// Sigue con lo que se paró porque su web pedía una cuenta que ya hay.
fn seguir_con_ella(s: &mut State) {
    let Some(videos) = videos(s) else { return };
    let ids: Vec<String> = s
        .filas()
        .iter()
        .filter(|f| la_pide(s, f))
        .filter(|f| {
            videos
                .pagina(&f.id)
                .is_some_and(|u| videos.hay_cuenta_para(&u))
        })
        .map(|f| f.id.clone())
        .collect();
    for id in ids {
        s.motivos.remove(&id);
        crate::runtime::seguir_en_silencio(s, Orden::Seguir, &id);
    }
}

/// La deja en el Llavero, que puede preguntar algo a la persona: nunca en el hilo de la interfaz.
pub(crate) fn guardar(s: &State, sesion: Sesion) {
    let (buzon, llavero, videos) = (s.entorno.buzon(), s.entorno.llavero(), videos(s));
    let suya = Sujeto::llamado(&sesion.sitio);
    s.entorno.lanzar(async move {
        let guardada = tokio::task::spawn_blocking(move || {
            let cuenta = en_el_llavero(&sesion.sitio);
            let texto = serde_json::to_vec(&sesion).unwrap_or_default();
            let hecho = llavero.write_account(LLAVERO, &cuenta, &texto);
            // Si se ha quitado mientras tanto, que no vuelva.
            if videos.is_some_and(|v| !v.tiene_cuenta(&sesion.sitio)) {
                let _ = llavero.delete_account(LLAVERO, &cuenta);
            }
            hecho
        })
        .await;
        if !matches!(guardada, Ok(Ok(()))) {
            buzon.enviar(Evento::NoSePudo(suya, t!("No se pudo guardar tu cuenta en el Llavero: al cerrar Undaload habrá que entrar otra vez")
                    .to_owned()));
        }
    });
}

/// La web ha renovado la sesión al usarla.
pub(crate) fn renovada(s: &State, sesion: Sesion) {
    if s.preferencias.cuentas_web.contains(&sesion.sitio) {
        guardar(s, sesion);
    }
}

/// Deja de usarla ya. La sesión se borra de este Mac cuando ya no se puede devolver.
pub fn quitar(s: &mut State, sitio: &str) {
    let suya = Suya::Web {
        sitio: sitio.to_owned(),
        sesion: videos(s).and_then(|v| v.quitar_cuenta(sitio)),
    };
    let texto = tf!(
        "Cuenta quitada. La sesión se borra al irse este aviso; en {sitio} puedes cerrarla del todo"
    );
    quitadas::poner(s, suya, texto, String::new(), |p| {
        p.cuentas_web.remove(sitio);
    });
}

/// Se ha deshecho el quitarla. Sin la sesión, se está leyendo del Llavero.
pub(crate) fn repuesta(s: &mut State, sesion: Option<Sesion>) {
    let Some((sesion, videos)) = sesion.zip(videos(s)) else {
        return;
    };
    videos.poner_cuenta(sesion.clone());
    // Si se quitó cuando aún se estaba guardando, puede no estar.
    guardar(s, sesion);
    seguir_con_ella(s);
}

/// Pone en el motor la que el Llavero guarda de `sitio`.
pub(crate) fn poner_leida(videos: &Videos, sitio: &str, guardada: &str) {
    if let Some(sesion) = serde_json::from_str::<Sesion>(guardada)
        .ok()
        .filter(|s| s.sitio == sitio)
    {
        videos.poner_cuenta(sesion);
    }
}

#[cfg(test)]
mod tests;
