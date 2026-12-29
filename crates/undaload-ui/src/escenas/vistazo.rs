//! Lo que se enseña de un resultado antes de bajarlo.

use undaload_sources::Category;
use undaload_sources::SourceKind;

use super::{recordar, resultado};
use crate::state::{Resultado, State};
use crate::vista::vistazo::Contenido;

const PRIMERA: &str = "https://images.metmuseum.org/CRDImages/as/original/DP-12345-001.jpg";
const SEGUNDA: &str = "https://images.metmuseum.org/CRDImages/as/original/DP-12345-002.jpg";

fn ficha(s: &mut State) {
    let mut r = de_su_web(
        "Carta náutica del Atlántico",
        SourceKind::Met,
        Category::Recursos,
    );
    r.hit.procedencia.muestras = vec![PRIMERA.into(), SEGUNDA.into()];
    abrir(s, r);
}

/// Algo que da su propia web y no comparte nadie.
fn de_su_web(titulo: &str, fuente: SourceKind, categoria: Category) -> Resultado {
    let mut r = resultado(titulo, fuente, categoria, 0, 0);
    (r.hit.infohash, r.hit.magnet, r.hit.torrent_url) = (None, None, None);
    (r.hit.seeders, r.hit.leechers) = (None, None);
    r.hit.descarga_directa = Some("https://ejemplo.org/obra.zip".to_owned());
    r.hit.source_url = Some("https://ejemplo.org/obra".to_owned());
    r
}

/// Al lado de lo que se ha encontrado, que es donde se abre.
fn abrir(s: &mut State, r: Resultado) {
    super::resultados(s);
    s.abierto = Some(r);
}

pub(super) fn cargado(s: &mut State) {
    ficha(s);
    for (i, url) in [PRIMERA, SEGUNDA].into_iter().enumerate() {
        s.caratulas
            .poner_ejemplo_de_muestra(url, &recordar::estampa(i + 2));
    }
}

pub(super) fn cargando(s: &mut State) {
    ficha(s);
    for url in [PRIMERA, SEGUNDA] {
        s.caratulas.poner_ejemplo_cargando(url);
    }
}

pub(super) fn sin_muestra(s: &mut State) {
    ficha(s);
    if let Some(resultado) = &mut s.abierto {
        resultado.hit.procedencia.muestras.clear();
        resultado.hit.procedencia.miniatura = None;
    }
}

pub(super) fn fallido(s: &mut State) {
    ficha(s);
    for url in [PRIMERA, SEGUNDA] {
        s.caratulas.poner_ejemplo_fallido(url);
    }
}

pub(super) fn audio_directo(s: &mut State) {
    let mut r = de_su_web(
        "Una canción de muestra",
        SourceKind::WikimediaCommons,
        Category::Music,
    );
    r.hit.procedencia.muestra_audio =
        Some("https://upload.wikimedia.org/wikipedia/commons/a/a0/muestra.ogg".to_owned());
    abrir(s, r);
}

pub(super) fn video_peertube(s: &mut State) {
    let mut r = de_su_web(
        "Una película de PeerTube",
        SourceKind::PeerTube,
        Category::Movies,
    );
    r.hit.source_url =
        Some("https://video.example/videos/watch/12345678-1234-1234-1234-123456789012".to_owned());
    let suyo = Contenido {
        video: Some("https://video.example/static/webseed/clip.mp4".to_owned()),
        ..Contenido::default()
    };
    let clave = r.clave();
    abrir(s, r);
    s.detalle_vistazo.insert(clave, suyo);
}

/// Lo que cuenta de su programa quien lo hace, y los archivos de un registro.
pub(super) fn leeme(s: &mut State) {
    ficha(s);
    let Some(r) = &mut s.abierto else { return };
    r.hit.procedencia.muestras.clear();
    r.hit.source = SourceKind::Zenodo;
    let clave = r.clave();
    let suyo = Contenido {
        texto: Some(
            "Carta náutica\nLevantada en 1782 a bordo de la fragata Santa Lucía.\nTrae las sondas en brazas."
                .to_owned(),
        ),
        archivos: ["carta-1782.tif", "sondas/brazas.csv", "LEEME.txt"].map(str::to_owned).into(),
        ..Contenido::default()
    };
    s.detalle_vistazo.insert(clave, suyo);
}

/// Los peores datos: un nombre y una dirección sin espacios, muchas imágenes, muchos archivos y nada más que se sepa.
pub(super) fn largo(s: &mut State) {
    let mut r = de_su_web(
        "Carta_náutica_del_Atlántico_norte_con_las_sondas_en_brazas_levantada_a_bordo_de_la_fragata_Santa_Lucía_1782",
        SourceKind::Zenodo,
        Category::Recursos,
    );
    r.hit.size = None;
    r.hit.added = None;
    r.hit.procedencia.muestra_audio = Some("https://ejemplo.org/sondas.mp3".to_owned());
    r.hit.procedencia.muestra_video = Some("https://ejemplo.org/sondas.mp4".to_owned());
    r.hit.procedencia.muestras = (1..=12)
        .map(|i| PRIMERA.replace("001", &format!("{i:03}")))
        .collect();
    let clave = r.clave();
    let mut archivos = vec![
        "sondas/atlántico_norte/1782/Lámina_náutica_escaneada_a_1200_ppp_sin_comprimir_definitiva_v2.tif".to_owned(),
        "a".to_owned(),
    ];
    archivos.extend((3..=40).map(|i| format!("lámina {i:03}.tif")));
    let suyo = Contenido {
        texto: Some(
            "Se descarga de https://ejemplo.org/registros/1782/atlantico-norte/sondas-en-brazas/version-definitiva?formato=tif&resolucion=1200&idioma=es\n\n深海の地図 🌊 العربية\nTrae las sondas en brazas."
                .to_owned(),
        ),
        archivos,
        ..Contenido::default()
    };
    abrir(s, r);
    s.caratulas
        .poner_ejemplo_de_muestra(PRIMERA, &recordar::estampa(2));
    s.detalle_vistazo.insert(clave, suyo);
}
