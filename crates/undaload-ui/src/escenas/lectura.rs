//! Escenas del lector, los documentos y las fichas. Los textos son de dominio público.

use crate::state::State;
use crate::visor::documento::muestras::{self, Libro, Tomo};

pub(super) fn libro(s: &mut State) {
    muestras::libro(s, Libro::Pagina);
}

/// En japonés, de arriba abajo y de derecha a izquierda.
pub(super) fn libro_vertical(s: &mut State) {
    muestras::libro(s, Libro::Vertical);
}

/// Con el panel de la letra abierto, donde se cambia.
pub(super) fn libro_vertical_letra(s: &mut State) {
    muestras::libro(s, Libro::Vertical);
    crate::visor::documento::abrir_la_letra(s);
}

/// Un libro en su propia ventana: `--window lectura`. En la de la app hay otro.
pub(super) fn libro_aparte(s: &mut State) {
    muestras::libro(s, Libro::Pagina);
    crate::visor::otras::de_muestra(s);
    muestras::libro(s, Libro::Pagina);
}

pub(super) fn libro_curva(s: &mut State) {
    muestras::libro(s, Libro::Curva);
}

/// La misma, en un papel oscuro.
pub(super) fn libro_curva_noche(s: &mut State) {
    s.preferencias.lectura.papel = crate::visor::documento::PAPEL_DE_NOCHE;
    muestras::libro(s, Libro::Curva);
}

pub(super) fn libro_desliza(s: &mut State) {
    muestras::libro(s, Libro::Desliza);
}

pub(super) fn libro_fin(s: &mut State) {
    muestras::libro(s, Libro::Fin);
}

pub(super) fn libro_letra(s: &mut State) {
    muestras::libro(s, Libro::Letra);
}

pub(super) fn libro_mio(s: &mut State) {
    muestras::libro(s, Libro::Mio);
}

pub(super) fn libro_indice(s: &mut State) {
    muestras::libro(s, Libro::Indice);
}

pub(super) fn libro_buscar(s: &mut State) {
    muestras::libro(s, Libro::Buscar);
}

pub(super) fn libro_apuntes(s: &mut State) {
    muestras::libro(s, Libro::Apuntes);
}

pub(super) fn libro_otra_edicion(s: &mut State) {
    muestras::libro(s, Libro::OtraEdicion);
}

pub(super) fn libro_nota(s: &mut State) {
    muestras::libro(s, Libro::Nota);
}

pub(super) fn libro_escribir(s: &mut State) {
    muestras::libro(s, Libro::Escribir);
}

pub(super) fn libro_seleccion(s: &mut State) {
    muestras::libro(s, Libro::Seleccion);
}

pub(super) fn libro_dislexia(s: &mut State) {
    muestras::libro(s, Libro::Dislexia);
}

pub(super) fn libro_separadas(s: &mut State) {
    muestras::libro(s, Libro::Separadas);
}

pub(super) fn libro_todas(s: &mut State) {
    muestras::libro(s, Libro::Todas);
}

pub(super) fn libro_preguntar(s: &mut State) {
    muestras::libro(s, Libro::Preguntar);
}

pub(super) fn libro_sin_cargar(s: &mut State) {
    muestras::libro(s, Libro::SinCargar);
}

pub(super) fn libro_traducir(s: &mut State) {
    muestras::libro(s, Libro::Traducir);
}

pub(super) fn libro_falta_traducir(s: &mut State) {
    muestras::libro(s, Libro::FaltaTraducir);
}

pub(super) fn libro_seguido(s: &mut State) {
    muestras::libro(s, Libro::Seguido);
}

pub(super) fn libro_lamina(s: &mut State) {
    muestras::libro(s, Libro::Lamina);
}

pub(super) fn libro_medio(s: &mut State) {
    muestras::libro(s, Libro::Medio);
}

pub(super) fn libro_ficha(s: &mut State) {
    muestras::libro(s, Libro::Ficha);
}

pub(super) fn enciclopedia(s: &mut State) {
    muestras::enciclopedia(s, Tomo::Articulo);
}

pub(super) fn enciclopedia_buscar(s: &mut State) {
    muestras::enciclopedia(s, Tomo::Buscar);
}

pub(super) fn enciclopedia_indice(s: &mut State) {
    muestras::enciclopedia(s, Tomo::Indice);
}

pub(super) fn enciclopedia_ficha(s: &mut State) {
    muestras::enciclopedia(s, Tomo::Ficha);
}

pub(super) fn informe(s: &mut State) {
    muestras::informe(s);
}

pub(super) fn codigo(s: &mut State) {
    muestras::codigo(s);
}

pub(super) fn subtitulos(s: &mut State) {
    muestras::subtitulos(s);
}

pub(super) fn tabla(s: &mut State) {
    muestras::tabla(s);
}

pub(super) fn json(s: &mut State) {
    muestras::json(s);
}

pub(super) fn torrent(s: &mut State) {
    muestras::torrent(s);
}

pub(super) fn largo(s: &mut State) {
    muestras::largo(s);
}

pub(super) fn previa(s: &mut State) {
    muestras::previa(s);
}

pub(super) fn pieza(s: &mut State) {
    muestras::pieza(s, false);
}

pub(super) fn pieza_aristas(s: &mut State) {
    muestras::pieza(s, true);
}

pub(super) fn desconocido(s: &mut State) {
    muestras::desconocido(s);
}

pub(super) fn incompleto(s: &mut State) {
    muestras::incompleto(s);
}

pub(super) fn que_es(s: &mut State) {
    muestras::que_es(s);
}

pub(super) fn pdf(s: &mut State) {
    muestras::pdf(s, "");
}

pub(super) fn pdf_pasando(s: &mut State) {
    muestras::pdf(s, "pasa");
}

pub(super) fn pdf_minis(s: &mut State) {
    muestras::pdf(s, "minis");
}

/// Con las primeras páginas numeradas en romanos.
pub(super) fn pdf_numeros(s: &mut State) {
    muestras::pdf(s, "numeros");
}

/// Con un formulario a medio rellenar.
pub(super) fn pdf_formulario(s: &mut State) {
    muestras::pdf(s, "formulario");
}

pub(super) fn pdf_indice(s: &mut State) {
    muestras::pdf(s, "indice");
}

pub(super) fn pdf_buscar(s: &mut State) {
    muestras::pdf(s, "buscar");
}

pub(super) fn pdf_marcas(s: &mut State) {
    muestras::pdf(s, "marcas");
}

pub(super) fn pdf_preguntar(s: &mut State) {
    muestras::pdf(s, "preguntar");
}

pub(super) fn pdf_seleccion(s: &mut State) {
    muestras::pdf(s, "seleccion");
}
