//! Los avisos de macOS: qué dicen, qué botones llevan y adónde lleva pulsarlos. Los ve cualquiera que pase por
//! delante del Mac: lo de adultos no se nombra, ni se dice que lo sea, si la persona no lo ha encendido.
//!
//! De lo que termina se avisa cuando acaba el análisis, y si es malo solo lo dice quien lo aparta. Si el análisis
//! tarda demasiado se avisa igual, así que ningún botón toca el archivo por su cuenta: piden lo mismo que los de la
//! descarga, y con las mismas garantías.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rune::Tx;
use rune_notify::{Click, Notification, NotificationImage};
use undaload_brain::acciones::Panel;
use undaload_engines::EngineKind;

use crate::caratulas;
use crate::continuar;
use crate::descarga::{self, Que};
use crate::entregar;
use crate::errores::Sujeto;
use crate::reproduccion::Clase;
use crate::runtime;
use crate::sin_ver;
use crate::sistema;
use crate::state::{Dialogo, Fila, Pantalla, State, Tono, Verificacion};

/// Con qué clave viaja en el aviso adónde lleva.
const DESTINO: &str = "destino";

/// Un botón del aviso. macOS enseña dos; pulsarlo no trae la app delante.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boton {
    Ver,
    Leer,
    Escuchar,
    Instalar,
    Actualizar,
    /// El programa que trae, que ya está puesto.
    Programa,
    Abrir,
    Finder,
    /// A Ajustes del Sistema, a dar el permiso que falta.
    Permitir,
}

impl Boton {
    const TODOS: [Self; 9] = [
        Self::Ver,
        Self::Leer,
        Self::Escuchar,
        Self::Instalar,
        Self::Actualizar,
        Self::Programa,
        Self::Abrir,
        Self::Finder,
        Self::Permitir,
    ];

    fn clave(self) -> &'static str {
        match self {
            Self::Ver => "ver",
            Self::Leer => "leer",
            Self::Escuchar => "escuchar",
            Self::Instalar => "instalar",
            Self::Actualizar => "actualizar",
            Self::Programa => "abrir-app",
            Self::Abrir => "abrir",
            Self::Finder => "finder",
            Self::Permitir => "permitir",
        }
    }

    fn nombre(self) -> &'static str {
        match self {
            Self::Ver => t!("Ver"),
            Self::Leer => t!("Leer"),
            Self::Escuchar => t!("Escuchar"),
            Self::Instalar => t!("Instalar"),
            Self::Actualizar => t!("Actualizar"),
            Self::Programa | Self::Abrir => t!("Abrir"),
            Self::Finder => t!("Mostrar en el Finder"),
            Self::Permitir => t!("Abrir Ajustes"),
        }
    }
}

/// Adónde lleva pulsarlo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destino {
    /// A esa descarga.
    Descarga(String),
    /// A lo nuevo de lo que se sigue y a lo de esta noche, que salen en Descargas.
    Descargas,
    /// A lo que hay que hacer con los puertos.
    Puertos,
    /// A lo que manda alguien de casa y espera un sí.
    Compartir,
    /// A la conversación con el asistente.
    Asistente,
    /// Al informe del último análisis.
    Informe,
    /// A las fuentes, donde están las webs que se acaban de buscar.
    Fuentes,
    /// A la búsqueda privada, en Ajustes: ahí se ve por dónde se va y se puede esperar a Tor.
    Privada,
}

impl Destino {
    fn clave(&self) -> String {
        match self {
            Self::Descarga(id) => format!("descarga:{id}"),
            Self::Descargas => "descargas".to_owned(),
            Self::Puertos => "puertos".to_owned(),
            Self::Compartir => "compartir".to_owned(),
            Self::Asistente => "asistente".to_owned(),
            Self::Informe => "informe".to_owned(),
            Self::Fuentes => "fuentes".to_owned(),
            Self::Privada => "privada".to_owned(),
        }
    }

    fn de_clave(clave: &str) -> Option<Self> {
        match clave {
            "descargas" => Some(Self::Descargas),
            "puertos" => Some(Self::Puertos),
            "compartir" => Some(Self::Compartir),
            "asistente" => Some(Self::Asistente),
            "informe" => Some(Self::Informe),
            "fuentes" => Some(Self::Fuentes),
            "privada" => Some(Self::Privada),
            otra => Some(Self::Descarga(otra.strip_prefix("descarga:")?.to_owned())),
        }
    }
}

/// Un aviso, antes de dárselo a macOS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvisoDelMac {
    /// Otro con el mismo sustituye a este.
    pub id: String,
    pub titulo: String,
    pub cuerpo: String,
    pub botones: Vec<Boton>,
    pub destino: Destino,
    /// Su carátula, de las que ya tiene la app.
    pub imagen: Option<PathBuf>,
    /// macOS junta los que llevan el mismo.
    pub grupo: Option<String>,
}

impl AvisoDelMac {
    pub fn nuevo(id: &str, titulo: &str, cuerpo: &str, destino: Destino) -> Self {
        Self {
            id: id.to_owned(),
            titulo: undaload_idioma::frase(titulo).into_owned(),
            cuerpo: undaload_idioma::frase(cuerpo).into_owned(),
            botones: Vec::new(),
            destino,
            imagen: None,
            grupo: None,
        }
    }

    pub fn con(mut self, botones: Vec<Boton>) -> Self {
        self.botones = botones;
        self
    }

    /// Es de esa serie: va con los suyos y con su carátula. Solo si se puede nombrar.
    pub(crate) fn de_la_serie(mut self, s: &State, nombre: &str) -> Self {
        let clave = continuar::clave_de_serie(nombre);
        self.imagen = caratulas::carpeta(s)
            .map(|c| caratulas::archivo(&c, &caratulas::clave(&clave, None)))
            .filter(|a| a.is_file());
        self.grupo = Some(clave);
        self
    }

    /// Lo que macOS devuelve tal cual al pulsarlo.
    pub(crate) fn lo_que_vuelve(&self) -> Vec<(String, String)> {
        vec![(DESTINO.to_owned(), self.destino.clave())]
    }

    pub(crate) fn para_macos(&self) -> Notification {
        let aviso = Notification::new(&*self.id, &*self.titulo).body(&*self.cuerpo);
        let aviso = self
            .lo_que_vuelve()
            .into_iter()
            .fold(aviso, |a, (clave, valor)| a.info(clave, valor));
        let aviso = match &self.imagen {
            Some(ruta) => aviso.image(NotificationImage::path(ruta)),
            None => aviso,
        };
        let aviso = match &self.grupo {
            Some(grupo) => aviso.group(grupo),
            None => aviso,
        };
        self.botones
            .iter()
            .fold(aviso, |a, b| a.action(b.clave(), b.nombre()))
    }
}

/// Una descarga ha terminado, o ya se puede ver.
pub(crate) fn de_descarga(s: &State, id: &str, titulo: &str, nombre: &str) -> AvisoDelMac {
    let f = s.fila_por_id(id);
    AvisoDelMac {
        imagen: f.as_ref().and_then(|f| caratula(s, f)),
        grupo: f.as_ref().and_then(|f| grupo(s, f)),
        ..AvisoDelMac::nuevo(
            id,
            titulo,
            &discreto(s, id, nombre),
            Destino::Descarga(id.to_owned()),
        )
    }
    .con(botones(s, id))
}

/// Los archivos de una descarga en los que se busca su carátula.
const SE_MIRAN: usize = 8;

/// La carátula de una descarga, si se puede enseñar y ya se tiene. De lo que aún no se sabe si está limpio, ninguna.
fn caratula(s: &State, f: &Fila) -> Option<PathBuf> {
    if !crate::fuera::se_puede_ver(s, f) || descarga::acceso(s, f) != descarga::Acceso::Libre {
        return None;
    }
    let carpeta = caratulas::carpeta(s)?;
    let guardada = |clave: &str| {
        let suya = caratulas::archivo(&carpeta, clave);
        suya.is_file().then_some(suya)
    };
    let propia = Path::new(f.ruta.as_deref()?);
    let suyos: Vec<PathBuf> = match Clase::de(propia) {
        Some(_) => vec![propia.to_owned()],
        // Una carpeta, por lo que trae.
        None => continuar::rutas_de(s, f)
            .into_iter()
            .take(SE_MIRAN)
            .map(|r| propia.join(r))
            .collect(),
    };
    suyos.iter().find_map(|ruta| match Clase::de(ruta)? {
        Clase::Audio => crate::musica::archivo_de_caratula(s, ruta),
        Clase::Video => guardada(&caratulas::de_un_archivo(ruta, &f.id).0)
            .or_else(|| guardada(&caratulas::clave(&continuar::obra_de(&f.id, ruta), None))),
    })
}

/// Con cuáles se junta: los de su serie o, si no es de ninguna, los que se guardan en la misma carpeta. Los de lo que
/// no se puede nombrar van sueltos: juntarlos diría que tienen algo que ver.
fn grupo(s: &State, f: &Fila) -> Option<String> {
    if !crate::fuera::se_puede_decir(s, f) {
        return None;
    }
    let ruta = Path::new(f.ruta.as_deref().unwrap_or(&f.nombre));
    let suya = continuar::identificar(ruta);
    if suya.de_serie() {
        return Some(suya.obra(&f.id));
    }
    let carpeta = ruta.parent().filter(|c| c.is_absolute())?;
    // Lo que cae en la de siempre no tiene más en común que haberse bajado.
    (carpeta != s.entorno.carpeta_de_descargas()).then(|| format!("carpeta:{}", carpeta.display()))
}

/// Lo que se espera al análisis para avisar: con el antivirus instalándose, o con otras muchas delante, tarda.
const PACIENCIA: Duration = Duration::from_secs(10 * 60);

/// Algo que ha terminado y de lo que aún no se ha avisado.
#[derive(Clone, Debug)]
pub struct PorContar {
    id: String,
    nombre: String,
    desde: Instant,
}

/// Acaban de terminar estas. Se cuenta (aviso, voz y sonido) al saber que están limpias: decirlo antes es invitar a
/// abrir algo que quizá es malo, y de lo malo ya avisa quien lo aparta. De lo que no se va a mirar, ya.
pub(crate) fn al_terminar(s: &mut State, terminadas: Vec<(String, String)>) {
    let (esperan, ya): (Vec<_>, Vec<_>) = terminadas
        .into_iter()
        .partition(|(id, _)| falta_mirarla(s, id));
    let desde = Instant::now();
    s.por_contar.extend(
        esperan
            .into_iter()
            .map(|(id, nombre)| PorContar { id, nombre, desde }),
    );
    let buenas: Vec<_> = ya
        .into_iter()
        .filter(|(id, _)| !crate::reproduccion::con_malware(s, id))
        .collect();
    contar(s, *TERMINADA, &buenas);
}

textos! { const TERMINADA: &str = t!("Descarga terminada"); }
textos! { const SIN_ACABAR: &str = t!("Ha llegado: buscando malware"); }

/// ¿Se va a analizar y aún no se sabe cómo está? Es lo mismo que mira `runtime::por_analizar`.
fn falta_mirarla(s: &State, id: &str) -> bool {
    if s.entorno.cuarentena().is_none() || s.propias.contains(id) {
        return false;
    }
    let mirada = matches!(
        s.verificaciones.get(id),
        Some(Verificacion::Hecha(_) | Verificacion::Fallo(_))
    );
    let Some(suya) = s.fila_por_id(id).filter(|_| !mirada) else {
        return false;
    };
    let es_carpeta = suya.ruta.as_deref().is_some_and(|r| Path::new(r).is_dir());
    suya.motor == EngineKind::Rqbit
        || undaload_engines::store::carpetas::es_recibida(id)
        || !es_carpeta
}

/// Ya se sabe cómo está.
pub(crate) fn al_analizar(s: &mut State, id: &str) {
    let Some(i) = s.por_contar.iter().position(|p| p.id == id) else {
        return;
    };
    let limpia = s
        .verificaciones
        .get(id)
        .is_some_and(crate::vista::es_limpia);
    if limpia && crate::programas::visto::se_va_a_saber(s, id) {
        return;
    }
    let PorContar { id, nombre, .. } = s.por_contar.remove(i);
    let titulo = match s.verificaciones.get(&id) {
        _ if crate::reproduccion::con_malware(s, &id) => return,
        Some(v) if crate::vista::es_limpia(v) => *TERMINADA,
        _ => t!("Ha llegado, pero no se ha podido comprobar entera"),
    };
    contar(s, titulo, &[(id, nombre)]);
}

/// Ya se sabe qué trae algún paquete: los avisos que lo esperaban salen.
pub(crate) fn al_mirar(s: &mut State) {
    let esperan: Vec<String> = s
        .por_contar
        .iter()
        .filter(|p| {
            matches!(
                s.verificaciones.get(&p.id),
                Some(Verificacion::Hecha(_) | Verificacion::Fallo(_))
            )
        })
        .map(|p| p.id.clone())
        .collect();
    for id in esperan {
        al_analizar(s, &id);
    }
}

/// Nada espera para siempre: si el análisis no acaba, se dice en qué está.
pub(crate) fn al_pasar_el_rato(s: &mut State, ahora: Instant) {
    let (tarde, siguen): (Vec<_>, Vec<_>) = std::mem::take(&mut s.por_contar)
        .into_iter()
        .partition(|p| ahora.saturating_duration_since(p.desde) >= PACIENCIA);
    s.por_contar = siguen;
    let tarde: Vec<_> = tarde
        .into_iter()
        .filter(|p| s.fila_por_id(&p.id).is_some())
        .map(|p| (p.id, p.nombre))
        .collect();
    contar(s, *SIN_ACABAR, &tarde);
}

/// Lo dice la voz, suena y sale un aviso.
fn contar(s: &mut State, titulo: &str, cuales: &[(String, String)]) {
    if cuales.is_empty() {
        return;
    }
    let titulos: Vec<String> = cuales.iter().map(|(_, nombre)| nombre.clone()).collect();
    s.anuncios.extend(runtime::frases(titulo, &titulos));
    // Aún sin saber cómo está no hay nada que celebrar.
    if titulo != *SIN_ACABAR {
        crate::momentos::al_terminar(s, cuales);
    }
    // De lo de esta noche avisa quien lo pidió, cuando ya se puede ver.
    let cuales: Vec<_> = cuales
        .iter()
        .filter(|(id, _)| !crate::noche::es_de_esta_noche(s, id))
        .collect();
    if !s.preferencias.avisar {
        return;
    }
    if sistema::sin_permiso(s.permiso_avisos) {
        match &cuales[..] {
            [] => {}
            [(_, nombre)] => s.avisar_de(Tono::Bien, titulo, nombre),
            _ => s.avisar(Tono::Bien, tf!("Han terminado {} descargas", cuales.len())),
        }
        return;
    }
    for (id, nombre) in cuales {
        let aviso = de_descarga(s, id, titulo, nombre);
        sistema::avisar(s.permiso_avisos, &aviso);
    }
}

/// Cómo se nombra una descarga donde lo puede leer cualquiera.
pub(crate) fn discreto(s: &State, id: &str, nombre: &str) -> String {
    let adulta = || match s.fila_por_id(id) {
        Some(f) => continuar::es_adulta_la_fila(s, &f),
        None => continuar::se_pidio_de_adultos(s, id) || es_de_adultos(nombre),
    };
    if crate::fuera::se_calla(s, adulta) || crate::fuera::se_pidio_en_privado(s, id) {
        t!("Una de tus descargas").to_owned()
    } else {
        nombre.to_owned()
    }
}

/// ¿Lo dice su propio título?
pub(crate) fn es_de_adultos(titulo: &str) -> bool {
    continuar::identificar(Path::new(titulo)).es_adulta()
}

/// Lo mismo que su botón grande, si cabe en una palabra; lo demás se abre con su app, si no es un programa. En el
/// Finder está siempre.
fn botones(s: &State, id: &str) -> Vec<Boton> {
    let Some(f) = s.fila_por_id(id) else {
        return Vec::new();
    };
    let opciones = descarga::opciones(s, &f);
    let toca = descarga::como_se_usa(s, &f, &opciones);
    let nombre = toca
        .and_then(|q| descarga::ofrece(&opciones, q))
        .map(|o| o.nombre.as_str());
    // El botón se elige por su nombre en español, se enseñe en el que se enseñe.
    let nombre = ["Leer", "Escuchar", "Ver", "Actualizar"]
        .into_iter()
        .find(|n| nombre == Some(undaload_idioma::texto(n)));
    let primero = match (toca, nombre) {
        (Some(Que::Ver), Some("Leer")) => Some(Boton::Leer),
        (Some(Que::Ver), Some("Escuchar")) => Some(Boton::Escuchar),
        (Some(Que::Ver), Some("Ver")) => Some(Boton::Ver),
        (Some(Que::Instalar), Some("Actualizar")) => Some(Boton::Actualizar),
        (Some(Que::Instalar), _) => Some(Boton::Instalar),
        (Some(Que::AbrirApp), _) => Some(Boton::Programa),
        // Mientras el análisis no acaba solo se ve lo que se ve al bajar.
        _ if crate::reproduccion::que_ver(s, &f).is_some() => Some(Boton::Ver),
        _ => descarga::se_abre(&f).then_some(Boton::Abrir),
    };
    primero.into_iter().chain([Boton::Finder]).collect()
}

/// Lo que se ha pulsado: el aviso, o uno de sus botones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pulsado {
    destino: Destino,
    boton: Option<Boton>,
}

impl Pulsado {
    /// Los de una versión anterior no decían adónde llevan: eran de una descarga.
    pub fn de(clic: &Click) -> Self {
        let destino = clic.get(DESTINO).and_then(Destino::de_clave);
        Self {
            destino: destino.unwrap_or_else(|| Destino::Descarga(clic.id.clone())),
            boton: Boton::TODOS
                .into_iter()
                .find(|b| Some(b.clave()) == clic.action()),
        }
    }
}

/// Se ha pulsado un aviso. Puede ser lo que abre la app: si es de una descarga y aún no se sabe cuáles hay, se
/// hace en cuanto se sepa.
pub(crate) fn pulsar(s: &mut State, que: Pulsado, tx: &mut Tx) {
    s.bandeja.cerrar_panel();
    match &que.destino {
        Destino::Descarga(id) if s.fila_por_id(id).is_none() => {
            if que
                .boton
                .is_none_or(|b| !matches!(b, Boton::Abrir | Boton::Finder | Boton::Programa))
            {
                sistema::abrir_ventana();
            }
            s.aviso_pulsado = Some(que);
        }
        Destino::Descarga(id) => {
            let id = id.clone();
            en_su_descarga(s, &id, que.boton, tx);
        }
        Destino::Descargas => {
            sistema::abrir_ventana();
            s.ir_a(Pantalla::Descargas);
        }
        Destino::Puertos if que.boton == Some(Boton::Permitir) => {
            if !sistema::abrir_panel(Panel::Red) {
                s.avisar(
                    crate::state::Tono::Mal(Sujeto::LaApp),
                    t!("No se han podido abrir los Ajustes del Sistema"),
                );
            }
        }
        Destino::Puertos => {
            sistema::abrir_ventana();
            s.abrir(Dialogo::Puertos { comprobado: false });
        }
        Destino::Informe => {
            sistema::abrir_ventana();
            crate::llegar::examen::abrir(s);
        }
        Destino::Fuentes => {
            sistema::abrir_ventana();
            s.ir_a(Pantalla::Fuentes);
        }
        Destino::Privada => {
            sistema::abrir_ventana();
            crate::vista::ajustes::abrir_la_privada(s);
        }
        Destino::Compartir => {
            sistema::abrir_ventana();
            s.ir_a(Pantalla::Compartir);
        }
        Destino::Asistente => {
            sistema::abrir_ventana();
            s.ir_a(Pantalla::Asistente);
        }
    }
}

/// Lo que esperaba a saber qué descargas hay. Si ya no está en la lista, se enseña la lista.
pub(crate) fn atender(s: &mut State, tx: &mut Tx) {
    let Some(que) = s.aviso_por_hacer.take() else {
        return;
    };
    let Destino::Descarga(id) = &que.destino else {
        return;
    };
    if s.fila_por_id(id).is_some() {
        let id = id.clone();
        en_su_descarga(s, &id, que.boton, tx);
    } else {
        sistema::abrir_ventana();
        s.ir_a(Pantalla::Descargas);
        s.avisar(
            crate::state::Tono::Mal(Sujeto::LaApp),
            t!("Esa descarga ya no está en la lista"),
        );
    }
}

fn en_su_descarga(s: &mut State, id: &str, boton: Option<Boton>, tx: &mut Tx) {
    let que = match boton {
        None | Some(Boton::Permitir) => None,
        Some(Boton::Ver | Boton::Leer | Boton::Escuchar) => Some(Que::Ver),
        Some(Boton::Instalar | Boton::Actualizar) => Some(Que::Instalar),
        Some(Boton::Programa) => Some(Que::AbrirApp),
        Some(Boton::Abrir) => Some(Que::Abrir),
        Some(Boton::Finder) => Some(Que::Finder),
    };
    // Abrir otra app o el Finder no trae esta delante, salvo que haya algo que explicar: que aún se está
    // analizando, que no se pudo dar por bueno o que ya no está.
    let callada = matches!(que, Some(Que::Abrir | Que::Finder | Que::AbrirApp))
        && s.fila_por_id(id).is_some_and(|f| {
            descarga::acceso(s, &f) == descarga::Acceso::Libre
                && que.is_some_and(|q| descarga::ofrece(&descarga::opciones(s, &f), q).is_some())
                && descarga::lo_suyo(s, &f).iter().any(|r| r.exists())
        });
    if !callada {
        sistema::abrir_ventana();
        s.ir_a(Pantalla::Descargas);
        runtime::mirar(s, Some(id.to_owned()));
    }
    sin_ver::visto(s, id);
    if let Some(que) = que {
        entregar::hacer(s, id, que, tx);
    }
}

#[cfg(test)]
mod tests {
    use undaload_engines::verificacion::Resumen;

    use super::*;

    /// Con una descarga recién terminada que se va a analizar.
    fn recien_terminada() -> State {
        let mut s = State {
            permiso_avisos: Some(rune_notify::Permission::Denied),
            ..State::default()
        };
        s.entorno
            .poner_carpetas("/no/cuarentena".into(), "/no/trabajo".into());
        s.transferencias = vec![undaload_engines::Transferencia {
            infohash: "aa".into(),
            nombre: "Obra".into(),
            progreso: 100.0,
            estado: undaload_engines::EstadoDescarga::Completada,
            tamano: Some(1),
            motor: EngineKind::Rqbit,
            velocidad: None,
            restante: None,
            ruta: None,
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }];
        al_terminar(&mut s, vec![("aa".into(), "Obra".into())]);
        assert!(s.aviso.is_none(), "aún no se sabe cómo está");
        s
    }

    fn dicho(s: &State) -> Option<&str> {
        s.aviso.as_ref().map(|a| a.texto.as_str())
    }

    #[test]
    fn se_avisa_al_saber_como_esta_y_de_lo_malo_no() {
        let limpia = Resumen {
            analizados: 1,
            ..Resumen::default()
        };
        let mala = Resumen {
            aislados: vec!["a.bin".into()],
            ..limpia.clone()
        };
        let sin_mirar = Verificacion::Fallo("no se puede leer".into());
        for (como, dice) in [
            (Verificacion::Hecha(limpia), Some(*TERMINADA)),
            (Verificacion::Hecha(mala), None),
            (
                sin_mirar,
                Some("Ha llegado, pero no se ha podido comprobar entera"),
            ),
        ] {
            let mut s = recien_terminada();
            s.verificaciones.insert("aa".into(), como.clone());
            assert!(s.anuncios.is_empty(), "la voz tampoco se adelanta");
            al_analizar(&mut s, "aa");
            assert_eq!(dicho(&s), dice, "{como:?}");
            let voz = dice.map(|d| format!("{d}: Obra"));
            assert_eq!(s.anuncios, Vec::from_iter(voz), "{como:?}");
            assert!(s.por_contar.is_empty());
        }
    }

    #[test]
    fn si_el_analisis_no_acaba_se_dice_en_que_esta() {
        let mut s = recien_terminada();
        al_pasar_el_rato(&mut s, Instant::now());
        assert!(dicho(&s).is_none());
        al_pasar_el_rato(&mut s, Instant::now() + PACIENCIA);
        assert_eq!(dicho(&s), Some(*SIN_ACABAR));
        // Al acabar no se repite.
        assert!(s.por_contar.is_empty());
    }

    #[test]
    fn lo_pedido_en_privado_no_se_nombra_en_el_aviso() {
        let mut s = recien_terminada();
        assert_eq!(de_descarga(&s, "aa", *TERMINADA, "Obra").cuerpo, "Obra");
        crate::fuera::marcar_privada(&mut s, "aa");
        let aviso = de_descarga(&s, "aa", *TERMINADA, "Obra");
        assert_eq!(aviso.cuerpo, "Una de tus descargas");
    }

    /// Una carpeta de ajustes de usar y tirar, con esa carátula ya guardada.
    fn con_caratula(nombre: &str, clave: &str) -> (State, PathBuf) {
        let raiz = std::env::temp_dir().join(format!("undaload-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let mut s = State {
            entorno: crate::runtime::Entorno::en(&raiz, &raiz.join("Descargas"))
                .expect("carpeta de la prueba"),
            ..State::default()
        };
        let carpeta = caratulas::carpeta(&s).expect("hay ajustes");
        std::fs::create_dir_all(&carpeta).unwrap();
        std::fs::write(caratulas::archivo(&carpeta, clave), b"jpg").unwrap();
        s.preferencias.adultos_fuera = true;
        (s, raiz)
    }

    fn bajada(id: &str, ruta: &str) -> undaload_engines::Transferencia {
        undaload_engines::Transferencia {
            infohash: id.into(),
            nombre: Path::new(ruta)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            progreso: 100.0,
            estado: undaload_engines::EstadoDescarga::Completada,
            tamano: Some(1),
            motor: EngineKind::Rqbit,
            velocidad: None,
            restante: None,
            ruta: Some(ruta.into()),
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }
    }

    #[test]
    fn cada_aviso_lleva_su_caratula_si_se_puede_ensenar_y_va_con_los_suyos() {
        let obra = "/otra/Series/Caminandes.S01E03.mkv";
        let (clave, _) = caratulas::de_un_archivo(Path::new(obra), "aa");
        let (mut s, raiz) = con_caratula("avisos-caratula", &clave);
        s.transferencias = vec![
            bajada("aa", obra),
            bajada("bb", "/otra/Series/Caminandes.S01E04.mkv"),
            bajada("cc", "/otra/Cine/Metropolis.1927.mkv"),
        ];
        let limpia = Verificacion::Hecha(Resumen {
            analizados: 1,
            motores: vec!["ClamAV".into()],
            ..Resumen::default()
        });
        let aviso = |s: &State, id: &str| de_descarga(s, id, *TERMINADA, "Obra");
        assert_eq!(
            aviso(&s, "aa").imagen,
            None,
            "aún no se sabe si está limpia"
        );
        s.verificaciones.insert("aa".into(), limpia);
        let suyo = aviso(&s, "aa");
        assert!(suyo.imagen.as_ref().is_some_and(|i| i.is_file()));
        assert_eq!(suyo.grupo, aviso(&s, "bb").grupo);
        assert!(suyo.grupo.as_ref().is_some_and(|g| g.starts_with("serie:")));
        assert_eq!(aviso(&s, "bb").imagen, None, "no la tiene");
        assert_eq!(aviso(&s, "cc").grupo.as_deref(), Some("carpeta:/otra/Cine"));
        // De lo de adultos, encendido que se nombre, tampoco se ve la imagen.
        crate::continuar::marcar_adulta(&mut s, "aa");
        let suyo = aviso(&s, "aa");
        assert_eq!((suyo.cuerpo.as_str(), &suyo.imagen), ("Obra", &None));
        // Y de lo privado, nada.
        crate::fuera::marcar_privada(&mut s, "cc");
        let suyo = aviso(&s, "cc");
        assert_eq!((suyo.imagen, suyo.grupo), (None, None));
        drop(s);
        // Con el Mac cargado, los motores aún pueden estar escribiendo ahí.
        let _ = std::fs::remove_dir_all(raiz);
    }

    #[test]
    fn de_lo_que_comparte_la_persona_se_avisa_ya() {
        let mut s = recien_terminada();
        s.por_contar.clear();
        s.propias.insert("aa".into());
        al_terminar(&mut s, vec![("aa".into(), "Obra".into())]);
        assert_eq!(dicho(&s), Some(*TERMINADA));
    }
}
