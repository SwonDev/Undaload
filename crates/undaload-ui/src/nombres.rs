//! Cómo se llama lo de dentro de un torrent, antes de bajarlo y después. Se cambia en el disco; lo
//! que se comparte sigue llamándose igual para los demás.

use std::path::{Component, Path, PathBuf};

use rune::TextEdit;
use undaload_engines::EngineKind;
use undaload_engines::manager::NombresTorrent;
use undaload_engines::rqbit::{nombre_limpio, renombrar_nodo};

use crate::errores::Sujeto;
use crate::state::{Dialogo, State};

/// Los nombres de un torrent, cada uno en su campo.
#[derive(Clone, Debug, Default)]
pub struct Arbol {
    /// La carpeta de la descarga, si tiene, y después lo de dentro en orden.
    pub filas: Vec<Fila>,
    /// Los archivos como se llaman ahora, con su número.
    actuales: Vec<(usize, PathBuf)>,
}

/// Un archivo o una carpeta.
#[derive(Clone, Debug)]
pub struct Fila {
    /// Donde está dentro de la carpeta de la descarga; `None` para ella misma.
    nodo: Option<PathBuf>,
    /// Cuántas carpetas tiene por encima.
    pub nivel: usize,
    /// Si es una carpeta.
    pub es_carpeta: bool,
    /// Extensión con su punto. No se cambia: dice qué es el archivo.
    pub extension: String,
    /// Cómo se llama ahora, sin la extensión.
    actual: String,
    /// Cómo venía en el torrent, sin la extensión.
    original: String,
    /// Lo escrito.
    pub campo: TextEdit,
}

impl Fila {
    fn nueva(
        nodo: Option<PathBuf>,
        nivel: usize,
        es_carpeta: bool,
        actual: &str,
        original: &str,
    ) -> Self {
        let extension = Path::new(actual)
            .extension()
            .filter(|_| !es_carpeta)
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        let sin = |nombre: &str| nombre.strip_suffix(&extension).unwrap_or(nombre).to_owned();
        let actual = sin(actual);
        Self {
            nodo,
            nivel,
            es_carpeta,
            campo: TextEdit::new(&*actual),
            original: sin(original),
            actual,
            extension,
        }
    }

    /// Cómo venía en el torrent, si no es lo que hay escrito.
    #[must_use]
    pub fn venia(&self) -> Option<String> {
        (self.campo.text.trim() != self.original)
            .then(|| format!("{}{}", self.original, self.extension))
    }

    fn escrito(&self) -> Option<String> {
        let texto = self.campo.text.trim();
        (!texto.is_empty() && texto != self.actual).then(|| format!("{texto}{}", self.extension))
    }
}

fn partes(ruta: &Path) -> Vec<String> {
    ruta.components()
        .filter_map(|c| match c {
            Component::Normal(n) => Some(n.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect()
}

impl Arbol {
    /// De los archivos como están y como venían. `carpeta`: la propia de la descarga, como se llama
    /// y como venía.
    pub fn nuevo(
        actuales: Vec<(usize, PathBuf)>,
        originales: &[(usize, PathBuf)],
        carpeta: Option<(String, String)>,
    ) -> Self {
        let mut filas: Vec<Fila> = carpeta
            .map(|(actual, original)| Fila::nueva(None, 0, true, &actual, &original))
            .into_iter()
            .collect();
        let base = filas.len();
        let mut ordenados = actuales.clone();
        ordenados.sort_by_key(|(_, ruta)| partes(ruta));
        let mut vistas: Vec<PathBuf> = Vec::new();
        for (indice, ruta) in &ordenados {
            let nombres = partes(ruta);
            let venia = originales
                .iter()
                .find(|(i, _)| i == indice)
                .map_or_else(|| nombres.clone(), |(_, r)| partes(r));
            let mut hasta = PathBuf::new();
            for (nivel, nombre) in nombres.iter().enumerate() {
                hasta.push(nombre);
                let es_carpeta = nivel + 1 < nombres.len();
                if es_carpeta && vistas.contains(&hasta) {
                    continue;
                }
                if es_carpeta {
                    vistas.push(hasta.clone());
                }
                filas.push(Fila::nueva(
                    Some(hasta.clone()),
                    nivel + base,
                    es_carpeta,
                    nombre,
                    venia.get(nivel).unwrap_or(nombre),
                ));
            }
        }
        Self { filas, actuales }
    }

    /// Los de un torrent de la lista.
    fn de(nombres: NombresTorrent) -> Self {
        Self::nuevo(nombres.actuales, &nombres.originales, nombres.carpeta)
    }

    /// Escribe en cada campo un nombre sin las etiquetas de la versión. Donde dos quedarían
    /// iguales, se queda el de ahora. Dice si ha cambiado alguno.
    pub fn proponer(&mut self) -> bool {
        let antes: Vec<String> = self.filas.iter().map(|f| f.campo.text.clone()).collect();
        for fila in &mut self.filas {
            let entero = format!("{}{}", fila.campo.text.trim(), fila.extension);
            if let Some(limpio) = nombre_limpio(&entero, !fila.es_carpeta) {
                let sin = limpio.strip_suffix(&fila.extension).unwrap_or(&limpio);
                fila.campo = TextEdit::new(sin);
            }
        }
        // Deshacer una propuesta puede destapar otro choque: se repite hasta que no quede ninguno.
        loop {
            let sitios: Vec<(Option<PathBuf>, String)> = self
                .filas
                .iter()
                .map(|f| {
                    let nombre = format!("{}{}", f.campo.text.trim(), f.extension);
                    let dentro = f.nodo.as_deref().and_then(Path::parent);
                    (dentro.map(Path::to_path_buf), nombre.to_lowercase())
                })
                .collect();
            let chocan: Vec<usize> = (0..self.filas.len())
                .filter(|&i| self.filas[i].campo.text != antes[i])
                .filter(|&i| {
                    sitios
                        .iter()
                        .enumerate()
                        .any(|(j, s)| j != i && *s == sitios[i])
                })
                .collect();
            if chocan.is_empty() {
                return self
                    .filas
                    .iter()
                    .zip(&antes)
                    .any(|(f, antes)| f.campo.text != *antes);
            }
            for i in chocan {
                self.filas[i].campo = TextEdit::new(&*antes[i]);
            }
        }
    }

    /// Vuelve a escribir en cada campo el nombre que traía.
    pub fn como_venian(&mut self) {
        for fila in &mut self.filas {
            fila.campo = TextEdit::new(&*fila.original);
        }
    }

    /// ¿Están todos los campos con el nombre que traían?
    pub fn esta_como_venia(&self) -> bool {
        self.filas.iter().all(|f| f.campo.text == f.original)
    }

    /// ¿Se ha escrito algún nombre?
    pub fn tocado(&self) -> bool {
        self.filas.iter().any(|f| f.campo.text.trim() != f.actual)
    }

    /// Qué cambia dentro, en el orden en que hay que hacerlo: lo de una carpeta antes que ella.
    #[must_use]
    pub fn cambios(&self) -> Vec<(PathBuf, String)> {
        let mut cambios: Vec<(usize, PathBuf, String)> = self
            .filas
            .iter()
            .filter_map(|f| Some((f.nivel, f.nodo.clone()?, f.escrito()?)))
            .collect();
        cambios.sort_by_key(|(nivel, ..)| std::cmp::Reverse(*nivel));
        cambios
            .into_iter()
            .map(|(_, nodo, nuevo)| (nodo, nuevo))
            .collect()
    }

    /// El nombre pedido para la carpeta de la descarga.
    #[must_use]
    pub fn carpeta(&self) -> Option<String> {
        self.filas.iter().find(|f| f.nodo.is_none())?.escrito()
    }

    /// Que lo escrito se pueda poner: ningún nombre vacío, imposible o repetido.
    ///
    /// # Errors
    /// Con lo que se le dice a la persona.
    pub fn comprobar(&self) -> Result<(), String> {
        if self.filas.iter().any(|f| f.campo.text.trim().is_empty()) {
            return Err(t!("No puede quedar ningún nombre vacío").to_owned());
        }
        let mut actuales = self.actuales.clone();
        for (nodo, nuevo) in self.cambios() {
            let cambio = renombrar_nodo(&actuales, &nodo, &nuevo)
                .map_err(undaload_engines::fallos::en_frase)?;
            for (indice, ruta) in cambio.archivos {
                if let Some(archivo) = actuales.iter_mut().find(|(i, _)| *i == indice) {
                    archivo.1 = ruta;
                }
            }
        }
        Ok(())
    }
}

/// Pide los nombres de la descarga que se está mirando para enseñarlos.
pub fn pedir(s: &mut State) {
    if let Some(id) = s.descarga_abierta.clone() {
        pedir_de(s, &id);
    }
}

/// Lo mismo desde el menú de cualquiera. Lo que no es un torrent es un solo archivo, y ya se sabe cuál.
pub fn pedir_de(s: &mut State, id: &str) {
    let id = id.to_owned();
    if s.descarga_abierta.as_ref() != Some(&id) {
        crate::runtime::mirar(s, Some(id.clone()));
    }
    if let Some(f) = s.fila_por_id(&id).filter(|f| f.motor != EngineKind::Rqbit) {
        let suyo = f.ruta.as_deref().map(Path::new).and_then(Path::file_name);
        let nombres = suyo
            .map(|n| NombresTorrent {
                actuales: vec![(0, n.into())],
                originales: vec![(0, n.into())],
                carpeta: None,
            })
            .ok_or_else(|| t!("No se sabe dónde está el archivo").to_owned());
        return recibir(s, id, nombres);
    }
    let motores = s.entorno.motores();
    let buzon = s.entorno.buzon();
    let pulso = s.entorno.pulso.clone();
    s.entorno.lanzar(async move {
        let nombres = motores
            .nombres_de(&id)
            .await
            .map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(crate::runtime::Evento::NombresDeDentro(id, nombres));
        pulso.notify_one();
    });
}

/// Han llegado.
pub fn recibir(s: &mut State, id: String, nombres: Result<NombresTorrent, String>) {
    // Si entretanto se ha abierto otra cosa, no se pone delante.
    if s.dialogo.is_some() || s.descarga_abierta.as_ref() != Some(&id) {
        return;
    }
    match nombres {
        Ok(nombres) => s.abrir(Dialogo::Nombres {
            id,
            arbol: Arbol::de(nombres),
            fallo: None,
        }),
        Err(motivo) => {
            s.avisar(crate::state::Tono::Mal(Sujeto::descarga(&id)), motivo);
        }
    }
}

/// El árbol del diálogo abierto.
pub fn del_dialogo(s: &mut State) -> Option<&mut Arbol> {
    match &mut s.dialogo {
        Some(Dialogo::Nombres { arbol, .. }) => Some(arbol),
        _ => None,
    }
}

/// La persona ha pedido cambiarlos.
pub fn aplicar(s: &mut State) {
    let Some(Dialogo::Nombres { id, arbol, fallo }) = &mut s.dialogo else {
        return;
    };
    if let Err(motivo) = arbol.comprobar() {
        *fallo = Some(motivo);
        return;
    }
    let (id, cambios, carpeta) = (id.clone(), arbol.cambios(), arbol.carpeta());
    s.dialogo = None;
    if cambios.is_empty() && carpeta.is_none() {
        return;
    }
    // El reproductor tiene abierto el archivo con su nombre de antes.
    crate::reproduccion::soltar(s, &id);
    let por_repetir = s.entorno.por_repetir.clone();
    let de_torrent = s
        .fila_por_id(&id)
        .is_none_or(|f| f.motor == EngineKind::Rqbit);
    crate::torrents::cambiar(
        s,
        &id,
        t!("Cambiando los nombres"),
        move |motores, id| async move {
            let fin = async {
                if de_torrent {
                    motores
                        .renombrar_en_torrent(&id, &cambios, carpeta.as_deref())
                        .await?;
                } else if let [(_, nombre)] = &cambios[..] {
                    motores.renombrar(&id, nombre).await?;
                }
                // El análisis apuntaba cada archivo por su nombre: se vuelve a mirar.
                por_repetir
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(id.clone());
                Ok(())
            };
            fin.await
                .map(|()| {
                    Some(if de_torrent {
                        t!("Nombres cambiados; se comparte igual que antes").to_owned()
                    } else {
                        t!("Nombre cambiado").to_owned()
                    })
                })
                .map_err(undaload_engines::fallos::en_frase)
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arbol() -> Arbol {
        let archivos: Vec<(usize, PathBuf)> = [
            "Temporada.1.1080p/Serie.S01E02.720p.mkv",
            "leeme.txt",
            "Temporada.1.1080p/Serie.S01E01.720p.mkv",
        ]
        .iter()
        .enumerate()
        .map(|(i, r)| (i, PathBuf::from(r)))
        .collect();
        Arbol::nuevo(
            archivos.clone(),
            &archivos,
            Some(("Serie.2010.WEB-GRUPO".into(), "Serie.2010.WEB-GRUPO".into())),
        )
    }

    #[test]
    fn se_proponen_nombres_limpios_y_se_vuelve_a_los_de_siempre() {
        let mut a = arbol();
        let niveles: Vec<(usize, bool)> = a.filas.iter().map(|f| (f.nivel, f.es_carpeta)).collect();
        assert_eq!(
            niveles,
            [(0, true), (1, true), (2, false), (2, false), (1, false)]
        );
        assert!(a.cambios().is_empty() && a.carpeta().is_none() && a.esta_como_venia());
        assert!(a.proponer() && !a.esta_como_venia());
        assert!(!a.proponer(), "ya estaban limpios");
        assert_eq!(a.carpeta().as_deref(), Some("Serie (2010)"));
        let cambios = a.cambios();
        // Los capítulos antes que su carpeta, y lo que ya estaba limpio no se toca.
        assert_eq!(cambios.len(), 3);
        assert_eq!(cambios[0].1, "Serie S01E01.mkv");
        assert_eq!(cambios[2].1, "Temporada 1");
        a.comprobar().expect("se puede");
        a.como_venian();
        assert!(a.cambios().is_empty() && a.carpeta().is_none() && a.esta_como_venia());
    }

    #[test]
    fn lo_que_se_propone_siempre_se_puede_poner() {
        let archivos: Vec<(usize, PathBuf)> = [
            "Obra.1080p.mkv",
            "Obra.1080p.sample.mkv",
            "Obra.1080p.es.forced.srt",
            "Obra.1080p.en.forced.srt",
            "Otra.720p.mkv",
            "Otra.mkv",
        ]
        .iter()
        .enumerate()
        .map(|(i, r)| (i, PathBuf::from(r)))
        .collect();
        let mut a = Arbol::nuevo(archivos.clone(), &archivos, None);
        a.proponer();
        a.comprobar().expect("se puede poner");
    }

    #[test]
    fn dos_iguales_o_uno_vacio_no_se_aplican() {
        let mut a = arbol();
        a.filas[2].campo = TextEdit::new("igual");
        a.filas[3].campo = TextEdit::new("Igual");
        assert!(a.comprobar().is_err());
        a.filas[3].campo = TextEdit::new("  ");
        assert!(a.comprobar().expect_err("vacío").contains("vacío"));
    }

    /// Del diálogo de añadir a la ficha: se renombra antes de bajar y después, y «los de siempre»
    /// lo devuelve a como venía.
    #[test]
    fn se_cambian_al_anadir_y_despues_desde_la_ficha() {
        use std::time::{Duration, Instant};
        let base = std::env::temp_dir().join(format!("undaload-nombres-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut s = State {
            entorno: crate::runtime::Entorno::en(&base.join("datos"), &base.join("bajadas"))
                .expect("entorno"),
            ..State::default()
        };
        let archivo = base.join("Una serie.torrent");
        let muestra = crate::escenas::torrent_de_muestra("Serie.S01.1080p.WEB-GRUPO");
        std::fs::write(&archivo, muestra).expect("torrent");
        let hasta = |s: &mut State, que: &str, listo: &dyn Fn(&State) -> bool| {
            let limite = Instant::now() + Duration::from_secs(30);
            while !listo(s) {
                assert!(
                    Instant::now() < limite,
                    "{que}: {:?}",
                    s.aviso.as_ref().map(|a| &a.texto)
                );
                std::thread::sleep(Duration::from_millis(20));
                crate::runtime::poll(s, 0.0, &mut rune::Tx::default());
            }
        };
        s.abrir(Dialogo::Anadir {
            texto: TextEdit::new(&*archivo.to_string_lossy()),
            carpeta: None,
        });
        hasta(&mut s, "mirar", &|s| {
            s.nombrar.as_ref().is_some_and(|n| n.torrent.is_some())
        });
        crate::nombrar::alternar_dentro(&mut s);
        let dentro = crate::nombrar::dentro(&mut s).expect("abierto");
        dentro.filas[0].campo = TextEdit::new("Capítulo");
        dentro.filas[1].campo = TextEdit::new("capítulo");
        // Con extensiones distintas no chocan; con dos vacíos sí se para antes de añadir.
        dentro.filas[1].campo = TextEdit::new(" ");
        crate::runtime::anadir(&mut s);
        assert!(s.dialogo.is_some(), "no se añade a medias");
        s.pasar_aviso();
        let dentro = crate::nombrar::dentro(&mut s).expect("sigue");
        dentro.filas[1].campo = TextEdit::new("Subtítulos");
        crate::runtime::anadir(&mut s);
        assert!(s.dialogo.is_none());
        hasta(&mut s, "alta", &|s| {
            !s.entorno
                .motores()
                .store()
                .listar()
                .expect("lista")
                .is_empty()
        });
        let id = s.entorno.motores().store().listar().expect("lista")[0]
            .infohash
            .clone();
        let motores = s.entorno.motores();
        let ajustes = motores.store().ajustes_torrent(&id).expect("ajustes");
        let puestos: Vec<_> = ajustes.renombres.values().cloned().collect();
        assert_eq!(
            puestos,
            [
                PathBuf::from("Capítulo.mkv"),
                PathBuf::from("Subtítulos.srt")
            ]
        );

        s.descarga_abierta = Some(id.clone());
        let abrir = |s: &mut State| {
            // El motor termina de comprobar antes de admitir cambios.
            std::thread::sleep(Duration::from_millis(300));
            pedir(s);
        };
        abrir(&mut s);
        hasta(&mut s, "diálogo", &|s| {
            matches!(s.dialogo, Some(Dialogo::Nombres { .. }))
        });
        del_dialogo(&mut s).expect("árbol").como_venian();
        aplicar(&mut s);
        assert!(s.dialogo.is_none());
        hasta(&mut s, "cambiados", &|s| !s.cambiando.contains_key(&id));
        let aviso = s
            .aviso
            .as_ref()
            .map(|a| a.texto.clone())
            .unwrap_or_default();
        assert!(aviso.contains("Nombres cambiados"), "{aviso}");
        let ajustes = motores.store().ajustes_torrent(&id).expect("ajustes");
        let puestos: Vec<_> = ajustes.renombres.values().cloned().collect();
        assert_eq!(puestos, [PathBuf::from("1.mkv"), PathBuf::from("1.srt")]);
        drop(s);
        let _ = std::fs::remove_dir_all(&base);
    }
}
