//! «Qué es esto»: de lo que la app no enseña se dice qué es, si abrirlo tiene riesgo y con qué se abre, y se
//! ofrece lo siguiente. Lo que hay dentro manda sobre el nombre.

use std::path::{Path, PathBuf};

use rune::Tx;
use undaload_engines::convertir::Para;
use undaload_engines::formatos::{self, AlAbrir, Familia, Formato, Paso, Quien, Sistema};
use undaload_engines::store::Elemento;
use undaload_engines::taller::Formato as FormatoDeImagen;
use undaload_sources::category::Category;

use crate::biblioteca;
use crate::descarga::{self, Acceso, Que};
use crate::errores::Sujeto;
use crate::icons;
use crate::runtime::{self, Evento};
use crate::state::{Dialogo, Fila, State, Tono};
use crate::visor::{self, Especie};

/// Por qué no se llega a lo que trae. Lo que baja no se abre sin que el análisis lo dé por bueno.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Porque {
    SinAnalizar,
    SinGarantias,
    Malware,
}

/// Lo que no deja leerlo, y si al menos se puede enseñar donde está. Es lo mismo que dice su menú.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Traba {
    pub porque: Porque,
    pub en_el_finder: bool,
}

impl Traba {
    /// La de una descarga.
    fn de_descarga(s: &State, f: &Fila) -> Option<Self> {
        let malo = crate::reproduccion::con_malware(s, &f.id);
        let llega = descarga::acceso_para_trabajar(s, f);
        Self::de(llega, malo, !malo && llega != Acceso::No)
    }

    /// La de un archivo de la Biblioteca.
    pub(crate) fn de_suyo(s: &State, fila: Option<&Fila>, e: &Elemento) -> Option<Self> {
        let malo = biblioteca::es_malo(s, fila, e);
        // De lo que sigue en la lista se explica allí el análisis antes de dejar llegar a ello.
        Self::de(
            biblioteca::acceso(s, fila, e),
            malo,
            !malo && fila.is_none(),
        )
    }

    fn de(llega: Acceso, malo: bool, en_el_finder: bool) -> Option<Self> {
        let porque = match llega {
            _ if malo => Porque::Malware,
            Acceso::Libre => return None,
            Acceso::ConCuidado => Porque::SinGarantias,
            Acceso::No => Porque::SinAnalizar,
        };
        Some(Self {
            porque,
            en_el_finder,
        })
    }

    fn renglon(self) -> Renglon {
        let (dicho, detalle) = match self.porque {
            Porque::SinAnalizar => (
                t!("Falta analizarlo"),
                t!("Hasta entonces no se abre ni se copia desde aquí"),
            ),
            Porque::SinGarantias => (
                t!("El análisis no pudo darlo por bueno"),
                t!("Por eso no se abre ni se copia desde aquí"),
            ),
            Porque::Malware => (
                t!("El análisis encontró malware"),
                t!("No lo abras: quítalo de aquí"),
            ),
        };
        Renglon {
            icono: if self.porque == Porque::Malware {
                &icons::MALWARE
            } else {
                &icons::ALERTA
            },
            dicho: dicho.to_owned(),
            detalle: Some(detalle.to_owned()),
            riesgo: self.riesgo(),
        }
    }

    fn riesgo(self) -> Riesgo {
        match self.porque {
            Porque::Malware => Riesgo::Malware,
            Porque::SinAnalizar | Porque::SinGarantias => Riesgo::Cuidado,
        }
    }
}

/// Cuánto hay que pensárselo. Lo que se sabe malo no se dice con el color de lo que solo pide cuidado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Riesgo {
    Ninguno,
    Cuidado,
    Malware,
}

/// Lo que se está explicando.
#[derive(Clone, Debug, PartialEq)]
pub struct Asunto {
    /// De qué descarga es, si es de alguna.
    pub descarga: Option<String>,
    pub ruta: PathBuf,
    /// La extensión que le toca por lo que lleva dentro, cuando no es la suya.
    pub por_dentro: Option<&'static str>,
    /// La app de este Mac que ya lo abre.
    pub app: Option<String>,
    /// Cómo lo llama macOS, si lo conoce.
    pub segun_macos: Option<String>,
    /// Aún se está mirando.
    pub mirando: bool,
    /// Por qué no se puede leer todavía, si no se puede.
    pub traba: Option<Traba>,
}

impl Asunto {
    /// Uno ya mirado.
    pub(crate) fn de(ruta: &Path, por_dentro: Option<&'static str>) -> Self {
        Self {
            descarga: None,
            ruta: ruta.to_owned(),
            por_dentro,
            app: None,
            segun_macos: None,
            mirando: false,
            traba: None,
        }
    }

    /// Lo que se sabe de él.
    pub fn formato(&self) -> Option<&'static Formato> {
        self.por_dentro
            .and_then(formatos::de_extension)
            .or_else(|| formatos::de(&self.ruta))
    }

    /// ¿Hay que pensárselo antes de abrirlo?
    pub fn riesgo(&self) -> Riesgo {
        let suyo = match self.formato() {
            Some(f) if !matches!(f.al_abrir, AlAbrir::Lee) => Riesgo::Cuidado,
            _ => Riesgo::Ninguno,
        };
        self.traba.map_or(suyo, |t| t.riesgo().max(suyo))
    }

    fn con_malware(&self) -> bool {
        self.riesgo() == Riesgo::Malware
    }

    /// Falta analizarlo y se puede hacer ya: de lo que sigue en la lista se encarga su descarga.
    fn se_analiza(&self) -> bool {
        self.descarga.is_none()
            && self
                .traba
                .is_some_and(|t| t.porque == Porque::SinAnalizar && t.en_el_finder)
    }

    /// Lo primero que se ofrece.
    pub fn paso(&self) -> Paso {
        let suyo = self.formato().map_or(Paso::ConMacos, Formato::siguiente);
        match suyo {
            // Con malware no se busca con qué abrirlo.
            _ if self.con_malware() => Paso::ConMacos,
            // Lo que no se puede leer solo se enseña donde está.
            Paso::Verlo | Paso::Descomprimir | Paso::Leer(_) if self.traba.is_some() => {
                Paso::ConMacos
            }
            // Con algo que ya lo abre no hay que buscar nada.
            Paso::Instalar(_) | Paso::IrAPor(_) if self.app.is_some() => Paso::ConMacos,
            otro => otro,
        }
    }

    /// ¿Lo enseña la propia app?
    pub(crate) fn se_ve_aqui(&self) -> bool {
        self.formato()
            .is_some_and(|f| matches!(f.siguiente(), Paso::Verlo | Paso::Descomprimir))
    }

    fn especie(&self) -> Especie {
        match self.por_dentro {
            Some(e) => Especie::de(Path::new(&format!("x.{e}"))),
            None => Especie::de(&self.ruta),
        }
    }
}

/// Lo explica de una descarga.
pub fn de_descarga(s: &mut State, f: &Fila) {
    if let Some(ruta) = &f.ruta {
        let traba = Traba::de_descarga(s, f);
        abrir(s, Some(f.id.clone()), Path::new(ruta), traba);
    }
}

/// Lo explica de un archivo de la Biblioteca.
pub fn de_suyo(s: &mut State, e: &Elemento) {
    let fila = e.descarga.as_deref().and_then(|id| s.fila_por_id(id));
    let traba = Traba::de_suyo(s, fila.as_ref(), e);
    // Lo que aún está en la lista se quita desde ella.
    let de = fila.filter(|_| traba.is_some_and(|t| t.porque == Porque::Malware));
    abrir(s, de.map(|f| f.id), &e.ruta, traba);
}

/// Abre el cuadro y lo mira por dentro.
pub(crate) fn abrir(s: &mut State, descarga: Option<String>, ruta: &Path, traba: Option<Traba>) {
    s.abrir(Dialogo::QueEs(Asunto {
        descarga,
        traba,
        ruta: ruta.to_owned(),
        por_dentro: None,
        app: None,
        segun_macos: None,
        mirando: true,
    }));
    let (buzon, ruta) = (s.entorno.buzon(), ruta.to_owned());
    s.entorno.runtime.spawn_blocking(move || {
        // Si no se puede leer queda lo que dice su nombre.
        let visto = formatos::por_dentro(&ruta).ok().flatten();
        buzon.enviar(Evento::QueEs(ruta, visto));
    });
}

pub(crate) fn recibir(s: &mut State, ruta: &Path, visto: Option<&'static str>) {
    let Some(Dialogo::QueEs(asunto)) = &mut s.dialogo else {
        return;
    };
    if asunto.ruta != ruta || !asunto.mirando {
        return;
    }
    (asunto.mirando, asunto.por_dentro) = (false, visto);
    // De lo que ejecuta algo no se ofrece abrirlo.
    let segura = asunto.traba.is_none()
        && asunto
            .formato()
            .is_some_and(|f| f.familia != Familia::Programa);
    asunto.app = crate::entregar::nombre_de_app(ruta).filter(|_| segura);
}

/// Hace lo que ofrece el cuadro.
pub fn seguir(s: &mut State, tx: &mut Tx) {
    if let Some(Dialogo::QueEs(asunto)) = s.dialogo.take() {
        seguir_con(s, &asunto, tx);
    }
}

/// Da el siguiente paso con eso.
pub(crate) fn seguir_con(s: &mut State, asunto: &Asunto, tx: &mut Tx) {
    if asunto.con_malware() {
        tirarlo(s, asunto, tx);
        return;
    }
    if asunto.se_analiza() {
        con_el_suyo(s, asunto, Que::Analizar, tx);
        return;
    }
    match asunto.paso() {
        Paso::Verlo => {
            visor::abrir_como(
                s,
                asunto.descarga.as_deref(),
                &asunto.ruta,
                asunto.especie(),
            );
        }
        // Por su nombre no se sabe que lo es, y al descomprimir manda el nombre: se abre y se saca desde ahí.
        Paso::Descomprimir => ver_lo_que_trae(s, asunto.descarga.as_deref(), &asunto.ruta),
        Paso::Instalar(p) => buscar_programa(s, p.nombre),
        Paso::IrAPor(p) => {
            crate::navegador::puente::abrir_web(s, p.pagina, tx);
        }
        Paso::BuscarParaMac => buscar_programa(s, &sin_version(&asunto.ruta)),
        Paso::Leer(_) | Paso::ConMacos if verbo(asunto).is_none() => {}
        Paso::Leer(_) | Paso::ConMacos => {
            let que = if asunto.app.is_some() {
                Que::Abrir
            } else {
                Que::Finder
            };
            crate::entregar::entregar_archivo(s, &asunto.ruta, que, tx);
        }
    }
}

/// Saca de en medio lo que trae malware: lo de la lista lo pregunta, porque también sale de ella, y lo demás va a
/// la Papelera, de donde se puede devolver.
fn tirarlo(s: &mut State, asunto: &Asunto, tx: &mut Tx) {
    match &asunto.descarga {
        Some(id) => crate::entregar::hacer(s, id, Que::Quitar, tx),
        None => con_el_suyo(s, asunto, Que::Papelera, tx),
    }
}

/// Lo mismo que hace su menú en la Biblioteca.
fn con_el_suyo(s: &mut State, asunto: &Asunto, que: Que, tx: &mut Tx) {
    let suya = s.biblioteca.fichas.iter().find(|f| f.e.ruta == asunto.ruta);
    match suya.map(|f| f.e.id) {
        Some(id) => biblioteca::acciones::hacer(s, &[id], que, tx),
        None => {
            let nombre = asunto.ruta.file_name().unwrap_or_default();
            s.avisar(
                Tono::Mal(Sujeto::llamado(nombre.to_string_lossy())),
                t!("Ya no está en su sitio"),
            );
        }
    }
}

/// Los que no se abren aquí y sí se puede ver qué llevan: el análisis también los mira por dentro.
#[must_use]
pub fn trae_cosas(ruta: &Path) -> bool {
    ruta.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["deb", "rpm", "iso", "dmg"]
            .iter()
            .any(|t| e.eq_ignore_ascii_case(t))
    })
}

/// Enseña lo que lleva dentro, sin descomprimirlo ni instalar nada.
pub fn ver_lo_que_trae(s: &mut State, descarga: Option<&str>, ruta: &Path) {
    // De una imagen de macOS lo que importa es la app que trae, y no los trozos de los que está hecha.
    let imagen = ruta
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dmg"));
    let como = if imagen {
        Especie::Programa
    } else {
        Especie::Comprimido
    };
    visor::abrir_como(s, descarga, ruta, como);
}

pub(crate) fn buscar_programa(s: &mut State, nombre: &str) {
    s.ir_a(crate::state::Pantalla::Buscar);
    s.abierto = None;
    s.consulta = rune::TextEdit::new(nombre);
    s.categoria = Some(Category::Programas);
    runtime::buscar(s);
}

/// El nombre de un programa sin lo que le ponen a su archivo: «vlc-3.0.21-win64.exe» es «vlc».
pub(crate) fn sin_version(ruta: &Path) -> String {
    const SOBRAN: [&str; 32] = [
        "setup",
        "install",
        "installer",
        "instalador",
        "win",
        "win32",
        "win64",
        "windows",
        "x64",
        "x86",
        "x86_64",
        "amd64",
        "arm64",
        "aarch64",
        "i386",
        "i686",
        "all",
        "linux",
        "gnu",
        "ubuntu",
        "debian",
        "portable",
        "full",
        "latest",
        "release",
        "stable",
        "final",
        "bit",
        "64bit",
        "32bit",
        "universal",
        "android",
    ];
    let base = ruta.file_stem().unwrap_or_default().to_string_lossy();
    let mut quedan: Vec<&str> = Vec::new();
    for parte in base.split(['-', '_', ' ', '+', '(', ')', '[', ']']) {
        let bajo = parte.to_lowercase();
        let version = bajo
            .trim_start_matches('v')
            .starts_with(|c: char| c.is_ascii_digit());
        // Lo que va detrás de la versión ya no es el nombre; delante puede haber un «setup».
        if version && !quedan.is_empty() {
            break;
        }
        if !parte.is_empty() && !version && !SOBRAN.contains(&bajo.as_str()) {
            quedan.push(parte);
        }
    }
    if quedan.is_empty() {
        base.into_owned()
    } else {
        quedan.join(" ")
    }
}

/// ¿Hay que explicarlo, porque la app no lo enseña?
pub fn hace_falta(ruta: &Path) -> bool {
    matches!(
        Especie::de(ruta),
        Especie::Otro | Especie::Programa | Especie::Modelo
    )
}

/// Lo que es, como título.
pub fn titulo(a: &Asunto) -> String {
    match (a.formato(), &a.segun_macos) {
        (Some(f), _) => f.que.to_owned(),
        (None, Some(que)) => que.clone(),
        (None, None) if a.mirando => t!("Un archivo").to_owned(),
        (None, None) => t!("Un archivo que no se reconoce").to_owned(),
    }
}

/// Por qué su nombre no lo dice, si no lo dice.
pub fn por_que_no_lo_dice(a: &Asunto) -> Option<String> {
    a.por_dentro?;
    Some(match a.ruta.extension().and_then(|e| e.to_str()) {
        Some(e) => tf!("Su nombre acaba en .{e}, pero por dentro es esto"),
        None => t!("Su nombre no lo dice: se ha mirado por dentro").to_owned(),
    })
}

/// Con qué dibujo se enseña.
pub fn dibujo(a: &Asunto) -> &'static rune::Icon {
    let Some(f) = a.formato() else {
        return &icons::grande::DOCUMENTO;
    };
    // De lo que no se enseña aquí, lo que es lo dice a qué se pasa o cómo se llama.
    let pasa_a = |cuales: &[&str]| {
        f.se_pasa_a
            .is_some_and(|(_, a)| a.split(',').any(|e| cuales.contains(&e)))
    };
    let se_llama = |cuales: &[&str]| cuales.iter().any(|c| f.que.starts_with(c));
    match f.familia {
        _ if f.sistema == Sistema::Consola => &icons::grande::JUEGO,
        Familia::Video => &icons::grande::PELICULA,
        Familia::Musica => &icons::grande::MUSICA,
        Familia::Libro => &icons::grande::LIBRO,
        Familia::Documento => &icons::grande::DOCUMENTO,
        Familia::Comic => &icons::grande::COMIC,
        Familia::Programa => &icons::grande::PROGRAMA,
        Familia::Modelo => &icons::grande::MODELO,
        Familia::Imagen => &icons::grande::IMAGEN,
        // La caja, solo para lo que lleva cosas dentro.
        Familia::Comprimido => &icons::grande::OTROS,
        _ if se_llama(&[t!("Comprimido"), t!("Disco"), t!("Imagen de")]) => &icons::grande::OTROS,
        _ if pasa_a(&["png", "jpg", "svg"])
            || se_llama(&[t!("Proyecto de un programa de dibujo")]) =>
        {
            &icons::grande::IMAGEN
        }
        _ if se_llama(&[t!("Libro")]) => &icons::grande::LIBRO,
        _ if se_llama(&[
            t!("Música"),
            t!("Audiolibro"),
            t!("Canción"),
            t!("Partitura"),
        ]) =>
        {
            &icons::grande::MUSICA
        }
        Familia::Otro => &icons::grande::DOCUMENTO,
    }
}

/// Una línea de lo que hay que saber.
#[derive(Clone, Debug)]
pub struct Renglon {
    pub icono: &'static rune::Icon,
    pub dicho: String,
    pub detalle: Option<String>,
    /// Lleva su color.
    pub riesgo: Riesgo,
}

/// Lo que hay que saber, por orden: el riesgo, qué lo abre y si va en este Mac. Tres como mucho.
pub fn renglones(a: &Asunto) -> Vec<Renglon> {
    let uno = |icono, dicho: String, detalle: Option<String>| Renglon {
        icono,
        dicho,
        detalle,
        riesgo: Riesgo::Ninguno,
    };
    let mut hay: Vec<Renglon> = a.traba.map(Traba::renglon).into_iter().collect();
    if a.con_malware() {
        return hay;
    }
    let suya = |app: &String| uno(&icons::PROGRAMA, tf!("En este Mac ya lo abre {app}"), None);
    let Some(f) = a.formato() else {
        hay.extend(a.app.as_ref().map(suya));
        hay.push(uno(
            &icons::INFO,
            t!("Por dentro no se parece a nada conocido").to_owned(),
            // Con algo que lo abre ya se sabe de quién es.
            a.app.is_none().then(|| {
                t!("Puede ser de un programa concreto. No pasa nada por dejarlo donde está")
                    .to_owned()
            }),
        ));
        return hay;
    };
    let ajeno = f.sistema.ajeno();
    // De lo de otro sistema, lo primero es que aquí no va: su riesgo es en el otro.
    if let Some(sistema) = ajeno {
        hay.push(uno(
            &icons::PORTATIL,
            tf!("Es para {sistema}: en este Mac no funciona"),
            f.nota
                .filter(|n| !n.starts_with("En un Mac no"))
                .map(str::to_owned),
        ));
    }
    hay.push(match f.al_abrir {
        AlAbrir::Lee => uno(&icons::SALUD, f.al_abrir.dicho().to_owned(), None),
        _ => Renglon {
            riesgo: Riesgo::Cuidado,
            ..uno(
                &icons::ALERTA,
                f.al_abrir.dicho().to_owned(),
                f.al_abrir.consejo().map(str::to_owned),
            )
        },
    });
    if a.se_ve_aqui() {
        if a.traba.is_none() {
            hay.push(uno(
                &icons::ABRIR,
                t!("Se abre aquí mismo").to_owned(),
                None,
            ));
        }
    } else if let Some(app) = &a.app {
        hay.push(suya(app));
    } else if let Some(p) = f.programas.first() {
        hay.push(uno(
            &icons::PROGRAMA,
            tf!("Lo abre {}, gratis", p.nombre),
            Some(match (p.con_huella, a_que_lo_pasa(f)) {
                (true, None) => t!("Se instala desde aquí, comprobado").to_owned(),
                (false, None) => t!("Se descarga de su página").to_owned(),
                (true, Some(a)) => tf!("Lo pasa a {a}. Se instala desde aquí, comprobado"),
                (false, Some(a)) => tf!("Lo pasa a {a}. Se descarga de su página"),
            }),
        ));
    }
    if ajeno.is_none()
        && let Some(nota) = f.nota
    {
        hay.push(uno(&icons::INFO, nota.to_owned(), None));
    }
    hay.truncate(3);
    hay
}

/// Algo a lo que lo pasa la propia app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Salida {
    /// Una copia de una imagen.
    Imagen(FormatoDeImagen),
    /// Un vídeo que entiende cualquier tele.
    Tele,
}

/// A qué se pasa desde aquí, con su nombre. Lo que hace otro programa se dice en la línea de ese programa.
pub fn salidas(a: &Asunto) -> Vec<(&'static str, Salida)> {
    if a.traba.is_some() {
        return Vec::new();
    }
    let Some((Quien::Aqui, cuales)) = a.formato().and_then(|f| f.se_pasa_a) else {
        return Vec::new();
    };
    cuales
        .split(',')
        .filter_map(|e| {
            if e == "tele" {
                return Some((t!("Para la tele"), Salida::Tele));
            }
            let i = FormatoDeImagen::TODOS
                .into_iter()
                .find(|i| i.extension() == e)?;
            Some((i.nombre(), Salida::Imagen(i)))
        })
        .collect()
}

/// A qué lo pasa el programa que lo abre: «PNG o PDF».
fn a_que_lo_pasa(f: &formatos::Formato) -> Option<String> {
    let (Quien::Programa, cuales) = f.se_pasa_a? else {
        return None;
    };
    let cuales = cuales.to_uppercase();
    Some(match cuales.rsplit_once(',') {
        Some((antes, ultimo)) => tf!("{} o {ultimo}", antes.replace(',', ", ")),
        None => cuales,
    })
}

/// Pasa el del cuadro, y lo cierra.
pub fn pasar_el_del_cuadro(s: &mut State, salida: Salida) {
    if let Some(Dialogo::QueEs(asunto)) = s.dialogo.take() {
        pasar(s, &asunto, salida);
    }
}

/// Deja al lado una copia en otro formato. El original no cambia, y se puede deshacer.
pub(crate) fn pasar(s: &mut State, asunto: &Asunto, salida: Salida) {
    let ruta = asunto.ruta.clone();
    let nombre = ruta
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    match salida {
        Salida::Tele => crate::biblioteca::acciones::convertir(s, &nombre, ruta, Para::Tele),
        Salida::Imagen(formato) => {
            crate::biblioteca::acciones::pasar_imagen(s, &nombre, ruta, formato);
        }
    }
}

/// Lo que pone el botón. Nada si no queda más que cerrar.
pub fn verbo(a: &Asunto) -> Option<String> {
    if a.con_malware() {
        // Con puntos si antes pregunta.
        return Some(if a.descarga.is_some() {
            t!("Quitarlo…").to_owned()
        } else {
            t!("Mover a la Papelera").to_owned()
        });
    }
    if a.se_analiza() {
        return Some(t!("Analizar ahora").to_owned());
    }
    Some(match (a.paso(), &a.app) {
        (Paso::Verlo, _) => t!("Verlo").to_owned(),
        (Paso::Descomprimir, _) => t!("Abrirlo").to_owned(),
        (Paso::Instalar(p), _) => tf!("Buscar {}", p.nombre),
        (Paso::IrAPor(p), _) => tf!("Ir a la página de {}", p.nombre),
        (Paso::BuscarParaMac, _) => t!("Buscar su versión para Mac").to_owned(),
        (Paso::Leer(_) | Paso::ConMacos, Some(app)) => tf!("Abrir con {app}"),
        (Paso::Leer(_) | Paso::ConMacos, None) if a.traba.is_some_and(|t| !t.en_el_finder) => {
            return None;
        }
        (Paso::Leer(_) | Paso::ConMacos, None) => t!("Mostrar en el Finder").to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn de_un_programa_se_busca_su_nombre_y_no_el_de_su_archivo() {
        for (archivo, nombre) in [
            ("vlc-3.0.21-win64.exe", "vlc"),
            ("Setup_Audacity 3.7.exe", "Audacity"),
            ("OBS-Studio-31.0-Windows-Installer.exe", "OBS Studio"),
            ("firefox_133.0_amd64.deb", "firefox"),
            ("7z2409-x64.exe", "7z2409-x64"),
            ("setup.exe", "setup"),
        ] {
            assert_eq!(sin_version(Path::new(archivo)), nombre, "{archivo}");
        }
    }

    #[test]
    fn de_un_paquete_de_otro_sistema_se_ve_lo_que_trae() {
        for (nombre, si) in [
            ("a.deb", true),
            ("a.DMG", true),
            ("a.exe", false),
            ("a", false),
        ] {
            assert_eq!(trae_cosas(Path::new(nombre)), si, "{nombre}");
        }
    }

    #[test]
    fn de_todo_se_explica_algo_y_se_ofrece_un_paso() {
        for e in formatos::extensiones() {
            let a = Asunto::de(Path::new(&format!("/tmp/algo.{e}")), None);
            let hay = renglones(&a);
            assert!((1..=3).contains(&hay.len()), "{e}: {hay:?}");
            let mayor = hay.iter().map(|r| r.riesgo).max();
            assert_eq!(mayor, Some(a.riesgo()), "{e}: {hay:?}");
            assert!(verbo(&a).is_some(), "{e}");
            // Lo que hace la app lo hace de verdad: ninguna ficha suya se queda sin saber cómo.
            if let Some((Quien::Aqui, cuales)) = a.formato().and_then(|f| f.se_pasa_a) {
                assert_eq!(salidas(&a).len(), cuales.split(',').count(), "{e}");
            }
            assert_eq!(
                hace_falta(&a.ruta),
                matches!(
                    Especie::de(&a.ruta),
                    Especie::Otro | Especie::Programa | Especie::Modelo
                ),
                "{e}: {:?}",
                Especie::de(&a.ruta)
            );
        }
        let nada = Asunto::de(Path::new("/tmp/algo"), None);
        assert_eq!(renglones(&nada).len(), 1);
        // Sin analizar no se ve, no se descomprime, no se copia y no se abre con nada.
        for e in formatos::extensiones() {
            let mut a = Asunto::de(Path::new(&format!("/tmp/algo.{e}")), None);
            let sin_analizar = Traba {
                porque: Porque::SinAnalizar,
                en_el_finder: true,
            };
            a.traba = Some(sin_analizar);
            assert!(
                !matches!(a.paso(), Paso::Verlo | Paso::Descomprimir | Paso::Leer(_)),
                "{e}"
            );
            assert!(salidas(&a).is_empty(), "{e}");
            assert_eq!(renglones(&a)[0].riesgo, Riesgo::Cuidado, "{e}");
            assert_eq!(verbo(&a).as_deref(), Some("Analizar ahora"), "{e}");
        }
        // Con malware no se busca con qué abrirlo, y si el menú no lo enseña en el Finder, el cuadro tampoco.
        let mut malo = Asunto::de(Path::new("/tmp/a.xcf"), None);
        malo.traba = Traba::de(Acceso::Libre, true, false);
        assert_eq!(verbo(&malo).as_deref(), Some("Mover a la Papelera"));
        assert_eq!(malo.riesgo(), Riesgo::Malware);
        assert_eq!(renglones(&malo).len(), 1);
        malo.descarga = Some("rqbit:1".to_owned());
        assert_eq!(verbo(&malo).as_deref(), Some("Quitarlo…"));
        assert_eq!(Traba::de(Acceso::Libre, false, true), None);
        let exe = Asunto::de(Path::new("/tmp/a.exe"), None);
        assert!(renglones(&exe)[0].dicho.contains("en este Mac no funciona"));
        // Lo que pasa GIMP se dice donde GIMP, y no como algo que se pueda pulsar.
        let ktx = Asunto::de(Path::new("/tmp/a.ktx"), None);
        assert!(salidas(&ktx).is_empty());
        let detalle = renglones(&ktx).pop().and_then(|r| r.detalle);
        assert!(detalle.is_some_and(|d| d.starts_with("Lo pasa a PNG")));
        let pdf = Asunto::de(Path::new("/tmp/algo"), Some("pdf"));
        assert_eq!(
            (pdf.paso(), pdf.especie()),
            (Paso::Verlo, Especie::Documento)
        );
    }
}
