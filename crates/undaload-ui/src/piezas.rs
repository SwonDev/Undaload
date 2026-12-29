//! Los programas ajenos que lleva la app: qué hace cada uno, cómo está y qué se puede hacer con él. Se mantienen
//! solos; esto es para quien quiera mirarlo, y para que el asistente sepa contarlo y arreglarlo.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use undaload_brain::significado::Significado;
use undaload_engines::componentes::{GestorComponentes, OrigenLista, Pide};
use undaload_engines::piezas::{self, EstadoPieza, Hecho, Pieza};

use crate::errores::Sujeto;
use crate::modelo::Propio;
use crate::runtime::{Entorno, Evento};
use crate::state::{State, Tono};

/// Al abrir la app hay cosas más urgentes.
const AL_ABRIR: Duration = Duration::from_secs(60);
/// Días sin una lista nueva a partir de los cuales se dice.
const SIN_LISTA: u64 = 30;
const UN_DIA: u64 = 24 * 60 * 60;
/// Cada cuánto se mira si algo frena una descarga grande.
const CADA_CUANTO: Duration = Duration::from_secs(30);

/// Lo que se enseña en Ajustes.
#[derive(Clone, Debug, Default)]
pub struct Piezas {
    /// Cómo está cada una. Vacío hasta la primera vez que se mira.
    pub estados: Vec<EstadoPieza>,
    /// Cuándo se miró por última vez si había algo nuevo, en segundos desde 1970.
    pub mirado: u64,
    /// Días que lleva sin llegar la lista, si son demasiados.
    pub sin_lista: Option<u64>,
    /// Se está haciendo algo que ha pedido la persona.
    pub ocupada: bool,
    /// Con cuál, si es con una sola.
    pub con: Option<Pieza>,
}

/// Lo que se puede hacer con una pieza.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Que {
    /// Hacerla trabajar con una muestra.
    Comprobar,
    /// Arreglarla si no va.
    Reparar,
    /// Poner la mejor versión que haya, también una de la que se volvió.
    Actualizar,
    /// Volver a la versión que había antes.
    Volver,
}

/// Para qué sirve cada una, en una frase.
#[must_use]
pub fn para_que(pieza: Pieza) -> &'static str {
    match pieza {
        Pieza::Amule => t!("Busca y descarga por eD2k y Kad"),
        Pieza::Clamav => t!("Busca virus en lo que descargas"),
        Pieza::SieteZip => t!("Abre comprimidos e imágenes de disco"),
        Pieza::Mpv => t!("Reproduce vídeo y música"),
        Pieza::YtDlp => t!("Descarga vídeos de las páginas"),
        Pieza::Deno => t!("Ayuda a descargar vídeos de algunas páginas"),
        Pieza::Ffmpeg => t!("Convierte y une vídeo y sonido"),
        Pieza::GalleryDl => t!("Descarga galerías de imágenes"),
        Pieza::CuaDriver => t!("Deja que Undine maneje otras apps"),
        Pieza::BloodBrowser => t!("Lee webs para Undine"),
        Pieza::Engram => t!("Guarda lo que Undine recuerda de ti"),
        Pieza::Splash => t!("Hace funcionar a Undine"),
        Pieza::I2pd => t!("Entra en I2P para los torrents de esa red"),
        Pieza::Llama => t!("Encuentra las cosas por su significado"),
        Pieza::Scummvm => t!("Abre juegos clásicos"),
        Pieza::Qwen4 => t!("Es el modelo de Undine"),
        Pieza::Dflash2 => t!("Acelera a Undine"),
    }
}

/// De dónde sale la lista firmada; nada si aún no hay claves con las que firmarla.
pub(crate) fn origen() -> Option<OrigenLista> {
    let claves = undaload_actualizar::leer_claves(piezas::CLAVES)?;
    let (repositorio, etiqueta, archivo) = (
        undaload_actualizar::REPOSITORIO,
        piezas::ETIQUETA,
        piezas::ARCHIVO,
    );
    (!claves.is_empty() && !repositorio.is_empty()).then(|| OrigenLista {
        url: format!("https://github.com/{repositorio}/releases/download/{etiqueta}/{archivo}"),
        claves,
    })
}

/// Quien lleva cada pieza. Se puede mover a otro hilo.
#[derive(Clone)]
pub struct Encargados {
    gestor: GestorComponentes,
    modelo: Option<Arc<Propio>>,
    significado: Option<Significado>,
    /// Dónde está `ScummVM`, si lo instaló la app.
    scummvm: Option<PathBuf>,
}

impl Encargados {
    /// Los de esta app; nada si no lleva componentes.
    #[must_use]
    pub fn de(entorno: &Entorno) -> Option<Self> {
        let instaladas = entorno.motores().store().instaladas().unwrap_or_default();
        let scummvm = instaladas
            .into_iter()
            .find(|i| {
                i.equipo.as_deref() == Pieza::Scummvm.equipo()
                    && i.ruta.file_name().is_some_and(|n| n == "ScummVM.app")
            })
            .map(|i| i.ruta);
        let (modelo, significado) = entorno.modelos();
        Some(Self {
            gestor: entorno.componentes()?.clone(),
            modelo,
            significado,
            scummvm,
        })
    }

    /// Cómo está cada pieza.
    #[must_use]
    pub fn estados(&self) -> Vec<EstadoPieza> {
        let mut todas = self.gestor.piezas();
        todas.extend(self.modelo.as_ref().and_then(|m| m.pieza()));
        todas.extend(self.modelo.iter().flat_map(|m| m.piezas_del_modelo()));
        todas.extend(self.significado.as_ref().map(Significado::pieza));
        todas.extend(
            self.scummvm
                .as_ref()
                .map(|app| self.gestor.estado_de_app(Pieza::Scummvm, app)),
        );
        todas
    }

    fn resumen(&self) -> Piezas {
        let estante = self.gestor.estante();
        let dias = estante
            .lista()
            .map(|l| piezas::ahora().saturating_sub(l.fecha) / UN_DIA);
        Piezas {
            estados: self.estados(),
            mirado: estante.mirado(),
            sin_lista: dias.filter(|d| *d > SIN_LISTA),
            ..Piezas::default()
        }
    }

    async fn poner_al_dia(&self, pieza: Pieza, pide: Pide) -> Result<Hecho, String> {
        let en_frase = undaload_engines::fallos::en_frase;
        match pieza {
            Pieza::Splash => match &self.modelo {
                Some(modelo) => modelo.poner_al_dia().await,
                None => Err(sin_instalar(pieza)),
            },
            Pieza::Qwen4 | Pieza::Dflash2 => match &self.modelo {
                // Son muchos gigas: si por el camino pasa a contar los datos o se queda sin batería, se deja para luego.
                Some(modelo) => tokio::select! {
                    hecho = modelo.poner_al_dia_el_modelo(pieza) => hecho,
                    motivo = self.algo_lo_frena(pide) => Ok(Hecho::Espera(motivo)),
                },
                None => Err(sin_instalar(pieza)),
            },
            Pieza::Llama => match &self.significado {
                Some(significado) => significado.poner_al_dia().await,
                None => Err(sin_instalar(pieza)),
            },
            Pieza::Scummvm => match &self.scummvm {
                Some(app) => {
                    let hecho = self.gestor.poner_al_dia_app(pieza, app, pide).await;
                    hecho.map_err(en_frase)
                }
                None => Err(sin_instalar(pieza)),
            },
            _ => {
                let hecho = self.gestor.poner_al_dia(pieza, pide).await;
                hecho.map_err(en_frase)
            }
        }
    }

    async fn algo_lo_frena(&self, pide: Pide) -> String {
        loop {
            tokio::time::sleep(CADA_CUANTO).await;
            let motivo = self.gestor.motivo_de_espera();
            if let Some(motivo) = motivo.filter(|_| pide == Pide::LaApp) {
                return motivo;
            }
        }
    }

    /// Hace algo con una pieza y cuenta cómo ha ido, en una frase.
    ///
    /// # Errors
    /// Con lo que lo ha impedido, dicho para la persona.
    pub async fn hacer(&self, que: Que, pieza: Pieza) -> Result<String, String> {
        let en_frase = undaload_engines::fallos::en_frase;
        let nombre = pieza.nombre();
        match que {
            Que::Actualizar => {
                self.gestor
                    .estante()
                    .perdonar(pieza)
                    .map_err(|e| en_frase(e.into()))?;
                self.poner_al_dia(pieza, Pide::LaPersona)
                    .await
                    .map(|h| match h {
                        Hecho::YaEstaba => tf!("{nombre} ya está al día"),
                        Hecho::Cambiada { a, .. } => tf!("{nombre} ha pasado a la {a}"),
                        Hecho::EnUso(a) => {
                            tf!("{nombre} pasará a la {a} en cuanto se deje de usar")
                        }
                        Hecho::Espera(a_que) => tf!("{nombre} sigue igual: {a_que}"),
                    })
            }
            Que::Volver => {
                let vuelta = match (pieza, &self.modelo, &self.significado, &self.scummvm) {
                    (Pieza::Splash, Some(modelo), ..) => modelo.volver_a_la_anterior().await,
                    (Pieza::Qwen4 | Pieza::Dflash2, Some(modelo), ..) => {
                        modelo.volver_del_modelo(pieza).await
                    }
                    (Pieza::Llama, _, Some(significado), _) => {
                        significado.volver_a_la_anterior().await
                    }
                    (Pieza::Scummvm, .., Some(app)) => {
                        self.gestor.volver_app(pieza, app).await.map_err(en_frase)
                    }
                    (
                        Pieza::Splash
                        | Pieza::Llama
                        | Pieza::Scummvm
                        | Pieza::Qwen4
                        | Pieza::Dflash2,
                        ..,
                    ) => Err(sin_instalar(pieza)),
                    _ => {
                        let vuelta = self.gestor.volver_a_la_anterior(pieza).await;
                        vuelta.map_err(en_frase)
                    }
                };
                vuelta.map(|v| tf!("{nombre} ha vuelto a la {v}"))
            }
            Que::Comprobar | Que::Reparar => {
                let repara = que == Que::Reparar;
                let hecho = match (pieza, &self.modelo, &self.significado, &self.scummvm) {
                    (Pieza::Splash, Some(m), ..) if repara => m.reparar_pieza().await,
                    (Pieza::Qwen4 | Pieza::Dflash2, Some(m), ..) if repara => {
                        m.reparar_el_modelo().await
                    }
                    (Pieza::Splash | Pieza::Qwen4 | Pieza::Dflash2, Some(m), ..) => {
                        m.comprobar_pieza().await
                    }
                    (Pieza::Llama, _, Some(s), _) if repara => s.reparar_pieza().await,
                    (Pieza::Llama, _, Some(s), _) => s.comprobar_pieza().await,
                    (Pieza::Scummvm, .., Some(app)) => self
                        .gestor
                        .comprobar_app(pieza, app)
                        .await
                        .map_err(en_frase),
                    (
                        Pieza::Splash
                        | Pieza::Llama
                        | Pieza::Scummvm
                        | Pieza::Qwen4
                        | Pieza::Dflash2,
                        ..,
                    ) => Err(sin_instalar(pieza)),
                    _ if repara => self.gestor.reparar_pieza(pieza).await.map_err(en_frase),
                    _ => self.gestor.probar(pieza).await.map_err(en_frase),
                };
                hecho.map(|()| tf!("{nombre} funciona"))
            }
        }
    }

    /// Una vuelta. `esperaban` son las que no se pudieron cambiar la vez anterior.
    async fn ronda(&self, esperaban: &mut Vec<Pieza>) {
        let busca = self.gestor.ronda().await;
        let mut esperan = Vec::new();
        let frenada = self.gestor.motivo_de_espera().is_some();
        // El modelo, lo último: puede tardar mucho en bajar.
        for pieza in [
            Pieza::Llama,
            Pieza::Splash,
            Pieza::Scummvm,
            Pieza::Dflash2,
            Pieza::Qwen4,
        ] {
            if !busca && !esperaban.contains(&pieza) {
                continue;
            }
            // Con poca batería o datos limitados, más tarde.
            if frenada {
                esperan.push(pieza);
                continue;
            }
            match self.poner_al_dia(pieza, Pide::LaApp).await {
                Ok(Hecho::EnUso(_) | Hecho::Espera(_)) => esperan.push(pieza),
                // Lo recién cambiado se vuelve a mirar pasada su hora de prueba.
                Ok(Hecho::Cambiada { .. }) => esperan.push(pieza),
                Ok(Hecho::YaEstaba) => {
                    let puesta = self.gestor.estante().puesta(pieza);
                    if puesta.is_some_and(|p| p.estreno) {
                        esperan.push(pieza);
                    }
                }
                Err(e) => undaload_sistema::diario::anotar("piezas", e),
            }
        }
        *esperaban = esperan;
    }
}

fn sin_instalar(pieza: Pieza) -> String {
    tf!("{} no está instalado", pieza.nombre())
}

/// Las mantiene al día mientras la app esté abierta.
pub(crate) fn empezar(s: &State) {
    let Some(encargados) = Encargados::de(&s.entorno) else {
        return;
    };
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let mut esperaban = Vec::new();
        buzon.enviar(Evento::Piezas(encargados.resumen()));
        tokio::time::sleep(AL_ABRIR).await;
        loop {
            encargados.ronda(&mut esperaban).await;
            buzon.enviar(Evento::Piezas(encargados.resumen()));
            encargados.gestor.hasta_la_proxima().await;
        }
    });
}

/// Una se ha caído trabajando. Si se acababa de cambiar, vuelve la de antes.
pub(crate) fn se_ha_caido(s: &State, pieza: Pieza) {
    let Some(encargados) = Encargados::de(&s.entorno) else {
        return;
    };
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        encargados.gestor.se_ha_caido(pieza).await;
        buzon.enviar(Evento::Piezas(encargados.resumen()));
    });
}

/// Quien lo hace, si se puede ahora. Si no se puede, lo dice.
fn a_mano(s: &mut State) -> Option<Encargados> {
    if s.piezas.ocupada {
        return None;
    }
    let encargados = Encargados::de(&s.entorno);
    if encargados.is_none() {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Ahora no se puede: tus datos de Undaload no están abiertos"),
        );
    }
    encargados
}

/// Busca ahora si hay algo nuevo y lo pone.
pub fn buscar(s: &mut State) {
    let Some(encargados) = a_mano(s) else {
        return;
    };
    s.piezas.ocupada = true;
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let mut mal = None;
        if let Err(e) = encargados.gestor.buscar_ahora().await {
            mal = Some(undaload_engines::fallos::en_frase(e));
        } else {
            let tocan = encargados.estados().into_iter().filter(|e| {
                matches!(
                    e.situacion,
                    piezas::Situacion::HayNueva(_) | piezas::Situacion::Esperando(_)
                )
            });
            for pieza in tocan.map(|e| e.pieza).collect::<Vec<_>>() {
                if let Err(e) = encargados.poner_al_dia(pieza, Pide::LaPersona).await {
                    undaload_sistema::diario::anotar("piezas", e);
                }
            }
        }
        buzon.enviar(Evento::Piezas(encargados.resumen()));
        buzon.enviar(Evento::PiezaHecha(mal.map(Err)));
    });
}

/// Hace lo que pide la persona con una de ellas.
pub fn pedir(s: &mut State, que: Que, pieza: Pieza) {
    let Some(encargados) = a_mano(s) else {
        return;
    };
    s.piezas.ocupada = true;
    s.piezas.con = Some(pieza);
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let hecho = encargados.hacer(que, pieza).await;
        buzon.enviar(Evento::Piezas(encargados.resumen()));
        buzon.enviar(Evento::PiezaHecha(Some(hecho)));
    });
}

/// Cómo están ahora. También llega de lo que la app hace sola, y eso no acaba lo que pidió la persona.
pub(crate) fn miradas(s: &mut State, ahora: Piezas) {
    s.piezas = Piezas {
        ocupada: s.piezas.ocupada,
        con: s.piezas.con,
        ..ahora
    };
}

/// Ha acabado lo que se pidió, y cómo ha ido si hay algo que decir.
pub(crate) fn hecha(s: &mut State, como: Option<Result<String, String>>) {
    s.piezas.ocupada = false;
    s.piezas.con = None;
    match como {
        Some(Ok(dicho)) => s.avisar(Tono::Bien, crate::idioma::dicho(dicho)),
        Some(Err(motivo)) => s.avisar(
            Tono::Mal(Sujeto::llamado(t!("Undaload"))),
            crate::idioma::dicho(motivo),
        ),
        None => {}
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Sin claves no se pregunta a nadie; con ellas, la dirección es la de nuestras publicaciones.
    #[test]
    fn sin_claves_no_hay_lista_que_bajar() {
        let claves = undaload_actualizar::leer_claves(piezas::CLAVES).expect("se entienden");
        match origen() {
            None => assert!(claves.is_empty()),
            Some(o) => {
                assert_eq!(o.claves, claves);
                assert!(o.url.starts_with("https://github.com/"), "{}", o.url);
                assert!(o.url.ends_with("/releases/download/piezas/piezas.txt"));
            }
        }
    }

    /// Pulsar un botón nunca se queda sin respuesta.
    #[test]
    fn sin_datos_dice_que_no_se_puede() {
        let botones: [fn(&mut State); 2] = [buscar, |s| pedir(s, Que::Reparar, Pieza::Mpv)];
        for pulsar in botones {
            let mut s = State::default();
            pulsar(&mut s);
            assert!(s.aviso.as_ref().is_some_and(|a| a.tono.malo()));
            assert!(!s.piezas.ocupada && s.piezas.con.is_none());
        }
    }

    /// La vuelta que da la app sola puede acabar mientras se repara una.
    #[test]
    fn lo_pedido_no_acaba_hasta_que_acaba() {
        let mut s = State::default();
        s.piezas.ocupada = true;
        s.piezas.con = Some(Pieza::Mpv);
        let vuelta = Piezas {
            mirado: 7,
            ..Piezas::default()
        };
        miradas(&mut s, vuelta);
        assert!(s.piezas.ocupada && s.piezas.con == Some(Pieza::Mpv) && s.piezas.mirado == 7);
        hecha(&mut s, None);
        assert!(!s.piezas.ocupada && s.piezas.con.is_none() && s.aviso.is_none());
    }

    #[test]
    fn de_cada_una_se_sabe_para_que_sirve() {
        let dichos: std::collections::BTreeSet<_> =
            Pieza::TODAS.into_iter().map(para_que).collect();
        assert_eq!(dichos.len(), Pieza::TODAS.len());
    }
}
