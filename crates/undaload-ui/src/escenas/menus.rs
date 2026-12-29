//! El menú del botón derecho sobre cada clase de cosa, abierto donde se pulsaría.

use crate::carpetas::Abierta;
use crate::menus::{Sobre, de_muestra};
use crate::state::{Pantalla, State};

/// Prepara la escena de ese nombre.
fn en(s: &mut State, escena: &str) {
    let suya = super::ESCENAS.iter().find(|(n, _)| *n == escena);
    (suya.expect("la escena existe").1)(s);
    s.entorno.descargas = Some("/Volumes/Archivo/Undaload".into());
}

/// La primera descarga de la que se puede decir eso.
fn descarga(s: &State, que: impl Fn(&State, &crate::state::Fila) -> bool) -> Sobre {
    let filas = s.filas();
    let suya = filas.iter().find(|f| que(s, f)).or(filas.first());
    Sobre::Descarga(suya.map(|f| f.id.clone()).unwrap_or_default())
}

pub(super) fn descarga_bajando(s: &mut State) {
    en(s, "cola-larga");
    let suya = descarga(s, |s, f| s.cola.iter().skip(1).any(|h| *h == f.id));
    de_muestra(s, suya, [420.0, 250.0], &["En la cola"]);
}

pub(super) fn descarga_terminada(s: &mut State) {
    en(s, "descargas-terminadas");
    let suya = descarga(s, |s, f| {
        let hay = crate::descarga::opciones(s, f);
        crate::descarga::ofrece(&hay, crate::descarga::Que::Enviar).is_some()
    });
    de_muestra(s, suya, [420.0, 200.0], &["Vista rápida"]);
}

/// Sus archivos ya no están donde se bajaron.
pub(super) fn descarga_movida(s: &mut State) {
    en(s, "descargas-terminadas");
    s.en_disco
        .insert("a4".into(), undaload_engines::manager::EnDisco::Falta);
    let suya = descarga(s, |_, f| f.id == "a4");
    de_muestra(s, suya, [420.0, 200.0], &["Señalar dónde está…"]);
}

/// Aún no se puede tocar, y dice por qué.
pub(super) fn descarga_sin_analizar(s: &mut State) {
    en(s, "descargas-terminadas");
    let suya = descarga(s, |s, f| {
        let hay = crate::descarga::opciones(s, f);
        hay.iter().any(|o| o.no.is_some())
    });
    de_muestra(s, suya, [420.0, 200.0], &[]);
}

/// Por qué se ordena la lista de Descargas, y si va en columnas.
pub(super) fn orden_de_descargas(s: &mut State) {
    en(s, "descargas-por-tamano");
    s.lista.caben_columnas.set(true);
    de_muestra(s, Sobre::OrdenDeDescargas, [760.0, 150.0], &[]);
}

pub(super) fn varias(s: &mut State) {
    en(s, "elegidas");
    de_muestra(s, Sobre::Elegidas, [480.0, 260.0], &["Pausar"]);
}

pub(super) fn biblioteca(s: &mut State) {
    en(s, "biblioteca-rejilla");
    let id = s.biblioteca.fichas.first().map(|f| f.e.id);
    let suyo = Sobre::Suyos(id.into_iter().collect());
    de_muestra(s, suyo, [380.0, 170.0], &["Clasificar"]);
}

/// Un libro con un Kindle conectado: se le puede enviar, y pasar a EPUB si aún no lo es.
pub(super) fn libro_con_un_kindle(s: &mut State) {
    use undaload_engines::tinta::{Aparato, Marca};
    en(s, "biblioteca-rejilla");
    s.biblioteca.lectores = vec![Aparato {
        marca: Marca::Kindle,
        raiz: "/Volumes/Kindle".into(),
    }];
    let se_pasa = |f: &&std::sync::Arc<crate::biblioteca::Ficha>| {
        undaload_engines::libros::se_pasa_a_epub(&f.e.ruta)
    };
    let id = s.biblioteca.fichas.iter().find(se_pasa).map(|f| f.e.id);
    let suyo = Sobre::Suyos(id.into_iter().collect());
    de_muestra(s, suyo, [380.0, 170.0], &["Copiar y convertir"]);
}

/// Pegado al borde: se da la vuelta, y lo de al lado también.
pub(super) fn biblioteca_en_el_borde(s: &mut State) {
    en(s, "biblioteca-rejilla");
    let id = s.biblioteca.fichas.first().map(|f| f.e.id);
    let suyo = Sobre::Suyos(id.into_iter().collect());
    de_muestra(s, suyo, [1090.0, 700.0], &["Copiar y convertir"]);
}

pub(super) fn musica(s: &mut State) {
    en(s, "musica-canciones");
    let ruta = s.musica.fichas.first().map(|c| c.pieza.ruta.clone());
    let suya = crate::vista::musica::DeMusica::Canciones(ruta.into_iter().collect());
    de_muestra(
        s,
        Sobre::Musica(suya),
        [460.0, 210.0],
        &["Añadir a una lista"],
    );
}

pub(super) fn video(s: &mut State) {
    en(s, "cine-capitulos");
    s.cine.panel = None;
    de_muestra(s, Sobre::Cine, [430.0, 120.0], &["El sonido"]);
}

pub(super) fn imagen(s: &mut State) {
    en(s, "visor-imagen");
    de_muestra(s, Sobre::Visor, [520.0, 180.0], &["Cómo se ve"]);
}

pub(super) fn pdf(s: &mut State) {
    en(s, "lectura-pdf");
    de_muestra(s, Sobre::Visor, [520.0, 160.0], &["Cómo se ve"]);
}

pub(super) fn resultado(s: &mut State) {
    en(s, "resultados");
    let Some(r) = s.resultados.first().cloned() else {
        return;
    };
    let obra = s.grupos.first().map(|g| g.clave.clone());
    de_muestra(
        s,
        Sobre::Resultado(Box::new(r), obra),
        [520.0, 260.0],
        &["Descargar"],
    );
}

pub(super) fn seguido(s: &mut State) {
    en(s, "seguidos");
    let id = s.preferencias.personas.first().map(|p| p.id.clone());
    de_muestra(
        s,
        Sobre::Seguido(id.unwrap_or_default()),
        [120.0, 330.0],
        &[],
    );
}

pub(super) fn carpeta(s: &mut State) {
    en(s, "carpetas-lista");
    let id = s.carpetas.foto.suyas.first().map(|c| c.ficha.id);
    de_muestra(
        s,
        Sobre::Carpeta(Abierta::Suya(id.unwrap_or_default())),
        [460.0, 260.0],
        &["Dejar de compartir…"],
    );
}

pub(super) fn fondo_de_descargas(s: &mut State) {
    en(s, "descargas");
    let suyo = Sobre::Fondo(Pantalla::Descargas);
    de_muestra(s, suyo, [560.0, 360.0], &["Al acabar todo"]);
}

pub(super) fn fondo_de_biblioteca(s: &mut State) {
    en(s, "biblioteca-rejilla");
    let suyo = Sobre::Fondo(Pantalla::Biblioteca);
    de_muestra(s, suyo, [560.0, 300.0], &["Ordenar por"]);
}

pub(super) fn fondo_de_buscar(s: &mut State) {
    en(s, "inicio");
    de_muestra(s, Sobre::Fondo(Pantalla::Buscar), [620.0, 420.0], &[]);
}

pub(super) fn marca(s: &mut State) {
    en(s, "descargas");
    de_muestra(s, Sobre::Marca, [130.0, 44.0], &[]);
}

pub(super) fn disco(s: &mut State) {
    en(s, "descargas");
    de_muestra(s, Sobre::Disco, [80.0, 715.0], &["Hacer sitio"]);
}

pub(super) fn conexion(s: &mut State) {
    en(s, "descargas");
    de_muestra(s, Sobre::Conexion, [80.0, 688.0], &[]);
}

pub(super) fn aviso(s: &mut State) {
    en(s, "descargas");
    s.avisos_detras.clear();
    s.aviso = None;
    s.avisar_de(
        crate::state::Tono::Mal(crate::errores::Sujeto::LaApp),
        "No se pudo guardar «Sintel»",
        "El disco está lleno",
    );
    if let Some(a) = &mut s.aviso {
        a.lleva = Some(crate::errores::Lleva::HacerSitio);
        let suyo = Sobre::Aviso(Box::new(a.clone()));
        de_muestra(s, suyo, [620.0, 560.0], &[]);
    }
}
