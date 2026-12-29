//! Una vecindad con su carpeta, en la interfaz de este Mac.
#![allow(dead_code, reason = "cada archivo de pruebas usa lo suyo")]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::mpsc::UnboundedReceiver;
use undaload_casa::vecindad::{
    Conocido, Estado, Foto, Llegado, LoSuyo, Marcha, Opciones, Paso, Peticion, Traslado, Vecindad,
};
use undaload_casa::{Huella, Identidad, Red};
use undaload_engines::store::Store;

const PLAZO: Duration = Duration::from_secs(30);

pub struct Casa {
    pub casa: Vecindad,
    pub raiz: PathBuf,
    llegan: UnboundedReceiver<Llegado>,
    guardados: Arc<Mutex<Vec<Conocido>>>,
    /// Lo que recuerda ese Mac.
    pub base: Store,
}

impl Casa {
    pub fn nueva(alias: &str) -> Self {
        static CUANTAS: AtomicU16 = AtomicU16::new(0);
        let n = CUANTAS.fetch_add(1, Ordering::Relaxed);
        let raiz = std::env::temp_dir().join(format!("undaload-casa-{}-{n}", std::process::id()));
        std::fs::create_dir_all(raiz.join("llegada")).unwrap();
        let guardados = Arc::new(Mutex::new(Vec::new()));
        let base = Store::en_memoria().unwrap();
        let (suyos, llegada) = (guardados.clone(), raiz.join("llegada"));
        let (casa, llegan) = Vecindad::nueva(Opciones {
            identidad: Identidad::nueva().unwrap(),
            alias: alias.to_owned(),
            llegada: Box::new(move || llegada.clone()),
            conocidos: Vec::new(),
            guardar: Box::new(move |todos| *suyos.lock().unwrap() = todos),
            puerto: Some(0),
            suyo: Some(LoSuyo {
                base: base.clone(),
                ha_cambiado: Box::new(|| {}),
            }),
        });
        casa.encender_en(vec![Red::propia()]);
        Self {
            casa,
            raiz,
            llegan,
            guardados,
            base,
        }
    }

    pub fn dentro(&self, nombre: &str) -> PathBuf {
        self.raiz.join(nombre)
    }

    pub fn llegada(&self) -> PathBuf {
        self.raiz.join("llegada")
    }

    pub fn foto(&self) -> Foto {
        self.casa.mirar().borrow().clone()
    }

    pub fn puerto(&self) -> u16 {
        match self.foto().estado {
            Estado::Encendida(donde) => donde[0].1,
            otro => panic!("{otro:?}"),
        }
    }

    pub fn guardados(&self) -> Vec<Conocido> {
        self.guardados.lock().unwrap().clone()
    }

    pub async fn llamar(&self, a: &Self) -> Huella {
        let donde = format!("127.0.0.1:{}", a.puerto());
        self.casa.llamar(&donde).await.unwrap()
    }

    /// Se fía de otro como lo haría la persona: diciendo que siempre.
    pub async fn fiarse(&self, de: &Self) {
        let yo = de.llamar(self).await;
        let suya = de.casa.clone();
        let dice = tokio::spawn(async move { suya.decir(yo, "hola").await });
        let p = self.peticion().await;
        self.casa
            .responder(p.id, undaload_casa::vecindad::Respuesta::Siempre);
        dice.await.unwrap().unwrap();
    }

    pub async fn peticion(&self) -> Peticion {
        esperar(|| !self.foto().peticiones.is_empty()).await;
        self.foto().peticiones.remove(0)
    }

    pub async fn llegado(&mut self) -> Llegado {
        let llega = tokio::time::timeout(PLAZO, self.llegan.recv()).await;
        llega.expect("no ha llegado nada").unwrap()
    }

    pub async fn acaba(&self, id: u64) -> Traslado {
        let suyo = || self.foto().traslados.into_iter().find(|t| t.id == id);
        let acabado = || suyo().filter(|t| matches!(t.marcha, Marcha::Hecho | Marcha::Fallo(_)));
        esperar(|| acabado().is_some()).await;
        acabado().unwrap()
    }
}

impl Drop for Casa {
    fn drop(&mut self) {
        self.casa.apagar();
        let _ = std::fs::remove_dir_all(&self.raiz);
    }
}

pub async fn esperar(mut que: impl FnMut() -> bool) {
    let hasta = tokio::time::Instant::now() + PLAZO;
    while !que() {
        assert!(tokio::time::Instant::now() < hasta, "no ha pasado a tiempo");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Los empareja como la persona: el número de uno, escrito en el otro, y confirmado en el primero.
pub async fn emparejar(uno: &Casa, otro: &Casa) {
    let a = uno.llamar(otro).await;
    let casa = uno.casa.clone();
    let fin = tokio::spawn(async move { casa.emparejar(&a).await });
    let paso = |c: &Casa| c.foto().pareja.map(|p| p.paso);
    esperar(|| {
        matches!(paso(uno), Some(Paso::Ensena { .. }))
            && matches!(paso(otro), Some(Paso::Escribe { .. }))
    })
    .await;
    let Some(Paso::Ensena { numero, .. }) = paso(uno) else {
        panic!("enseña el número")
    };
    assert!(otro.casa.escribir_numero(numero.cifras()));
    esperar(|| paso(uno) == Some(Paso::Confirma)).await;
    uno.casa.confirmar_pareja();
    fin.await.unwrap().unwrap();
    esperar(|| otro.guardados().iter().any(|c| c.comprobado)).await;
}

/// Emparejados y diciendo los dos que el otro es suyo.
pub async fn mios(uno: &Casa, otro: &Casa) {
    emparejar(uno, otro).await;
    assert!(uno.casa.es_mio(&otro.casa.huella(), true));
    assert!(otro.casa.es_mio(&uno.casa.huella(), true));
}

/// Un rato en el que algo que no tiene que pasar podría haber pasado.
pub async fn un_rato() {
    tokio::time::sleep(Duration::from_millis(1_200)).await;
}

pub fn contenido(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 7 % 251) as u8).collect()
}

pub mod prueba {
    use super::Path;

    pub fn en_cuarentena(ruta: &Path) -> bool {
        let sale = std::process::Command::new("/usr/bin/xattr")
            .arg(ruta)
            .output()
            .unwrap();
        String::from_utf8_lossy(&sale.stdout).contains("com.apple.quarantine")
    }
}
