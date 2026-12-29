//! Qué lleva el menú de cada cosa y quién lo hace. El botón derecho, «…», la tecla de menú, VoiceOver y la paleta
//! preguntan aquí, así que ofrecen lo mismo.

mod archivos;
mod buscar;
mod gente;
mod sitios;
mod verse;

use rune::{PointerPress, PopupAnchor, Tx};
use undaload_sources::SourceKind;

use super::tabla::{Ambito, repartir};
use super::{Cabecera, Dibujo, Hoja, Linea, abrir_hoja};
use crate::biblioteca::Sitio;
use crate::biblioteca::lectura::Clase;
use crate::carpetas::Abierta;
use crate::errores::Aviso;
use crate::state::{Pantalla, Resultado, State};
use crate::vista::musica::DeMusica;

/// Aquello sobre lo que se abre un menú.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Sobre {
    /// Una descarga de la lista.
    Descarga(String),
    /// Un archivo de los que trae la descarga abierta, por su número.
    DeDentro(usize),
    /// Las descargas elegidas.
    Elegidas,
    /// Los resultados marcados.
    Marcados,
    /// Cosas de la Biblioteca.
    Suyos(Vec<i64>),
    /// Un apartado de la Biblioteca en el lateral.
    Clase(Clase),
    /// Otro sitio de la Biblioteca, con su nombre: una colección, los favoritos, la Papelera.
    Sitio(Sitio, String),
    /// Cómo está ordenada la Biblioteca.
    OrdenDeBiblioteca,
    /// Y cómo lo está la lista de Descargas.
    OrdenDeDescargas,
    /// La Papelera de la Biblioteca, entera.
    Papelera,
    /// Algo tirado que sigue en ella, por su apunte.
    Tirado(i64),
    /// Lo comprado en itch.io, entero.
    Compras,
    /// Algo encontrado, y la obra a la que encabeza.
    Resultado(Box<Resultado>, Option<String>),
    /// Un modelo de IA de los que se exploran.
    Modelo(String),
    /// La página web de una ficha.
    Pagina(String),
    /// Una obra de «Continuar viendo».
    Continuar(String),
    /// Una búsqueda reciente.
    Reciente(String),
    /// Alguien, un canal, una lista, una búsqueda o un juego que se sigue.
    Seguido(String),
    /// Una serie que se sigue.
    Serie(String),
    /// Una carpeta que se comparte, propia o de otra persona.
    Carpeta(Abierta),
    /// Una invitación de una carpeta.
    Invitacion(i64, i64),
    /// Un aparato de casa.
    Aparato(String),
    /// Una carpeta igual en otro Mac de la persona.
    Igual(String),
    Conversacion(String),
    /// Uno de los mensajes de la conversación.
    Mensaje(usize),
    Fuente(SourceKind),
    /// Un canal RSS de la persona.
    Canal(String),
    /// Un buscador de la persona.
    Buscador(String),
    /// Un tema suyo.
    MiTema(String),
    /// Una extensión suya.
    MiExtension(String),
    /// Lo que se ve en el reproductor.
    Cine,
    /// Lo que se ve en un visor.
    Visor,
    Musica(DeMusica),
    /// Una canción de la cola.
    Tema(u64),
    /// Un vídeo de los que van detrás.
    PorVer(u64),
    LoQueSuena,
    /// La marca de arriba: lo de la app entera.
    Marca,
    /// El disco, al pie del lateral.
    Disco,
    /// La conexión y lo que la cambia, al pie del lateral.
    Conexion,
    /// El aviso que se ve, con lo que decía al pulsarlo.
    Aviso(Box<Aviso>),
    /// Una pantalla: su fila del lateral y lo que queda vacío en ella.
    Fondo(Pantalla),
}

impl Sobre {
    /// Lo que queda vacío en lo que se ve. La Papelera y las compras están en la Biblioteca, pero lo de ella no se
    /// toca desde ahí.
    pub(crate) fn del_fondo(s: &State) -> Self {
        match s.biblioteca.sitio {
            Sitio::Papelera if s.pantalla == Pantalla::Biblioteca => Self::Papelera,
            Sitio::Compras if s.pantalla == Pantalla::Biblioteca => Self::Compras,
            _ => Self::Fondo(s.pantalla),
        }
    }
}

/// Lo que tiene un menú antes de colocarlo.
struct Lleva {
    cabecera: Option<Cabecera>,
    ambito: Ambito,
    lineas: Vec<Linea>,
}

impl Lleva {
    /// Lo que era ya no está: no se abre nada.
    fn nada() -> Self {
        Self {
            cabecera: None,
            ambito: Ambito::Otro,
            lineas: Vec::new(),
        }
    }
}

/// Lo de casi todas: su nombre, qué es y su dibujo encima de las líneas.
fn llevar(titulo: String, que_es: String, icono: &'static rune::Icon, lineas: Vec<Linea>) -> Lleva {
    Lleva {
        cabecera: Some(Cabecera {
            titulo,
            que_es,
            dibujo: Dibujo::Icono(icono),
        }),
        ambito: Ambito::Otro,
        lineas,
    }
}

fn lleva(s: &State, sobre: &Sobre) -> Lleva {
    match sobre {
        Sobre::Descarga(id) => archivos::de_descarga(s, id),
        Sobre::DeDentro(indice) => archivos::de_dentro(s, *indice),
        Sobre::Elegidas => archivos::de_elegidas(s),
        Sobre::Marcados => buscar::de_marcados(s),
        Sobre::Suyos(ids) => archivos::de_suyos(s, ids),
        Sobre::Clase(c) => sitios::de_clase(s, *c),
        Sobre::Sitio(sitio, titulo) => sitios::de_sitio(s, sitio, titulo),
        // Es una lista de la que se elige, no unas órdenes: no se reparte.
        Sobre::OrdenDeBiblioteca | Sobre::OrdenDeDescargas => Lleva::nada(),
        Sobre::Papelera => sitios::de_papelera(s),
        Sobre::Tirado(apunte) => sitios::de_tirado(s, *apunte),
        Sobre::Compras => sitios::de_compras(s),
        Sobre::Resultado(r, obra) => buscar::de_resultado(s, r, obra.as_deref()),
        Sobre::Modelo(clave) => buscar::de_modelo(s, clave),
        Sobre::Pagina(url) => buscar::de_pagina(url),
        Sobre::Continuar(obra) => buscar::de_continuar(s, obra),
        Sobre::Reciente(texto) => buscar::de_reciente(texto),
        Sobre::Seguido(id) => buscar::de_seguido(s, id),
        Sobre::Serie(serie) => buscar::de_serie(s, serie),
        Sobre::Carpeta(cual) => gente::de_carpeta(s, *cual),
        Sobre::Invitacion(carpeta, id) => gente::de_invitacion(s, *carpeta, *id),
        Sobre::Aparato(huella) => gente::de_aparato(s, huella),
        Sobre::Igual(id) => gente::de_igual(s, id),
        Sobre::Conversacion(id) => gente::de_conversacion(s, id),
        Sobre::Mensaje(i) => gente::de_mensaje(s, *i),
        Sobre::Fuente(kind) => gente::de_fuente(s, *kind),
        Sobre::Canal(id) => gente::de_canal(s, id),
        Sobre::Buscador(id) => gente::de_buscador(s, id),
        Sobre::MiTema(id) => sitios::de_mi_tema(s, id),
        Sobre::MiExtension(id) => sitios::de_mi_extension(s, id),
        Sobre::Cine => verse::de_cine(s),
        Sobre::Visor => verse::de_visor(s),
        Sobre::Musica(que) => verse::de_musica(s, que),
        Sobre::Tema(n) => verse::de_tema(s, *n),
        Sobre::PorVer(n) => verse::de_por_ver(s, *n),
        Sobre::LoQueSuena => verse::de_lo_que_suena(s),
        Sobre::Marca => sitios::de_marca(s),
        Sobre::Disco => sitios::de_disco(s),
        Sobre::Conexion => sitios::de_conexion(s),
        Sobre::Aviso(a) => sitios::de_aviso(s, a),
        Sobre::Fondo(p) => sitios::de_pantalla(s, *p),
    }
}

/// El menú de algo, colocado.
pub(crate) fn hoja(s: &State, sobre: &Sobre) -> Hoja {
    if *sobre == Sobre::OrdenDeBiblioteca {
        return sitios::ordenes_de_biblioteca(s);
    }
    if *sobre == Sobre::OrdenDeDescargas {
        return sitios::ordenes_de_descargas(s);
    }
    let suyo = lleva(s, sobre);
    let mut hoja = repartir(&s.preferencias, suyo.ambito, suyo.lineas);
    hoja.cabecera = suyo.cabecera;
    hoja
}

/// Hace la orden de ese menú.
pub(crate) fn hacer(s: &mut State, sobre: &Sobre, orden: &str, tx: &mut Tx) {
    match sobre {
        Sobre::Descarga(id) => archivos::hacer_con_descarga(s, id, orden, tx),
        Sobre::DeDentro(indice) => archivos::hacer_con_el_de_dentro(s, *indice, orden),
        Sobre::Elegidas => archivos::hacer_con_elegidas(s, orden, tx),
        Sobre::Marcados => buscar::hacer_con_marcados(s, orden, tx),
        Sobre::Suyos(ids) => archivos::hacer_con_suyos(s, ids, orden, tx),
        Sobre::Clase(c) => sitios::hacer_con_clase(s, *c, orden),
        Sobre::Sitio(sitio, _) => sitios::hacer_con_sitio(s, sitio, orden),
        Sobre::OrdenDeBiblioteca => {
            sitios::hacer_en_pantalla(s, Pantalla::Biblioteca, orden, tx);
        }
        Sobre::OrdenDeDescargas => {
            sitios::hacer_en_pantalla(s, Pantalla::Descargas, orden, tx);
        }
        Sobre::Papelera => sitios::hacer_en_la_papelera(s, orden, tx),
        Sobre::Tirado(apunte) => sitios::hacer_con_tirado(s, *apunte, orden, tx),
        Sobre::Compras => sitios::hacer_con_compras(s, orden),
        Sobre::Resultado(r, obra) => {
            buscar::hacer_con_resultado(s, r, obra.as_deref(), orden, tx);
        }
        Sobre::Modelo(clave) => buscar::hacer_con_modelo(s, clave, orden, tx),
        Sobre::Pagina(url) => buscar::hacer_con_pagina(s, url, orden, tx),
        Sobre::Continuar(obra) => buscar::hacer_con_continuar(s, obra, orden, tx),
        Sobre::Reciente(texto) => buscar::hacer_con_reciente(s, texto, orden, tx),
        Sobre::Seguido(id) => buscar::hacer_con_seguido(s, id, orden),
        Sobre::Serie(serie) => buscar::hacer_con_serie(s, serie, orden),
        Sobre::Carpeta(cual) => gente::hacer_con_carpeta(s, *cual, orden, tx),
        Sobre::Invitacion(carpeta, id) => gente::hacer_con_invitacion(s, *carpeta, *id, orden),
        Sobre::Aparato(huella) => gente::hacer_con_aparato(s, huella, orden, tx),
        Sobre::Igual(id) => gente::hacer_con_igual(s, id, orden, tx),
        Sobre::Conversacion(id) => gente::hacer_con_conversacion(s, id, orden),
        Sobre::Mensaje(i) => gente::hacer_con_mensaje(s, *i, orden, tx),
        Sobre::Fuente(kind) => gente::hacer_con_fuente(s, *kind, orden, tx),
        Sobre::Canal(id) => gente::hacer_con_canal(s, id, orden, tx),
        Sobre::Buscador(id) => gente::hacer_con_buscador(s, id, orden, tx),
        Sobre::MiTema(id) => sitios::hacer_con_mi_tema(s, id, orden, tx),
        Sobre::MiExtension(id) => sitios::hacer_con_mi_extension(s, id, orden, tx),
        Sobre::Cine => verse::hacer_con_cine(s, orden, tx),
        Sobre::Visor => verse::hacer_con_visor(s, orden, tx),
        Sobre::Musica(que) => verse::hacer_con_musica(s, que, orden, tx),
        Sobre::Tema(n) => verse::hacer_con_tema(s, *n, orden, tx),
        Sobre::PorVer(n) => verse::hacer_con_por_ver(s, *n, orden),
        Sobre::LoQueSuena => verse::hacer_con_lo_que_suena(s, orden, tx),
        Sobre::Marca | Sobre::Disco | Sobre::Conexion => sitios::hacer_en_el_marco(s, orden, tx),
        Sobre::Aviso(a) => sitios::hacer_con_aviso(s, a, orden, tx),
        Sobre::Fondo(p) => sitios::hacer_en_pantalla(s, *p, orden, tx),
    }
}

/// Abre el menú de algo donde se ha pulsado, o colgando de su botón.
pub(crate) fn abrir(s: &mut State, sobre: Sobre, ancla: impl Into<PopupAnchor>, tx: &mut Tx) {
    let hoja = hoja(s, &sobre);
    abrir_hoja(s, hoja, ancla, tx, move |s: &mut State, orden, tx| {
        hacer(s, &sobre, orden, tx);
    });
}

/// Lo que hace el botón derecho sobre algo: `.on_secondary_press(menus::al_pulsar(…))`.
pub(crate) fn al_pulsar(sobre: Sobre) -> impl Fn(&mut State, PointerPress, &mut Tx) + 'static {
    move |s, donde, tx| abrir(s, sobre.clone(), donde, tx)
}
