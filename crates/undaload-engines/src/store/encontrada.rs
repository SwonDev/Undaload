//! Una carpeta de la Biblioteca que ahora está en otro sitio: lo suyo pasa allí siendo lo mismo, con sus favoritos,
//! sus colecciones y lo que se sabía de cada archivo.

use std::collections::HashSet;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension as _, params};

use super::Store;
use super::biblioteca::debajo_de;
use crate::Result;
use crate::biblioteca::diario::{Como, Paso};

impl Store {
    /// Pasa a `nueva` una carpeta añadida y sus archivos. Los de las descargas de `menos` se quedan donde constan.
    ///
    /// # Errors
    /// Si no se puede escribir en la base. Entonces no cambia nada.
    pub(crate) fn pasar_carpeta(
        &self,
        vieja: &Path,
        nueva: &Path,
        menos: &HashSet<String>,
    ) -> Result<()> {
        let (desde, hasta) = debajo_de(vieja);
        let (de, a) = (vieja.to_string_lossy(), nueva.to_string_lossy());
        let mut db = self.db();
        let cambios = db.transaction()?;
        let suyos: Vec<(i64, String, Option<String>)> = cambios
            .prepare("SELECT id, ruta, infohash FROM elementos WHERE tirado = 0 AND ruta > ?1 AND ruta < ?2")?
            .query_map(params![desde, hasta], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (id, ruta, descarga) in suyos {
            if descarga.is_some_and(|d| menos.contains(&d)) {
                cambios.execute(
                    "UPDATE elementos SET en_carpeta = 0 WHERE id = ?1",
                    params![id],
                )?;
                continue;
            }
            let Some(resto) = ruta.strip_prefix(&*de) else {
                continue;
            };
            let ahora = format!(
                "{}/{}",
                a.trim_end_matches('/'),
                resto.trim_start_matches('/')
            );
            // Si la carpeta nueva ya se había mirado, su archivo consta dos veces: queda el de siempre, con lo del otro.
            let otro: Option<i64> = cambios
                .query_row(
                    "SELECT id FROM elementos WHERE ruta = ?1 AND id <> ?2",
                    params![ahora, id],
                    |f| f.get(0),
                )
                .optional()?;
            if let Some(otro) = otro {
                for tabla in ["favoritos", "en_coleccion"] {
                    cambios.execute(
                        &format!("UPDATE OR IGNORE {tabla} SET elemento = ?1 WHERE elemento = ?2"),
                        params![id, otro],
                    )?;
                    cambios.execute(
                        &format!("DELETE FROM {tabla} WHERE elemento = ?1"),
                        params![otro],
                    )?;
                }
                cambios.execute("DELETE FROM elementos WHERE id = ?1", params![otro])?;
            }
            cambios.execute(
                "UPDATE elementos SET ruta = ?2, lectura = NULL WHERE id = ?1",
                params![id, ahora],
            )?;
        }
        super::claves::mover(&cambios, vieja, nueva)?;
        super::seguir::llevar(&cambios, vieja, nueva)?;
        llevar_el_diario(&cambios, vieja, nueva, menos)?;
        // Sin aviso: los de macOS eran del disco de antes, y así la nueva se mira entera.
        cambios.execute(
            "INSERT INTO carpetas_biblioteca (ruta, aviso, anadida)
             SELECT ?2, NULL, anadida FROM carpetas_biblioteca WHERE ruta = ?1
             ON CONFLICT (ruta) DO UPDATE SET aviso = NULL, anadida = MAX(anadida, excluded.anadida)",
            params![de, a],
        )?;
        cambios.execute(
            "DELETE FROM carpetas_biblioteca WHERE ruta = ?1",
            params![de],
        )?;
        cambios.commit()?;
        drop(db);
        self.avisar_de_mudanza(vieja, nueva);
        Ok(())
    }
}

/// Lo que se hizo dentro de la carpeta se deshace donde está ahora. Lo de los torrents de `menos` sigue donde consta.
fn llevar_el_diario(
    db: &Connection,
    vieja: &Path,
    nueva: &Path,
    menos: &HashSet<String>,
) -> Result<()> {
    let pasos: Vec<(i64, i64, String)> = db
        .prepare("SELECT apunte, puesto, paso FROM diario_pasos")?
        .query_map([], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (apunte, puesto, paso) in pasos {
        // Uno que no se entiende lo escribió otra versión: se queda como está.
        let Ok(mut paso) = serde_json::from_str::<Paso>(&paso) else {
            continue;
        };
        let antes = paso.clone();
        if !paso.pasar_a(vieja, nueva, menos) {
            continue;
        }
        if antes.a != paso.a && matches!(paso.como, Como::Papelera { .. }) {
            // Lo tirado consta donde está ahora; lo demás ya se ha pasado.
            super::biblioteca::rutas_en(db, &antes.a, &paso.a)?;
        }
        db.execute(
            "UPDATE diario_pasos SET paso = ?3 WHERE apunte = ?1 AND puesto = ?2",
            params![apunte, puesto, serde_json::to_string(&paso)?],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biblioteca::Visto as EnDisco;
    use crate::store::{Ambito, Mirada, Raiz, SUYO, Visto};

    fn visto(ruta: &str, inodo: u64) -> EnDisco {
        EnDisco {
            ruta: ruta.into(),
            tamano: 100,
            modificado: 5,
            inodo,
            ..EnDisco::default()
        }
    }

    #[test]
    fn lo_de_la_carpeta_sigue_siendo_lo_mismo_en_su_sitio_nuevo() {
        let s = Store::en_memoria().unwrap();
        let (vieja, nueva) = (Path::new("/Volumes/Cine"), Path::new("/Volumes/Películas"));
        for (ruta, aviso) in [(vieja, Some(3)), (nueva, Some(9))] {
            let ruta = ruta.to_owned();
            s.poner_raiz(&Raiz { ruta, aviso }, 10).unwrap();
        }
        let suyos = [
            visto("/Volumes/Cine/a.mkv", 1),
            visto("/Volumes/Cine/Dentro/b.mkv", 2),
            visto("/Volumes/Cine/torrent.mkv", 3),
        ];
        s.poner_vistos(&Ambito::Descarga("cc"), &suyos[2..], 1)
            .unwrap();
        s.poner_vistos(&Ambito::Carpeta(vieja), &suyos, 1).unwrap();
        // La nueva ya se había mirado una vez: otro disco, otros inodos.
        let de_alli = [visto("/Volumes/Películas/a.mkv", 71)];
        s.poner_vistos(&Ambito::Carpeta(nueva), &de_alli, 1)
            .unwrap();
        let id = |ruta: &str| {
            let todos = s.elementos().unwrap();
            todos
                .iter()
                .find(|e| e.ruta == Path::new(ruta))
                .map(|e| e.id)
        };
        let a = id("/Volumes/Cine/a.mkv");
        let repetido = id("/Volumes/Películas/a.mkv").unwrap();
        s.poner_favoritos(&[repetido], true, 1).unwrap();

        s.pasar_carpeta(vieja, nueva, &HashSet::from(["cc".to_owned()]))
            .unwrap();

        assert_eq!(id("/Volumes/Películas/a.mkv"), a, "es el de siempre");
        assert!(id("/Volumes/Películas/Dentro/b.mkv").is_some());
        assert!(id("/Volumes/Cine/torrent.mkv").is_some(), "ese no se toca");
        assert_eq!(s.elementos().unwrap().len(), 3, "y no hay dos del mismo");
        assert!(s.elemento(a.unwrap()).unwrap().unwrap().favorito);
        let raices = s.raices().unwrap();
        assert_eq!(raices.len(), 1);
        assert_eq!((raices[0].ruta.as_path(), raices[0].aviso), (nueva, None));
    }

    /// Un vídeo sin un nombre que diga qué es se recuerda por dónde está.
    #[test]
    fn por_donde_iba_y_lo_visto_van_con_la_carpeta() {
        let s = Store::en_memoria().unwrap();
        let (vieja, nueva) = (Path::new("/Volumes/Cine"), Path::new("/Volumes/Películas"));
        let clave = |c: &Path| format!("descarga:{SUYO}{}/playa.mp4", c.display());
        let mirada = |c: &Path| Mirada {
            obra: clave(c),
            ruta: format!("{}/playa.mp4", c.display()),
            segundo: 90.0,
            ..Mirada::default()
        };
        s.guardar_miradas(&[mirada(vieja)]).unwrap();
        s.guardar_como_se_ve(&clave(vieja), "{}").unwrap();
        let visto = |c: &Path| Visto {
            visto: true,
            cuando: 5,
            titulo: "Playa".into(),
            ruta: c.join("playa.mp4"),
            descarga: None,
            adulto: false,
        };
        let marca = |c: &Path| format!("{}#playa.mp4", clave(c));
        s.guardar_vistos(&[(marca(vieja), Some(visto(vieja)))])
            .unwrap();
        s.pasar_carpeta(vieja, nueva, &HashSet::new()).unwrap();
        assert_eq!(s.miradas().unwrap(), [mirada(nueva)]);
        assert!(s.como_se_ven().unwrap().contains_key(&clave(nueva)));
        assert_eq!(s.vistos().unwrap()[&marca(nueva)], visto(nueva));
    }
}
