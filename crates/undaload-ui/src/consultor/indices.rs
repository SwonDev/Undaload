//! Los catálogos que se bajan enteros para buscar en ellos: cuáles son, y cómo se ponen al día sin que nadie los espere.
//!
//! Se renuevan de uno en uno, con el Mac enchufado, sin nadie delante y sin gastar datos contados. En una búsqueda
//! privada no se baja ninguno: sería pasarlo por Tor sin que nadie lo haya pedido.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use undaload_engines::componentes::GestorComponentes;
use undaload_sources::android;
use undaload_sources::source::SourceKind;

use super::InfraRed;
use crate::state::State;

/// Un catálogo que se guarda tal como llega.
pub(crate) struct Crudo {
    pub(super) kind: SourceKind,
    /// Su carpeta.
    pub(super) clave: &'static str,
    pub(super) base: &'static str,
    pub(super) ruta: &'static str,
    /// Lo que ocupa como mucho, en bytes.
    pub(super) tope: usize,
}

const MEGA: usize = 1024 * 1024;
const FPB: &str = "https://raw.githubusercontent.com/EbookFoundation/free-programming-books/main";

pub(super) static FPB_LIBROS: Crudo = Crudo {
    kind: SourceKind::FreeProgrammingBooks,
    clave: "free-programming-books-libros",
    base: FPB,
    ruta: "/books/free-programming-books-langs.md",
    tope: 2 * MEGA,
};
/// Los que hay en otros idiomas van en su lista: solo se pide la del que se busca.
pub(super) static FPB_LIBROS_ES: Crudo = Crudo {
    kind: SourceKind::FreeProgrammingBooks,
    clave: "free-programming-books-libros-es",
    base: FPB,
    ruta: "/books/free-programming-books-es.md",
    tope: 2 * MEGA,
};
pub(super) static FPB_LIBROS_ZH: Crudo = Crudo {
    kind: SourceKind::FreeProgrammingBooks,
    clave: "free-programming-books-libros-zh",
    base: FPB,
    ruta: "/books/free-programming-books-zh.md",
    tope: 2 * MEGA,
};
pub(super) static FPB_CURSOS_EN: Crudo = Crudo {
    kind: SourceKind::FreeProgrammingBooks,
    clave: "free-programming-books-cursos-en",
    base: FPB,
    ruta: "/courses/free-courses-en.md",
    tope: 2 * MEGA,
};
pub(super) static FPB_CURSOS_ES: Crudo = Crudo {
    kind: SourceKind::FreeProgrammingBooks,
    clave: "free-programming-books-cursos-es",
    base: FPB,
    ruta: "/courses/free-courses-es.md",
    tope: 2 * MEGA,
};
pub(super) static OPENSTAX: Crudo = Crudo {
    kind: SourceKind::OpenStax,
    clave: "openstax-libros",
    base: "https://openstax.org",
    ruta: "/apps/cms/api/v2/pages/30/",
    tope: 2 * MEGA,
};

/// Lo que se espera desde que se abre la app: que antes acabe lo que se ve.
const AL_ABRIR: Duration = Duration::from_secs(3 * 60);
/// Entre uno y otro.
const RESPIRO: Duration = Duration::from_secs(20);
/// Con alguien delante o sin enchufe, cada cuánto se vuelve a mirar. Solo mientras falte alguno.
const OTRO_RATO: Duration = Duration::from_secs(5 * 60);
/// Con todos al día.
const TODO_AL_DIA: Duration = Duration::from_secs(3 * 60 * 60);
const UN_DIA: Duration = Duration::from_secs(24 * 60 * 60);
/// Megas que se bajan en un día, como mucho, también si algo falla y se repite.
const TOPE_DEL_DIA: u32 = 60;

#[derive(Clone, Copy)]
enum Indice {
    Crudo(&'static Crudo),
    Casks,
    Gutenberg,
    Android(&'static android::Repositorio),
}

/// Los ligeros, delante: con el tope gastado se quedan sin renovar los que más pesan.
const TODOS: [Indice; 8] = [
    Indice::Crudo(&FPB_LIBROS),
    Indice::Crudo(&FPB_CURSOS_EN),
    Indice::Crudo(&FPB_CURSOS_ES),
    Indice::Crudo(&OPENSTAX),
    Indice::Casks,
    Indice::Android(&android::REPOSITORIOS[1]),
    Indice::Gutenberg,
    Indice::Android(&android::REPOSITORIOS[0]),
];

impl Indice {
    /// Dónde está el que se tiene. Nada, si no se guardan.
    fn archivo(self, infra: &InfraRed) -> Option<PathBuf> {
        match self {
            Self::Crudo(c) => infra.archivo_crudo(c),
            Self::Casks => infra.archivo_de_los_casks(),
            Self::Gutenberg => {
                let suyos = infra.catalogos.as_ref()?;
                Some(suyos.join(SourceKind::Gutenberg.id()).join("catalogo"))
            }
            Self::Android(r) => Some(infra.carpeta_de_android(r)?.join("index.json")),
        }
    }

    /// Megas que pasan por la red, medidos el 26 de diciembre de 2026 y con holgura.
    fn pesa(self) -> u32 {
        match self {
            Self::Crudo(_) => 1,
            Self::Casks => 3,
            Self::Gutenberg => 6,
            Self::Android(r) if r.fuente == SourceKind::Fdroid => 25,
            Self::Android(_) => 5,
        }
    }

    /// Cada cuánto se renueva: los que pesan, menos.
    fn dura(self) -> Duration {
        match self {
            Self::Gutenberg => 7 * UN_DIA,
            Self::Android(r) if r.fuente == SourceKind::Fdroid => 3 * UN_DIA,
            _ => UN_DIA,
        }
    }

    fn al_dia(self, infra: &InfraRed) -> bool {
        self.archivo(infra).is_none_or(|donde| {
            std::fs::metadata(donde)
                .and_then(|m| m.modified())
                .is_ok_and(|cuando| cuando.elapsed().is_ok_and(|d| d < self.dura()))
        })
    }

    /// Lo deja en el disco, y nada en la memoria: puede que hoy no se busque en él.
    async fn renovar(self, infra: &InfraRed) -> Result<(), String> {
        let donde = self.archivo(infra);
        match self {
            Self::Crudo(c) => {
                let cliente = infra.cliente_crudo(c);
                super::bajar_crudo(c.kind, cliente, c.ruta.to_owned(), donde)
                    .await
                    .map(drop)
            }
            Self::Casks => super::bajar_casks(infra.cliente_de_los_casks(), donde)
                .await
                .map(drop),
            Self::Gutenberg => {
                let Some(donde) = donde else { return Ok(()) };
                super::renovar_gutenberg(infra.cliente_de_gutenberg(), donde)
                    .await
                    .map(drop)
            }
            Self::Android(r) => {
                let carpeta = infra.carpeta_de_android(r);
                super::bajar_indice(infra.cliente_de_android(r), carpeta, r)
                    .await
                    .map(drop)
            }
        }
    }
}

/// Lo bajado hoy.
struct Gasto {
    desde: Instant,
    megas: u32,
}

impl Gasto {
    fn nuevo() -> Self {
        Self {
            desde: Instant::now(),
            megas: 0,
        }
    }

    /// ¿Cabe hoy? Si cabe queda apuntado, llegue o no: lo que se corta a medias también ha pesado.
    fn cabe(&mut self, megas: u32) -> bool {
        if self.desde.elapsed() >= UN_DIA {
            *self = Self::nuevo();
        }
        let cabe = self.megas + megas <= TOPE_DEL_DIA;
        if cabe {
            self.megas += megas;
        }
        cabe
    }
}

/// Los tiene al día sin que nadie los espere.
pub(crate) fn empezar(s: &State) {
    let infra = s.entorno.infra.clone();
    if infra.catalogos.is_none() {
        return;
    }
    let componentes = s.entorno.componentes().cloned();
    s.entorno.lanzar(async move {
        tokio::time::sleep(AL_ABRIR).await;
        let (mut gasto, mut fallados) = (Gasto::nuevo(), Vec::new());
        loop {
            // En una búsqueda privada no se baja nada, dure lo que dure.
            infra.sin_privada().await;
            let falta = |i: &usize| !fallados.contains(i) && !TODOS[*i].al_dia(&infra);
            let Some(cual) = (0..TODOS.len()).find(falta) else {
                // Los que no han podido ser se vuelven a intentar entonces.
                fallados.clear();
                tokio::time::sleep(TODO_AL_DIA).await;
                continue;
            };
            if !es_buen_momento(&infra, componentes.clone()).await {
                tokio::time::sleep(OTRO_RATO).await;
                continue;
            }
            let suyo = TODOS[cual];
            if !gasto.cabe(suyo.pesa()) {
                fallados.push(cual);
                continue;
            }
            if let Err(motivo) = suyo.renovar(&infra).await {
                undaload_sistema::diario::anotar("fuentes", motivo);
                fallados.push(cual);
            }
            // No hay nadie delante, así que nadie busca: lo que haya quedado de bajarlo no hace falta.
            let suya = infra.clone();
            let _ = tokio::task::spawn_blocking(move || suya.soltar_lo_de_buscar()).await;
            tokio::time::sleep(RESPIRO).await;
        }
    });
}

/// ¿Está el Mac enchufado, quieto y en una red que no cuenta los datos?
async fn es_buen_momento(infra: &Arc<InfraRed>, componentes: Option<GestorComponentes>) -> bool {
    if infra.privada.load(Ordering::Acquire) || crate::fuera::hay_alguien() {
        return false;
    }
    // Preguntar por la corriente abre un programa.
    tokio::task::spawn_blocking(move || {
        undaload_engines::componentes::leer_energia().enchufado
            && componentes.is_none_or(|c| c.motivo_de_espera().is_none())
    })
    .await
    .unwrap_or(false)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_dia_no_se_pasa_del_tope_ni_repitiendo_lo_que_falla() {
        let todo: u32 = TODOS.iter().map(|i| i.pesa()).sum();
        assert!(todo <= TOPE_DEL_DIA, "{todo}: no cabrían ni una vez");
        let mut gasto = Gasto::nuevo();
        let mut megas = 0;
        for _ in 0..50 {
            for i in TODOS {
                if gasto.cabe(i.pesa()) {
                    megas += i.pesa();
                }
            }
        }
        assert!(megas <= TOPE_DEL_DIA, "{megas}");
    }

    #[test]
    fn toca_el_que_falta_y_el_que_ya_tiene_sus_dias() {
        let base = std::env::temp_dir().join(format!("undaload-al-dia-{}", std::process::id()));
        let infra = InfraRed::nueva().con_indices(base.join("android"));
        assert!(TODOS.iter().all(|i| !i.al_dia(&infra)));
        for i in TODOS {
            let donde = i.archivo(&infra).expect("se guarda");
            std::fs::create_dir_all(donde.parent().expect("carpeta")).expect("se crea");
            std::fs::write(&donde, b"x").expect("se escribe");
            assert!(i.al_dia(&infra));
            let cuando = std::time::SystemTime::now() - i.dura() - Duration::from_secs(60);
            std::fs::File::options()
                .write(true)
                .open(&donde)
                .and_then(|a| a.set_modified(cuando))
                .expect("se le cambia la fecha");
            assert!(!i.al_dia(&infra));
        }
        std::fs::remove_dir_all(base).expect("limpieza temporal");
        // Quien no guarda ninguno no tiene nada que renovar.
        assert!(TODOS.iter().all(|i| i.al_dia(&InfraRed::nueva())));
    }

    /// En privado se queda quieto hasta que se deja, la apague la persona o la deshaga la app.
    #[tokio::test]
    async fn en_privado_se_espera_al_cambio_y_no_al_reloj() {
        let infra = InfraRed::nueva();
        infra.sin_privada().await;
        let mut mira = std::task::Context::from_waker(std::task::Waker::noop());
        let apagar: [&dyn Fn(); 1] = [&|| infra.privada(false)];
        for deja in apagar {
            infra.privada(true);
            let mut espera = std::pin::pin!(infra.sin_privada());
            for _ in 0..3 {
                assert!(espera.as_mut().poll(&mut mira).is_pending());
                // Encenderla otra vez no es dejarla.
                infra.privada(true);
            }
            deja();
            assert!(espera.as_mut().poll(&mut mira).is_ready());
        }
    }
}
