//! De qué habla un error: cómo se llama, cómo está ahora y qué se puede hacer con ello desde donde se lee.

use std::path::{Path, PathBuf};

use rune::{Icon, Tx};
use undaload_engines::salud::CausaFallo;

use super::{Lleva, PorLeer, a_donde, seguir_aviso};
use crate::altas::{self, Salida};
use crate::avisos_del_mac::es_de_adultos;
use crate::continuar;
use crate::descarga::{self, Que, Situacion};
use crate::formato;
use crate::fuera::se_pidio_en_privado;
use crate::icons;
use crate::runtime;
use crate::state::{Alta, Dialogo, Fila, Pantalla, State};

/// De qué habla un error. Sin decirlo no se puede avisar de ninguno: va dentro de [`crate::state::Tono::Mal`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sujeto {
    /// De la app entera, o de lo que su propio texto ya nombra: «No se pudieron abrir los ajustes de macOS».
    LaApp,
    /// Una descarga, por su identificador.
    Descarga(String),
    /// Algo que se está añadiendo y aún no es una descarga, por su clave en las altas.
    Alta(String),
    /// Un archivo, esté o no en la Biblioteca.
    Archivo(PathBuf),
    /// Lo demás que tiene nombre: una web, un aparato de casa, una lista, un episodio.
    Llamado(String),
}

/// Lo que se puede hacer con un error donde se lee.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Accion {
    /// Lo que ya ofrecía el aviso.
    Lleva(Lleva),
    /// Algo de los botones de su descarga, y cómo se llama ahora.
    Descarga(String, Que, String),
    /// Verla en Descargas.
    Ver(String),
    /// Lo que arregla algo que no ha llegado a entrar.
    Alta(String, Salida),
    /// Dejar de esperarlo.
    QuitarAlta(String),
    /// Enseñar el archivo en el Finder.
    Archivo(PathBuf),
    /// Lo mismo con todas las de un motivo.
    Todas(Vec<Accion>),
    /// Verlas de una en una, cada una con lo suyo.
    Separar,
}

/// El de un archivo, sin su carpeta.
fn nombre_de(ruta: &Path) -> std::borrow::Cow<'_, str> {
    ruta.file_name()
        .unwrap_or(ruta.as_os_str())
        .to_string_lossy()
}

/// Caben dos: más ya no son un aviso.
const CUANTAS: usize = 2;

impl Sujeto {
    pub(crate) fn llamado(nombre: impl AsRef<str>) -> Self {
        Self::Llamado(nombre.as_ref().to_owned())
    }

    pub(crate) fn descarga(id: impl AsRef<str>) -> Self {
        Self::Descarga(id.as_ref().to_owned())
    }

    pub(crate) fn archivo(ruta: impl AsRef<Path>) -> Self {
        Self::Archivo(ruta.as_ref().to_owned())
    }

    /// Una descarga o, si no consta, lo que se sepa de su nombre.
    pub(crate) fn descarga_o(s: &State, id: &str, nombre: &str) -> Self {
        if s.fila_por_id(id).is_some() {
            Self::descarga(id)
        } else {
            Self::llamado(nombre)
        }
    }

    /// Lo que se está viendo u oyendo.
    pub(crate) fn puesto(s: &State) -> Self {
        s.viendo
            .as_ref()
            .map_or(Self::LaApp, |v| Self::descarga_o(s, &v.id, &v.titulo))
    }

    /// Lo que está abierto en un visor.
    pub(crate) fn del_visor(s: &State) -> Self {
        let abierto = s.visor.abierto.as_ref().map(|a| a.pase.sujeto());
        abierto
            .or_else(|| s.visor.en_uso.clone())
            .unwrap_or(Self::LaApp)
    }

    /// Un archivo o, si es de una descarga, ella: de la descarga se sabe cómo está.
    pub(crate) fn de_archivo(s: &State, descarga: Option<&str>, ruta: &Path) -> Self {
        match descarga.filter(|id| s.fila_por_id(id).is_some()) {
            Some(id) => Self::Descarga(id.to_owned()),
            None => Self::Archivo(ruta.to_owned()),
        }
    }

    /// Lo que se dice en lugar de su nombre, si no se puede decir: es de Adultos o se pidió en privado.
    pub(super) fn callado(&self, s: &State) -> Option<&'static str> {
        let de = |adulta: bool, id: &str| {
            if adulta {
                Some(t!("Una descarga de Adultos"))
            } else {
                se_pidio_en_privado(s, id).then(|| t!("Una descarga privada"))
            }
        };
        match self {
            Self::LaApp => None,
            Self::Descarga(id) => {
                let adulta = s.fila_por_id(id).map_or_else(
                    || continuar::se_pidio_de_adultos(s, id),
                    |f| continuar::es_adulta_la_fila(s, &f),
                );
                de(adulta, id)
            }
            Self::Alta(clave) => match (s.altas.get(clave), s.bajados.get(clave)) {
                (Some(a), _) => {
                    let adulta =
                        continuar::se_pidio_de_adultos(s, clave) || es_de_adultos(&a.titulo);
                    de(adulta, clave)
                }
                (None, Some(id)) => Self::Descarga(id.clone()).callado(s),
                (None, None) => de(continuar::se_pidio_de_adultos(s, clave), clave),
            },
            Self::Archivo(ruta) => {
                let adulto = self
                    .ficha(s)
                    .map_or_else(|| es_de_adultos(&nombre_de(ruta)), |f| f.adulta);
                adulto.then(|| t!("Algo de Adultos"))
            }
            Self::Llamado(nombre) => es_de_adultos(nombre).then(|| t!("Algo de Adultos")),
        }
    }

    /// La del archivo en la Biblioteca, si está.
    fn ficha<'a>(&self, s: &'a State) -> Option<&'a crate::biblioteca::Ficha> {
        let Self::Archivo(ruta) = self else {
            return None;
        };
        let mut fichas = s.biblioteca.fichas.iter();
        fichas.find(|f| f.e.ruta == *ruta).map(|f| &**f)
    }

    /// Cómo se llama, para leerlo desde cualquier pantalla: lo de adultos y lo privado, sin su nombre. Vacío si
    /// ya lo dice el texto.
    pub(crate) fn nombre(&self, s: &State) -> String {
        if let Some(callado) = self.callado(s) {
            return callado.to_owned();
        }
        let ya_no_esta = || t!("Una descarga que ya no está").to_owned();
        match self {
            Self::LaApp => String::new(),
            Self::Descarga(id) => s.fila_por_id(id).map_or_else(ya_no_esta, |f| f.titulo()),
            Self::Alta(clave) => match (s.altas.get(clave), s.bajados.get(clave)) {
                (Some(a), _) => formato::titulo(&a.nombre()),
                (None, Some(id)) => Self::Descarga(id.clone()).nombre(s),
                (None, None) => ya_no_esta(),
            },
            Self::Archivo(ruta) => self
                .ficha(s)
                .map_or_else(|| formato::titulo(&nombre_de(ruta)), |f| f.l.titulo.clone()),
            Self::Llamado(nombre) => formato::titulo(nombre),
        }
    }

    /// ¿Es lo mismo que otro? De lo que solo tiene nombre no se sabe.
    pub(super) fn es_el_mismo(&self, otro: &Self) -> bool {
        !matches!(self, Self::LaApp | Self::Llamado(_)) && self == otro
    }

    /// ¿Es de la misma clase y no es lo mismo? Dos con el mismo nombre no son una.
    pub(super) fn es_otro(&self, otro: &Self) -> bool {
        match (self, otro) {
            (Self::Descarga(a), Self::Descarga(b)) | (Self::Alta(a), Self::Alta(b)) => a != b,
            (Self::Archivo(a), Self::Archivo(b)) => a != b,
            _ => false,
        }
    }

    /// Si ella misma va mal ahora, y no solo lo que se quiso hacer con ella.
    pub(super) fn va_mal(&self, s: &State) -> bool {
        match self {
            Self::Descarga(id) => s
                .fila_por_id(id)
                .is_some_and(|f| descarga::salida::salida(s, &f).is_some()),
            Self::Alta(_) => true,
            _ => false,
        }
    }

    pub(super) fn esta(&self, s: &State) -> bool {
        match self {
            Self::Descarga(id) => s.fila_por_id(id).is_some(),
            Self::Alta(clave) => s.altas.contains_key(clave),
            _ => false,
        }
    }

    /// Lo que se puede hacer con ello ahora, lo que más sirve primero.
    pub(crate) fn acciones(&self, s: &State, texto: &str, lleva: Option<Lleva>) -> Vec<Accion> {
        let mut hay: Vec<Accion> = Vec::new();
        hay.extend(lleva.or_else(|| a_donde(texto)).map(Accion::Lleva));
        if lleva == Some(Lleva::Errores) {
            return hay;
        }
        match self {
            Self::Descarga(id) => {
                if let Some(f) = s.fila_por_id(id) {
                    de_la_descarga(s, &f, &mut hay);
                }
            }
            Self::Alta(clave) => {
                if let Some(a) = s.altas.get(clave) {
                    de_la_que_entra(clave, a, &mut hay);
                } else if let Some(f) = s.bajados.get(clave).and_then(|id| s.fila_por_id(id)) {
                    de_la_descarga(s, &f, &mut hay);
                }
            }
            Self::Archivo(ruta) if !matches!(lleva, Some(Lleva::Movido(..))) => {
                hay.push(Accion::Archivo(ruta.clone()));
            }
            Self::Archivo(_) | Self::Llamado(_) | Self::LaApp => {}
        }
        hay.truncate(CUANTAS);
        hay
    }
}

pub(crate) fn de_la_descarga(s: &State, f: &Fila, hay: &mut Vec<Accion>) {
    let opciones = descarga::opciones(s, f);
    let ofrecida = |que: Que| {
        let o = descarga::ofrece(&opciones, que)?;
        let nombre = descarga::boton_corto(o).map_or_else(|| o.nombre.clone(), str::to_owned);
        Some(Accion::Descarga(f.id.clone(), que, nombre))
    };
    let salida = descarga::salida::salida(s, f);
    let parada = matches!(descarga::situacion(s, f), Situacion::Parada(_));
    match salida {
        // «Hacer sitio» lo dice ya el propio error.
        Some(Que::HacerSitio) if hay.contains(&Accion::Lleva(Lleva::HacerSitio)) => {}
        Some(que) => hay.extend(ofrecida(que)),
        None if parada => hay.push(Accion::Descarga(
            f.id.clone(),
            Que::Quitar,
            t!("Quitarla").to_owned(),
        )),
        None => {}
    }
    hay.extend(otra_salida(s, f, salida).and_then(|que| match que {
        Segunda::Suya(que) => ofrecida(que),
        Segunda::Carpeta => Some(Accion::Lleva(Lleva::OtraCarpeta)),
    }));
    let se_ve = s.pantalla == Pantalla::Descargas && s.descarga_abierta.as_ref() == Some(&f.id);
    if !se_ve {
        hay.push(Accion::Ver(f.id.clone()));
    }
}

enum Segunda {
    /// Otro de sus botones.
    Suya(Que),
    /// Que lo nuevo vaya a otra carpeta de descargas.
    Carpeta,
}

/// Lo que también la arregla, si lo primero no sirve: su página cuando el enlace ya no vale, y otra carpeta cuando en la suya
/// no se puede escribir o su disco no admite algo tan grande.
fn otra_salida(s: &State, f: &Fila, primera: Option<Que>) -> Option<Segunda> {
    match primera? {
        Que::OtroEnlace => Some(Segunda::Suya(Que::Web)),
        Que::Arreglar if descarga::salida::causa(s, f) == Some(CausaFallo::CarpetaSoloLectura) => {
            let opciones = descarga::opciones(s, f);
            if descarga::ofrece(&opciones, Que::Mover).is_some() {
                return Some(Segunda::Suya(Que::Mover));
            }
            en_la_general(s, f).then_some(Segunda::Carpeta)
        }
        _ if descarga::salida::pide_otro_disco(s, f) => {
            en_la_general(s, f).then_some(Segunda::Carpeta)
        }
        _ => None,
    }
}

/// ¿Va a la carpeta de descargas de siempre?
fn en_la_general(s: &State, f: &Fila) -> bool {
    let general = s.entorno.descargas.as_deref();
    let suya = f.ruta.as_deref().map(Path::new);
    general.zip(suya).is_some_and(|(g, r)| r.starts_with(g))
}

fn de_la_que_entra(clave: &str, a: &Alta, hay: &mut Vec<Accion>) {
    let salida = altas::salida(a);
    let ya = salida == Some(Salida::HacerSitio) && hay.contains(&Accion::Lleva(Lleva::HacerSitio));
    if let Some(salida) = salida.filter(|s| !ya && *s != Salida::Descartar) {
        hay.push(Accion::Alta(clave.to_owned(), salida));
    }
    hay.push(Accion::QuitarAlta(clave.to_owned()));
}

impl Accion {
    /// Lo que se puede hacer de una vez con todas las que siguen mal, y verlas por separado.
    pub(super) fn de_todas(todas: &[PorLeer]) -> Vec<Self> {
        let quedan: Vec<&PorLeer> = todas.iter().filter(|p| !p.resuelto).collect();
        let Some(una) = quedan.first() else {
            return Vec::new();
        };
        // Un solo «Hacer sitio» vale para todas; reintentar hay que hacerlo con cada una.
        let comun = una.acciones.iter().find_map(|a| match a {
            Self::Lleva(_) => {
                let en_todas = quedan.iter().all(|p| p.acciones.contains(a));
                en_todas.then(|| a.clone())
            }
            a if a.se_repite() => {
                let suyas = quedan.iter().map(|p| {
                    let suya = p.acciones.iter().find(|b| b.se_repite());
                    suya.cloned()
                });
                suyas.collect::<Option<Vec<_>>>().map(Self::Todas)
            }
            _ => None,
        });
        comun.into_iter().chain([Self::Separar]).collect()
    }

    /// Reintentar: no pregunta nada ni lleva a otro sitio.
    fn se_repite(&self) -> bool {
        matches!(
            self,
            Self::Descarga(_, Que::Marcha, _) | Self::Alta(_, Salida::Reintentar)
        )
    }

    pub(crate) fn nombre(&self) -> &str {
        match self {
            Self::Todas(_) => t!("Reintentar todas"),
            Self::Separar => t!("Verlas"),
            Self::Lleva(lleva) => lleva.boton().0,
            Self::Descarga(_, _, nombre) => nombre,
            Self::Ver(_) => t!("Verla"),
            Self::Alta(_, salida) => salida.nombre(),
            Self::QuitarAlta(_) => t!("Quitarla"),
            Self::Archivo(_) => t!("Mostrar en el Finder"),
        }
    }

    pub(crate) fn clave(&self) -> &'static str {
        match self {
            Self::Lleva(lleva) => lleva.boton().1,
            Self::Descarga(_, que, _) => que.clave(),
            Self::Ver(_) => "ver-error",
            Self::Alta(..) => "alta-error",
            Self::QuitarAlta(_) => "quitar-alta",
            Self::Archivo(_) => "finder-error",
            Self::Todas(_) => "todas-error",
            Self::Separar => "separar-errores",
        }
    }

    pub(crate) fn icono(&self) -> &'static Icon {
        match self {
            Self::Lleva(lleva) => lleva.icono(),
            Self::Descarga(_, Que::Marcha, _) | Self::Alta(_, Salida::Reintentar) => &icons::SEGUIR,
            Self::Descarga(_, Que::Quitar, _) | Self::QuitarAlta(_) => &icons::QUITAR,
            Self::Descarga(_, Que::HacerSitio, _) | Self::Alta(_, Salida::HacerSitio) => {
                &icons::DISCO
            }
            Self::Alta(_, Salida::BuscarOtra(_)) => &icons::LUPA,
            Self::Descarga(_, Que::Arreglar, nombre)
                if *nombre == undaload_idioma::texto(t!("Buscar otra")) =>
            {
                &icons::LUPA
            }
            Self::Archivo(_) => &icons::CARPETA,
            _ => &icons::ADELANTE,
        }
    }

    /// Lo que ha pasado al pulsarla, si quien lo hace no lo dice.
    fn dicho(&self) -> &'static str {
        match self {
            Self::Todas(_)
            | Self::Descarga(_, Que::Marcha, _)
            | Self::Alta(_, Salida::Reintentar) => {
                t!("Se está reintentando")
            }
            Self::Descarga(_, Que::OtraVez, _) => t!("Se está descargando otra vez"),
            Self::Descarga(_, Que::Analizar, _) => t!("Se está analizando otra vez"),
            _ => "",
        }
    }
}

/// Hace lo que ofrece un error, esté en la lista o en el aviso que flota.
pub(crate) fn hacer(s: &mut State, accion: Accion, tx: &mut Tx) {
    match accion {
        Accion::Lleva(lleva) => seguir_aviso(s, lleva, tx),
        Accion::Descarga(id, que, _) => crate::entregar::hacer(s, &id, que, tx),
        Accion::Ver(id) => {
            s.ir_a(Pantalla::Descargas);
            runtime::mirar(s, Some(id));
        }
        Accion::Alta(clave, salida) => con_la_que_entra(s, &clave, salida),
        Accion::QuitarAlta(clave) => runtime::cancelar_alta(s, &clave),
        Accion::Archivo(ruta) => crate::entregar::entregar_archivo(s, &ruta, Que::Finder, tx),
        Accion::Todas(suyas) => suyas.into_iter().for_each(|a| hacer(s, a, tx)),
        // Solo cambia la lista.
        Accion::Separar => {}
    }
}

fn con_la_que_entra(s: &mut State, clave: &str, salida: Salida) {
    match salida {
        Salida::HacerSitio => crate::sitio::hacer(s),
        Salida::OtraCopia(_) => altas::bajar_la_otra(s, clave),
        Salida::BuscarOtra(consulta) => runtime::buscar_otra(s, &consulta),
        Salida::Reintentar => altas::reintentar(s, clave),
        Salida::SinCifrar => altas::seguir_sin_cifrar(s, clave),
        Salida::PorLaNormal => altas::seguir_por_la_normal(s, clave),
        Salida::Enlace(_, enlace) => runtime::abrir_enlace(s, &enlace),
        Salida::Descartar => runtime::cancelar_alta(s, clave),
    }
}

/// Lo mismo desde la lista. No se cierra si se puede hacer sin salir de ella, y dice qué ha pasado; si se abre otro
/// cuadro vuelve detrás, y si se va a otra pantalla los demás siguen por leer.
pub(crate) fn hacer_en_la_lista(s: &mut State, i: usize, accion: Accion, tx: &mut Tx) {
    let Some(Dialogo::Errores(mut lista)) = s.dialogo.take() else {
        return;
    };
    if accion == Accion::Separar {
        if i < lista.len() {
            let juntas = lista.remove(i).todas;
            lista.splice(i..i, juntas);
        }
        s.dialogo = Some(Dialogo::Errores(lista));
        return;
    }
    let donde = |s: &State| {
        let buscado = s.busqueda.as_ref().map(|b| b.texto.clone());
        let sitio = s.biblioteca.sitio.clone();
        (s.pantalla, s.descarga_abierta.clone(), sitio, buscado)
    };
    let (antes, puesto) = (donde(s), s.aviso.take());
    let mut dicho = accion.dicho().to_owned();
    // Buscar lo mismo desde la propia pantalla de Buscar no la cambia, y los resultados salen detrás del cuadro.
    let se_va = matches!(
        accion,
        Accion::Ver(_) | Accion::Alta(_, Salida::BuscarOtra(_))
    );
    hacer(s, accion, tx);
    // Lo que contaría el aviso que flota se lee en su fila.
    if s.aviso.as_ref().is_some_and(|a| a.lleva.is_none())
        && !se_va
        && let Some(a) = s.aviso.take()
    {
        s.por_leer.retain(|p| !p.es(&a));
        dicho = a.texto;
    }
    if s.aviso.is_none() {
        s.aviso = puesto;
    }
    if se_va || donde(s) != antes {
        if i < lista.len() {
            lista.remove(i);
        }
        // Van de la última a la primera, y por leer al revés.
        for p in lista {
            let suyas = if p.todas.is_empty() { vec![p] } else { p.todas };
            suyas.into_iter().for_each(|p| s.por_leer.push_front(p));
        }
        return;
    }
    if let Some(p) = lista.get_mut(i).filter(|_| !dicho.is_empty()) {
        p.hecho = Some(dicho);
    }
    let lista = Dialogo::Errores(lista);
    if s.dialogo.is_some() {
        s.cuadros_detras.push_front(lista);
    } else {
        s.dialogo = Some(lista);
    }
    super::repasar(s);
}

/// Cómo está ahora aquello de lo que habla, y si ya se ha arreglado.
pub(super) fn como_esta(s: &State, p: &PorLeer) -> Option<(String, bool)> {
    match &p.de {
        Sujeto::Descarga(id) => {
            let Some(f) = s.fila_por_id(id).filter(|_| !s.yendose.se_va(id)) else {
                return if p.estaba {
                    Some((t!("La quitaste").to_owned(), true))
                } else if p.iba_mal {
                    Some((t!("Ya ha entrado").to_owned(), true))
                } else {
                    None
                };
            };
            let baja = descarga::situacion(s, &f) == Situacion::Bajando;
            if p.iba_mal && !p.de.va_mal(s) {
                let dicho = if baja {
                    tf!("Ya se está descargando · {:.0} %", f.progreso.floor())
                } else if f.terminada() {
                    t!("Ya está descargada").to_owned()
                } else {
                    ahora(s, &f)
                };
                return Some((dicho, true));
            }
            Some((ahora(s, &f), false))
        }
        Sujeto::Alta(clave) => match s.altas.get(clave) {
            None if s.bajados.contains_key(clave) => Some((t!("Ya ha entrado").to_owned(), true)),
            None => p.estaba.then(|| (t!("La quitaste").to_owned(), true)),
            // La que no encuentra a nadie sigue buscando.
            Some(a) if a.sigue => Some((altas::como_va(a), false)),
            Some(a) if a.fallo.is_none() => Some((t!("Se está añadiendo").to_owned(), false)),
            Some(_) => None,
        },
        Sujeto::Archivo(_) | Sujeto::Llamado(_) | Sujeto::LaApp => None,
    }
}

fn ahora(s: &State, f: &Fila) -> String {
    let (_, _, dicho) = descarga::en_breve(s, f);
    tf!("Ahora: {}", formato::minuscula(dicho))
}
