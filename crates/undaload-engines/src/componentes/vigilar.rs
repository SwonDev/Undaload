//! Un componente que se comprobó al abrir la app puede dejar de estar bien después: alguien lo borra, un
//! limpiador le quita el permiso, se queda a medias al restaurar una copia. Aquí se nota sin ejecutar nada,
//! comparando lo que hay con lo que había, y se arregla sin esperar al repaso del día siguiente.

use std::os::unix::fs::MetadataExt as _;

use super::*;

/// Lo que espera la lista de virus mientras no hay antivirus que la use.
pub(super) const AL_ANTIVIRUS: &str = "pendiente del antivirus";

type Avisar = dyn Fn(Componente, EstadoComponente) + Send + Sync;

/// Cómo es un archivo: qué es, cuánto ocupa, cuándo se escribió y quién puede ejecutarlo.
type Sello = (PathBuf, Option<(u64, u64, i64, u32)>);

#[derive(Default)]
pub struct Vigia {
    /// Cómo estaba cada uno cuando se comprobó que funcionaba.
    sellos: Mutex<HashMap<Componente, Vec<Sello>>>,
    /// Cuándo se puede volver a intentar lo que falló.
    esperas: Mutex<HashMap<Componente, Instant>>,
    /// Cuándo se intentó reponer 7-Zip por última vez.
    intento_7zz: Mutex<Option<Instant>>,
    /// A quién se le cuenta lo que se arregla solo.
    avisar: Mutex<Option<Arc<Avisar>>>,
}

impl Vigia {
    pub(super) fn avisar_a(&self, avisar: Arc<Avisar>) {
        *self.avisar.lock().unwrap_or_else(PoisonError::into_inner) = Some(avisar);
    }
}

fn sello(ruta: PathBuf) -> Sello {
    let como = std::fs::metadata(&ruta)
        .ok()
        .map(|m| (m.ino(), m.len(), m.mtime(), m.mode()));
    (ruta, como)
}

/// Lo que ha pasado al arreglar un componente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arreglado {
    /// Cuál.
    pub componente: Componente,
    /// Por qué no se ha podido, si no se ha podido.
    pub error: Option<String>,
}

impl GestorComponentes {
    pub(super) fn anotar_para_vigilar(&self, componente: Componente, estado: &EstadoComponente) {
        let mut esperas = self
            .vigia
            .esperas
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match estado {
            EstadoComponente::Fallo { reintento_en, .. } => {
                esperas.insert(componente, Instant::now() + *reintento_en);
            }
            EstadoComponente::Listo => {
                esperas.remove(&componente);
                let suyos = self.sellos_de(componente);
                self.vigia
                    .sellos
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(componente, suyos);
            }
            _ => {}
        }
    }

    /// Los archivos de los que depende. Las firmas no: `freshclam` las cambia cuando toca.
    fn sellos_de(&self, componente: Componente) -> Vec<Sello> {
        let Some(info) = self.detectar(componente) else {
            return Vec::new();
        };
        if componente == Componente::Firmas {
            return Vec::new();
        }
        std::iter::once(info.ruta)
            .chain(info.ruta_aux)
            .map(sello)
            .collect()
    }

    /// ¿Estaba bien y ha dejado de estar como estaba?
    pub(crate) fn se_ha_estropeado(&self, componente: Componente) -> bool {
        if self.estado(componente) != EstadoComponente::Listo {
            return false;
        }
        if self.detectar(componente).is_none() {
            return true;
        }
        let sellos = self
            .vigia
            .sellos
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        sellos
            .get(&componente)
            .is_some_and(|antes| *antes != self.sellos_de(componente))
    }

    /// Se lo cuenta a la app, si está escuchando.
    pub(super) fn contar(&self, componente: Componente, estado: EstadoComponente) {
        let avisar = self
            .vigia
            .avisar
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(avisar) = avisar {
            avisar(componente, estado);
        }
    }

    fn toca_reintentar(&self, componente: Componente) -> bool {
        self.vigia
            .esperas
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&componente)
            .is_none_or(|cuando| Instant::now() >= *cuando)
    }

    /// Lo que no va ahora mismo, con su motivo.
    #[must_use]
    pub fn averiados(&self) -> Vec<(Componente, String)> {
        Componente::TODOS
            .into_iter()
            .chain(Componente::VIDEO)
            .filter(|c| !self.sobra(*c))
            .filter_map(|c| match self.estado(c) {
                // Lo de vídeo se vuelve a intentar al pedir el siguiente, y entonces se dice.
                EstadoComponente::Fallo { motivo, .. } if !Componente::VIDEO.contains(&c) => {
                    Some((c, motivo))
                }
                _ if self.se_ha_estropeado(c) => {
                    Some((c, "sus archivos han cambiado o ya no están".to_owned()))
                }
                _ => None,
            })
            .collect()
    }

    /// Arregla lo que haya dejado de ir. Lo que falló hace poco espera su turno, salvo con `ya`: es que lo
    /// pide la persona. Si se está preparando algo, no se mete por medio.
    pub async fn arreglar_averiados(&self, ya: bool) -> Vec<Arreglado> {
        let (Ok(_unico), Ok(_video)) = (self.sem_preparacion.try_lock(), self.video.try_lock())
        else {
            return Vec::new();
        };
        // El antivirus puede fallar sin que le falte nada: con la base dañada no llega a mirar.
        let falla = crate::escaneo_local::antivirus_ha_fallado();
        if falla {
            self.firmas().olvidar_la_prueba();
        }
        let contar = |c: Componente, e: EstadoComponente| self.contar(c, e);
        let mut hechos = Vec::new();
        for componente in Componente::TODOS.into_iter().chain(Componente::VIDEO) {
            if self.sobra(componente) {
                continue;
            }
            let del_antivirus = matches!(componente, Componente::Antivirus | Componente::Firmas);
            let mal = match self.estado(componente) {
                EstadoComponente::Fallo { .. } => {
                    ya || !Componente::VIDEO.contains(&componente)
                        && self.toca_reintentar(componente)
                }
                EstadoComponente::Listo => {
                    self.se_ha_estropeado(componente) || falla && del_antivirus
                }
                EstadoComponente::Esperando { por_que } => {
                    por_que == AL_ANTIVIRUS && self.detectar(Componente::Antivirus).is_some()
                }
                _ => false,
            };
            if mal {
                if ya {
                    // Lo pide la persona: se prueba como si fuera la primera vez.
                    self.olvidar_tropiezo(componente);
                }
                let error = self.reparar(componente, &contar).await.err();
                hechos.push(Arreglado {
                    componente,
                    error: error.map(|e| crate::fallos::frase(e.as_ref())),
                });
            }
        }
        self.reponer_7zz(ya).await;
        hechos
    }

    /// Lo que mira dentro de las imágenes de disco va con el antivirus y no tiene estado propio.
    async fn reponer_7zz(&self, ya: bool) {
        let falta =
            self.estado(Componente::Antivirus) == EstadoComponente::Listo && !self.tiene_su_7zz();
        let hace_poco = |i: &Mutex<Option<Instant>>| {
            let mut ultimo = i.lock().unwrap_or_else(PoisonError::into_inner);
            let reciente = ultimo.is_some_and(|u| u.elapsed() < REINTENTO_MAX);
            if !reciente {
                *ultimo = Some(Instant::now());
            }
            reciente
        };
        if falta && (ya || !hace_poco(&self.vigia.intento_7zz)) {
            self.completar_antivirus().await;
        }
    }

    /// ¿Puede mirar ahora mismo?
    #[must_use]
    pub fn antivirus_listo(&self) -> bool {
        self.detectar(Componente::Antivirus).is_some() && self.firmas().tiene_base()
    }
}
