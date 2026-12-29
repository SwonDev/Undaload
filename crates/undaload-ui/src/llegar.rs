//! Llegar a todo desde el Mac: el doble clic del Finder, ser la app de cada cosa, los atajos, y lo que se mira y se
//! quita de este Mac sin que haya venido de aquí.
//!
//! Lo que toca macOS pasa por [`mac::Mac`]: las pruebas y las capturas tienen uno que no cambia nada.

pub mod abrir;
pub mod apps;
pub mod arranque;
pub mod atajos;
pub mod buscar;
pub mod desde_fuera;
pub mod examen;
pub mod iconos;
pub mod mac;
pub mod opinion;
pub mod por_defecto;

use rune::Tx;

use crate::state::State;

/// Lo que se recuerda mientras la app está abierta.
#[derive(Debug, Default)]
pub struct Llegar {
    pub abrir: abrir::PorAbrir,
    pub por_defecto: por_defecto::PorDefecto,
    pub atajos: atajos::Atajos,
    pub buscar: buscar::Buscar,
    pub desde_fuera: desde_fuera::DesdeFuera,
    pub examen: examen::Examen,
    pub apps: apps::Apps,
    pub iconos: iconos::Iconos,
    pub opiniones: opinion::Opiniones,
    /// Lo que arranca solo; nada mientras se mira.
    pub arranque: Option<arranque::Visto>,
    /// De lo que arranca solo, lo que se ha desplegado, por su ficha.
    pub arranque_abierto: Option<std::path::PathBuf>,
}

/// Los cuadros de aquí.
#[derive(Clone, Debug, PartialEq)]
pub enum Cuadro {
    /// Qué abre Undaload con doble clic.
    PorDefecto,
    /// Con qué se llama a Undaload desde cualquier app.
    DesdeCualquierApp,
    /// Analizar: por dónde va, el informe y lo programado.
    Analizar,
    /// Las apps que se pueden quitar.
    Apps,
    /// Una de ellas: qué se va y qué se queda.
    QuitarApp,
    /// Lo que dejaron las que ya no están.
    Restos,
    /// Qué arranca solo en este Mac.
    Arranque,
}

/// Lo que cuenta el trabajo de fondo de aquí.
#[derive(Debug)]
pub enum Noticia {
    /// Con qué se abre ahora cada familia.
    QuienAbre(Vec<por_defecto::Familia>),
    /// Se ha cambiado quién abre una familia, o no se ha podido.
    Cambiado(por_defecto::Cambio),
    /// Las apps que hay en este Mac.
    Apps(Vec<mac::App>),
    /// Lo que ha encontrado Spotlight para lo escrito en la paleta.
    DelMac(u64, Vec<std::path::PathBuf>),
    /// Es la hora del análisis que se programó.
    TocaAnalizar,
    /// Ha acabado un análisis.
    Analizado(u64, Result<Box<undaload_engines::examen::Informe>, String>),
    /// Se ha llevado a la Papelera algo del informe, o no se ha podido.
    Quitado(std::path::PathBuf, Result<(), String>),
    /// Las apps que se pueden quitar.
    Instaladas(Vec<undaload_engines::apps::App>),
    /// Lo que ocupan algunas de ellas.
    Ocupan(Vec<(std::path::PathBuf, u64)>),
    /// Los iconos de unas apps, en PNG.
    Iconos(Vec<(std::path::PathBuf, Vec<u8>)>),
    /// Avanza lo de quitar una.
    DeApp(std::path::PathBuf, apps::Paso),
    /// Lo que dejaron las que ya no están.
    Restos(Vec<undaload_engines::apps::Huerfano>),
    /// Cuántos se han quitado y cuántos no.
    RestosQuitados(Result<(usize, usize), String>),
    /// Lo que arranca solo.
    Arranque(arranque::Visto),
    /// Lo que ha dicho VirusTotal de un archivo.
    Opinion(std::path::PathBuf, opinion::Paso),
}

/// La app arranca con sus datos.
pub(crate) fn empezar(s: &mut State) {
    por_defecto::leer(s);
    buscar::leer(s);
    examen::leer(s);
    desde_fuera::empezar(s);
}

/// Una vuelta. Dice si ha cambiado algo que se ve.
pub(crate) fn latir(s: &mut State, tx: &mut Tx) -> bool {
    let mut cambio = abrir::latir(s, tx);
    cambio |= por_defecto::latir(s);
    cambio |= buscar::latir(s);
    cambio |= opinion::latir(s);
    cambio |= examen::latir(s, tx);
    cambio
}

pub(crate) fn recibir(s: &mut State, noticia: Noticia) {
    match noticia {
        Noticia::QuienAbre(familias) => s.llegar.por_defecto.familias = Some(familias),
        Noticia::Cambiado(cambio) => por_defecto::recibir(s, cambio),
        Noticia::Apps(apps) => buscar::recibir_apps(s, apps),
        Noticia::DelMac(numero, rutas) => buscar::recibir_del_mac(s, numero, rutas),
        Noticia::TocaAnalizar => examen::ya_toca(s),
        Noticia::Analizado(numero, fin) => examen::recibir(s, numero, fin),
        Noticia::Quitado(ruta, fin) => examen::recibir_quitado(s, ruta, fin),
        Noticia::Instaladas(hay) => apps::recibir_lista(s, hay),
        Noticia::Ocupan(hay) => apps::recibir_lo_que_ocupan(s, hay),
        Noticia::Iconos(hay) => iconos::recibir(s, hay),
        Noticia::DeApp(ruta, paso) => apps::recibir(s, ruta, paso),
        Noticia::Restos(hay) => apps::recibir_restos(s, hay),
        Noticia::RestosQuitados(fin) => apps::recibir_quitados(s, fin),
        Noticia::Arranque(visto) => arranque::recibir(s, visto),
        Noticia::Opinion(ruta, paso) => {
            s.llegar.opiniones.de.insert(ruta, paso);
        }
    }
}
