//! Un DASH puede ir en varias partes, cada una con su cabecera: un anuncio cosido en medio, o una emisión guardada a
//! ratos. `yt-dlp` pega los trozos uno detrás de otro, y de ahí solo sale la primera parte. Se le pide que los guarde, y
//! los une `ffmpeg` con una lista que dice dónde cambia.

use std::collections::BTreeMap;

use super::entero::CAMBIA;
use super::*;

/// La estructura no caduca, aunque las direcciones de la ficha sí: sirve para seguir otro día.
const GUARDADA: &str = "ficha-en-partes.json";

/// Una pista en varias partes: lo que dura cada trozo. Una cabecera no dura nada.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct EnPartes {
    formato: String,
    trozos: Vec<Option<f64>>,
}

impl EnPartes {
    /// Lee un formato de la ficha. Nada si va en una sola parte o no se sabe dónde cambia.
    fn leer(formato: &Value) -> Option<Self> {
        if formato["protocol"].as_str() != Some("http_dash_segments") {
            return None;
        }
        let trozos: Vec<Option<f64>> = formato["fragments"]
            .as_array()?
            .iter()
            .map(|t| t["duration"].as_f64().filter(|d| d.is_finite() && *d > 0.0))
            .collect();
        let partes = trozos.iter().filter(|t| t.is_none()).count();
        // Los de YouTube no dicen lo que duran, y ninguno es una cabecera.
        let bien = trozos.first()?.is_none()
            && trozos.last()?.is_some()
            && !trozos.windows(2).any(|t| t == [None, None]);
        (partes > 1 && bien).then_some(Self {
            formato: texto(&formato["format_id"])?,
            trozos,
        })
    }

    fn dura(&self) -> f64 {
        self.trozos.iter().flatten().sum()
    }

    /// La lista que las une, con cada trozo en el archivo `parte-{pista}-{n}.mp4` de al lado.
    fn lista(&self, pista: usize) -> String {
        let mayor = self.trozos.iter().flatten().copied().fold(1.0, f64::max);
        let mut lista = format!(
            "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{}\n#EXT-X-PLAYLIST-TYPE:VOD\n",
            mayor.ceil()
        );
        for (n, trozo) in self.trozos.iter().enumerate() {
            let archivo = de_la_parte(pista, n);
            lista.push_str(&match trozo {
                Some(dura) => format!("#EXTINF:{dura},\n{archivo}\n"),
                None if n == 0 => format!("#EXT-X-MAP:URI=\"{archivo}\"\n"),
                None => format!("#EXT-X-DISCONTINUITY\n#EXT-X-MAP:URI=\"{archivo}\"\n"),
            });
        }
        lista.push_str("#EXT-X-ENDLIST\n");
        lista
    }

    /// Los trozos que ha guardado `yt-dlp`, por orden. `sola` si no hay más pistas, que entonces no dice cuál es. Si otra vez se
    /// quedó a medias de unirlos, unos ya tienen el nombre que se les da a los de la `pista`.
    fn guardados(&self, partes: &Path, pista: usize, sola: bool) -> Option<Vec<PathBuf>> {
        let suyo = format!(".f{}", self.formato);
        let mut hallados = BTreeMap::new();
        for hallado in std::fs::read_dir(partes).ok()?.flatten() {
            let nombre = hallado.file_name().to_string_lossy().into_owned();
            let Some((de, n)) = nombre.rsplit_once(".part-Frag") else {
                continue;
            };
            let sin_extension = de.rsplit_once('.').map_or(de, |(antes, _)| antes);
            if let Ok(n) = n.parse::<usize>()
                && (sola || sin_extension.ends_with(&suyo))
            {
                hallados.insert(n, hallado.path());
            }
        }
        for n in 0..self.trozos.len() {
            let ya = partes.join(de_la_parte(pista, n));
            if ya.is_file() {
                hallados.entry(n + 1).or_insert(ya);
            }
        }
        let estan_todos = hallados.keys().copied().eq(1..=self.trozos.len());
        estan_todos.then(|| hallados.into_values().collect())
    }
}

fn de_la_parte(pista: usize, n: usize) -> String {
    format!("parte-{pista}-{n}.mp4")
}

/// Las pistas de un vídeo que van en varias partes, según la `ficha` que hay en `trabajo`.
pub(super) fn de_la_ficha(ficha: &Path, trabajo: &Path) -> Vec<EnPartes> {
    let leer = |ruta: &Path| {
        let datos: Value = serde_json::from_slice(&std::fs::read(ruta).ok()?).ok()?;
        let formatos = datos["formats"].as_array()?;
        Some(
            formatos
                .iter()
                .filter_map(EnPartes::leer)
                .collect::<Vec<_>>(),
        )
    };
    let guardada = trabajo.join(GUARDADA);
    let Some(leidas) = leer(ficha) else {
        return leer(&guardada).unwrap_or_default();
    };
    if !leidas.is_empty() {
        // Sin ella, al seguir otro día se queda como si fuera en una sola parte, y al medirlo se dice.
        let _ = std::fs::copy(ficha, guardada);
    }
    leidas
}

impl Videos {
    /// Une las partes de lo que se acaba de bajar y lo deja en `ruta`, con los subtítulos, la carátula y los datos que ya
    /// tenía. Si no va en partes o le faltan trozos, no lo toca: al medirlo se verá.
    pub(super) async fn unir_partes(
        &self,
        ruta: &Path,
        pistas: &[String],
        en_partes: &[EnPartes],
        entrada: &Entrada,
        trabajo: &Path,
        herramientas: &HerramientasVideo,
    ) -> std::result::Result<(), Fallo> {
        let suyas: Vec<&EnPartes> = pistas
            .iter()
            .filter_map(|p| en_partes.iter().find(|e| e.formato == *p))
            .collect();
        if suyas.is_empty() {
            return Ok(());
        }
        // El sonido va en varias partes y la imagen en una: la de las demás es de otro formato, y `yt-dlp` elige una.
        if suyas.len() < pistas.len() {
            return Err(Fallo::definitivo(CAMBIA));
        }
        let partes = trabajo.join("partes");
        let sola = suyas.len() == 1;
        let trozos: Option<Vec<_>> = suyas
            .iter()
            .enumerate()
            .map(|(k, p)| p.guardados(&partes, k, sola))
            .collect();
        let Some(trozos) = trozos else {
            return Ok(());
        };
        let no_se_puede = |e: std::io::Error| Fallo::desde_io(&e, &entrada.carpeta);
        let mut args: Vec<OsString> = Vec::new();
        for (k, (pista, trozos)) in suyas.iter().zip(trozos).enumerate() {
            for (n, trozo) in trozos.iter().enumerate() {
                std::fs::rename(trozo, partes.join(de_la_parte(k, n))).map_err(no_se_puede)?;
            }
            let lista = partes.join(format!("parte-{k}.m3u8"));
            std::fs::write(&lista, pista.lista(k)).map_err(no_se_puede)?;
            args.extend(["-protocol_whitelist", "file", "-i"].map(OsString::from));
            args.push(lista.into());
        }
        args.extend(["-protocol_whitelist", "file", "-i"].map(OsString::from));
        args.push(ruta.into());
        let hecho = suyas.len();
        for k in 0..hecho {
            args.extend(["-map".into(), format!("{k}").into()]);
        }
        // De lo que ya estaba montado, todo menos la imagen y el sonido, que solo son los de la primera parte.
        for resto in ["v?", "s?", "t?"] {
            args.extend(["-map".into(), format!("{hecho}:{resto}").into()]);
            if resto == "v?" {
                args.extend(["-map".into(), format!("-{hecho}:V?").into()]);
            }
        }
        args.extend(["-c", "copy"].map(OsString::from));
        for datos in ["-map_metadata", "-map_chapters"] {
            args.extend([datos.into(), format!("{hecho}").into()]);
        }
        if entrada
            .plan
            .as_ref()
            .is_some_and(|p| p.envase == Envase::Mp4Hevc)
        {
            args.extend(["-tag:V", "hvc1"].map(OsString::from));
        }
        let extension = ruta.extension().unwrap_or_default().to_string_lossy();
        let unido = partes.join(format!("unido.{extension}"));
        args.push((&unido).into());
        self.montar(herramientas, trabajo, &args).await?;
        let dura = suyas.iter().map(|p| p.dura()).fold(0.0, f64::max);
        // Si una parte es de otro formato, `ffmpeg` la deja fuera de su pista sin decirlo.
        if !self
            .llegan_al_final(&unido, dura, trabajo, herramientas)
            .await
        {
            return Err(Fallo::definitivo(CAMBIA));
        }
        std::fs::rename(&unido, ruta).map_err(no_se_puede)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formato(trozos: &Value) -> Value {
        json!({"format_id": "v", "protocol": "http_dash_segments", "fragments": trozos})
    }

    #[test]
    fn se_sabe_que_va_en_partes_y_donde_cambia() {
        let dos = json!([{"path": "a"}, {"path": "b", "duration": 2.0}, {"path": "c"}, {"path": "d", "duration": 1.5}]);
        let pista = EnPartes::leer(&formato(&dos)).expect("dos partes");
        assert!((pista.dura() - 3.5).abs() < f64::EPSILON);
        assert_eq!(
            pista.lista(1),
            "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:2\n#EXT-X-PLAYLIST-TYPE:VOD\n\
             #EXT-X-MAP:URI=\"parte-1-0.mp4\"\n#EXTINF:2,\nparte-1-1.mp4\n\
             #EXT-X-DISCONTINUITY\n#EXT-X-MAP:URI=\"parte-1-2.mp4\"\n#EXTINF:1.5,\nparte-1-3.mp4\n#EXT-X-ENDLIST\n"
        );
        for una in [
            json!([{"path": "a"}, {"path": "b", "duration": 2.0}, {"path": "c", "duration": 2.0}]),
            // YouTube no dice lo que dura ninguno.
            json!([{"url": "a"}, {"url": "b"}, {"url": "c"}]),
            json!([{"path": "a"}, {"path": "b", "duration": 2.0}, {"path": "c"}]),
            json!([]),
        ] {
            assert_eq!(EnPartes::leer(&formato(&una)), None, "{una}");
        }
        // Si `ffmpeg` falla con los trozos ya renombrados, todos o unos cuantos, la vez siguiente se encuentran igual.
        let dir = std::env::temp_dir().join(format!("undaload-partes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("carpeta");
        for n in 1..=4 {
            std::fs::write(dir.join(format!("v.fv.mp4.part-Frag{n}")), n.to_string())
                .expect("trozo");
        }
        let leidos = |p: &EnPartes| {
            let suyos = p.guardados(&dir, 0, false).expect("están todos");
            let leer = |ruta: &PathBuf| std::fs::read_to_string(ruta).expect("leer");
            (suyos.iter().map(leer).collect::<String>(), suyos)
        };
        for renombrados in [2, 4] {
            let (dicho, suyos) = leidos(&pista);
            assert_eq!(dicho, "1234");
            for (n, trozo) in suyos.iter().enumerate().take(renombrados) {
                std::fs::rename(trozo, dir.join(de_la_parte(0, n))).expect("renombrar");
            }
        }
        assert_eq!(leidos(&pista).0, "1234");
        let _ = std::fs::remove_dir_all(&dir);
        let mut hls = formato(&dos);
        hls["protocol"] = "m3u8_native".into();
        assert_eq!(EnPartes::leer(&hls), None);
    }
}
