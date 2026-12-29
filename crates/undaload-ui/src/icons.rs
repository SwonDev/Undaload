//! Iconos de la app. Reglas del set en `design/icons/ICONS.md`; `assets/icons/` es una copia exacta.
//!
//! Cada cosa tiene su dibujo de línea; lo que se elige, además, uno [`lleno`], y lo que se enseña a 32
//! puntos o más, uno [`grande`], que se pinta con su agua viva (`vista::trama`).

use rune::Icon;

macro_rules! iconos {
    ($($(#[$doc:meta])* $nombre:ident = $archivo:literal;)*) => {
        $($(#[$doc])* pub static $nombre: Icon = Icon::svg(
            $archivo,
            include_str!(concat!("../../../assets/icons/", $archivo, ".svg")),
        );)*
        /// Todos los de este grupo.
        pub const TODOS: &[&Icon] = &[$(&$nombre),*];
    };
}

/// La ola de Undaload, en tres tonos de la tinta: espuma, agua y fondo.
pub static MARCA: Icon = Icon::svg(
    "ola-marca",
    include_str!("../../../assets/icons/ola-marca.svg"),
);

iconos! {
    /// Una página.
    PAGINA = "pagina";
    /// Dos páginas, como el libro abierto.
    DOBLE_PAGINA = "doble-pagina";
    /// Páginas una debajo de otra.
    TIRA_VERTICAL = "tira-vertical";
    /// Leer de derecha a izquierda.
    DERECHA_A_IZQUIERDA = "derecha-a-izquierda";
    /// De viñeta en viñeta.
    VINETA = "vineta";
    /// Miniaturas.
    MINIATURAS = "miniaturas";
    /// Marcar una página.
    MARCADOR = "marcador";
    /// Ficha.
    INFO = "info";
    /// La ficha, al lado de la lista.
    FICHA_AL_LADO = "ficha-al-lado";
    /// A la página de después.
    ADELANTE = "adelante";
    /// Volver a cargar una página.
    RECARGAR = "recargar";
    /// Girar.
    GIRAR = "girar";
    /// Brillo y color.
    LUZ = "luz";
    /// Dar la vuelta de lado a lado.
    ESPEJO = "espejo";
    /// Comparar dos.
    COMPARAR = "comparar";
    /// Recortar una imagen.
    RECORTAR = "recortar-margenes";
    /// Pase de diapositivas.
    PASE = "pase";
    /// Acercar, y la lupa de los cómics.
    ZOOM_MAS = "zoom-mas";
    /// Buscar.
    LUPA = "lupa";
    /// Conversación con el asistente.
    ASISTENTE = "asistente";
    /// Descargas, y descargar.
    DESCARGA = "descarga";
    /// Fuentes: de dónde sale lo que se busca.
    FUENTE = "fuente";
    /// Ajustes.
    AJUSTES = "ajustes";
    /// Todo: cosas de cualquier clase.
    TODO = "todo";
    /// Película.
    PELICULA = "pelicula";
    /// Serie.
    SERIE = "serie";
    /// Anime.
    ANIME = "anime";
    /// Música.
    MUSICA = "musica";
    /// Juego.
    JUEGO = "juego";
    /// Libro.
    LIBRO = "libro";
    /// Programa.
    PROGRAMA = "programa";
    /// Modelo de IA.
    MODELO = "modelo";
    /// Lo que no encaja en otra categoría.
    OTROS = "otros";
    /// Para adultos.
    ADULTOS = "adultos";
    /// Mandar a la Papelera.
    PAPELERA = "papelera";
    /// Mostrar en el Finder.
    CARPETA = "carpeta";
    /// Añadir una carpeta.
    CARPETA_MAS = "carpeta-mas";
    /// Analizado y limpio.
    SALUD = "salud";
    /// Analizado y sin garantías.
    DUDOSO = "dudoso";
    /// Con malware.
    MALWARE = "malware";
    /// Falta analizarlo.
    PENDIENTE = "pendiente";
    /// En cola, o esperando a otro.
    EN_COLA = "en-cola";
    /// Bajando.
    BAJANDO = "bajando";
    /// Compartiéndose.
    COMPARTIENDO = "compartiendo";
    /// Su archivo no está.
    FALTA = "falta";
    /// Parada por un error.
    PARADA = "parada";
    /// En un disco desconectado.
    DISCO_FUERA = "disco-fuera";
    /// Su motor está apagado.
    ENCHUFE = "enchufe";
    /// Atención.
    ALERTA = "alerta";
    /// Hecho.
    HECHO = "hecho";
    /// Reciente, o de hace un rato.
    RELOJ = "reloj";
    /// Modo tranquilo.
    TRANQUILO = "tranquilo";
    /// Para esta noche.
    NOCHE = "noche";
    /// Búsqueda privada.
    PRIVADA = "privada";
    /// Se ha pedido ir por Tor, y no se puede.
    PRIVADA_ABIERTA = "privada-abierta";
    /// Torrents.
    IMAN = "iman";
    /// La conexión y los pares.
    RED = "red";
    /// Una web.
    MUNDO = "mundo";
    /// Vídeos de una plataforma.
    VIDEO = "video";
    /// Canal RSS.
    CANAL = "canal";
    /// Un buscador propio.
    SERVIDOR = "servidor";
    /// Archivo o institución pública.
    INSTITUCION = "institucion";
    /// Ciencia y universidad.
    BIRRETE = "birrete";
    /// Para escuchar.
    AURICULARES = "auriculares";
    /// Tienda.
    BOLSA = "bolsa";
    /// Material para crear, y uno sin miniatura.
    RECURSO = "recurso";
    /// Aplicaciones para móvil.
    MOVIL = "movil";
    /// Sistemas y discos.
    DISCO = "disco";
    /// Código abierto.
    CODIGO = "codigo";
    /// Alguien a quien se sigue.
    PERSONA = "persona";
    /// Avisar de lo nuevo.
    CAMPANA = "campana";
    /// Personas que han marcado un proyecto.
    ESTRELLA = "estrella";
    /// Pausar.
    PAUSAR = "pausar";
    /// Continuar.
    SEGUIR = "seguir";
    /// Quitar o cerrar.
    QUITAR = "quitar";
    /// Añadir.
    MAS = "mas";
    /// Restar.
    MENOS = "menos";
    /// Más opciones.
    MAS_OPCIONES = "mas-opciones";
    /// Copiar.
    COPIAR = "copiar";
    /// Duplicar.
    DUPLICAR = "duplicar";
    /// Enviar a otro aparato.
    AVION = "avion";
    /// Enlace.
    ENLACE = "enlace";
    /// Enviar.
    ENVIAR = "enviar";
    /// Volver.
    VOLVER = "volver";
    /// Abrir o cerrar algo plegado.
    DESPLEGAR = "desplegar";
    /// Lo que hay a la izquierda; a la derecha, la punta de desplegar.
    ANTERIOR = "anterior";
    /// De menor a mayor.
    PUNTA_ARRIBA = "punta-arriba";
    /// De mayor a menor, y abrir una lista.
    PUNTA_ABAJO = "punta-abajo";
    /// Compartir.
    COMPARTIR = "compartir";
    /// Cambiar el nombre.
    RENOMBRAR = "renombrar";
    /// Bajar antes que lo demás.
    PRIMERO = "primero";
    /// Bajar después que lo demás.
    ULTIMO = "ultimo";
    /// Abrir en otra ventana.
    VENTANA = "ventana";
    /// Echar un vistazo.
    OJO = "ojo";
    /// Abrir en el navegador.
    ABRIR = "abrir";
    /// Ver el siguiente.
    SIGUIENTE = "siguiente";
    /// Retroceder unos segundos.
    RETROCEDER = "retroceder";
    /// Adelantar unos segundos.
    ADELANTAR = "adelantar";
    /// Volumen.
    VOLUMEN = "volumen";
    /// Sin sonido.
    SILENCIO = "silencio";
    /// Subtítulos.
    SUBTITULOS = "subtitulos";
    /// El sonido que además cuenta lo que se ve.
    AUDIODESCRIPCION = "audiodescripcion";
    /// Pistas de sonido.
    PISTAS = "pistas";
    /// Pantalla completa.
    AMPLIAR = "ampliar";
    /// Salir de pantalla completa.
    REDUCIR = "reducir";
    /// Enviar a la tele.
    TELE = "tele";
    /// Sacar el vídeo a su ventana pequeña.
    FLOTANTE = "flotante";
    /// Devolverlo a la ventana de la app.
    DEVOLVER = "devolver";
    /// Llevar a otra carpeta.
    MOVER = "mover";
    /// Cómo se ve la app.
    GOTA = "gota";
    /// Este Mac.
    PORTATIL = "portatil";
    /// Un lector de tinta, como un Kindle o un Kobo.
    LECTOR = "lector";
    /// Dejar como estaba.
    DESHACER = "deshacer";
    /// Lo que viene después.
    COLA = "cola";
    /// Letra de la canción.
    LETRAS = "letras";
    /// Al azar.
    ALEATORIO = "aleatorio";
    /// Volver a empezar la cola.
    REPETIR = "repetir";
    /// Volver a empezar la misma.
    REPETIR_UNA = "repetir-una";
    /// Al acabar, sigue con algo parecido.
    SIN_FIN = "sin-fin";
    /// Canción anterior.
    PISTA_ANTERIOR = "pista-anterior";
    /// Ecualizador y nivel.
    ECUALIZADOR = "ecualizador";
    /// Que se apague solo.
    TEMPORIZADOR = "temporizador";
    /// De donde se coge para ordenar.
    ASA = "asa";
    /// Marcar como favorito.
    FAVORITO = "favorito";
    /// La flecha de Descargas, que cae.
    DESCARGA_FLECHA = "descarga-flecha";
    /// Y la cubeta en la que cae.
    DESCARGA_CUBETA = "descarga-cubeta";
    /// Índice.
    INDICE = "indice";
    /// Subrayar.
    SUBRAYAR = "subrayar";
    /// Ver en rejilla.
    REJILLA = "rejilla";
    /// Ajustar a la ventana.
    AJUSTAR = "ajustar";
    /// Ordenar.
    ORDENAR = "ordenar";
    /// Dejar solo lo que cumple algo.
    EMBUDO = "embudo";
    /// Ordenado de más a menos.
    ORDEN_BAJA = "orden-baja";
    /// Ordenado de menos a más.
    ORDEN_SUBE = "orden-sube";
    /// Documento.
    DOCUMENTO = "documento";
    /// Copiar una cita con su autor.
    CITAR = "citar";
    /// Escribir una nota.
    NOTA = "nota";
    /// Imprimir.
    IMPRIMIR = "imprimir";
    /// Buscar una palabra en el diccionario.
    DICCIONARIO = "diccionario";
    /// Traducir lo seleccionado.
    TRADUCIR = "traducir";
    /// Partir las líneas largas.
    PARTIR = "partir";
    /// Biblioteca.
    BIBLIOTECA = "biblioteca";
    /// Cómic.
    COMIC = "comic";
    /// Imagen.
    IMAGEN = "imagen";
    /// Colecciones.
    COLECCION = "coleccion";
    /// Etiquetar.
    ETIQUETA = "etiqueta";
    /// Ver en lista.
    LISTA = "lista";
    /// Ver en columnas.
    COLUMNAS = "columnas";
    /// Está en iCloud.
    NUBE = "nube";
}

/// Los gemelos rellenos: lo elegido.
pub mod lleno {
    use rune::Icon;

    iconos! {
        LUPA = "lupa-lleno";
        RECURSO = "recurso-lleno";
        MOVIL = "movil-lleno";
        ASISTENTE = "asistente-lleno";
        FUENTE = "fuente-lleno";
        AJUSTES = "ajustes-lleno";
        BIBLIOTECA = "biblioteca-lleno";
        TODO = "todo-lleno";
        PELICULA = "pelicula-lleno";
        SERIE = "serie-lleno";
        ANIME = "anime-lleno";
        MUSICA = "musica-lleno";
        FAVORITO = "favorito-lleno";
        JUEGO = "juego-lleno";
        LIBRO = "libro-lleno";
        PROGRAMA = "programa-lleno";
        MODELO = "modelo-lleno";
        OTROS = "otros-lleno";
        ADULTOS = "adultos-lleno";
        TRANQUILO = "tranquilo-lleno";
        PRIVADA = "privada-lleno";
        MARCADOR = "marcador-lleno";
        CAMPANA = "campana-lleno";
        ESTRELLA = "estrella-lleno";
        DESCARGA_CUBETA = "descarga-cubeta-lleno";
        COMPARTIR = "compartir-lleno";
    }
}

/// Sin agua: lo que ahora no se puede pulsar.
pub mod vacio {
    use rune::Icon;

    iconos! {
        DESCARGA = "descarga-vacio";
        RELOJ = "reloj-vacio";
    }
}

/// Los de 32 a 48 puntos, sin su agua.
pub mod grande {
    use rune::Icon;

    iconos! {
        DESCARGA = "descarga-grande";
        CARPETA = "carpeta-grande";
        PELICULA = "pelicula-grande";
        ANIME = "anime-grande";
        MUSICA = "musica-grande";
        JUEGO = "juego-grande";
        LIBRO = "libro-grande";
        COMIC = "comic-grande";
        IMAGEN = "imagen-grande";
        DOCUMENTO = "documento-grande";
        PROGRAMA = "programa-grande";
        MODELO = "modelo-grande";
        OTROS = "otros-grande";
        ADULTOS = "adultos-grande";
        SALUD = "salud-grande";
        ALERTA = "alerta-grande";
        GOTA = "gota-grande";
        PORTATIL = "portatil-grande";
        RED = "red-grande";
        PRIVADA = "privada-grande";
        AJUSTES = "ajustes-grande";
        LUPA = "lupa-grande";
        IMAN = "iman-grande";
        BIRRETE = "birrete-grande";
        RECURSO = "recurso-grande";
        MOVIL = "movil-grande";
        VIDEO = "video-grande";
        TELE = "tele-grande";
    }
}

/// Los que solo cuentan para el orden de la lámina de los grandes. Al usar uno, pasa a su grupo: `scripts/icono.py`
/// falla si alguno de aquí ya tiene sitio, o si uno de los otros no lo tiene.
pub mod por_venir {
    use rune::Icon;

    iconos! {
        ASISTENTE_GRANDE = "asistente-grande";
        FUENTE_GRANDE = "fuente-grande";
        BIBLIOTECA_GRANDE = "biblioteca-grande";
        FAVORITO_GRANDE = "favorito-grande";
        COLECCION_GRANDE = "coleccion-grande";
        PAPELERA_GRANDE = "papelera-grande";
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_set_comparte_lienzo_y_grosor() {
        let pequenos = TODOS.iter().chain(lleno::TODOS);
        for icono in pequenos
            .chain(vacio::TODOS)
            .chain(grande::TODOS)
            .chain(por_venir::TODOS)
        {
            let [lienzo, grosor] = if icono.name.ends_with("-grande") {
                ["0 0 48 48", "2.25"]
            } else {
                ["0 0 24 24", "1.75"]
            };
            for dato in [
                format!("viewBox=\"{lienzo}\""),
                format!("stroke-width=\"{grosor}\""),
            ] {
                assert!(icono.body.contains(&dato), "{}: {dato}", icono.name);
            }
        }
        assert!(MARCA.body.contains("currentColor"));
    }
}
