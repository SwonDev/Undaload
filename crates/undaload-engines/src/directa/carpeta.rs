//! Ver una carpeta de este Mac, o de un servidor que tenga puesto en el Finder, y traer un archivo de ella. Solo de las que la
//! persona ha añadido como fuente, y sin salir de ahí: ni con «..» ni por un enlace que lleve fuera.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use reqwest::Url;

use super::ftp::{EnFtp, MAX_COSAS, SinLista, nombre_sano, sin_lista};
use super::*;

const NO_ESTA: &str = "Esa carpeta no está. Si es de otro equipo o de un disco, conéctalo antes";

/// ¿Es de una carpeta de este Mac?
pub(super) fn es_de_carpeta(url: &str) -> bool {
    url.get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("file:///"))
}

impl Accesos {
    /// Dónde está de verdad, si es de una de las carpetas de la persona.
    fn en_una_carpeta(&self, url: &str) -> Option<PathBuf> {
        let ruta = Url::parse(url).ok()?.to_file_path().ok()?;
        let suya = |c: &str| Url::parse(c).ok()?.to_file_path().ok()?.canonicalize().ok();
        // Al final del todo y no antes: lo que se compara es a donde llevan los enlaces.
        let de_verdad = ruta.canonicalize().ok()?;
        self.carpetas()
            .iter()
            .filter_map(|c| suya(c))
            .any(|c| de_verdad.starts_with(c))
            .then_some(de_verdad)
    }

    /// ¿La ha añadido? Sin mirar el disco: un servidor apagado haría esperar.
    pub(super) fn es_de_una_carpeta(&self, url: &str) -> bool {
        let de = |u: &str| Url::parse(u).ok()?.to_file_path().ok();
        es_de_carpeta(url)
            && de(url).is_some_and(|ruta| {
                let sube = ruta
                    .components()
                    .any(|c| c == std::path::Component::ParentDir);
                !sube
                    && self
                        .carpetas()
                        .iter()
                        .filter_map(|c| de(c))
                        .any(|c| ruta.starts_with(c))
            })
    }
}

/// Lo que se hace con el disco, aparte: una carpeta de red puede tardar.
async fn en_el_disco<T: Send + 'static>(
    que: impl FnOnce() -> Option<T> + Send + 'static,
) -> std::result::Result<T, ErrorIntento> {
    let fin = tokio::time::timeout(TIMEOUT_LECTURA, tokio::task::spawn_blocking(que)).await;
    fin.ok()
        .and_then(std::result::Result::ok)
        .flatten()
        .ok_or_else(|| ErrorIntento::Perdido(NO_ESTA.to_owned()))
}

fn lo_que_hay(carpeta: &Path) -> Option<Vec<EnFtp>> {
    let hay = std::fs::read_dir(carpeta).ok()?;
    let una = |e: std::fs::DirEntry| {
        let nombre = nombre_sano(&e.file_name().into_string().ok()?)?;
        // Lo escondido es del sistema o de otros programas.
        if nombre.starts_with('.') {
            return None;
        }
        // Un enlace no se sigue.
        let datos = e.metadata().ok()?;
        (datos.is_dir() || datos.is_file()).then(|| EnFtp {
            nombre,
            carpeta: datos.is_dir(),
            tamano: datos.is_file().then_some(datos.len()),
        })
    };
    let mut todo: Vec<EnFtp> = hay.flatten().filter_map(una).take(MAX_COSAS).collect();
    todo.sort_by(|a, b| a.nombre.cmp(&b.nombre));
    Some(todo)
}

impl Directas {
    async fn de_la_carpeta(&self, url: &str) -> std::result::Result<PathBuf, ErrorIntento> {
        let (accesos, url) = (self.inner.accesos.clone(), url.trim().to_owned());
        en_el_disco(move || accesos.en_una_carpeta(&url)).await
    }

    /// Lo que hay en una carpeta de este Mac. `url` acaba en «/».
    ///
    /// # Errors
    /// Si no está o no es de las suyas, dicho para la persona.
    pub async fn listar_carpeta(&self, url: &str) -> std::result::Result<Vec<EnFtp>, SinLista> {
        let mirar = async {
            let carpeta = self.de_la_carpeta(url).await?;
            en_el_disco(move || lo_que_hay(&carpeta)).await
        };
        mirar.await.map_err(sin_lista)
    }

    pub(super) async fn sondear_carpeta(&self, url: &str) -> Result<Sondeo> {
        let mirar = async {
            let ruta = self.de_la_carpeta(url).await?;
            en_el_disco(move || {
                let datos = ruta.metadata().ok().filter(std::fs::Metadata::is_file)?;
                Some(Sondeo::Archivo(Archivo {
                    nombre: ruta
                        .file_name()
                        .map(|n| sanear_nombre(&n.to_string_lossy())),
                    tamano: Some(datos.len()),
                }))
            })
            .await
        };
        mirar
            .await
            .map_err(|e: ErrorIntento| e.into_motivo().into())
    }

    /// Lo copia, o lo que le falte si sigue siendo el mismo. El suyo no se toca.
    pub(super) async fn traer_de_carpeta(
        &self,
        ctx: IntentoArchivo<'_>,
    ) -> std::result::Result<(), ErrorIntento> {
        let ruta = self.de_la_carpeta(ctx.url_archivo).await?;
        let (mut datos, mide, fecha) = en_el_disco({
            let ruta = ruta.clone();
            move || {
                let abierto = std::fs::File::open(&ruta).ok()?;
                let datos = abierto.metadata().ok().filter(std::fs::Metadata::is_file)?;
                let fecha = datos.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
                Some((abierto, datos.len(), fecha.as_nanos().to_string()))
            }
        })
        .await?;
        let nombre = ruta
            .file_name()
            .map(|n| sanear_nombre(&n.to_string_lossy()));
        let (id, carpeta) = (ctx.id, ctx.carpeta);
        let sitio = self
            .preparar_sitio(ctx, nombre, Some(mide), Some(fecha))
            .await?;
        if sitio.desde > 0 {
            use std::io::Seek;
            datos
                .seek(std::io::SeekFrom::Start(sitio.desde))
                .map_err(|e| error_io_directa(&e, &ruta))?;
        }
        let mut datos = tokio::fs::File::from_std(datos);
        let hecho = self.recibir(id, carpeta, &sitio, &mut datos).await?;
        if hecho < mide {
            return Err(ErrorIntento::Perdido(NO_ESTA.to_owned()));
        }
        self.finalizar_descarga(id, carpeta, sitio.ruta_final, sitio.ruta_parcial, hecho)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::directa::pruebas::{dir_temporal, esperar_estado};

    fn de(ruta: &Path) -> String {
        Url::from_file_path(ruta).expect("dirección").into()
    }

    #[tokio::test]
    async fn se_ve_y_se_trae_solo_de_la_que_ha_anadido() {
        let suya = dir_temporal("carpeta suya");
        let otra = dir_temporal("carpeta-otra");
        std::fs::write(otra.join("ajeno.pdf"), "x").expect("se escribe");
        std::fs::create_dir(suya.join("Mapas")).expect("se crea");
        std::fs::write(suya.join("guía de faros.pdf"), vec![7_u8; 300_000]).expect("se escribe");
        std::fs::write(suya.join(".secreto.pdf"), "x").expect("se escribe");
        std::os::unix::fs::symlink(&otra, suya.join("lejos")).expect("se enlaza");
        let d = Directas::nueva_para_pruebas(&dir_temporal("carpeta-estado"));
        let raiz = format!("{}/", de(&suya).trim_end_matches('/'));
        assert!(d.listar_carpeta(&raiz).await.is_err(), "sin añadirla, no");
        d.accesos().poner_servidor(raiz.trim_end_matches('/'), true);
        let nombres: Vec<String> = d
            .listar_carpeta(&raiz)
            .await
            .expect("se ve")
            .into_iter()
            .map(|e| e.nombre)
            .collect();
        assert_eq!(nombres, ["Mapas", "guía de faros.pdf"]);
        let destino = dir_temporal("carpeta-destino");
        // Por un enlace, subiendo, y con la barra escondida.
        for fuera in [
            format!("{raiz}lejos/ajeno.pdf"),
            format!(
                "{raiz}../{}/ajeno.pdf",
                otra.file_name().expect("nombre").to_string_lossy()
            ),
            format!(
                "{raiz}..%2F{}%2Fajeno.pdf",
                otra.file_name().expect("nombre").to_string_lossy()
            ),
            de(&otra.join("ajeno.pdf")),
        ] {
            assert!(d.mirar_archivo(&fuera).await.is_err(), "{fuera}");
        }
        assert!(
            d.agregar(&de(&otra.join("ajeno.pdf")), None, destino.clone())
                .is_err()
        );
        let url = de(&suya.join("guía de faros.pdf"));
        let id = d.agregar(&url, None, destino.clone()).expect("alta");
        esperar_estado(&d, &id, EstadoDescarga::Completada).await;
        let traido = std::fs::read(destino.join("guía de faros.pdf")).expect("está");
        assert_eq!(traido.len(), 300_000);
        assert!(suya.join("guía de faros.pdf").exists());
        for c in [suya, otra, destino] {
            let _ = std::fs::remove_dir_all(c);
        }
    }
}
