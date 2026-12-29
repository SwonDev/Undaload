//! Lo que apunta a un sitio del disco sin ser de la Biblioteca: las carpetas que se comparten, dónde se guarda lo que
//! comparten otros y las colas de ver y de escuchar. Si la app lleva algo a otro sitio, o la persona dice dónde está,
//! va detrás.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};
use serde_json::Value;

use super::Store;
use super::claves::ruta_movida;
use crate::Result;

/// Dónde se guardan las colas, en `musica_estado`.
const COLAS: [&str; 2] = ["cola", "cola-de-video"];

impl Store {
    /// Avisa de cada cosa que cambia de sitio: dónde estaba y dónde está. Cuando avisa, la base ya lo dice.
    #[must_use]
    pub fn mudanzas(&self) -> tokio::sync::broadcast::Receiver<(PathBuf, PathBuf)> {
        self.mudanzas.subscribe()
    }

    /// La app ha llevado de sitio lo de una descarga. En la lista ya consta.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub(crate) fn seguir_a(&self, de: &Path, a: &Path) -> Result<()> {
        if de == a {
            return Ok(());
        }
        let mut db = self.db();
        let cambios = db.transaction()?;
        llevar(&cambios, de, a)?;
        cambios.commit()?;
        drop(db);
        self.avisar_de_mudanza(de, a);
        Ok(())
    }

    pub(super) fn avisar_de_mudanza(&self, de: &Path, a: &Path) {
        // Sin nadie escuchando no hay a quién avisar.
        let _ = self.mudanzas.send((de.to_owned(), a.to_owned()));
    }
}

/// Lo que apuntaba a `de`, o a algo de dentro, apunta a `a`.
pub(super) fn llevar(db: &Connection, de: &Path, a: &Path) -> Result<()> {
    llevar_las_compartidas(db, de, a)?;
    llevar_las_recibidas(db, de, a)?;
    for cola in COLAS {
        llevar_la_cola(db, cola, de, a)?;
    }
    Ok(())
}

/// Sin enlaces, como constan las compartidas. Lo que ya no está se busca por la carpeta en que estaba.
fn de_verdad(ruta: &Path) -> PathBuf {
    let por_su_carpeta = || Some(ruta.parent()?.canonicalize().ok()?.join(ruta.file_name()?));
    ruta.canonicalize()
        .ok()
        .or_else(por_su_carpeta)
        .unwrap_or_else(|| ruta.to_owned())
}

fn llevar_las_compartidas(db: &Connection, de: &Path, a: &Path) -> Result<()> {
    let todas: Vec<(i64, Vec<u8>, Option<String>)> = db
        .prepare_cached("SELECT id, ruta, solo FROM carpetas")?
        .query_map([], |f| Ok((f.get(0)?, f.get(1)?, f.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if todas.is_empty() {
        return Ok(());
    }
    let (sin_enlaces, a) = (de_verdad(de), de_verdad(a));
    for (id, ruta, solo) in todas {
        let ruta = Path::new(OsStr::from_bytes(&ruta));
        let esta = solo
            .as_ref()
            .map_or_else(|| ruta.to_owned(), |s| ruta.join(s));
        let Some(ahora) =
            ruta_movida(&esta, de, &a).or_else(|| ruta_movida(&esta, &sin_enlaces, &a))
        else {
            continue;
        };
        let Some(antes) = solo else {
            db.execute(
                "UPDATE carpetas SET ruta = ?2 WHERE id = ?1",
                params![id, ahora.as_os_str().as_bytes()],
            )?;
            continue;
        };
        let (Some(carpeta), Some(nombre)) = (
            ahora.parent(),
            ahora.file_name().and_then(std::ffi::OsStr::to_str),
        ) else {
            continue;
        };
        db.execute(
            "UPDATE carpetas SET ruta = ?2, solo = ?3 WHERE id = ?1",
            params![id, carpeta.as_os_str().as_bytes(), nombre],
        )?;
        db.execute(
            "UPDATE OR REPLACE carpetas_admitido SET ruta = ?3 WHERE carpeta = ?1 AND ruta = ?2",
            params![id, antes, nombre],
        )?;
    }
    Ok(())
}

fn llevar_las_recibidas(db: &Connection, de: &Path, a: &Path) -> Result<()> {
    let todas: Vec<(i64, Vec<u8>)> = db
        .prepare_cached("SELECT id, destino FROM carpetas_recibida WHERE destino IS NOT NULL")?
        .query_map([], |f| Ok((f.get(0)?, f.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, destino) in todas {
        if let Some(ahora) = ruta_movida(Path::new(OsStr::from_bytes(&destino)), de, a) {
            db.execute(
                "UPDATE carpetas_recibida SET destino = ?2 WHERE id = ?1",
                params![id, ahora.as_os_str().as_bytes()],
            )?;
        }
    }
    Ok(())
}

/// Una cola guardada: se cambian sus rutas y lo demás queda como estaba.
fn llevar_la_cola(db: &Connection, cola: &str, de: &Path, a: &Path) -> Result<()> {
    // Como va escrita dentro: leerla entera por cada archivo que se mueve se notaría.
    let escrita = serde_json::to_string(&de.to_string_lossy())?;
    let suyas: Vec<String> = db
        .prepare_cached(
            "SELECT valor FROM musica_estado WHERE clave = ?1 AND instr(valor, ?2) > 0",
        )?
        .query_map(params![cola, escrita.trim_end_matches('"')], |f| f.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for texto in suyas {
        // Una que no se entiende la escribió otra versión: se queda como está.
        let Ok(mut valor) = serde_json::from_str::<Value>(&texto) else {
            continue;
        };
        if cambiar_rutas(&mut valor, de, a) {
            db.execute(
                "UPDATE musica_estado SET valor = ?2 WHERE clave = ?1",
                params![cola, valor.to_string()],
            )?;
        }
    }
    Ok(())
}

fn cambiar_rutas(en: &mut Value, de: &Path, a: &Path) -> bool {
    let mut alguna = false;
    match en {
        Value::Array(varios) => {
            for v in varios {
                alguna |= cambiar_rutas(v, de, a);
            }
        }
        Value::Object(campos) => {
            for (campo, v) in campos {
                let suya = v.as_str().filter(|_| campo == "ruta").map(Path::new);
                if let Some(ahora) = suya.and_then(|r| ruta_movida(r, de, a)) {
                    *v = Value::String(ahora.to_string_lossy().into_owned());
                    alguna = true;
                } else {
                    alguna |= cambiar_rutas(v, de, a);
                }
            }
        }
        _ => {}
    }
    alguna
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::carpetas::{Carpeta, Con, Recibida, Red};

    fn compartida(id: i64, ruta: &str, solo: Option<&str>) -> Carpeta {
        Carpeta {
            id,
            ruta: ruta.into(),
            solo: solo.map(str::to_owned),
            nombre: format!("la {id}"),
            con: Con::Invitados,
            red: Red::LaVpn,
            ed2k: false,
            lo_nuevo: false,
            sin_lugar: true,
            parada: false,
            apodo: "a".into(),
            creada: id,
            dado: 0,
        }
    }

    fn donde(s: &Store) -> Vec<(String, Option<String>)> {
        let todas = s.carpetas().unwrap().into_iter();
        todas
            .map(|c| (c.ruta.to_string_lossy().into_owned(), c.solo))
            .collect()
    }

    #[test]
    fn las_compartidas_van_con_su_carpeta() {
        let s = Store::en_memoria().unwrap();
        for c in [
            compartida(1, "/no/Cine", None),
            compartida(2, "/no/Cine/Mudo", None),
            compartida(3, "/no/Cine de verano", None),
            compartida(4, "/no/Cine", Some("a.mkv")),
            compartida(5, "/no", Some("Cine")),
        ] {
            s.guardar_carpeta(&c).unwrap();
        }
        s.dejar_salir(4, ["a.mkv"]).unwrap();
        for (senal, destino) in [("x", "/no/Cine/De Marta"), ("y", "/no/Otra")] {
            let recibida = Recibida {
                id: 0,
                senal: senal.into(),
                nombre: "De Marta".into(),
                destino: Some(destino.into()),
                creada: 1,
                caduca: None,
                elegidos: None,
                bajando: false,
                quien: undaload_compartir::invitacion::Quien::default(),
            };
            s.guardar_recibida(&recibida).unwrap();
        }
        let mut avisos = s.mudanzas();
        s.cambiar_rutas(Path::new("/no/Cine"), Path::new("/otro/Películas"))
            .unwrap();
        let ruta = |r: &str, solo: Option<&str>| (r.to_owned(), solo.map(str::to_owned));
        let ahora = [
            ruta("/otro/Películas", None),
            ruta("/otro/Películas/Mudo", None),
            ruta("/no/Cine de verano", None),
            ruta("/otro/Películas", Some("a.mkv")),
            ruta("/otro", Some("Películas")),
        ];
        assert_eq!(donde(&s), ahora);
        let mut recibidas: Vec<_> = s
            .recibidas()
            .unwrap()
            .into_iter()
            .filter_map(|r| r.destino)
            .collect();
        recibidas.sort();
        assert_eq!(
            recibidas,
            [Path::new("/no/Otra"), Path::new("/otro/Películas/De Marta")]
        );
        assert_eq!(avisos.try_recv().unwrap().1, Path::new("/otro/Películas"));

        // Un archivo suelto, con otro nombre y en otra carpeta: sigue teniendo permiso para salir.
        let a = Path::new("/otro/b.mkv");
        s.cambiar_rutas(Path::new("/otro/Películas/a.mkv"), a)
            .unwrap();
        assert_eq!(donde(&s)[3], ruta("/otro", Some("b.mkv")));
        assert!(s.admitido(4).unwrap().contains("b.mkv"));

        // Cambiar otra cosa de una con lo que se sabía antes de moverla no la devuelve a su sitio de entonces.
        let mut era = compartida(1, "/no/Cine", None);
        era.nombre = "Otro nombre".into();
        s.guardar_carpeta(&era).unwrap();
        assert_eq!(donde(&s)[0], ahora[0]);
        assert_eq!(s.carpetas().unwrap()[0].nombre, "Otro nombre");
    }

    /// Las compartidas constan sin enlaces, y lo que se mueve puede venir con ellos.
    #[test]
    fn se_reconoce_aunque_se_llegue_por_un_enlace() {
        let base = std::env::temp_dir().join(format!("undaload-seguir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("real")).unwrap();
        std::fs::create_dir_all(base.join("alli/Cine")).unwrap();
        let base = base.canonicalize().unwrap();
        std::os::unix::fs::symlink(base.join("real"), base.join("enlace")).unwrap();
        std::os::unix::fs::symlink(base.join("alli"), base.join("otro")).unwrap();
        let s = Store::en_memoria().unwrap();
        let real = base.join("real/Cine");
        s.guardar_carpeta(&compartida(1, &real.to_string_lossy(), None))
            .unwrap();
        s.pasar_carpeta(
            &base.join("enlace/Cine"),
            &base.join("otro/Cine"),
            &std::collections::HashSet::new(),
        )
        .unwrap();
        assert_eq!(s.carpetas().unwrap()[0].ruta, base.join("alli/Cine"));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn las_colas_guardadas_van_con_su_carpeta() {
        let s = Store::en_memoria().unwrap();
        let ver = r#"[{"n":1,"descarga":null,"ruta":"/v/Mis \"cosas\"/a.mkv","titulo":"/v/Mis \"cosas\"/a.mkv"},{"ruta":null}]"#;
        let oir = r#"{"cola":{"temas":[{"n":1,"pieza":{"ruta":"/v/Mis \"cosas\"/a.mp3","tamano":3}},{"n":2,"pieza":{"ruta":"/v/Mis \"cosas\" 2/b.mp3"}}],"actual":1},"segundo":4.5}"#;
        s.guardar_estado_de_musica("cola-de-video", ver).unwrap();
        s.guardar_estado_de_musica("cola", oir).unwrap();
        s.guardar_estado_de_musica("vueltas", ver).unwrap();
        s.cambiar_rutas(Path::new("/v/Mis \"cosas\""), Path::new("/n/Películas"))
            .unwrap();
        let hay = |clave: &str| -> Value {
            serde_json::from_str(&s.estado_de_musica(clave).unwrap().unwrap()).unwrap()
        };
        let ver = hay("cola-de-video");
        assert_eq!(ver[0]["ruta"], "/n/Películas/a.mkv");
        assert_eq!(ver[0]["titulo"], "/v/Mis \"cosas\"/a.mkv", "solo la ruta");
        let oir = hay("cola");
        assert_eq!(
            oir["cola"]["temas"][0]["pieza"]["ruta"],
            "/n/Películas/a.mp3"
        );
        assert_eq!(
            oir["cola"]["temas"][1]["pieza"]["ruta"],
            "/v/Mis \"cosas\" 2/b.mp3"
        );
        assert_eq!(
            (&oir["segundo"], &oir["cola"]["actual"]),
            (&4.5.into(), &1.into())
        );
        assert_eq!(hay("vueltas")[0]["ruta"], "/v/Mis \"cosas\"/a.mkv");
    }
}
