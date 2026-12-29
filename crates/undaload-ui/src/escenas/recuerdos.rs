//! Escenas de «¿Dónde salía aquello?»: en la paleta, en la Biblioteca, contestado por Undine y en Ajustes.

use std::sync::Arc;

use rune::TextEdit;
use undaload_engines::recuerdos::{HalladoRecuerdo, ResumenRecuerdos, TipoFuente};
use undaload_engines::store::Elemento;

use crate::biblioteca::{self, Ficha, Lectura, Sitio};
use crate::llegar::buscar::{self, Elegida};
use crate::recuerdos;
use crate::state::{Dialogo, Mensaje, Pantalla, Rol, State};

const CASA: &str = "/yo/Descargas/Undaload";
const PREGUNTA: &str = "la escena donde hablan de eclipses";

fn con_cosas(s: &mut State) {
    let elemento = |id, ruta: &str, tamano| Elemento {
        id,
        ruta: format!("{CASA}/{ruta}").into(),
        en_carpeta: true,
        tamano,
        modificado: id,
        adulto: Some(false),
        ..Elemento::default()
    };
    let suyos = [
        elemento(
            101,
            "Documentos/Observatorio de Izaña, visitas.pdf",
            4_200_000,
        ),
        elemento(
            102,
            "Películas/Le voyage dans la Lune (1902).mkv",
            890_000_000,
        ),
        elemento(103, "Imágenes/Puerto de noche.jpg", 5_100_000),
        elemento(
            104,
            "Libros/Un yanqui en la corte del rey Arturo.epub",
            2_800_000,
        ),
    ];
    let fichas = suyos.map(|e| {
        let l = Lectura::de(&e.ruta, false, &[CASA.into()]);
        Ficha::nueva(e, l)
    });
    s.biblioteca.general = Some(CASA.into());
    s.biblioteca.cargada = true;
    s.biblioteca.poner_fichas(Arc::new(fichas.into()));
    s.conversaciones
        .poner_de_muestra(&[("El eclipse de agosto", 1_798_000_000, 3)]);
}

fn hallados(s: &State) -> Vec<HalladoRecuerdo> {
    let hallado = |tipo, elemento: Option<i64>, sitio, trozo: &str| HalladoRecuerdo {
        tipo,
        clave: elemento.map_or_else(|| s.conversaciones.lista[0].id.clone(), |id| id.to_string()),
        elemento,
        sitio,
        trozo: trozo.to_owned(),
        literal: elemento != Some(104),
        afinidad: 0.8,
        mas_sitios: usize::from(elemento == Some(101)) * 2,
    };
    vec![
        hallado(
            TipoFuente::Subtitulo,
            Some(102),
            185,
            "¡Mirad! Los eclipses no duran tanto. La luna ya ha tapado el sol y aún no hemos salido del cráter.",
        ),
        hallado(
            TipoFuente::Pdf,
            Some(101),
            11,
            "Durante los eclipses parciales la visita guiada empieza una hora antes y se reparten filtros.",
        ),
        hallado(
            TipoFuente::Foto,
            Some(103),
            0,
            "noche, luna, mar, faro. Puerto de noche",
        ),
        hallado(
            TipoFuente::Conversacion,
            None,
            0,
            "El eclipse de agosto: ¿desde dónde se verá mejor? — Desde el norte, donde dura casi dos minutos.",
        ),
        hallado(
            TipoFuente::Libro,
            Some(104),
            5,
            "El sol se fue apagando poco a poco, y la multitud se echó a temblar cuando el día se hizo noche.",
        ),
    ]
}

pub(super) fn paleta(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    con_cosas(s);
    buscar::de_muestra(s, PREGUNTA);
    s.llegar.buscar.de_casa.clear();
    s.llegar.buscar.apps.clear();
    s.llegar.buscar.de_fuera.clear();
    s.recuerdos.paleta.texto = PREGUNTA.into();
    s.recuerdos.paleta.hallados = hallados(s);
    s.dialogo = Some(Dialogo::Ordenes {
        texto: TextEdit::new(PREGUNTA),
        elegida: Elegida::default(),
    });
}

pub(super) fn biblioteca(s: &mut State) {
    con_cosas(s);
    s.pantalla = Pantalla::Biblioteca;
    s.biblioteca.sitio = Sitio::Todo;
    s.biblioteca.buscar = TextEdit::new(PREGUNTA);
    s.biblioteca.textos.pedido = PREGUNTA.into();
    s.recuerdos.biblioteca.texto = PREGUNTA.into();
    s.recuerdos.biblioteca.hallados = hallados(s);
    biblioteca::poner_al_dia_ya(s);
}

pub(super) fn asistente(s: &mut State) {
    con_cosas(s);
    s.pantalla = Pantalla::Asistente;
    let mut suyos = hallados(s);
    suyos.truncate(4);
    s.mensajes = crate::mensajes::Mensajes::guardados(vec![
        Mensaje::nuevo(Rol::Usuario, PREGUNTA),
        Mensaje {
            salen: recuerdos::se_ensena(s, PREGUNTA, &suyos),
            ..Mensaje::nuevo(
                Rol::Asistente,
                "Sale en «Le voyage dans la Lune (1902)» (3:05) y en 3 más.",
            )
        },
    ]);
}

pub(super) fn ajustes(s: &mut State) {
    super::ajustes(s);
    s.recuerdos.resumen = ResumenRecuerdos {
        fuentes: 304,
        trozos: 44_000,
        pendientes: 0,
        bytes_en_disco: 59_700_000,
    };
    s.selectores.filtro = TextEdit::new("por dentro");
}
