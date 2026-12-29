//! De qué va la serie que se ha encontrado: lo que dice la Wikipedia en español, como en la Biblioteca.
//!
//! No se pide en cada búsqueda: solo cuando la cabecera ya dice qué serie es, y se recuerda aunque su ficha caduque.
//! Nadie la espera: su hueco está desde que se pide, y al llegar no se mueve nada. Si no la hay, se quita.
//! Con la búsqueda privada no se pide.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use undaload_engines::guardado;
use undaload_sources::entera::Familia;
use undaload_sources::fichas::detalle;

use super::ObraEntera;
use crate::consultor;
use crate::runtime::Evento;
use crate::state::State;

const PLAZO: Duration = Duration::from_secs(12);
/// Lo que se le guarda el sitio. Si llega después, entra igual.
const CON_SITIO: Duration = Duration::from_secs(4);
const DIA: i64 = 24 * 60 * 60;
/// De qué va una serie no cambia; que nadie lo haya escrito aún, sí.
const DURA: i64 = 180 * DIA;
const DURA_QUE_NO_HAY: i64 = 30 * DIA;
/// Series que se recuerdan.
const CABEN: usize = 150;

/// Lo que se espera a la Wikipedia antes de contarlo con lo que dice la ficha de la serie. Lo primero que se lee se queda.
const PACIENCIA: Duration = Duration::from_millis(2_500);

/// Lo que se lee y su página, que hay que enlazar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contado {
    pub texto: String,
    pub url: String,
    /// Está en inglés porque aquí no se ha podido traducir: a su lado se ofrece.
    #[serde(default)]
    pub en_ingles: bool,
}

impl Contado {
    /// Con qué se recuerda que se ha traducido.
    pub(crate) fn clave(&self) -> String {
        format!("argumento {}", self.url)
    }

    /// Quién lo cuenta.
    pub fn de(&self) -> &'static str {
        if self.url.contains("tvmaze.com/") {
            "TVmaze"
        } else {
            "Wikipedia"
        }
    }
}

/// Cómo va lo de saber de qué trata.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Argumento {
    /// No hay ni se va a pedir: no tiene sitio.
    #[default]
    Nada,
    /// Ha llegado la ficha de una serie. Se pide si lo que se enseña es ella.
    PorPedir,
    /// Se está pidiendo.
    Pidiendo,
    /// No lo hay, o tarda: se quita su sitio.
    Vacio,
    Dicho(Arc<Contado>),
}

impl Argumento {
    /// ¿Está abierto su sitio? Nada si no lo tiene.
    pub(crate) fn abierto(&self) -> Option<bool> {
        match self {
            Self::Nada | Self::PorPedir => None,
            Self::Vacio => Some(false),
            Self::Pidiendo | Self::Dicho(_) => Some(true),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Guardado {
    cuando: i64,
    /// Nada si no lo cuenta nadie.
    contado: Option<Contado>,
    /// Es lo que había a mano: la Wikipedia no contestó, y se le vuelve a preguntar pronto.
    #[serde(default)]
    de_momento: bool,
    /// Se pidió sin guardar las búsquedas: no va al disco tampoco después.
    #[serde(skip)]
    solo_en_memoria: bool,
}

impl Guardado {
    fn vale(&self, ahora: i64) -> bool {
        let dura = if self.de_momento {
            DIA
        } else if self.contado.is_some() {
            DURA
        } else {
            DURA_QUE_NO_HAY
        };
        (0..dura).contains(&(ahora - self.cuando))
    }
}

/// Los que ya se han pedido, por la página de su serie.
#[derive(Debug, Default)]
pub struct Argumentos(Mutex<Dentro>);

#[derive(Debug, Default)]
struct Dentro {
    leidos: bool,
    de: BTreeMap<String, Guardado>,
}

impl Argumentos {
    fn con<T>(
        &self,
        ruta: Option<&Path>,
        que: impl FnOnce(&mut BTreeMap<String, Guardado>) -> T,
    ) -> T {
        let mut dentro = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !dentro.leidos
            && let Some(ruta) = ruta
        {
            dentro.leidos = true;
            let del_disco: BTreeMap<String, Guardado> = std::fs::read(ruta)
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            for (clave, suyo) in del_disco {
                dentro.de.entry(clave).or_insert(suyo);
            }
        }
        que(&mut dentro.de)
    }

    /// Los lee del disco, para tenerlos a mano al ir a pintar.
    pub(super) fn leer(&self, ruta: Option<&Path>) {
        self.con(ruta, |_| ());
    }

    /// Lo que se tiene, y si aún vale. De lo viejo solo sirve lo que cuenta algo.
    fn buscar(
        &self,
        ruta: Option<&Path>,
        serie: &str,
        ahora: i64,
    ) -> Option<(Option<Contado>, bool)> {
        self.con(ruta, |de| {
            let g = de.get(serie)?;
            let vale = g.vale(ahora);
            (vale || g.contado.is_some()).then(|| (g.contado.clone(), vale))
        })
    }

    fn guardar(
        &self,
        ruta: Option<&Path>,
        serie: String,
        contado: Option<Contado>,
        de_momento: bool,
        ahora: i64,
    ) {
        self.con(ruta, |de| {
            de.retain(|_, g| g.contado.is_some() || g.vale(ahora));
            if de.len() >= CABEN
                && let Some(viejo) = de
                    .iter()
                    .min_by_key(|(_, g)| g.cuando)
                    .map(|(c, _)| c.clone())
            {
                de.remove(&viejo);
            }
            de.insert(
                serie,
                Guardado {
                    cuando: ahora,
                    contado,
                    de_momento,
                    solo_en_memoria: ruta.is_none(),
                },
            );
            let van: BTreeMap<_, _> = de.iter().filter(|(_, g)| !g.solo_en_memoria).collect();
            if let Some(ruta) = ruta
                && let Ok(bytes) = serde_json::to_vec(&van)
            {
                // Es una copia de algo público: si no se puede guardar, se vuelve a pedir.
                let _ = guardado::guardar(ruta, &bytes);
            }
        });
    }

    pub(super) fn vaciar(&self) {
        let mut dentro = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *dentro = Dentro {
            leidos: true,
            de: BTreeMap::new(),
        };
    }
}

/// Lo que hace falta para contar de qué va una serie.
struct DeQuien {
    nombre: String,
    /// Su página en `TVmaze`.
    pagina: String,
    estreno: Option<u16>,
    /// Lo que dice allí, en inglés.
    cuenta: String,
    /// Se puede preguntar a la Wikipedia: está en español, y con la app en otro idioma no se entendería.
    fuera: bool,
}

/// Pone en la obra de qué va y, si aún no se sabe y es una serie, lo pide.
pub(crate) fn poner(s: &mut State, obra: &mut ObraEntera) {
    let Some(b) = s.busqueda.as_ref().filter(|b| b.id == obra.busqueda) else {
        return;
    };
    if obra.orden.familia != Familia::Serie {
        return;
    }
    if b.argumento == Argumento::PorPedir && !b.fichando && obra.sirve() {
        let fuera = !b.privada
            && !s.preferencias.privada
            && s.preferencias.datos_publicos
            && undaload_idioma::en_espanol();
        let serie = b.ficha.as_ref().and_then(|f| f.serie.as_ref());
        let suya = serie.map(|x| DeQuien {
            nombre: x.nombre.clone(),
            pagina: x.url.clone(),
            estreno: x.estreno,
            cuenta: x.cuenta.clone(),
            fuera,
        });
        // Lo que dice su ficha ya está aquí: traducirlo no pregunta nada a nadie.
        let va = match suya.filter(|q| q.fuera || !q.cuenta.is_empty()) {
            Some(suya) => pedir(s, obra.busqueda, suya),
            None => Argumento::Nada,
        };
        if let Some(b) = &mut s.busqueda {
            b.argumento = va;
        }
    }
    if let Some(b) = &s.busqueda {
        obra.argumento = b.argumento.clone();
    }
}

fn pedir(s: &State, id: u64, q: DeQuien) -> Argumento {
    let idioma = undaload_idioma::actual();
    if idioma == undaload_idioma::Idioma::Ingles {
        return Argumento::Dicho(Arc::new(Contado {
            texto: q.cuenta,
            url: q.pagina,
            en_ingles: false,
        }));
    }
    let archivo = s.entorno.fichas();
    let ahora = consultor::ahora();
    // En español se guarda por su página, como siempre; en otro idioma es otro texto.
    let clave = if undaload_idioma::en_espanol() {
        q.pagina.clone()
    } else {
        format!("{} {}", q.pagina, idioma.id())
    };
    // Lo del disco se leyó al pedir la ficha: aquí no se toca.
    let guardado = archivo.argumentos.buscar(None, &clave, ahora);
    let vieja = match guardado {
        Some((ya, true)) => {
            return ya.map_or(Argumento::Nada, |c| Argumento::Dicho(Arc::new(c)));
        }
        Some((vieja, false)) => vieja,
        None => None,
    };
    let a_la_vista = vieja.clone();
    let privada = s.preferencias.privada;
    let ruta = (s.preferencias.recordar_busquedas && !privada)
        .then(|| s.entorno.junto_a_ajustes(super::fichas::DE_QUE_VAN))
        .flatten();
    let (infra, buzon) = (s.entorno.infra(), s.entorno.buzon());
    let programa = crate::lengua::programa(s);
    let modelo = crate::lengua::ModeloAMano::de(s);
    let a = if undaload_idioma::en_espanol() {
        "es"
    } else {
        "zh"
    };
    let hay_vieja = vieja.is_some();
    // Si su ficha lo cuenta y no se ha podido traducir, otro día sí: que no lo hay no se apunta.
    let nada_mas = q.cuenta.is_empty();
    s.entorno.lanzar(async move {
        let fuera = async {
            if !q.fuera {
                return Some(None);
            }
            let red = infra.transporte_de_obras()?;
            let pregunta = detalle::argumento(red.as_ref(), &q.nombre, q.estreno);
            let dicho = tokio::time::timeout(PLAZO, pregunta).await.ok()?.ok()?;
            Some(dicho.map(|(texto, url)| Contado {
                texto,
                url,
                en_ingles: false,
            }))
        };
        // Ya traducido: no se enseña en inglés para cambiarlo después.
        let a_mano = async {
            // Con uno viejo a la vista no hace falta.
            if hay_vieja || q.cuenta.is_empty() {
                return None;
            }
            let traducido = en_su_idioma(programa.as_ref(), modelo.as_ref(), &q.cuenta, a).await;
            Some(Contado {
                en_ingles: traducido.is_none(),
                texto: traducido.unwrap_or_else(|| q.cuenta.clone()),
                url: q.pagina.clone(),
            })
        };
        let quita = || {
            if !hay_vieja {
                buzon.enviar(Evento::Argumento(id, None));
            }
        };
        let averigua = el_mejor(PACIENCIA, fuera, a_mano, |c: &Contado| {
            // Lo que ya se leía no se quita porque ahora llegue otro.
            if !hay_vieja {
                buzon.enviar(Evento::Argumento(id, Some(c.clone())));
            }
        });
        let (contado, de_momento) = con_sitio(CON_SITIO, averigua, quita).await;
        // Mañana puede haber con qué traducirlo.
        let de_momento = de_momento || contado.as_ref().is_some_and(|c| c.en_ingles);
        if !hay_vieja && contado.is_none() {
            buzon.enviar(Evento::Argumento(id, None));
        }
        // Lo que no se ha podido saber no se apunta: la próxima vez puede llegar.
        if contado.is_some() || !de_momento && nada_mas {
            let contado = contado.or(vieja);
            let _ = tokio::task::spawn_blocking(move || {
                archivo
                    .argumentos
                    .guardar(ruta.as_deref(), clave, contado, de_momento, ahora);
            })
            .await;
        }
    });
    a_la_vista.map_or(Argumento::Pidiendo, |c| Argumento::Dicho(Arc::new(c)))
}

/// Lo traduce macOS si ya tiene ese idioma y, si no, el modelo de la persona. Nada, si ninguno puede.
async fn en_su_idioma(
    programa: Option<&undaload_engines::lengua::Lengua>,
    modelo: Option<&crate::lengua::ModeloAMano>,
    texto: &str,
    a: &str,
) -> Option<String> {
    use undaload_brain::traducido::{self, Lengua};
    if let Some(programa) = programa {
        match programa.traducir(texto, a, Some("en")).await {
            Ok(t) => return Some(t.texto),
            Err(no) => {
                undaload_sistema::diario::anotar("fichas", format!("sin traducir: {no:?}"));
            }
        }
    }
    let config = modelo?.libre().await?;
    let a = if a == "zh" {
        Lengua::Chino
    } else {
        Lengua::Espanol
    };
    match traducido::traducir(&config, texto, a).await {
        Ok(dicho) => dicho,
        Err(e) => {
            undaload_sistema::diario::anotar("fichas", format!("el modelo no lo traduce: {e}"));
            None
        }
    }
}

/// Lo que se cuenta: lo de fuera si llega en `paciencia` y, si no, lo que hay a mano. Se enseña el primero que haya, y ese se
/// queda; lo de fuera, aunque llegue tarde, es lo que se guarda. De fuera, nada es que no contestan y nada dentro, que no lo
/// tienen. Dice también si lo que vuelve es solo de momento.
async fn el_mejor<T: Clone>(
    paciencia: Duration,
    fuera: impl Future<Output = Option<Option<T>>>,
    a_mano: impl Future<Output = Option<T>>,
    ensenar: impl Fn(&T),
) -> (Option<T>, bool) {
    let mut fuera = std::pin::pin!(fuera);
    let pronto = tokio::time::timeout(paciencia, &mut fuera).await;
    if let Ok(Some(Some(suyo))) = &pronto {
        ensenar(suyo);
        return (Some(suyo.clone()), false);
    }
    let a_mano = a_mano.await;
    if let Some(suyo) = &a_mano {
        ensenar(suyo);
    }
    let de_fuera = match pronto {
        Ok(dicho) => dicho,
        Err(_) => fuera.await,
    };
    match de_fuera {
        Some(Some(suyo)) => {
            if a_mano.is_none() {
                ensenar(&suyo);
            }
            (Some(suyo), false)
        }
        // Han contestado, y no lo tienen.
        Some(None) => (a_mano, false),
        None => (a_mano, true),
    }
}

/// Lo que contesta la pregunta. Si pasa `espera` sin que llegue, avisa con `quita` y sigue esperándola.
async fn con_sitio<T>(
    espera: Duration,
    pregunta: impl Future<Output = T>,
    quita: impl FnOnce(),
) -> T {
    let mut pregunta = std::pin::pin!(pregunta);
    if let Ok(a_tiempo) = tokio::time::timeout(espera, &mut pregunta).await {
        return a_tiempo;
    }
    quita();
    pregunta.await
}

/// Llega, o que no lo hay.
pub(crate) fn recibir(s: &mut State, id: u64, contado: Option<Contado>) {
    let Some(b) = s.busqueda.as_mut().filter(|b| b.id == id) else {
        return;
    };
    b.argumento = contado.map_or(Argumento::Vacio, |c| Argumento::Dicho(Arc::new(c)));
    s.marcar_reordenar();
}

#[cfg(test)]
mod pruebas {
    use super::*;

    impl Argumentos {
        /// Lo que ha contado la Wikipedia, o que no lo tiene.
        fn apuntar(
            &self,
            ruta: Option<&Path>,
            serie: String,
            contado: Option<Contado>,
            ahora: i64,
        ) {
            self.guardar(ruta, serie, contado, false, ahora);
        }
    }

    const SILO: &str = "https://www.tvmaze.com/shows/7/silo";

    fn contado() -> Contado {
        Contado {
            texto: "Va de un silo.".to_owned(),
            url: "https://es.wikipedia.org/wiki/Silo".to_owned(),
            en_ingles: false,
        }
    }

    /// Si la Wikipedia no lo cuenta o tarda, se lee lo de su ficha, y no se cambia por otro a medio leer.
    #[tokio::test]
    async fn se_cuenta_con_lo_que_haya_y_no_se_cambia_a_medio_leer() {
        use std::cell::RefCell;
        let poco = Duration::from_millis(30);
        let casos = [
            // Lo que contesta fuera, lo que tarda, lo que hay a mano; lo que se enseña, lo que se guarda y si es de momento.
            (
                Some(Some("wiki")),
                0,
                Some("ficha"),
                vec!["wiki"],
                (Some("wiki"), false),
            ),
            (
                Some(None),
                0,
                Some("ficha"),
                vec!["ficha"],
                (Some("ficha"), false),
            ),
            (None, 0, Some("ficha"), vec!["ficha"], (Some("ficha"), true)),
            (
                Some(Some("wiki")),
                90,
                Some("ficha"),
                vec!["ficha"],
                (Some("wiki"), false),
            ),
            (
                Some(Some("wiki")),
                90,
                None,
                vec!["wiki"],
                (Some("wiki"), false),
            ),
            (None, 0, None, vec![], (None, true)),
            (Some(None), 0, None, vec![], (None, false)),
        ];
        for (fuera, tarda, a_mano, se_ensena, queda) in casos {
            let ensenado = RefCell::new(Vec::new());
            let pregunta = async {
                tokio::time::sleep(Duration::from_millis(tarda)).await;
                fuera
            };
            let fin = el_mejor(poco, pregunta, async { a_mano }, |c: &&str| {
                ensenado.borrow_mut().push(*c);
            });
            assert_eq!(fin.await, queda, "{fuera:?} a los {tarda} y {a_mano:?}");
            assert_eq!(*ensenado.borrow(), se_ensena, "{fuera:?} a los {tarda}");
        }
    }

    /// El sitio no se guarda más de cuatro segundos, y lo que llega después no se pierde.
    #[tokio::test]
    async fn lo_que_tarda_pierde_el_sitio_y_entra_igual() {
        let tras = |ms: u64| async move {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            "va de un silo"
        };
        let quitado = std::cell::Cell::new(0);
        let quita = || quitado.set(quitado.get() + 1);
        let un_rato = Duration::from_millis(40);
        assert_eq!(con_sitio(un_rato, tras(0), quita).await, "va de un silo");
        assert_eq!(quitado.get(), 0);
        assert_eq!(con_sitio(un_rato, tras(120), quita).await, "va de un silo");
        assert_eq!(quitado.get(), 1);
        assert!(CON_SITIO <= Duration::from_secs(4));
    }

    #[test]
    fn se_recuerda_medio_ano_y_que_no_lo_hay_un_mes() {
        let carpeta =
            std::env::temp_dir().join(format!("undaload-argumentos-{}", std::process::id()));
        std::fs::create_dir_all(&carpeta).expect("carpeta");
        let ruta = carpeta.join("argumentos.json");
        let uno = Argumentos::default();
        uno.apuntar(None, "en privado".into(), Some(contado()), 0);
        uno.apuntar(Some(&ruta), SILO.into(), Some(contado()), 0);
        uno.apuntar(Some(&ruta), "otra".into(), None, 0);
        // Otra sesión, que ya había apuntado algo antes de leer el disco.
        let otro = Argumentos::default();
        otro.apuntar(None, "nueva".into(), None, 0);
        otro.leer(Some(&ruta));
        let tenido = Some(contado());
        assert_eq!(
            otro.buscar(None, SILO, 100 * DIA),
            Some((tenido.clone(), true))
        );
        // Viejo, se sigue leyendo mientras se pide otro.
        assert_eq!(otro.buscar(None, SILO, 181 * DIA), Some((tenido, false)));
        assert_eq!(otro.buscar(None, "otra", 20 * DIA), Some((None, true)));
        assert_eq!(otro.buscar(None, "otra", 31 * DIA), None);
        assert_eq!(otro.buscar(None, "nueva", DIA), Some((None, true)));
        assert_eq!(
            otro.buscar(None, "en privado", DIA),
            None,
            "sin guardar las búsquedas no va al disco"
        );
        otro.vaciar();
        assert_eq!(otro.buscar(Some(&ruta), SILO, DIA), None);
        std::fs::remove_dir_all(&carpeta).expect("se limpia");
    }

    fn con_ficha() -> State {
        let mut s = State::default();
        let (_, montar) = crate::escenas::ESCENAS
            .iter()
            .find(|(n, _)| *n == "obra-serie")
            .expect("hay escena");
        montar(&mut s);
        let serie = s
            .busqueda
            .as_ref()
            .and_then(|b| b.ficha.as_ref()?.serie.clone());
        s.entorno.fichas().argumentos.apuntar(
            None,
            serie.expect("es una serie").url,
            Some(contado()),
            consultor::ahora(),
        );
        s.busqueda.as_mut().expect("hay búsqueda").argumento = Argumento::PorPedir;
        s
    }

    fn sale(s: &State) -> Argumento {
        s.entera.as_ref().expect("hay obra").argumento.clone()
    }

    #[test]
    fn lo_que_ya_se_sabe_sale_sin_preguntar_y_en_privado_no_hay_nada() {
        let mut s = con_ficha();
        s.reordenar();
        assert_eq!(sale(&s), Argumento::Dicho(Arc::new(contado())));

        for quitar in [
            |s: &mut State| s.preferencias.privada = true,
            |s: &mut State| s.busqueda.as_mut().expect("hay búsqueda").privada = true,
            |s: &mut State| s.preferencias.datos_publicos = false,
        ] {
            let mut s = con_ficha();
            quitar(&mut s);
            s.reordenar();
            assert_eq!(sale(&s), Argumento::Nada);
        }
        let mut s = con_ficha();
        undaload_idioma::con(undaload_idioma::Idioma::Ingles, || s.reordenar());
        assert_eq!(sale(&s), Argumento::Nada, "está en español");
        // Pero lo que dice su ficha está en inglés, y así se lee en el acto.
        let mut s = con_ficha();
        let b = s.busqueda.as_mut().expect("hay búsqueda");
        let ficha = Arc::make_mut(b.ficha.as_mut().expect("ficha"));
        ficha.serie.as_mut().expect("serie").cuenta = "It is about a silo.".to_owned();
        undaload_idioma::con(undaload_idioma::Idioma::Ingles, || s.reordenar());
        let Argumento::Dicho(c) = sale(&s) else {
            panic!("se sabe");
        };
        assert_eq!(
            (c.texto.as_str(), c.de()),
            ("It is about a silo.", "TVmaze")
        );
    }

    #[test]
    fn el_de_otra_busqueda_no_cambia_esta() {
        let mut s = con_ficha();
        s.reordenar();
        recibir(&mut s, 99, None);
        assert_eq!(
            s.busqueda.as_ref().expect("hay búsqueda").argumento,
            Argumento::Dicho(Arc::new(contado()))
        );
        recibir(&mut s, 1, None);
        s.reordenar();
        assert_eq!(sale(&s), Argumento::Vacio, "no lo hay");
    }
}
