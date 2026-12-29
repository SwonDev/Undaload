//! Un magnet del que aún no se sabe qué trae: cómo va la búsqueda de quien lo comparte. Se sigue mientras la persona no
//! la cancele, cada vez más espaciada, y se puede contar qué está pasando.
//!
//! Va con la tarea y no de mano en mano: entre quien pide la descarga y el motor hay media docena de funciones a las
//! que esto no les importa. Quien quiera seguirla la envuelve en [`Busqueda::en`]; sin eso se busca un rato y se deja.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use librqbit::MagnetProgress;
use tokio::sync::Notify;

/// Lo que dura una vuelta. La primera es más larga: una red recién encendida tarda en encontrar a alguien.
const PRIMERA: Duration = Duration::from_secs(150);
const VUELTA: Duration = Duration::from_secs(90);
/// Lo que se espera entre una y otra; la última se repite.
const ESPERAS: [Duration; 6] = [
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(3 * 60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(15 * 60),
    Duration::from_secs(30 * 60),
];
/// Sin saber de nadie en este tiempo, se dice. Si alguno consta, se le da otro tanto para contestar.
pub const SIN_NADIE: Duration = Duration::from_secs(60);

/// Direcciones que puede dar la DHT de un torrent que no tiene nadie.
const DE_MENTIRA: usize = 2;

tokio::task_local! {
    static SUYA: Arc<Busqueda>;
}

#[derive(Debug)]
struct Estado {
    /// Desde cuándo se busca, contando lo de antes de cerrar la app.
    desde: SystemTime,
    vueltas: u32,
    /// Se está preguntando ahora.
    en_marcha: bool,
    /// Cuándo toca la siguiente vuelta.
    proxima: Option<SystemTime>,
}

/// La búsqueda de una descarga. Se comparte entre quien busca y quien lo cuenta.
#[derive(Debug)]
pub struct Busqueda {
    progreso: Arc<MagnetProgress>,
    estado: Mutex<Estado>,
    /// Que se pregunte ya.
    ya: Notify,
    empieza: Notify,
    /// Lo que cuenta una de muestra.
    muestra: Option<Cuenta>,
}

impl Default for Busqueda {
    fn default() -> Self {
        Self::desde(SystemTime::now())
    }
}

/// Qué está pasando, en cifras.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cuenta {
    /// Rastreadores a los que se pregunta, cuántos han contestado y cuántos conocen a alguien.
    pub rastreadores: usize,
    pub contestan: usize,
    pub conocen: usize,
    /// Cuántos dicen que lo tienen entero, según el que más.
    pub semillas: u32,
    /// Gente encontrada, por donde sea, y cuánta de ella no contesta.
    pub gente: usize,
    pub no_contesta: usize,
    /// Segundos que lleva.
    pub lleva: u64,
    /// Segundos hasta la vuelta siguiente; nada si se está preguntando ahora.
    pub vuelve_en: Option<u64>,
}

impl Cuenta {
    /// ¿Consta alguien? Unos pocos que no contestan y que no conoce ningún rastreador no cuentan: en la DHT hay nodos que
    /// dan una dirección cualquiera por lo que sea que se les pregunte.
    #[must_use]
    pub const fn hay_alguien(&self) -> bool {
        self.conocen > 0 || self.gente > DE_MENTIRA || self.gente > self.no_contesta
    }
}

impl Busqueda {
    /// La de algo que ya se buscaba antes de cerrar la app.
    #[must_use]
    pub fn desde(desde: SystemTime) -> Self {
        Self {
            progreso: Arc::default(),
            estado: Mutex::new(Estado {
                desde,
                vueltas: 0,
                en_marcha: false,
                proxima: None,
            }),
            ya: Notify::new(),
            empieza: Notify::new(),
            muestra: None,
        }
    }

    /// Una que no busca y siempre va por el mismo sitio, para enseñar cómo se ve.
    #[must_use]
    pub fn de_muestra(cuenta: Cuenta) -> Self {
        Self {
            muestra: Some(cuenta),
            ..Self::default()
        }
    }

    fn estado(&self) -> std::sync::MutexGuard<'_, Estado> {
        self.estado.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hace `tarea` contando aquí cómo va lo que busque.
    pub async fn en<T>(self: &Arc<Self>, tarea: impl Future<Output = T>) -> T {
        SUYA.scope(self.clone(), tarea).await
    }

    /// La de la tarea en la que se está.
    pub(crate) fn de_esta_tarea() -> Option<Arc<Self>> {
        SUYA.try_with(Clone::clone).ok()
    }

    pub(crate) fn progreso(&self) -> Arc<MagnetProgress> {
        self.progreso.clone()
    }

    /// Que se pregunte ya, sin esperar a que toque: ha vuelto la red, o lo pide la persona.
    pub fn otra_vez(&self) {
        self.ya.notify_one();
    }

    /// ¿Ha llegado a buscar, y no lo ha encontrado aún?
    #[must_use]
    pub fn buscando(&self) -> bool {
        let estado = self.estado();
        self.muestra.is_some() || estado.en_marcha || estado.proxima.is_some()
    }

    /// Desde cuándo se busca.
    #[must_use]
    pub fn cuando(&self) -> SystemTime {
        self.estado().desde
    }

    #[must_use]
    pub fn cuenta(&self) -> Cuenta {
        if let Some(muestra) = self.muestra {
            return muestra;
        }
        let n = self.progreso.numbers();
        let estado = self.estado();
        let ahora = SystemTime::now();
        Cuenta {
            rastreadores: n.trackers,
            contestan: n.answered,
            conocen: n.know,
            semillas: n.seeders,
            gente: n.found,
            no_contesta: n.closed,
            lleva: ahora
                .duration_since(estado.desde)
                .unwrap_or_default()
                .as_secs(),
            vuelve_en: estado
                .proxima
                .map(|p| p.duration_since(ahora).unwrap_or_default().as_secs()),
        }
    }

    /// Acaba cuando ya toca decir que no aparece nadie. Si no se llega a buscar, nunca.
    pub async fn sin_nadie(&self) {
        while !self.buscando() {
            self.empieza.notified().await;
        }
        tokio::time::sleep(SIN_NADIE).await;
        if self.cuenta().hay_alguien() {
            tokio::time::sleep(SIN_NADIE).await;
        }
    }

    /// Pregunta con `vuelta` hasta que dé algo, que será lo que traiga o un fallo que no se arregla insistiendo.
    /// Cada vuelta empieza de cero: a quien no contestó se le vuelve a llamar, y quien se acaba de conectar aparece.
    pub(crate) async fn hasta_que<T, F>(&self, vuelta: impl Fn() -> F) -> T
    where
        F: Future<Output = Option<T>>,
    {
        /// Pase lo que pase, incluido que se cancele, deja de constar que se busca.
        struct Fin<'a>(&'a Busqueda);
        impl Drop for Fin<'_> {
            fn drop(&mut self) {
                let mut estado = self.0.estado();
                (estado.en_marcha, estado.proxima) = (false, None);
            }
        }
        let _fin = Fin(self);
        loop {
            let van = {
                let mut estado = self.estado();
                (estado.en_marcha, estado.proxima) = (true, None);
                estado.vueltas += 1;
                estado.vueltas
            };
            self.empieza.notify_one();
            let dura = if van == 1 { PRIMERA } else { VUELTA };
            tokio::select! {
                hecho = tokio::time::timeout(dura, vuelta()) => if let Ok(Some(hecho)) = hecho {
                    return hecho;
                },
                () = self.ya.notified() => continue,
            }
            let espera = ESPERAS[(van as usize - 1).min(ESPERAS.len() - 1)];
            {
                let mut estado = self.estado();
                (estado.en_marcha, estado.proxima) = (false, Some(SystemTime::now() + espera));
            }
            tokio::select! {
                () = tokio::time::sleep(espera) => {}
                () = self.ya.notified() => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tokio::time::Instant;

    #[tokio::test(start_paused = true)]
    async fn sigue_buscando_cada_vez_mas_espaciado() {
        let b = Arc::new(Busqueda::default());
        assert!(!b.buscando());
        let cuando = std::sync::Mutex::new(Vec::new());
        let t0 = Instant::now();
        let hecho = b
            .hasta_que(|| async {
                let van = {
                    let mut c = cuando.lock().unwrap();
                    c.push(t0.elapsed().as_secs());
                    c.len()
                };
                if van < 9 {
                    std::future::pending::<()>().await;
                }
                Some(van)
            })
            .await;
        assert_eq!(hecho, 9);
        assert!(!b.buscando(), "ya lo tiene");
        let cuando = cuando.into_inner().unwrap();
        let entre: Vec<u64> = cuando.windows(2).map(|w| w[1] - w[0]).collect();
        // La vuelta y su espera.
        assert_eq!(entre[..3], [150 + 30, 90 + 60, 90 + 180]);
        assert!(entre.windows(2).skip(1).all(|w| w[0] <= w[1]), "{entre:?}");
        assert_eq!(entre[7], 90 + 30 * 60, "media hora como mucho");
    }

    /// Al volver la red no se espera a que toque, tampoco a mitad de una vuelta.
    #[tokio::test(start_paused = true)]
    async fn se_puede_preguntar_ya() {
        let b = Arc::new(Busqueda::default());
        let vueltas = Arc::new(AtomicU32::new(0));
        let tarea = {
            let (b, vueltas) = (b.clone(), vueltas.clone());
            tokio::spawn(async move {
                b.hasta_que(|| async {
                    vueltas.fetch_add(1, Ordering::Relaxed);
                    std::future::pending::<Option<()>>().await
                })
                .await
            })
        };
        tokio::time::sleep(Duration::from_secs(1)).await;
        b.otra_vez();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(vueltas.load(Ordering::Relaxed), 2);
        tokio::time::sleep(VUELTA).await;
        assert!(b.cuenta().vuelve_en.is_some(), "espera");
        b.otra_vez();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(vueltas.load(Ordering::Relaxed), 3);
        assert!(b.cuenta().vuelve_en.is_none(), "pregunta");
        tarea.abort();
        let _ = tarea.await;
        assert!(!b.buscando(), "cancelada, no consta");
    }

    #[tokio::test(start_paused = true)]
    async fn al_minuto_dice_que_no_hay_nadie_y_antes_no() {
        let b = Arc::new(Busqueda::default());
        // Lo que no busca a nadie no lo dice nunca.
        let nunca = tokio::time::timeout(Duration::from_secs(600), b.sin_nadie()).await;
        assert!(nunca.is_err());
        let t0 = Instant::now();
        tokio::select! {
            () = b.sin_nadie() => {}
            _ = b.hasta_que(std::future::pending::<Option<()>>) => {}
        }
        assert_eq!(t0.elapsed(), SIN_NADIE);
    }

    #[test]
    fn unas_direcciones_sueltas_que_no_contestan_no_son_gente() {
        let hay = |conocen, gente, no_contesta| {
            Cuenta {
                conocen,
                gente,
                no_contesta,
                ..Cuenta::default()
            }
            .hay_alguien()
        };
        assert!(!hay(0, 0, 0) && !hay(0, 2, 2));
        assert!(hay(1, 0, 0) && hay(0, 3, 3) && hay(0, 1, 0));
    }

    #[tokio::test]
    async fn se_encuentra_desde_dentro_y_solo_desde_dentro() {
        assert!(Busqueda::de_esta_tarea().is_none());
        let b = Arc::new(Busqueda::desde(
            SystemTime::now() - Duration::from_secs(7200),
        ));
        let suya = b.en(async { Busqueda::de_esta_tarea() }).await;
        assert!(Arc::ptr_eq(&suya.expect("la suya"), &b));
        assert!((7200..7210).contains(&b.cuenta().lleva));
    }
}
