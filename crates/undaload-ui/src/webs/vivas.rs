//! Lo que se sabe de cada fuente de la persona mientras la app está abierta: cómo va, con qué se entra en ella y qué
//! carpetas se han leído. Nada de esto se guarda en los ajustes; los secretos van al Llavero.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use undaload_cuenta::Sesion;
use undaload_engines::directa::{Accesos, Credencial};
use undaload_engines::manager::EngineManager;
use undaload_sources::net::Propias;
use undaload_sources::propio::carpetas::{Entrada, Memoria};
use undaload_sources::propio::{Buscador, NoVale};

use super::casa::Casa;

/// Cómo va una fuente de la persona.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Estado {
    #[default]
    Bien,
    /// No enseña nada sin una cuenta, y no se ha entrado.
    PideEntrar,
    /// Se había entrado y ya no vale.
    Caducada,
    Arreglandose,
    /// Dice que se ha mudado a esa dirección, y es de otro dominio: falta que la persona diga que sí.
    SeMuda(String),
    /// Ha dejado de dar resultados y no se ha sabido arreglar. Por qué, dicho para la persona.
    Rota(String),
}

/// Con qué se entra en una fuente. Al Llavero va entero; a los registros, nunca.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Secreto {
    /// Lo que dejó la web al entrar.
    Sesion(Sesion),
    /// Una clave de las que van en la dirección, con su nombre.
    Parametro(String, String),
    /// Usuario y contraseña, como los guarda [`Credencial`].
    Usuario(String),
}

impl std::fmt::Debug for Secreto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secreto(…)")
    }
}

/// Con qué nombre está en el Llavero.
pub(crate) fn en_el_llavero(id: &str) -> String {
    format!("fuente:{id}")
}

fn origen_de(url: &str) -> Option<String> {
    let origen = reqwest::Url::parse(url).ok()?.origin();
    origen.is_tuple().then(|| origen.ascii_serialization())
}

fn ahora() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Un secreto y para quién es. Va junto también en el Llavero: así ninguna web ni ninguna definición guardada puede decir que
/// es para otro sitio.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Acceso {
    /// Dónde se ha entrado, y dónde se busca.
    urls: Vec<String>,
    secreto: Secreto,
}

impl Acceso {
    pub(crate) fn nuevo(url: &str, secreto: Secreto) -> Self {
        Self {
            urls: vec![url.to_owned()],
            secreto,
        }
    }

    /// También se busca en esta, que es de la misma web.
    pub(crate) fn tambien(mut self, url: &str) -> Self {
        if !self.urls.iter().any(|u| u == url) {
            self.urls.push(url.to_owned());
        }
        self
    }

    /// Lo que se le manda a ese servidor, y a ninguno más. Una sesión vale también donde la propia web la dejó: el mismo
    /// nombre con «www.» o sin él, y donde busca. Una clave, solo para el que se escribió.
    pub(crate) fn propias(&self) -> Option<Propias> {
        let url = self.urls.first()?;
        let mut suyas = Propias {
            origenes: vec![origen_de(url)?],
            ..Propias::default()
        };
        match &self.secreto {
            Secreto::Sesion(sesion) => {
                let galletas = |u: &str| {
                    let servidor = undaload_cuenta::servidor_de(u)?;
                    let suya = sesion.vale_para(u);
                    suya.then(|| sesion.cabecera_para(&servidor, ahora()))?
                };
                let una = galletas(url)?;
                let gemelo = |o: &str| match o.strip_prefix("https://www.") {
                    Some(sin) => format!("https://{sin}"),
                    None => o.replacen("https://", "https://www.", 1),
                };
                for u in &self.urls {
                    let Some(origen) = origen_de(u) else { continue };
                    for o in [gemelo(&origen), origen] {
                        if !suyas.origenes.contains(&o) && galletas(&o).as_ref() == Some(&una) {
                            suyas.origenes.push(o);
                        }
                    }
                }
                suyas.cabeceras.push(("Cookie".to_owned(), una));
            }
            Secreto::Parametro(nombre, valor) => {
                suyas.parametro = Some((nombre.clone(), valor.clone()));
            }
            Secreto::Usuario(junto) => {
                use base64::Engine as _;
                let junto = base64::engine::general_purpose::STANDARD.encode(junto);
                suyas
                    .cabeceras
                    .push(("Authorization".to_owned(), format!("Basic {junto}")));
            }
        }
        Some(suyas)
    }

    /// Para bajar de ahí también hace falta.
    pub(crate) fn para_bajar(&self, accesos: &Accesos) {
        let Some(propias) = self.propias() else {
            return;
        };
        for origen in &propias.origenes {
            match &self.secreto {
                Secreto::Sesion(_) => {
                    let galletas = propias.cabeceras.first().map(|(_, v)| &**v);
                    accesos.poner_sesion(origen, galletas);
                }
                Secreto::Usuario(junto) => {
                    if let Some(suya) = Credencial::de_guardada(junto) {
                        accesos.poner(origen, suya);
                    }
                }
                Secreto::Parametro(..) => {}
            }
        }
    }

    pub(crate) fn dejar_de_bajar(&self, accesos: &Accesos) {
        for origen in self.propias().map(|p| p.origenes).unwrap_or_default() {
            match &self.secreto {
                Secreto::Sesion(_) => accesos.poner_sesion(&origen, None),
                Secreto::Usuario(_) => accesos.quitar(&origen),
                Secreto::Parametro(..) => {}
            }
        }
    }
}

/// Quita de una dirección la clave que lleve dentro y la devuelve aparte: así no se queda en los ajustes ni a la vista.
pub(crate) fn separar(donde: &str) -> (String, Option<Secreto>) {
    let entera = if donde.contains("://") {
        donde.trim().to_owned()
    } else {
        format!("https://{}", donde.trim())
    };
    let Ok(mut url) = reqwest::Url::parse(&entera) else {
        return (donde.to_owned(), None);
    };
    if let Some(clave) = url.password() {
        let descifra = undaload_sources::magnet::decodificar;
        let suya = Credencial::nueva(&descifra(url.username()), &descifra(clave)).ok();
        let _ = url.set_username("");
        let _ = url.set_password(None);
        return (url.into(), suya.map(|c| Secreto::Usuario(c.para_guardar())));
    }
    let pares: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    let suya = pares
        .iter()
        .position(|(n, v)| !v.is_empty() && undaload_sources::propio::es_de_una_clave(n));
    let Some(suya) = suya else {
        return (donde.to_owned(), None);
    };
    let mut pares = pares;
    let (nombre, valor) = pares.remove(suya);
    if pares.is_empty() {
        url.set_query(None);
    } else {
        url.query_pairs_mut().clear().extend_pairs(&pares);
    }
    (url.into(), Some(Secreto::Parametro(nombre, valor)))
}

/// Las carpetas leídas valen esto.
const VALEN: Duration = Duration::from_secs(6 * 60 * 60);
const CABEN: usize = 2_000;
/// Búsquedas seguidas sin nada antes de sospechar que la web ha cambiado.
const VACIAS: u32 = 2;

#[derive(Default)]
struct Dentro {
    accesos: HashMap<String, Acceso>,
    estados: HashMap<String, Estado>,
    vacias: HashMap<String, u32>,
    /// Las que ya se han intentado arreglar solas: una vez cada vez que se abre la app.
    intentadas: HashSet<String>,
    /// Las arregladas que faltan por apuntar en los ajustes.
    arregladas: Vec<Buscador>,
    /// De qué fuente y qué carpeta: dos servidores de casa se guardan con la misma dirección.
    carpetas: HashMap<(String, String), (Instant, Vec<Entrada>)>,
    /// Las que no son una web cifrada de Internet: dónde están.
    casas: HashMap<String, Casa>,
    /// Con qué se corren los guiones de una web, mientras hace falta.
    ojos: Option<Arc<crate::agente::ojos::EnLaJaula>>,
}

/// Todas las de la persona.
#[derive(Default)]
pub(crate) struct Vivas(Mutex<Dentro>, OnceLock<Arc<EngineManager>>);

impl Vivas {
    fn dentro(&self) -> MutexGuard<'_, Dentro> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn poner_ojos(&self, suyos: Option<Arc<crate::agente::ojos::EnLaJaula>>) {
        self.dentro().ojos = suyos;
    }

    pub(crate) fn ojos(&self) -> Option<Arc<crate::agente::ojos::EnLaJaula>> {
        self.dentro().ojos.clone()
    }

    /// Los suelta, si nadie ha puesto otros después.
    pub(crate) fn soltar_ojos(&self, suyos: &Arc<crate::agente::ojos::EnLaJaula>) {
        let mut d = self.dentro();
        if d.ojos.as_ref().is_some_and(|o| Arc::ptr_eq(o, suyos)) {
            d.ojos = None;
        }
    }

    /// Quien habla FTP. Se pone una vez, al arrancar.
    pub(crate) fn con_motores(&self, motores: Arc<EngineManager>) {
        let _ = self.1.set(motores);
    }

    pub(crate) fn motores(&self) -> Option<&Arc<EngineManager>> {
        self.1.get()
    }

    /// Desde ahora se puede preguntar y bajar de ese servidor.
    pub(crate) fn poner_casa(&self, id: &str, casa: &Casa) {
        if let Some(m) = self.motores() {
            m.accesos().poner_servidor(&casa.origen(), casa.es_local());
        }
        self.dentro().casas.insert(id.to_owned(), casa.clone());
    }

    /// Ya no, si ninguna otra fuente está en el mismo.
    pub(crate) fn quitar_casa(&self, id: &str) {
        let mut d = self.dentro();
        let Some(suya) = d.casas.remove(id) else {
            return;
        };
        let queda = d.casas.values().any(|c| c.origen() == suya.origen());
        drop(d);
        if let (false, Some(m)) = (queda, self.motores()) {
            m.accesos().quitar_servidor(&suya.origen());
            m.olvidar_servidor(&suya.origen());
        }
    }

    /// En cuál está esa página.
    pub(crate) fn casa_de(&self, url: &str) -> Option<Casa> {
        let d = self.dentro();
        d.casas
            .values()
            .find(|c| c.guardada(url).is_some())
            .cloned()
    }

    pub(crate) fn estado(&self, id: &str) -> Estado {
        self.dentro().estados.get(id).cloned().unwrap_or_default()
    }

    pub(crate) fn poner_estado(&self, id: &str, estado: Estado) {
        let mut d = self.dentro();
        if estado == Estado::Bien {
            d.estados.remove(id);
            d.vacias.remove(id);
        } else {
            d.estados.insert(id.to_owned(), estado);
        }
    }

    /// Pide entrar: si ya se había entrado, es que ha caducado.
    pub(crate) fn pide_entrar(&self, id: &str) {
        let estado = if self.dentro().accesos.contains_key(id) {
            Estado::Caducada
        } else {
            Estado::PideEntrar
        };
        self.poner_estado(id, estado);
    }

    /// No se ha podido con ella: qué se le dice a la persona, o qué se le pregunta.
    pub(crate) fn no_va(&self, id: &str, no: &NoVale) {
        match no {
            NoVale::PideEntrar | NoVale::PideUsuario => self.pide_entrar(id),
            NoVale::SeMuda(nueva) => self.poner_estado(id, Estado::SeMuda(nueva.clone())),
            // La pregunta sigue en pie hasta que la conteste.
            _ if matches!(self.estado(id), Estado::SeMuda(_)) => {}
            _ => self.poner_estado(id, Estado::Rota(crate::formato::mayuscula(&no.frase()))),
        }
    }

    /// No ha dado nada. ¿Toca mirar si es que ha cambiado?
    pub(crate) fn sin_nada(&self, id: &str) -> bool {
        let mut d = self.dentro();
        let van = d.vacias.entry(id.to_owned()).or_default();
        *van += 1;
        *van >= VACIAS
    }

    /// Búsquedas seguidas sin dar nada.
    pub(crate) fn sin_dar(&self, id: &str) -> u32 {
        self.dentro().vacias.get(id).copied().unwrap_or_default()
    }

    /// La primera vez que se pregunta, y ninguna más.
    pub(crate) fn se_intenta(&self, id: &str) -> bool {
        self.dentro().intentadas.insert(id.to_owned())
    }

    pub(crate) fn arreglada(&self, web: Buscador) {
        self.poner_estado(&web.id, Estado::Bien);
        self.dentro().arregladas.push(web);
    }

    pub(crate) fn recoger_arregladas(&self) -> Vec<Buscador> {
        std::mem::take(&mut self.dentro().arregladas)
    }

    /// Con qué se entra en el servidor de esa página, si es el de alguna.
    pub(crate) fn acceso_para(&self, url: &str) -> Option<Acceso> {
        let origen = origen_de(url)?;
        let d = self.dentro();
        let es = |a: &&Acceso| a.propias().is_some_and(|p| p.origenes.contains(&origen));
        d.accesos.values().find(es).cloned()
    }

    pub(crate) fn acceso(&self, id: &str) -> Option<Acceso> {
        self.dentro().accesos.get(id).cloned()
    }

    pub(crate) fn poner_acceso(&self, id: &str, suyo: Acceso) {
        self.olvidar_carpetas(id);
        self.dentro().accesos.insert(id.to_owned(), suyo);
    }

    /// Con otra cuenta, o sin ella, puede enseñar otra cosa.
    pub(crate) fn olvidar_carpetas(&self, id: &str) {
        self.dentro().carpetas.retain(|(de, _), _| de != id);
    }

    /// Las carpetas de esa fuente que ya se han leído.
    pub(crate) fn leidas<'a>(&'a self, id: &'a str) -> Leidas<'a> {
        Leidas { vivas: self, id }
    }

    pub(crate) fn quitar_acceso(&self, id: &str) -> Option<Acceso> {
        self.olvidar_carpetas(id);
        self.dentro().accesos.remove(id)
    }

    /// No queda nada de ella.
    pub(crate) fn olvidar(&self, id: &str) {
        self.quitar_casa(id);
        self.olvidar_carpetas(id);
        let mut d = self.dentro();
        d.accesos.remove(id);
        d.estados.remove(id);
        d.vacias.remove(id);
        d.intentadas.remove(id);
    }
}

/// Lo leído de una sola fuente.
pub(crate) struct Leidas<'a> {
    vivas: &'a Vivas,
    id: &'a str,
}

impl Memoria for Leidas<'_> {
    fn tiene(&self, carpeta: &str) -> Option<Vec<Entrada>> {
        let d = self.vivas.dentro();
        let suya = (self.id.to_owned(), carpeta.to_owned());
        let (cuando, entradas) = d.carpetas.get(&suya)?;
        (cuando.elapsed() < VALEN).then(|| entradas.clone())
    }

    fn guarda(&self, carpeta: &str, entradas: &[Entrada]) {
        let mut d = self.vivas.dentro();
        if d.carpetas.len() >= CABEN {
            d.carpetas.clear();
        }
        let suya = (self.id.to_owned(), carpeta.to_owned());
        d.carpetas.insert(suya, (Instant::now(), entradas.to_vec()));
    }
}

#[cfg(test)]
mod tests {
    use undaload_cuenta::Galleta;

    use super::*;

    fn sesion(dominio: &str) -> Secreto {
        Secreto::Sesion(Sesion {
            sitio: "a.example".into(),
            galletas: vec![Galleta {
                dominio: dominio.into(),
                ruta: "/".into(),
                nombre: "sid".into(),
                valor: "secreto".into(),
                caduca: None,
                segura: true,
                solo_http: true,
            }],
        })
    }

    #[test]
    fn una_clave_se_separa_de_la_direccion_y_no_se_escribe() {
        let (donde, suyo) = separar("https://a.example/api?q=faros&apikey=abc123&n=5");
        assert_eq!(donde, "https://a.example/api?q=faros&n=5");
        assert_eq!(
            suyo,
            Some(Secreto::Parametro("apikey".into(), "abc123".into()))
        );
        assert!(!format!("{suyo:?}").contains("abc"));
        let (donde, suyo) = separar("https://a.example/api?authorization=abc123");
        assert_eq!(donde, "https://a.example/api");
        assert!(matches!(suyo, Some(Secreto::Parametro(..))));
        let (donde, suyo) = separar("https://ana:se%20creta@a.example/x");
        assert_eq!(donde, "https://a.example/x");
        assert_eq!(suyo, Some(Secreto::Usuario("ana:se creta".into())));
        for igual in [
            "a.example",
            "https://a.example/?q=faros&author=ana",
            "mapas antiguos",
        ] {
            assert_eq!(separar(igual), (igual.to_owned(), None), "{igual}");
        }
    }

    #[test]
    fn cada_secreto_va_a_su_servidor() {
        let origenes = |url: &str, otra: &str, secreto: Secreto| {
            let acceso = Acceso::nuevo(url, secreto).tambien(otra);
            acceso.propias().map(|p| p.origenes).unwrap_or_default()
        };
        // Una clave, solo a quien se le escribió, aunque la definición diga que se busca en otro sitio.
        let clave = Secreto::Parametro("k".into(), "v".into());
        assert_eq!(
            origenes("https://a.example/b", "https://otra.example/?q=1", clave),
            ["https://a.example"]
        );
        // Una sesión, donde la dejó la web.
        assert_eq!(
            origenes(
                "https://a.example/",
                "https://b.a.example/x",
                sesion(".a.example")
            ),
            [
                "https://a.example",
                "https://www.a.example",
                "https://www.b.a.example",
                "https://b.a.example"
            ]
        );
        assert_eq!(
            origenes(
                "https://a.example/",
                "https://otra.example/",
                sesion("a.example")
            ),
            ["https://a.example"]
        );
        for no in ["https://b.example/", "http://a.example/"] {
            assert!(origenes(no, no, sesion(".a.example")).is_empty(), "{no}");
        }
        let vivas = Vivas::default();
        vivas.poner_acceso(
            "w",
            Acceso::nuevo("https://a.example/", sesion("a.example")),
        );
        assert!(vivas.acceso_para("https://a.example/ficha/1").is_some());
        assert!(vivas.acceso_para("https://otra.example/ficha/1").is_none());
    }

    #[test]
    fn lo_leido_de_unas_carpetas_es_de_cada_fuente_y_se_olvida_al_salir() {
        let vivas = Vivas::default();
        // Las dos son la raíz de un servidor de casa.
        let raiz = "https://en-casa.invalid/";
        vivas.leidas("nas").guarda(raiz, &[]);
        assert!(vivas.leidas("nas").tiene(raiz).is_some());
        assert!(vivas.leidas("otro").tiene(raiz).is_none());
        vivas.leidas("otro").guarda(raiz, &[]);
        vivas.quitar_acceso("nas");
        assert!(vivas.leidas("nas").tiene(raiz).is_none());
        assert!(vivas.leidas("otro").tiene(raiz).is_some());
    }

    #[test]
    fn si_se_habia_entrado_es_que_ha_caducado() {
        let vivas = Vivas::default();
        vivas.pide_entrar("w");
        assert_eq!(vivas.estado("w"), Estado::PideEntrar);
        vivas.poner_acceso(
            "w",
            Acceso::nuevo("https://a.example/", sesion(".a.example")),
        );
        vivas.pide_entrar("w");
        assert_eq!(vivas.estado("w"), Estado::Caducada);
        vivas.olvidar("w");
        assert_eq!(vivas.estado("w"), Estado::Bien);
        assert!(!vivas.sin_nada("w") && vivas.sin_nada("w"));
        assert!(vivas.se_intenta("w") && !vivas.se_intenta("w"));
    }
}
