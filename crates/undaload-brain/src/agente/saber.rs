//! Lo que hace la propia app, para contestar a quien pregunta cómo va algo de ella. El modelo no la conoce: sin esto se lo
//! inventaría, o mandaría a la persona a buscarlo en Ajustes.
//!
//! Por el camino directo lo pide el modelo con `ayuda_de_undaload`; por el otro, la app lo pone delante cuando la pregunta va de eso. Cada
//! cosa está comprobada en el código que la hace; al cambiarla allí, se cambia aquí.

use crate::topes::{juntas, palabras};

const LOS_SUBTITULOS: &str = "U pone o quita los subtítulos y S pasa a otros. Si no trae, S abre dónde ponerlos: los de otro archivo o los que saca \
     macOS de lo que se oye. En Internet no se buscan todavía. + y - cambian su tamaño, y ⇧ con las flechas los sube o los baja. Un \
     archivo de subtítulos se suelta encima del vídeo.";

/// Cosas que se cuentan de una vez.
const CUANTAS: usize = 3;

/// Con qué se pregunta por algo, y lo que hay que saber.
struct Cosa {
    /// Vale cualquiera de estas; de cada una hacen falta todos sus trozos.
    si: &'static [&'static [&'static str]],
    dice: &'static str,
    /// Vale también para quien busca un programa con el que hacerlo: lo hace esta.
    sirve: bool,
    /// Con contarlo está contestado: no hay nada que mirar ni que hacer.
    basta: bool,
}

const fn cosa(si: &'static [&'static [&'static str]], dice: &'static str) -> Cosa {
    Cosa {
        si,
        dice,
        sirve: false,
        basta: false,
    }
}

/// Se contesta con contarlo. Con las herramientas a mano, el modelo se ponía a mirar y a cambiar cosas que no venían a cuento.
const fn basta(si: &'static [&'static [&'static str]], dice: &'static str) -> Cosa {
    Cosa {
        si,
        dice,
        sirve: false,
        basta: true,
    }
}

/// Algo que hace la app y para lo que se buscan otros programas.
const fn hace(si: &'static [&'static [&'static str]], dice: &'static str) -> Cosa {
    Cosa {
        si,
        dice,
        sirve: true,
        basta: false,
    }
}

/// Lo hace la app sola: con saberlo ya no hace falta otro programa.
const fn ya_lo_hace(si: &'static [&'static [&'static str]], dice: &'static str) -> Cosa {
    Cosa {
        si,
        dice,
        sirve: true,
        basta: true,
    }
}

const COSAS: &[Cosa] = &[
    cosa(
        &[
            &[" en orden ", " torrent"],
            &[" en orden ", " descarg"],
            &[" ir viendo", " baja"],
            &[" ver", " mientras", " baja"],
            &[" ver", " mientras", " descarg"],
            &[" secuencial", " descarg"],
            &[" secuencial", " baj"],
            &[" secuencial", " torrent"],
        ],
        "Un vídeo se puede ver mientras baja: con hacer, ver, la app pide primero lo que hace falta. Y un torrent se puede \
         bajar en orden con con_una_descarga, piezas_en_orden.",
    ),
    cosa(
        &[
            &[" primero", " cola"],
            &[" prioridad", " termin"],
            &[" prioridad", " descarg"],
            &[" prioridad", " baj"],
            &[" prioridad", " torrent"],
            &[" antes que ", " otr", " baj"],
            &[" antes que ", " demas "],
        ],
        "La que se ponga primera baja antes: con_una_descarga, primera_de_la_cola. Solo sirve en lo que aún está bajando: en lo terminado \
         no hay nada que adelantar.",
    ),
    cosa(
        &[
            &[" i2p "],
            &[" tor ", " torrent"],
            &[" torrent", " anonim"],
            &[" torrent", " ve", " mi ip "],
            &[" torrent", " ve", " mi direccion "],
        ],
        "Tor (la búsqueda privada) tapa lo que se busca, las webs y lo que se baja desde el navegador. Los torrents no: salen por la \
         conexión de la persona, y quien los comparte ve su dirección, salvo con una VPN en «Descargar solo por». I2P es otra red, para \
         torrents: en los que están solo en ella nadie ve la dirección de nadie. Son pocos, y a los demás torrents no les hace nada. El \
         operador ve que se usa I2P, no qué se baja. Se enciende con ajustar, torrents_por_i2p, o en Ajustes, en Privacidad, «Torrents \
         por I2P»: descarga 4 MB, y la primera vez tarda uno o dos minutos en entrar. Es más lenta. No abre las webs de esa red. \
         Enciéndelo solo si lo pide.",
    ),
    basta(
        &[
            &[" privad", " torrent"],
            &[" dht "],
            &[" pex "],
            &[" rastreador", " privad"],
        ],
        "Un torrent privado solo usa su propio rastreador: ni DHT, ni intercambio de gente, ni los rastreadores públicos que \
         añade la app a los demás.",
    ),
    basta(
        &[
            &[" donde ", " guarda", " ajustes"],
            &[" donde ", " guarda", " datos"],
            &[" donde ", " configuracion"],
            &[" archivo de configuracion "],
            &[" donde ", " guarda", " undaload"],
        ],
        "Lo suyo está en la carpeta Undaload de Biblioteca/Application Support, en su usuario: ajustes, lista de descargas, \
         torrents y conversaciones. Las claves van en el Llavero. Lo que se baja no está ahí, sino en la carpeta de descargas.",
    ),
    cosa(
        &[
            &[" donde ", " guard", " baj"],
            &[" donde ", " guard", " descarg"],
            &[" donde ", " van ", " baj"],
            &[" donde ", " mis descargas "],
            &[" donde ", " las descargas "],
            &[" donde ", " van ", " archivos"],
            &[" donde ", " estan ", " archivos"],
        ],
        "Lo que se baja va a la carpeta «Undaload», dentro de Descargas del Mac, si no se ha elegido otra. Tú la miras y la cambias con \
         ajuste, carpeta_de_descargas: a ella dile la carpeta, y no ese nombre. Para que lo de una serie, un tipo o un tamaño vaya siempre a otra, hay reglas en Ajustes.",
    ),
    basta(
        &[
            &[" carpeta", " concret"],
            &[" carpeta", " cada "],
            &[" carpeta", " siempre "],
            &[" reglas ", " carpeta"],
            &[" cada serie", " carpeta"],
            &[" otra carpeta"],
        ],
        "Una descarga puede ir a otra carpeta diciéndolo al pedirla. Para que sea siempre así hay reglas en Ajustes: lo de una \
         serie, un tipo o lo que pase de un tamaño, a una carpeta. Manda la más concreta.",
    ),
    cosa(
        &[
            &[" valores de fabrica "],
            &[" ajustes", " por defecto"],
            &[" ajustes", " de fabrica"],
            &[" restablec", " ajustes"],
            &[" restablec", " la app "],
            &[" restablec", " undaload "],
            &[" resete", " ajustes"],
            &[" resete", " la app "],
            &[" resete", " undaload "],
            &[" de cero ", " ajustes"],
            &[" de cero ", " la app "],
            &[" dejar undaload ", " de cero "],
        ],
        "No hay un botón que devuelva de golpe todos los ajustes a como venían. Lo que se quiera cambiar se cambia uno a uno, y \
         eso lo haces tú con ajuste, ajustar y menu. Los atajos de teclado sí tienen «Volver a los de serie».",
    ),
    basta(
        &[
            &[" no ", " elegi", " aparec"],
            &[" no quer", " archivos", " torrent"],
            &[" descart", " aparec"],
            &[" no marq", " aparec"],
            &[" no he elegido"],
        ],
        "Un torrent baja en trozos que pueden coger el final de un archivo y el principio del siguiente. Por eso de uno que no se \
         ha elegido puede quedar un pedazo en el disco: no es que se esté bajando entero.",
    ),
    cosa(
        &[
            &[" trae", " otro programa"],
            &[" traigo ", " torrents"],
            &[" amule", " tra"],
            &[" emule", " tra"],
            &[" pasar", " calibre"],
            &[" pasar", " vlc"],
            &[" pasar", " iina"],
            &[" qbittorrent", " trae"],
            &[" qbittorrent", " traigo"],
            &[" qbittorrent", " pas"],
            &[" qbittorrent", " import"],
            &[" qbittorrent", " vengo "],
            &[" qbittorrent", " cambi"],
            &[" qbittorrent", " torrents "],
            &[" transmission ", " trae"],
            &[" transmission ", " traigo"],
            &[" transmission ", " pas"],
            &[" transmission ", " import"],
            &[" transmission ", " vengo "],
            &[" transmission ", " cambi"],
            &[" transmission ", " torrents "],
            &[" importar ", " torrent"],
            &[" importar ", " descargas"],
            &[" importar ", " biblioteca"],
            &[" importar ", " otro programa "],
        ],
        "Trae lo de otros programas sin tocar nada en ellos: los torrents de qBittorrent y Transmission, lo de eMule y aMule, por \
         dónde se iba en IINA, VLC, mpv y Kodi, lo visto de Trakt, Simkl, Letterboxd e IMDb, los subrayados de calibre, KOReader y \
         Kindle, y los pódcast. Está en Ajustes, «Traer de otro programa», y enseña primero lo que ha encontrado: se lo abres con menu, traer.",
    ),
    cosa(
        &[
            &[" desde", " otro ordenador "],
            &[" navegador", " lector"],
            &["^ hay version para "],
            &[" undaload para movil "],
            &[" undaload para el movil "],
            &[" undaload para moviles "],
            &[" undaload para android "],
            &[" undaload para iphone "],
            &[" undaload para el iphone "],
            &[" undaload para ipad "],
            &[" undaload para el ipad "],
            &[" undaload para windows "],
            &[" undaload para linux "],
            &[" version de undaload "],
            &[" undaload en el movil "],
            &[" undaload en mi "],
            &[" undaload en el telefono "],
            &[" undaload en android "],
            &[" undaload en un "],
            &[" desde el movil "],
            &[" desde mi movil "],
            &[" desde el telefono "],
            &[" desde el iphone "],
            &[" desde el ipad "],
            &[" navegador del movil "],
            &[" desde otro ordenador "],
            &[" a distancia ", " usar "],
            &[" a distancia ", " controlar "],
            &[" a distancia ", " manejar "],
            &[" en remoto "],
            &[" acceso remoto "],
        ],
        "Undaload es una app de Mac: no hay app para el móvil ni para Windows. Pero desde el navegador del móvil, en la misma red de \
         casa, se ven las descargas, se añaden y se busca, se ve la Biblioteca y se habla con el asistente. Se enciende en Compartir, \
         «Desde el móvil», con un código, y se acepta en el Mac. Fuera de casa no funciona, y borrar o instalar se acepta en el Mac. \
         Encenderlo es cosa suya: tú, con compartir, le abres ese cuadro.",
    ),
    basta(
        &[
            &[" que sistemas "],
            &["^ hay version para "],
            &[" undaload para movil "],
            &[" undaload para el movil "],
            &[" undaload para moviles "],
            &[" undaload para android "],
            &[" undaload para iphone "],
            &[" undaload para el iphone "],
            &[" undaload para ipad "],
            &[" undaload para el ipad "],
            &[" undaload para windows "],
            &[" undaload para linux "],
            &[" version de undaload "],
            &[" undaload funciona en "],
            &[" funciona undaload en "],
            &[" funciona undaload "],
            &[" undaload es compatible "],
            &[" es compatible undaload "],
        ],
        "Undaload solo es para Mac. En otros aparatos se usa desde el navegador, en casa.",
    ),
    basta(
        &[
            &[" que tecla"],
            &[" atajos de teclado hay "],
            &[" atajos de teclado tiene "],
            &[" atajos tiene "],
            &[" atajos", " la app "],
            &[" atajos de undaload "],
            &[" atajos tiene undaload "],
            &[" atajos hay en undaload "],
            &["^ con que tecla "],
            &["^ que tecla "],
        ],
        "La lista entera está en el menú Ayuda, y casi todos se cambian en Ajustes. Viendo algo: espacio para y sigue, flechas \
         atrasan y adelantan, N el siguiente, F pantalla completa, P ventana flotante, S otros subtítulos, U ponerlos o quitarlos, \
         C copia la imagen y ⇧C la guarda, M quita el sonido, I los datos técnicos.",
    ),
    basta(
        &[
            &[" que es undaload "],
            &[" para que sirve undaload "],
            &[" que puede hacer undaload "],
            &[" que sabes hacer "],
            &["^ que haces "],
            &["^ para que sirves "],
        ],
        "Undaload busca en muchas fuentes a la vez, descarga por torrent, eD2k y directo, analiza lo que llega, lo ordena en una \
         Biblioteca y lo enseña: vídeo, música, libros, cómics, fotos y documentos. También abre juegos de Windows y clásicos. Si algo no \
         está en tus fuentes, dime qué buscas y encuentro otra web que lo tenga. También puedes darme tú la dirección.",
    ),
    basta(
        &[
            &[" emule", " tarda"],
            &[" amule", " tarda"],
            &[" ed2k", " tarda"],
            &[" qr ", " emule"],
            &[" qr ", " amule"],
            &[" qr ", " ed2k "],
            &[" en cola ", " emule"],
            &[" en cola ", " amule"],
            &[" en cola ", " ed2k "],
            &[" en la cola ", " emule"],
            &[" en la cola ", " amule"],
            &[" en la cola ", " ed2k "],
            &[" estoy en cola "],
            &[" estoy en la cola "],
            &[" pone en cola "],
            &[" puesto en la cola "],
        ],
        "En eD2k cada persona que comparte tiene su cola, y hay que esperar turno: el número es el puesto en la de esa persona. Es \
         normal que tarde horas. Con más gente que tenga ese archivo y con los puertos abiertos se espera menos.",
    ),
    basta(
        &[
            &[" pausar", " diferencia"],
            &[" pausa", " limite"],
            &[" pausar", " quitar"],
            &[" parar", " pausar"],
            &[" si la pauso"],
        ],
        "En pausa no baja ni sube, y al seguir continúa por donde iba. Un límite de velocidad la deja ir, más despacio. Quitarla la \
         saca de la lista, y antes se elige si se quedan los archivos.",
    ),
    basta(
        &[
            &[" cerrar", " ventana"],
            &[" cierro", " ventana"],
            &[" cierro", " undaload"],
            &[" apago el mac "],
            &[" sigue", " bajando", " cierr"],
            &[" sigue", " descargando", " cierr"],
        ],
        "Al cerrar la ventana sigue descargando, en la barra de menús. Con ⌘Q sale del todo, y al volver a abrirla sigue por donde \
         iba. También se puede dejar que salga, duerma o apague el Mac al acabar: eso lo pones tú.",
    ),
    cosa(
        &[
            &[" sin conexion ", " enlace"],
            &[" enlace", " no funciona"],
            &[" enlace", " muert"],
            &[" caid", " enlace"],
            &[" caid", " link "],
            &[" caid", " descarg"],
            &[" ya no existe ", " enlace"],
            &[" ya no existe ", " archivo"],
        ],
        "Si un enlace directo ya no da el archivo, lo que se puede hacer es buscar otra copia: hazlo. Una web puede pedir cuenta o \
         tener un tope de descargas: la app lo dice y no se lo salta.",
    ),
    basta(
        &[
            &[" que webs ", " anad"],
            &[" que paginas ", " anad"],
            &[" que fuentes ", " anad"],
            &[" cualquier web "],
            &[" cualquier pagina "],
            &[" puedes anadir webs "],
            &[" puedes anadir paginas "],
            &[" puedes anadir fuentes "],
            &[" se pueden anadir webs "],
            &[" se pueden anadir fuentes "],
        ],
        "Puedes pedirme cualquier web. La pruebo y, si se deja leer, la añado. Dame su dirección o dime qué quieres encontrar. Hay webs que no \
         se dejan leer por un programa, que piden cuenta o que quieren comprobar que eres una persona: te digo cuál es el caso y, si hay \
         otra entrada, la uso.",
    ),
    basta(
        &[
            &[" anad", " webs de adultos "],
            &[" anad", " webs para adultos "],
            &[" anad", " fuentes de adultos "],
            &[" anad", " fuentes para adultos "],
            &[" anad", " webs porno "],
        ],
        "Sí. Lo suyo sale en la categoría «Adultos». En Ajustes, en «Contenido para adultos», eliges dónde se ve, o que no se vea. El filtro \
         de menores mira esas fuentes igual que las demás, y no se puede quitar.",
    ),
    cosa(
        &[
            &[" web", " no abre"],
            &[" web", " no me abre"],
            &[" web", " no se abre"],
            &[" web", " no carga"],
            &[" web", " bloquead"],
            &[" pagina", " no me abre"],
            &[" pagina", " no se abre"],
            &[" pagina", " no carga"],
            &[" pagina", " bloquead"],
            &[" operador ", " bloque"],
        ],
        "Una web que no abre puede estar caída, o puede que el operador no la deje pasar. En Undaload hay dos cosas que cambian por dónde se \
         sale: la búsqueda privada, que va por Tor, y la VPN que tenga la persona. Puede que con ellas tampoco abra: algunas webs no dejan \
         entrar así, y Tor va más despacio. Las webs y los vídeos que se descargan también van por Tor. La búsqueda privada no tapa lo que se descarga de otra gente: los torrents y eD2k salen por su conexión. \
         Para los torrents se elige la VPN en Ajustes, en «Descargar solo por»; entonces eD2k se apaga. Cuéntalo si lo pregunta: no \
         enciendas ni cambies nada de esto por tu cuenta.",
    ),
    basta(
        &[
            &[" videos de internet"],
            &[" bajar un video "],
            &[" descargar un video "],
            &[" web", " soporta"],
            &[" youtube ", " baj"],
            &[" youtube ", " descarg"],
            &[" que webs ", " baj", " video"],
            &[" que webs ", " descarg", " video"],
            &[" que paginas ", " baj", " video"],
            &[" que paginas ", " descarg", " video"],
        ],
        "Se pega la dirección con ⌘V y dice qué ha encontrado y cuánto ocupa. Valen las de YouTube y cientos de webs más, las \
         listas y los canales enteros. No hay una lista cerrada: se prueba y, si no se puede, lo dice. Lo protegido no se baja.",
    ),
    cosa(
        &[
            &[" actualizar undaload "],
            &[" actualiza undaload "],
            &[" actualizo undaload "],
            &[" undaload se actualiza"],
            &[" actualiza sola "],
            &[" actualizar la app "],
            &[" actualizo la app "],
            &[" actualiza la app "],
            &[" tengo que actualizarla "],
            &[" undaload esta al dia "],
            &[" ultima version de undaload "],
            &[" ultima version de la app "],
            &[" version nueva de undaload "],
            &[" version nueva de la app "],
            &["^ es la ultima version "],
            &["^ hay version nueva "],
            &["^ hay una version nueva ", " app "],
            &["^ hay alguna version nueva ", " app "],
        ],
        "Los programas que usa por dentro se ponen al día solos; para mirar si alguno falla o tiene versión nueva están ver_piezas y \
         piezas. La versión de Undaload y lo que trae de nuevo se ven en «Acerca de Undaload».",
    ),
    cosa(
        &[
            &[" abr", " encender"],
            &[" abr", " enciend"],
            &[" abr", " iniciar sesion"],
            &[" arran", " encender"],
        ],
        "Undaload se abre sola al encender el Mac, en la barra de menús, con ajustar, abrir_al_encender. Si pregunta cómo se hace, hazlo \
         tú y díselo: no la mandes a los ajustes de macOS.",
    ),
    cosa(
        &[
            &[" quitar undaload"],
            &[" borrar undaload"],
            &[" eliminar undaload"],
            &[" desinstalar undaload "],
            &[" desinstalo undaload "],
            &[" desinstala undaload "],
            &[" desinstalar la app "],
            &[" desinstalo la app "],
            &[" desinstalo esta app "],
            &[" desinstalar esta app "],
            &[" desinstalarla "],
            &[" la desinstalo "],
            &[" te desinstalo "],
            &[" desinstalarte "],
        ],
        "Se quita con «Desinstalar Undaload»: ábrele la ventana con menu, quitar-app, y dile que ya la tiene delante. Ahí ve lo que \
         se va y lo manda ella a la Papelera. Arrastrar la app a la Papelera deja sus datos. Lo descargado se queda, salvo que se \
         marque llevarlo también.",
    ),
    basta(
        &[
            &["^ esta ", " app store "],
            &["^ es gratis "],
            &["^ de verdad es gratis "],
            &["^ esto es gratis "],
            &["^ cuanto cuesta "],
            &["^ hay que pagar "],
            &["^ tengo que pagar "],
            &[" undaload es gratis "],
            &[" undaload es de pago "],
            &[" undaload es de codigo abierto "],
            &[" undaload es de verdad gratis "],
            &[" undaload es de verdad de pago "],
            &[" undaload es de verdad de codigo abierto "],
            &[" undaload sera gratis "],
            &[" undaload sera de pago "],
            &[" undaload sera de codigo abierto "],
            &[" undaload es siempre gratis "],
            &[" undaload es siempre de pago "],
            &[" undaload es siempre de codigo abierto "],
            &[" es gratis undaload "],
            &[" es gratis la app "],
            &[" es gratis esta app "],
            &[" es de pago undaload "],
            &[" es de pago la app "],
            &[" es de pago esta app "],
            &[" es de codigo abierto undaload "],
            &[" es de codigo abierto la app "],
            &[" es de codigo abierto esta app "],
            &[" la app es gratis "],
            &[" la app es de pago "],
            &[" la app es de codigo abierto "],
            &[" esta app es gratis "],
            &[" esta app es de pago "],
            &[" esta app es de codigo abierto "],
            &[" cuesta undaload "],
            &[" undaload cuesta "],
            &[" cuesta la app "],
            &[" cuesta esta app "],
            &[" vale undaload "],
            &[" precio de undaload "],
            &[" precio tiene undaload "],
            &[" pagar por undaload "],
            &[" pagar algo por undaload "],
            &[" pagar para usar undaload "],
            &[" licencia de undaload "],
            &[" licencia tiene undaload "],
            &[" undaload tiene licencia "],
            &[" undaload esta en la app store "],
            &[" esta undaload en la app store "],
            &[" undaload en la app store "],
        ],
        "Undaload es gratis, de código abierto y sin cuenta ni registro. No está en la App Store.",
    ),
    basta(
        &[
            &[" crear una cuenta "],
            &["^ hace falta cuenta "],
            &["^ hace falta una cuenta "],
            &["^ hace falta tener cuenta "],
            &["^ necesito cuenta "],
            &["^ necesito una cuenta "],
            &["^ necesito tener cuenta "],
            &["^ hay que registrarse "],
            &["^ tengo que registrarme "],
            &["^ se puede usar sin cuenta "],
            &[" cuenta ", " usar undaload "],
            &[" registrar", " usar undaload "],
            &[" registrar", " en undaload "],
        ],
        "No hace falta ninguna cuenta para usar Undaload. Solo la piden algunas webs de fuera, para lo suyo.",
    ),
    basta(
        &[
            &[" varios mac"],
            &[" dos mac"],
            &[" cambiar de mac "],
            &[" copia", " ajustes"],
            &[" otro mac ", " llev"],
            &[" otro mac ", " usar"],
            &[" otro mac ", " todo "],
            &[" otro mac ", " sincroni"],
            &[" otro mac ", " cuenta "],
            &[" otro mac ", " biblioteca"],
            &[" mac nuevo ", " llev"],
            &[" mac nuevo ", " pas"],
            &[" mac nuevo ", " undaload "],
            &[" mac nuevo ", " la app "],
            &[" copia de seguridad de undaload "],
            &[" copia de seguridad de la app "],
            &[" respaldo de undaload "],
            &[" respaldo ", " ajustes "],
        ],
        "En Ajustes, «Llevarte Undaload», «Guardar una copia» deja en un archivo los ajustes, las reglas, lo que se sigue, los \
         torrents y por dónde se iba en lo que se ve y se lee; en el otro Mac, «Traer una copia». No van las claves, ni las descargas directas y de eD2k, ni \
         las conversaciones, ni los propios archivos. Se puede tener en todos los Mac que se quiera.",
    ),
    basta(
        &[
            &[" copia de seguridad ", " biblioteca"],
            &[" copia de seguridad ", " disco"],
            &[" copia de seguridad ", " archivos"],
            &[" copia", " biblioteca ", " disco"],
            &[" respaldo ", " biblioteca"],
            &[" respaldo ", " disco"],
            &[" back up ", " library "],
            &[" backup ", " library "],
            &[" backup ", " drive "],
        ],
        "En Ajustes, «Tu Biblioteca, copiada en otro disco»: se elige el disco una vez y, al conectarlo, lo nuevo se copia solo. Queda \
         como archivos corrientes, y lo que se cambia o se borra se guarda allí en «Versiones anteriores». Tiene que ser otro disco. \
         Si pasan dos semanas sin conectarlo, la app lo avisa.",
    ),
    basta(
        &[
            &[" otros programas ", " instalar"],
            &[" instalar algo mas "],
            &[" necesito instalar "],
            &[" hace falta instalar "],
            &[" ffmpeg ", " instalar"],
            &[" ffmpeg ", " hace falta "],
            &[" ffmpeg ", " necesit"],
        ],
        "No hay que instalar nada aparte. Lo que hace falta para eD2k, para los vídeos de la web o para los juegos de Windows lo baja \
         y lo comprueba la app cuando se usa por primera vez, diciéndolo antes.",
    ),
    basta(
        &[
            &[" mis capturas "],
            &[" foto", " de", " video"],
            &[" captura del video "],
            &[" captura de un video "],
            &[" captura de la pelicula "],
            &[" captura de una pelicula "],
            &[" capturar ", " video"],
            &[" capturar ", " pelicula"],
            &[" guardar ", " fotograma"],
            &[" guardar ", " imagen del video "],
            &[" guardar ", " imagen de la pelicula "],
            &[" guardo ", " fotograma"],
            &[" guardo ", " imagen del video "],
            &[" guardo ", " imagen de la pelicula "],
            &[" copiar ", " fotograma"],
            &[" copiar ", " imagen del video "],
            &[" copiar ", " imagen de la pelicula "],
            &[" copio ", " fotograma"],
            &[" copio ", " imagen del video "],
            &[" copio ", " imagen de la pelicula "],
            &[" sacar ", " fotograma"],
            &[" sacar ", " imagen del video "],
            &[" sacar ", " imagen de la pelicula "],
            &[" saco ", " fotograma"],
            &[" saco ", " imagen del video "],
            &[" saco ", " imagen de la pelicula "],
        ],
        "Viendo un vídeo, C copia la imagen y ⇧C la guarda en la carpeta Undaload de Imágenes. También están en el botón derecho. T \
         copia el texto que se lea en ella.",
    ),
    basta(
        &[
            &[" encima ", " ventana"],
            &[" siempre visible "],
            &[" siempre encima"],
            &[" picture in picture "],
            &[" ventana flotante "],
            &[" mientras trabajo ", " el video "],
            &[" mientras trabajo ", " la pelicula "],
            &[" mientras trabajo ", " un video "],
            &[" en pequeno ", " el video "],
            &[" en pequeno ", " la pelicula "],
            &[" en pequeno ", " un video "],
        ],
        "P, o «Ventana flotante», lo saca a una ventana pequeña que se queda encima de todo, también de la pantalla completa de otras \
         apps y en todos los escritorios.",
    ),
    basta(
        &[
            &[" no se oye", " hablan"],
            &[" oyen mal", " voces"],
            &[" hablan muy bajo"],
            &[" se oye", " poco"],
            &[" dialogos ", " bajos "],
            &[" dialogo ", " bajo "],
            &[" voces ", " bajas "],
            &[" voz ", " muy baja "],
            &[" musica tapa "],
        ],
        "En el botón derecho del vídeo está «Voces más claras», que sube lo que se dice sobre lo demás, y «Volumen parejo, para la \
         noche». El volumen pasa del 100 %, hasta el 200 %, con la flecha arriba.",
    ),
    basta(
        &[
            &[" desincroniz"],
            &[" sonido", " imagen", " van"],
            &[" sonido", " retras"],
            &[" sonido", " adelant"],
            &[" sonido", " por delante "],
            &[" sonido", " por detras "],
            &[" audio", " retras"],
            &[" va atrasad"],
            &[" labios ", " sonido "],
            &[" labios ", " audio "],
            &[" labios ", " voz "],
            &[" labios ", " voces "],
        ],
        "Con G se adelanta el sonido y con H se retrasa, y con ⇧ se afina. Se queda guardado para esa salida de sonido, como unos \
         auriculares Bluetooth. Los subtítulos se mueven aparte: Z los adelanta y X los retrasa.",
    ),
    basta(
        &[
            &[" oscur", " video"],
            &[" brillo", " video"],
            &[" muy clar", " se ve"],
            &[" se ve ", " muy oscur"],
            &[" se ven ", " muy oscur"],
            &[" se ve ", " demasiado oscur"],
            &[" se ven ", " demasiado oscur"],
            &[" se ve oscur"],
            &[" se ven oscur"],
        ],
        "Se aclara viéndolo: V abre «Imagen…», con luz, color, forma y giro. Vale para esa obra y se guarda. Eso lo cambia ella \
         mirando la pantalla: cuéntaselo así, que no es una avería que haya que buscar.",
    ),
    cosa(
        &[
            &[" subtitulo", " no sal"],
            &[" subtitulo", " no aparec"],
            &[" subtitulo", " raro"],
            &[" subtitulo", " simbolo"],
            &[" subtitulo", " grande"],
            &[" subtitulo", " pequen"],
            &[" subtitulo", " arriba"],
            &[" subtitulo", " letra"],
            &[" subtitulo", " pon"],
        ],
        LOS_SUBTITULOS,
    ),
    basta(
        &[
            &[" siguiente capitulo ", " paso "],
            &[" siguiente capitulo ", " pasar "],
            &[" siguiente capitulo ", " pone "],
            &[" siguiente capitulo ", " salt"],
            &[" siguiente capitulo ", " solo "],
            &[" siguiente capitulo ", " sola "],
            &[" siguiente episodio ", " paso "],
            &[" siguiente episodio ", " pasar "],
            &[" siguiente episodio ", " pone "],
            &[" siguiente episodio ", " salt"],
            &[" siguiente episodio ", " solo "],
            &[" siguiente episodio ", " sola "],
            &[" pone solo el siguiente "],
            &[" sigue solo con el siguiente "],
            &[" capitulos seguidos ", " pone "],
            &[" episodios seguidos ", " pone "],
        ],
        "Al acabar un episodio ofrece el siguiente y sigue solo; N lo pasa ya. Q enseña lo que viene después y deja ordenarlo. E salta \
         la cabecera, el resumen o los créditos.",
    ),
    basta(
        &[
            &[" dolby", " tengo que "],
            &[" dolby", " tocar "],
            &[" dolby", " app "],
            &[" dolby", " mac "],
            &[" dolby", " se oye"],
            &[" dolby", " suena"],
            &[" dolby", " receptor"],
            &[" dolby", " amplificador"],
            &[" dolby", " altavoces"],
            &[" dolby", " reproduc"],
            &[" dolby", " soport"],
            &[" dolby", " funciona"],
            &[" dolby", " reconoc"],
            &[" dts ", " tengo que "],
            &[" dts ", " tocar "],
            &[" dts ", " app "],
            &[" dts ", " mac "],
            &[" dts ", " se oye"],
            &[" dts ", " suena"],
            &[" dts ", " receptor"],
            &[" dts ", " amplificador"],
            &[" dts ", " altavoces"],
            &[" dts ", " reproduc"],
            &[" dts ", " soport"],
            &[" dts ", " funciona"],
            &[" dts ", " reconoc"],
            &[" atmos ", " tengo que "],
            &[" atmos ", " tocar "],
            &[" atmos ", " app "],
            &[" atmos ", " mac "],
            &[" atmos ", " se oye"],
            &[" atmos ", " suena"],
            &[" atmos ", " receptor"],
            &[" atmos ", " amplificador"],
            &[" atmos ", " altavoces"],
            &[" atmos ", " reproduc"],
            &[" atmos ", " soport"],
            &[" atmos ", " funciona"],
            &[" atmos ", " reconoc"],
            &[" sonido envolvente ", " tengo que "],
            &[" sonido envolvente ", " tocar "],
            &[" sonido envolvente ", " app "],
            &[" sonido envolvente ", " mac "],
            &[" sonido envolvente ", " se oye"],
            &[" sonido envolvente ", " suena"],
            &[" sonido envolvente ", " receptor"],
            &[" sonido envolvente ", " amplificador"],
            &[" sonido envolvente ", " altavoces"],
            &[" sonido envolvente ", " reproduc"],
            &[" sonido envolvente ", " soport"],
            &[" sonido envolvente ", " funciona"],
            &[" sonido envolvente ", " reconoc"],
            &[" y dolby "],
            &[" y el dolby "],
            &[" y dts "],
        ],
        "El reproductor abre él mismo Dolby y DTS y los saca por la salida que esté puesta. Con un amplificador que los entienda está, \
         en el sonido del reproductor, «Directo al amplificador, sin tocarlo»: se lo da como viene en el archivo, y entonces el \
         volumen y las voces más claras los pone él. Qué sonido trae se ve con I, en los datos técnicos.",
    ),
    cosa(
        &[
            &[" no ", " aparec", " biblioteca"],
            &[" no sal", " biblioteca"],
            &[" biblioteca", " vaci"],
            &[" falta", " biblioteca"],
            &[" no veo", " biblioteca"],
        ],
        "En la Biblioteca sale lo que hay en la carpeta de descargas y en las que se añaden en ella. Lo recién llegado espera a pasar el \
         análisis. No salen lo que está sin terminar, lo de adultos si está tapado, ni muestras y archivos sueltos de una descarga. Si \
         es de otro sitio del Mac, se suelta en la ventana y se elige guardarlo. Mira tú con que_tengo si está.",
    ),
    basta(
        &[
            &[" kodi", " biblioteca"],
            &[" servidor de casa"],
            &[" mi plex "],
            &[" mi jellyfin "],
            &[" mi emby "],
            &[" plex ", " la app "],
            &[" plex ", " conect"],
            &[" plex ", " anad"],
            &[" plex ", " no sale "],
            &[" plex ", " no aparec"],
            &[" jellyfin ", " la app "],
            &[" jellyfin ", " conect"],
            &[" jellyfin ", " anad"],
            &[" jellyfin ", " no sale "],
            &[" jellyfin ", " no aparec"],
            &[" emby ", " la app "],
            &[" emby ", " conect"],
            &[" emby ", " anad"],
            &[" emby ", " no sale "],
            &[" emby ", " no aparec"],
        ],
        "Un Jellyfin o un Emby de casa no sale solo: lo añade ella en Ajustes, «Tu Jellyfin o tu Emby», con su dirección y su clave. Tú no \
         puedes, ni con traer: cuéntaselo y no te ofrezcas. Luego sus películas se ven en la Biblioteca sin copiarlas. Plex, no; pero la app puede \
         ordenar los archivos como los quieren Plex y Jellyfin.",
    ),
    cosa(
        &[
            &[" libro", " en el ipad "],
            &[" libro", " en mi ipad "],
            &[" libro", " en el iphone "],
            &[" libro", " en mi iphone "],
            &[" libro", " en el movil "],
            &[" libro", " en mi movil "],
            &[" libro", " en la tableta "],
            &[" libro", " en mi tableta "],
            &[" leer ", " en el ipad "],
            &[" leer ", " en mi ipad "],
            &[" leer ", " en el iphone "],
            &[" leer ", " en mi iphone "],
            &[" leer ", " en el movil "],
            &[" leer ", " en mi movil "],
            &[" leer ", " en la tableta "],
            &[" leer ", " en mi tableta "],
            &[" leo ", " en el ipad "],
            &[" leo ", " en mi ipad "],
            &[" leo ", " en el iphone "],
            &[" leo ", " en mi iphone "],
            &[" leo ", " en el movil "],
            &[" leo ", " en mi movil "],
            &[" leo ", " en la tableta "],
            &[" leo ", " en mi tableta "],
        ],
        "Los libros de la Biblioteca se leen en otro aparato de casa con una app que entienda catálogos OPDS, como KOReader o Moon+ \
         Reader. En Compartir, «Desde el móvil», están la dirección y la contraseña del catálogo, y se acepta en el Mac. También se \
         le puede mandar uno con LocalSend o AirDrop. No hay nada que mirar antes.",
    ),
    hace(
        &[
            &[" lector electronico"],
            &[" ebook", " pas"],
            &[" al lector "],
            &[" kindle ", " libro"],
            &[" kindle ", " pas"],
            &[" kindle ", " conect"],
            &[" kindle ", " envi"],
            &[" kindle ", " mand"],
            &[" kindle ", " no "],
            &[" kindle ", " epub "],
            &[" kindle ", " met"],
            &[" kobo ", " libro"],
            &[" kobo ", " pas"],
            &[" kobo ", " conect"],
            &[" kobo ", " envi"],
            &[" kobo ", " mand"],
            &[" kobo ", " no "],
            &[" kobo ", " epub "],
            &[" kobo ", " met"],
        ],
        "Con el lector enchufado por cable, un libro se le pasa desde la Biblioteca: con_varias, al_lector. A un Kindle va en MOBI y a \
         un Kobo en KEPUB, sin tocar el original. Los Kindle de 2024 en adelante y los Scribe no salen en el Mac ni se \
         les puede pasar nada desde aquí, por mucho que se cambie de cable: si no sale, lo primero es saber cuál es. Por correo no \
         los manda.",
    ),
    hace(
        &[
            &[" convert", " epub"],
            &[" pasar", " epub"],
            &[" convert", " mobi"],
            &[" convert", " libro"],
            &[" que formatos", " libro"],
            &[" a epub "],
            &[" a mobi "],
        ],
        "Un libro se pasa a EPUB, a MOBI o a KEPUB en una copia: con_una_descarga, pasar_a_epub. Lee EPUB, FB2, MOBI, AZW3, RTF, Word y \
         PDF. De un PDF solo pasa el texto, sin sus dibujos, y puede quedar peor que el original: con uno escaneado no se puede. Si \
         tiene protección, no se toca.",
    ),
    hace(
        &[
            &[" convert", " video"],
            &[" convert", " pelicula"],
            &[" convert", " mp4"],
            &[" a mp4"],
            &[" formato", " tele"],
        ],
        "Hace una copia en MP4 para la tele, para el móvil o para el Mac: hacer, con convertir_tele, convertir_movil o convertir_mac. El \
         original no se toca.",
    ),
    cosa(
        &[
            &[" como ", " organiza", " bibliotec"],
            &[" mis propias carpetas "],
            &[" como ordena", " bibliotec"],
            &[" se ordena", " bibliotec"],
        ],
        "La Biblioteca no cambia de sitio los archivos por su cuenta. Si se pide, propone carpetas por serie, temporada, autor o clase, \
         enseña antes cómo quedaría y se puede deshacer: biblioteca, ordenar.",
    ),
    basta(
        &[
            &[" disco de red"],
            &[" disco externo", " biblioteca"],
            &[" disco externo", " guard"],
            &[" carpeta de red"],
            &[" nas ", " biblioteca"],
            &[" nas ", " descarg"],
            &[" nas ", " guard"],
            &[" nas ", " carpeta"],
            &[" mi nas "],
        ],
        "La carpeta de descargas y las de la Biblioteca pueden estar en un disco externo o de la red. Si no está enchufado, no baja a otro \
         sitio: espera y lo dice.",
    ),
    cosa(
        &[
            &[" no tiene permiso "],
            &[" no tengo permiso "],
            &[" permiso", " para una carpeta "],
            &[" acceso a la carpeta "],
            &[" no puede leer ", " carpeta"],
            &[" no puede leer ", " disco "],
            &[" permiso denegado "],
            &[" acceso denegado ", " carpeta"],
        ],
        "Si macOS no la deja leer o escribir en una carpeta, se arregla en Ajustes del Sistema, Privacidad y seguridad: ajustes_del_mac, \
         privacidad, le abre ese sitio.",
    ),
    basta(
        &[
            &[" por donde iba", " otro"],
            &[" seguir leyendo", " otro"],
            &[" sincroniza", " por donde "],
            &[" sincroniza", " biblioteca "],
            &[" sincroniza", " progreso "],
            &[" sincroniza", " otro mac "],
            &[" sincroniza", " otro aparato "],
            &[" sincroniza", " mis aparatos "],
        ],
        "Por dónde se iba no se sincroniza solo entre aparatos. Con un Jellyfin o un Emby de casa, lo visto consta en los dos sitios. A \
         otro Mac se lleva con «Guardar una copia».",
    ),
    basta(
        &[
            &[" letra", " libro"],
            &[" margen", " libro"],
            &[" fondo", " leer"],
            &[" letra", " leer"],
            &[" letra", " grande", " epub"],
            &[" interlineado"],
            &[" sangria ", " parrafo"],
            &[" sangria ", " libro"],
        ],
        "Con el libro abierto, el botón de la letra cambia el tipo, el tamaño, los márgenes, el espacio entre renglones y el fondo, y se \
         queda así para los demás libros.",
    ),
    cosa(
        &[
            &[" juego", " no arranca"],
            &[" juego", " no abre"],
            &[" mast "],
            &[" juegos de windows ", " puedo "],
            &[" juegos de windows ", " puede "],
            &[" juegos de windows ", " hace falta "],
            &[" juegos de windows ", " necesit"],
            &[" juegos de windows ", " va a funcionar "],
            &[" juegos de windows ", " funciona"],
            &[" juegos de windows ", " va bien "],
            &[" juegos de windows ", " van "],
            &[" juegos de windows ", " abr"],
            &[" juegos de windows ", " arranc"],
            &[" juego de windows ", " puedo "],
            &[" juego de windows ", " puede "],
            &[" juego de windows ", " hace falta "],
            &[" juego de windows ", " necesit"],
            &[" juego de windows ", " va a funcionar "],
            &[" juego de windows ", " funciona"],
            &[" juego de windows ", " va bien "],
            &[" juego de windows ", " van "],
            &[" juego de windows ", " abr"],
            &[" juego de windows ", " arranc"],
            &[" wine ", " juego"],
            &[" wine ", " hace falta "],
            &[" wine ", " necesit"],
            &[" crossover ", " juego"],
            &[" crossover ", " hace falta "],
            &[" crossover ", " necesit"],
        ],
        "Los juegos de Windows los abre Mast, un programa aparte y gratuito que la app baja y pone al día. No van todos: para mirar qué le \
         pasa a uno y arreglarlo está juego_de_windows, con como_va y reparar.",
    ),
    basta(
        &[
            &[" mis partidas "],
            &[" partidas guardadas "],
            &[" donde ", " partida", " guard"],
        ],
        "Cada juego de Windows tiene su carpeta con sus partidas dentro: al quitarlo se van con él, salvo que se marque guardarlas antes \
         en la carpeta de Juegos, que se ofrece ahí mismo. En los clásicos las guarda ScummVM, y se quedan aunque se quite el juego.",
    ),
    cosa(
        &[
            &[" scummvm"],
            &[" van con un emulador "],
            &[" juegos antiguos ", " van "],
            &[" juegos antiguos ", " funciona"],
            &[" juegos antiguos ", " puedo "],
            &[" juegos antiguos ", " se abren "],
            &[" juegos clasicos ", " van "],
            &[" juegos clasicos ", " funciona"],
            &[" juegos clasicos ", " puedo "],
            &[" juegos clasicos ", " se abren "],
            &[" aventuras graficas ", " van "],
            &[" aventuras graficas ", " funciona"],
            &[" aventuras graficas ", " puedo "],
            &[" aventuras graficas ", " se abren "],
        ],
        "Los juegos clásicos que admite ScummVM se abren desde la app, que instala ScummVM la primera vez. No es un emulador de \
         consolas: rehace el programa de cada juego. De la música de consolas antiguas sí toca los archivos.",
    ),
    basta(
        &[
            &[" no ", " sal", " otro ordenador "],
            &[" no ", " aparec", " otro ordenador "],
            &[" no ", " ve", " otro ordenador "],
            &[" no ", " sal", " otro mac "],
            &[" no ", " aparec", " otro mac "],
        ],
        "El otro aparato sale solo cuando tiene abiertos Undaload o LocalSend y está en la misma red. No sale si uno va por la wifi de \
         invitados, por una VPN o por datos, o si el otro no deja que lo vean. Cuéntaselo antes de mirar nada: lo que falla casi \
         siempre está en el otro aparato.",
    ),
    hace(
        &[
            &[" localsend"],
            &[" pas", " archivo", " otro"],
            &[" pas", " foto", " iphone"],
            &[" pas", " foto", " movil"],
            &[" transferir", " movil"],
            &[" transferir", " iphone"],
            &[" compartir", " telefono"],
            &[" compartir", " ipad"],
            &[" compartir", " iphone"],
            &[" send", " file"],
            &[" send", " iphone"],
            &[" mandar", " archivo"],
            &[" mando", " archivo", " otro mac "],
            &[" enviar", " archivo"],
            &[" compartir", " alguien"],
            &[" compartir", " carpeta"],
            &[" compartir", " amigo"],
            &[" compartir una "],
        ],
        "En casa, por la misma red, se mandan archivos a otro Mac con Undaload o a cualquier aparato con LocalSend, cifrados y sin pasar por \
         Internet. A quien no tiene Undaload, esté donde esté, se le da un enlace que abre en su navegador: con_una_descarga, \
         mandar_por_enlace. Para alguien de fuera también se comparte una carpeta con invitación, por Tor, y quien la recibe necesita Undaload; o «Con \
         cualquiera», que da un enlace de torrent. Lo elige y lo manda ella: con compartir se le abre el cuadro. Entre aparatos de Apple \
         que estén cerca, AirDrop ya viene en el Mac y no hay que instalar nada.",
    ),
    basta(
        &[
            &[" asistente ", " sin internet "],
            &[" asistente ", " offline "],
            &[" asistente", " internet"],
            &[" ves ", " internet"],
            &["^ funciona sin internet "],
            &["^ funcionas sin internet "],
            &[" undaload funciona sin internet "],
            &[" funciona undaload sin internet "],
            &[" la app funciona sin internet "],
            &[" funciona la app sin internet "],
            &[" modelo ", " sin internet "],
        ],
        "El modelo de Undine está en este Mac y piensa sin Internet. Buscar y descargar sí la necesitan.",
    ),
    basta(
        &[
            &[" conversaciones", " ve"],
            &[" lees ", " mis "],
            &[" lo que te escribo"],
            &[" lo que escribo"],
            &[" alguien", " ve ", " que "],
            &[" mi privacidad "],
            &[" privacidad de undaload "],
            &[" privacidad ", " la app "],
            &[" me espia"],
            &[" nos espia"],
            &[" undaload espia "],
            &[" haces con mis datos "],
            &[" hace undaload con mis datos "],
            &[" es seguro undaload "],
            &[" undaload es seguro $"],
            &[" undaload es segura $"],
            &[" es seguro usar undaload "],
            &[" es segura undaload "],
            &[" es segura la app "],
            &[" es seguro usar la app "],
        ],
        "Con el modelo de la app, lo que se le escribe no sale de este Mac, y las conversaciones se guardan solo aquí. Al buscar, las \
         fuentes reciben lo que se busca. En un torrent, los demás ven la dirección de Internet, salvo con una VPN elegida en Ajustes. Con la \
         búsqueda privada no se guarda nada.",
    ),
    basta(
        &[
            &[" cargar un modelo "],
            &[" cargar el modelo "],
            &[" cargando el modelo"],
            &[" tarda", " contestar"],
            &[" memoria", " asistente"],
            &[" ocupa", " asistente"],
            &[" tarda", " primera vez"],
        ],
        "La primera vez que se usa en un rato, el modelo se carga en memoria y tarda unos segundos más. Si lleva tiempo sin usarse, la suelta.",
    ),
    cosa(
        &[
            &[" analiza", " descarg"],
            &[" es seguro", " abrir"],
            &[" es seguro", " descarg"],
            &[" es seguro", " baj"],
            &[" antivirus ", " necesit"],
            &[" antivirus ", " hace falta "],
            &[" antivirus ", " la app "],
            &[" antivirus ", " llev"],
            &[" antivirus ", " tien"],
        ],
        "Todo lo que llega se analiza antes de poder abrirse. Lo peligroso se aparta y se dice por qué: con explicar_analisis se cuenta. \
         Ningún análisis es infalible.",
    ),
    cosa(
        &[
            &[" dejar de compartir"],
            &[" cuanto", " comparte"],
            &[" deje de subir "],
            &[" que es el ratio "],
            &[" mi ratio "],
            &[" ratio ", " torrent"],
            &[" ratio ", " compart"],
            &[" dejar de sembrar "],
            &[" dejo de sembrar "],
            &[" sigo sembrando "],
            &[" sigo compartiendo "],
            &[" sigue compartiendo "],
            &[" estoy compartiendo "],
            &[" limit", " subida"],
            &[" velocidad de subida "],
        ],
        "Un torrent se comparte mientras baja y después, hasta lo que se haya elegido: ajuste, cuanto_se_comparte, y \
         dejar_de_compartir_a_las_veces o _a_los_dias. De uno solo se deja con dejar_de_compartir, sin borrar nada.",
    ),
    basta(
        &[
            &[" rastreador", " torrent"],
            &[" rastreador", " respond"],
            &[" rastreador", " contest"],
            &[" rastreador", " anad"],
            &[" rastreador", " funciona"],
            &[" tracker", " torrent"],
            &[" tracker", " respond"],
            &[" tracker", " contest"],
            &[" tracker", " anad"],
            &[" tracker", " funciona"],
        ],
        "Con un rastreador que conteste basta. A los demás se les sigue preguntando solo, y a los torrents que no son privados la app \
         les añade una lista de rastreadores públicos que se renueva cada día y se apaga en Ajustes.",
    ),
    basta(
        &[
            &[" amule", " a la vez "],
            &[" emule", " a la vez "],
            &[" amule", " abierto"],
            &[" emule", " abierto"],
        ],
        "Undaload lleva su propio eD2k y no necesita aMule. Se pueden tener los dos abiertos, salvo que se haya traído la identidad del \
         otro: entonces el de la app se aparta y vuelve al cerrarse el otro.",
    ),
    basta(
        &[
            &[" nombre ", " demasiado largo "],
            &[" nombre del archivo ", " largo "],
            &[" nombres ", " demasiado largos "],
            &[" nombre", " cortad"],
            &[" nombre", " recort"],
        ],
        "La app recorta sola los nombres que no caben en el disco, sin tocar la extensión: no hay que hacer nada. Si \
         quiere otro nombre para algo suyo, que diga cuál y cómo.",
    ),
    cosa(
        &[
            &[" por hardware"],
            &[" chip de video "],
            &[" tarjeta grafica ", " video"],
            &["^ usa la tarjeta grafica "],
            &[" aceleracion por hardware "],
            &[" aceleracion de video "],
        ],
        "Los vídeos los abre el chip de vídeo del Mac siempre que puede, y si no, el procesador. Con I se ve cuál. Si uno se ve mal, \
         que_falla dice si conviene cambiarlo.",
    ),
    ya_lo_hace(
        &[
            &[" cbr "],
            &[" cbz "],
            &[" manga", " le"],
            &["漫画"],
            &[" comic ", " abr"],
            &[" comic ", " lee"],
            &[" comic ", " leo "],
            &[" comic ", " lector"],
            &[" comic ", " organiz"],
            &[" comic ", " orden"],
            &[" comic ", " portadas "],
            &[" comic ", " cbr "],
            &[" comic ", " cbz "],
            &[" comic ", " program"],
            &[" comic ", " formato"],
            &[" comics ", " abr"],
            &[" comics ", " lee"],
            &[" comics ", " leo "],
            &[" comics ", " lector"],
            &[" comics ", " organiz"],
            &[" comics ", " orden"],
            &[" comics ", " portadas "],
            &[" comics ", " cbr "],
            &[" comics ", " cbz "],
            &[" comics ", " program"],
            &[" comics ", " formato"],
        ],
        "Undaload abre cómics CBZ, CBR, CB7 y CBT y carpetas de páginas, a una o dos páginas y también de derecha a izquierda, recuerda \
         por dónde se iba y los pone por series en la Biblioteca. Uno que ya tenga se suelta en la ventana. No hace falta otro \
         programa.",
    ),
    ya_lo_hace(
        &[
            &[" epub ", " abr"],
            &[" epub ", " lee"],
            &[" epub ", " lector"],
            &[" epub ", " read"],
            &[" libro", " electronico"],
            &["epub", "电子书"],
            &[" ebook ", " abr"],
            &[" ebook ", " lee"],
            &[" ebook ", " leo "],
            &[" ebook ", " lector"],
            &[" ebook ", " organiz"],
            &[" ebook ", " orden"],
            &[" ebook ", " bibliotec"],
            &[" ebook ", " program"],
            &[" ebooks ", " abr"],
            &[" ebooks ", " lee"],
            &[" ebooks ", " leo "],
            &[" ebooks ", " lector"],
            &[" ebooks ", " organiz"],
            &[" ebooks ", " orden"],
            &[" ebooks ", " bibliotec"],
            &[" ebooks ", " program"],
        ],
        "Undaload abre libros EPUB, MOBI, AZW3, FB2 y PDF sin protección: cambia la letra, subraya, recuerda por dónde se iba y los pone \
         por autor y serie en la Biblioteca. Uno que ya tenga se suelta en la ventana. Libros, que viene con el Mac, también abre EPUB \
         y PDF. No hace falta otro programa.",
    ),
    hace(
        &[
            &[" rar "],
            &[" 7z "],
            &[" descomprim"],
            &[" comprimido"],
            &["解压"],
        ],
        "Undaload descomprime ZIP, RAR, 7Z, TAR y otros, también en varios trozos: hacer, descomprimir. Uno que ya tenga se \
         suelta en la ventana, y si lleva contraseña la escribe ahí, no a ti. Los ZIP los abre también el Mac con dos \
         pulsaciones. No hace falta otro programa.",
    ),
    basta(
        &[
            &[" perdido", " ajustes"],
            &[" pierd", " ajustes"],
            &[" se borran", " ajustes"],
            &[" ajustes", " danad"],
        ],
        "Los ajustes se guardan solos al cambiarlos, con una copia del anterior. Si el archivo se daña, la app vuelve a los de antes del \
         último cambio; si tampoco valen, a los de fábrica, y deja en pausa las descargas por si se usaba una VPN. Las dos cosas las \
         avisa al abrirse. Si pasa cada vez, puede que algo de fuera cambie su carpeta de Biblioteca/Application Support, como un \
         programa de limpieza: no se sabe, y no lo des por seguro. No repases los ajustes uno a uno: pregúntale cuál echa en falta, y ese \
         se lo pones tú cuando lo diga.",
    ),
    basta(
        &[
            &[" donde ", " fallo", " cuento "],
            &[" donde ", " fallo", " cuenta "],
            &[" donde ", " fallo", " aviso "],
            &[" como ", " fallo", " informo "],
            &[" encontrado un fallo "],
            &[" encontrado un error "],
            &[" donde ", " reporto"],
        ],
        "La app no tiene ningún sitio para mandar un fallo a quien la hace, ni lo manda sola: no le digas que contártelo a ti les llega. \
         Lo que sí puedes es arreglarlo aquí: que te diga qué pasa y lo miras.",
    ),
    basta(
        &[&[" copi", " subtitulo"], &[" copi", " texto", " video"]],
        "Viendo un vídeo, T copia el texto que se lea en la imagen, también el de los subtítulos que van pintados en ella.",
    ),
    basta(
        &[
            &[" apaga", " pantalla", " v"],
            &[" se duerme", " v"],
            &[" salvapantallas ", " salt"],
            &[" salvapantallas ", " viendo "],
            &[" salvapantallas ", " veo "],
            &[" salvapantallas ", " el video "],
        ],
        "Mientras se ve un vídeo en el Mac no se apaga la pantalla. En pausa, o con solo música, sí.",
    ),
];

/// Con esto manda hacer algo: entonces se hace, y lo que sepa la app de ello estorba.
const MANDA: &[&str] = &[
    " arregl",
    " haz ",
    " hazlo ",
    " pon ",
    " ponla",
    " ponlo",
    " ponme ",
    " ponle",
    " abre",
    " baja ",
    " bajame ",
    " bajala ",
    " bajalo ",
    " busca ",
    " buscame ",
    " descarga ",
    " descargame ",
    " organiza ",
    " ordena ",
    " crea ",
    " guarda ",
    " guardame ",
    " quita ",
    " quitalo ",
    " tira ",
    " borra ",
    " convierte ",
    " conviertel",
    " descomprime ",
    " descomprimel",
    " extrae ",
    " ordena ",
    " ordenal",
    " pasa ",
    " pasal",
    " pasame ",
    " manda ",
    " mandal",
    " envia ",
    " enviale",
    " enviala",
    " envialo",
    " comparte ",
    " encargate ",
];

/// Lo que se dice antes de preguntar. A «Stardew, ¿es gratis?» no se le quita nada: ahí pregunta por el juego.
const ANTES_DE_PREGUNTAR: &[&str] = &[
    " oye",
    " hola",
    " buenas",
    " perdona",
    " perdon",
    " por cierto",
    " dime",
    " una pregunta",
    " una duda",
    " una cosa",
    " queria saber una cosa",
    " antes de seguir",
    " antes de nada",
    " y",
    " pues",
    " undaload",
];

/// Una pregunta sin sus signos: «que es undaload», «hay que pagar».
const EMPIEZA_PREGUNTANDO: &[&str] = &[
    " que ",
    " como ",
    " cual ",
    " cuando ",
    " cuanto ",
    " donde ",
    " por que ",
    " quien ",
    " puedo ",
    " puedes ",
    " se puede ",
    " hay ",
    " es gratis ",
    " tengo que ",
    " hace falta ",
    " necesito ",
    " undaload ",
];
/// Cuenta algo que le pasa.
const SE_QUEJA: &[&str] = &[
    " no ",
    " me ",
    " muy ",
    " demasiado ",
    " va ",
    " van ",
    " he ",
    " ha ",
    " han ",
];

/// Busca con qué hacer algo: «necesito una app de notas», «¿qué programa une dos PDF?». No pregunta por Undaload, y casi
/// todo lo que se sabe de ella le estorba.
fn busca_con_que(dicho: &str, peticion: &str) -> bool {
    const EMPIEZA: &[&str] = &[
        " necesito ",
        " busco ",
        " quiero ",
        " buscaba ",
        " querria ",
    ];
    const DE_QUE: &[&str] = &[
        " que programa",
        " que app ",
        " que apps ",
        " que aplicacion",
        " que uso ",
        " que lector ",
        " que editor ",
        " con que ",
        " hay algun programa",
        " hay alguna app",
        " hay alguna aplicacion",
        " i need ",
        " i want ",
        " looking for ",
        " what app",
        " which app",
        " what can i use ",
    ];
    const EN_CHINO: &[&str] = &["我需要", "我想", "什么软件", "什么应用"];
    // «¿Con qué tecla…?» pregunta por la app.
    if dicho.contains(" que tecla ") {
        return false;
    }
    // «¿Qué programa edita vídeo con Undaload?» busca otro; «necesito saber si Undaload es gratis», no.
    let la_nombra = dicho.contains(" undaload ");
    !la_nombra && !peticion.contains('?') && EMPIEZA.iter().any(|e| dicho.starts_with(e))
        || DE_QUE.iter().any(|q| dicho.contains(q))
        || EN_CHINO.iter().any(|q| peticion.contains(q))
}

/// Pide con qué hacerlo, y no solo cómo se hace.
pub(crate) fn pide_con_que(peticion: &str) -> bool {
    busca_con_que(&juntas(&palabras(peticion)), peticion)
}

/// Cuenta algo que tiene que hacer con el ordenador, sin nombrar con qué: «necesito llevar las cuentas de mi casa», «¿cómo
/// edito varias pistas de audio?». Buscado con esas palabras no sale nada que sirva.
pub(crate) fn cuenta_para_que(peticion: &str) -> bool {
    /// Con menos es un nombre: «busco vlc».
    const CORTA: usize = 4;
    /// Lo que se ve, se oye o se baja es una búsqueda.
    const DE_VER: &[&str] = &[
        " ver ",
        " escuchar ",
        " oir ",
        " jugar ",
        " bajar",
        " descargar",
        " llamad",
        " instalar",
        " saber ",
        " entender ",
        " hablar",
        " ayuda ",
        " que me expliq",
        " que me dig",
        " que me cuent",
        " watch ",
        " listen ",
        " download",
        " called ",
        "看电影",
        "下载",
    ];
    let suyas = palabras(peticion);
    let dicho = juntas(&suyas);
    let chino = peticion
        .chars()
        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    // Un nombre propio en medio es lo que busca. «PDF» o «Mac» no lo son.
    let nombra = peticion.split_whitespace().skip(1).any(|p| {
        let p = p.trim_matches(|c: char| !c.is_alphanumeric());
        let mut letras = p.chars();
        letras.next().is_some_and(char::is_uppercase)
            && letras.clone().next().is_some()
            && letras.all(char::is_lowercase)
            && ![
                "Mac", "Finder", "Windows", "Android", "Markdown", "Apple", "Internet",
            ]
            .contains(&p)
    });
    let como = ["como ", "how "].iter().any(|c| dicho[1..].starts_with(c));
    (chino || suyas.len() >= CORTA)
        && !nombra
        && (como || busca_con_que(&dicho, peticion))
        && !DE_VER
            .iter()
            .any(|v| dicho.contains(v) || peticion.contains(v))
}

/// Lo que se sabe de lo que pregunta, lo que más habla de ello delante. Nada, si no va de la app o si manda hacer algo.
fn lo_suyo(peticion: &str) -> Vec<&'static Cosa> {
    /// Más largo que esto cuenta un caso suyo, y hay que mirarlo.
    const LARGA: usize = 24;
    let suyas = palabras(peticion);
    let dicho = juntas(&suyas);
    let pregunta = peticion.contains('?');
    // «No me abre» se queja; no manda abrir nada.
    let manda = [" me abre ", " se abre ", " no abre "]
        .iter()
        .fold(dicho.clone(), |d, q| d.replace(q, " "));
    if suyas.len() > LARGA || !pregunta && MANDA.iter().any(|m| manda.contains(m)) {
        return Vec::new();
    }
    let con_que = busca_con_que(&dicho, peticion);
    // Lo que hace la app se le cuenta a quien pregunta o busca con qué hacerlo, y no a quien manda algo con ello o escribe un
    // título: «little nemo comic strip», «mejor en CBZ».
    let se_queja = [" no sale ", " no salen ", " no aparec", " quedado mal "]
        .iter()
        .any(|q| dicho.contains(q));
    let quiere_saber = con_que || pregunta || peticion.contains('？') || se_queja;
    let mut empieza = dicho.as_str();
    while let Some(resto) = ANTES_DE_PREGUNTAR.iter().find_map(|a| {
        empieza
            .strip_prefix(a)
            .filter(|r| r.len() > 1 && r.starts_with(' '))
    }) {
        empieza = resto;
    }
    // Lo que no pregunta ni se queja puede ser un título: «El espía que surgió del frío», «Maratón de la muerte».
    let habla = pregunta
        || peticion.contains('？')
        || se_queja
        || EMPIEZA_PREGUNTANDO.iter().any(|e| empieza.starts_with(e))
        || SE_QUEJA.iter().any(|q| dicho.contains(q));
    // Con «^» delante, tiene que empezar así; con «$» detrás, acabar.
    let lleva = |t: &str| match (t.strip_prefix('^'), t.strip_suffix('$')) {
        (Some(t), _) => empieza.starts_with(t),
        (_, Some(t)) => dicho.ends_with(t),
        _ => dicho.contains(t),
    };
    let mut hay: Vec<(usize, usize)> = COSAS
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            if c.sirve {
                quiere_saber
            } else {
                habla && !con_que
            }
        })
        .filter_map(|(i, c)| {
            let bien = c.si.iter().filter(|si| si.iter().all(|t| lleva(t)));
            let nota = bien.map(|si| si.iter().map(|t| t.trim().len()).sum::<usize>());
            Some((nota.max()?, i))
        })
        .collect();
    // La que casa con más letras habla más de ello. A igualdad, por orden.
    hay.sort_by_key(|(nota, i)| (std::cmp::Reverse(*nota), *i));
    hay.truncate(CUANTAS);
    hay.into_iter().map(|(_, i)| &COSAS[i]).collect()
}

/// ¿Queda contestada con lo que dice [`de_la_app`]? Entonces no hacen falta las herramientas.
#[must_use]
pub fn basta_con_contarlo(peticion: &str) -> bool {
    if crate::camino::pide_algo_mas(peticion) {
        return false;
    }
    let suyo = lo_suyo(peticion);
    // La primera es de lo que va; las demás, de lo que quizá.
    // Y a «¿qué programa abre un RAR?» se le dice cuál, sin ponerse a descomprimir lo que tenga.
    let cual = peticion.contains(['?', '？']) && pide_con_que(peticion);
    suyo.first().is_some_and(|c| c.basta || c.sirve && cual)
}

/// Lo que se sabe de eso: `que`, lo que busca el modelo, y `dicho`, lo que ha escrito la persona. Lo que más habla de ello, delante.
#[must_use]
pub fn consultar(que: &str, dicho: &str) -> Vec<&'static str> {
    let pregunta = format!("¿{}?", que.trim().trim_matches(['¿', '?']));
    let mut hay: Vec<&str> = Vec::new();
    let suyas = [lo_suyo(dicho), lo_suyo(&pregunta), que_nombran(que)];
    for c in suyas.into_iter().flatten() {
        if !hay.contains(&c.dice) {
            hay.push(c.dice);
        }
    }
    hay.truncate(CUANTAS + 1);
    hay
}

/// Las que hablan de esas palabras, aunque no estén puestas como se preguntan. Cuenta más la que sirve para preguntar por ella.
fn que_nombran(que: &str) -> Vec<&'static Cosa> {
    /// Las más cortas no dicen de qué va: «con», «los».
    const LETRAS: usize = 3;
    let claves: Vec<String> = palabras(que)
        .into_iter()
        .filter(|p| p.chars().count() >= LETRAS && !NO_DICEN.contains(&p.as_str()))
        .collect();
    let mut hay: Vec<(usize, &Cosa)> = COSAS
        .iter()
        .filter_map(|c| {
            let dice = juntas(&palabras(c.dice));
            let en_lo_suyo = |p: &str| c.si.iter().any(|si| si.iter().any(|t| t.contains(p)));
            let casan = claves
                .iter()
                .filter(|p| dice.contains(&format!(" {p}")) || en_lo_suyo(p))
                .count();
            let nota = casan * 2 + claves.iter().filter(|p| en_lo_suyo(p)).count();
            // Con una sola palabra de cuatro no va de lo mismo.
            (casan > 0 && casan * 2 >= claves.len()).then_some((nota, c))
        })
        .collect();
    hay.sort_by_key(|(nota, _)| std::cmp::Reverse(*nota));
    hay.truncate(CUANTAS);
    hay.into_iter().map(|(_, c)| c).collect()
}

const NO_DICEN: [&str; 24] = [
    "undaload", "app", "con", "los", "las", "del", "que", "para", "una", "como", "puede", "puedo",
    "hacer", "the", "how", "what", "with", "can", "archivos", "archivo", "files", "file", "mac",
    "abrir",
];

/// Lo que hay que saber para contestar, si pregunta por algo de la app.
#[must_use]
pub fn de_la_app(peticion: &str) -> Option<String> {
    let hay = lo_suyo(peticion);
    if hay.is_empty() {
        return None;
    }
    let cosas: Vec<String> = hay.iter().map(|c| format!("- {}", c.dice)).collect();
    Some(format!(
        "Lo que hace Undaload, por si pregunta por ello. Si con esto queda contestado, contéstale ya, sin mirar ni cambiar nada más. Si \
         aquí pone con qué herramienta se hace, hazlo en vez de contarle dónde está. Lo que aquí no pone, no te ofrezcas a hacerlo. \
         «Ella» es la persona con la que hablas: trátala de tú, y no le digas nombres de herramientas:\n{}",
        cosas.join("\n")
    ))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Con las palabras que pondría el modelo, y no las de la persona.
    #[test]
    fn el_modelo_encuentra_lo_que_hace_la_app() {
        for (que, dice) in [
            ("abrir archivos cbz", "CBZ"),
            ("open cbr comics", "CBR"),
            ("convertir libro a epub", "EPUB"),
            ("atajos de teclado", "menú Ayuda"),
            ("traer torrents de qBittorrent", "qBittorrent"),
        ] {
            let hay = consultar(que, "").join("\n");
            assert!(hay.contains(dice), "{que}: {hay}");
        }
        assert!(consultar("receta de paella", "").is_empty());
    }

    /// Preguntas de ayuda de otros programas, con las palabras de aquí, y algo que tiene que decir lo que se le cuenta.
    const PREGUNTAS: &[(&str, &str)] = &[
        (
            "¿Puedo descargar un torrent en orden, para ir viéndolo?",
            "orden",
        ),
        (
            "¿Por qué no puedo cambiar la prioridad de una que ya ha terminado?",
            "primera baja antes",
        ),
        (
            "¿Un torrent privado usa DHT y esas cosas?",
            "privado solo usa",
        ),
        ("¿Qué es I2P?", "I2P es otra red"),
        ("¿Los torrents van por Tor?", "Los torrents no"),
        ("¿En qué sistemas funciona Undaload?", "solo es para Mac"),
        ("¿Dónde guarda Undaload sus ajustes?", "Application Support"),
        ("¿Cómo dejo los ajustes por defecto?", "No hay un botón"),
        (
            "Elegí no bajar unos archivos de un torrent y me aparecen en el disco, ¿por qué?",
            "trozos",
        ),
        (
            "Solo me responde un rastreador, ¿y los demás?",
            "rastreador que conteste",
        ),
        (
            "¿Cómo traigo mis torrents de otro programa?",
            "qBittorrent y Transmission",
        ),
        (
            "¿Puedo usar Undaload a distancia, desde otro ordenador?",
            "navegador del móvil",
        ),
        ("¿Qué atajos de teclado hay?", "menú Ayuda"),
        ("¿Qué es Undaload?", "busca en muchas fuentes"),
        (
            "En eMule me pone que estoy en la cola, ¿qué quiere decir?",
            "turno",
        ),
        (
            "¿Qué diferencia hay entre pausar una descarga y quitarla?",
            "En pausa",
        ),
        (
            "¿Puedo tener abierto aMule a la vez que Undaload?",
            "su propio eD2k",
        ),
        ("El enlace me sale caído, ¿qué hago?", "buscar otra copia"),
        ("¿De qué webs puedo bajar vídeos?", "cientos de webs"),
        ("¿Qué webs puedes añadir?", "si se deja leer, la añado"),
        ("¿Puedes añadir fuentes de adultos?", "categoría «Adultos»"),
        ("¿Se pueden añadir webs?", "si se deja leer"),
        ("Hay una web que no me abre", "operador"),
        (
            "¿Por qué no carga esta página?",
            "no tapa lo que se descarga de otra gente",
        ),
        ("Hola, ¿qué sabes hacer?", "encuentro otra web"),
        (
            "¿Puedo hacer que cada serie vaya a su carpeta?",
            "reglas en Ajustes",
        ),
        (
            "¿Qué diferencia hay entre poner un límite y pausar?",
            "límite de velocidad",
        ),
        (
            "¿Cómo hago que se abra sola al encender el Mac?",
            "abrir_al_encender",
        ),
        ("¿Cómo desinstalo Undaload?", "Desinstalar Undaload"),
        ("¿Está Undaload en la App Store?", "No está en la App Store"),
        ("¿Hay versión para el iPhone?", "no hay app para el móvil"),
        ("¿Puedo usarla en varios Mac?", "todos los Mac"),
        ("¿Tengo que actualizarla yo?", "Acerca de Undaload"),
        (
            "¿Necesito instalar algo más para bajar vídeos?",
            "No hay que instalar nada",
        ),
        ("El nombre del archivo es demasiado largo", "recorta sola"),
        (
            "Cada vez que abro la app he perdido los ajustes",
            "vuelve a los de antes",
        ),
        (
            "He encontrado un fallo, ¿dónde lo cuento?",
            "ningún sitio para mandar un fallo",
        ),
        (
            "¿Puedo copiar el texto de los subtítulos?",
            "T copia el texto",
        ),
        (
            "¿Cómo pongo las descargas en una carpeta concreta?",
            "carpeta",
        ),
        (
            "Los diálogos se oyen muy bajos y la música muy alta",
            "Voces más claras",
        ),
        ("¿Cómo paso al siguiente capítulo?", "N lo pasa"),
        (
            "¿Dónde está el archivo de configuración?",
            "Application Support",
        ),
        ("Los vídeos se ven muy oscuros", "Imagen"),
        ("El sonido va por delante de la imagen", "Con G se adelanta"),
        ("¿Cómo hago una captura del vídeo?", "C copia la imagen"),
        ("¿Dónde están mis capturas?", "carpeta Undaload de Imágenes"),
        ("En los subtítulos me salen símbolos raros", "subtítulos"),
        (
            "¿Puedo dejar el vídeo encima de las otras ventanas?",
            "Ventana flotante",
        ),
        (
            "¿Se apaga la pantalla mientras veo una película?",
            "no se apaga",
        ),
        ("¿Usa la tarjeta gráfica para los vídeos?", "chip de vídeo"),
        ("¿Pone solo el siguiente episodio?", "sigue solo"),
        (
            "Mi película trae Dolby, ¿qué tengo que tocar?",
            "amplificador",
        ),
        (
            "Mi receptor no reconoce que el sonido es DTS",
            "amplificador",
        ),
        ("¿Y Dolby Atmos?", "amplificador"),
        ("Mi Jellyfin no sale en la app", "Jellyfin"),
        (
            "¿Por qué no me aparece una película en la Biblioteca?",
            "carpeta de descargas y en las que",
        ),
        ("¿A qué formatos puedo convertir un libro?", "EPUB, a MOBI"),
        (
            "He pasado un PDF a EPUB y ha quedado mal",
            "De un PDF solo pasa el texto",
        ),
        ("¿Puedo pasar libros a mi Kindle?", "MOBI"),
        ("Conecto el Kindle y no sale", "2024"),
        ("¿Cómo leo mis libros en el iPad?", "OPDS"),
        (
            "¿Puedo abrir la Biblioteca desde el navegador del móvil?",
            "navegador del móvil",
        ),
        (
            "¿Puedes mandar un libro por correo al Kindle?",
            "Por correo no",
        ),
        ("He pasado libros al Kindle y no aparecen", "MOBI"),
        (
            "¿Puedo tener mis propias carpetas en la Biblioteca?",
            "no cambia de sitio",
        ),
        (
            "Me he comprado un Mac nuevo, ¿cómo me llevo todo?",
            "Guardar una copia",
        ),
        ("La Biblioteca me sale vacía", "que_tengo"),
        (
            "¿Puedo tener la Biblioteca en un disco de red?",
            "disco externo o de la red",
        ),
        (
            "¿Cómo hago una copia de seguridad de Undaload?",
            "Guardar una copia",
        ),
        (
            "Me dice que no tiene permiso para una carpeta",
            "Privacidad y seguridad",
        ),
        (
            "¿Se sincroniza por dónde voy con otro aparato?",
            "no se sincroniza",
        ),
        (
            "¿Puedo cambiar la letra y los márgenes del libro?",
            "botón de la letra",
        ),
        ("El juego no arranca", "juego_de_windows"),
        ("¿Hace falta Wine para los juegos de Windows?", "Mast"),
        ("¿Los juegos antiguos van con un emulador?", "ScummVM"),
        (
            "¿Cómo sé si mi juego de Windows va a funcionar?",
            "juego_de_windows",
        ),
        ("¿Dónde se guardan mis partidas?", "partidas dentro"),
        ("¿De verdad es gratis?", "gratis"),
        (
            "¿Puedo mandar un archivo a alguien por Internet?",
            "invitación",
        ),
        ("¿Es seguro lo que descarga?", "se analiza"),
        ("¿Dónde van los archivos que bajo?", "carpeta «Undaload»"),
        ("¿Hace falta crear una cuenta?", "ninguna cuenta"),
        (
            "No me sale el otro ordenador para pasarle un archivo",
            "LocalSend",
        ),
        ("¿Qué es eso de cargar el modelo?", "se carga en memoria"),
        (
            "¿El asistente funciona sin Internet?",
            "piensa sin Internet",
        ),
        ("¿Alguien ve lo que te escribo?", "no sale de este Mac"),
        (
            "Si cierro la ventana, ¿sigue descargando?",
            "sigue descargando",
        ),
    ];

    #[test]
    fn a_cada_pregunta_le_llega_lo_suyo() {
        for (pregunta, dice) in PREGUNTAS {
            let sabe = de_la_app(pregunta).unwrap_or_default();
            assert!(sabe.contains(dice), "{pregunta} → {sabe}");
        }
    }

    /// Lo que se arregla o se hace lo miran sus herramientas, y a quien manda algo no se le explica cómo va.
    #[test]
    fn lo_que_no_pregunta_por_la_app_se_queda_igual() {
        for nada in [
            // Busca un programa, y de Undaload no quiere saber si es gratis ni si guarda copias.
            "¿Cómo saco una captura de solo una ventana?",
            "¿Hay una tecla para hacer captura de toda la pantalla?",
            "¿Cómo restauro documentos de una copia de seguridad?",
            "Necesito llevar las cuentas de mi casa.",
            "Quiero sincronizar mis notas entre dispositivos Apple.",
            "Busco escribir notas en Markdown y tenerlas offline.",
            "¿Qué programa gratis sirve para editar vídeo?",
            "Necesito montar una base con batería y teclado.",
            "I need to merge a few PDFs offline.",
            "¿Por qué me va tan lenta esta descarga?",
            "¿Por qué tengo el puerto cerrado?",
            "Me dice que el puerto está cerrado y en el router está abierto",
            "¿Por qué no empieza esta descarga?",
            "El vídeo de esa web ha dejado de bajar, antes iba",
            "¿Puedo tirar lo que estoy viendo a la Papelera?",
            "El vídeo va a tirones",
            "El vídeo se cierra solo a mitad",
            "¿Por qué no se abre este vídeo?",
            "Este libro va muy lento al pasar página",
            "No se oye nada",
            "Baja Sintel en 1080p",
            "El juego Niebla de Acero no arranca, es de Windows. Arréglalo",
            "Ponme al día la serie que sigo",
            "Encárgate de pasar a EPUB La casa del mar",
            "descomprime los planos",
            "Pasa esta foto al iPhone",
            "¿the kingdom tiene virus?",
            "¿qué tengo de Bach?",
        ] {
            assert_eq!(de_la_app(nada), None, "{nada}");
        }
    }

    #[test]
    fn contar_para_que_se_quiere_no_es_nombrar_nada() {
        for si in [
            "Quiero hacer una canción con instrumentos en el Mac.",
            "Necesito llevar las cuentas de mi casa.",
            "Quiero dejar transparente el fondo de un logo.",
            "¿Cómo edito varias pistas de audio?",
            "I need to merge a few PDFs offline.",
            "我想记录家庭每月的收入和支出。",
        ] {
            assert!(cuenta_para_que(si), "{si}");
        }
        for no in [
            "busco vlc",
            "Quiero ver Nosferatu",
            "Quiero escuchar algo de Bach esta noche",
            "Busco la película El minuto de silencio",
            "Necesito el instalador de Audacity para Mac",
            "Busco un programa llamado handbrake para Mac",
            "baja Sintel en 1080p",
            "下载 Sintel",
        ] {
            assert!(!cuenta_para_que(no), "{no}");
        }
    }

    #[test]
    fn lo_que_se_contesta_con_contarlo_no_necesita_herramientas() {
        for si in [
            "Los vídeos se ven muy oscuros",
            "El nombre del archivo es demasiado largo",
            "¿Un torrent privado usa DHT y esas cosas?",
            "Mi Jellyfin no sale en la app",
            "Quiero organizar una colección de archivos CBZ.",
            "¿Qué programa abre un archivo RAR en Mac?",
            "¿Undaload es gratis?",
        ] {
            assert!(basta_con_contarlo(si), "{si}");
        }
        for no in [
            "¿Cómo hago que se abra sola al encender el Mac?",
            "¿Cómo desinstalo Undaload?",
            "¿Puedo pasar libros a mi Kindle?",
            "Baja Sintel en 1080p",
            "¿Por qué me va tan lenta esta descarga?",
            "¿Es gratis y me buscas un juego de karts?",
            "¿Un torrent privado usa DHT? Busca Sintel.",
        ] {
            assert!(!basta_con_contarlo(no), "{no}");
        }
    }

    /// Quien busca un programa para algo que ya hace esta se entera antes de instalar otro.
    #[test]
    fn a_quien_busca_con_que_se_le_dice_lo_que_ya_hace() {
        for (pregunta, dice) in [
            ("¿Qué lector abre cómics CBR?", "abre cómics"),
            ("Quiero leer un EPUB en el Mac.", "abre libros EPUB"),
            ("¿Qué aplicación extrae RAR sin pagar?", "descomprime"),
            (
                "Necesito enviar un archivo a otro dispositivo Apple cercano.",
                "AirDrop",
            ),
            ("Busco convertir un libro electrónico a EPUB.", "a EPUB"),
        ] {
            let sabe = de_la_app(pregunta).unwrap_or_default();
            assert!(sabe.contains(dice), "{pregunta} → {sabe}");
        }
    }

    /// Las que se comía en la 65: piden un juego, y se les contestaba que Undaload es gratis.
    #[test]
    fn pedir_algo_gratis_no_es_preguntar_por_la_app() {
        for pide in [
            "Me apetece algo corto para jugar con mi hija, gratis si puede ser.",
            "un Age of Empires gratis",
            "¿Hay un Age of Empires gratis que pueda jugar en Mac?",
            "Me apetece un Age of Empires gratis, gratis si puede ser.",
            "¿Qué me recomiendas si quiero un Age of Empires gratis?",
            "Ando buscando un Age of Empires gratis para instalar en el Mac.",
            "Me apetece algo como Stardew pero libre, gratis si puede ser.",
            "Me apetece uno de naves de los de antes, gratis si puede ser.",
            "Me apetece construir una red de trenes, gratis si puede ser.",
            "karts gratis para Mac",
            "¿Hay karts gratis para Mac que pueda jugar en Mac?",
            "Me apetece karts gratis para Mac, gratis si puede ser.",
            "¿Qué me recomiendas si quiero karts gratis para Mac?",
            "Ando buscando karts gratis para Mac para instalar en el Mac.",
            "saltar plataformas sin pagar",
            "¿Hay saltar plataformas sin pagar que pueda jugar en Mac?",
            "Me apetece saltar plataformas sin pagar, gratis si puede ser.",
            "¿Qué me recomiendas si quiero saltar plataformas sin pagar?",
            "Ando buscando saltar plataformas sin pagar para instalar en el Mac.",
            "Me apetece una historia interactiva, gratis si puede ser.",
            "Me apetece un roguelike para echar ratos, gratis si puede ser.",
            "partidas de estrategia online",
            "¿Hay partidas de estrategia online que pueda jugar en Mac?",
            "Me apetece partidas de estrategia online, gratis si puede ser.",
            "¿Qué me recomiendas si quiero partidas de estrategia online?",
            "Ando buscando partidas de estrategia online para instalar en el Mac.",
            "Me apetece algo de disparos en primera persona, gratis si puede ser.",
            "Me apetece un juego espacial de comerciar, gratis si puede ser.",
            "Me apetece que corra nativo en Apple Silicon, gratis si puede ser.",
            "Me apetece algo en español, gratis si puede ser.",
            "estrategia histórica gratis",
            "¿Hay estrategia histórica gratis que pueda jugar en Mac?",
            "Me apetece estrategia histórica gratis, gratis si puede ser.",
            "¿Qué me recomiendas si quiero estrategia histórica gratis?",
            "Ando buscando estrategia histórica gratis para instalar en el Mac.",
            "Me apetece un juego de tanques online, gratis si puede ser.",
            "Me apetece algo de bolitas y recorridos, gratis si puede ser.",
            "Me apetece un duelo tipo Worms, gratis si puede ser.",
            "Me apetece un juego gratuito para mi Mac Intel viejo, gratis si puede ser.",
            "Me apetece algo sin violencia para un adolescente, gratis si puede ser.",
            "dracula epub gratis",
            "un editor de vídeo gratis",
            "algo gratis para leer",
            "little nemo comic strip",
            "Hazte cargo de buscar los cómics, bajarlos y acomodarlos en la carpeta acordada.",
            "Tú puedes avanzar con todo el proceso sin pedirme permiso en cada paso.",
            "Ocúpate de sacar adelante este lote de principio a fin; cuéntame al final si algo falló.",
            "Mejor en CBZ.",
            "¿Qué hay para ver sin internet?",
        ] {
            assert_eq!(de_la_app(pide), None, "{pide}");
            assert!(
                !crate::camino::va_por_pasos(pide) || pide.len() > 60 || pide.contains("CBZ"),
                "{pide}"
            );
        }
    }

    #[test]
    fn y_quien_si_pregunta_por_ella_se_entera() {
        for (pregunta, dice) in [
            ("¿Undaload es gratis?", "Undaload es gratis"),
            ("¿Es gratis?", "Undaload es gratis"),
            ("¿Hay que pagar?", "Undaload es gratis"),
            ("¿La app es de pago?", "Undaload es gratis"),
            ("¿Dónde están mis partidas?", "partidas dentro"),
            // Las dos cosas a la vez: se contesta y se busca, y eso va por pasos.
            (
                "¿Es gratis y me buscas un juego de karts?",
                "Undaload es gratis",
            ),
        ] {
            let sabe = de_la_app(pregunta).unwrap_or_default();
            assert!(sabe.contains(dice), "{pregunta} → {sabe}");
            assert!(crate::camino::va_por_pasos(pregunta), "{pregunta}");
        }
    }

    /// Lo que va entre comillas es un rótulo de la app: si cambia allí, aquí mandaría a un sitio que no está.
    #[test]
    fn los_rotulos_que_nombra_existen() {
        let catalogo = include_str!("../../../undaload-idioma/textos/en.po");
        for c in COSAS {
            for rotulo in c
                .dice
                .split('«')
                .skip(1)
                .filter_map(|t| t.split('»').next())
            {
                let esta = catalogo.contains(&format!("msgid \"{rotulo}\""));
                assert!(esta || rotulo == "Undaload", "no hay ningún «{rotulo}»");
            }
        }
    }

    /// Una palabra de la app no basta: aquí hablan de otra cosa, y muchas son títulos. Las nombre o no, van como siempre (`M23-002`).
    #[test]
    fn una_palabra_suelta_no_pregunta_por_la_app() {
        for pide in [
            "El espía que surgió del frío",
            "¿Hay alguna película de espías de los setenta?",
            "espionaje industrial documental",
            "Maratón de la muerte",
            "¿Quién ganó la maratón de Boston?",
            "El atajo",
            "¿Qué atajos hay en Photoshop?",
            "teclado para principiantes",
            "Los labios de la noche",
            "¿Qué canción habla de unos labios rojos?",
            "El ángel caído",
            "¿Cuándo fue la caída de Roma?",
            "La caída de la casa Usher",
            "¿Hay un emulador de PS1 para Mac?",
            "emulador de Game Boy",
            "¿Qué juegos antiguos hay gratis?",
            "¿Qué aventuras gráficas me recomiendas?",
            "¿Qué juegos de Windows hay gratis?",
            "¿Hay juegos para el móvil sin anuncios?",
            "fondos de pantalla para móvil",
            "¿Qué iPhone salió en 2020?",
            "Android Kunjappan",
            "¿Hay algún libro sobre Android?",
            "La llamada del teléfono",
            "Linux desde cero",
            "¿Hay algún libro de Linux para empezar?",
            "arch linux",
            "¿Qué curso hay para aprender guitarra de cero?",
            "¿Cuál es la última versión de VLC?",
            "¿Hay una versión nueva de Blender?",
            "última versión de Ubuntu",
            "¿Cómo desinstalo Photoshop?",
            "¿GIMP funciona en Mac?",
            "¿Stardew Valley es compatible con mi Mac?",
            "¿Qué juego funciona sin internet?",
            "¿Es seguro viajar en avión?",
            "¿Hay documentales sobre privacidad?",
            "A quién le importa",
            "¿Quién canta «A quién le importa»?",
            "¿Qué películas hay en Dolby Atmos?",
            "Gladiator Dolby Vision",
            "¿Qué antivirus me recomiendas?",
            "¿Cómo hago un código QR?",
            "Cola de caballo",
            "¿Qué hay en la cola del cine?",
            "¿Cómo instalo Plex?",
            "¿Qué canal de YouTube es bueno para aprender inglés?",
            "¿Qué páginas hay de recetas?",
            "¿Cuál es el mejor Kindle?",
            "¿Qué cómics hay de Batman?",
            "cómic de Astérix",
            "¿Cuál es el río de nombre más largo?",
            "¿Cuándo sale el siguiente capítulo de Andor?",
            "¿Qué tarjeta gráfica necesito para Cyberpunk?",
            "aceleración de partículas",
            "El castillo flotante",
            "música para escuchar mientras trabajo",
            "¿Qué música puedo poner mientras trabajo?",
            "¿Qué libros de sembrar tomates hay?",
            "Sembrando vida",
            "La subida al Everest",
            "¿Cuánto dura la subida al Teide?",
            "El rastreador",
            "¿Qué película va de un rastreador?",
            "El hilo de la prioridad",
            "¿Cuál es la prioridad en una rotonda?",
            "¿Cómo convierto un Word a PDF?",
            "Sangría",
            "¿Cómo se hace la sangría?",
            "¿Cómo sincronizo el calendario?",
            "Perseguido",
            "¿Me pones tres episodios seguidos?",
            "¿Hay salvapantallas bonitos para Mac?",
            "fotogramas de Nosferatu",
            "¿Qué película sale en esta imagen?",
            "Windows 95 versión original",
            "¿Qué hacen con mis datos las redes sociales?",
            "¿Cómo se registra una marca?",
            "¿Fortnite hace falta cuenta?",
            "juego de cartas sin cuenta",
            "¿Puedo jugar sin cuenta?",
            "control remoto",
            "La vida a distancia",
            "¿Hay cursos a distancia de cocina?",
            "¿Qué receptor de radio compro?",
            "Nas Illmatic",
            "¿Qué disco de Nas es el mejor?",
            "acceso denegado",
            "¿Hay copias de respaldo de los Beatles?",
            "¿Qué es un ebook?",
            "¿Cómo restablezco la contraseña del correo?",
            "Transmission Joy Division",
            "¿Qué canción es Transmission?",
            "Emby",
            "El ratio áureo",
            "¿Dónde hay descargas gratis de música clásica?",
            "¿Dónde encuentro archivos de sonido de lluvia?",
            "¿Qué películas gratis hay en Undaload?",
            "¿Qué programa gratis sirve para editar vídeo con Undaload?",
            "¿Qué juego sin pagar hay en Undaload?",
            "¿Dónde está la app de notas gratis?",
            "¿Qué juegos para móvil hay en Undaload?",
            "Undaload, busco una película oscura",
            "undaload, algo gratis para jugar",
            "¿Hay libros de código abierto en Undaload?",
        ] {
            assert_eq!(de_la_app(pide), None, "{pide}");
        }
        for pide in [
            "karts gratis para Mac",
            "saltar plataformas sin pagar",
            "una película de naves",
        ] {
            for con in [
                format!("{pide} en Undaload"),
                format!("Undaload, {pide}"),
                format!("¿Hay con Undaload {pide}?"),
                format!("¿hay {pide} en undaload?"),
            ] {
                assert_eq!(de_la_app(&con), None, "{con}");
            }
        }
    }

    /// Las que sí, dichas de muchas maneras y con algo delante.
    #[test]
    fn se_pregunte_como_se_pregunte_por_ella_se_entera() {
        for pregunta in [
            "¿Undaload es gratis?",
            "undaload es gratis",
            "Oye, ¿Undaload es gratis?",
            "Una pregunta: ¿es gratis Undaload?",
            "Antes de seguir, ¿hay que pagar algo por Undaload?",
            "¿Cuánto cuesta Undaload?",
            "Oye, ¿cuánto cuesta la app?",
            "¿Undaload es de pago?",
            "¿La app es gratis?",
            "¿Es de código abierto Undaload?",
            "¿Undaload tiene licencia libre?",
            "¿Qué licencia tiene Undaload?",
            "Perdona, ¿Undaload está en la App Store?",
            "¿Es gratis?",
            "¿Hay que pagar?",
            "hay que pagar",
            "¿Cómo desinstalo Undaload?",
            "Oye, ¿cómo desinstalo Undaload?",
            "como desinstalo undaload",
            "¿Cómo te desinstalo?",
            "¿Hay Undaload para Android?",
            "¿Hay Undaload para Windows?",
            "Oye, ¿hay versión de Undaload para Linux?",
            "¿Undaload funciona en Linux?",
            "¿Puedo usar Undaload desde el móvil?",
            "¿Undaload me espía?",
            "¿Me espías?",
            "¿Es seguro Undaload?",
            "¿Qué haces con mis datos?",
            "¿Funcionas sin Internet?",
            "¿Undaload funciona sin Internet?",
            "¿Hay que registrarse?",
            "¿Hace falta una cuenta para usar Undaload?",
            "¿Cómo actualizo Undaload?",
            "¿Undaload se actualiza sola?",
            "¿Tengo la última versión de Undaload?",
            "¿Hay versión nueva de Undaload?",
            "¿Qué puede hacer Undaload?",
            "qué es undaload",
            "¿Para qué sirve Undaload?",
            "Hola, ¿qué es Undaload?",
            "¿Cómo hago una copia de seguridad de Undaload?",
            "¿Dónde guarda Undaload los ajustes?",
            "Oye, ¿dónde están mis partidas?",
            "¿Puedo traer mis torrents de qBittorrent?",
            "Vengo de Transmission, ¿puedo traer mis torrents?",
            "¿Con qué tecla pongo pantalla completa?",
            "¿Se ven los Dolby Atmos en la app?",
            "¿Necesito antivirus para lo que descarga?",
            "¿Qué es el ratio?",
            "¿Cómo dejo de sembrar un torrent?",
            "¿Se sincroniza la Biblioteca con otro Mac?",
            "¿Puedo ver lo de mi Plex?",
            "¿Puedo jugar a juegos de Windows?",
            "¿Puedo leer cómics?",
            "¿Puedo bajar vídeos de YouTube?",
        ] {
            for delante in [
                "",
                "Oye, ",
                "Una pregunta: ",
                "Perdona, ",
                "Antes de seguir, ",
                "oye ",
            ] {
                let toda = format!("{delante}{pregunta}");
                assert!(de_la_app(&toda).is_some(), "{toda}");
            }
        }
        // Pregunta por el juego.
        assert_eq!(de_la_app("Stardew Valley, ¿es gratis?"), None);
    }
}
