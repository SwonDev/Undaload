//! Lo que se trae de una obra al abrir su ficha: de cada fuente, lo que da ella misma. Cada petición va por donde van las
//! fichas (por Tor, en privado), con su tope y su plazo, y lo que tarda más llega después sin que se espere por ello.

use undaload_sources::abierto::Proyecto;
use undaload_sources::adaptadores;
use undaload_sources::explorar::Escrito;
use undaload_sources::fichas::detalle;
use undaload_sources::hit::SearchHit;
use undaload_sources::por_dentro::{
    PorDentro, Publicada, Que, archive, gutenberg, otras, repositorio,
};
use undaload_sources::{Category, SourceKind};

use super::{
    ClaseMuestra, InfraRed, Pide, bases, id_de_gutenberg, imagenes_del_readme, url_readme,
};
use crate::state::Resultado;
use crate::vista::vistazo::Contenido;

/// Con lo que empieza un libro viene su índice.
const PRINCIPIO: usize = 160 * 1024;
/// El libro entero, si hay que buscar en él los títulos de sus capítulos.
const LIBRO: usize = 6 * 1024 * 1024;
/// Los de una colección grande ocupan mucho.
const METADATOS: usize = 2 * 1024 * 1024;
/// Obras de su autor que se enseñan.
const DEL_AUTOR: usize = 5;
/// Preguntas que se le dejan a la persona de las que admite GitHub en una hora: buscar y descargar van antes.
const PARA_LA_PERSONA: usize = 15;

/// Lee lo escrito fuera de la ventana y lo deja listo para enseñar.
async fn listo(dentro: PorDentro, del_autor: (Vec<SearchHit>, usize)) -> Option<Contenido> {
    tokio::task::spawn_blocking(move || Contenido::de(dentro, del_autor))
        .await
        .ok()
}

impl InfraRed {
    async fn texto_de_la_ficha(&self, kind: SourceKind, url: &str, pide: Pide) -> Option<String> {
        let bytes = self.de_la_ficha(kind, url, pide).await?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Un libro de Gutenberg: su ficha, cómo empieza, su índice y lo demás de quien lo escribió, que ya está en el Mac.
    pub(super) async fn dentro_de_un_libro(&self, r: &Resultado) -> Option<Contenido> {
        const KIND: SourceKind = SourceKind::Gutenberg;
        let id = id_de_gutenberg(r.hit.source_url.as_deref()?)?;
        let (de_ficha, del_libro) = (gutenberg::ruta_de_ficha(id), gutenberg::ruta_del_libro(id));
        let (ficha, principio, del_autor) = tokio::join!(
            self.texto_de_la_ficha(KIND, &de_ficha, Pide::un_texto(256 * 1024, false)),
            self.texto_de_la_ficha(KIND, &del_libro, Pide::un_texto(PRINCIPIO, true)),
            self.del_mismo_autor(r),
        );
        if ficha.is_none() && principio.is_none() {
            return None;
        }
        let mut dentro = ficha.map_or_else(PorDentro::default, |f| gutenberg::leer_ficha(&f));
        if let Some(html) = principio {
            poner_el_principio(&mut dentro, gutenberg::leer_libro(&html));
        }
        listo(dentro, del_autor).await
    }

    /// Las demás obras de quien firma esta, y cuántas hay. Sale del catálogo: no se le pregunta a nadie.
    async fn del_mismo_autor(&self, r: &Resultado) -> (Vec<SearchHit>, usize) {
        let nada = (Vec::new(), 0);
        let Some(autor) = r.hit.procedencia.autor.clone().filter(|a| !a.is_empty()) else {
            return nada;
        };
        let ruta = format!(
            "/catalogo?q={}&idioma=es",
            undaload_sources::magnet::encode_component(&autor)
        );
        let Ok(cuerpo) = self.en_gutenberg(&ruta).await else {
            return nada;
        };
        let hits = adaptadores::parsear(SourceKind::Gutenberg, &cuerpo, "").unwrap_or_default();
        let suyas = |h: &&SearchHit| h.procedencia.autor.as_deref() == Some(autor.as_str());
        let total = adaptadores::contar(SourceKind::Gutenberg, &ruta, &cuerpo)
            .and_then(|c| c.total)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or_default();
        let otras: Vec<SearchHit> = hits
            .iter()
            .filter(suyas)
            .filter(|h| h.source_url != r.hit.source_url)
            .take(DEL_AUTOR)
            .cloned()
            .collect();
        (otras, total)
    }

    /// Algo de Internet Archive o de LibriVox: todo va en sus metadatos.
    pub(super) async fn dentro_de_archive(&self, kind: SourceKind, id: &str) -> Option<Contenido> {
        let url = format!("https://archive.org/metadata/{id}");
        let bytes = self
            .de_la_ficha(kind, &url, Pide::un_texto(METADATOS, false))
            .await?;
        let id = id.to_owned();
        tokio::task::spawn_blocking(move || {
            let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
            let archivos = v["files"].as_array()?;
            let muestra = |clase| super::muestra_de_archive(&id, archivos, clase);
            let (audio, video) = (muestra(ClaseMuestra::Audio), muestra(ClaseMuestra::Video));
            Some(Contenido {
                audio,
                video,
                ..Contenido::de(archive::leer(&id, &v), (Vec::new(), 0))
            })
        })
        .await
        .ok()
        .flatten()
    }

    /// Un programa de una forja: lo que cuenta su autor, sus capturas y lo que cambia en cada versión.
    pub(super) async fn dentro_de_un_proyecto(&self, p: &Proyecto) -> Option<Contenido> {
        let leeme = async {
            let (url, base) = url_readme(p)?;
            let marcado = self
                .texto_de_la_ficha(p.forja, &url, Pide::un_texto(128 * 1024, true))
                .await?;
            Some((marcado, base))
        };
        let (leeme, versiones) = tokio::join!(leeme, self.versiones_publicadas(p));
        if leeme.is_none() && versiones.is_empty() {
            return None;
        }
        let mut dentro = PorDentro {
            versiones,
            ..PorDentro::default()
        };
        if let Some((marcado, base)) = leeme {
            dentro.imagenes = imagenes_del_readme(&marcado, &base);
            dentro
                .textos
                .push((Que::Cuenta, Escrito::de_markdown(&marcado)));
        }
        listo(dentro, (Vec::new(), 0)).await
    }

    /// Sus últimas versiones, si después quedan preguntas de sobra para lo que pida la persona.
    async fn versiones_publicadas(&self, p: &Proyecto) -> Vec<Publicada> {
        let Some(ruta) = repositorio::ruta_de_versiones(p) else {
            return Vec::new();
        };
        let Some(base) = bases(p.forja).and_then(|b| b.first()) else {
            return Vec::new();
        };
        let url = format!("{base}{ruta}");
        if self
            .fichas
            .sobran(&url)
            .is_some_and(|n| n <= PARA_LA_PERSONA)
        {
            return Vec::new();
        }
        let cuerpo = self
            .texto_de_la_ficha(p.forja, &url, Pide::un_texto(512 * 1024, false))
            .await;
        cuerpo.map_or_else(Vec::new, |c| repositorio::leer_versiones(p, &c))
    }

    /// Una película o una serie: de qué va y quién sale, según las fichas públicas. Su título ya había salido al buscarla.
    pub(super) async fn dentro_de_una_obra(&self, r: &Resultado) -> Option<Contenido> {
        const PLAZO: std::time::Duration = std::time::Duration::from_secs(20);
        let que = match r.hit.category {
            Category::Movies => detalle::Que::Pelicula,
            _ => detalle::Que::Serie,
        };
        let leido = crate::entera::leido(r);
        let titulo = leido.lectura.nombre.join(" ");
        let red = self.transporte_de_obras()?;
        let pregunta = detalle::averiguar(red.as_ref(), &titulo, leido.lectura.año, que);
        // Si hay varias que se llaman así no se elige ninguna: una ficha que no es la suya es peor que nada.
        let detalle::Hallada::Una(d) = tokio::time::timeout(PLAZO, pregunta).await.ok()?.ok()?
        else {
            return None;
        };
        listo(
            undaload_sources::por_dentro::de_una_obra(&d),
            (Vec::new(), 0),
        )
        .await
    }

    /// Las que lo cuentan todo en una respuesta o en dos.
    pub(super) async fn dentro_de_las_demas(&self, r: &Resultado) -> Option<Contenido> {
        let kind = r.hit.source;
        let direcciones = otras::direcciones(&r.hit);
        let pedir = |url: Option<&String>| {
            let url = url.cloned();
            async move {
                let bytes = self
                    .de_la_ficha(kind, &url?, Pide::un_texto(METADATOS, false))
                    .await?;
                serde_json::from_slice::<serde_json::Value>(&bytes).ok()
            }
        };
        let (una, dos) = tokio::join!(pedir(direcciones.first()), pedir(direcciones.get(1)));
        // Sin la principal no hay ficha.
        let hay = [una?, dos.unwrap_or_default()];
        let video = (kind == SourceKind::PeerTube)
            .then(|| video_de_peertube(r, &hay[0]))
            .flatten();
        let suyo = listo(otras::leer(kind, &hay), (Vec::new(), 0)).await?;
        Some(Contenido { video, ..suyo })
    }

    /// Una imagen o un vídeo de la NASA: su descripción va aparte de sus archivos.
    pub(super) async fn dentro_de_la_nasa(&self, r: &Resultado) -> Option<Contenido> {
        let pagina = r.hit.source_url.as_deref()?;
        let es_video = r.hit.category == Category::Movies;
        let url = if es_video {
            adaptadores::url_coleccion(pagina)
        } else {
            adaptadores::url_coleccion_de_imagen(pagina)
        }?;
        let archivos =
            self.texto_de_la_ficha(SourceKind::Nasa, &url, Pide::un_texto(96 * 1024, false));
        let (archivos, suyo) = tokio::join!(archivos, self.dentro_de_las_demas(r));
        if archivos.is_none() && suyo.is_none() {
            return None;
        }
        let mut contenido = suyo.unwrap_or_else(|| Contenido {
            llegado: true,
            ..Contenido::default()
        });
        let archivos = archivos.unwrap_or_default();
        if es_video {
            contenido.video = adaptadores::video_de_coleccion(&archivos);
        } else {
            contenido.imagenes = adaptadores::imagen_de_coleccion(&archivos)
                .into_iter()
                .collect();
        }
        Some(contenido)
    }

    /// Lo que se deja para después de enseñar lo demás: los títulos de los capítulos, cuando su índice solo trae números. Por
    /// Tor no se baja un libro entero para eso.
    pub(crate) async fn completar_vistazo(
        &self,
        r: &Resultado,
        hay: &Contenido,
        privada: bool,
    ) -> Option<Contenido> {
        if r.hit.source != SourceKind::Gutenberg || !hay.dentro.faltan_titulos || privada {
            return None;
        }
        let id = id_de_gutenberg(r.hit.source_url.as_deref()?)?;
        let html = self
            .texto_de_la_ficha(
                SourceKind::Gutenberg,
                &gutenberg::ruta_del_libro(id),
                Pide {
                    plazo: super::PLAZO_DE_UN_TROZO,
                    ..Pide::un_texto(LIBRO, false)
                },
            )
            .await?;
        let entero = tokio::task::spawn_blocking(move || gutenberg::leer_libro(&html))
            .await
            .ok()?;
        let mut nuevo = hay.clone();
        nuevo.dentro.faltan_titulos = false;
        nuevo.dentro.indice = if entero.solo_numeros {
            Vec::new()
        } else {
            entero.indice
        };
        Some(nuevo)
    }
}

/// El vídeo de una ficha de PeerTube, si está en su propio servidor.
fn video_de_peertube(r: &Resultado, v: &serde_json::Value) -> Option<String> {
    let pagina = r.hit.source_url.as_deref()?;
    adaptadores::enlaces_de_ficha(&v.to_string())
        .ok()?
        .into_iter()
        .find_map(|enlace| match enlace {
            adaptadores::EnlacePeerTube::Directa(url)
                if super::medio_admitido(SourceKind::PeerTube, Some(pagina), &url) =>
            {
                Some(url)
            }
            _ => None,
        })
}

fn poner_el_principio(dentro: &mut PorDentro, suyo: gutenberg::Principio) {
    dentro.faltan_titulos = suyo.solo_numeros;
    dentro.indice = suyo.indice;
    if !suyo.comienzo.is_empty() {
        // Es texto corriente: lo que parezca una marca es del libro.
        dentro.comienzo = suyo.comienzo;
    }
}
