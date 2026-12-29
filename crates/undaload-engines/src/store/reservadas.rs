//! Lo que no puede salir de la app: ni a Spotlight, ni al widget, ni a Atajos. De cada descarga se apunta si
//! se pidió con la búsqueda privada encendida, y eso pasa a sus archivos, que siguen aquí cuando la descarga ya
//! se ha quitado de la lista. Con lo de adultos se hace lo mismo.
//!
//! Lo que ya estaba cuando esto llegó no se sabe de dónde salió: queda como dudoso, y no sale, hasta que se
//! compruebe que la búsqueda privada no se ha usado nunca o la persona diga que puede salir.

use std::collections::HashSet;
use std::path::Path;

use rusqlite::{Connection, params};

use super::Store;
use crate::Result;

pub(super) fn crear(destino: &Connection) -> Result<()> {
    let habia: bool = destino.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'privadas')",
        [],
        |f| f.get(0),
    )?;
    super::anadir_columna(destino, "elementos", "privado")?;
    // Las rutas de las que la persona dijo que no son de adultos y ya no están en el índice.
    destino.execute_batch("CREATE TABLE IF NOT EXISTS no_de_adultos (clave TEXT PRIMARY KEY);")?;
    if habia {
        return Ok(());
    }
    // La clave es la de la descarga, la del enlace mientras el motor no la acepta, o la ruta de lo que se sacó
    // de ella. En `elementos.privado`: 1, lo es; 2, dudoso.
    destino.execute_batch(
        "CREATE TABLE privadas (clave TEXT PRIMARY KEY, dudosa INTEGER NOT NULL DEFAULT 0);
         INSERT INTO privadas (clave, dudosa) SELECT infohash, 1 FROM downloads;
         UPDATE elementos SET privado = 2 WHERE bajado = 1 OR infohash IS NOT NULL;",
    )?;
    pasar_a_los_archivos(destino)?;
    Ok(())
}

/// La descarga se quita. Lo suyo que tampoco siga en el índice se recuerda por su ruta: si un día vuelve, porque
/// se añade su carpeta, sigue siendo lo que era.
pub(super) fn al_quitar(cambios: &Connection, infohash: &str) -> rusqlite::Result<()> {
    pasar_a_los_archivos(cambios)?;
    cambios.execute(
        "INSERT OR IGNORE INTO privadas (clave, dudosa)
         SELECT ruta, privado = 2 FROM elementos WHERE infohash = ?1 AND privado IS NOT NULL",
        params![infohash],
    )?;
    cambios.execute(
        "INSERT OR IGNORE INTO de_adultos (clave, deducida)
         SELECT ruta, CASE adulto WHEN 2 THEN 1 END FROM elementos WHERE infohash = ?1 AND adulto > 0",
        params![infohash],
    )?;
    // Que no lo es también lo ha dicho la persona, y vale más que lo que constara de antes.
    cambios.execute(
        "INSERT OR IGNORE INTO no_de_adultos (clave)
         SELECT ruta FROM elementos WHERE infohash = ?1 AND adulto = 0",
        params![infohash],
    )?;
    cambios.execute(
        "DELETE FROM de_adultos WHERE clave IN
         (SELECT ruta FROM elementos WHERE infohash = ?1 AND adulto = 0)",
        params![infohash],
    )?;
    Ok(())
}

/// Lo apuntado de cada descarga pasa a los archivos que se conocen de ella. Dice si ha cambiado alguno.
pub(super) fn pasar_a_los_archivos(cambios: &Connection) -> rusqlite::Result<bool> {
    let suyos = |tabla: &str| {
        format!(
            "infohash IN (SELECT clave FROM {tabla}) OR EXISTS
             (SELECT 1 FROM {tabla} WHERE clave >= '/' AND clave < '0'
              AND (ruta = clave OR (ruta > clave || '/' AND ruta < clave || '0')))"
        )
    };
    let privados = cambios.execute(
        &format!(
            "UPDATE elementos SET privado = CASE WHEN EXISTS
                 (SELECT 1 FROM privadas WHERE dudosa = 1 AND clave IN (infohash, ruta)) THEN 2 ELSE 1 END
             WHERE privado IS NULL AND ({})",
            suyos("privadas")
        ),
        [],
    )?;
    // Lo que diga la persona manda: lo que corrigió vuelve corregido, y solo se apunta donde no ha dicho nada.
    let corregidos = cambios.execute(
        "UPDATE elementos SET adulto = 0
         WHERE adulto IS NULL AND ruta IN (SELECT clave FROM no_de_adultos)",
        [],
    )?;
    // Ya lo sabe su archivo.
    cambios.execute(
        "DELETE FROM no_de_adultos WHERE clave IN (SELECT ruta FROM elementos)",
        [],
    )?;
    let adultos = cambios.execute(
        &format!(
            "UPDATE elementos SET adulto = CASE WHEN EXISTS
                 (SELECT 1 FROM de_adultos WHERE deducida IS NOT NULL AND clave IN (infohash, ruta)) THEN 2 ELSE 1 END
             WHERE adulto IS NULL AND ({})",
            suyos("de_adultos")
        ),
        [],
    )?;
    Ok(privados + corregidos + adultos > 0)
}

impl Store {
    /// Apunta que algo se pidió en privado: una descarga o, hasta que el motor la acepte, su enlace.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn marcar_privada(&self, clave: &str) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute(
            "INSERT INTO privadas (clave) VALUES (?1) ON CONFLICT (clave) DO UPDATE SET dudosa = 0",
            params![clave],
        )?;
        cambios.execute(
            "UPDATE elementos SET privado = 1 WHERE infohash = ?1",
            params![clave],
        )?;
        cambios.commit()?;
        Ok(())
    }

    /// Lo que se ha pedido en privado, y lo dudoso.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn privadas(&self) -> Result<HashSet<String>> {
        let db = self.db();
        let mut consulta = db.prepare("SELECT clave FROM privadas")?;
        let filas = consulta.query_map([], |f| f.get(0))?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Lo que se saca de una descarga, al descomprimirla o al convertirla, es tan reservado como ella.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn heredar_reserva(&self, descarga: &str, sacado: &Path) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        let ruta = sacado.to_string_lossy();
        cambios.execute(
            "INSERT OR IGNORE INTO privadas (clave, dudosa)
             SELECT ?2, dudosa FROM privadas WHERE clave = ?1",
            params![descarga, ruta],
        )?;
        cambios.execute(
            "INSERT OR IGNORE INTO de_adultos (clave, deducida)
             SELECT ?2, deducida FROM de_adultos WHERE clave = ?1",
            params![descarga, ruta],
        )?;
        pasar_a_los_archivos(&cambios)?;
        cambios.commit()?;
        Ok(())
    }

    /// Cuántos archivos no salen porque no se sabe si se pidieron en privado.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn dudosos(&self) -> Result<usize> {
        let cuantos: i64 = self.db().query_row(
            "SELECT count(*) FROM elementos WHERE privado = 2 AND tirado = 0",
            [],
            |f| f.get(0),
        )?;
        Ok(usize::try_from(cuantos).unwrap_or_default())
    }

    /// Lo dudoso no se pidió en privado.
    ///
    /// # Errors
    /// Si no se puede escribir. Entonces no cambia nada.
    pub fn aclarar_dudosos(&self) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute("DELETE FROM privadas WHERE dudosa = 1", [])?;
        cambios.execute("UPDATE elementos SET privado = NULL WHERE privado = 2", [])?;
        cambios.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biblioteca::Visto;
    use crate::store::Ambito;

    fn visto(ruta: &str, inodo: u64) -> Visto {
        Visto {
            ruta: ruta.into(),
            tamano: 10,
            modificado: 1,
            creado: 1,
            inodo,
            ..Visto::default()
        }
    }

    fn privados(s: &Store) -> Vec<String> {
        let mut v: Vec<_> = s
            .elementos()
            .unwrap()
            .into_iter()
            .filter(|e| e.privado)
            .map(|e| e.ruta.display().to_string())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn lo_pedido_en_privado_lo_sigue_siendo_sin_su_descarga_y_en_otra_carpeta() {
        let s = Store::en_memoria().unwrap();
        s.marcar_privada("aa").unwrap();
        s.poner_vistos(&Ambito::Descarga("aa"), &[visto("/d/a.mkv", 1)], 9)
            .unwrap();
        s.poner_vistos(&Ambito::Descarga("bb"), &[visto("/d/b.mkv", 2)], 9)
            .unwrap();
        assert_eq!(privados(&s), ["/d/a.mkv"]);
        let casa = Ambito::Carpeta(Path::new("/d"));
        s.poner_vistos(&casa, &[visto("/d/a.mkv", 1), visto("/d/b.mkv", 2)], 9)
            .unwrap();
        s.quitar("aa").unwrap();
        assert!(!s.privadas().unwrap().contains("aa"));
        s.poner_vistos(
            &casa,
            &[visto("/d/Cine/otro.mkv", 1), visto("/d/b.mkv", 2)],
            9,
        )
        .unwrap();
        assert_eq!(privados(&s), ["/d/Cine/otro.mkv"]);
    }

    /// Fuera de las carpetas que se miran, al quitar la descarga no queda ni el elemento.
    #[test]
    fn si_su_carpeta_se_anade_despues_sigue_reservado() {
        let s = Store::en_memoria().unwrap();
        s.marcar_privada("aa").unwrap();
        s.marcar_adulta("bb").unwrap();
        s.poner_vistos(&Ambito::Descarga("aa"), &[visto("/otra/a.mkv", 1)], 9)
            .unwrap();
        s.poner_vistos(&Ambito::Descarga("bb"), &[visto("/otra/b.mkv", 2)], 9)
            .unwrap();
        s.quitar("aa").unwrap();
        s.quitar("bb").unwrap();
        assert!(s.elementos().unwrap().is_empty());
        let vistos = [
            visto("/otra/a.mkv", 1),
            visto("/otra/b.mkv", 2),
            visto("/otra/c.mkv", 3),
        ];
        s.poner_vistos(&Ambito::Carpeta(Path::new("/otra")), &vistos, 9)
            .unwrap();
        assert_eq!(privados(&s), ["/otra/a.mkv"]);
        let e = s.elementos().unwrap();
        let adulto = |r: &str| e.iter().find(|e| e.ruta == Path::new(r)).unwrap().adulto;
        assert_eq!(adulto("/otra/b.mkv"), Some(true));
        assert_eq!(adulto("/otra/c.mkv"), None);
    }

    /// Al quitar algo pedido a Civitai no queda apuntado de dónde era.
    #[test]
    fn al_quitar_lo_de_civitai_no_queda_su_marca() {
        let s = Store::en_memoria().unwrap();
        for clave in ["aa", "bb"] {
            s.marcar_adulta(clave).unwrap();
            s.marcar_adulta(&format!("{}{clave}", crate::store::DE_CIVITAI))
                .unwrap();
        }
        s.quitar("aa").unwrap();
        let mut quedan: Vec<_> = s.adultas().unwrap().into_iter().collect();
        quedan.sort();
        assert_eq!(quedan, ["bb", "civitai:bb"]);
    }

    #[test]
    fn lo_que_se_saca_de_algo_reservado_tambien_lo_es() {
        let s = Store::en_memoria().unwrap();
        s.marcar_privada("aa").unwrap();
        s.marcar_adulta("cc").unwrap();
        s.heredar_reserva("aa", Path::new("/d/a")).unwrap();
        s.heredar_reserva("bb", Path::new("/d/b")).unwrap();
        s.heredar_reserva("cc", Path::new("/d/c.mkv")).unwrap();
        let vistos = [
            visto("/d/a/1.jpg", 1),
            visto("/d/a b/1.jpg", 2),
            visto("/d/b/1.jpg", 3),
            visto("/d/c.mkv", 4),
        ];
        s.poner_vistos(&Ambito::Carpeta(Path::new("/d")), &vistos, 9)
            .unwrap();
        assert_eq!(privados(&s), ["/d/a/1.jpg"]);
        let adultos: Vec<_> = s
            .elementos()
            .unwrap()
            .into_iter()
            .filter(|e| e.adulto == Some(true))
            .map(|e| e.ruta)
            .collect();
        assert_eq!(adultos, [Path::new("/d/c.mkv")]);
    }

    #[test]
    fn lo_de_antes_es_dudoso_hasta_que_se_aclara() {
        let s = Store::en_memoria().unwrap();
        s.poner_vistos(&Ambito::Descarga("aa"), &[visto("/d/a.mkv", 1)], 9)
            .unwrap();
        s.poner_vistos(
            &Ambito::Carpeta(Path::new("/mio")),
            &[visto("/mio/b.mkv", 2)],
            9,
        )
        .unwrap();
        // Como la deja una versión que aún no lo apuntaba.
        s.db()
            .execute_batch("DROP TABLE privadas; ALTER TABLE elementos DROP COLUMN privado;")
            .unwrap();
        crate::store::crear_esquema(&s.db()).unwrap();
        assert_eq!(privados(&s), ["/d/a.mkv"]);
        assert_eq!(s.dudosos().unwrap(), 1);
        // Y no se repite cada vez que se abre.
        s.aclarar_dudosos().unwrap();
        crate::store::crear_esquema(&s.db()).unwrap();
        assert!(privados(&s).is_empty() && s.dudosos().unwrap() == 0);
    }

    #[test]
    fn lo_que_dice_la_persona_manda_sobre_la_busqueda_de_la_que_salio() {
        let s = Store::en_memoria().unwrap();
        s.marcar_adulta("aa").unwrap();
        let suyo = [visto("/d/a.mkv", 1)];
        s.poner_vistos(&Ambito::Descarga("aa"), &suyo, 9).unwrap();
        let e = &s.elementos().unwrap()[0];
        assert_eq!(e.adulto, Some(true));
        s.guardar_adultos(&[(e.id, Some(false))]).unwrap();
        s.poner_vistos(&Ambito::Descarga("aa"), &suyo, 9).unwrap();
        assert_eq!(s.elementos().unwrap()[0].adulto, Some(false));
    }

    /// La app creía que era de adultos y la persona dijo que no. Al quitar la descarga y devolverla no tiene que repetirlo, y
    /// si luego cambia de idea vale lo último.
    #[test]
    fn lo_que_la_persona_corrige_vuelve_corregido() {
        let s = Store::en_memoria().unwrap();
        let suyo = [visto("/otra/a.mkv", 1)];
        for (dicho, veces) in [(false, 2), (true, 1), (false, 1)] {
            for _ in 0..veces {
                s.marcar_adulta("aa").unwrap();
                s.poner_vistos(&Ambito::Descarga("aa"), &suyo, 9).unwrap();
                let e = &s.elementos().unwrap()[0];
                s.guardar_adultos(&[(e.id, Some(dicho))]).unwrap();
                s.quitar("aa").unwrap();
                assert!(s.elementos().unwrap().is_empty());
                s.poner_vistos(&Ambito::Descarga("aa"), &suyo, 9).unwrap();
                assert_eq!(s.elementos().unwrap()[0].adulto, Some(dicho));
                s.quitar("aa").unwrap();
            }
        }
    }

    /// Lo que se dedujo se sabe deducido hasta en el archivo que queda sin su descarga; lo que consta, manda.
    #[test]
    fn lo_deducido_de_adultos_no_se_confunde_con_lo_que_consta() {
        let s = Store::en_memoria().unwrap();
        // Como la deja una versión que no lo distinguía.
        s.db()
            .execute_batch(
                "DROP TABLE de_adultos; CREATE TABLE de_adultos (clave TEXT PRIMARY KEY);",
            )
            .unwrap();
        crate::store::crear_esquema(&s.db()).unwrap();
        s.deducir_adulta("aa").unwrap();
        s.marcar_adulta("bb").unwrap();
        s.deducir_adulta("bb").unwrap();
        s.deducir_adulta("cc").unwrap();
        s.marcar_adulta("cc").unwrap();
        for (d, n) in [("aa", 1), ("bb", 2), ("cc", 3), ("dd", 4)] {
            let suyo = [visto(&format!("/d/{d}.mkv"), n)];
            s.poner_vistos(&Ambito::Descarga(d), &suyo, 9).unwrap();
        }
        let como = |s: &Store| {
            let mut v: Vec<_> = s
                .elementos()
                .unwrap()
                .into_iter()
                .map(|e| (e.ruta.display().to_string(), e.adulto, e.adulto_deducido))
                .collect();
            v.sort();
            v
        };
        let de = |d: &str, a, deducido| (format!("/d/{d}.mkv"), a, deducido);
        let esperado = [
            de("aa", Some(true), true),
            de("bb", Some(true), false),
            de("cc", Some(true), false),
            de("dd", None, false),
        ];
        assert_eq!(como(&s), esperado);
        s.quitar("aa").unwrap();
        s.poner_vistos(
            &Ambito::Carpeta(Path::new("/d")),
            &[visto("/d/aa.mkv", 1)],
            9,
        )
        .unwrap();
        assert_eq!(como(&s)[0], esperado[0]);

        // Por parecerse, solo donde nadie ha dicho nada.
        let id = |r: &str| {
            let e = s.elementos().unwrap();
            e.into_iter().find(|e| e.ruta == Path::new(r)).unwrap().id
        };
        let (b, d) = (id("/d/bb.mkv"), id("/d/dd.mkv"));
        s.guardar_adultos(&[(b, Some(false))]).unwrap();
        s.deducir_adultos(&[b, d]).unwrap();
        assert_eq!(como(&s)[1], de("bb", Some(false), false));
        assert_eq!(como(&s)[3], de("dd", Some(true), true));
    }
}
