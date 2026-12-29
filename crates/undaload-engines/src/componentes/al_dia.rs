//! Las piezas pasan solas a la versión nueva: se baja aparte, se comprueba quién la firma, se prueba, y solo
//! entonces ocupa el sitio de la que hay, que se guarda. Si en la primera hora deja de ir, vuelve la de antes.
//!
//! Qué versión toca lo dicen la app y la lista firmada ([`undaload_piezas::Estante`]). A yt-dlp se le mira además
//! la publicación de su autor, porque las webs cambian de un día para otro.

use undaload_piezas::{
    Aviso, Entrega, EstadoPieza, Estante, Hecho, Parte, Pieza, Situacion, ahora, en_uso,
};

use super::*;

/// Cada cuánto se mira si ya se puede cambiar lo que está listo y cómo va lo recién cambiado.
pub const RONDA: Duration = Duration::from_secs(10 * 60);
/// Cada cuánto se busca si hay algo nuevo, en segundos.
const UN_DIA: u64 = 24 * 60 * 60;
/// Lo que está a prueba una pieza recién cambiada, en segundos.
const ESTRENO: u64 = 60 * 60;
/// Lo que se guarda la de antes, en segundos: después solo ocupa.
pub(super) const A_PRUEBA: u64 = UN_DIA;
/// Días que se espera a una versión que no arregla un fallo de seguridad: da tiempo a que se sepa si a su autor le
/// han robado la cuenta.
const REPOSO: i64 = 3;
/// Cuántas veces lo que ocupa el paquete hace falta para ponerla: bajada, desplegada y con la de antes al lado.
pub(super) const HOLGURA: u64 = 6;
/// Y lo que se le deja libre al Mac.
pub(super) const RESERVA: u64 = 1024 * 1024 * 1024;

/// De dónde sale la lista y con qué claves se firma.
#[derive(Clone, Debug)]
pub struct OrigenLista {
    /// Dirección de la lista.
    pub url: String,
    /// Claves públicas que valen.
    pub claves: Vec<[u8; 32]>,
}

/// Quién pide el cambio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pide {
    /// La app por su cuenta: espera a la batería y a una red sin límite.
    LaApp,
    /// La persona, ahora.
    LaPersona,
}

/// Lo que se sabe de los cambios en marcha. No hace falta recordarlo al cerrar.
#[derive(Default)]
pub(super) struct Cuidado {
    /// Un cambio cada vez.
    pub(super) turno: tokio::sync::Mutex<()>,
    /// Alguien tiene prisa por que se mire.
    timbre: tokio::sync::Notify,
    pub(super) en_curso: Mutex<HashSet<Pieza>>,
    /// Lo que está listo y espera, y a qué.
    esperan: Mutex<HashMap<Pieza, String>>,
    /// Si no se ha podido buscar, cuántas veces seguidas y cuándo se puede volver.
    aplazada: Mutex<Option<(u32, Instant)>>,
}

/// Mientras viva, la pieza sale como «preparando».
pub(super) struct EnCurso<'a>(&'a Cuidado, Pieza);

impl<'a> EnCurso<'a> {
    pub(super) fn nueva(cuidado: &'a Cuidado, pieza: Pieza) -> Self {
        let mut en_curso = cuidado
            .en_curso
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        en_curso.insert(pieza);
        Self(cuidado, pieza)
    }
}

impl Drop for EnCurso<'_> {
    fn drop(&mut self) {
        self.0
            .en_curso
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.1);
    }
}

/// Una entrega con lo que hay que bajar.
fn entrega(version: &str, partes: impl IntoIterator<Item = ArtefactoOficial>) -> Entrega {
    Entrega {
        version: version.to_owned(),
        procesador: None,
        macos: None,
        partes: partes
            .into_iter()
            .map(|a| Parte {
                url: a.url,
                bytes: a.bytes,
                sha256: a.sha256,
            })
            .collect(),
    }
}

/// El nombre con el que se guarda un paquete de la lista. Los que no se reconocen llevan `.zip`, que es lo que se
/// limpia si se queda a medias; quien los abre mira lo que son.
fn nombre_de(url: &str) -> String {
    let nombre = url.rsplit('/').next().unwrap_or(url).replace("%2B", "+");
    if [".zip", ".pkg"].iter().any(|f| nombre.ends_with(f)) {
        nombre
    } else {
        format!("{nombre}.zip")
    }
}

/// Días desde 1970 de una versión que es una fecha, como las de yt-dlp.
fn dia_de(version: &str) -> Option<i64> {
    let n = undaload_piezas::numeros(version)?;
    let &[año, mes, dia, ..] = n.as_slice() else {
        return None;
    };
    ((1..=12).contains(&mes) && (1..=31).contains(&dia))
        .then(|| undaload_sistema::calendario::dias(i64::from(año), mes, dia))
}

impl GestorComponentes {
    /// Las piezas que lleva este gestor. Los motores los lleva el asistente, y `ScummVM` es una app más.
    pub const PIEZAS: [Pieza; 12] = [
        Pieza::Amule,
        Pieza::Clamav,
        Pieza::SieteZip,
        Pieza::Mpv,
        Pieza::YtDlp,
        Pieza::Deno,
        Pieza::Ffmpeg,
        Pieza::GalleryDl,
        Pieza::CuaDriver,
        Pieza::BloodBrowser,
        Pieza::Engram,
        Pieza::I2pd,
    ];

    /// De dónde se baja la lista firmada. Sin esto las piezas solo cambian con la app.
    #[must_use]
    pub fn con_lista(mut self, origen: Option<OrigenLista>) -> Self {
        self.lista = origen.filter(|o| !o.claves.is_empty()).map(Arc::new);
        self
    }

    /// El registro de versiones, para quien lleva las demás piezas.
    #[must_use]
    pub fn estante(&self) -> &Estante {
        &self.estante
    }

    /// Apunta si la red de ahora es de datos limitados o cara, que lo dice macOS.
    pub fn red_limitada(&self, limitada: bool) {
        self.red_medida
            .store(limitada, std::sync::atomic::Ordering::Release);
    }

    pub(super) const fn componentes_de(pieza: Pieza) -> &'static [Componente] {
        match pieza {
            Pieza::Amule => &[Componente::Amule],
            Pieza::Clamav => &[Componente::Antivirus],
            Pieza::Mpv => &[Componente::Reproductor],
            Pieza::YtDlp => &[Componente::Extractor],
            Pieza::Deno => &[Componente::Javascript],
            Pieza::Ffmpeg => &[Componente::Conversor, Componente::Medidor],
            Pieza::GalleryDl => &[Componente::Galerias],
            Pieza::CuaDriver => &[Componente::Manos],
            Pieza::BloodBrowser => &[Componente::Ojos],
            Pieza::Engram => &[Componente::Apuntes],
            Pieza::I2pd => &[Componente::I2p],
            Pieza::SieteZip
            | Pieza::Splash
            | Pieza::Llama
            | Pieza::Scummvm
            | Pieza::Qwen4
            | Pieza::Dflash2 => &[],
        }
    }

    pub(super) const fn pieza_de(componente: Componente) -> Option<Pieza> {
        match componente {
            Componente::Amule => Some(Pieza::Amule),
            Componente::Antivirus => Some(Pieza::Clamav),
            Componente::Reproductor => Some(Pieza::Mpv),
            Componente::Extractor => Some(Pieza::YtDlp),
            Componente::Javascript => Some(Pieza::Deno),
            Componente::Conversor | Componente::Medidor => Some(Pieza::Ffmpeg),
            Componente::Galerias => Some(Pieza::GalleryDl),
            Componente::Manos => Some(Pieza::CuaDriver),
            Componente::Ojos => Some(Pieza::BloodBrowser),
            Componente::Apuntes => Some(Pieza::Engram),
            Componente::I2p => Some(Pieza::I2pd),
            Componente::Firmas => None,
        }
    }

    /// La carpeta que se cambia entera. De yt-dlp y de cua-driver hay una por versión.
    pub(super) fn sitio(&self, pieza: Pieza) -> PathBuf {
        match pieza {
            // Lo demás de su carpeta es de la persona: quién es en la red y lo que comparte.
            Pieza::Amule => self.carpeta_amule().join("aMule.app"),
            Pieza::Clamav => self.carpeta_antivirus(),
            Pieza::SieteZip => self.carpeta_7zz(),
            Pieza::Mpv => self.carpeta_reproductor(),
            Pieza::YtDlp => self.carpeta_extractor(),
            Pieza::Deno => self.carpeta_javascript(),
            Pieza::Ffmpeg => self.carpeta_conversor(),
            Pieza::GalleryDl => self.carpeta_galerias().join(galerias::ARMADA),
            Pieza::CuaDriver => self.carpeta_manos(),
            Pieza::BloodBrowser => self.carpeta_ojos(),
            Pieza::Engram => self.carpeta_apuntes(),
            Pieza::I2pd => self.carpeta_i2pd(),
            Pieza::Splash | Pieza::Llama | Pieza::Scummvm | Pieza::Qwen4 | Pieza::Dflash2 => {
                self.carpeta().join(pieza.id())
            }
        }
    }

    pub(super) const fn guarda_cada_version(pieza: Pieza) -> bool {
        matches!(pieza, Pieza::YtDlp | Pieza::CuaDriver)
    }

    /// La que trae escrita la app para este Mac.
    fn de_fabrica(&self, pieza: Pieza) -> Option<Entrega> {
        let mac = self.sistema_actual();
        Some(match pieza {
            Pieza::Amule => entrega(amuled::VERSION_DE_FABRICA, [artefacto_amule_oficial()]),
            Pieza::Clamav => entrega(CLAMAV_VERSION, [seleccionar_clamav(mac).ok()?]),
            Pieza::SieteZip => entrega(SIETE_ZIP_VERSION, [seleccionar_7zz(mac)]),
            Pieza::Mpv => {
                let mpv = seleccionar_mpv(mac).ok()?;
                let version = muestras::version_en(&mpv.nombre.replace('-', " "))?;
                entrega(&version, [mpv])
            }
            Pieza::YtDlp => entrega(YTDLP_VERSION, [artefacto_ytdlp_oficial()]),
            Pieza::Deno => entrega(DENO_VERSION, [seleccionar_deno(mac)]),
            Pieza::Ffmpeg => entrega(
                FFMPEG_VERSION,
                [seleccionar_ffmpeg(mac), seleccionar_ffprobe(mac)],
            ),
            Pieza::GalleryDl => entrega(galerias::VERSION, galerias::piezas_para(mac)),
            Pieza::CuaDriver => entrega(manos::VERSION, [manos::oficial(mac.arquitectura)]),
            Pieza::BloodBrowser => entrega(ojos::VERSION, [ojos::seleccionar(mac).ok()?]),
            Pieza::Engram => entrega(apuntes::VERSION, [apuntes::oficial(mac.arquitectura)]),
            Pieza::I2pd => entrega(i2pd::VERSION, [i2pd::oficial(mac.arquitectura)]),
            Pieza::Splash | Pieza::Llama | Pieza::Scummvm | Pieza::Qwen4 | Pieza::Dflash2 => {
                return None;
            }
        })
    }

    /// Lo que trae escrito la app de una pieza para todos los Mac en los que funciona: de ahí parte la primera lista.
    #[must_use]
    pub fn entregas_de_fabrica(pieza: Pieza) -> Vec<Entrega> {
        let mut todas: Vec<Entrega> = Vec::new();
        for (procesador, arquitectura) in [
            ("arm64", Arquitectura::Arm64),
            ("x86_64", Arquitectura::X86_64),
        ] {
            // De la más nueva a la más antigua: cada una vale desde el macOS en el que se deja de elegir otra.
            for macos in ["27.2", "26", "15", "14.8", "14", "13"] {
                let Some(version) = VersionMac::parsear(macos) else {
                    continue;
                };
                let gestor =
                    Self::nuevo("/no/existe").con_sistema(SistemaMac::nuevo(version, arquitectura));
                let Some(suya) = gestor.de_fabrica(pieza) else {
                    continue;
                };
                match todas.last_mut() {
                    Some(ultima)
                        if ultima.partes == suya.partes
                            && ultima.procesador.as_deref() == Some(procesador) =>
                    {
                        ultima.macos = Some(macos.to_owned());
                    }
                    _ => todas.push(Entrega {
                        procesador: Some(procesador.to_owned()),
                        macos: Some(macos.to_owned()),
                        ..suya
                    }),
                }
            }
        }
        todas
    }

    /// Baja una versión, la comprueba y la hace trabajar, sin ponerla. Dice dónde está su programa.
    ///
    /// # Errors
    /// Si no se puede bajar, no es de quien tiene que ser o no pasa la prueba.
    pub async fn ensayar(&self, pieza: Pieza, entrega: &Entrega) -> Result<PathBuf> {
        if pieza == Pieza::Scummvm {
            return self.ensayar_app(entrega).await;
        }
        let taller = self.armar(pieza, entrega).await?;
        taller.programa(pieza)
    }

    /// La que se instala si falta: la mejor que valga aquí.
    pub(super) fn elegida(&self, pieza: Pieza) -> Option<Entrega> {
        if let Some(fija) = self.fijas.get(&pieza) {
            return Some(fija.clone());
        }
        let fabrica = self.de_fabrica(pieza);
        self.estante
            .mejor(pieza, self.sistema_actual(), fabrica.clone())
            // Si ninguna vale, es mejor la de la app que quedarse sin ella.
            .or(fabrica)
    }

    /// Lo que hay que bajar de la elegida, con los nombres y la licencia de la que trae la app.
    pub(super) fn partes_de(
        &self,
        pieza: Pieza,
        de_la_app: Vec<ArtefactoOficial>,
    ) -> Vec<ArtefactoOficial> {
        let Some(elegida) = self.elegida(pieza) else {
            return de_la_app;
        };
        let licencia = |i: usize| {
            de_la_app
                .get(i)
                .or(de_la_app.last())
                .map(|a| (a.licencia.clone(), a.verificar_firma_pkg))
                .unwrap_or_default()
        };
        elegida
            .partes
            .into_iter()
            .map(|parte| self.en_el_espejo(parte))
            .enumerate()
            .map(|(i, parte)| {
                if let Some(misma) = de_la_app.iter().find(|a| a.url == parte.url) {
                    return ArtefactoOficial {
                        sha256: parte.sha256,
                        bytes: parte.bytes,
                        ..misma.clone()
                    };
                }
                let (licencia, verificar_firma_pkg) = licencia(i);
                ArtefactoOficial {
                    nombre: nombre_de(&parte.url),
                    url: parte.url,
                    bytes: parte.bytes,
                    sha256: parte.sha256,
                    licencia,
                    verificar_firma_pkg,
                }
            })
            .collect()
    }

    #[cfg(not(test))]
    fn en_el_espejo(&self, parte: Parte) -> Parte {
        parte
    }

    /// En las pruebas, un servidor de este Mac hace de la web de su autor.
    #[cfg(test)]
    fn en_el_espejo(&self, parte: Parte) -> Parte {
        let Some(espejo) = &self.espejo else {
            return parte;
        };
        Parte {
            url: parte.url.replacen("https://github.com", espejo, 1),
            ..parte
        }
    }

    /// ¿La ha instalado la app?
    fn instalada(&self, pieza: Pieza) -> bool {
        match pieza {
            Pieza::SieteZip => self.tiene_su_7zz(),
            _ => Self::componentes_de(pieza)
                .first()
                .and_then(|c| self.detectar(*c))
                .is_some_and(|i| !i.del_sistema),
        }
    }

    // --- lo que se cuenta ---

    /// Cómo está cada pieza de las que lleva.
    #[must_use]
    pub fn piezas(&self) -> Vec<EstadoPieza> {
        Self::PIEZAS.map(|p| self.estado_de(p)).into()
    }

    fn estado_de(&self, pieza: Pieza) -> EstadoPieza {
        let instalada = self.instalada(pieza);
        let puesta = self.estante.puesta(pieza).filter(|_| instalada);
        EstadoPieza {
            pieza,
            version: puesta
                .map(|p| p.version)
                .filter(|v| !v.is_empty())
                .or_else(|| {
                    let primero = Self::componentes_de(pieza).first()?;
                    self.detectar(*primero)?.version
                }),
            anterior: self.anterior(pieza).filter(|_| instalada),
            apartada: self.estante.apartada(pieza).filter(|_| instalada),
            situacion: self.situacion(pieza, instalada),
        }
    }

    fn situacion(&self, pieza: Pieza, instalada: bool) -> Situacion {
        let cuidado = &self.cuidado;
        let en_curso = cuidado
            .en_curso
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if en_curso.contains(&pieza) {
            return Situacion::Preparando;
        }
        drop(en_curso);
        for componente in Self::componentes_de(pieza) {
            match self.estado(*componente) {
                EstadoComponente::Fallo { motivo, .. } => return Situacion::Averiada(motivo),
                EstadoComponente::NoCompatible { motivo } => {
                    return Situacion::NoCompatible(motivo);
                }
                EstadoComponente::Preparando { .. } => return Situacion::Preparando,
                _ if self.se_ha_estropeado(*componente) => {
                    return Situacion::Averiada(
                        t!("sus archivos han cambiado o ya no están").into(),
                    );
                }
                _ => {}
            }
        }
        if !instalada {
            return Situacion::SinInstalar;
        }
        let esperan = cuidado
            .esperan
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(a_que) = esperan.get(&pieza) {
            return Situacion::Esperando(a_que.clone());
        }
        drop(esperan);
        match self.pendiente(pieza) {
            Some((nueva, _)) => Situacion::HayNueva(nueva.version),
            None => Situacion::AlDia,
        }
    }

    pub(super) fn pendiente(&self, pieza: Pieza) -> Option<(Entrega, Aviso)> {
        self.estante
            .pendiente(pieza, self.sistema_actual(), self.de_fabrica(pieza))
    }

    /// La versión a la que se puede volver.
    fn anterior(&self, pieza: Pieza) -> Option<String> {
        let sitio = self.sitio(pieza);
        let anterior = self.estante.puesta(pieza)?.anterior?;
        let esta = if Self::guarda_cada_version(pieza) {
            sitio.join(&anterior)
        } else {
            self.estante.sitio_anterior(&sitio)
        };
        esta.is_dir().then_some(anterior)
    }

    // --- el trabajo ---

    /// Lo que frena una descarga que no corre prisa, si algo la frena.
    #[must_use]
    pub fn motivo_de_espera(&self) -> Option<String> {
        let c = (self.entorno)();
        let red_medida = c.red_medida || self.red_medida.load(std::sync::atomic::Ordering::Acquire);
        match (c.bateria_baja, red_medida) {
            (true, true) => Some(t!("esperando cargador y red sin límite de datos").to_owned()),
            (true, false) => {
                Some(t!("esperando a que el Mac tenga más batería o cargador").to_owned())
            }
            (false, true) => Some(t!("esperando a una red sin uso medido").to_owned()),
            (false, false) => None,
        }
    }

    /// Apunta qué versión hay, si aún no se sabía o si alguien la ha quitado.
    async fn reconocer(&self, pieza: Pieza) {
        let sabida = self
            .estante
            .puesta(pieza)
            .is_some_and(|p| !p.version.is_empty());
        let hecho = if !self.instalada(pieza) {
            return;
        } else if Self::guarda_cada_version(pieza) || !sabida {
            let Some(version) = self.preguntar_version(pieza).await else {
                return;
            };
            if self
                .estante
                .puesta(pieza)
                .is_some_and(|p| p.version == version)
            {
                return;
            }
            self.estante.apuntar(pieza, &version, "")
        } else {
            return;
        };
        if let Err(e) = hecho {
            anotar(&e);
        }
    }

    /// Pone una pieza al día si hay otra mejor.
    ///
    /// # Errors
    /// Si no se puede bajar, no es de quien tiene que ser, no pasa la prueba o el disco no deja. Sigue la de antes.
    pub async fn poner_al_dia(&self, pieza: Pieza, pide: Pide) -> Result<Hecho> {
        let _turno = self.cuidado.turno.lock().await;
        self.reconocer(pieza).await;
        let Some((nueva, _)) = self.pendiente(pieza) else {
            self.ya_no_espera(pieza);
            return Ok(Hecho::YaEstaba);
        };
        if pide == Pide::LaApp
            && let Some(por_que) = self.motivo_de_espera()
        {
            self.espera(pieza, &por_que);
            return Ok(Hecho::Espera(por_que));
        }
        let _en_curso = EnCurso::nueva(&self.cuidado, pieza);
        let taller = self.armar(pieza, &nueva).await?;
        self.estrenar(pieza, &nueva, &taller).await
    }

    fn espera(&self, pieza: Pieza, a_que: &str) {
        self.cuidado
            .esperan
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(pieza, a_que.to_owned());
    }

    fn ya_no_espera(&self, pieza: Pieza) {
        self.cuidado
            .esperan
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&pieza);
    }

    /// Un gestor para montar una versión aparte, con lo mismo que este y sin tocar nada suyo.
    fn taller(&self, pieza: Pieza, nueva: &Entrega) -> Self {
        let carpeta = self.carpeta().join("piezas-nuevas").join(pieza.id());
        Self {
            solo_carpeta: true,
            estados: Arc::default(),
            fallos: Arc::default(),
            tropiezos: Arc::default(),
            vigia: Arc::default(),
            sobran: Arc::default(),
            sem_preparacion: Arc::default(),
            video: Arc::default(),
            revision_mpv: Arc::default(),
            copia_mpv: Arc::default(),
            revision_ytdlp: Arc::default(),
            turno_7zz: Arc::default(),
            cuidado: Arc::default(),
            fijas: Arc::new(HashMap::from([(pieza, nueva.clone())])),
            estante: Estante::en(&carpeta),
            carpeta,
            ..self.clone()
        }
    }

    /// La baja aparte, mira que sea de su autor y la hace trabajar. La que ya estaba lista no se repite.
    async fn armar(&self, pieza: Pieza, nueva: &Entrega) -> Result<Self> {
        let taller = self.taller(pieza, nueva);
        let marca = taller.carpeta().join("lista");
        let suya = format!("{} {}", nueva.version, nueva.huella());
        let leida = tokio::fs::read_to_string(&marca).await.unwrap_or_default();
        if leida == suya {
            return Ok(taller);
        }
        // Lo que haya de otra versión sobra; lo que quedara a medias de esta, sigue por donde iba.
        let empezada = taller.carpeta().join("empezada");
        if tokio::fs::read_to_string(&empezada)
            .await
            .unwrap_or_default()
            != suya
        {
            quitar(taller.carpeta()).await?;
            tokio::fs::create_dir_all(taller.carpeta()).await?;
            tokio::fs::write(&empezada, &suya).await?;
        }
        let hacen_falta = nueva
            .bytes()
            .saturating_mul(HOLGURA)
            .saturating_add(RESERVA);
        if crate::salud::espacio_libre_bytes(taller.carpeta()).is_some_and(|l| l < hacen_falta) {
            return Err(tf!(
                "no hay sitio en el disco para la versión nueva de {}",
                pieza.nombre()
            )
            .into());
        }
        let callado = |_: Componente, _: EstadoComponente| {};
        if pieza == Pieza::SieteZip {
            taller.instalar_7zz().await?;
        }
        for componente in Self::componentes_de(pieza) {
            taller.instalar(*componente, &callado).await?;
            taller.configurar(*componente).await?;
            taller.comprobar(*componente).await?;
        }
        // Dos veces antes de darla por mala: con el Mac muy cargado puede no llegar a tiempo.
        if let Err(primero) = taller.probar(pieza).await
            && taller.probar(pieza).await.is_err()
        {
            anotar(&format_args!(
                "{} {}: no pasa la prueba",
                pieza.id(),
                nueva.version
            ));
            self.estante.vetar(pieza, &nueva.version)?;
            quitar(taller.carpeta()).await?;
            return Err(primero);
        }
        tokio::fs::write(&marca, &suya).await?;
        Ok(taller)
    }

    /// Pone la que ya estaba lista y esperaba. Para las que están siempre en marcha, como aMule, justo antes de
    /// arrancarlas.
    pub(crate) async fn estrenar_la_lista(&self, pieza: Pieza) {
        let Some((nueva, _)) = self.pendiente(pieza) else {
            return;
        };
        let marca = self.carpeta().join("piezas-nuevas").join(pieza.id());
        let suya = format!("{} {}", nueva.version, nueva.huella());
        if std::fs::read_to_string(marca.join("lista")).unwrap_or_default() != suya {
            return;
        }
        let _turno = self.cuidado.turno.lock().await;
        let hecho = async {
            let taller = self.armar(pieza, &nueva).await?;
            self.estrenar(pieza, &nueva, &taller).await
        };
        if let Err(e) = hecho.await {
            anotar(&e);
        }
    }

    /// La pone en su sitio, si nadie está usando la de ahora.
    async fn estrenar(&self, pieza: Pieza, nueva: &Entrega, taller: &Self) -> Result<Hecho> {
        // Nadie instala ni repara mientras se cambia.
        let _unico = self.sem_preparacion.lock().await;
        let _video = self.video.lock().await;
        let sitio = self.sitio(pieza);
        let de = self
            .estante
            .puesta(pieza)
            .map(|p| p.version)
            .unwrap_or_default();
        if Self::guarda_cada_version(pieza) {
            // Las dos conviven: quien esté usando la de antes acaba con ella.
            self.colocar_version(pieza, nueva, taller).await?;
        } else {
            if usada(&sitio).await {
                self.espera(pieza, t!("esperando a que se deje de usar la de ahora"));
                return Ok(Hecho::EnUso(nueva.version.clone()));
            }
            let (estante, armada) = (self.estante.clone(), taller.sitio(pieza));
            let (version, huella) = (nueva.version.clone(), nueva.huella());
            tokio::task::spawn_blocking(move || {
                estante.estrenar(pieza, &sitio, &armada, &version, &huella)
            })
            .await??;
        }
        self.ya_no_espera(pieza);
        let _ = quitar(taller.carpeta()).await;
        if let Err(e) = self.asentar(pieza).await {
            self.deshacer(pieza).await?;
            return Err(e);
        }
        anotar(&format_args!("{}: de {de} a {}", pieza.id(), nueva.version));
        Ok(Hecho::Cambiada {
            de,
            a: nueva.version.clone(),
        })
    }

    /// Comprueba en su sitio la que se acaba de poner.
    async fn asentar(&self, pieza: Pieza) -> Result<()> {
        for componente in Self::componentes_de(pieza) {
            self.configurar(*componente).await?;
            self.comprobar(*componente).await?;
        }
        for componente in Self::componentes_de(pieza) {
            self.limpiar_fallos(*componente);
            self.marcar_y_contar(*componente, EstadoComponente::Listo);
        }
        if pieza == Pieza::SieteZip {
            crate::abridor::usar_7zz(self.ruta_7zz());
        }
        Ok(())
    }

    async fn colocar_version(&self, pieza: Pieza, nueva: &Entrega, taller: &Self) -> Result<()> {
        let version = &nueva.version;
        let (dir, armada) = (self.sitio(pieza), taller.sitio(pieza).join(version));
        let previa = self
            .detectar(Self::componentes_de(pieza)[0])
            .and_then(|i| i.version);
        tokio::fs::create_dir_all(&dir).await?;
        let destino = dir.join(version);
        quitar(&destino).await?;
        tokio::fs::rename(&armada, &destino).await?;
        let quedan = [Some(version.as_str()), previa.as_deref()];
        if pieza == Pieza::YtDlp {
            self.usar_ytdlp(version).await?;
            retirar_versiones(&dir, &quedan);
        } else {
            manos::dejar_solo(&dir, version, &quedan);
        }
        self.estante
            .apuntar_cambio(pieza, version, &nueva.huella())?;
        Ok(())
    }

    /// Vuelve a la de antes. A la que había no se vuelve sola.
    ///
    /// # Errors
    /// Si no hay ninguna guardada, alguien está usando la de ahora o el disco no deja.
    pub async fn volver_a_la_anterior(&self, pieza: Pieza) -> Result<String> {
        let _turno = self.cuidado.turno.lock().await;
        let _unico = self.sem_preparacion.lock().await;
        let _video = self.video.lock().await;
        if self.anterior(pieza).is_none() {
            return Err(tf!("no hay ninguna versión anterior de {}", pieza.nombre()).into());
        }
        if usada(&self.sitio(pieza)).await {
            return Err(en_uso_ahora(pieza));
        }
        self.deshacer(pieza).await
    }

    /// Repone la de antes y comprueba que va.
    async fn deshacer(&self, pieza: Pieza) -> Result<String> {
        let (estante, sitio) = (self.estante.clone(), self.sitio(pieza));
        let version = if Self::guarda_cada_version(pieza) {
            let anterior = self
                .anterior(pieza)
                .ok_or_else(|| tf!("no hay ninguna versión anterior de {}", pieza.nombre()))?;
            let mala = estante.puesta(pieza).map(|p| p.version).unwrap_or_default();
            if pieza == Pieza::YtDlp {
                self.usar_ytdlp(&anterior).await?;
            }
            if undaload_piezas::numeros(&mala).is_some() && mala != anterior {
                quitar(&sitio.join(mala)).await?;
            }
            estante.apuntar_vuelta(pieza, &anterior)?;
            anterior
        } else {
            tokio::task::spawn_blocking(move || estante.volver(pieza, &sitio)).await??
        };
        self.asentar(pieza).await?;
        anotar(&format_args!("{}: de vuelta a la {version}", pieza.id()));
        Ok(version)
    }

    /// Cuando no se puede instalar, sirve la que se guardó. Dice si ha podido ser.
    pub(super) async fn reponer_la_anterior(&self, componente: Componente) -> bool {
        match Self::pieza_de(componente) {
            Some(pieza) if self.anterior(pieza).is_some() => self.deshacer(pieza).await.is_ok(),
            _ => false,
        }
    }

    /// Una pieza se ha caído trabajando. Si se acaba de cambiar, vuelve la de antes sin esperar a la ronda. Cuando se
    /// cambió por seguridad hace falta además que no pase la prueba: un archivo preparado para tirarla no puede
    /// devolver a la persona la versión con el fallo.
    pub async fn se_ha_caido(&self, pieza: Pieza) {
        let Some(puesta) = self.estante.puesta(pieza).filter(|p| p.estreno) else {
            return;
        };
        let del_aviso = self
            .estante
            .lista()
            .and_then(|l| Some(l.ficha(pieza)?.aviso));
        let por_seguridad = del_aviso == Some(Aviso::Seguridad)
            || puesta
                .anterior
                .is_some_and(|a| self.estante.no_vale(pieza, &a));
        if por_seguridad && self.probar(pieza).await.is_ok() {
            return;
        }
        if let Err(e) = self.volver_a_la_anterior(pieza).await {
            anotar(&e);
        }
    }

    /// Comprueba que una pieza trabaja, y si no, la arregla.
    ///
    /// # Errors
    /// Si no se ha podido arreglar.
    pub async fn reparar_pieza(&self, pieza: Pieza) -> Result<()> {
        let Err(fallo) = self.probar(pieza).await else {
            return Ok(());
        };
        // No ha llegado a empezar: no se sabe si trabaja, y ponerla otra vez no lo cambia.
        if NoArranca::es(fallo.as_ref()) {
            return Err(fallo);
        }
        let _turno = self.cuidado.turno.lock().await;
        let _en_curso = EnCurso::nueva(&self.cuidado, pieza);
        let _unico = self.sem_preparacion.lock().await;
        let _video = self.video.lock().await;
        if pieza == Pieza::SieteZip {
            quitar(&self.sitio(pieza)).await?;
            return self.asegurar_7zz().await;
        }
        let suyos = Self::componentes_de(pieza);
        // Se mira antes: al decir bien su versión se olvida que ya se puso otra vez.
        let rehecha = suyos.iter().any(|c| self.es_la_rehecha(*c));
        for componente in suyos {
            self.reparar(*componente, &|c, e| self.contar(c, e)).await?;
        }
        // Dice su versión y aun así no trabaja: se quita entera y se pone otra vez. Una vez: la misma fallaría igual.
        let mut fin = self.probar(pieza).await;
        if let Err(e) = &fin
            && !rehecha
            && !NoArranca::es(e.as_ref())
        {
            for componente in suyos {
                self.rehacer(*componente, &|c, e| self.contar(c, e)).await?;
            }
            fin = self.probar(pieza).await;
        }
        if fin.is_err() {
            for componente in suyos {
                self.apuntar_rehecha(*componente);
            }
        }
        fin
    }

    // --- lo que se hace solo ---

    /// Pide que se mire ya si hay algo nuevo, porque hace mucho que no se puede.
    pub(super) fn mirar_pronto(&self) {
        if ahora().saturating_sub(self.estante.mirado()) > 7 * UN_DIA {
            self.cuidado.timbre.notify_one();
        }
    }

    /// Espera a la próxima ronda, o a que alguien tenga prisa.
    pub async fn hasta_la_proxima(&self) {
        tokio::select! {
            () = tokio::time::sleep(RONDA) => {}
            () = self.cuidado.timbre.notified() => {}
        }
    }

    /// Una vuelta: cómo va lo recién cambiado, si hay algo nuevo y si ya se puede poner lo que esperaba. Devuelve
    /// `true` si ha buscado.
    pub async fn ronda(&self) -> bool {
        self.revisar_estrenos().await;
        let busca = self.toca_buscar();
        if busca {
            // Sin la lista se sigue con lo demás, y se vuelve a pedir más tarde.
            let mirado = match self.traer_lista().await {
                Ok(()) => {
                    *self.aplazada() = None;
                    self.estante.apuntar_mirado().map_err(Into::into)
                }
                Err(e) => {
                    self.aplazar();
                    Err(e)
                }
            };
            if let Err(e) = mirado {
                anotar(&e);
            }
            self.mirar_ytdlp().await;
        }
        let mut tocan: Vec<(Aviso, Pieza)> = Vec::new();
        for pieza in Self::PIEZAS {
            if busca {
                self.reconocer(pieza).await;
            }
            let espera = self
                .cuidado
                .esperan
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .contains_key(&pieza);
            let sobra = Self::componentes_de(pieza).iter().any(|c| self.sobra(*c));
            if sobra || !(busca || espera) {
                continue;
            }
            if let Some((_, aviso)) = self.pendiente(pieza) {
                tocan.push((aviso, pieza));
            } else if busca && self.instalada(pieza) {
                // Una vez al día trabaja de verdad cada una, y la que no, se arregla.
                if let Err(e) = self.reparar_pieza(pieza).await {
                    anotar(&e);
                }
            }
        }
        // Un fallo de seguridad va por delante de todo.
        tocan.sort_by_key(|(aviso, _)| *aviso != Aviso::Seguridad);
        for (_, pieza) in tocan {
            if let Err(e) = self.poner_al_dia(pieza, Pide::LaApp).await {
                anotar(&format_args!(
                    "{}: {}",
                    pieza.id(),
                    crate::fallos::causa(&e)
                ));
            }
        }
        self.recoger().await;
        busca
    }

    fn toca_buscar(&self) -> bool {
        let aplazada = *self.aplazada();
        // Con el reloj atrasado, `mirado` queda en el futuro: también toca.
        let (mirado, ahora) = (self.estante.mirado(), ahora());
        (mirado > ahora || ahora - mirado >= UN_DIA)
            && aplazada.is_none_or(|(_, hasta)| Instant::now() >= hasta)
            && self.motivo_de_espera().is_none()
    }

    fn aplazada(&self) -> std::sync::MutexGuard<'_, Option<(u32, Instant)>> {
        self.cuidado
            .aplazada
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Cada vez espera el doble, hasta un día. Buscar también pone a trabajar cada pieza, y si la lista ha dejado de
    /// existir no se puede hacer cada hora para siempre.
    fn aplazar(&self) {
        let mut aplazada = self.aplazada();
        let antes = aplazada.map_or(0, |(veces, _)| veces);
        let espera = REINTENTO_MAX * 2_u32.pow(antes.min(5));
        let espera = espera.min(Duration::from_secs(UN_DIA));
        *aplazada = Some((antes.saturating_add(1), Instant::now() + espera));
    }

    /// Busca ahora, lo pida quien lo pida.
    ///
    /// # Errors
    /// Si no se puede preguntar.
    pub async fn buscar_ahora(&self) -> Result<()> {
        self.traer_lista().await?;
        self.mirar_ytdlp().await;
        self.estante.apuntar_mirado()?;
        for pieza in Self::PIEZAS {
            self.reconocer(pieza).await;
        }
        Ok(())
    }

    /// Baja la lista firmada. Sin claves no hay ninguna que bajar.
    async fn traer_lista(&self) -> Result<()> {
        let Some(origen) = self.lista.clone() else {
            return Ok(());
        };
        let cliente = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(60))
            .user_agent("Undaload")
            .https_only(!crate::salida::es_de_este_mac(&origen.url))
            .redirect(crate::salida::saltos_publicos());
        let http = self.salida.aplicar(cliente).build()?;
        let datos = descargar_corto(&http, &origen.url, undaload_piezas::MAXIMO).await?;
        let texto =
            String::from_utf8(datos).map_err(|_| undaload_piezas::Rechazo::Formato.to_string())?;
        let recibida = self.estante.recibir(&texto, &origen.claves);
        recibida.map_err(|r| r.to_string().into())
    }

    /// yt-dlp tiene que ir a la par de las webs: se mira también lo que publica su autor, con su firma, y se le da
    /// unos días de reposo por si alguien le ha robado la cuenta.
    async fn mirar_ytdlp(&self) {
        let Some(actual) = self.version_extractor() else {
            return;
        };
        let hoy = i64::try_from(ahora() / UN_DIA).unwrap_or(i64::MAX);
        let nueva = match self.publicada_por_su_autor(&actual).await {
            Ok(Some(nueva)) => nueva,
            Ok(None) => return,
            Err(e) => return anotar(&e),
        };
        if dia_de(&nueva.version).is_none_or(|d| hoy - d < REPOSO) {
            return;
        }
        let _turno = self.cuidado.turno.lock().await;
        let _en_curso = EnCurso::nueva(&self.cuidado, Pieza::YtDlp);
        let hecho = async {
            let taller = self.armar(Pieza::YtDlp, &nueva).await?;
            self.estrenar(Pieza::YtDlp, &nueva, &taller).await
        };
        if let Err(e) = hecho.await {
            anotar(&e);
        }
    }

    /// Lo recién cambiado está a prueba una hora.
    async fn revisar_estrenos(&self) {
        for pieza in Self::PIEZAS {
            let Some(puesta) = self.estante.puesta(pieza).filter(|p| p.estreno) else {
                continue;
            };
            if self.probar(pieza).await.is_err() && self.probar(pieza).await.is_err() {
                if let Err(e) = self.volver_a_la_anterior(pieza).await {
                    anotar(&e);
                }
            } else if ahora().abs_diff(puesta.cambiada) >= ESTRENO
                && let Err(e) = self.estante.confirmar(pieza)
            {
                anotar(&e);
            }
        }
    }
}

pub(super) fn en_uso_ahora(pieza: Pieza) -> Box<dyn std::error::Error + Send + Sync> {
    let que = pieza.nombre();
    tf!("ahora mismo se está usando {que}: prueba cuando acabe").into()
}

pub(super) async fn usada(sitio: &Path) -> bool {
    let sitio = sitio.to_path_buf();
    tokio::task::spawn_blocking(move || en_uso(&sitio))
        .await
        .unwrap_or(true)
}

pub(super) async fn quitar(carpeta: &Path) -> std::io::Result<()> {
    match tokio::fs::remove_dir_all(carpeta).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub(super) fn anotar(que: &dyn std::fmt::Display) {
    undaload_sistema::diario::anotar("piezas", que);
}

#[cfg(test)]
mod pruebas;
