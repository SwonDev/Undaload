//! Quitar del disco un solo archivo de un torrent, sin tocar los demás ni dejar de compartirlos.

use super::*;
use crate::restos;

/// Qué pasa con las piezas de un archivo al quitarlo.
#[derive(Debug, Default, PartialEq, Eq)]
struct Reparto {
    /// Las que dejan de tenerse, y las que estaban a medias.
    sobran: Vec<u32>,
    /// De las que sobran, las que estaban completas.
    tenia: Vec<u32>,
    /// Trozos del archivo que siguen haciendo falta para otro: desde dónde y cuántos bytes.
    quedan: Vec<(u64, u64)>,
    /// Bytes que se recuperan.
    libera: u64,
}

/// Un archivo dentro del torrent: dónde empieza y cuánto mide.
#[derive(Clone, Copy, Debug)]
struct Sitio {
    desde: u64,
    mide: u64,
    /// Se conserva: está elegido, o está entero aunque ya no lo esté.
    vale: bool,
}

fn repartir(sitios: &[Sitio], indice: usize, pieza: u64, tiene: impl Fn(u32) -> bool) -> Reparto {
    let mut r = Reparto::default();
    let suyo = sitios[indice];
    if suyo.mide == 0 {
        return r;
    }
    let fin = suyo.desde + suyo.mide;
    for numero in suyo.desde / pieza..fin.div_ceil(pieza) {
        let (a, b) = (numero * pieza, (numero + 1) * pieza);
        // Solo las de los bordes pueden llevar algo de otro.
        let toca = |s: &&Sitio| s.vale && s.mide > 0 && s.desde < b && s.desde + s.mide > a;
        let hacia_atras = || {
            let cerca = sitios[..indice].iter().rev();
            cerca
                .take_while(|s| s.desde + s.mide > a || s.mide == 0)
                .any(|s| toca(&s))
        };
        let hacia_delante = || {
            let cerca = sitios[indice + 1..].iter();
            cerca.take_while(|s| s.desde < b).any(|s| toca(&s))
        };
        let compartida = a < suyo.desde && hacia_atras() || b > fin && hacia_delante();
        let trozo = (a.max(suyo.desde), b.min(fin));
        let cuanto = trozo.1 - trozo.0;
        let numero = numero as u32;
        match (tiene(numero), compartida) {
            (true, true) => r.quedan.push((trozo.0 - suyo.desde, cuanto)),
            (true, false) => {
                r.sobran.push(numero);
                r.tenia.push(numero);
                r.libera += cuanto;
            }
            (false, _) => r.sobran.push(numero),
        }
    }
    r
}

/// Cómo están los archivos y las piezas de un torrent en este momento.
pub(super) struct Mapa {
    sitios: Vec<Sitio>,
    pieza: u64,
    piezas: Vec<u8>,
    elegidos: Option<HashSet<usize>>,
}

impl Mapa {
    /// Nada mientras se comprueba el disco: aún no se sabe qué hay.
    pub(super) fn de(handle: &ManagedTorrent) -> Option<Self> {
        let (piezas, _) = handle.have_pieces().ok()?;
        let bajado = handle.stats().file_progress;
        let elegidos: Option<HashSet<usize>> = handle.only_files().map(|e| e.into_iter().collect());
        let (sitios, pieza) = handle
            .with_metadata(|meta| {
                let sitios = meta
                    .file_infos
                    .iter()
                    .enumerate()
                    .map(|(i, f)| Sitio {
                        desde: f.offset_in_torrent,
                        mide: f.len,
                        vale: !f.attrs.padding
                            && (elegidos.as_ref().is_none_or(|e| e.contains(&i))
                                || bajado.get(i).is_some_and(|b| *b >= f.len)),
                    })
                    .collect::<Vec<_>>();
                (sitios, u64::from(meta.lengths().default_piece_length()))
            })
            .ok()?;
        Some(Self {
            sitios,
            pieza,
            piezas,
            elegidos,
        })
    }

    fn reparto(&self, indice: usize) -> Reparto {
        repartir(&self.sitios, indice, self.pieza, |n| {
            let byte = self.piezas.get(n as usize / 8).copied().unwrap_or(0);
            byte & (0x80 >> (n % 8)) != 0
        })
    }

    /// Lo que se recuperaría quitando un archivo, si tiene algo bajado y queda otro elegido.
    pub(super) fn libera(&self, indice: usize) -> Option<u64> {
        let elegido = |i: &usize| self.elegidos.as_ref().is_none_or(|e| e.contains(i));
        let otro =
            (0..self.sitios.len()).any(|i| i != indice && self.sitios[i].vale && elegido(&i));
        let r = self.reparto(indice);
        // De uno ya quitado solo queda lo que hace falta para otros.
        let hay = !r.tenia.is_empty() || elegido(&indice) && !r.quedan.is_empty();
        (otro && hay).then_some(r.libera)
    }
}

impl RqbitEngine {
    /// Manda a la Papelera un archivo de un torrent, que ya no tiene que estar entre los elegidos. Lo
    /// que comparte pieza con otros se queda, oculto. Si algo falla, todo queda como estaba.
    pub async fn quitar_archivo(&self, infohash: &str, indice: usize) -> Result<PathBuf> {
        let turno = self.readmision.lock().await;
        self.exigir_comprobado(infohash)?;
        self.limpiar_prioridad(infohash, indice);
        let handle = self.torrent(infohash)?;
        let carpeta = handle.output_folder().to_path_buf();
        let relativa = handle.with_metadata(|m| {
            let archivo = m.file_infos.get(indice).filter(|f| !f.attrs.padding);
            archivo.map(|f| f.relative_filename.clone())
        })?;
        let ruta = carpeta.join(relativa.ok_or("ese archivo no es de este torrent")?);
        if !ruta.symlink_metadata().is_ok_and(|m| m.is_file()) {
            return Err("ese archivo ya no está en su carpeta".into());
        }
        let estaba_parado = handle.is_paused();
        if !estaba_parado {
            self.session
                .pause(&handle)
                .await
                .o_falla("No se pudo pausar el torrent")?;
        }
        let fin = self
            .cambiar_por_su_resto(&handle, indice, &carpeta, &ruta)
            .await;
        drop(turno);
        let fin = match fin {
            // Ya está en la Papelera, pero el motor no ha podido abrir lo que queda.
            Ok(Err(_)) => {
                self.readmitir(
                    infohash,
                    Cambios {
                        pausado: Some(estaba_parado),
                        comprobar_todo: true,
                        ..Cambios::default()
                    },
                )
                .await?;
                return Ok(ruta);
            }
            Ok(Ok(())) => Ok(ruta),
            Err(error) => Err(error),
        };
        if !estaba_parado {
            self.session
                .unpause(&handle)
                .await
                .o_falla("No se pudo continuar el torrent")?;
        }
        fin
    }

    /// Lo de dentro es el fallo una vez que el original ya no está.
    async fn cambiar_por_su_resto(
        &self,
        handle: &Arc<ManagedTorrent>,
        indice: usize,
        carpeta: &Path,
        ruta: &Path,
    ) -> Result<Result<()>> {
        let mapa = Mapa::de(handle).ok_or("se están comprobando los datos")?;
        let reparto = mapa.reparto(indice);
        let resto = crate::de_paso::sitio(ruta.parent().unwrap_or(carpeta), "resto", "")?;
        let (de, a, quedan) = (ruta.to_path_buf(), resto.clone(), reparto.quedan);
        tokio::task::spawn_blocking(move || restos::dejar(&de, &a, &quedan)).await??;
        // Primero lo olvida el motor y consta en el disco: así un corte no deja piezas que ya no
        // están apuntadas como completas.
        let olvidadas = handle.set_have_pieces(&reparto.sobran, false).await;
        let quitado = match olvidadas {
            Ok(()) => {
                let (carpeta, ruta) = (carpeta.to_path_buf(), ruta.to_path_buf());
                tokio::task::spawn_blocking(move || {
                    crate::salud::mover_a_papelera(&[ruta], &carpeta).map(drop)
                })
                .await?
            }
            Err(e) => Err(e.into()),
        };
        if let Err(error) = quitado {
            let _ = handle.set_have_pieces(&reparto.tenia, true).await;
            let _ = std::fs::remove_file(&resto);
            return Err(error);
        }
        let puesto = (|| -> Result<()> {
            // Su sitio acaba de quedar libre; si alguien lo ha ocupado, no se le pisa.
            crate::directa::mover_a_libre(&resto, ruta).inspect_err(|_| {
                let _ = std::fs::remove_file(&resto);
            })?;
            handle
                .reopen_file(indice)
                .o_falla("No se pudo abrir lo que queda del archivo")?;
            Ok(())
        })();
        let ruta = ruta.to_path_buf();
        // Si no se puede ocultar, se ve; no afecta a nada más.
        let _ = tokio::task::spawn_blocking(move || restos::ocultar(&ruta)).await;
        Ok(puesto)
    }

    /// Enseña los archivos elegidos que estuvieran ocultos por haberse quitado antes.
    pub(super) async fn ensenar_elegidos(&self, handle: &Arc<ManagedTorrent>) {
        let carpeta = handle.output_folder().to_path_buf();
        let elegidos: Option<HashSet<usize>> = handle.only_files().map(|e| e.into_iter().collect());
        let rutas = handle.with_metadata(|m| {
            let suyos = m.file_infos.iter().enumerate();
            suyos
                .filter(|(i, f)| {
                    !f.attrs.padding && elegidos.as_ref().is_none_or(|e| e.contains(i))
                })
                .map(|(_, f)| carpeta.join(&f.relative_filename))
                .collect::<Vec<_>>()
        });
        let _ = tokio::task::spawn_blocking(move || {
            rutas
                .unwrap_or_default()
                .iter()
                .for_each(|r| restos::descubrir(r));
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sitios(miden: &[(u64, bool)]) -> Vec<Sitio> {
        let mut desde = 0;
        miden
            .iter()
            .map(|&(mide, vale)| {
                let s = Sitio { desde, mide, vale };
                desde += mide;
                s
            })
            .collect()
    }

    #[test]
    fn de_un_archivo_quedan_solo_los_bordes_que_otros_necesitan() {
        // Piezas de 100: el del medio va del 150 al 480 y comparte la 1 y la 4.
        let s = sitios(&[(150, true), (330, true), (120, true)]);
        let r = repartir(&s, 1, 100, |_| true);
        assert_eq!(r.sobran, [2, 3]);
        assert_eq!(r.quedan, [(0, 50), (250, 80)]);
        assert_eq!(r.libera, 200);
        // El de al lado ya se quitó: su borde tampoco hace falta.
        let s = sitios(&[(150, true), (330, true), (120, false)]);
        let r = repartir(&s, 1, 100, |_| true);
        assert_eq!((r.quedan, r.libera), (vec![(0, 50)], 280));
        // Lo que aún no se tiene se olvida entero, aunque sea compartido.
        let s = sitios(&[(150, true), (330, true), (120, true)]);
        let r = repartir(&s, 1, 100, |n| n == 2);
        assert_eq!((r.sobran, r.tenia), (vec![1, 2, 3, 4], vec![2]));
        assert!(r.quedan.is_empty());
    }

    #[test]
    fn varios_pequenos_en_una_pieza_y_los_vacios_no_confunden() {
        // La pieza 0 lleva cuatro archivos y uno vacío entre medias.
        let s = sitios(&[
            (30, true),
            (0, true),
            (20, true),
            (0, true),
            (25, true),
            (125, true),
        ]);
        let r = repartir(&s, 2, 100, |_| true);
        assert_eq!((r.quedan, r.libera), (vec![(0, 20)], 0), "todo hace falta");
        let solo = sitios(&[
            (30, false),
            (0, true),
            (20, true),
            (0, true),
            (25, false),
            (125, false),
        ]);
        let r = repartir(&solo, 2, 100, |_| true);
        assert_eq!((r.sobran, r.libera), (vec![0], 20));
        assert_eq!(repartir(&s, 1, 100, |_| true), Reparto::default());
    }
}
