//! Lo que encuentra la paleta además de las órdenes: lo de la Biblioteca, las apps y, por Spotlight, el resto del
//! Mac. Y lo que más se usa, que va delante.
//!
//! Lo que tarda llega después y se pone detrás: lo que ya se está mirando no se mueve. Lo pedido en privado no sale
//! aquí, y lo de adultos, según se haya elegido. Con la búsqueda privada puesta no se aprende nada. Lo escrito no se
//! guarda nunca.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use undaload_engines::guardado;

use super::Noticia;
use super::mac::App;
use crate::consultor::ahora;
use crate::formato::{self, llano};
use crate::runtime::Evento;
use crate::state::{Dialogo, State};

/// Lo que se espera a que se deje de teclear antes de preguntar a Spotlight.
const ESPERA: Duration = Duration::from_millis(160);
/// Con menos letras saldría medio Mac.
const LETRAS: usize = 3;
/// Los de la Biblioteca que se enseñan.
const DE_CASA: usize = 4;
const APPS: usize = 3;
/// Los del resto del Mac.
pub const DE_FUERA: usize = 4;
/// Lo que se recuerda haber usado.
const RECORDADAS: usize = 300;
/// Días en los que usar algo pasa a contar la mitad.
const MITAD: f64 = 30.0;

/// Algo que se ha encontrado, con lo justo para enseñarlo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hallada {
    pub nombre: String,
    pub nota: String,
    pub que: Que,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Que {
    /// Algo de la Biblioteca, por su número.
    DeCasa(i64, PathBuf),
    App(PathBuf),
    /// Un archivo o una carpeta de cualquier sitio.
    Archivo(PathBuf),
}

/// Lo elegido con las flechas, para lo escrito cuando se eligió. Va por lo que es y no por su puesto: lo que
/// llegue después no cambia lo que se abre con ↩.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Elegida {
    pub para: String,
    pub cual: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Uso {
    veces: f64,
    /// La última, en segundos Unix.
    ultima: i64,
}

impl Uso {
    fn peso(self, ahora: i64) -> f64 {
        let dias = (ahora - self.ultima).max(0) as f64 / 86_400.0;
        self.veces * 0.5_f64.powf(dias / MITAD)
    }
}

/// Lo que se sabe para la paleta.
#[derive(Debug, Default)]
pub struct Buscar {
    /// Para qué se ha buscado lo de abajo.
    para: String,
    pub de_casa: Vec<Hallada>,
    pub apps: Vec<Hallada>,
    pub de_fuera: Vec<Hallada>,
    /// Las apps de este Mac, con su nombre llano.
    instaladas: Option<Arc<Vec<(String, App)>>>,
    /// Se están mirando.
    mirando: bool,
    tarea: Option<tokio::task::AbortHandle>,
    numero: u64,
    usos: HashMap<String, Uso>,
}

fn ruta(s: &State) -> Option<PathBuf> {
    s.entorno.junto_a_ajustes("uso.json")
}

pub(super) fn leer(s: &mut State) {
    let usos = ruta(s).and_then(|r| guardado::leer(&r, |b| serde_json::from_slice(b).ok()));
    s.llegar.buscar.usos = usos.unwrap_or_default();
}

fn guardar(s: &State) {
    let Some(ruta) = ruta(s) else { return };
    let datos = serde_json::to_vec(&s.llegar.buscar.usos);
    s.entorno.en_fila(move || {
        let datos = datos.map_err(Into::into);
        if let Err(e) = datos.and_then(|datos| guardado::guardar(&ruta, &datos)) {
            undaload_sistema::diario::anotar("lo más usado", e);
        }
    });
}

/// Se ha usado algo desde la paleta.
pub(crate) fn usado(s: &mut State, clave: &str) {
    if s.preferencias.privada {
        return;
    }
    let ahora = ahora();
    let usos = &mut s.llegar.buscar.usos;
    let antes = usos.get(clave).map_or(0.0, |u| u.peso(ahora));
    usos.insert(
        clave.to_owned(),
        Uso {
            veces: antes + 1.0,
            ultima: ahora,
        },
    );
    if usos.len() > RECORDADAS
        && let Some(sobra) = usos
            .iter()
            .min_by(|(_, a), (_, b)| a.peso(ahora).total_cmp(&b.peso(ahora)))
            .map(|(k, _)| k.clone())
    {
        usos.remove(&sobra);
    }
    guardar(s);
}

/// Cuánto se usa algo. Cero, nunca.
pub(crate) fn uso(s: &State, clave: &str) -> f64 {
    let suyo = s.llegar.buscar.usos.get(clave);
    suyo.map_or(0.0, |u| u.peso(ahora()))
}

/// ¿Se ha aprendido algo?
#[must_use]
pub fn hay_usos(s: &State) -> bool {
    !s.llegar.buscar.usos.is_empty()
}

pub fn olvidar(s: &mut State) {
    s.llegar.buscar.usos.clear();
    guardar(s);
    s.avisar(crate::state::Tono::Bien, t!("Olvidado lo que más usas"));
}

/// ¿Empieza alguna palabra del nombre por cada una de las escritas?
pub(crate) fn casa(nombre: &str, escrito: &str) -> bool {
    casa_llano(&llano(nombre), &llano(escrito))
}

fn casa_llano(nombre: &str, escrito: &str) -> bool {
    escrito.split_whitespace().all(|p| {
        let maneras = maneras(p);
        nombre
            .split(|c: char| !c.is_alphanumeric())
            .any(|n| maneras.iter().any(|m| n.starts_with(m)))
            // En chino no hay espacios entre palabras.
            || maneras.contains(&EN_CHINO) && nombre.contains(EN_CHINO)
    })
}

const EN_CHINO: &str = "下载";

/// Los principios de lo que en pantalla es siempre «descargar». Quien busca sigue escribiendo «bajar», y con la app en otro
/// idioma, la palabra que sabe.
const DESCARGAR: [&str; 6] = ["descarg", "bajar", "bajad", "bajan", "download", EN_CHINO];

fn es_descargar(palabra: &str) -> bool {
    DESCARGAR.iter().any(|d| palabra.starts_with(d))
}

/// Las maneras de decir una palabra ya en llano que valen igual al buscar: «bajar» y «descargar», y el singular de un plural.
fn maneras(palabra: &str) -> Vec<&str> {
    let mut hay = vec![palabra];
    // «baj», a medio escribir, también.
    let basta = palabra.chars().count() >= if palabra.is_ascii() { 3 } else { 2 };
    if basta && (es_descargar(palabra) || DESCARGAR.iter().any(|d| d.starts_with(palabra))) {
        hay.extend(DESCARGAR);
    }
    for fin in ["s", "es"] {
        // De una corta no se quita nada: «mes» encontraría cualquier «me».
        let una = palabra.strip_suffix(fin);
        hay.extend(una.filter(|u| u.chars().count() >= 4));
    }
    hay
}

/// ¿Dice esa palabra un texto, los dos en llano y en cualquier parte?
pub(crate) fn dice(texto: &str, palabra: &str) -> bool {
    maneras(palabra).iter().any(|m| texto.contains(m))
}

/// Con un solo verbo: «bajar solo de noche» y «descargar solo de noche» son lo mismo.
pub(crate) fn con_un_verbo(llano: &str) -> String {
    let palabras = llano.split_whitespace();
    let palabras = palabras.map(|p| if es_descargar(p) { "descargar" } else { p });
    palabras.collect::<Vec<_>>().join(" ")
}

/// Lo escrito en la paleta que haya abierta.
fn escrito(s: &State) -> Option<&str> {
    if let Some(p) = &s.llegar.desde_fuera.abierta {
        return Some(&p.texto.text);
    }
    match &s.dialogo {
        Some(Dialogo::Ordenes { texto, .. }) => Some(&texto.text),
        _ => None,
    }
}

/// ¿Lo encontrado es para esto? Mientras se teclea puede ser de la letra anterior.
#[must_use]
pub fn vale(s: &State, texto: &str) -> bool {
    s.llegar.buscar.para == texto.trim()
}

/// Busca lo que se acaba de escribir. Dice si ha cambiado algo.
pub(super) fn latir(s: &mut State) -> bool {
    let Some(texto) = escrito(s).map(|t| t.trim().to_owned()) else {
        let b = &mut s.llegar.buscar;
        if b.para.is_empty() && b.tarea.is_none() {
            return false;
        }
        // Se ha cerrado: lo que se estuviera buscando ya no hace falta.
        if let Some(t) = b.tarea.take() {
            t.abort();
        }
        b.para.clear();
        (b.de_casa, b.apps, b.de_fuera) = Default::default();
        // La próxima vez se vuelven a mirar: puede haber alguna nueva.
        b.instaladas = None;
        s.recuerdos.paleta = crate::recuerdos::Buscado::default();
        return false;
    };
    mirar_apps(s);
    if s.llegar.buscar.para == texto {
        return false;
    }
    s.llegar.buscar.para.clone_from(&texto);
    s.llegar.buscar.de_fuera.clear();
    s.llegar.buscar.de_casa = de_casa(s, &texto);
    s.llegar.buscar.apps = apps(s, &texto);
    en_el_mac(s, texto);
    true
}

/// ¿Vale lo de adultos? En la ventana, si va con todo lo demás; en la paleta que sale sola encima de otra app, si se
/// nombra fuera.
fn con_adultos(s: &State) -> bool {
    let en_la_ventana = matches!(s.dialogo, Some(Dialogo::Ordenes { .. }));
    crate::adultos::se_dice_fuera(s) || en_la_ventana && crate::adultos::con_lo_demas(s)
}

fn de_casa(s: &State, texto: &str) -> Vec<Hallada> {
    if texto.is_empty() {
        return Vec::new();
    }
    let buscado = llano(texto);
    let filas = crate::biblioteca::filas_por_id(s);
    let con_adultos = con_adultos(s);
    let mut suyas: Vec<_> = s
        .biblioteca
        .fichas
        .iter()
        .filter(|f| casa_llano(&f.llano, &buscado))
        .filter(|f| crate::fuera::se_puede(s, &filas, f, con_adultos))
        .map(|f| {
            let titulo = crate::fuera::titulo_de(f);
            // Lo que empieza por lo escrito, delante; después, lo que más se usa y lo más nuevo.
            let empieza = llano(&titulo).starts_with(&buscado);
            let usado = uso(s, &format!("casa:{}", f.e.id));
            (f, titulo, empieza, usado)
        })
        .collect();
    suyas.sort_by(|a, b| {
        let de = |x: &(_, String, bool, f64)| (x.2, x.3);
        let ((ea, ua), (eb, ub)) = (de(a), de(b));
        eb.cmp(&ea)
            .then(ub.total_cmp(&ua))
            .then(b.0.e.anadido.cmp(&a.0.e.anadido))
    });
    suyas
        .into_iter()
        .take(DE_CASA)
        .map(|(f, nombre, ..)| Hallada {
            nombre,
            nota: f.l.clase.uno().to_owned(),
            que: Que::DeCasa(f.e.id, f.e.ruta.clone()),
        })
        .collect()
}

fn mirar_apps(s: &mut State) {
    let b = &mut s.llegar.buscar;
    if b.instaladas.is_some() || std::mem::replace(&mut b.mirando, true) {
        return;
    }
    let (mac, buzon) = (s.entorno.mac.clone(), s.entorno.buzon());
    s.entorno.runtime.spawn_blocking(move || {
        buzon.enviar(Evento::Llegar(Noticia::Apps(mac.apps())));
    });
}

pub(super) fn recibir_apps(s: &mut State, todas: Vec<App>) {
    let b = &mut s.llegar.buscar;
    b.mirando = false;
    // También por el nombre de su archivo: «Calculator» es «Calculadora».
    let con_nombre = todas.into_iter().map(|a| {
        let suyo = a.ruta.file_stem().unwrap_or_default().to_string_lossy();
        (llano(&format!("{} {suyo}", a.nombre)), a)
    });
    b.instaladas = Some(Arc::new(con_nombre.collect()));
    let texto = b.para.clone();
    s.llegar.buscar.apps = apps(s, &texto);
}

fn apps(s: &State, texto: &str) -> Vec<Hallada> {
    let Some(todas) = s
        .llegar
        .buscar
        .instaladas
        .as_ref()
        .filter(|_| !texto.is_empty())
    else {
        return Vec::new();
    };
    let buscado = llano(texto);
    let mut suyas: Vec<&(String, App)> = todas
        .iter()
        .filter(|(nombre, _)| casa_llano(nombre, &buscado))
        .collect();
    suyas.sort_by(|(na, a), (nb, b)| {
        let peso = |a: &App| uso(s, &format!("app:{}", a.ruta.display()));
        let empieza = |n: &str| n.starts_with(&buscado);
        empieza(nb)
            .cmp(&empieza(na))
            .then(peso(b).total_cmp(&peso(a)))
            .then(na.cmp(nb))
    });
    suyas
        .into_iter()
        .take(APPS)
        .map(|(_, a)| Hallada {
            nombre: a.nombre.clone(),
            nota: t!("App").to_owned(),
            que: Que::App(a.ruta.clone()),
        })
        .collect()
}

/// Le pregunta a Spotlight cuando se deja de teclear.
fn en_el_mac(s: &mut State, texto: String) {
    if let Some(t) = s.llegar.buscar.tarea.take() {
        t.abort();
    }
    if texto.chars().filter(|c| c.is_alphanumeric()).count() < LETRAS {
        s.recuerdos.paleta = crate::recuerdos::Buscado::default();
        return;
    }
    crate::recuerdos::buscar(s, crate::recuerdos::Origen::Paleta, &texto);
    let numero = s.entorno.numero();
    s.llegar.buscar.numero = numero;
    let (mac, buzon) = (s.entorno.mac.clone(), s.entorno.buzon());
    let tarea = s.entorno.runtime.spawn(async move {
        tokio::time::sleep(ESPERA).await;
        let hay = mac.buscar(&texto).await;
        buzon.enviar(Evento::Llegar(Noticia::DelMac(numero, hay)));
    });
    s.llegar.buscar.tarea = Some(tarea.abort_handle());
}

/// Ha contestado Spotlight.
pub(super) fn recibir_del_mac(s: &mut State, numero: u64, rutas: Vec<PathBuf>) {
    if s.llegar.buscar.numero != numero || s.llegar.buscar.tarea.take().is_none() {
        return;
    }
    let con_adultos = con_adultos(s);
    let de_casa: Vec<&Path> = s
        .llegar
        .buscar
        .de_casa
        .iter()
        .filter_map(|h| match &h.que {
            Que::DeCasa(_, r) => Some(r.as_path()),
            _ => None,
        })
        .collect();
    // Una sola vuelta a la Biblioteca, que puede tener miles. Cuenta también lo de dentro de una carpeta callada.
    let pedidas: HashSet<&Path> = rutas.iter().flat_map(|r| r.ancestors()).collect();
    let calladas: HashSet<PathBuf> = s
        .biblioteca
        .fichas
        .iter()
        .flat_map(|f| {
            // Lo que venía con ella no tiene ficha, y es tan suyo como ella.
            let con_ella = f.junto.iter().flat_map(|j| &j.acompanan);
            con_ella.chain([&f.e.ruta]).map(move |r| (f, r))
        })
        .filter(|(_, r)| pedidas.contains(r.as_path()))
        .filter(|(f, _)| {
            f.adulta && !con_adultos || crate::fuera::es_reservada(s, f) || f.e.tirado != 0
        })
        .map(|(_, r)| r.clone())
        .collect();
    let callado = |ruta: &Path| {
        ruta.ancestors().any(|r| calladas.contains(r))
            || !con_adultos && crate::continuar::identificar(ruta).insinua()
            || undaload_engines::recibo::es_de_undaload(ruta)
    };
    let hallados = rutas
        .into_iter()
        .filter(|r| !de_casa.contains(&r.as_path()) && !callado(r))
        .take(DE_FUERA)
        .map(|r| Hallada {
            nombre: r
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            nota: r.parent().map(formato::ruta_visible).unwrap_or_default(),
            que: Que::Archivo(r),
        })
        .collect();
    s.llegar.buscar.de_fuera = hallados;
}

/// Con la mezcla que saldría de verdad, para las escenas.
pub(crate) fn de_muestra(s: &mut State, texto: &str) {
    let h = |nombre: &str, nota: &str, que| Hallada {
        nombre: nombre.to_owned(),
        nota: nota.to_owned(),
        que,
    };
    let b = &mut s.llegar.buscar;
    b.para = texto.to_owned();
    b.instaladas = Some(Arc::default());
    b.de_casa = vec![
        h(
            "Metropolis (1927)",
            t!("Película"),
            Que::DeCasa(1, "/x/m.mkv".into()),
        ),
        h(
            "Metropolis, de Thea von Harbou",
            t!("Libro"),
            Que::DeCasa(2, "/x/m.epub".into()),
        ),
    ];
    b.apps = vec![h(
        "Metrónomo",
        t!("App"),
        Que::App("/Applications/Metrónomo.app".into()),
    )];
    b.de_fuera = vec![
        h(
            "Metro de Madrid, plano.pdf",
            "~/Documents/Viajes",
            Que::Archivo("/x/plano.pdf".into()),
        ),
        h(
            "metricas-2026.numbers",
            "~/Desktop",
            Que::Archivo("/x/metricas.numbers".into()),
        ),
    ];
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Instant;

    use super::super::mac::{Ensayo, Mac};
    use super::*;
    use crate::biblioteca::{Ficha, Lectura};

    fn ficha(id: i64, ruta: &str, adulto: Option<bool>) -> Arc<Ficha> {
        let e = undaload_engines::store::Elemento {
            id,
            ruta: ruta.into(),
            adulto,
            ..Default::default()
        };
        let l = Lectura::de(Path::new(ruta), false, &[]);
        Arc::new(Ficha::nueva(e, l))
    }

    fn con_la_paleta(texto: &str) -> (State, Arc<Mutex<Ensayo>>) {
        let e = Arc::new(Mutex::new(Ensayo::default()));
        let mut s = State {
            dialogo: Some(Dialogo::Ordenes {
                texto: rune::TextEdit::new(texto),
                elegida: Elegida::default(),
            }),
            ..State::default()
        };
        s.entorno.mac = Mac::DeEnsayo(e.clone());
        (s, e)
    }

    fn esperar(s: &mut State, ya: impl Fn(&State) -> bool) {
        let limite = Instant::now() + Duration::from_secs(10);
        while !ya(s) {
            assert!(Instant::now() < limite, "no llega");
            crate::runtime::poll(s, 0.0, &mut rune::Tx::default());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn sale_lo_de_la_biblioteca_y_lo_de_adultos_no() {
        let (mut s, _) = con_la_paleta("metro");
        s.biblioteca.fichas = Arc::new(vec![
            ficha(1, "/x/Metropolis (1927).mkv", Some(false)),
            ficha(2, "/x/Metropolis para adultos.mkv", Some(true)),
            ficha(3, "/x/Quijote.epub", Some(false)),
        ]);
        latir(&mut s);
        let ids: Vec<_> = s
            .llegar
            .buscar
            .de_casa
            .iter()
            .map(|h| h.que.clone())
            .collect();
        assert!(matches!(ids[..], [Que::DeCasa(1, _)]), "{ids:?}");
    }

    #[test]
    fn las_apps_y_el_resto_del_mac_llegan_detras() {
        let (mut s, e) = con_la_paleta("calc");
        {
            let mut e = e.lock().unwrap();
            e.apps = vec![App {
                id: "com.apple.calculator".into(),
                nombre: "Calculadora".into(),
                ruta: "/System/Applications/Calculator.app".into(),
            }];
            e.archivos = vec!["/x/calculos.numbers".into()];
        }
        esperar(&mut s, |s| {
            !s.llegar.buscar.de_fuera.is_empty() && !s.llegar.buscar.apps.is_empty()
        });
        assert_eq!(s.llegar.buscar.apps[0].nombre, "Calculadora");
        assert_eq!(s.llegar.buscar.de_fuera[0].nombre, "calculos.numbers");
        // Al cerrarla no queda nada de lo buscado.
        s.dialogo = None;
        latir(&mut s);
        assert!(s.llegar.buscar.para.is_empty() && s.llegar.buscar.de_fuera.is_empty());
    }

    /// Spotlight da lo de dentro de las carpetas, y la Biblioteca tiene apuntada la carpeta.
    #[test]
    fn lo_de_dentro_de_una_carpeta_de_adultos_tampoco_sale() {
        let (mut s, e) = con_la_paleta("video");
        let mut con_capturas = Ficha::clone(&ficha(3, "/x/Otra/otra.mkv", Some(true)));
        con_capturas.junto = Some(Arc::new(crate::biblioteca::junto::Junto {
            acompanan: vec!["/x/Otra/capturas/video3.jpg".into()],
            ..Default::default()
        }));
        s.biblioteca.fichas = Arc::new(vec![
            ficha(1, "/x/Coleccion", Some(true)),
            ficha(2, "/x/Viaje", Some(false)),
            Arc::new(con_capturas),
        ]);
        e.lock().unwrap().archivos = vec![
            "/x/Otra/capturas/video3.jpg".into(),
            "/x/Coleccion/uno/video1.mkv".into(),
            "/x/Viaje/video2.mkv".into(),
        ];
        esperar(&mut s, |s| !s.llegar.buscar.de_fuera.is_empty());
        let hay: Vec<&str> = s
            .llegar
            .buscar
            .de_fuera
            .iter()
            .map(|h| h.nombre.as_str())
            .collect();
        assert_eq!(hay, ["video2.mkv"]);
    }

    #[test]
    fn con_dos_letras_no_se_pregunta_a_spotlight() {
        let (mut s, _) = con_la_paleta("ca");
        latir(&mut s);
        assert!(s.llegar.buscar.tarea.is_none());
    }

    #[test]
    fn aprende_lo_que_se_usa_y_en_privado_no() {
        let mut s = State::default();
        usado(&mut s, "orden:anadir");
        usado(&mut s, "orden:anadir");
        usado(&mut s, "orden:ayuda");
        assert!(uso(&s, "orden:anadir") > uso(&s, "orden:ayuda"));
        s.preferencias.privada = true;
        usado(&mut s, "app:/x");
        assert_eq!(uso(&s, "app:/x"), 0.0);
        let viejo = Uso {
            veces: 4.0,
            ultima: 0,
        };
        assert!(
            (viejo.peso(60 * 86_400) - 1.0).abs() < 0.01,
            "a los dos meses, la cuarta parte"
        );
        olvidar(&mut s);
        assert!(!hay_usos(&s));
    }

    #[test]
    fn casa_por_principio_de_palabra_y_sin_tildes() {
        assert!(casa("Añadir una descarga", "desc"));
        assert!(casa("Búsqueda privada con Tor", "busq tor"));
        assert!(!casa("Modo tranquilo", "quilo"));
    }

    /// La app dice siempre «descargar», y quien buscaba «bajar» ya no encontraba nada.
    #[test]
    fn bajar_y_descargar_encuentran_lo_mismo_y_el_plural_lo_del_singular() {
        for escrito in ["bajar", "bajada", "baj", "descargas", "download", "下载"] {
            for nombre in ["Límite de descarga", "Download limit", "限制下载速度"] {
                assert!(casa(nombre, escrito), "{nombre}: {escrito}");
                assert!(dice(&llano(nombre), &llano(escrito)), "{nombre}: {escrito}");
            }
            assert!(!casa("Modo tranquilo", escrito), "{escrito}");
        }
        assert!(!casa("Límite de descarga", "bajo"));
        assert!(casa("Más herramientas mcp servidor", "servidores"));
        assert!(!dice("me lo dices", "mes"));
        assert_eq!(
            con_un_verbo("bajar solo de noche"),
            con_un_verbo("descargar solo de noche")
        );
        assert_eq!(con_un_verbo("bajo la mesa"), "bajo la mesa");
    }
}
