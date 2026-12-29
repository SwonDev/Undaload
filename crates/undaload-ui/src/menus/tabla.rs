//! La tabla de las órdenes: qué dibujo lleva cada una, con qué tecla se hace y en qué parte del menú va.
//!
//! Vale para toda la app: lo mismo se llama igual, lleva el mismo dibujo y está en el mismo sitio en cualquier
//! menú. Quien monta uno da sus líneas en cualquier orden y [`repartir`] las coloca.

use rune::Icon;

use super::{Hoja, Linea};
use crate::icons;
use crate::llegar::atajos;
use crate::preferencias::Preferencias;

/// Las partes de un menú, en el orden en que se ven.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Grupo {
    /// Para lo que se suele abrir.
    Principal,
    /// De qué otras maneras se abre.
    Abrir,
    Organizar,
    Compartir,
    Saber,
    /// Al final y aparte, siempre.
    Quitar,
}

impl Grupo {
    const TODOS: [Self; 6] = [
        Self::Principal,
        Self::Abrir,
        Self::Organizar,
        Self::Compartir,
        Self::Saber,
        Self::Quitar,
    ];
}

/// Dónde está aquello de lo que es el menú: la misma orden no tiene la misma tecla en todas partes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ambito {
    Biblioteca,
    Descargas,
    Lateral,
    /// Un libro, un PDF o una imagen a la vista: ahí no se escribe, y valen letras sueltas.
    Visor,
    /// Donde solo valen las de la barra de menús.
    Otro,
}

/// Lo que va junto dentro de una línea, para que el menú no crezca.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Junto {
    Cola,
    Salidas,
    Clasificar,
    Archivo,
    Puesto,
    Imagen,
    Sonido,
    AlAcabar,
    Verse,
    IrA,
    Repetir,
    Detras,
}

impl Junto {
    fn nombre(self) -> &'static str {
        match self {
            Self::Cola => t!("En la cola"),
            Self::Salidas => t!("Cómo arreglarla"),
            Self::Clasificar => t!("Clasificar"),
            Self::Archivo => t!("Copiar y convertir"),
            Self::Puesto => t!("Cambiar de sitio"),
            Self::Imagen => t!("La imagen"),
            Self::Sonido => t!("El sonido"),
            Self::AlAcabar => t!("Al acabar todo"),
            Self::Verse => t!("Cómo se ve"),
            Self::IrA => t!("Ir a"),
            Self::Repetir => t!("Repetir"),
            Self::Detras => t!("Añadir a la cola"),
        }
    }

    fn icono(self) -> &'static Icon {
        match self {
            Self::Cola => &icons::EN_COLA,
            Self::Salidas => &icons::ALERTA,
            Self::Clasificar => &icons::ETIQUETA,
            Self::Archivo => &icons::DUPLICAR,
            Self::Puesto => &icons::ORDENAR,
            Self::Imagen => &icons::IMAGEN,
            Self::Sonido => &icons::VOLUMEN,
            Self::AlAcabar => &icons::TEMPORIZADOR,
            Self::Verse => &icons::LUZ,
            Self::IrA => &icons::RELOJ,
            Self::Repetir => &icons::REPETIR,
            Self::Detras => &icons::COLA,
        }
    }
}

/// Lo que se dice de una orden.
pub(crate) struct Verbo {
    pub id: &'static str,
    pub icono: &'static Icon,
    pub grupo: Grupo,
    pub junto: Option<Junto>,
    /// Con qué se hace teniéndolo delante, y en qué sitios. Vacía, con nada.
    pub tecla: &'static str,
    pub teclas_en: &'static [Ambito],
}

const fn verbo(id: &'static str, icono: &'static Icon, grupo: Grupo) -> Verbo {
    Verbo {
        id,
        icono,
        grupo,
        junto: None,
        tecla: "",
        teclas_en: &[],
    }
}

impl Verbo {
    const fn en(mut self, junto: Junto) -> Self {
        self.junto = Some(junto);
        self
    }

    const fn con(mut self, tecla: &'static str, en: &'static [Ambito]) -> Self {
        self.tecla = tecla;
        self.teclas_en = en;
        self
    }
}

use Ambito::{Biblioteca, Descargas, Lateral, Visor};
use Grupo::{Abrir, Compartir, Organizar, Principal, Quitar, Saber};
use Junto::{
    AlAcabar, Archivo, Clasificar, Cola, Detras, Imagen, IrA, Puesto, Repetir, Salidas, Sonido,
    Verse,
};

/// Todas. Dentro de cada parte salen en este orden.
pub(crate) const VERBOS: &[Verbo] = &[
    // Lo que pide una descarga que no puede seguir sola va antes que nada.
    verbo("arreglar", &icons::DESHACER, Principal),
    verbo("cuenta", &icons::PERSONA, Principal).en(Salidas),
    verbo("clave", &icons::PRIVADA, Principal).en(Salidas),
    verbo("hacer-sitio", &icons::DISCO, Principal).en(Salidas),
    verbo("encender", &icons::ENCHUFE, Principal),
    verbo("otra-vez", &icons::DESCARGA, Principal),
    verbo("senalar", &icons::CARPETA, Principal),
    // Ver, oír y jugar.
    verbo("ver", &icons::SEGUIR, Principal).con("cmd+o", &[Biblioteca, Descargas]),
    verbo("jugar", &icons::JUEGO, Principal),
    verbo("abrir-app", &icons::ABRIR, Principal),
    verbo("instalar", &icons::PROGRAMA, Principal),
    verbo("al-movil", &icons::MOVIL, Principal),
    verbo("conseguir", &icons::LUPA, Principal),
    verbo("tele", &icons::TELE, Principal),
    verbo("continuacion", &icons::COLA, Principal).en(Detras),
    verbo("al-final", &icons::ULTIMO, Principal).en(Detras),
    verbo("visto", &icons::HECHO, Principal).con("cmd+u", &[Biblioteca]),
    verbo("a-una-lista", &icons::LISTA, Principal),
    verbo("favorito", &icons::FAVORITO, Principal).con("cmd+l", &[Biblioteca]),
    // Bajar.
    verbo("bajar", &icons::DESCARGA, Principal),
    verbo("descargar", &icons::DESCARGA, Principal),
    verbo("faltan", &icons::DESCARGA, Principal),
    verbo("marcha", &icons::SEGUIR, Principal),
    verbo("pausar", &icons::PAUSAR, Principal),
    verbo("seguir", &icons::SEGUIR, Principal),
    verbo("ya", &icons::SEGUIR, Principal),
    verbo("primera", &icons::PRIMERO, Principal).en(Cola),
    verbo("ultima", &icons::ULTIMO, Principal).en(Cola),
    verbo("antes-que-nada", &icons::PRIMERO, Principal),
    verbo("cuando-este-lo-demas", &icons::ULTIMO, Principal),
    verbo("a-su-turno", &icons::DESHACER, Principal),
    verbo("pausa", &icons::PAUSAR, Principal).en(Cola),
    verbo("limitar", &icons::AJUSTES, Principal),
    verbo("en-orden", &icons::ORDENAR, Principal).en(Cola),
    verbo("noche", &icons::NOCHE, Principal).en(Cola),
    verbo("otro-enlace", &icons::ENLACE, Principal).en(Salidas),
    verbo("rehacer", &icons::RECARGAR, Principal).en(Salidas),
    verbo("salvar", &icons::SALUD, Principal).en(Salidas),
    verbo("trozo", &icons::LUPA, Principal).en(Salidas),
    verbo("web", &icons::MUNDO, Principal).en(Salidas),
    // Ir, añadir, escribir: lo primero de los sitios que no son una cosa.
    verbo("aviso", &icons::ADELANTE, Principal),
    verbo("aviso-2", &icons::ADELANTE, Principal),
    verbo("ir", &icons::ADELANTE, Principal),
    verbo("buscar", &icons::LUPA, Principal).con("cmd+f", &[Visor]),
    verbo("nueva", &icons::MAS, Principal),
    verbo("volver", &icons::VOLVER, Principal),
    verbo("pegar", &icons::COPIAR, Principal),
    verbo("mandar", &icons::AVION, Principal),
    verbo("emparejar", &icons::ENLACE, Principal),
    verbo("mio", &icons::ENLACE, Principal),
    verbo("igual", &icons::CARPETA_MAS, Principal),
    verbo("dobles", &icons::DUPLICAR, Principal),
    verbo("encendida", &icons::ENCHUFE, Principal),
    verbo("probar", &icons::RECARGAR, Principal),
    verbo("repetir", &icons::RECARGAR, Principal),
    verbo("bajar-solo", &icons::DESCARGA, Principal),
    verbo("seguir-todas", &icons::SEGUIR, Principal),
    verbo("pausar-todas", &icons::PAUSAR, Principal),
    verbo("senal", &icons::MARCADOR, Principal).con("b", &[Visor]),
    verbo("voz", &icons::VOLUMEN, Principal).con("v", &[Visor]),
    verbo("portada", &icons::LIBRO, Principal),
    verbo("indice", &icons::INDICE, Principal),
    verbo("marcas", &icons::SUBRAYAR, Principal),
    verbo("preguntar-al-libro", &icons::ASISTENTE, Principal).con("p", &[Visor]),
    verbo("preguntar-al-pdf", &icons::ASISTENTE, Principal),
    verbo("devolver", &icons::DESHACER, Principal),
    // Otras maneras de abrir.
    verbo("mirar", &icons::OJO, Abrir).con("space", &[Biblioteca, Descargas]),
    verbo("abrir", &icons::ABRIR, Abrir),
    verbo("en-otra", &icons::VENTANA, Abrir),
    verbo("sin-apuntar", &icons::PRIVADA, Abrir),
    verbo("finder", &icons::CARPETA, Abrir).con("cmd+r", &[Biblioteca, Descargas]),
    verbo("abrir-web", &icons::MUNDO, Abrir),
    verbo("abrir-mac", &icons::VENTANA, Abrir),
    verbo("ver-como", &icons::REJILLA, Abrir),
    verbo("ver-papelera", &icons::PAPELERA, Abrir),
    verbo("ver-dobles", &icons::DOBLE_PAGINA, Abrir)
        .en(Verse)
        .con("d", &[Visor]),
    verbo("ver-margenes", &icons::RECORTAR, Abrir)
        .en(Verse)
        .con("m", &[Visor]),
    verbo("ver-noche", &icons::TRANQUILO, Abrir)
        .en(Verse)
        .con("c", &[Visor]),
    verbo("al-100", &icons::AJUSTAR, Abrir).en(Verse),
    verbo("espejo", &icons::ESPEJO, Abrir).en(Verse),
    verbo("comparar", &icons::COMPARAR, Abrir).en(Verse),
    verbo("pasar-pagina", &icons::DOCUMENTO, Abrir).en(Verse),
    verbo("comic", &icons::COMIC, Abrir),
    verbo("pase", &icons::PASE, Abrir),
    verbo("entera", &icons::AMPLIAR, Abrir).con("f", &[Visor]),
    verbo("ventanita", &icons::FLOTANTE, Abrir),
    verbo("panel", &icons::VENTANA, Abrir),
    // Organizar.
    verbo("nombre", &icons::RENOMBRAR, Organizar).con("enter", &[Biblioteca]),
    verbo("mover", &icons::MOVER, Organizar).con("alt+cmd+v", &[Biblioteca]),
    verbo("ordenar-por", &icons::ORDENAR, Organizar),
    verbo("filtrar", &icons::AJUSTES, Organizar),
    verbo("coleccion", &icons::COLECCION, Organizar).en(Clasificar),
    verbo("etiquetas", &icons::ETIQUETA, Organizar).en(Clasificar),
    verbo("etiquetas-musica", &icons::NOTA, Organizar).en(Clasificar),
    verbo("obra", &icons::PELICULA, Organizar).en(Clasificar),
    verbo("libro", &icons::LIBRO, Organizar).en(Clasificar),
    verbo("adultos", &icons::ADULTOS, Organizar).en(Clasificar),
    verbo("version", &icons::RECARGAR, Organizar).en(Archivo),
    verbo("duplicar", &icons::DUPLICAR, Organizar)
        .en(Archivo)
        .con("cmd+d", &[Biblioteca]),
    verbo("comprimir", &icons::RECURSO, Organizar).en(Archivo),
    verbo("descomprimir", &icons::OTROS, Organizar).en(Archivo),
    verbo("convertir", &icons::TELE, Organizar).en(Archivo),
    verbo("formato", &icons::PELICULA, Organizar).en(Archivo),
    verbo("epub", &icons::LIBRO, Organizar).en(Archivo),
    verbo("recortar", &icons::RECORTAR, Organizar),
    verbo("fondo", &icons::PORTATIL, Organizar),
    verbo("carpeta-de-musica", &icons::CARPETA, Principal),
    verbo("traer-lista", &icons::LISTA, Principal),
    verbo("buscador", &icons::SERVIDOR, Principal),
    verbo("llevado", &icons::DESCARGA, Saber),
    verbo("cerrar", &icons::QUITAR, Quitar).con("escape", &[Visor]),
    verbo("sonido", &icons::MUSICA, Organizar).en(Archivo),
    verbo("montar", &icons::DISCO, Organizar).en(Archivo),
    verbo("ordenar", &icons::CARPETA, Organizar).en(Archivo),
    verbo("organizar", &icons::MOVER, Organizar),
    verbo("compras", &icons::BOLSA, Principal),
    verbo("compras-nuevas", &icons::RECARGAR, Principal),
    verbo("compras-comprobar", &icons::SALUD, Principal),
    verbo("subir", &icons::PUNTA_ARRIBA, Organizar)
        .en(Puesto)
        .con("alt+up", &[Lateral]),
    verbo("bajar-puesto", &icons::PUNTA_ABAJO, Organizar)
        .en(Puesto)
        .con("alt+down", &[Lateral]),
    verbo("lateral-ancho", &icons::MAS, Organizar),
    verbo("lateral-estrecho", &icons::MENOS, Organizar),
    verbo("como-de-serie", &icons::DESHACER, Organizar),
    verbo("mostrar-todos", &icons::MAS, Organizar),
    verbo("alternar", &icons::LUPA, Organizar),
    verbo("ajustes", &icons::AJUSTES, Organizar),
    verbo("carpeta-nueva", &icons::MOVER, Organizar),
    verbo("seguir-desde", &icons::RENOMBRAR, Organizar),
    verbo("orden:ajustes", &icons::AJUSTES, Organizar),
    // Compartir.
    verbo("lector", &icons::LECTOR, Compartir),
    verbo("enviar", &icons::ENVIAR, Compartir),
    verbo("publicar", &icons::COMPARTIR, Compartir),
    verbo("compartir", &icons::COMPARTIENDO, Compartir),
    verbo("copiar", &icons::COPIAR, Compartir),
    verbo("copiar-enlace", &icons::ENLACE, Compartir),
    verbo("copiar-recibo", &icons::DOCUMENTO, Compartir),
    verbo("guardar", &icons::DESCARGA, Compartir),
    verbo("exportar", &icons::DOCUMENTO, Compartir),
    verbo("imprimir", &icons::IMPRIMIR, Compartir).con("cmd+p", &[Visor]),
    // Saber más.
    verbo("ficha", &icons::INFO, Saber),
    verbo("que-es", &icons::INFO, Saber),
    verbo("dentro", &icons::INDICE, Saber),
    verbo("comprobar", &icons::HECHO, Saber),
    verbo("enteros", &icons::HECHO, Saber),
    verbo("analizar", &icons::SALUD, Saber),
    verbo("cuarentena", &icons::MALWARE, Saber),
    verbo("seguir-obra", &icons::CAMPANA, Saber),
    verbo("quiero-ver", &icons::OJO, Organizar),
    verbo("mas-como-este", &icons::ASISTENTE, Organizar),
    verbo("preguntar", &icons::ASISTENTE, Saber),
    // Quitar.
    verbo("sacar", &icons::MENOS, Quitar),
    verbo("desinstalar", &icons::PROGRAMA, Quitar),
    verbo("ocultar", &icons::MENOS, Quitar),
    verbo("ajeno", &icons::QUITAR, Quitar),
    verbo("dejar", &icons::QUITAR, Quitar),
    verbo("quitar", &icons::QUITAR, Quitar).con("cmd+backspace", &[Descargas]),
    verbo("borrar", &icons::PAPELERA, Quitar),
    verbo("papelera", &icons::PAPELERA, Quitar).con("cmd+backspace", &[Biblioteca]),
    // Las de la barra de menús que también salen en el fondo de su pantalla y en la paleta.
    verbo("orden:anadir", &icons::MAS, Principal),
    verbo("orden:pegar-enlace", &icons::COPIAR, Principal),
    verbo("orden:abrir-archivo", &icons::ABRIR, Abrir),
    verbo("orden:buscar-todo", &icons::LUPA, Principal),
    verbo("orden:buscar-fuentes", &icons::LUPA, Principal),
    verbo("orden:buscar-en-descargas", &icons::LUPA, Abrir),
    verbo("orden:pausar-todo", &icons::PAUSAR, Principal),
    verbo("orden:seguir-todo", &icons::SEGUIR, Principal),
    verbo("orden:compartir", &icons::COMPARTIR, Principal),
    verbo("orden:lateral", &icons::COLUMNAS, Principal),
    verbo("orden:paleta", &icons::TODO, Principal),
    verbo("orden:navegador", &icons::MUNDO, Abrir),
    verbo("orden:carpeta", &icons::CARPETA, Abrir),
    verbo("orden:explorar-modelos", &icons::MODELO, Abrir),
    verbo("orden:ver-musica", &icons::MUSICA, Abrir),
    verbo("orden:que-veo", &icons::PELICULA, Abrir),
    verbo("orden:flotante", &icons::FLOTANTE, Abrir),
    verbo("orden:carpeta-biblioteca", &icons::CARPETA, Principal),
    verbo("orden:traer", &icons::IMAN, Organizar),
    verbo("orden:tranquilo", &icons::TRANQUILO, Organizar),
    verbo("orden:privada", &icons::PRIVADA, Organizar),
    verbo("orden:al-acabar-salir", &icons::QUITAR, Organizar).en(AlAcabar),
    verbo("orden:al-acabar-dormir", &icons::NOCHE, Organizar).en(AlAcabar),
    verbo("orden:al-acabar-apagar", &icons::ENCHUFE, Organizar).en(AlAcabar),
    verbo("orden:visto", &icons::HECHO, Organizar),
    verbo("orden:deshacer-biblioteca", &icons::DESHACER, Organizar),
    verbo("orden:tema-auto", &icons::GOTA, Organizar),
    verbo("orden:tema-claro", &icons::LUZ, Organizar),
    verbo("orden:tema-oscuro", &icons::TRANQUILO, Organizar),
    verbo("orden:identidad-marea", &icons::GOTA, Organizar),
    verbo("orden:identidad-abisal", &icons::GOTA, Organizar),
    verbo("orden:identidad-coral", &icons::GOTA, Organizar),
    verbo("orden:identidad-arrecife", &icons::GOTA, Organizar),
    verbo("orden:identidad-aurora", &icons::GOTA, Organizar),
    verbo("orden:identidad-cerezo", &icons::GOTA, Organizar),
    verbo("orden:identidad-medusa", &icons::GOTA, Organizar),
    verbo("orden:identidad-ambar", &icons::GOTA, Organizar),
    verbo("orden:identidad-tinta", &icons::GOTA, Organizar),
    verbo("orden:identidad-grafito", &icons::GOTA, Organizar),
    verbo("orden:leer-imagen", &icons::DOCUMENTO, Compartir),
    verbo("orden:analizar", &icons::SALUD, Saber),
    verbo("orden:ayuda", &icons::INFO, Saber),
    verbo("orden:errores", &icons::ALERTA, Saber),
    verbo("orden:quitar-app", &icons::PAPELERA, Quitar),
    // Lo de verse y oírse: el reproductor pone lo suyo con las mismas partes.
    verbo("cine-pausa", &icons::PAUSAR, Principal),
    verbo("siguiente", &icons::SIGUIENTE, Principal),
    verbo("anterior", &icons::PISTA_ANTERIOR, Principal),
    verbo("cine-siguiente", &icons::SIGUIENTE, Principal),
    verbo("cine-anterior", &icons::PISTA_ANTERIOR, Principal).en(IrA),
    verbo("cine-tramo", &icons::ADELANTAR, Principal),
    verbo("capitulos", &icons::INDICE, Principal),
    verbo("cine-minuto", &icons::RELOJ, Principal).en(IrA),
    verbo("cine-capitulo-antes", &icons::PISTA_ANTERIOR, Principal).en(IrA),
    verbo("cine-capitulo", &icons::SIGUIENTE, Principal).en(IrA),
    verbo("cine-solas", &icons::ADELANTAR, Principal).en(IrA),
    verbo("montajes", &icons::DISCO, Principal).en(IrA),
    verbo("saltos", &icons::RETROCEDER, Principal).en(IrA),
    verbo("cine-pantalla", &icons::AMPLIAR, Abrir),
    verbo("cine-sacar", &icons::FLOTANTE, Abrir),
    verbo("cine-otra", &icons::VENTANA, Abrir),
    verbo("cine-trozo", &icons::REPETIR_UNA, Organizar).en(Repetir),
    verbo("cine-entero", &icons::REPETIR, Organizar).en(Repetir),
    verbo("cine-revelado", &icons::LUZ, Organizar).en(Imagen),
    verbo("cine-llenar", &icons::AJUSTAR, Organizar).en(Imagen),
    verbo("cine-imagen-antes", &icons::ANTERIOR, Organizar).en(Imagen),
    verbo("cine-imagen", &icons::DESPLEGAR, Organizar).en(Imagen),
    verbo("cine-claras", &icons::PERSONA, Organizar).en(Sonido),
    verbo("cine-noche", &icons::TRANQUILO, Organizar).en(Sonido),
    verbo("salidas", &icons::AURICULARES, Organizar).en(Sonido),
    verbo("cine-traer", &icons::SUBTITULOS, Organizar),
    verbo("parar", &icons::TEMPORIZADOR, Organizar),
    verbo("cine-copiar", &icons::COPIAR, Compartir),
    verbo("cine-guardar", &icons::IMAGEN, Compartir),
    verbo("cine-leer", &icons::DOCUMENTO, Compartir),
    verbo("ver-cola", &icons::COLA, Saber),
    verbo("cine-cola", &icons::COLA, Saber),
    verbo("cine-datos", &icons::INFO, Saber),
];

/// Partes de un menú, y órdenes de cada una.
pub(crate) const PARTES: usize = 5;
pub(crate) const EN_UNA_PARTE: usize = 5;

/// Lo que dice la tabla de una orden. Lo de detrás de los dos puntos es de cada caso: «salida:altavoces».
pub(crate) fn de(id: &str) -> Option<&'static Verbo> {
    puesto(id).map(|i| &VERBOS[i])
}

fn puesto(id: &str) -> Option<usize> {
    let esta = |id: &str| VERBOS.iter().position(|v| v.id == id);
    esta(id).or_else(|| esta(id.split_once(':')?.0))
}

/// El dibujo de una línea que trae Rune, por lo que hace.
pub(crate) fn icono_de(id: &str) -> Option<&'static Icon> {
    Some(match id {
        "copy" | "copy-link" | "copy-image" | "copy-image-address" => &icons::COPIAR,
        "cut" => &icons::RECORTAR,
        "paste" | "paste-plain" | "paste-and-match-style" => &icons::NOTA,
        "select-all" => &icons::SUBRAYAR,
        "undo" => &icons::DESHACER,
        "redo" => &icons::RECARGAR,
        "delete" => &icons::QUITAR,
        "open-link" => &icons::MUNDO,
        "save-image" | "save-image-as" => &icons::DESCARGA,
        "look-up" => &icons::DICCIONARIO,
        "search" => &icons::LUPA,
        _ => return de(id).map(|v| v.icono),
    })
}

/// La tecla de una orden en ese sitio, escrita como en un Mac. La dice el resolutor, que sabe si se ha cambiado.
fn tecla_de(p: &Preferencias, donde: Ambito, id: &str) -> String {
    atajos::de_verbo(p, donde, id)
        .map(atajos::visible)
        .unwrap_or_default()
}

/// Una línea con su puesto en la tabla y con qué va junta.
type Puesta = (usize, Option<Junto>, Linea);

/// Monta el menú con esas líneas: cada una en su parte y en su orden, y nunca más de lo que se lee de un vistazo.
pub(crate) fn repartir(p: &Preferencias, donde: Ambito, lineas: Vec<Linea>) -> Hoja {
    let lineas = sin_sobras(lineas);
    let mut partes: Vec<(Grupo, Vec<Puesta>)> = Grupo::TODOS.map(|g| (g, Vec::new())).into();
    for (i, mut linea) in lineas.into_iter().enumerate() {
        let puesto = puesto(&linea.id);
        // Lo que no está en la tabla se nota en las pruebas; aquí no se pierde.
        let verbo = puesto.map(|n| &VERBOS[n]);
        let grupo = verbo.map_or(Organizar, |v| v.grupo);
        if let Some(v) = verbo {
            linea.icono.get_or_insert(v.icono);
            // Cerrar va con lo que quita, pero no se pierde nada.
            linea.quita |= grupo == Quitar && v.id != "cerrar";
        }
        if linea.tecla.is_empty() && linea.se_puede() {
            linea.tecla = tecla_de(p, donde, &linea.id);
        }
        let orden = puesto.unwrap_or(VERBOS.len()) * 1000 + i;
        if let Some((_, suyas)) = partes.iter_mut().find(|(g, _)| *g == grupo) {
            suyas.push((orden, verbo.and_then(|v| v.junto), linea));
        }
    }
    let partes = partes
        .into_iter()
        .filter(|(_, suyas)| !suyas.is_empty())
        .map(|(g, mut suyas)| {
            suyas.sort_by_key(|(orden, ..)| *orden);
            (g, plegar(suyas))
        })
        .collect();
    Hoja::con_grupos(juntar(partes))
}

/// Lo que no se puede no sale. De cada porqué se deja una sola línea, la primera que lo tiene: con eso basta para
/// saberlo, y las demás solo lo repetirían.
fn sin_sobras(lineas: Vec<Linea>) -> Vec<Linea> {
    let puesto = |l: &Linea| puesto(&l.id).unwrap_or(usize::MAX);
    let mut dichos: Vec<(String, usize)> = Vec::new();
    for l in &lineas {
        let Some(no) = &l.no else { continue };
        match dichos.iter_mut().find(|(otro, _)| otro == no) {
            Some((_, primera)) => *primera = (*primera).min(puesto(l)),
            None => dichos.push((no.clone(), puesto(l))),
        }
    }
    let se_queda = |l: &Linea| {
        l.no.as_ref()
            .is_none_or(|no| dichos.contains(&(no.clone(), puesto(l))))
    };
    lineas.into_iter().filter(se_queda).collect()
}

/// Lo que va junto pasa a una sola línea que se abre. Si solo hay una cosa, se queda fuera: abrir para ver una
/// orden es un paso de más.
fn plegar(suyas: Vec<Puesta>) -> Vec<Linea> {
    let mut fuera: Vec<Linea> = Vec::new();
    let mut vistos: Vec<Junto> = Vec::new();
    let cuantas = |j: Junto| suyas.iter().filter(|(_, x, _)| *x == Some(j)).count();
    for (_, junto, linea) in &suyas {
        match junto {
            Some(j) if cuantas(*j) > 1 => {
                if vistos.contains(j) {
                    continue;
                }
                vistos.push(*j);
                let dentro = suyas.iter().filter(|(_, x, _)| x == junto);
                fuera.push(que_abre(*j, dentro.map(|(.., l)| l.clone()).collect()));
            }
            _ => fuera.push(linea.clone()),
        }
    }
    fuera
}

fn que_abre(junto: Junto, dentro: Vec<Linea>) -> Linea {
    let mut linea =
        Linea::nueva(format!("junto-{}", junto.nombre()), junto.nombre()).icono(junto.icono());
    linea.dentro = Some(Hoja::con_grupos(
        dentro.chunks(EN_UNA_PARTE).map(<[Linea]>::to_vec).collect(),
    ));
    linea
}

/// Una parte de una sola orden se junta con la de al lado, y no quedan más de [`PARTES`]. Quitar va siempre aparte.
fn juntar(mut partes: Vec<(Grupo, Vec<Linea>)>) -> Vec<Vec<Linea>> {
    loop {
        let sueltas = partes.iter().filter(|(g, _)| *g != Quitar).count();
        let demasiadas = partes.len() > PARTES;
        // De las que se pueden juntar, el par que menos ocupa, y mejor abajo que arriba.
        let par = (1..sueltas)
            .rev()
            .filter(|i| {
                let (a, b) = (partes[i - 1].1.len(), partes[*i].1.len());
                a + b <= EN_UNA_PARTE && (demasiadas || a == 1 || b == 1)
            })
            .min_by_key(|i| partes[i - 1].1.len() + partes[*i].1.len());
        let Some(i) = par else { break };
        let (_, suyas) = partes.remove(i);
        partes[i - 1].1.extend(suyas);
    }
    if partes.len() > PARTES
        && let Some(i) = partes.iter().position(|(g, _)| *g == Compartir)
    {
        // Compartir se abre aparte y se pone con lo de saber más.
        let (_, suyas) = partes.remove(i);
        let mut linea = Linea::nueva("junto-compartir", t!("Compartir")).icono(&icons::COMPARTIR);
        linea.dentro = Some(Hoja::de(suyas));
        match partes.get_mut(i) {
            Some((_, siguientes)) => siguientes.insert(0, linea),
            None => partes.push((Compartir, vec![linea])),
        }
    }
    partes.into_iter().map(|(_, suyas)| suyas).collect()
}

#[cfg(test)]
mod tests;
