//! Lo que se hace con lo de la Biblioteca. Qué se puede hacer lo dice [`descarga::opciones_de`], el mismo
//! sitio que para las descargas; aquí se hace, sobre uno o sobre varios, y se deshace.

use std::collections::BTreeSet;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use rune::{DragItem, PopupAnchor, TextEdit, Tx};
use undaload_engines::biblioteca::duplicados::{self, Bloque};
use undaload_engines::biblioteca::{Hondo, etiquetas};
use undaload_engines::componentes::{Componente, EstadoComponente, GestorComponentes};
use undaload_engines::convertir::{Convertido, Para};
use undaload_engines::crear::Clase;
use undaload_engines::descomprimir::Marcha;
use undaload_engines::manager::{CambioDeSitio, EngineManager, HechoEnBiblioteca, Parecido};
use undaload_engines::salud::se_llega_a;
use undaload_engines::store::{Apuntada, Coleccion, Store, ruta_movida};
use undaload_engines::taller::{Formato, Guardar, Lanzador, Limites, Retoque, Taller};

use super::obrero::Obrero;
use super::{Ficha, Noticia, Sitio, cambios, fila_de, filas_por_id, organizar, soltar};
use crate::comprimidos::{Pedido, Tropiezo};
use crate::consultor::ahora;
use crate::descarga::{self, Opcion, Que};
use crate::errores::Sujeto;
use crate::formato;
use crate::menus::{self, Hoja, Linea, tabla::Ambito};
use crate::reproduccion;
use crate::runtime::{self, Evento};
use crate::state::{Dialogo, Fila, Pantalla, State, Tono};
use crate::visor::{self, Con, Cosa};
use crate::vista::undine::{self, Cosa as Hecha};

/// Cosas que se pueden deshacer sin que la lista se haga eterna.
const MAX_VUELTAS: usize = 100;

/// Un cambio que se puede deshacer.
#[derive(Clone, Debug, PartialEq)]
pub enum Vuelta {
    /// Lo que se hizo con los archivos: está en el diario, y vale también tras cerrar la app.
    Diario { apunte: i64, titulo: String },
    /// Lo mismo, de unas cuantas descargas que se tiraron juntas: cada una tiene su apunte.
    Descargas { apuntes: Vec<i64>, titulo: String },
    /// Unas descargas que se quitaron de la lista sin tocar sus archivos.
    DeLaLista {
        cuales: Vec<undaload_engines::manager::Repuesta>,
        titulo: String,
    },
    Favoritos {
        ids: Vec<i64>,
        /// Como se dejaron.
        puestos: bool,
    },
    /// Lo que se había dicho de cada uno.
    Adultos(Vec<(i64, Option<bool>)>),
    /// Una colección, como estaba. Sin nada, no existía.
    Coleccion {
        id: i64,
        antes: Option<Coleccion>,
        titulo: String,
    },
    /// Lo que constaba como visto.
    Vistos(crate::vistos::Antes),
    /// Las etiquetas que tenía cada uno.
    Etiquetas(Vec<(i64, PathBuf, Vec<String>)>),
    /// Lo que se había dicho de unas obras: cuál es, si está vista, sus estrellas.
    Obras(Vec<Apuntada>),
    /// Las búsquedas recientes, como estaban.
    Recientes(Vec<String>),
    /// Alguien que se ha dejado de seguir.
    Seguida(Box<crate::personas::Dejada>),
    /// Lo que se trajo de otras apps. Lo que había antes está en su recibo.
    DeOtras,
}

impl Vuelta {
    /// Lo que se deshace, para su menú: «Mover 3 archivos».
    pub fn titulo(&self) -> String {
        match self {
            Self::Diario { titulo, .. }
            | Self::Descargas { titulo, .. }
            | Self::DeLaLista { titulo, .. }
            | Self::Coleccion { titulo, .. } => titulo.clone(),
            Self::Favoritos { puestos: true, .. } => t!("Añadir a Favoritos").to_owned(),
            Self::Favoritos { puestos: false, .. } => t!("Quitar de Favoritos").to_owned(),
            Self::Adultos(_) => t!("Cambiar lo que es para adultos").to_owned(),
            Self::Vistos(antes) if antes.visto => t!("Marcar como visto").to_owned(),
            Self::Vistos(_) => t!("Marcar como no visto").to_owned(),
            Self::Etiquetas(_) => t!("Cambiar las etiquetas").to_owned(),
            Self::Obras(_) => t!("Cambiar lo dicho de una obra").to_owned(),
            Self::Recientes(_) => t!("Quitar búsquedas recientes").to_owned(),
            Self::Seguida(d) => tf!("Dejar de seguir a {}", d.nombre()),
            Self::DeOtras => t!("Traer lo de otras apps").to_owned(),
        }
    }

    /// ¿Se hizo fuera de la Biblioteca, en algo que se ve desde cualquier sección o en Descargas?
    fn de_fuera(&self, en: Pantalla) -> bool {
        match self {
            Self::Recientes(_) | Self::Seguida(_) | Self::DeOtras => true,
            Self::Descargas { .. } | Self::DeLaLista { .. } => en == Pantalla::Descargas,
            _ => false,
        }
    }

    /// Los apuntes del diario con los que se deshace, si es de archivos.
    pub(crate) fn apuntes(&self) -> &[i64] {
        match self {
            Self::Diario { apunte, .. } => std::slice::from_ref(apunte),
            Self::Descargas { apuntes, .. } => apuntes,
            _ => &[],
        }
    }
}

/// Un vídeo o un libro que se está convirtiendo.
#[derive(Debug)]
pub struct Convirtiendo {
    pub titulo: String,
    /// Lo que lleva, de cero a uno. De un libro no se sabe.
    pub parte: Option<f32>,
    pub(super) tarea: tokio::task::AbortHandle,
}

/// Un cuadro de la Biblioteca.
#[derive(Clone, Debug)]
pub enum Cuadro {
    /// Otro nombre para uno.
    Nombre {
        id: i64,
        texto: TextEdit,
        fallo: Option<String>,
    },
    /// Un patrón para los nombres de unos cuantos, en el orden en que se numeran.
    Nombres { ids: Vec<i64>, patron: TextEdit },
    /// Los que no están enteros, y lo que se puede hacer con cada uno.
    Rotos {
        rotos: Vec<super::enteros::Roto>,
        bien: usize,
        /// De cuántos no se sabe, ya dicho.
        sin_saber: String,
    },
    /// A qué colección van.
    ACual { ids: Vec<i64>, nueva: TextEdit },
    /// El nombre de una colección; sin número, una nueva y vacía.
    NombreDeColeccion { id: Option<i64>, texto: TextEdit },
    /// Las etiquetas del Finder de unos cuantos.
    Etiquetas {
        ids: Vec<i64>,
        puestas: BTreeSet<String>,
        nueva: TextEdit,
    },
    /// Qué se hace con lo que se ha soltado aquí.
    Traer {
        rutas: Vec<PathBuf>,
        /// Son carpetas, y se pueden ver aquí sin moverlas.
        carpetas: bool,
    },
    /// Qué se quiere hacer con lo que se ha soltado en la ventana.
    Soltado {
        rutas: Vec<PathBuf>,
        /// Se puede abrir desde aquí, y con qué.
        abrir: Option<crate::visor::Con>,
        /// Aún no está en la Biblioteca.
        guardar: bool,
        /// Es una sola cosa: varias a la vez no se comparten.
        compartir: bool,
        /// Es un juego de los que abre `ScummVM`, y en qué carpeta está.
        juego: Option<PathBuf>,
    },
    /// La carpeta que se buscaba parece esta, pero no lo tiene todo.
    Faltan { vieja: PathBuf, hay: Parecido },
    /// Borrar para siempre lo que hay en la Papelera.
    Vaciar { apuntes: Vec<i64>, bytes: u64 },
    /// Qué obra es de verdad.
    Obra(Box<super::corregir::Correccion>),
    /// Cómo se llama y de quién es un libro, un cómic o un disco.
    Suyo(Box<super::suyos::Correccion>),
    /// Cómo quedarían las carpetas.
    Organizar(Box<organizar::Plan>),
    /// Lo visto, por fechas.
    Vistos,
    /// Entrar en el Jellyfin o el Emby de casa.
    Servidor(Box<crate::servidores::Entrada>),
    /// Si el certificado de uno en el que se había entrado es el suyo.
    Certificado {
        servidor: String,
        cual: undaload_engines::servidores::Certificado,
    },
}

impl Cuadro {
    /// ¿Lleva algo escrito por la persona? Un nombre sin tocar, no.
    pub fn con_algo_escrito(&self) -> bool {
        match self {
            Self::Nombre { texto, .. }
            | Self::Nombres { patron: texto, .. }
            | Self::NombreDeColeccion { texto, .. } => texto.has_history(),
            Self::Obra(c) => {
                c.titulo.has_history()
                    || c.año.has_history()
                    || c.parte.as_ref().is_some_and(TextEdit::has_history)
            }
            Self::Suyo(c) => [&c.titulo, &c.autor, &c.saga, &c.numero]
                .iter()
                .any(|t| t.has_history()),
            Self::Servidor(e) => [&e.direccion, &e.usuario, &e.contrasena]
                .iter()
                .any(|t| t.has_history()),
            Self::ACual { nueva, .. } | Self::Etiquetas { nueva, .. } => {
                !nueva.text.trim().is_empty()
            }
            Self::Traer { .. }
            | Self::Soltado { .. }
            | Self::Faltan { .. }
            | Self::Vaciar { .. }
            | Self::Rotos { .. }
            | Self::Organizar(_)
            | Self::Vistos
            | Self::Certificado { .. } => false,
        }
    }

    /// Dónde va el teclado al abrirlo. Lo que no se deshace no se acepta con un Intro suelto.
    pub fn foco(&self) -> &'static str {
        match self {
            Self::Nombre { .. } | Self::NombreDeColeccion { .. } => "nombre-biblioteca",
            Self::Nombres { .. } => "patron-de-nombres",
            Self::ACual { .. } => "coleccion-nueva",
            Self::Etiquetas { .. } => "etiqueta-nueva",
            Self::Obra(_) => "obra-titulo",
            Self::Suyo(_) => "suyo-titulo",
            // Al volver a entrar solo falta la contraseña.
            Self::Servidor(e) if e.vuelve => "servidor-contrasena",
            Self::Servidor(_) => "servidor-direccion",
            Self::Traer { .. }
            | Self::Soltado { .. }
            | Self::Faltan { .. }
            | Self::Vaciar { .. }
            | Self::Rotos { .. }
            | Self::Organizar(_)
            | Self::Vistos
            | Self::Certificado { .. } => "cancelar",
        }
    }
}

/// Lo que dice el análisis de un archivo suelto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dictamen {
    Limpio,
    SinGarantias,
    /// Traía malware y ya no está en su carpeta.
    Apartado,
    /// Trae malware y sigue en su carpeta.
    Malware,
}

/// Cómo ha acabado algo que se hacía con archivos.
#[derive(Debug)]
pub enum Acabado {
    /// Hecho, y con qué se cuenta.
    Hecho {
        titulo: String,
        dicho: String,
        fin: Result<HechoEnBiblioteca, String>,
    },
    /// Tirados unos cuantos, con el número con el que se cuentan y de quién era cada archivo.
    Tirado {
        numero: u64,
        de_quien: HashMap<PathBuf, i64>,
        fin: Result<HechoEnBiblioteca, String>,
    },
    /// Convertido un vídeo. Sin nada, ya valía como estaba.
    Convertido {
        titulo: String,
        /// Lo que se dice al acabar bien.
        dicho: &'static str,
        /// Los subtítulos que se han quedado fuera de la copia.
        sin_subtitulos: usize,
        fin: Result<Option<HechoEnBiblioteca>, String>,
    },
    /// Copiado un libro al lector de tinta.
    EnElLector(super::al_lector::Llegado),
    /// Deshecho.
    Vuelto {
        vuelta: Vuelta,
        /// De dónde a dónde ha vuelto cada uno.
        cambian: Vec<(PathBuf, PathBuf)>,
        /// Lo que no ha vuelto, para poder pedirlo otra vez. Puede ser solo una parte.
        queda: Option<Vuelta>,
        fin: Result<(), String>,
    },
    /// Etiquetado: las que tenía cada uno, y el primero que no se dejó.
    Etiquetado {
        /// Las que se creía que tenía cada uno: con eso está apuntado entre lo que se puede deshacer.
        previstas: Vec<(i64, PathBuf, Vec<String>)>,
        antes: Vec<(i64, PathBuf, Vec<String>)>,
        fallo: Option<String>,
    },
    /// Analizado uno, y qué se ha visto.
    Analizado {
        cual: String,
        fin: Result<Dictamen, String>,
    },
    /// Papelera vaciada, y cuánto se ha borrado.
    Vaciada(Result<usize, String>),
}

/// Cómo se nombra en un aviso, que se ve desde cualquier pantalla. Lo de adultos, sin su título.
pub(crate) fn nombrado(f: &Ficha) -> String {
    if f.adulta {
        t!("algo de Adultos").to_owned()
    } else {
        tf!("«{}»", f.l.titulo)
    }
}

/// De qué se habla si algo no sale con ellos.
fn de_estos(s: &State, ids: &[i64]) -> Sujeto {
    match ids {
        [uno] => s
            .biblioteca
            .ficha(*uno)
            .map_or(Sujeto::LaApp, |f| Sujeto::archivo(&f.e.ruta)),
        _ => Sujeto::Llamado(de_cuales(s, ids)),
    }
}

/// «Silo · T2 · E5», «3 archivos».
pub(super) fn de_cuales(s: &State, ids: &[i64]) -> String {
    match ids {
        [uno] => s.biblioteca.ficha(*uno).map_or_else(String::new, nombrado),
        varios => tf!("{} archivos", formato::cantidad(varios.len() as u64)),
    }
}

fn rutas(s: &State, ids: &[i64]) -> Vec<PathBuf> {
    ids.iter()
        .filter_map(|id| s.biblioteca.ficha(*id))
        .map(|f| f.e.ruta.clone())
        .collect()
}

/// Lo que se puede hacer con unos cuantos: lo que admiten todos. Si a alguno no se le puede, se dice por qué.
pub fn opciones(s: &State, ids: &[i64]) -> Vec<Opcion> {
    /// Con más, el menú tardaría en salir, y la respuesta es la misma.
    const MIRADAS: usize = 400;
    let filas = filas_por_id(s);
    let mut fichas = ids.iter().filter_map(|id| s.biblioteca.ficha(*id));
    let de = |f: &Ficha| descarga::opciones_de(s, fila_de(&filas, &f.e), f);
    let Some(primera) = fichas.next() else {
        return Vec::new();
    };
    let mut comunes = de(primera);
    if ids.len() == 1 {
        return comunes;
    }
    comunes.retain(|o| o.que.vale_para_varios());
    if let Some(o) = comunes.iter_mut().find(|o| o.que == Que::Nombre) {
        t!("Cambiar los nombres…").clone_into(&mut o.nombre);
    }
    // Uno de un servidor cambia lo que se puede hacer con todos: se mira aunque vaya detrás de mil.
    let suyas = ids.iter().filter_map(|id| s.biblioteca.ficha(*id));
    let de_servidor = suyas.filter(|f| f.de_servidor()).take(1);
    for f in fichas.take(MIRADAS).chain(de_servidor) {
        let suyas = de(f);
        comunes.retain_mut(|o| {
            let Some(suya) = suyas.iter().find(|x| x.que == o.que) else {
                return false;
            };
            if o.no.is_none() {
                o.no.clone_from(&suya.no);
            }
            // «Quitar de Favoritos» solo si lo son todos.
            if o.que == Que::Favorito && suya.nombre != o.nombre {
                o.nombre = (*descarga::A_FAVORITOS).to_owned();
            }
            // «Marcar como no visto» solo si lo están todos.
            if o.que == Que::Visto && suya.nombre != o.nombre {
                o.nombre = (*descarga::MARCAR_VISTO).to_owned();
            }

            if o.que == Que::Adultos && suya.nombre != o.nombre {
                o.nombre = (*descarga::ES_PARA_ADULTOS).to_owned();
            }
            true
        });
    }
    comunes
}

/// El menú de uno o de varios, el mismo del botón derecho, de «⋯» y de la barra de selección.
pub fn abrir_menu(s: &mut State, ids: Vec<i64>, ancla: impl Into<PopupAnchor>, tx: &mut Tx) {
    menus::abrir(s, menus::Sobre::Suyos(ids), ancla, tx);
}

/// Lo que hace esa tecla con algo de la Biblioteca elegido.
pub fn de_tecla(s: &State, ev: &rune::KeyEvent) -> Option<Que> {
    let que = crate::llegar::atajos::verbo_de(&s.preferencias, Ambito::Biblioteca, ev)?;
    // La que ya hace eso mismo desde la barra de menús la atiende ella; si allí es otra cosa, aquí manda esta.
    let en_la_barra = crate::llegar::atajos::orden_de(&s.preferencias, ev);
    if en_la_barra.is_some_and(|o| o.id == que) {
        return None;
    }
    // Lo abre [`crate::vista::biblioteca::atajos`], que de un grupo entra en él.
    if que == "ver" {
        return None;
    }
    Que::de_clave(que)
}

/// Hace algo con uno o con varios, o dice por qué no.
pub fn hacer(s: &mut State, ids: &[i64], que: Que, tx: &mut Tx) {
    let opciones = opciones(s, ids);
    let Some(opcion) = opciones.iter().find(|o| o.que == que) else {
        return;
    };
    if let Some(no) = &opcion.no {
        // Lo que no se dio por bueno se explica antes de dejar llegar a ello.
        if let ([id], Some(f)) = (ids, una_descarga(s, ids))
            && matches!(que, Que::Ver | Que::Mirar | Que::Abrir | Que::Finder)
            && s.biblioteca.ficha(*id).is_some()
        {
            crate::entregar::hacer(s, &f, que, tx);
            return;
        }
        s.avisar(Tono::Mal(de_estos(s, ids)), tf!("Ahora no se puede: {no}"));
        return;
    }
    let Some(primero) = ids.first().copied() else {
        return;
    };
    let Some(ficha) = s.biblioteca.ficha(primero).cloned() else {
        return;
    };
    match que {
        Que::Ver => abrir(s, ids, tx),
        Que::Mirar | Que::Abrir | Que::Finder => {
            for ruta in rutas(s, ids) {
                crate::entregar::entregar_archivo(s, &ruta, que, tx);
            }
        }
        Que::Tele => {
            if let Some(f) = una_descarga(s, ids) {
                reproduccion::ver_descarga(s, &f, true);
            } else {
                suya_a_la_tele(s, &ficha.e.ruta);
            }
        }
        Que::Enviar => enviar(s, ids),
        Que::Publicar if ficha.e.descarga.is_none() => {
            runtime::compartir_con_cualquiera(s, ficha.e.ruta);
        }
        Que::Favorito => {
            let puesto = opcion.nombre == *descarga::A_FAVORITOS;
            favorito(s, ids, puesto);
        }
        Que::Visto => {
            let visto = !crate::vistos::es_quitar(&opcion.nombre);
            crate::vistos::marcar(s, ids, visto);
        }
        Que::SinApuntar => {
            abrir(s, ids, tx);
            reproduccion::sin_apuntar(s);
        }
        Que::EnOtra => {
            let descarga = ficha.e.descarga.as_deref();
            reproduccion::ver_en_otra(s, descarga, Some(&ficha.e.ruta));
        }
        Que::Sonido => {
            let (cual, ruta) = (de_cuales(s, ids), ficha.e.ruta.clone());
            en_que_formato(s, cual, ruta, tx);
        }
        Que::Formato => {
            let (cual, ruta) = (de_cuales(s, ids), ficha.e.ruta.clone());
            a_que_formato(s, cual, ruta, tx);
        }
        Que::Enteros => super::enteros::mirar(s, ids),
        Que::Epub => {
            let cual = de_cuales(s, ids);
            super::al_lector::a_epub(s, &cual, ficha.e.ruta.clone());
        }
        Que::Lector => super::al_lector::pedir(s, &ficha, tx),
        Que::Continuacion => {
            let suyos = ids
                .iter()
                .filter_map(|id| s.biblioteca.ficha(*id))
                .map(|f| reproduccion::detras::de_archivo(s, f.e.descarga.as_deref(), &f.e.ruta))
                .collect();
            reproduccion::detras::a_continuacion(s, suyos);
        }
        Que::Adultos => es_para_adultos(s, ids, opcion.nombre == *descarga::ES_PARA_ADULTOS),
        Que::Coleccion => cuadro(
            s,
            Cuadro::ACual {
                ids: ids.to_vec(),
                nueva: TextEdit::new(""),
            },
        ),

        Que::Obra => super::corregir::proponer(s, ids),
        Que::Etiquetas => {
            // Las que tienen todos.
            let puestas = ids
                .iter()
                .filter_map(|id| s.biblioteca.ficha(*id))
                .map(|f| f.e.etiquetas.iter().cloned().collect::<BTreeSet<_>>())
                .reduce(|a, b| &a & &b)
                .unwrap_or_default();
            cuadro(
                s,
                Cuadro::Etiquetas {
                    ids: ids.to_vec(),
                    puestas,
                    nueva: TextEdit::new(""),
                },
            );
        }
        Que::Nombre if ids.len() > 1 => {
            let mut suyas: Vec<&Ficha> = ids
                .iter()
                .filter_map(|id| s.biblioteca.ficha(*id))
                .collect();
            super::patron::en_orden(&mut suyas);
            let patron = TextEdit::new(super::patron::de_partida(&suyas));
            let ids = suyas.iter().map(|f| f.e.id).collect();
            cuadro(s, Cuadro::Nombres { ids, patron });
        }
        Que::Nombre => {
            let nombre = ficha.e.ruta.file_stem().unwrap_or_default();
            let nombre = nombre.to_string_lossy().into_owned();
            cuadro(
                s,
                Cuadro::Nombre {
                    id: primero,
                    texto: TextEdit::new(&nombre),
                    fallo: None,
                },
            );
        }
        Que::Mover => {
            let ids = ids.to_vec();
            runtime::elegir_carpeta(tx, move |s, carpeta| llevar(s, &ids, carpeta));
        }
        Que::Duplicar => {
            let (cuales, suyas) = (de_cuales(s, ids), rutas(s, ids));
            let titulo = tf!("Duplicar {cuales}");
            let dicho = tf!("Duplicado {cuales}: no ocupa hasta que lo cambies");
            en_fondo(s, titulo.clone(), dicho, move |motores, _| {
                Box::pin(async move { motores.duplicar(&titulo, suyas).await })
            });
        }
        Que::Comprimir => {
            let nombre = if ids.len() == 1 {
                // De una carpeta, su nombre entero: lo de detrás del punto no es una extensión.
                let ruta = &ficha.e.ruta;
                let suyo = if ficha.e.paquete {
                    ruta.file_name()
                } else {
                    ruta.file_stem()
                };
                suyo.unwrap_or_default().to_string_lossy().into_owned()
            } else {
                t!("Archivos").to_owned()
            };
            s.abrir(Dialogo::Comprimir(Pedido {
                ids: ids.to_vec(),
                cuales: de_cuales(s, ids),
                nombre: TextEdit::new(&nombre),
                clase: Clase::default(),
                clave: TextEdit::new("").secure(),
                trozo: 0,
                fallo: None,
            }));
        }
        Que::QueEs => crate::que_es::de_suyo(s, &ficha.e),
        Que::Dentro => {
            crate::que_es::ver_lo_que_trae(s, ficha.e.descarga.as_deref(), &ficha.e.ruta);
        }
        Que::Papelera => tirar(s, ids),
        // Lo suyo solo se mira, y se dice qué hay: apartarlo sin preguntar sería tocar lo que no bajó la app.
        Que::Analizar if ficha.e.descarga.is_none() && !ficha.e.bajado => {
            crate::llegar::examen::pedir(s, ficha.e.ruta);
        }
        // Un programa que ya no está en la lista se instala igual: responde de él su firma.
        Que::Jugar | Que::Instalar | Que::AbrirApp | Que::Conseguir | Que::AlMovil
            if !es_descarga_entera(s, &ficha) =>
        {
            use crate::programas::{self, visto};
            let suyo = visto::clave_de_ruta(&ficha.e.ruta);
            match que {
                Que::Jugar => match crate::jugar::en_su_carpeta(s, &suyo).map(Path::to_owned) {
                    Some(carpeta) => crate::jugar::de_una_carpeta(s, carpeta),
                    None => crate::de_windows::jugar(s, &suyo),
                },
                Que::Instalar => programas::preparar(s, &suyo),
                Que::AbrirApp => visto::abrir_puesta(s, &suyo, tx),
                Que::Conseguir => visto::conseguir(s, &suyo, tx),
                _ => visto::al_movil(s, &suyo),
            }
        }
        Que::Analizar if ficha.e.descarga.is_none() => analizar(s, &ficha),
        Que::Convertir | Que::Descomprimir if !es_descarga_entera(s, &ficha) => {
            let (cual, ruta) = (de_cuales(s, ids), ficha.e.ruta.clone());
            if que == Que::Convertir {
                convertir(s, &cual, ruta, Para::Tele);
                return;
            }
            descomprimir(s, cual, ruta, false);
        }
        // Lo que es de la descarga se hace como en Descargas.
        _ => {
            if let Some(f) = una_descarga(s, ids) {
                crate::entregar::hacer(s, &f, que, tx);
            }
        }
    }
}

/// Analiza un archivo que se bajó y ya no está en la lista. Lo que se diga de él se queda en el índice.
fn analizar(s: &mut State, f: &Ficha) {
    use crate::state::Verificacion;
    if ocupada(s) {
        return;
    }
    let (id, ruta, cual) = (f.e.id, f.e.ruta.clone(), nombrado(f));
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let titulo = tf!("Analizar {cual}");
    let hay = s.entorno.con_analizador(move |gate, _, dentro| {
        let clave = format!("{}{id}", reproduccion::SUYO);
        let mirada = dentro.block_on(undaload_engines::verificacion::verificar_contenido(
            &gate, &clave, &ruta,
        ));
        let fin = mirada
            .map_err(undaload_engines::fallos::en_frase)
            .and_then(|r| {
                let (apartado, sigue) = (!r.aislados.is_empty(), !r.sin_aislar.is_empty());
                let acceso = match descarga::de_analisis(Some(&Verificacion::Hecha(r))) {
                    descarga::Acceso::Libre => super::LIMPIO,
                    _ if apartado || sigue => super::CON_MALWARE,
                    _ => super::SIN_GARANTIAS,
                };
                motores
                    .store()
                    .guardar_acceso_de(id, acceso)
                    .map_err(undaload_engines::fallos::en_frase)?;
                Ok(match acceso {
                    super::LIMPIO => Dictamen::Limpio,
                    super::SIN_GARANTIAS => Dictamen::SinGarantias,
                    _ if sigue => Dictamen::Malware,
                    _ => Dictamen::Apartado,
                })
            });
        buzon.enviar(Evento::Biblioteca(Noticia::Acabado(Acabado::Analizado {
            cual,
            fin,
        })));
    });
    if hay {
        s.biblioteca.en_marcha = Some((titulo, None));
    } else {
        s.avisar(
            Tono::Mal(Sujeto::archivo(&f.e.ruta)),
            t!("Undaload no puede escribir en su carpeta, así que no hay dónde analizarlo"),
        );
    }
}

/// ¿Es todo lo que trae su descarga?
fn es_descarga_entera(s: &State, f: &Ficha) -> bool {
    f.e.descarga
        .as_ref()
        .and_then(|d| s.fila_por_id(d))
        .is_some_and(|d| d.ruta.as_deref().map(Path::new) == Some(f.e.ruta.as_path()))
}

/// Hace, al lado del original, una copia que se vea en cualquier tele, en un móvil o con cualquier programa del Mac.
pub(crate) fn convertir(s: &mut State, cual: &str, ruta: PathBuf, para: Para) {
    use undaload_engines::convertir::convertir;
    let titulo = tf!("Convertir {cual}");
    let dicho = match para {
        Para::Tele => t!("Convertido para la tele"),
        Para::Movil => t!("Convertido para el móvil"),
        Para::Mac => t!("Convertido para el Mac"),
    };
    con_el_conversor(
        s,
        titulo,
        dicho,
        ruta,
        move |ruta, donde, componentes, avisar, avance| {
            Box::pin(async move {
                let componentes = componentes.as_ref();
                let hecho = convertir(&ruta, &donde, para, componentes, &avisar, &avance).await?;
                Ok((hecho.videos > 0).then(|| hecho.into()))
            })
        },
    );
}

/// Saca algo de un vídeo o de un sonido a un archivo nuevo, a su lado. Dice si se ha puesto a ello.
pub(crate) fn sacar(
    s: &mut State,
    cual: &str,
    ruta: PathBuf,
    pedido: undaload_engines::sacar::Pedido,
) -> bool {
    use undaload_engines::sacar::{Que, sacar};
    let (titulo, dicho) = match (pedido.que, pedido.trozo) {
        (Que::Sonido(como, _), None) => (
            tf!("Sacar en {} el sonido de {cual}", como.nombre()),
            t!("Ya tienes el sonido"),
        ),
        (Que::Sonido(..), Some(_)) => (
            tf!("Sacar el sonido de un trozo de {cual}"),
            t!("Ya tienes el sonido"),
        ),
        (Que::En(como), None) => (
            tf!("Convertir a {} {cual}", como.nombre()),
            t!("Ya tienes la copia"),
        ),
        (Que::Video | Que::Solo { .. } | Que::En(_), Some(_)) => {
            (tf!("Guardar un trozo de {cual}"), t!("Ya tienes el trozo"))
        }
        (Que::Video | Que::Solo { .. }, None) => (
            tf!("Guardar otra copia de {cual}"),
            t!("Ya tienes la copia"),
        ),
    };
    con_el_conversor(
        s,
        titulo,
        dicho,
        ruta,
        move |ruta, donde, componentes, avisar, avance| {
            Box::pin(async move {
                let componentes = componentes.as_ref();
                sacar(&ruta, &donde, pedido, componentes, &avisar, &avance)
                    .await
                    .map(|hecho| Some(hecho.into()))
            })
        },
    )
}

pub(super) type Avisar = Box<dyn Fn(Componente, EstadoComponente) + Send + Sync>;
pub(super) type Avanzar = Box<dyn Fn(f32) + Send + Sync>;

/// Lo que sale del conversor.
pub(super) struct Sacado {
    /// Dónde ha quedado.
    ruta: PathBuf,
    /// Los subtítulos que llevaba el original y en la copia no caben.
    sin_subtitulos: usize,
}

impl From<PathBuf> for Sacado {
    fn from(ruta: PathBuf) -> Self {
        Self {
            ruta,
            sin_subtitulos: 0,
        }
    }
}

impl From<Convertido> for Sacado {
    fn from(hecho: Convertido) -> Self {
        Self {
            ruta: hecho.ruta,
            sin_subtitulos: hecho.sin_subtitulos,
        }
    }
}

/// Lo que se hace con el conversor: da lo que ha salido, o nada si no hacía falta.
pub(super) type Obra =
    Pin<Box<dyn Future<Output = undaload_engines::Result<Option<Sacado>>> + Send>>;

/// Lo que se cuenta de una copia, con lo que no ha cabido en ella: quien los necesita tiene que saber dónde siguen.
pub(crate) fn con_lo_que_falta(dicho: String, sin_subtitulos: usize) -> String {
    if sin_subtitulos == 0 {
        return dicho;
    }
    let falta = t!("Los subtítulos que son dibujos no caben en la copia: siguen en el original");
    format!("{dicho}. {falta}")
}

/// Se convierte de uno en uno. Con otro a medias se dice, y no se empieza.
pub(super) fn hay_sitio_para_convertir(s: &mut State) -> bool {
    let Some(otro) = s.biblioteca.convirtiendo.as_ref().map(|c| c.titulo.clone()) else {
        return true;
    };
    s.avisar(
        Tono::Mal(Sujeto::llamado(&otro)),
        t!("Espera a que acabe el que se está convirtiendo"),
    );
    false
}

/// Pone al conversor a hacer algo con un archivo, y le dice dónde dejarlo. Va de uno en uno, se ve lo que lleva y se puede parar.
pub(super) fn con_el_conversor(
    s: &mut State,
    titulo: String,
    dicho: &'static str,
    ruta: PathBuf,
    obra: impl FnOnce(PathBuf, PathBuf, Option<GestorComponentes>, Avisar, Avanzar) -> Obra
    + Send
    + 'static,
) -> bool {
    if !hay_sitio_para_convertir(s) {
        return false;
    }
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let componentes = s.entorno.componentes().cloned();
    let suyo = titulo.clone();
    let tarea = s.entorno.lanzar_cortable(async move {
        let (contar, instalar) = (buzon.clone(), buzon.clone());
        let ultimo = std::sync::atomic::AtomicU32::new(0);
        let avance = move |parte: f32| {
            // De punto en punto: el conversor habla varias veces por segundo.
            let punto = (parte * 100.0) as u32;
            if ultimo.swap(punto, std::sync::atomic::Ordering::Relaxed) != punto {
                contar.enviar(Evento::Biblioteca(Noticia::Convertido(parte)));
            }
        };
        let hacer = async {
            let avisar: Avisar = Box::new(move |c, e| instalar.enviar(Evento::Componente(c, e)));
            let donde = motores.donde_dejar_copia(&ruta)?;
            let hecho = obra(ruta.clone(), donde, componentes, avisar, Box::new(avance)).await?;
            let Some(hecho) = hecho else {
                return Ok((None, 0));
            };
            let apuntado = motores.apuntar_hecho(&suyo, ruta, hecho.ruta).await?;
            Ok((Some(apuntado), hecho.sin_subtitulos))
        };
        let fin = hacer
            .await
            .map_err(|e: Box<dyn std::error::Error + Send + Sync>| {
                undaload_engines::fallos::frase(e.as_ref())
            });
        let sin_subtitulos = fin.as_ref().map_or(0, |(_, sin)| *sin);
        let fin = fin.map(|(hecho, _)| hecho);
        buzon.enviar(Evento::Biblioteca(Noticia::Acabado(Acabado::Convertido {
            titulo: suyo,
            dicho,
            sin_subtitulos,
            fin,
        })));
    });
    s.biblioteca.convirtiendo = Some(Convirtiendo {
        titulo,
        parte: None,
        tarea,
    });
    true
}

/// Pregunta en qué se quiere el sonido, y lo saca.
fn en_que_formato(s: &mut State, cual: String, ruta: PathBuf, tx: &mut Tx) {
    use undaload_engines::sacar::{Pedido, Que, Sonido};
    let dichos = [
        (Sonido::Mp3, t!("MP3, que suena en cualquier sitio")),
        (Sonido::Aac, t!("AAC, que ocupa menos")),
        (Sonido::Flac, t!("FLAC, sin perder nada")),
    ];
    let hoja = Hoja::de(
        dichos
            .iter()
            .map(|(como, dicho)| Linea::nueva(como.nombre(), *dicho))
            .collect(),
    );
    menus::abrir_hoja(s, hoja, ANCLA, tx, move |s: &mut State, elegido, _| {
        let como = Sonido::TODOS.into_iter().find(|c| c.nombre() == elegido);
        if let Some(como) = como {
            let pedido = Pedido {
                que: Que::Sonido(como, 0),
                trozo: None,
            };
            sacar(s, &cual, ruta.clone(), pedido);
        }
    });
}

/// Pregunta a qué se pasa el vídeo, y lo hace.
fn a_que_formato(s: &mut State, cual: String, ruta: PathBuf, tx: &mut Tx) {
    use undaload_engines::sacar::{Formato, Pedido, Que};
    let dichos = [
        (Formato::Hevc, t!("HEVC, que ocupa menos")),
        (Formato::ProRes, t!("ProRes, para montar. Ocupa mucho")),
        (Formato::Gif, t!("GIF, de 30 segundos como mucho")),
    ];
    let hoja = Hoja::de(
        dichos
            .iter()
            .map(|(como, dicho)| Linea::nueva(como.nombre(), *dicho))
            .collect(),
    );
    menus::abrir_hoja(s, hoja, ANCLA, tx, move |s: &mut State, elegido, _| {
        let como = Formato::TODOS.into_iter().find(|c| c.nombre() == elegido);
        if let Some(como) = como {
            let pedido = Pedido {
                que: Que::En(como),
                trozo: None,
            };
            sacar(s, &cual, ruta.clone(), pedido);
        }
    });
}

/// Deja de convertir. Lo que llevara hecho se borra solo.
pub fn no_convertir(s: &mut State) {
    if let Some(c) = s.biblioteca.convirtiendo.take() {
        c.tarea.abort();
    }
}

/// La descarga de la que son todos, si es una sola.
/// Lo mismo que «Ver en la tele» con uno solo.
pub(crate) fn a_la_tele(s: &mut State, id: i64) {
    let Some(ruta) = s.biblioteca.ficha(id).map(|f| f.e.ruta.clone()) else {
        return;
    };
    match una_descarga(s, &[id]) {
        Some(f) => reproduccion::ver_descarga(s, &f, true),
        None => suya_a_la_tele(s, &ruta),
    }
}

fn suya_a_la_tele(s: &mut State, ruta: &Path) {
    reproduccion::ver_suyo(s, ruta);
    if let Some(p) = &mut s.por_abrir {
        p.en_tele = true;
    }
}

fn una_descarga(s: &State, ids: &[i64]) -> Option<String> {
    let mut suyas = ids
        .iter()
        .map(|id| s.biblioteca.ficha(*id).and_then(|f| f.e.descarga.clone()));
    let primera = suyas.next()??;
    suyas
        .all(|d| d.as_ref() == Some(&primera))
        .then_some(primera)
}

/// Abre lo que toca de unos cuantos: por donde se iba, o el primero.
pub fn abrir(s: &mut State, ids: &[i64], tx: &mut Tx) {
    let toca = {
        let b = &s.biblioteca;
        let a_medias = |id: &&i64| {
            b.ficha(**id)
                .and_then(|f| super::avance(s, f))
                .is_some_and(|a| a < 1.0)
        };
        let sin_ver = |id: &&i64| b.ficha(**id).is_some_and(|f| super::avance(s, f).is_none());
        ids.iter()
            .find(a_medias)
            .or_else(|| ids.iter().find(sin_ver))
            .or(ids.first())
            .copied()
    };
    let Some(f) = toca.and_then(|id| s.biblioteca.ficha(id)).cloned() else {
        return;
    };

    let fila = f.e.descarga.as_deref().and_then(|d| s.fila_por_id(d));
    match &fila {
        // Una carpeta entera la abre su descarga, que sabe qué trae.
        Some(fila) if f.e.paquete => visor::abrir(s, Cosa::Descarga(fila), tx),
        Some(fila) => visor::abrir(s, Cosa::DeDescarga(fila, &f.e.ruta), tx),
        None if visor::como_se_abre(s, Cosa::Suya(&f.e.ruta)).con == Con::App && f.e.paquete => {
            crate::entregar::entregar_archivo(s, &f.e.ruta, Que::Finder, tx);
        }
        None => visor::abrir(s, Cosa::Suya(&f.e.ruta), tx),
    }
}

/// Dice que uno no está en su sitio, y ofrece buscarlo.
fn falta(s: &mut State, id: i64) {
    if let Some(e) = s.biblioteca.ficha(id).map(|f| f.e.clone()) {
        crate::movido::decir(s, e.descarga.as_deref(), &e.ruta);
    }
}

fn enviar(s: &mut State, ids: &[i64]) {
    let suyas: Vec<PathBuf> = rutas(s, ids)
        .into_iter()
        .filter(|r| se_llega_a(r))
        .collect();
    if suyas.is_empty() {
        match ids {
            [uno] => falta(s, *uno),
            _ => {
                s.avisar(
                    Tono::Mal(de_estos(s, ids)),
                    t!("Ya no están donde se guardaron"),
                );
            }
        }
        return;
    }
    let fichas = ids.iter().filter_map(|id| s.biblioteca.ficha(*id));
    let bytes = fichas.map(|f| f.e.tamano).sum();
    // El mismo cuadro que en Descargas: los de casa, alguien que está lejos o lo que ofrece macOS.
    crate::casa::proponer_enviar(s, suyas, Some(bytes), Some(ANCLA.to_owned()));
}

/// De dónde sale la hoja de compartir.
pub const ANCLA: &str = "biblioteca-panel";

/// Lo que se lleva al arrastrar `id`: él o, si está entre los elegidos, todos. Solo lo que se puede dar.
pub fn arrastre(s: &State, ids: &[i64]) -> Option<DragItem> {
    let filas = filas_por_id(s);
    let mut hay = ids
        .iter()
        .filter_map(|id| s.biblioteca.ficha(*id))
        .filter(|f| {
            let lista = descarga::opciones_de(s, fila_de(&filas, &f.e), f);
            descarga::ofrece(&lista, Que::Enviar).is_some()
        })
        .map(|f| f.e.ruta.clone())
        .filter(|r| se_llega_a(r))
        .peekable();
    hay.peek()?;
    Some(hay.fold(DragItem::new(), DragItem::file))
}

/// De lo que se ha soltado, lo que ya es de la Biblioteca.
pub fn conocidos(s: &State, rutas: &[PathBuf]) -> Vec<i64> {
    let buscadas: std::collections::HashSet<&PathBuf> = rutas.iter().collect();
    s.biblioteca
        .fichas
        .iter()
        .filter(|f| buscadas.contains(&f.e.ruta))
        .map(|f| f.e.id)
        .collect()
}

/// Se ha soltado algo encima de un apartado del lateral.
pub fn soltar_en(s: &mut State, sitio: &Sitio, rutas: &[PathBuf], tx: &mut Tx) {
    s.biblioteca.soltando_en = None;
    let ids = conocidos(s, rutas);
    if ids.is_empty() {
        traer(s, rutas);
        return;
    }
    match sitio {
        Sitio::Favoritos => favorito(s, &ids, true),
        Sitio::Adultos => es_para_adultos(s, &ids, true),
        Sitio::Coleccion(id) => a_la_coleccion(s, *id, &ids),
        Sitio::Papelera => hacer(s, &ids, Que::Papelera, tx),
        Sitio::Todo | Sitio::Clase(_) | Sitio::Espacio | Sitio::Semana | Sitio::Compras => {}
    }
}

/// Se han soltado archivos de fuera: se pregunta si se dejan donde están, se copian o se mueven.
pub fn traer(s: &mut State, rutas: &[PathBuf]) {
    s.arrastrando = false;
    let nuevas: Vec<PathBuf> = rutas
        .iter()
        .filter(|r| !super::se_mira(&s.biblioteca, r))
        .cloned()
        .collect();
    if nuevas.is_empty() {
        s.avisar(Tono::Bien, t!("Eso ya está en tu Biblioteca"));
        return;
    }
    // Se mira una vez y en el disco: el nombre no lo dice, que «Fotos 2026.verano» también es una carpeta.
    let carpetas = nuevas.iter().all(|r| es_carpeta(r));
    cuadro(
        s,
        Cuadro::Traer {
            rutas: nuevas,
            carpetas,
        },
    );
}

/// Una carpeta de verdad. Una app también lo es por dentro, pero nadie la llama así.
pub fn es_carpeta(ruta: &Path) -> bool {
    se_llega_a(ruta) && ruta.is_dir() && !undaload_sistema::es_app(ruta)
}

/// Se ha soltado algo en la ventana o en el icono: la persona dice si lo abre, lo guarda o lo comparte.
pub fn preguntar_por(s: &mut State, rutas: &[PathBuf]) {
    use crate::visor::{Con, Cosa, Especie, como_se_abre};
    s.arrastrando = false;
    let abrir = match rutas {
        // Lo de una carpeta se abre archivo a archivo.
        [una] if !(se_llega_a(una) && una.is_dir()) => {
            let como = como_se_abre(s, Cosa::Suya(una));
            // De un programa solo se enseña qué lleva: «Abrir» haría pensar que se pone en marcha.
            (como.especie != Especie::Programa).then_some(como.con)
        }
        _ => None,
    };
    let juego = match rutas {
        [una] if se_llega_a(una) && una.is_dir() => {
            undaload_engines::partidas::carpeta_de_un_juego(una)
        }
        _ => None,
    };
    cuadro(
        s,
        Cuadro::Soltado {
            juego,
            // Un programa se instala o se deja: desde aquí no se abre.
            abrir: abrir.filter(|con| *con != Con::Finder),
            guardar: rutas.iter().any(|r| !super::se_mira(&s.biblioteca, r)),
            compartir: rutas.len() == 1,
            rutas: rutas.to_vec(),
        },
    );
}

/// Añade una carpeta sin tocarla: lo de dentro se ve aquí y sigue donde está. Verla no es compartirla: desde el móvil
/// tampoco se ve mientras no se diga.
pub fn anadir_carpetas(s: &mut State, carpetas: Vec<PathBuf>) {
    let motores = s.entorno.motores();
    let Some(obrero) = s.biblioteca.obrero.clone() else {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Ahora no se puede añadir: tu Biblioteca no está abierta"),
        );
        return;
    };
    let suyas = carpetas.clone();
    super::gustar(s, |g| g.solo_aqui.extend(suyas));
    // Se dice ya: con muchas, tarda en salir la primera.
    s.biblioteca.mirando = true;
    let buzon = s.entorno.buzon();
    s.entorno.en_fila(move || {
        for ruta in carpetas {
            let suya = Sujeto::archivo(&ruta);
            let raiz = undaload_engines::store::Raiz { ruta, aviso: None };
            if let Err(e) = motores.store().poner_raiz(&raiz, ahora()) {
                let motivo = undaload_engines::fallos::frase(e.as_ref());
                buzon.enviar(Evento::NoSePudo(suya, motivo));
                buzon.enviar(Evento::Biblioteca(Noticia::Mirando(false)));
            }
        }
        obrero.carpetas();
    });
}

/// Una carpeta añadida se ve también desde su móvil, o solo en este Mac.
pub fn desde_el_movil(s: &mut State, carpeta: &Path, si: bool) {
    super::gustar(s, |g| {
        if si {
            g.solo_aqui.remove(carpeta);
        } else {
            g.solo_aqui.insert(carpeta.to_owned());
        }
    });
}

/// Elige una carpeta para añadirla.
pub fn elegir_carpeta(_: &mut State, tx: &mut Tx) {
    runtime::elegir_carpeta(tx, |s, carpeta| {
        if super::se_mira(&s.biblioteca, &carpeta) {
            s.avisar(Tono::Bien, t!("Esa carpeta ya está en tu Biblioteca"));
        } else {
            anadir_carpetas(s, vec![carpeta]);
        }
    });
}

/// Pide dónde está ahora una carpeta cuyo disco no aparece. No cambia nada hasta ver que dentro está lo mismo.
pub fn buscar_carpeta(tx: &mut Tx, vieja: PathBuf) {
    runtime::elegir_carpeta(tx, move |s, elegida| {
        let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
        s.entorno.runtime.spawn_blocking(move || {
            let hay = motores.se_parecen(&vieja, &elegida);
            let hay = hay.map_err(|e| undaload_engines::fallos::frase(e.as_ref()));
            buzon.enviar(Evento::Biblioteca(Noticia::Parecida(vieja, hay)));
        });
    });
}

/// Ya se sabe cuánto de ella hay en la elegida. Si falta algo, decide la persona.
pub(super) fn parecida(s: &mut State, vieja: PathBuf, hay: Result<Parecido, String>) {
    match hay {
        Err(motivo) => s.avisar(Tono::Mal(Sujeto::archivo(&vieja)), motivo),
        Ok(p) if p.estan == 0 => s.avisar(
            Tono::Mal(Sujeto::llamado(formato::ruta_visible(&p.carpeta))),
            t!("No es la misma carpeta: ahí no está nada de lo que tenía"),
        ),
        Ok(p) if p.faltan == 0 => pasar_carpeta(s, vieja, p.carpeta),
        Ok(hay) => cuadro(s, Cuadro::Faltan { vieja, hay }),
    }
}

/// Desde ahora la carpeta es la otra, y lo suyo sigue siendo lo mismo.
pub fn pasar_carpeta(s: &mut State, vieja: PathBuf, nueva: PathBuf) {
    // Si se bajaba a ella, lo suyo tiene que seguir pudiéndose analizar.
    if s.preferencias.destinos.contains(&vieja) {
        runtime::recordar_destino(s, &nueva);
    }
    // Si solo se veía en este Mac, en su sitio nuevo también, y desde antes de que esté en él.
    let solo_aqui = &s.preferencias.biblioteca.solo_aqui;
    let suyas: Vec<PathBuf> = solo_aqui
        .iter()
        .filter_map(|c| {
            if vieja.starts_with(c) {
                return Some(nueva.clone());
            }
            Some(nueva.join(c.strip_prefix(&vieja).ok()?))
        })
        .collect();
    super::gustar(s, |g| g.solo_aqui.extend(suyas));
    // Lo que tus reglas llevaban a ella, también.
    let en_ella = |r: &crate::reglas::Regla| r.carpeta.starts_with(&vieja);
    if s.preferencias.reglas.todas.iter().any(en_ella) {
        let (antes, ahora) = (vieja.clone(), nueva.clone());
        runtime::preferir(s, move |p| {
            for r in &mut p.reglas.todas {
                if let Some(suya) = ruta_movida(&r.carpeta, &antes, &ahora) {
                    r.carpeta = suya;
                }
            }
        });
        let suyas: Vec<PathBuf> = s
            .preferencias
            .reglas
            .todas
            .iter()
            .map(|r| r.carpeta.clone())
            .filter(|c| c.starts_with(&nueva))
            .collect();
        runtime::recordar_destinos(s, suyas);
    }
    let buzon = s.entorno.buzon();
    let pasar = move |motores: &EngineManager| {
        let fin = motores
            .pasar_carpeta(&vieja, &nueva)
            .map(|quietos| (vieja, nueva, quietos))
            .map_err(|e| undaload_engines::fallos::frase(e.as_ref()));
        buzon.enviar(Evento::Biblioteca(Noticia::Pasada(fin)));
    };
    cambios::escribir(s, pasar, Obrero::carpetas);
}

pub(super) fn pasada(s: &mut State, fin: Result<(PathBuf, PathBuf, usize), String>) {
    match fin {
        Err(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(t!("Biblioteca"))), motivo),
        Ok((vieja, nueva, quietos)) => {
            crate::continuar::se_mueven(s, &[(vieja, nueva.clone())]);
            let mut donde = formato::ruta_visible(&nueva);
            if quietos > 0 {
                donde.push_str(t!(
                    ". Lo de torrents y eD2k sigue esperando al disco de antes"
                ));
            }
            s.avisar_de(Tono::Bien, t!("Carpeta encontrada"), &donde);
        }
    }
}

/// Deja de mirar una carpeta. Sus archivos no se tocan. Si solo se veía en este Mac se sigue recordando: sus favoritos y
/// lo que esté en una colección se quedan en la Biblioteca.
pub fn quitar_carpeta(s: &mut State, carpeta: &Path) {
    s.biblioteca.carpetas.retain(|(c, _)| c != carpeta);
    let carpeta = carpeta.to_owned();
    let quitar = move |motores: &EngineManager| {
        if let Err(e) = motores.store().quitar_raiz(&carpeta) {
            undaload_sistema::diario::anotar("biblioteca", e);
        }
    };
    cambios::escribir(s, quitar, Obrero::carpetas);
}

/// Copia o mueve a la carpeta de Undaload lo que se ha soltado.
pub fn traer_a_undaload(s: &mut State, rutas: &[PathBuf], mover: bool) {
    let Some(general) = s.biblioteca.general.clone() else {
        return;
    };
    let carpetas: Vec<PathBuf> = rutas
        .iter()
        .filter(|r| se_llega_a(r) && r.is_dir())
        .cloned()
        .collect();
    let cambios: Vec<CambioDeSitio> = rutas
        .iter()
        .filter_map(|r| {
            let l = super::Lectura::de(r, carpetas.contains(r), &[]);
            Some(CambioDeSitio {
                de: r.clone(),
                carpeta: general.join(if l.adulta {
                    super::lectura::CARPETA_ADULTOS
                } else {
                    l.clase.titulo()
                }),
                nombre: r.file_name()?.to_str()?.to_owned(),
            })
        })
        .collect();
    let cuantos = match cambios.len() {
        1 => t!("1 archivo").to_owned(),
        n => tf!("{n} archivos"),
    };
    let (titulo, dicho) = if mover {
        (
            tf!("Traer {cuantos}"),
            tf!("Traído a tu Biblioteca: {cuantos}"),
        )
    } else {
        (
            tf!("Copiar {cuantos}"),
            tf!("Copiado a tu Biblioteca: {cuantos}"),
        )
    };
    en_fondo(s, titulo.clone(), dicho, move |motores, avance| {
        Box::pin(async move {
            if mover {
                motores.cambiar_de_sitio(&titulo, cambios, avance).await
            } else {
                motores.copiar_a(&titulo, cambios).await
            }
        })
    });
}

/// Lleva unos cuantos a otra carpeta.
pub fn llevar(s: &mut State, ids: &[i64], carpeta: PathBuf) {
    llevar_a(s, ids, carpeta, false);
}

/// Lo mismo, haciendo antes la carpeta.
pub(crate) fn llevar_a_una_nueva(s: &mut State, ids: &[i64], carpeta: PathBuf) {
    llevar_a(s, ids, carpeta, true);
}

fn llevar_a(s: &mut State, ids: &[i64], carpeta: PathBuf, nueva: bool) {
    // Sin recordarla, lo movido quedaría fuera de donde se puede analizar.
    runtime::recordar_destino(s, &carpeta);
    let primera = ids.first().and_then(|id| s.biblioteca.ficha(*id));
    if let Some(f) = primera.filter(|f| f.e.bajado && !f.adulta) {
        let (c, nombre) = (
            crate::reglas::Cosa::de_ficha(f),
            f.e.ruta.to_string_lossy().into_owned(),
        );
        crate::reglas::ofrecer(s, &c, &carpeta, &nombre);
    }
    let cambios: Vec<CambioDeSitio> = rutas(s, ids)
        .into_iter()
        .filter_map(|de| {
            let nombre = de.file_name()?.to_str()?.to_owned();
            Some(CambioDeSitio {
                de,
                carpeta: carpeta.clone(),
                nombre,
            })
        })
        .collect();
    let (cuales, a) = (de_cuales(s, ids), formato::ruta_visible(&carpeta));
    let titulo = tf!("Mover {cuales}");
    let dicho = match ids {
        [_] => tf!("{} está ahora en {a}", formato::mayuscula(&cuales)),
        _ => tf!("{} están ahora en {a}", formato::mayuscula(&cuales)),
    };
    en_fondo(s, titulo.clone(), dicho, move |motores, avance| {
        Box::pin(async move {
            if nueva {
                tokio::fs::create_dir_all(&carpeta).await?;
            }
            motores.cambiar_de_sitio(&titulo, cambios, avance).await
        })
    });
}

/// Con lo que se llama como cada vídeo, que cambia con él: sin su nombre, sus subtítulos dejarían de salir. Mira el disco.
fn y_sus_subtitulos(mut cambios: Vec<CambioDeSitio>) -> Vec<CambioDeSitio> {
    let ya: BTreeSet<PathBuf> = cambios.iter().map(|c| c.de.clone()).collect();
    let suyos: Vec<CambioDeSitio> = cambios
        .iter()
        .filter(|c| visor::Especie::de(&c.de) == visor::Especie::Video && c.de.is_file())
        .flat_map(|c| organizar::acompanantes(&c.de, &c.carpeta.join(&c.nombre)))
        .filter(|(de, _)| !ya.contains(de))
        .filter_map(|(de, a)| {
            Some(CambioDeSitio {
                carpeta: a.parent()?.to_owned(),
                nombre: a.file_name()?.to_str()?.to_owned(),
                de,
            })
        })
        .collect();
    cambios.extend(suyos);
    cambios
}

/// Cambia el nombre a unos cuantos, sin tocar su extensión y con una sola vuelta atrás.
pub(crate) fn llamar_a_varias(s: &mut State, nuevos: Vec<(PathBuf, String)>) {
    let cuantos = nuevos.len();
    let cambios: Vec<CambioDeSitio> = nuevos
        .into_iter()
        .filter_map(|(de, nombre)| {
            // La de una app también se queda: sin ella no se abre.
            let suya = de.is_file() || undaload_sistema::es_app(&de);
            let nombre = match de.extension().filter(|_| suya) {
                Some(e) => format!("{nombre}.{}", e.to_string_lossy()),
                None => nombre,
            };
            Some(CambioDeSitio {
                carpeta: de.parent()?.to_owned(),
                de,
                nombre,
            })
        })
        .collect();
    let titulo = tf!("Cambiar el nombre de {cuantos} cosas");
    let dicho = tf!("Cambiado el nombre de {cuantos} cosas");
    en_fondo(s, titulo.clone(), dicho, move |motores, avance| {
        Box::pin(async move {
            let cambios = tokio::task::spawn_blocking(move || y_sus_subtitulos(cambios)).await?;
            motores.cambiar_de_sitio(&titulo, cambios, avance).await
        })
    });
}

/// Cómo quedarían los del cuadro: el nombre de ahora y el nuevo de cada uno.
pub(crate) fn como_quedarian(
    s: &State,
    ids: &[i64],
    patron: &str,
) -> Result<Vec<(String, String)>, super::patron::NoVale> {
    let suyas: Vec<&Ficha> = ids
        .iter()
        .filter_map(|id| s.biblioteca.ficha(*id))
        .collect();
    let de_ejemplo = suyas
        .first()
        .filter(|_| suyas.len() > 1)
        .and_then(|primera| super::patron::de_ejemplo(patron, primera));
    super::patron::aplicar(&suyas, de_ejemplo.as_deref().unwrap_or(patron))
}

/// Les pone los nombres que se ven en el cuadro. Con una sola vuelta atrás.
pub fn renombrar_varios(s: &mut State) {
    let Some(Dialogo::Biblioteca(Cuadro::Nombres { ids, patron })) = &s.dialogo else {
        return;
    };
    let suyas = ids.iter().filter_map(|id| s.biblioteca.ficha(*id));
    let rutas: Vec<PathBuf> = suyas.map(|f| f.e.ruta.clone()).collect();
    // Lo que no vale ya lo dice debajo.
    let Ok(quedan) = como_quedarian(s, ids, &patron.text) else {
        return;
    };
    let cambian: Vec<(PathBuf, String)> = rutas
        .into_iter()
        .zip(quedan)
        .filter(|(_, (antes, nuevo))| antes != nuevo)
        .map(|(ruta, (_, nuevo))| (ruta, nuevo))
        .collect();
    s.dialogo = None;
    if !cambian.is_empty() {
        llamar_a_varias(s, cambian);
    }
}

/// Añade un hueco a lo que se está escribiendo.
pub fn poner_hueco(s: &mut State, hueco: &str) {
    if let Some(Dialogo::Biblioteca(Cuadro::Nombres { patron, .. })) = &mut s.dialogo {
        patron.insert(hueco);
    }
}

/// Le pone el nombre escrito en su cuadro.
pub fn renombrar(s: &mut State) {
    let Some(Dialogo::Biblioteca(Cuadro::Nombre { id, texto, .. })) = &s.dialogo else {
        return;
    };
    let (id, escrito) = (*id, texto.text.trim().to_owned());
    let Some(f) = s.biblioteca.ficha(id) else {
        s.dialogo = None;
        return;
    };
    let ruta = f.e.ruta.clone();
    match llamar_a(s, &ruta, &escrito) {
        Ok(()) => s.dialogo = None,
        Err(motivo) => {
            if let Some(Dialogo::Biblioteca(Cuadro::Nombre { fallo, .. })) = &mut s.dialogo {
                *fallo = Some(motivo);
            }
        }
    }
}

/// Cambia el nombre de uno, sin cuadro: el asistente ya lo ha preguntado.
///
/// # Errors
/// Si no está o el nombre no vale.
pub(crate) fn llamar(s: &mut State, id: i64, nombre: &str) -> Result<(), String> {
    let f = s
        .biblioteca
        .ficha(id)
        .ok_or(t!("Ya no está en la Biblioteca."))?;
    let ruta = f.e.ruta.clone();
    llamar_a(s, &ruta, nombre.trim())
}

fn llamar_a(s: &mut State, ruta: &Path, escrito: &str) -> Result<(), String> {
    let extension = ruta.extension().map(|e| e.to_string_lossy().into_owned());
    // La extensión dice con qué se abre: se queda.
    let nombre = extension.map_or_else(|| escrito.to_owned(), |ext| format!("{escrito}.{ext}"));
    let valido = undaload_engines::directa::nombre_elegido(&nombre).is_some_and(|n| n == nombre);
    if escrito.is_empty() || !valido {
        return Err(
            t!("Ese nombre no vale: no puede llevar «/» ni «:», ni empezar por un punto")
                .to_owned(),
        );
    }
    if ruta.file_name().is_some_and(|n| *n == *nombre) {
        s.biblioteca.ultimo = Some(true);
        return Ok(());
    }
    let carpeta = ruta
        .parent()
        .map(Path::to_owned)
        .ok_or(t!("No se encuentra su carpeta."))?;
    let ruta = ruta.to_owned();
    let titulo = tf!("Cambiar el nombre a «{escrito}»");
    let cambio = CambioDeSitio {
        de: ruta,
        carpeta,
        nombre,
    };
    let dicho = tf!("Ahora se llama «{escrito}»");
    en_fondo(s, titulo.clone(), dicho, move |motores, avance| {
        Box::pin(async move {
            let cambios = tokio::task::spawn_blocking(move || y_sus_subtitulos(vec![cambio]));
            motores
                .cambiar_de_sitio(&titulo, cambios.await?, avance)
                .await
        })
    });
    Ok(())
}

/// Los manda a la Papelera.
pub fn tirar(s: &mut State, ids: &[i64]) {
    // Lo que se está yendo todavía se ve, pero ya no se puede tocar.
    let quedan: Vec<i64> = ids
        .iter()
        .copied()
        .filter(|id| s.tsunami.se_lleva(&[*id]).is_none() && !s.yendose.se_van(&[*id]))
        .collect();
    if quedan.is_empty() {
        return;
    }
    let ids = quedan.as_slice();
    // Otra tanda va detrás de la que se está tirando. Cualquier otra cosa tiene que acabar antes.
    let detras = s.yendose.de_la_biblioteca();
    if !detras && ocupada(s) {
        return;
    }
    let (cuales, mut suyas) = (de_cuales(s, ids), rutas(s, ids));
    // Con la obra se va lo que venía con ella: si no, sus capturas aparecerían como algo aparte.
    suyas.extend(super::junto::se_van_con(&s.biblioteca, ids));
    let viendose: Vec<String> = ids
        .iter()
        .filter_map(|id| s.biblioteca.ficha(*id)?.e.descarga.clone())
        .collect();
    for id in viendose {
        reproduccion::soltar(s, &id);
    }
    let titulo = tf!("Mover {cuales} a la Papelera");
    if !detras {
        crate::tsunami::pedir(s, ids);
    }
    let numero = crate::yendose::de_la_biblioteca(s, ids);
    soltar(s);
    s.biblioteca.en_marcha = Some((titulo.clone(), None));
    let de_quien: HashMap<PathBuf, i64> =
        rutas(s, ids).into_iter().zip(ids.iter().copied()).collect();
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let hilos = s.entorno.runtime.handle().clone();
    s.entorno.runtime.spawn_blocking(move || {
        let al_irse = |ruta: &Path| {
            buzon.enviar(Evento::Biblioteca(Noticia::VaUnArchivo(
                numero,
                ruta.to_owned(),
            )));
        };
        let fin = hilos
            .block_on(motores.tirar_los_que_se_pueda(&titulo, suyas, al_irse))
            .map_err(|e| undaload_engines::fallos::frase(e.as_ref()));
        buzon.enviar(Evento::Biblioteca(Noticia::Acabado(Acabado::Tirado {
            numero,
            de_quien,
            fin,
        })));
    });
}

/// Se han tirado unos cuantos, o los que se haya podido.
fn tirados(
    s: &mut State,
    numero: u64,
    de_quien: &HashMap<PathBuf, i64>,
    fin: Result<HechoEnBiblioteca, String>,
) {
    let (hecho, no, faltan) = match fin {
        Ok(mut hecho) => {
            let no = std::mem::take(&mut hecho.no);
            let faltan = std::mem::take(&mut hecho.faltan);
            (hecho, no, faltan)
        }
        // No se ha llegado a empezar: ninguno se ha movido.
        Err(motivo) => {
            let todos = de_quien.keys().map(|r| (r.clone(), motivo.clone()));
            (HechoEnBiblioteca::default(), todos.collect(), Vec::new())
        }
    };
    let perdidos: Vec<i64> = faltan
        .iter()
        .filter_map(|ruta| de_quien.get(ruta).copied())
        .collect();
    let siguen: std::collections::HashSet<i64> = no
        .iter()
        .filter_map(|(ruta, _)| de_quien.get(ruta).copied())
        .chain(perdidos.iter().copied())
        .collect();
    let idos: Vec<i64> = de_quien
        .values()
        .copied()
        .filter(|id| !siguen.contains(id))
        .collect();
    let queda = s
        .yendose
        .acabar_en_la_biblioteca(numero, &idos, &no, &faltan);
    if !s.yendose.de_la_biblioteca() {
        s.biblioteca.en_marcha = None;
    }
    let hay = !hecho.quedan.is_empty();
    crate::tsunami::solo(s, &idos);
    crate::tsunami::acabar(s, hay.then_some(hecho.apunte));
    s.biblioteca.ultimo = Some(no.is_empty() && perdidos.is_empty());
    // Va antes que los demás: es malo, y lo bueno espera detrás en vez de perderse.
    crate::yendose::contar_los_que_faltan(s, numero, &queda, perdidos);
    let cuales = de_cuales(s, &idos);
    let adulta = |id: &&i64| s.biblioteca.ficha(**id).is_some_and(|f| f.adulta);
    let se_cuentan = idos.iter().filter(|id| !adulta(id)).count();
    undine::apuntar(s, Hecha::Borrado, se_cuentan, None);
    let sin_copia = super::repetidos::se_van_todas(s, &idos.iter().copied().collect());
    if hay && !s.tsunami.retiene() {
        // El índice puede tardar en leerse: lo que ya no está deja de verse ahora.
        s.biblioteca.retocar(&idos, |e| e.tirado = hecho.apunte);
    }
    if hay {
        let titulo = tf!("Mover {cuales} a la Papelera");
        apilar(
            s,
            Vuelta::Diario {
                apunte: hecho.apunte,
                titulo,
            },
        );
    }
    if no.is_empty() && idos.is_empty() {
        // Ya está dicho: no quedaba ninguno en su carpeta.
    } else if no.is_empty() && !hay {
        // Su motor las ha quitado y no había nada que mover: decir que está en la Papelera haría buscarlo allí.
        s.biblioteca.retocar(&idos, |e| e.falta = true);
        s.avisar(Tono::Mal(de_estos(s, &idos)), *runtime::SIN_ARCHIVO);
    } else if no.is_empty() {
        let mut dicho = tf!("{} en la Papelera", formato::mayuscula(&cuales));
        if let Some(de) = sin_copia {
            dicho.push_str(&tf!(". No queda ninguna copia de {de}"));
        }
        let ocupan = crate::yendose::lo_que_ocupa(idos.len(), queda.bytes);
        s.avisar_con_vuelta(dicho, ocupan);
    } else {
        crate::yendose::contar_las_que_no(s, &queda, hay);
    }
}

/// Quita de la Biblioteca los que ya no estaban en su carpeta al tirar esa tanda. En el disco no toca nada.
pub(crate) fn olvidar_los_que_faltan(s: &mut State, numero: u64) {
    let mut ids = s.yendose.perdidos(numero);
    ids.retain(|id| s.biblioteca.ficha(*id).is_some());
    if ids.is_empty() {
        // Se ha puesto al día sola mientras se leía el aviso.
        s.avisar(Tono::Bien, t!("Eso ya no está en la Biblioteca."));
        return;
    }
    let (cuales, suyas) = (de_cuales(s, &ids), rutas(s, &ids));
    s.biblioteca.retocar(&ids, |e| e.falta = true);
    let cuales = formato::mayuscula(&cuales);
    let (buzon, dichos) = (s.entorno.buzon(), cuales.clone());
    let olvidar = move |motores: &EngineManager| {
        // Al releer vuelven a salir: hay que decir por qué.
        if let Err(e) = motores.olvidar_los_que_faltan(&suyas) {
            let motivo = undaload_engines::fallos::en_frase(e);
            buzon.enviar(Evento::NoSePudo(
                Sujeto::Llamado(dichos),
                formato::mayuscula(&motivo),
            ));
        }
    };
    cambios::escribir(s, olvidar, Obrero::releer);
    s.avisar(Tono::Bien, tf!("{cuales} fuera de la Biblioteca"));
}

/// Dice si hay algo a medias, y se lo dice a la persona: dos cosas a la vez con los archivos se pisarían.
fn ocupada(s: &mut State) -> bool {
    let Some((otro, _)) = &s.biblioteca.en_marcha else {
        return false;
    };
    let otro = otro.clone();
    s.avisar(
        Tono::Mal(Sujeto::llamado(&otro)),
        t!("Espera a que acabe lo que se está haciendo"),
    );
    true
}

type Futuro = std::pin::Pin<Box<dyn Future<Output = undaload_engines::Result<HechoEnBiblioteca>>>>;
type Avance = Box<dyn Fn(usize, usize) + Send>;

/// Hace algo con archivos fuera del hilo de la interfaz, y lo cuenta al acabar. De uno en uno: dos a la vez se
/// pisarían.
pub(crate) fn en_fondo(
    s: &mut State,
    titulo: String,
    dicho: String,
    hacer: impl FnOnce(Arc<EngineManager>, Avance) -> Futuro + Send + 'static,
) {
    if ocupada(s) {
        return;
    }
    s.biblioteca.en_marcha = Some((titulo.clone(), None));
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let hilos = s.entorno.runtime.handle().clone();
    s.entorno.runtime.spawn_blocking(move || {
        let avisa = buzon.clone();
        let avance: Avance = Box::new(move |van, total| {
            // Con miles, uno de cada cien basta para que se vea moverse.
            if van == total || van.is_multiple_of((total / 100).max(1)) {
                avisa.enviar(Evento::Biblioteca(Noticia::Avance(van, total)));
            }
        });
        let fin = hilos
            .block_on(hacer(motores, avance))
            .map_err(|e| undaload_engines::fallos::frase(e.as_ref()));
        buzon.enviar(Evento::Biblioteca(Noticia::Acabado(Acabado::Hecho {
            titulo,
            dicho,
            fin,
        })));
    });
}

/// Como [`en_fondo`], con lo que va diciendo por dónde va y por lo que se puede parar.
fn en_fondo_y_se_ve(
    s: &mut State,
    titulo: String,
    dicho: String,
    marcha: Arc<Marcha>,
    hacer: impl FnOnce(Arc<EngineManager>, Avance) -> Futuro + Send + 'static,
) {
    let libre = s.biblioteca.en_marcha.is_none();
    en_fondo(s, titulo, dicho, hacer);
    if libre {
        s.biblioteca.marcha = Some(marcha);
    }
}

/// Descomprime un archivo suelto. `salvar` es quedarse con lo que se pueda de uno dañado.
pub(crate) fn descomprimir(s: &mut State, cual: String, ruta: PathBuf, salvar: bool) {
    let titulo = tf!("Descomprimir {cual}");
    let dicho = tf!("Descomprimido {cual}, a su lado");
    let marcha = Arc::new(Marcha::default());
    let suya = Arc::clone(&marcha);
    let libre = s.biblioteca.en_marcha.is_none();
    let archivo = ruta.clone();
    en_fondo_y_se_ve(s, titulo.clone(), dicho, marcha, move |motores, _| {
        Box::pin(async move { motores.descomprimir(&titulo, archivo, salvar, suya).await })
    });
    if libre {
        s.biblioteca.descomprimiendo = Some((ruta, cual));
    }
}

/// Uno suelto no se ha podido descomprimir. Si tiene arreglo, se ofrece; dice si lo tiene.
fn seguir_con_el_que_no(s: &mut State, no: &str) -> bool {
    let Some((ruta, cual)) = s.biblioteca.descomprimiendo.take() else {
        return false;
    };
    match Tropiezo::de(no) {
        // Su visor pide la contraseña, y desde él se saca lo que se quiera.
        Some(Tropiezo::Clave) => visor::abrir_como(s, None, &ruta, visor::Especie::Comprimido),
        Some(Tropiezo::Danado) => s.abrir(Dialogo::Danado { ruta, cual }),
        _ => return false,
    }
    true
}

/// Deja al lado una copia de una imagen en otro formato. La lee y la escribe el taller, encerrado.
pub(crate) fn pasar_imagen(s: &mut State, cual: &str, ruta: PathBuf, formato: Formato) {
    let titulo = tf!("Pasar «{cual}» a {}", formato.nombre());
    let dicho = tf!("Copia de «{cual}» en {}, a su lado", formato.nombre());
    en_fondo(s, titulo.clone(), dicho, move |motores, _| {
        Box::pin(async move {
            let de = ruta.clone();
            let hecha = tokio::task::spawn_blocking(move || copia_en_otro_formato(&ruta, formato))
                .await??;
            motores.apuntar_hecho(&titulo, de, hecha).await
        })
    });
}

fn copia_en_otro_formato(ruta: &Path, formato: Formato) -> undaload_engines::Result<PathBuf> {
    /// Sin diferencia a la vista, y mucho menos que al máximo.
    const CALIDAD: f32 = 0.92;
    let taller = Taller::nuevo(Lanzador::este()?, Limites::default());
    let doc = undaload_engines::taller::abrir(&taller, ruta)?;
    let base = ruta.file_stem().unwrap_or_default().to_string_lossy();
    let carpeta = ruta.parent().ok_or(t!("no tiene carpeta"))?;
    let (hecha, archivo) = nuevo_al_lado(carpeta, &base, formato.extension())?;
    let que = Guardar {
        pagina: 0,
        cuadro: 0,
        zona: [0.0, 0.0, 1.0, 1.0],
        retoque: Retoque::default(),
        giro: 0,
        espejo: false,
        formato,
        calidad: CALIDAD,
        lado: None,
    };
    if let Err(e) = doc.guardar(que, archivo).esperar() {
        let _ = std::fs::remove_file(&hecha);
        return Err(e.to_string().into());
    }
    Ok(hecha)
}

/// Crea un archivo con ese nombre, o con un número detrás si ya lo hay. Nunca pisa.
fn nuevo_al_lado(
    carpeta: &Path,
    base: &str,
    extension: &str,
) -> std::io::Result<(PathBuf, std::fs::File)> {
    let mut n = 1;
    loop {
        let nombre = match n {
            1 => format!("{base}.{extension}"),
            n => format!("{base} ({n}).{extension}"),
        };
        let ruta = carpeta.join(nombre);
        match std::fs::File::create_new(&ruta) {
            Ok(archivo) => return Ok((ruta, archivo)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 1000 => n += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Hace el comprimido como se ha pedido en su cuadro.
pub(crate) fn comprimir(s: &mut State) {
    let Some(Dialogo::Comprimir(pedido)) = &mut s.dialogo else {
        return;
    };
    let receta = match pedido.receta() {
        Ok(receta) => receta,
        Err(no) => {
            pedido.fallo = Some(no);
            return;
        }
    };
    let nombre = pedido.nombre.text.trim().to_owned();
    if nombre.is_empty() {
        pedido.fallo = Some(t!("Escribe un nombre").to_owned());
        return;
    }
    let (ids, cuales) = (pedido.ids.clone(), pedido.cuales.clone());
    s.dialogo = None;
    hacer_el_comprimido(s, &ids, &cuales, nombre, receta);
}

fn hacer_el_comprimido(
    s: &mut State,
    ids: &[i64],
    cuales: &str,
    nombre: String,
    receta: undaload_engines::crear::Receta,
) {
    let suyas = rutas(s, ids);
    let Some(carpeta) = suyas.first().and_then(|r| r.parent()).map(Path::to_owned) else {
        s.avisar(
            Tono::Mal(Sujeto::llamado(cuales)),
            t!("Ya no está donde estaba"),
        );
        return;
    };
    let titulo = tf!("Comprimir {cuales}");
    let dicho = tf!("Comprimido {cuales}, a su lado");
    let marcha = Arc::new(Marcha::default());
    let suya = Arc::clone(&marcha);
    en_fondo_y_se_ve(s, titulo.clone(), dicho, marcha, move |motores, _| {
        Box::pin(async move {
            motores
                .comprimir(&titulo, suyas, carpeta, &nombre, receta, suya)
                .await
        })
    });
}

/// Comprime unos cuantos en un ZIP con ese nombre, a su lado. No toca el cuadro que tenga abierto la persona.
pub(crate) fn comprimir_en(s: &mut State, ids: &[i64], nombre: &str) {
    let cuales = de_cuales(s, ids);
    let receta = Pedido {
        ids: ids.to_vec(),
        cuales: cuales.clone(),
        nombre: TextEdit::new(nombre),
        clase: Clase::default(),
        clave: TextEdit::new("").secure(),
        trozo: 0,
        fallo: None,
    }
    .receta();
    match receta {
        Ok(receta) => hacer_el_comprimido(s, ids, &cuales, nombre.trim().to_owned(), receta),
        Err(no) => s.avisar(Tono::Mal(Sujeto::llamado(nombre)), no),
    }
}

/// Deja lo que se está comprimiendo o descomprimiendo. No queda nada a medias.
pub(crate) fn parar(s: &mut State) {
    if let Some(marcha) = &s.biblioteca.marcha {
        marcha.parar();
    }
}

/// Algo ha acabado: se cuenta, y se puede deshacer.
pub(super) fn acabar(s: &mut State, acabado: Acabado) {
    let puede_cambiarla = matches!(
        acabado,
        Acabado::Hecho { .. }
            | Acabado::Tirado { .. }
            | Acabado::Vuelto { .. }
            | Acabado::Vaciada(_)
    );
    match acabado {
        Acabado::Hecho { titulo, dicho, fin } => {
            s.biblioteca.en_marcha = None;
            s.biblioteca.marcha = None;
            crate::reglas::movida(s, fin.is_ok());
            s.biblioteca.ultimo = Some(fin.is_ok());
            s.biblioteca.por_que = fin.as_ref().err().cloned();
            if std::mem::take(&mut s.biblioteca.ordenando) && fin.is_ok() {
                undine::apuntar(s, Hecha::Ordenado, 1, None);
            }
            if let Err(no) = &fin
                && seguir_con_el_que_no(s, no)
            {
                return;
            }
            s.biblioteca.descomprimiendo = None;
            match fin {
                Ok(hecho) => {
                    crate::continuar::se_mueven(s, &hecho.cambian);
                    apilar(
                        s,
                        Vuelta::Diario {
                            apunte: hecho.apunte,
                            titulo,
                        },
                    );
                    let detalle = match hecho.copias {
                        0 => String::new(),
                        1 => t!("Es una copia que no ocupa: el original se sigue compartiendo desde su sitio")
                            .to_owned(),
                        n => tf!("{n} son copias: sus originales se siguen compartiendo"),
                    };
                    // Comprimir y duplicar también hacen copias, y ahí no hay nada que explicar.
                    let ya_lo_dice = [
                        t!("Copiado a tu Biblioteca"; "así empieza «Copiado a tu Biblioteca: {cuantos}»"),
                        t!("Duplicado"; "así empieza «Duplicado {cuales}: no ocupa hasta que lo cambies»"),
                        t!("Comprimido"; "así empieza «Comprimido {cuales}, a su lado»"),
                    ];
                    let detalle = if ya_lo_dice.iter().any(|d| dicho.starts_with(d)) {
                        String::new()
                    } else {
                        detalle
                    };
                    s.avisar_con_vuelta(dicho, detalle);
                    soltar(s);
                }
                Err(motivo) => {
                    s.avisar(
                        Tono::Mal(Sujeto::llamado(&titulo)),
                        formato::mayuscula(&motivo),
                    );
                }
            }
        }
        Acabado::Tirado {
            numero,
            de_quien,
            fin,
        } => {
            let hay = fin.as_ref().is_ok_and(|h| !h.quedan.is_empty());
            tirados(s, numero, &de_quien, fin);
            deshacer_si_se_pidio(s, hay);
        }
        Acabado::Convertido {
            titulo,
            dicho,
            sin_subtitulos,
            fin,
        } => {
            // Si ya no consta, se paró cuando acababa.
            if s.biblioteca.convirtiendo.take().is_none() {
                return;
            }
            s.biblioteca.ultimo = Some(fin.is_ok());
            match fin {
                Ok(None) => s.avisar(
                    Tono::Bien,
                    t!("Ya servía como está: no hacía falta convertirlo"),
                ),
                Ok(Some(hecho)) => {
                    let queda = hecho
                        .quedan
                        .first()
                        .and_then(|r| r.file_name())
                        .map(|n| n.to_string_lossy().into_owned());
                    let apunte = hecho.apunte;
                    apilar(s, Vuelta::Diario { apunte, titulo });
                    let detalle = tf!("Queda a su lado: «{}»", queda.unwrap_or_default());
                    let detalle = con_lo_que_falta(detalle, sin_subtitulos);
                    s.avisar_con_vuelta(dicho, detalle);
                }
                Err(motivo) => s.avisar(
                    Tono::Mal(Sujeto::llamado(&titulo)),
                    formato::mayuscula(&motivo),
                ),
            }
        }
        Acabado::EnElLector(llegado) => super::al_lector::acabar(s, llegado),
        Acabado::Vuelto {
            vuelta,
            cambian,
            queda,
            fin,
        } => {
            s.biblioteca.en_marcha = None;
            crate::continuar::se_mueven(s, &cambian);
            crate::tsunami::vuelto(s, vuelta.apuntes(), fin.is_ok());
            s.biblioteca.ultimo = Some(fin.is_ok());
            s.biblioteca.por_que = fin.as_ref().err().cloned();
            match fin {
                Ok(()) => {
                    // Undine cuenta lo que se tira, y esto no se había tirado.
                    if !matches!(vuelta, Vuelta::DeLaLista { .. }) {
                        undine::apuntar(s, Hecha::Deshecho, 1, None);
                    }
                    let que = formato::minuscula(&vuelta.titulo());
                    s.avisar(Tono::Bien, tf!("Deshecho: {que}"));
                }
                Err(motivo) => {
                    if let Some(queda) = queda {
                        apilar(s, queda);
                    }
                    s.avisar(
                        Tono::Mal(Sujeto::llamado(vuelta.titulo())),
                        tf!("No se ha podido deshacer: {motivo}"),
                    );
                }
            }
        }
        Acabado::Etiquetado {
            previstas,
            antes,
            fallo,
        } => {
            s.biblioteca.ultimo = Some(fallo.is_none());
            ya_etiquetado(s, &previstas, antes);
            if let Some(fallo) = fallo {
                s.avisar(
                    Tono::Mal(Sujeto::LaApp),
                    tf!("No se han podido poner en todos: {fallo}"),
                );
            }
        }
        Acabado::Analizado { cual, fin } => {
            s.biblioteca.en_marcha = None;
            match fin {
                Ok(Dictamen::Limpio) => {
                    s.avisar_de(Tono::Bien, t!("Está limpio: ya se puede abrir"), &cual);
                }
                Ok(Dictamen::SinGarantias) => s.avisar(Tono::Mal(Sujeto::llamado(&cual)), t!("No se ha podido analizar entero. Ábrelo solo si te fías de quien lo hace")),
                Ok(Dictamen::Apartado) => {
                    s.avisar(Tono::Mal(Sujeto::llamado(&cual)), t!("Tenía malware y se ha apartado"));
                }
                Ok(Dictamen::Malware) => s.avisar(Tono::Mal(Sujeto::llamado(&cual)), t!("Tiene malware y no se ha podido apartar: no lo abras, llévalo a la Papelera")),
                Err(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(&cual)), formato::mayuscula(&motivo)),
            }
        }
        Acabado::Vaciada(fin) => {
            s.biblioteca.en_marcha = None;
            s.biblioteca.ultimo = Some(fin.is_ok());
            match fin {
                Ok(n) => s.avisar(
                    Tono::Bien,
                    if n == 1 {
                        t!("Borrado para siempre: 1 archivo").to_owned()
                    } else {
                        tf!("Borrados para siempre: {n} archivos")
                    },
                ),
                Err(motivo) => s.avisar(Tono::Mal(Sujeto::llamado(t!("Papelera"))), motivo),
            }
            runtime::mirar_disco(s);
        }
    }
    // Los archivos ya han cambiado: lo que se leyera antes de acabar tampoco vale.
    cambios::escribir(s, |_| {}, Obrero::releer);
    // El lateral la enseña en cuanto tiene algo, se esté donde se esté.
    if puede_cambiarla {
        mirar_papelera(s);
    }
}

pub(crate) fn apilar(s: &mut State, vuelta: Vuelta) {
    let vueltas = &mut s.biblioteca.vueltas;
    if vueltas.len() >= MAX_VUELTAS {
        vueltas.remove(0);
    }
    vueltas.push(vuelta);
}

/// Ya se sabe qué etiquetas tenía cada archivo: es lo que se repondrá. Lo que no ha cambiado no se deshace, y lo que se ha
/// deshecho mientras se escribían no se apunta otra vez.
fn ya_etiquetado(
    s: &mut State,
    previstas: &[(i64, PathBuf, Vec<String>)],
    antes: Vec<(i64, PathBuf, Vec<String>)>,
) {
    let vueltas = &mut s.biblioteca.vueltas;
    let es = |v: &Vuelta| matches!(v, Vuelta::Etiquetas(suyas) if suyas == previstas);
    match vueltas.iter().rposition(es) {
        Some(i) if antes.is_empty() => {
            vueltas.remove(i);
        }
        Some(i) => vueltas[i] = Vuelta::Etiquetas(antes),
        None if previstas.is_empty() && !antes.is_empty() => apilar(s, Vuelta::Etiquetas(antes)),
        None => {}
    }
}

/// Lo que dice un aviso, para saber después qué ofrecía deshacer.
fn que_dice(a: &crate::errores::Aviso) -> String {
    format!("{}\n{}", a.texto, a.detalle)
}

/// Un aviso ofrece «Deshacer»: se recuerda qué. Lo que se haga mientras se lee no cambia lo que promete.
pub(crate) fn ofrecer_deshacer(s: &mut State, a: &crate::errores::Aviso) {
    /// Caben de sobra el que se ve y los que esperan detrás.
    const SE_RECUERDAN: usize = 16;
    if a.lleva != Some(crate::errores::Lleva::Deshacer) {
        return;
    }
    let dice = que_dice(a);
    let ofrecidas = &mut s.biblioteca.ofrecidas;
    ofrecidas.retain(|(otro, _)| *otro != dice);
    if let Some(vuelta) = s.biblioteca.vueltas.last() {
        ofrecidas.push((dice, vuelta.clone()));
    }
    let sobran = ofrecidas.len().saturating_sub(SE_RECUERDAN);
    ofrecidas.drain(..sobran);
}

/// Dónde está, entre lo que se puede deshacer, lo que ofrece ese aviso. Nada si no se recuerda qué era; un `None` dentro, si
/// ya no se puede.
fn la_ofrecida(s: &State, a: &crate::errores::Aviso) -> Option<Option<usize>> {
    let dice = que_dice(a);
    let (_, suya) = s
        .biblioteca
        .ofrecidas
        .iter()
        .find(|(otro, _)| *otro == dice)?;
    let es = |v: &Vuelta| match (v, suya) {
        // De las que se tiraron juntas puede haber vuelto alguna.
        (Vuelta::Descargas { apuntes, .. }, Vuelta::Descargas { apuntes: eran, .. }) => {
            apuntes.iter().all(|a| eran.contains(a))
        }
        _ => v == suya,
    };
    Some(s.biblioteca.vueltas.iter().rposition(es))
}

/// Deshace lo que cuenta el aviso que se ve, aunque después se haya hecho otra cosa.
pub(crate) fn deshacer_lo_del_aviso(s: &mut State) {
    let suya = s.aviso.as_ref().and_then(|a| la_ofrecida(s, a));
    match suya {
        None => deshacer(s),
        Some(Some(i)) => {
            if !ocupada(s) {
                let vuelta = s.biblioteca.vueltas.remove(i);
                volver_atras(s, vuelta);
            }
        }
        Some(None) => {
            s.pasar_aviso();
            s.avisar(Tono::Bien, t!("No hay nada que deshacer"));
        }
    }
}

/// Devuelve las últimas descargas que se tiraron, aunque después se haya hecho otra cosa. Si aún van de camino, en cuanto lleguen.
pub(crate) fn deshacer_lo_tirado(s: &mut State) {
    if s.yendose.va_a_la_papelera() {
        s.biblioteca.deshacer_al_acabar = true;
        return;
    }
    let es = |v: &Vuelta| matches!(v, Vuelta::Descargas { .. });
    match s.biblioteca.vueltas.iter().rposition(es) {
        Some(_) if ocupada(s) => {}
        Some(i) => {
            let vuelta = s.biblioteca.vueltas.remove(i);
            volver_atras(s, vuelta);
        }
        None => deshacer(s),
    }
}

/// Algo ha acabado de ir a la Papelera, y mientras iba se pidió deshacerlo. `hay` es si ha llegado algo.
pub(super) fn deshacer_si_se_pidio(s: &mut State, hay: bool) {
    if s.yendose.va_a_la_papelera() {
        return;
    }
    if std::mem::take(&mut s.biblioteca.deshacer_al_acabar) && hay {
        deshacer(s);
    }
}

/// ¿Está en la Papelera lo que ofrece deshacer ese aviso?
pub(crate) fn esta_en_la_papelera(s: &State, a: &crate::errores::Aviso) -> bool {
    let vueltas = &s.biblioteca.vueltas;
    let suya = match la_ofrecida(s, a) {
        Some(cual) => cual.and_then(|i| vueltas.get(i)),
        None => vueltas.last(),
    };
    let apuntes = match suya {
        Some(Vuelta::Diario { apunte, .. }) => std::slice::from_ref(apunte),
        Some(Vuelta::Descargas { apuntes, .. }) => apuntes.as_slice(),
        _ => return false,
    };
    let en_ella = |p: &undaload_engines::manager::Papelera| apuntes.contains(&p.apunte);
    s.biblioteca.papelera.iter().any(en_ella)
}

/// Deshace lo último.
pub fn deshacer(s: &mut State) {
    let Some(vuelta) = s.biblioteca.vueltas.pop() else {
        s.avisar(Tono::Bien, t!("No hay nada que deshacer"));
        return;
    };
    volver_atras(s, vuelta);
}

/// Deshace eso en concreto, si sigue apuntado y no hay otra cosa a medias. Dice si se ha puesto a ello.
pub(crate) fn deshacer_esta(s: &mut State, cual: &Vuelta) -> bool {
    let sitio = s.biblioteca.vueltas.iter().rposition(|v| v == cual);
    let Some(sitio) = sitio.filter(|_| !ocupada(s)) else {
        return false;
    };
    let vuelta = s.biblioteca.vueltas.remove(sitio);
    volver_atras(s, vuelta);
    true
}

/// Qué desharía [`deshacer`]. Nada si no hay nada.
pub(crate) fn lo_ultimo(s: &State) -> Option<String> {
    s.biblioteca.vueltas.last().map(Vuelta::titulo)
}

/// ⌘Z fuera de la Biblioteca. Solo deshace lo que se acaba de hacer donde se está o lo que ofrece el aviso que
/// se ve: algo de hace una hora en otra sección cambiaría sin que nadie lo viera. Dice si había algo.
pub fn deshacer_aqui(s: &mut State) -> bool {
    use crate::errores::Lleva;
    // Lo último es lo que está yendo a la Papelera, que aún no se puede devolver: vuelve en cuanto llegue.
    if s.yendose.va_a_la_papelera() {
        s.biblioteca.deshacer_al_acabar = true;
        return true;
    }
    match s.aviso.as_ref().and_then(|a| a.lleva) {
        Some(Lleva::Deshacer) => {
            deshacer_lo_del_aviso(s);
            return true;
        }
        Some(Lleva::ReponerNovedades) => {
            s.cerrar_aviso();
            crate::novedades::reponer(s);
            return true;
        }
        Some(Lleva::ReponerCuenta(numero)) => {
            crate::quitadas::reponer(s, numero);
            s.cerrar_aviso();
            return true;
        }
        Some(Lleva::ReponerRegla) => {
            s.cerrar_aviso();
            crate::reglas::reponer(s);
            return true;
        }
        Some(Lleva::ReponerServidor) => {
            s.cerrar_aviso();
            crate::agente::mcp::reponer(s);
            return true;
        }
        Some(Lleva::VolverDelTema) => {
            crate::mis_temas::volver(s);
            s.cerrar_aviso();
            return true;
        }
        Some(Lleva::VolverDeLaExtension) => {
            s.cerrar_aviso();
            crate::mis_extensiones::volver(s);
            return true;
        }
        _ => {}
    }
    let suya = s.biblioteca.vueltas.last();
    let hay = suya.is_some_and(|v| v.de_fuera(s.pantalla));
    if hay {
        deshacer(s);
    }
    hay
}

/// «Deshacer lo último», del menú, y ⌘Z en la Biblioteca. Lo que se hizo allí no se deshace desde otra sección, donde
/// no se vería.
pub fn deshacer_lo_ultimo(s: &mut State) {
    // Viendo u oyendo algo, lo último es un salto.
    let viendo = crate::reproduccion::en_la_ventana(s);
    if viendo.is_some_and(crate::reproduccion::saltos::se_puede_volver) {
        crate::reproduccion::saltos::volver(s);
        return;
    }
    if deshacer_aqui(s) {
        return;
    }
    if s.pantalla == Pantalla::Biblioteca || s.biblioteca.vueltas.is_empty() {
        deshacer(s);
    } else {
        s.avisar(
            Tono::Bien,
            t!("Lo último que se puede deshacer está en la Biblioteca"),
        );
    }
}

/// Lo mismo, con unas cuantas de una vez.
pub fn devolver_estas(s: &mut State, apuntes: Vec<i64>) {
    let [_, _, ..] = apuntes[..] else {
        if let Some(una) = apuntes.first() {
            devolver(s, *una);
        }
        return;
    };
    for apunte in &apuntes {
        ya_no_se_deshace(s, *apunte);
    }
    let titulo = t!("Mover a la Papelera").to_owned();
    volver_atras(s, Vuelta::Descargas { apuntes, titulo });
}

/// Devuelve a su sitio algo de la Papelera, con lo que se tiró a la vez.
pub fn devolver(s: &mut State, apunte: i64) {
    let titulo = s
        .biblioteca
        .vueltas
        .iter()
        .find_map(|v| match v {
            Vuelta::Diario { apunte: a, titulo } if *a == apunte => Some(titulo.clone()),
            _ => None,
        })
        .unwrap_or_else(|| t!("Mover a la Papelera").to_owned());
    ya_no_se_deshace(s, apunte);
    volver_atras(s, Vuelta::Diario { apunte, titulo });
}

/// Lo que ya ha vuelto deja de estar entre lo que se puede deshacer.
fn ya_no_se_deshace(s: &mut State, apunte: i64) {
    s.biblioteca.vueltas.retain_mut(|v| match v {
        Vuelta::Diario { apunte: a, .. } => *a != apunte,
        // De unas cuantas que se tiraron juntas, vuelve una sola.
        Vuelta::Descargas { apuntes, .. } => {
            apuntes.retain(|a| *a != apunte);
            !apuntes.is_empty()
        }
        _ => true,
    });
}

fn volver_atras(s: &mut State, vuelta: Vuelta) {
    if ocupada(s) {
        apilar(s, vuelta);
        return;
    }
    s.pasar_aviso();
    s.yendose.vuelven();
    crate::tsunami::deshacer(s, vuelta.apuntes());
    match vuelta {
        Vuelta::Diario { .. } | Vuelta::Descargas { .. } => {
            s.biblioteca.en_marcha = Some((t!("Deshaciendo").to_owned(), None));
            let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
            let pulso = s.entorno.pulso.clone();
            let hilos = s.entorno.runtime.handle().clone();
            s.entorno.runtime.spawn_blocking(move || {
                // Lo que no pueda volver no deja sin volver a las demás.
                let (mut fin, mut cambian) = (Ok(()), Vec::new());
                let mut quedan = Vec::new();
                for apunte in vuelta.apuntes().iter().rev() {
                    match hilos.block_on(motores.deshacer(*apunte)) {
                        Ok(hecho) => cambian.extend(hecho.vueltas()),
                        Err(e) => {
                            fin = Err(undaload_engines::fallos::frase(e.as_ref()));
                            if sigue_hecho(&motores, *apunte) {
                                quedan.push(*apunte);
                            }
                        }
                    }
                }
                quedan.reverse();
                let queda = match (&vuelta, quedan.first()) {
                    (Vuelta::Diario { titulo, .. }, Some(apunte)) => Some(Vuelta::Diario {
                        apunte: *apunte,
                        titulo: titulo.clone(),
                    }),
                    (Vuelta::Descargas { titulo, .. }, Some(_)) => Some(Vuelta::Descargas {
                        apuntes: quedan,
                        titulo: titulo.clone(),
                    }),
                    _ => None,
                };
                pulso.notify_one();
                buzon.enviar(Evento::Biblioteca(Noticia::Acabado(Acabado::Vuelto {
                    vuelta,
                    cambian,
                    queda,
                    fin,
                })));
            });
        }
        Vuelta::DeLaLista { cuales, titulo } => reponer_en_la_lista(s, cuales, titulo),
        Vuelta::Favoritos { ids, puestos } => poner_favoritos(s, &ids, !puestos),
        Vuelta::Adultos(antes) => poner_adultos(s, antes),
        Vuelta::Vistos(antes) => crate::vistos::deshacer(s, antes),
        Vuelta::Coleccion { id, antes, .. } => match antes {
            Some(antes) => guardar_coleccion(s, antes),
            None => quitar_coleccion(s, id),
        },
        Vuelta::Etiquetas(antes) => {
            escribir_etiquetas(s, antes, false);
        }
        Vuelta::Obras(antes) => super::corregir::deshacer(s, antes),
        Vuelta::Recientes(antes) => {
            runtime::preferir(s, |p| {
                // Lo buscado después sigue delante.
                let nuevas = p.recientes.iter().filter(|r| !antes.contains(r));
                let mut juntas: Vec<String> = nuevas.cloned().collect();
                juntas.extend(antes);
                juntas.truncate(runtime::RECIENTES);
                p.recientes = juntas;
            });
            s.anuncios
                .push(t!("Búsquedas recientes repuestas").to_owned());
        }
        Vuelta::Seguida(d) => {
            s.anuncios.push(tf!("Vuelves a seguir a {}", d.nombre()));
            crate::personas::recoger(s, *d);
        }
        Vuelta::DeOtras => crate::de_otras::quitar(s),
    }
}

/// ¿Sigue en el diario como hecho? Si ha vuelto una parte, conserva su número con lo que falta.
fn sigue_hecho(motores: &EngineManager, apunte: i64) -> bool {
    let hechos = motores
        .store()
        .cambios_apuntados(undaload_engines::biblioteca::diario::Estado::Hecho);
    hechos.is_ok_and(|h| h.iter().any(|a| a.id == apunte))
}

/// Devuelve a Descargas lo que se quitó de la lista.
fn reponer_en_la_lista(
    s: &mut State,
    cuales: Vec<undaload_engines::manager::Repuesta>,
    titulo: String,
) {
    s.biblioteca.en_marcha = Some((t!("Deshaciendo").to_owned(), None));
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    let pulso = s.entorno.pulso.clone();
    s.entorno.runtime.spawn(async move {
        // La que no pueda volver no deja sin volver a las demás.
        let (mut fin, mut quedan) = (Ok(()), Vec::new());
        for una in &cuales {
            if let Err(e) = motores.reponer(una.clone()).await {
                fin = Err(undaload_engines::fallos::en_frase(e));
                quedan.push(una.clone());
            }
        }
        let queda = (!quedan.is_empty()).then(|| Vuelta::DeLaLista {
            cuales: quedan,
            titulo: titulo.clone(),
        });
        pulso.notify_one();
        buzon.enviar(Evento::Biblioteca(Noticia::Acabado(Acabado::Vuelto {
            vuelta: Vuelta::DeLaLista { cuales, titulo },
            cambian: Vec::new(),
            queda,
            fin,
        })));
    });
}

// Favoritos y colecciones: no tocan el disco, así que se ven en el acto.

/// Dice que unos cuantos son para adultos, o que no. Manda sobre lo que se deduzca de su nombre, también en
/// «Continuar viendo».
pub fn es_para_adultos(s: &mut State, ids: &[i64], lo_es: bool) {
    let cambian: Vec<&Ficha> = ids
        .iter()
        .filter_map(|id| s.biblioteca.ficha(*id))
        .filter(|f| f.adulta != lo_es)
        .collect();
    if cambian.is_empty() {
        return;
    }
    let cuantos = cambian.len();
    let antes: Vec<(i64, Option<bool>)> = cambian.iter().map(|f| (f.e.id, f.e.adulto)).collect();
    let nuevos = antes.iter().map(|(id, _)| (*id, Some(lo_es))).collect();
    poner_adultos(s, nuevos);
    crate::recuerdos::poner_al_dia_ya(s);
    apilar(s, Vuelta::Adultos(antes));
    let junto = crate::adultos::con_lo_demas(s);
    let dicho = match (lo_es, cuantos) {
        (true, 1) if junto => t!("Marcado para adultos").to_owned(),
        (true, n) if junto => tf!("{n} archivos marcados para adultos"),
        (false, 1) if junto => t!("Ya no está marcado para adultos").to_owned(),
        (false, n) if junto => tf!("{n} archivos ya no están marcados para adultos"),
        (true, 1) => t!("Ahora está en Adultos").to_owned(),
        (true, n) => tf!("{n} archivos están ahora en Adultos"),
        (false, 1) => t!("Ya se ve con lo demás").to_owned(),
        (false, n) => tf!("{n} archivos ya se ven con lo demás"),
    };
    s.avisar_con_vuelta(dicho, String::new());
}

/// Guarda en el índice lo que ya se ve cambiado, y lo vuelve a leer: de ello puede depender algo más.
fn guardar<E: std::fmt::Display>(
    s: &mut State,
    hacer: impl FnOnce(&Store) -> Result<(), E> + Send + 'static,
) {
    let guardar = move |motores: &EngineManager| {
        if let Err(e) = hacer(motores.store()) {
            undaload_sistema::diario::anotar("biblioteca", e);
        }
    };
    cambios::escribir(s, guardar, Obrero::releer);
}

fn poner_adultos(s: &mut State, cuales: Vec<(i64, Option<bool>)>) {
    for lo_es in [None, Some(false), Some(true)] {
        let suyos: Vec<i64> = cuales
            .iter()
            .filter(|(_, a)| *a == lo_es)
            .map(|(id, _)| *id)
            .collect();
        if !suyos.is_empty() {
            s.biblioteca.retocar(&suyos, |e| {
                e.adulto = lo_es;
                e.adulto_deducido = false;
            });
        }
    }
    crate::continuar::ensuciar(s);
    let suyos = cuales.iter().filter(|(_, lo_es)| *lo_es == Some(true));
    let suyos = suyos.filter_map(|(id, _)| Some(s.biblioteca.ficha(*id)?.e.ruta.clone()));
    let suyos: Vec<_> = suyos.collect();
    crate::mios::callar(s, &suyos);
    guardar(s, move |store| store.guardar_adultos(&cuales));
}

/// Marca o desmarca favoritos.
pub fn favorito(s: &mut State, ids: &[i64], puesto: bool) {
    // Solo los que cambian: deshacer no puede desmarcar uno que ya lo estaba.
    let cambian: Vec<i64> = ids
        .iter()
        .copied()
        .filter(|id| {
            s.biblioteca
                .ficha(*id)
                .is_some_and(|f| f.e.favorito != puesto)
        })
        .collect();
    if cambian.is_empty() {
        return;
    }
    poner_favoritos(s, &cambian, puesto);
    apilar(
        s,
        Vuelta::Favoritos {
            ids: cambian,
            puestos: puesto,
        },
    );
}

/// Lo mismo sin que cuente como algo que deshacer: eso lo lleva quien lo pide.
pub(crate) fn poner_favoritos(s: &mut State, ids: &[i64], puesto: bool) {
    s.biblioteca.retocar(ids, |e| e.favorito = puesto);
    super::poner_al_dia(s);
    let ids = ids.to_vec();
    guardar(s, move |store| store.poner_favoritos(&ids, puesto, ahora()));
}

pub(crate) fn guardar_coleccion(s: &mut State, c: Coleccion) {
    poner_coleccion(s, c.clone());
    guardar(s, move |store| store.guardar_coleccion(&c));
}

fn poner_coleccion(s: &mut State, c: Coleccion) {
    let b = &mut s.biblioteca;
    match b.colecciones.iter_mut().find(|x| x.id == c.id) {
        Some(suya) => *suya = c,
        None => b.colecciones.push(c),
    }
    b.sucia = true;
    super::poner_al_dia(s);
}

fn quitar_coleccion(s: &mut State, id: i64) {
    s.biblioteca.colecciones.retain(|c| c.id != id);
    if s.biblioteca.sitio == Sitio::Coleccion(id) {
        super::ir(s, Sitio::Todo);
    }
    guardar(s, move |store| store.borrar_coleccion(id));
}

fn coleccion(s: &State, id: i64) -> Option<Coleccion> {
    s.biblioteca
        .colecciones
        .iter()
        .find(|c| c.id == id)
        .cloned()
}

/// Añade unos cuantos a una colección.
pub fn a_la_coleccion(s: &mut State, id: i64, ids: &[i64]) {
    let Some(antes) = coleccion(s, id) else {
        return;
    };
    let mut c = antes.clone();
    for id in ids {
        if !c.elementos.contains(id) {
            c.elementos.push(*id);
        }
    }
    let nuevos = c.elementos.len() - antes.elementos.len();
    if nuevos == 0 {
        s.avisar(Tono::Bien, tf!("Ya estaba en «{}»", c.nombre));
        return;
    }
    let dicho = tf!("Añadido a «{}»", c.nombre);
    let titulo = tf!("Añadir a «{}»", c.nombre);
    guardar_coleccion(s, c);
    apilar(
        s,
        Vuelta::Coleccion {
            id,
            antes: Some(antes),
            titulo,
        },
    );
    s.avisar_con_vuelta(dicho, String::new());
}

/// Pone los de una colección en ese orden.
pub(super) fn reordenar_coleccion(s: &mut State, id: i64, elementos: Vec<i64>) {
    let Some(antes) = coleccion(s, id) else {
        return;
    };
    let titulo = tf!("Poner en orden «{}»", antes.nombre);
    let dicho = tf!("«{}», en orden", antes.nombre);
    guardar_coleccion(
        s,
        Coleccion {
            elementos,
            ..antes.clone()
        },
    );
    apilar(
        s,
        Vuelta::Coleccion {
            id,
            antes: Some(antes),
            titulo,
        },
    );
    s.avisar_con_vuelta(dicho, String::new());
}

/// Saca unos cuantos de la colección que se está mirando. Los archivos no se tocan.
pub fn sacar_de_la_coleccion(s: &mut State, ids: &[i64]) {
    let Sitio::Coleccion(id) = s.biblioteca.sitio else {
        return;
    };
    let Some(antes) = coleccion(s, id) else {
        return;
    };
    let mut c = antes.clone();
    c.elementos.retain(|e| !ids.contains(e));
    let titulo = tf!("Sacar de «{}»", c.nombre);
    let dicho = tf!("Ya no está en «{}»", c.nombre);
    guardar_coleccion(s, c);
    apilar(
        s,
        Vuelta::Coleccion {
            id,
            antes: Some(antes),
            titulo,
        },
    );
    s.avisar_con_vuelta(dicho, String::new());
}

/// Crea una colección con unos cuantos, que pueden ser ninguno.
pub fn crear_coleccion(s: &mut State, nombre: &str, ids: Vec<i64>) {
    crear_con(s, nombre, ids, None);
}

/// Guarda la búsqueda de ahora como una colección que se hace sola.
pub fn guardar_busqueda(s: &mut State) {
    let texto = s.biblioteca.buscar.text.trim().to_owned();
    if texto.is_empty() {
        return;
    }
    let nombre = formato::mayuscula(&texto.replace('"', ""));
    if let Some(id) = crear_con(s, &nombre, Vec::new(), Some(texto)) {
        super::ir(s, Sitio::Coleccion(id));
    }
}

/// Hace una vacía sin decirlo: lo cuenta quien la pide.
pub(crate) fn coleccion_callada(s: &mut State, nombre: &str) -> i64 {
    nueva_coleccion(s, nombre, Vec::new(), None)
}

/// La pone y la guarda por detrás. Su número hace falta ya, y se sabe sin preguntarle a la base: están todas aquí.
fn nueva_coleccion(s: &mut State, nombre: &str, ids: Vec<i64>, regla: Option<String>) -> i64 {
    let mayor = s.biblioteca.colecciones.iter().map(|c| c.id).max();
    let c = Coleccion {
        id: undaload_engines::store::numero_tras(mayor.unwrap_or(0)),
        nombre: nombre.to_owned(),
        elementos: ids,
        regla,
    };
    let id = c.id;
    poner_coleccion(s, c.clone());
    let buzon = s.entorno.buzon();
    let guardar = move |motores: &EngineManager| {
        if let Err(e) = motores.store().guardar_coleccion(&c) {
            // Al volver a leer la base, la que no se ha podido guardar deja de verse.
            let motivo = undaload_engines::fallos::frase(e.as_ref());
            buzon.enviar(Evento::NoSePudo(
                Sujeto::llamado(&c.nombre),
                tf!("No se ha podido crear: {motivo}"),
            ));
        }
    };
    cambios::escribir(s, guardar, Obrero::releer);
    id
}

fn crear_con(s: &mut State, nombre: &str, ids: Vec<i64>, regla: Option<String>) -> Option<i64> {
    let nombre = nombre.trim();
    if nombre.is_empty() {
        return None;
    }
    let id = nueva_coleccion(s, nombre, ids, regla);
    let dicho = tf!("Colección «{nombre}» creada");
    apilar(
        s,
        Vuelta::Coleccion {
            id,
            antes: None,
            titulo: tf!("Crear la colección «{nombre}»"),
        },
    );
    s.avisar_con_vuelta(dicho, String::new());
    Some(id)
}

/// Lo escrito en el cuadro del nombre de una colección.
pub fn nombrar_coleccion(s: &mut State) {
    let Some(Dialogo::Biblioteca(Cuadro::NombreDeColeccion { id, texto })) = s.dialogo.take()
    else {
        return;
    };
    let nombre = texto.text.trim().to_owned();
    match id {
        None => crear_coleccion(s, &nombre, Vec::new()),
        Some(id) => {
            let Some(antes) = coleccion(s, id).filter(|c| !nombre.is_empty() && c.nombre != nombre)
            else {
                return;
            };
            let titulo = tf!("Cambiar el nombre de «{}»", antes.nombre);
            guardar_coleccion(
                s,
                Coleccion {
                    nombre,
                    ..antes.clone()
                },
            );
            apilar(
                s,
                Vuelta::Coleccion {
                    id,
                    antes: Some(antes),
                    titulo,
                },
            );
        }
    }
}

/// Borra una colección. Se puede deshacer, y los archivos siguen donde estaban.
pub fn borrar_coleccion(s: &mut State, id: i64) {
    let Some(antes) = coleccion(s, id) else {
        return;
    };
    quitar_coleccion(s, id);
    let dicho = tf!("Colección «{}» borrada", antes.nombre);
    let titulo = tf!("Borrar la colección «{}»", antes.nombre);
    apilar(
        s,
        Vuelta::Coleccion {
            id,
            antes: Some(antes),
            titulo,
        },
    );
    s.avisar_con_vuelta(dicho, t!("Sus archivos siguen en la Biblioteca").to_owned());
}

/// Pone una colección delante o detrás de donde estaba.
pub fn mover_coleccion(s: &mut State, id: i64, pasos: isize) {
    let lista = &mut s.biblioteca.colecciones;
    let Some(i) = lista.iter().position(|c| c.id == id) else {
        return;
    };
    let j = i.saturating_add_signed(pasos).min(lista.len() - 1);
    let suya = lista.remove(i);
    lista.insert(j, suya);
    let ids: Vec<i64> = lista.iter().map(|c| c.id).collect();
    guardar(s, move |store| store.ordenar_colecciones(&ids));
}

/// Pone a unos cuantos las etiquetas elegidas en su cuadro.
pub fn etiquetar(s: &mut State) {
    let Some(Dialogo::Biblioteca(Cuadro::Etiquetas {
        ids,
        mut puestas,
        nueva,
    })) = s.dialogo.take()
    else {
        return;
    };
    let nueva = nueva.text.trim().to_owned();
    if !nueva.is_empty() {
        puestas.insert(nueva);
    }
    let comunes = ids
        .iter()
        .filter_map(|id| s.biblioteca.ficha(*id))
        .map(|f| f.e.etiquetas.iter().cloned().collect::<BTreeSet<_>>())
        .reduce(|a, b| &a & &b)
        .unwrap_or_default();
    // Las que tenía cada uno y no eran de todos, se quedan.
    let cuales = ids
        .iter()
        .filter_map(|id| s.biblioteca.ficha(*id))
        .map(|f| {
            let mut suyas: Vec<String> =
                f.e.etiquetas
                    .iter()
                    .filter(|e| !comunes.contains(*e) || puestas.contains(*e))
                    .cloned()
                    .collect();
            for p in &puestas {
                if !suyas.contains(p) {
                    suyas.push(p.clone());
                }
            }
            (f.e.id, f.e.ruta.clone(), suyas)
        })
        .collect();
    escribir_etiquetas(s, cuales, true);
}

/// Añade una etiqueta a unos cuantos. Las que tengan se quedan.
pub(crate) fn poner_etiqueta(s: &mut State, ids: &[i64], etiqueta: &str) {
    let etiqueta = etiqueta.trim();
    let suyas = ids.iter().filter_map(|id| s.biblioteca.ficha(*id));
    let cuales = suyas
        .map(|f| {
            let mut todas = f.e.etiquetas.clone();
            if !todas.iter().any(|e| e == etiqueta) {
                todas.push(etiqueta.to_owned());
            }
            (f.e.id, f.e.ruta.clone(), todas)
        })
        .collect();
    escribir_etiquetas(s, cuales, true);
}

fn escribir_etiquetas(s: &mut State, cuales: Vec<(i64, PathBuf, Vec<String>)>, apilarlo: bool) {
    let buzon = s.entorno.buzon();
    let nuevas: std::collections::HashMap<i64, &Vec<String>> =
        cuales.iter().map(|(id, _, suyas)| (*id, suyas)).collect();
    let ids: Vec<i64> = nuevas.keys().copied().collect();
    // Se apunta ya, y no al acabar de escribirlas: si entretanto se tira algo, eso es lo último, y es lo que se deshace.
    let tenian = cuales.iter().filter_map(|(id, ruta, suyas)| {
        let tenia = &s.biblioteca.ficha(*id)?.e.etiquetas;
        (tenia != suyas).then(|| (*id, ruta.clone(), tenia.clone()))
    });
    let previstas: Vec<(i64, PathBuf, Vec<String>)> = if apilarlo {
        tenian.collect()
    } else {
        Vec::new()
    };
    if !previstas.is_empty() {
        apilar(s, Vuelta::Etiquetas(previstas.clone()));
    }
    s.biblioteca.retocar(&ids, |e| {
        if let Some(suyas) = nuevas.get(&e.id) {
            e.etiquetas.clone_from(suyas);
        }
    });
    super::poner_al_dia(s);
    // En fila: ponerlas y deshacerlo enseguida, cada cosa por su lado, dejaría las que acabaran más tarde.
    let escribir = move |motores: &EngineManager| {
        let (mut antes, mut fallo) = (Vec::new(), None);
        let carpetas: BTreeSet<PathBuf> = cuales
            .iter()
            .filter_map(|(_, ruta, _)| ruta.parent().map(Path::to_owned))
            .collect();
        for (id, ruta, suyas) in cuales {
            let tenia = etiquetas::leer(&ruta);
            if tenia == suyas {
                continue;
            }
            match etiquetas::poner(&ruta, &suyas) {
                Ok(()) if apilarlo => antes.push((id, ruta, tenia)),
                Ok(()) => {}
                Err(e) => fallo = Some(undaload_engines::fallos::frase(e.as_ref())),
            }
        }
        // El índice las toma del archivo: sin mirarlo ya, seguiría diciendo las de antes hasta que avisara macOS.
        for carpeta in carpetas {
            if let Err(e) = motores.mirar_en(&carpeta, Hondo::Aqui) {
                undaload_sistema::diario::anotar("biblioteca", e);
            }
        }
        buzon.enviar(Evento::Biblioteca(Noticia::Acabado(Acabado::Etiquetado {
            previstas,
            antes,
            fallo,
        })));
    };
    cambios::escribir(s, escribir, |_| {});
}

/// Las etiquetas que ya usa la persona en su Biblioteca, por orden.
pub fn etiquetas_en_uso(s: &State) -> Vec<String> {
    let todas: BTreeSet<&String> = s
        .biblioteca
        .fichas
        .iter()
        .filter(|f| crate::candado::se_ensena(s, || f.adulta))
        .flat_map(|f| &f.e.etiquetas)
        .collect();
    todas.into_iter().cloned().collect()
}

// La Papelera.

/// La vuelve a mirar porque lo ha pedido la persona.
pub fn releer_papelera(s: &mut State) {
    s.avisar(Tono::Bien, t!("Leyendo otra vez la Papelera"));
    mirar_papelera(s);
}

/// Mira qué queda en la Papelera de lo que ha tirado la app.
pub fn mirar_papelera(s: &mut State) {
    s.biblioteca.papelera_vez += 1;
    let vez = s.biblioteca.papelera_vez;
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.runtime.spawn_blocking(move || {
        let (hay, idas) = match motores.papelera_y_las_idas() {
            Ok(leido) => leido,
            Err(e) => {
                let motivo = undaload_engines::fallos::causa(&e);
                buzon.enviar(Evento::Biblioteca(Noticia::Papelera(vez, Err(motivo))));
                return;
            }
        };
        // Un clon tirado no libera lo que mide: se le pregunta al disco.
        let mut ocupan: HashMap<i64, Vec<Bloque>> = HashMap::new();
        for p in &hay {
            ocupan
                .entry(p.apunte)
                .or_default()
                .extend(duplicados::medir(&p.a));
        }
        buzon.enviar(Evento::Biblioteca(Noticia::Papelera(
            vez,
            Ok((hay, ocupan)),
        )));
        // Detrás de lo que queda: de eso depende que haga falta un aviso.
        if idas > 0 {
            buzon.enviar(Evento::Biblioteca(Noticia::YaNoEstan(idas)));
        }
    });
}

/// Algo de lo que se tiró ya no está, y no lo ha sacado la app. Se dice una vez, sin nombrarlo: puede ser de adultos.
pub(super) fn ya_no_estan(s: &mut State, cuantas: usize) {
    let cuando = ahora();
    let antes = s.biblioteca.papelera_idas.map_or(0, |(n, _)| n);
    s.biblioteca.papelera_idas = Some((antes + cuantas, cuando));
    // Con la Papelera delante y vacía ya se lee en ella.
    let delante = s.pantalla == Pantalla::Biblioteca && s.biblioteca.sitio == Sitio::Papelera;
    if delante && s.biblioteca.papelera.is_empty() {
        return;
    }
    let dicho = match cuantas {
        1 => t!("1 archivo que tiraste ya no está en la Papelera").to_owned(),
        n => tf!(
            "{} archivos que tiraste ya no están en la Papelera",
            formato::cantidad(n as u64)
        ),
    };
    s.poner_aviso(crate::errores::Aviso {
        texto: dicho,
        detalle: tf!(
            "No los ha sacado Undaload: la Papelera se ha vaciado desde el Mac. Visto {}",
            formato::fecha_y_hora(cuando)
        ),
        tono: Tono::Ojo,
        hasta: None,
        lleva: None,
    });
}

/// Lo que se dice de las que estaban a medias y su motor ha borrado al quitarlas. Nada si no hay ninguna de esas.
fn las_borradas(s: &mut State, ids: &[String]) -> Option<String> {
    let suyas: Vec<String> = s
        .biblioteca
        .se_borran
        .extract_if(.., |(id, _)| ids.contains(id))
        .map(|(_, nombre)| nombre)
        .collect();
    match suyas.as_slice() {
        [] => None,
        [una] => Some(formato::mayuscula(&tf!(
            "{una} se ha borrado: estaba a medias en eD2k"
        ))),
        varias => Some(tf!(
            "{} se han borrado: estaban a medias en eD2k",
            formato::cantidad(varias.len() as u64)
        )),
    }
}

/// Con qué nombre se apunta que una descarga va a la Papelera. Lo de adultos, sin su título.
pub(crate) fn titulo_de_tirar(s: &State, id: &str) -> String {
    let suya = s.fila_por_id(id);
    suya.map_or_else(
        || (*TIRAR_UNA).to_owned(),
        |f| titulo_de_tirar_la(&f, crate::continuar::consta_adulta(s, id)),
    )
}

/// Lo mismo, con su fila ya a mano y sin mirar nada más. `consta` es si se sabe que es para adultos; si no, lo dice su
/// nombre.
pub(crate) fn titulo_de_tirar_la(f: &Fila, consta: Option<bool>) -> String {
    let nombre = Path::new(&f.nombre);
    if consta.unwrap_or_else(|| crate::continuar::identificar(nombre).es_adulta()) {
        t!("Mover algo de Adultos a la Papelera").to_owned()
    } else {
        tf!("Mover «{}» a la Papelera", f.titulo())
    }
}

textos! { /// Cómo se apunta una de la que no se sabe el nombre.
pub(crate) const TIRAR_UNA: &str = t!("Mover una descarga a la Papelera"); }

/// Apunta en el diario lo que ya se ha llevado a la Papelera sin pasar por ningún motor. Si no se puede, se
/// dice: está en la del Mac, y desde aquí no se podrá devolver.
pub(crate) fn apuntar_tirados(
    motores: &EngineManager,
    buzon: &crate::runtime::Buzon,
    titulo: &str,
    tirados: Vec<undaload_engines::salud::Tirado>,
) {
    if tirados.is_empty() {
        return;
    }
    if let Err(e) = motores.apuntar_tirados(titulo, tirados) {
        buzon.enviar(Evento::NoSePudo(
            Sujeto::llamado(titulo),
            undaload_engines::fallos::en_frase(e),
        ));
    }
    buzon.enviar(Evento::Biblioteca(Noticia::Tirado));
}

/// Unas cuantas descargas están en la Papelera: se dice, y se puede deshacer de una vez.
pub(super) fn tiradas(s: &mut State, ids: Vec<String>, apuntes: Vec<i64>, una: Option<String>) {
    let idas = ids.len();
    if !apuntes.is_empty() {
        let discreta = |id: &&String| !crate::avisos_del_mac::discreto(s, id, "").is_empty();
        let se_cuentan = ids.iter().filter(|id| !discreta(id)).count();
        undine::apuntar(s, Hecha::Borrado, se_cuentan, None);
    }
    let queda = s.yendose.recoger(&ids);
    let borradas = las_borradas(s, &ids);
    let compartidos = match std::mem::take(&mut s.biblioteca.se_quedan) {
        0 => None,
        1 => Some(t!("1 archivo se queda en su sitio: lo usa otra descarga").to_owned()),
        n => Some(tf!(
            "{} archivos se quedan en su sitio: los usa otra descarga",
            formato::cantidad(n as u64)
        )),
    };
    crate::tsunami::quitadas(s, ids, &apuntes);
    if !queda.no.is_empty() {
        let hay = !apuntes.is_empty();
        if hay {
            let cuantas = formato::cantidad(apuntes.len() as u64);
            let titulo = tf!("Mover {cuantas} descargas a la Papelera");
            apilar(s, Vuelta::Descargas { apuntes, titulo });
        }
        crate::yendose::contar_las_que_no(s, &queda, hay);
        return;
    }
    let tiradas = apuntes.len();
    // Sin nada en la Papelera, no se nombra: haría buscarlo allí.
    let otros: Vec<String> = borradas.into_iter().chain(compartidos).collect();
    if tiradas == 0 && !otros.is_empty() {
        return s.avisar(Tono::Bien, otros.join("\n"));
    }
    let cuantas = match (tiradas, una) {
        // Decir que está en la Papelera haría buscarlo allí.
        (0, Some(una)) => return s.avisar(Tono::Mal(Sujeto::llamado(una)), *runtime::SIN_ARCHIVO),
        (0, None) if idas > 1 => {
            let idas = formato::cantidad(idas as u64);
            return s.avisar(Tono::Bien, tf!("{idas} descargas fuera de la lista"));
        }
        (0, None) => return,
        (_, Some(una)) => una,
        (1, None) => t!("1 descarga").to_owned(),
        (n, None) => tf!("{} descargas", formato::cantidad(n as u64)),
    };
    apilar(
        s,
        Vuelta::Descargas {
            apuntes,
            titulo: tf!("Mover {cuantas} a la Papelera"),
        },
    );
    let dicho = tf!("{} en la Papelera", formato::mayuscula(&cuantas));
    // Lo borrado, delante: «Deshacer» no lo trae.
    let ocupan = crate::yendose::lo_que_ocupa(tiradas, queda.bytes);
    let detalle: Vec<String> = otros.into_iter().chain([ocupan]).collect();
    s.avisar_con_vuelta(dicho, detalle.join("\n").trim_end().to_owned());
}

/// Unas descargas que se han quitado de la lista sin tocar sus archivos.
#[derive(Clone, Debug)]
pub struct FueraDeLaLista {
    /// Cuántas se han quitado.
    pub cuantas: usize,
    /// Si es una sola cosa, cómo se dice.
    pub nombre: Option<String>,
    /// Las que pueden volver como estaban.
    pub vuelven: Vec<undaload_engines::manager::Repuesta>,
}

/// Dice que ya no están en la lista, y ofrece que vuelvan.
pub(super) fn fuera_de_la_lista(s: &mut State, fuera: FueraDeLaLista) {
    let FueraDeLaLista {
        mut cuantas,
        mut nombre,
        mut vuelven,
    } = fuera;
    // «Quitar todas» las quita de una en una: mientras se ofrezca deshacerlo, es todo lo mismo.
    let se_ofrece = |a: &crate::errores::Aviso| a.lleva == Some(crate::errores::Lleva::Deshacer);
    if s.aviso.as_ref().is_some_and(se_ofrece)
        && matches!(s.biblioteca.vueltas.last(), Some(Vuelta::DeLaLista { .. }))
        && let Some(Vuelta::DeLaLista { cuales, .. }) = s.biblioteca.vueltas.pop()
    {
        cuantas += cuales.len();
        nombre = None;
        vuelven = cuales.into_iter().chain(vuelven).collect();
    }
    let que = nombre.unwrap_or_else(|| match cuantas {
        1 => t!("1 descarga").to_owned(),
        n => tf!("{} descargas", formato::cantidad(n as u64)),
    });
    // Lo que otro motor llevaba a medias se borra al quitarlo, y lo que se compartía desde su sitio se vuelve a elegir.
    let detalle = match vuelven.len() {
        n if n >= cuantas => String::new(),
        1 => t!("De esas solo puede volver una").to_owned(),
        n => tf!("De esas pueden volver {n}"),
    };
    apilar(
        s,
        Vuelta::DeLaLista {
            cuales: vuelven,
            titulo: tf!("Quitar {que} de la lista"),
        },
    );
    let dicho = tf!("{} fuera de la lista", formato::mayuscula(&que));
    s.avisar_con_vuelta(dicho, detalle);
}

/// Pregunta antes de borrar para siempre.
pub fn preguntar_vaciar(s: &mut State, apuntes: Vec<i64>) {
    let bytes = s.biblioteca.recupera_la_papelera(&apuntes);
    cuadro(s, Cuadro::Vaciar { apuntes, bytes });
}

/// Se ha dicho que sí.
pub fn vaciar(s: &mut State) {
    if let Some(Dialogo::Biblioteca(Cuadro::Vaciar { apuntes, .. })) = s.dialogo.take() {
        vaciar_estos(s, apuntes);
    }
}

/// Borra para siempre eso de la Papelera. Ya se ha dicho que sí con su tamaño delante.
pub(crate) fn vaciar_estos(s: &mut State, apuntes: Vec<i64>) {
    s.biblioteca
        .vueltas
        .retain(|v| !matches!(v, Vuelta::Diario { apunte, .. } if apuntes.contains(apunte)));
    s.biblioteca.en_marcha = Some((t!("Vaciando").to_owned(), None));
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.runtime.spawn_blocking(move || {
        let fin = motores
            .vaciar_papelera(&apuntes)
            .map_err(|e| undaload_engines::fallos::frase(e.as_ref()));
        buzon.enviar(Evento::Biblioteca(Noticia::Acabado(Acabado::Vaciada(fin))));
    });
}

pub fn cuadro(s: &mut State, cuadro: Cuadro) {
    s.abrir(Dialogo::Biblioteca(cuadro));
}
