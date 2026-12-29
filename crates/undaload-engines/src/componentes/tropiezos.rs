//! Las piezas que están puestas y no van. Se recuerda cuántas veces han fallado y cuándo toca probar otra vez, también con la app
//! cerrada: sin eso, abrirla veinte veces eran veinte descargas de lo mismo.

use serde::{Deserialize, Serialize};

use super::*;

/// En la carpeta de datos, junto a las piezas.
const ARCHIVO: &str = "piezas-que-no-van.json";
/// Lo que se espera después de cada intento seguido. A partir del último, siempre lo mismo.
const ESPERAS: [u64; 3] = [3_600, 6 * 3_600, 24 * 3_600];
/// La lista de virus cambia cada día: la de mañana puede ir aunque la de hoy no.
const UN_DIA: u64 = 24 * 3_600;

/// Lo que se sabe de una que no va.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Tropiezo {
    veces: usize,
    /// Hasta cuándo no se prueba otra vez, en segundos Unix.
    hasta: u64,
    /// Cuál se ha vuelto a poner desde cero, y cuándo: si esa misma tampoco va, no es que se descargara mal.
    #[serde(default)]
    rehecha: Option<(String, u64)>,
}

#[derive(Debug, Default)]
pub(super) struct Tropiezos(Mutex<Option<HashMap<String, Tropiezo>>>);

impl GestorComponentes {
    /// Mira o cambia lo apuntado. Solo se escribe si cambia.
    fn con_tropiezos<T>(&self, hacer: impl FnOnce(&mut HashMap<String, Tropiezo>) -> T) -> T {
        let ruta = self.carpeta.join(ARCHIVO);
        let mut todos = self
            .tropiezos
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let todos = todos.get_or_insert_with(|| {
            let leido = std::fs::read(&ruta).ok();
            // Si no se entiende se empieza de cero: solo se pierde una espera.
            leido
                .and_then(|l| serde_json::from_slice(&l).ok())
                .unwrap_or_default()
        });
        let antes = todos.clone();
        let hecho = hacer(todos);
        if *todos != antes {
            let fin: Result<()> = if todos.is_empty() {
                std::fs::remove_file(&ruta).map_err(Into::into)
            } else {
                serde_json::to_vec_pretty(todos)
                    .map_err(Into::into)
                    .and_then(|datos| crate::guardado::guardar(&ruta, &datos))
            };
            if let Err(e) = fin {
                undaload_sistema::diario::anotar("piezas", e);
            }
        }
        hecho
    }

    /// Está puesta y no va: dice cuánto se espera hasta probar otra vez.
    pub(super) fn ha_tropezado(&self, componente: Componente) -> Duration {
        self.con_tropiezos(|todos| {
            let suyo = todos.entry(clave(componente)).or_default();
            let espera = ESPERAS[suyo.veces.min(ESPERAS.len() - 1)];
            suyo.veces += 1;
            suyo.hasta = ahora_unix() + espera;
            Duration::from_secs(espera)
        })
    }

    /// Lo que falta para volver a probar una que no iba. Nada si ya toca.
    pub(super) fn espera_su_turno(&self, componente: Componente) -> Option<Duration> {
        let hasta = self.con_tropiezos(|todos| todos.get(&clave(componente)).map(|t| t.hasta))?;
        let queda = hasta.checked_sub(ahora_unix()).filter(|q| *q > 0)?;
        // Con el reloj del Mac cambiado no se queda esperando meses.
        Some(Duration::from_secs(queda.min(UN_DIA)))
    }

    /// Ya va, o la persona pide que se pruebe otra vez desde el principio.
    pub(super) fn olvidar_tropiezo(&self, componente: Componente) {
        self.con_tropiezos(|todos| todos.remove(&clave(componente)));
    }

    /// Se acaba de poner desde cero y tampoco va.
    pub(super) fn apuntar_rehecha(&self, componente: Componente) {
        let cual = self.cual_es(componente);
        self.con_tropiezos(|todos| {
            todos.entry(clave(componente)).or_default().rehecha = Some((cual, ahora_unix()));
        });
    }

    /// ¿Está puesta la misma que ya se descargó entera y tampoco iba? Traerla otra vez no sirve.
    pub(super) fn es_la_rehecha(&self, componente: Componente) -> bool {
        let Some(info) = self.detectar(componente) else {
            return false;
        };
        let cual = self.cual_es(componente);
        let rehecha = self.con_tropiezos(|todos| todos.get(&clave(componente))?.rehecha.clone());
        !info.del_sistema
            && rehecha.is_some_and(|(suya, cuando)| {
                let vale = componente != Componente::Firmas
                    || ahora_unix().saturating_sub(cuando) < UN_DIA;
                suya == cual && vale
            })
    }

    /// La que se pondría ahora: con otra versión se prueba otra vez.
    fn cual_es(&self, componente: Componente) -> String {
        Self::pieza_de(componente)
            .and_then(|p| self.elegida(p))
            .map_or_else(String::new, |e| format!("{} {}", e.version, e.huella()))
    }
}

fn clave(componente: Componente) -> String {
    componente.nombre().to_owned()
}
