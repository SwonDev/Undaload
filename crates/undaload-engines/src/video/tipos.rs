use super::*;

/// Lo que se sabe de un vídeo antes de bajarlo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ficha {
    /// Dirección de su página.
    pub url: String,
    /// Título.
    pub titulo: String,
    /// Quién lo publica.
    pub autor: Option<String>,
    /// Duración.
    pub duracion: Option<Duration>,
    /// Dirección de la miniatura.
    pub miniatura: Option<String>,
    /// Se está emitiendo ahora o aún no ha empezado: se graba en vez de bajarse.
    pub emision: Option<Emision>,
    /// Las versiones que ofrece su página.
    pub formatos: Formatos,
    /// Subtítulos que ofrece, los mejores primero.
    pub subtitulos: Vec<Subtitulo>,
    /// Los capítulos que tiene.
    pub capitulos: Vec<Trozo>,
    /// Idioma en el que está hecho, si lo dice.
    pub idioma: Option<String>,
    /// Los que entiende la persona, el suyo primero.
    pub idiomas: Vec<String>,
    /// Solo se ha podido ver entrando con la cuenta de la persona.
    pub con_cuenta: bool,
}

impl Ficha {
    /// Calidades entre las que tiene sentido elegir: las que hay de verdad.
    #[must_use]
    pub fn calidades(&self) -> Vec<Calidad> {
        self.formatos.calidades()
    }
}

/// Un vídeo dentro de una lista. Su ficha completa se pide aparte.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ElementoLista {
    /// Dirección de su página.
    pub url: String,
    /// Título.
    pub titulo: String,
    /// Duración, si la lista la dice.
    pub duracion: Option<Duration>,
    /// Dirección de la miniatura, si la lista la da.
    pub miniatura: Option<String>,
    /// En qué parte del canal está: «Blender - Shorts».
    pub seccion: Option<String>,
    /// Es privado, de pago o ya no existe: no se puede bajar.
    pub cerrado: bool,
    /// En qué está guardado, si se sabe: lo dicen las galerías de imágenes.
    pub extension: Option<String>,
    /// Tamaño de un archivo público, cuando lo dice su alojamiento.
    pub tamano: Option<u64>,
    /// SHA-256 publicado por el alojamiento, si lo ofrece.
    pub sha256: Option<String>,
}

/// Una lista de reproducción o un canal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lista {
    /// Dirección de la lista.
    pub url: String,
    /// Título.
    pub titulo: String,
    /// Quién la publica.
    pub autor: Option<String>,
    /// Cuántos vídeos tiene en total, si se sabe.
    pub total: Option<u64>,
    /// Es un canal: su orden es el de publicación y cambia con cada vídeo nuevo.
    pub canal: bool,
    /// Ya se han leído todos.
    pub completa: bool,
    /// Los leídos, hasta [`MAX_LISTA`].
    pub elementos: Vec<ElementoLista>,
    /// Es una galería: sus elementos son archivos y no páginas de vídeos.
    pub imagenes: bool,
    /// Es una carpeta de un alojamiento público; sus filas usan el motor de descargas directas.
    pub archivos_directos: bool,
}

impl Lista {
    /// ¿Hay algún vídeo entre los archivos de esta galería?
    #[must_use]
    pub fn trae_videos(&self) -> bool {
        self.elementos
            .iter()
            .any(ElementoLista::es_archivo_de_video)
    }

    /// ¿Son vídeos todos los archivos de esta galería?
    #[must_use]
    pub fn solo_videos(&self) -> bool {
        self.elementos
            .iter()
            .all(ElementoLista::es_archivo_de_video)
    }
}

impl ElementoLista {
    fn es_archivo_de_video(&self) -> bool {
        matches!(
            self.extension.as_deref(),
            Some("mp4" | "webm" | "mov" | "m4v" | "m3u8" | "mpd")
        )
    }
}

/// Lo que hay detrás de una dirección.
#[derive(Clone, Debug, PartialEq)]
pub enum Contenido {
    /// Un vídeo.
    Video(Ficha),
    /// Varios.
    Lista(Lista),
}

/// Qué está haciendo una descarga en curso.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fase {
    /// Instala lo que hace falta para bajar vídeos (solo la primera vez).
    Preparando,
    /// Lee la página.
    Mirando,
    /// Baja las pistas.
    Bajando,
    /// Une vídeo y audio.
    Uniendo,
    /// Graba lo que se está emitiendo, desde este segundo Unix.
    Grabando(i64),
    /// Espera a que empiece una emisión, a esa hora si se sabe.
    Esperando(Option<i64>),
}

/// Por qué no se pudo hacer algo con un vídeo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Fallo {
    pub(super) texto: String,
    /// Puede que la página haya cambiado y lo arregle una versión nueva de `yt-dlp`.
    pub(super) rotura: bool,
    /// La página ha contestado, pero no trae lo que hace falta: puede que el vídeo esté retirado.
    pub(super) sin_datos: bool,
    /// Si existe, es una condición de entorno (disco, permisos, red) que se reintenta sola.
    pub(super) causa: Option<CausaFallo>,
    /// Lo ha dicho `yt-dlp` al acabar, y puede que otra vez vaya.
    pub(super) suyo: bool,
    /// No es del vídeo, sino de algo de lo que lleva dentro.
    pub(super) culpa: Option<Culpa>,
    /// Es una emisión que aún no ha empezado.
    pub(super) por_empezar: bool,
    /// Merece otra vez con `ffmpeg` en vez de con `yt-dlp`, y lo que medía lo que ha salido. Cero si no salió nada.
    pub(super) con_ffmpeg: Option<Duration>,
}

impl Fallo {
    pub(super) fn definitivo(texto: impl Into<String>) -> Self {
        Self {
            texto: texto.into(),
            rotura: false,
            sin_datos: false,
            causa: None,
            suyo: false,
            culpa: None,
            por_empezar: false,
            con_ffmpeg: None,
        }
    }

    pub(super) fn reintentable(causa: CausaFallo, texto: impl Into<String>) -> Self {
        Self {
            texto: texto.into(),
            rotura: false,
            sin_datos: false,
            causa: Some(causa),
            suyo: false,
            culpa: None,
            por_empezar: false,
            con_ffmpeg: None,
        }
    }

    /// No ha contestado bien quien tenía que darlo, o no hay red: sigue solo.
    pub(super) fn de_red(dicho: &str) -> Self {
        let pega = Percance::de(dicho);
        Self::reintentable(pega.causa(), pega.sigue_sola_de(dicho))
    }

    /// Lo que se le dice a quien lo ha pedido en el momento: eso no se repite solo, y no se promete.
    pub(super) fn para_ahora(self) -> String {
        if self.causa.is_some_and(CausaFallo::es_de_red) {
            Percance::de(&self.texto).para_ahora_de(&self.texto)
        } else {
            self.texto
        }
    }

    /// ¿Merece una segunda oportunidad en el momento? Algunas webs fallan una vez y dejan pasar la siguiente.
    pub(super) fn se_repite(&self) -> bool {
        self.rotura || self.causa == Some(CausaFallo::Servidor)
    }

    pub(super) fn desde_io(err: &std::io::Error, carpeta: &Path) -> Self {
        let causa = CausaFallo::clasificar_io(err, Some(carpeta));
        if causa.es_reintentable_solo() {
            Self::reintentable(causa, causa.mensaje_usuario(Some(carpeta)))
        } else {
            Self::definitivo(format!(
                "No se pudo escribir en {}: {}",
                carpeta.display(),
                crate::fallos::causa(err)
            ))
        }
    }
}

/// Una pista de las que se bajan para un vídeo.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Pista {
    pub(super) formato: String,
    pub(super) total: Option<u64>,
    bajado: u64,
}

/// Avance conjunto de todas las pistas.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Avance {
    pub(super) pistas: Vec<Pista>,
}

impl Avance {
    /// Pistas anunciadas antes de empezar; sin ellas, el archivo entero cuenta como una.
    pub(super) fn anunciar(datos: &Value) -> Self {
        let bytes = |v: &Value, exacto: &str, aproximado: &str| {
            numero(&v[exacto]).or_else(|| numero(&v[aproximado]))
        };
        let pistas = datos["pistas"]
            .as_array()
            .filter(|p| !p.is_empty())
            .map(|pistas| {
                pistas
                    .iter()
                    .map(|p| Pista {
                        formato: texto(&p["format_id"]).unwrap_or_default(),
                        total: bytes(p, "filesize", "filesize_approx"),
                        bajado: 0,
                    })
                    .collect()
            })
            .unwrap_or_else(|| {
                vec![Pista {
                    formato: texto(&datos["formato"]).unwrap_or_default(),
                    total: bytes(datos, "bytes", "aprox"),
                    bajado: 0,
                }]
            });
        Self { pistas }
    }

    /// Lo que ocupa en el disco, cuando quien baja no dice por dónde va.
    pub(super) fn medido(bajado: u64, total: Option<u64>) -> Self {
        Self {
            pistas: vec![Pista {
                formato: String::new(),
                total: total.map(|t| t.max(bajado)),
                bajado,
            }],
        }
    }

    pub(super) fn anotar(&mut self, datos: &Value) {
        let formato = texto(&datos["f"]).unwrap_or_default();
        let actual = match self.pistas.iter().position(|p| p.formato == formato) {
            Some(i) => i,
            None => {
                self.pistas.push(Pista {
                    formato,
                    total: None,
                    bajado: 0,
                });
                self.pistas.len() - 1
            }
        };
        // Se bajan en orden: si va por esta, las anteriores están enteras, aunque al retomar no se
        // hayan vuelto a mencionar.
        for previa in &mut self.pistas[..actual] {
            previa.bajado = previa.total.unwrap_or(previa.bajado);
        }
        let pista = &mut self.pistas[actual];
        if let Some(bajado) = numero(&datos["b"]) {
            pista.bajado = bajado;
        }
        if let Some(total) = numero(&datos["t"]).or_else(|| numero(&datos["e"])) {
            pista.total = Some(total.max(pista.bajado));
        }
    }

    pub(super) fn bajado(&self) -> u64 {
        self.pistas.iter().map(|p| p.bajado).sum()
    }

    pub(super) fn total(&self) -> Option<u64> {
        let suma: u64 = self.pistas.iter().filter_map(|p| p.total).sum();
        (suma > 0).then_some(suma)
    }
}

/// Una descarga, en memoria y en disco.
#[derive(Clone, Debug)]
pub(super) struct Entrada {
    pub(super) id: String,
    pub(super) url: String,
    pub(super) calidad: Calidad,
    pub(super) opciones: Opciones,
    /// Lo decidido con la página delante; nada hasta que se lee.
    pub(super) plan: Option<Plan>,
    pub(super) nombre: String,
    /// El que se prometió al pedirlo, sin extensión. Sin él vale el título.
    pub(super) nombre_pedido: Option<String>,
    pub(super) carpeta: PathBuf,
    /// Bytes que no puede pasar; sin él, los que sean.
    pub(super) tope: Option<u64>,
    pub(super) ruta_final: Option<PathBuf>,
    pub(super) estado: EstadoDescarga,
    pub(super) tamano: Option<u64>,
    /// Porcentaje, de 0 a 100. No retrocede aunque cambie el tamaño estimado.
    pub(super) progreso: f64,
    pub(super) fallo: Option<String>,
    /// Causa de entorno por la que espera sola a que vuelva la condición.
    pub(super) espera_auto: Option<CausaFallo>,
    /// Próximo momento en que conviene comprobar si la condición se recuperó.
    pub(super) proximo_reintento: Option<Instant>,
    /// Intentos en espera automática (para espaciar reintentos).
    pub(super) reintentos_espera: u32,
    /// Ya se miró que se puede bajar (sin DRM ni emisión en curso).
    pub(super) comprobada: bool,
    /// Su web pidió la cuenta de la persona.
    pub(super) con_cuenta: bool,
    /// Grupo de procesos que la baja, para no dejar dos si la app se cerró de golpe.
    pub(super) proceso: Option<u32>,
    pub(super) velocidad: Option<u64>,
    pub(super) restante: Option<u64>,
    pub(super) fase: Option<Fase>,
    /// Lo que puede bajar como mucho él solo.
    pub(super) limite: Option<NonZeroU32>,
    /// Nació en el navegador con Tor puesto: ver [`crate::por_tor`]. No cambia nunca.
    pub(super) por_tor: bool,
}

/// Los terminados con una versión anterior se llaman como su archivo, con el código de la plataforma y los
/// signos que ponía `yt-dlp`: «Caminandes 3： Llamigos [SkVqJ1SGeL0].mp4». Se enseñan como los de ahora; su
/// archivo no se toca.
fn nombre_limpio(nombre: &str, url: &str) -> String {
    let sin_codigo = Path::new(nombre)
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_suffix(']'))
        .and_then(|s| s.rsplit_once(" ["))
        .filter(|(_, codigo)| !codigo.is_empty() && url.contains(codigo));
    sin_codigo.map_or_else(|| nombre.to_owned(), |(titulo, _)| nombre_de_obra(titulo))
}

impl Entrada {
    /// Una recién pedida, en la cola y sin nombre.
    pub(super) fn nueva(id: String, url: &str, calidad: Calidad, carpeta: PathBuf) -> Self {
        Self {
            id,
            url: url.to_owned(),
            calidad,
            opciones: Opciones::default(),
            plan: None,
            nombre: nombre_de_obra(""),
            nombre_pedido: None,
            carpeta,
            tope: None,
            ruta_final: None,
            limite: None,
            por_tor: false,
            estado: EstadoDescarga::EnCola,
            tamano: None,
            progreso: 0.0,
            fallo: None,
            espera_auto: None,
            proximo_reintento: None,
            reintentos_espera: 0,
            comprobada: false,
            con_cuenta: false,
            proceso: None,
            velocidad: None,
            restante: None,
            fase: None,
        }
    }

    /// Carpeta oculta con lo que está a medias. En el mismo disco que el destino, para que el último
    /// paso sea un cambio de nombre.
    pub(super) fn trabajo(&self) -> PathBuf {
        let corto = self.id.trim_start_matches("video:");
        self.carpeta.join(CARPETA_TRABAJO).join(corto)
    }

    pub(super) fn a_transferencia(&self) -> Transferencia {
        let bajando = self.estado == EstadoDescarga::Descargando;
        Transferencia {
            infohash: self.id.clone(),
            nombre: self.nombre.clone(),
            progreso: self.progreso,
            estado: self.estado,
            tamano: self.tamano,
            motor: EngineKind::Video,
            velocidad: self.velocidad.filter(|_| bajando),
            restante: self.restante.filter(|_| bajando),
            ruta: self
                .ruta_final
                .clone()
                .filter(|_| self.estado == EstadoDescarga::Completada),
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }
    }

    /// Deja de bajar y pasa a `estado`.
    pub(super) fn detener(&mut self, estado: EstadoDescarga, fallo: Option<String>) {
        self.estado = estado;
        self.fallo = fallo;
        self.espera_auto = None;
        self.proximo_reintento = None;
        self.reintentos_espera = 0;
        self.velocidad = None;
        self.restante = None;
        self.fase = None;
    }

    pub(super) fn a_json(&self) -> Value {
        json!({
            "id": self.id,
            "url": self.url,
            "calidad": self.calidad.clave(),
            "opciones": self.opciones.a_json(),
            "plan": self.plan.as_ref().map(Plan::a_json),
            "nombre": self.nombre,
            "nombre_pedido": self.nombre_pedido,
            "carpeta": self.carpeta.to_string_lossy(),
            "ruta_final": self.ruta_final.as_ref().map(|p| p.to_string_lossy()),
            "tope": self.tope,
            "estado": self.estado.id(),
            "tamano": self.tamano,
            "progreso": self.progreso,
            "fallo": self.fallo,
            "esperando": self.espera_auto.map(CausaFallo::clave),
            "comprobada": self.comprobada,
            "con_cuenta": self.con_cuenta,
            "proceso": self.proceso,
            "limite": self.limite,
            "por_tor": self.por_tor,
        })
    }

    pub(super) fn desde_json(v: &Value) -> Option<Self> {
        let estado = match EstadoDescarga::de_id(v["estado"].as_str()?) {
            // Lo que estaba en curso al cerrar vuelve a la cola.
            EstadoDescarga::Descargando => EstadoDescarga::EnCola,
            otro => otro,
        };
        let espera_auto = v["esperando"]
            .as_str()
            .and_then(CausaFallo::desde_clave)
            .filter(|c| c.es_reintentable_solo());
        let proximo_reintento = (estado == EstadoDescarga::Error && espera_auto.is_some())
            .then(|| Instant::now() + Duration::from_secs(2));
        let url = texto(&v["url"])?;
        let nueva = Self::nueva(
            texto(&v["id"])?,
            &url,
            Calidad::desde_clave(v["calidad"].as_str()?)?,
            PathBuf::from(v["carpeta"].as_str()?),
        );
        Some(Self {
            opciones: Opciones::desde_json(&v["opciones"]),
            plan: Plan::desde_json(&v["plan"]),
            nombre: nombre_limpio(&texto(&v["nombre"])?, &url),
            nombre_pedido: texto(&v["nombre_pedido"]),
            ruta_final: v["ruta_final"].as_str().map(PathBuf::from),
            tope: v["tope"].as_u64(),
            estado,
            tamano: v["tamano"].as_u64(),
            progreso: v["progreso"].as_f64().unwrap_or(0.0).clamp(0.0, 100.0),
            fallo: texto(&v["fallo"]).map(sin_culpar),
            espera_auto,
            proximo_reintento,
            comprobada: v["comprobada"].as_bool().unwrap_or(false),
            con_cuenta: v["con_cuenta"].as_bool().unwrap_or(false),
            por_tor: v["por_tor"].as_bool().unwrap_or(false),
            proceso: v["proceso"].as_u64().and_then(|p| u32::try_from(p).ok()),
            limite: v["limite"]
                .as_u64()
                .and_then(|l| NonZeroU32::new(u32::try_from(l).ok()?)),
            ..nueva
        })
    }
}
