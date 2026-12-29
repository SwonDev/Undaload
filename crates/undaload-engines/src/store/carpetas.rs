//! Lo que se recuerda de las carpetas que se comparten y de las que han compartido con la persona. Las claves
//! y los enlaces de las invitaciones no están aquí: van en el Llavero.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::path::PathBuf;
use std::sync::PoisonError;

use rusqlite::{Connection, OptionalExtension as _, Transaction, params};

use super::Store;
use super::biblioteca::numero_nuevo;
use crate::Result;
use crate::rescate;
use undaload_compartir::invitacion::{Quien, Usos};

pub(super) fn crear(destino: &Connection) -> Result<()> {
    destino.execute_batch(
        "CREATE TABLE IF NOT EXISTS carpetas (
            id INTEGER PRIMARY KEY,
            ruta BLOB NOT NULL,
            solo TEXT,
            nombre TEXT NOT NULL,
            con TEXT NOT NULL,
            red TEXT NOT NULL,
            ed2k INTEGER NOT NULL,
            lo_nuevo INTEGER NOT NULL,
            sin_lugar INTEGER NOT NULL,
            parada INTEGER NOT NULL,
            apodo TEXT NOT NULL,
            creada INTEGER NOT NULL,
            dado INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS carpetas_admitido (
            carpeta INTEGER NOT NULL,
            ruta TEXT NOT NULL,
            PRIMARY KEY (carpeta, ruta)
        );
        CREATE TABLE IF NOT EXISTS carpetas_invitacion (
            id INTEGER PRIMARY KEY,
            carpeta INTEGER NOT NULL,
            nombre TEXT NOT NULL,
            creada INTEGER NOT NULL,
            caduca INTEGER,
            retirada INTEGER,
            visto INTEGER,
            bytes INTEGER NOT NULL,
            una_vez INTEGER NOT NULL,
            quien BLOB,
            entregada INTEGER
        );
        CREATE TABLE IF NOT EXISTS carpetas_bajado (
            invitacion INTEGER NOT NULL,
            ruta TEXT NOT NULL,
            cuando INTEGER NOT NULL,
            PRIMARY KEY (invitacion, ruta)
        );
        CREATE TABLE IF NOT EXISTS carpetas_recibida (
            id INTEGER PRIMARY KEY,
            senal TEXT NOT NULL,
            nombre TEXT NOT NULL,
            destino BLOB,
            creada INTEGER NOT NULL,
            caduca INTEGER,
            elegidos TEXT,
            bajando INTEGER NOT NULL,
            quien BLOB NOT NULL
        );",
    )?;
    Ok(())
}

/// Con quién se comparte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Con {
    /// Con quien tenga una invitación, por Tor.
    #[default]
    Invitados,
    /// Con cualquiera, por torrent.
    Cualquiera,
}

impl Con {
    fn clave(self) -> &'static str {
        match self {
            Self::Invitados => "invitados",
            Self::Cualquiera => "cualquiera",
        }
    }

    /// Lo que no se entienda se queda en lo privado.
    fn de(clave: &str) -> Self {
        if clave == "cualquiera" {
            Self::Cualquiera
        } else {
            Self::Invitados
        }
    }
}

/// Por dónde sale lo que se comparte con cualquiera.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Red {
    /// Por la VPN que haya; si hay varias o ninguna, espera a que se diga.
    #[default]
    LaVpn,
    /// Por esta y ninguna otra.
    Vpn(String),
    /// Por la conexión normal: lo ha dicho la persona.
    Normal,
}

impl Red {
    fn clave(&self) -> String {
        match self {
            Self::LaVpn => "vpn".to_owned(),
            Self::Vpn(cual) => format!("vpn:{cual}"),
            Self::Normal => "normal".to_owned(),
        }
    }

    /// Lo que no se entienda va por la VPN, que es lo que no enseña nada.
    fn de(clave: &str) -> Self {
        match clave.strip_prefix("vpn:") {
            Some(cual) if !cual.is_empty() => Self::Vpn(cual.to_owned()),
            _ if clave == "normal" => Self::Normal,
            _ => Self::LaVpn,
        }
    }
}

/// Una carpeta que se comparte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Carpeta {
    pub id: i64,
    pub ruta: PathBuf,
    /// Solo se da este archivo de ella, y nada más.
    pub solo: Option<String>,
    /// Cómo se llama para los demás.
    pub nombre: String,
    pub con: Con,
    pub red: Red,
    pub ed2k: bool,
    /// Lo que se añada a la carpeta sale solo.
    pub lo_nuevo: bool,
    /// Las fotos salen sin decir dónde se hicieron.
    pub sin_lugar: bool,
    pub parada: bool,
    /// Cómo se llama su servicio en el disco. No dice de qué carpeta es.
    pub apodo: String,
    pub creada: i64,
    /// Bytes dados en total.
    pub dado: u64,
}

/// Una invitación a una carpeta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invitacion {
    pub id: i64,
    pub carpeta: i64,
    /// Para quién es, dicho por la persona. No sale de aquí.
    pub nombre: String,
    pub creada: i64,
    pub caduca: Option<u64>,
    pub retirada: Option<u64>,
    /// La última vez que se usó.
    pub visto: Option<u64>,
    pub bytes: u64,
    /// Archivos que se ha llevado enteros.
    pub enteros: usize,
    /// Vale una vez, y de quién es si ya la ha usado alguien.
    pub usos: Usos,
    /// Era de una vez y se lo ha llevado.
    pub entregada: Option<u64>,
}

/// Una carpeta que otra persona comparte con esta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recibida {
    pub id: i64,
    /// Con qué se reconoce la misma invitación.
    pub senal: String,
    pub nombre: String,
    /// Dónde se guarda; nada si aún no se ha bajado nada.
    pub destino: Option<PathBuf>,
    pub creada: i64,
    pub caduca: Option<u64>,
    /// Qué se ha elegido bajar; nada, todo.
    pub elegidos: Option<Vec<String>>,
    /// Estaba bajando: al abrir la app sigue sola.
    pub bajando: bool,
    /// Con qué la reconoce quien la da, si es de un solo uso.
    pub quien: Quien,
}

/// Con qué nombre consta lo bajado de una carpeta entre las descargas.
#[must_use]
pub fn id_de_descarga(recibida: i64) -> String {
    format!("carpeta-{recibida}")
}

/// Con qué empieza lo que ha llegado de otro aparato de casa.
pub const DE_CASA: &str = "casa:";

/// ¿Es de una carpeta que ha dado otra persona, o ha llegado de otro aparato? Lo suyo está en una carpeta para
/// ello solo.
#[must_use]
pub fn es_recibida(descarga: &str) -> bool {
    descarga.starts_with(DE_CASA)
        || descarga
            .strip_prefix("carpeta-")
            .is_some_and(|n| n.parse::<i64>().is_ok())
}

fn ahora() -> i64 {
    undaload_compartir::invitacion::ahora().cast_signed()
}

fn en_ruta(b: &[u8]) -> PathBuf {
    PathBuf::from(OsStr::from_bytes(b))
}

impl Store {
    /// Las que se comparten, de la primera a la última.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn carpetas(&self) -> Result<Vec<Carpeta>> {
        let db = self.db();
        let mut consulta = db.prepare(
            "SELECT id, ruta, nombre, con, red, ed2k, lo_nuevo, sin_lugar, parada, apodo, creada, dado, solo
             FROM carpetas ORDER BY creada, id",
        )?;
        let filas = consulta.query_map([], |f| {
            Ok(Carpeta {
                id: f.get(0)?,
                ruta: en_ruta(&f.get::<_, Vec<u8>>(1)?),
                nombre: f.get(2)?,
                con: Con::de(&f.get::<_, String>(3)?),
                red: Red::de(&f.get::<_, String>(4)?),
                ed2k: f.get(5)?,
                lo_nuevo: f.get(6)?,
                sin_lugar: f.get(7)?,
                parada: f.get(8)?,
                apodo: f.get(9)?,
                creada: f.get(10)?,
                dado: f.get::<_, i64>(11)?.cast_unsigned(),
                solo: f.get(12)?,
            })
        })?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Un número para una carpeta que se va a guardar: su clave va antes al Llavero.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn numero_de_carpeta(&self) -> Result<i64> {
        numero_nuevo(&self.db(), "carpetas")
    }

    /// Lo mismo para una invitación.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn numero_de_invitacion(&self) -> Result<i64> {
        numero_nuevo(&self.db(), "carpetas_invitacion")
    }

    /// Guarda una carpeta, nueva o cambiada. Lo dado no se toca: tiene su cuenta.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn guardar_carpeta(&self, c: &Carpeta) -> Result<()> {
        self.db().execute(
            "INSERT INTO carpetas (id, ruta, nombre, con, red, ed2k, lo_nuevo, sin_lugar, parada, apodo,
                                   creada, dado, solo)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, ?12)
             ON CONFLICT (id) DO UPDATE SET nombre = ?3, con = ?4, red = ?5, ed2k = ?6,
                 lo_nuevo = ?7, sin_lugar = ?8, parada = ?9",
            params![
                c.id,
                c.ruta.as_os_str().as_bytes(),
                c.nombre,
                c.con.clave(),
                c.red.clave(),
                c.ed2k,
                c.lo_nuevo,
                c.sin_lugar,
                c.parada,
                c.apodo,
                c.creada,
                c.solo,
            ],
        )?;
        Ok(())
    }

    /// Suma lo que ha dado una carpeta.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn sumar_dado(&self, carpeta: i64, bytes: u64) -> Result<()> {
        self.db().execute(
            "UPDATE carpetas SET dado = dado + ?2 WHERE id = ?1",
            params![carpeta, bytes.cast_signed()],
        )?;
        Ok(())
    }

    /// Borra algo de la base y de su última copia sana, y sin dejarlo escrito en las páginas que quedan libres.
    fn borrar_del_todo(&self, borrar: impl Fn(&Transaction<'_>) -> Result<()>) -> Result<()> {
        let en = |db: &mut Connection| -> Result<()> {
            let limpio = |db: &Connection, si: bool| {
                db.query_row(&format!("PRAGMA secure_delete = {si}"), [], |_| Ok(()))
            };
            limpio(db, true)?;
            let fin = (|| {
                let cambios = db.transaction()?;
                borrar(&cambios)?;
                cambios.commit()?;
                Ok(())
            })();
            limpio(db, false)?;
            fin
        };
        let _turno = rescate::COPIANDO
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(ruta) = &self.ruta {
            rescate::tambien_en_la_copia(ruta, |db| {
                // Una copia de antes de que hubiera carpetas no tiene nada que borrar.
                crear(db)?;
                en(db)
            })?;
        }
        en(&mut self.db())
    }

    /// Olvida una carpeta con todo lo suyo: invitaciones, quién se llevó qué y lo que se admitió. También en la
    /// copia de la base.
    ///
    /// # Errors
    /// Si no se puede escribir: entonces no se borra nada de la base.
    pub fn olvidar_carpeta(&self, carpeta: i64) -> Result<()> {
        self.borrar_del_todo(|cambios| {
            cambios.execute(
                "DELETE FROM carpetas_bajado WHERE invitacion IN
                 (SELECT id FROM carpetas_invitacion WHERE carpeta = ?1)",
                params![carpeta],
            )?;
            for tabla in ["carpetas_invitacion", "carpetas_admitido"] {
                cambios.execute(
                    &format!("DELETE FROM {tabla} WHERE carpeta = ?1"),
                    params![carpeta],
                )?;
            }
            cambios.execute("DELETE FROM carpetas WHERE id = ?1", params![carpeta])?;
            Ok(())
        })
    }

    /// Lo que la persona ya dejó salir, para cuando lo nuevo no sale solo.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn admitido(&self, carpeta: i64) -> Result<BTreeSet<String>> {
        let db = self.db();
        let mut consulta = db.prepare("SELECT ruta FROM carpetas_admitido WHERE carpeta = ?1")?;
        let filas = consulta.query_map(params![carpeta], |f| f.get(0))?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Deja salir justo eso, y nada de lo que venga después.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn dejar_salir<'r>(
        &self,
        carpeta: i64,
        rutas: impl IntoIterator<Item = &'r str>,
    ) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute(
            "DELETE FROM carpetas_admitido WHERE carpeta = ?1",
            params![carpeta],
        )?;
        {
            let mut poner = cambios.prepare(
                "INSERT OR IGNORE INTO carpetas_admitido (carpeta, ruta) VALUES (?1, ?2)",
            )?;
            for ruta in rutas {
                poner.execute(params![carpeta, ruta])?;
            }
        }
        cambios.commit()?;
        Ok(())
    }

    /// Las invitaciones de todas las carpetas, de la última a la primera.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn invitaciones(&self) -> Result<Vec<Invitacion>> {
        let db = self.db();
        let mut consulta = db.prepare(
            "SELECT i.id, i.carpeta, i.nombre, i.creada, i.caduca, i.retirada, i.visto, i.bytes,
                    (SELECT COUNT(*) FROM carpetas_bajado b WHERE b.invitacion = i.id),
                    i.una_vez, i.quien, i.entregada
             FROM carpetas_invitacion i ORDER BY i.creada DESC, i.id DESC",
        )?;
        let natural = |n: Option<i64>| n.map(i64::cast_unsigned);
        let filas = consulta.query_map([], |f| {
            Ok(Invitacion {
                id: f.get(0)?,
                carpeta: f.get(1)?,
                nombre: f.get(2)?,
                creada: f.get(3)?,
                caduca: natural(f.get(4)?),
                retirada: natural(f.get(5)?),
                visto: natural(f.get(6)?),
                bytes: f.get::<_, i64>(7)?.cast_unsigned(),
                enteros: usize::try_from(f.get::<_, i64>(8)?).unwrap_or(0),
                usos: if f.get(9)? {
                    Usos::Uno(f.get::<_, Option<[u8; 16]>>(10)?.map(Quien))
                } else {
                    Usos::Muchos
                },
                entregada: natural(f.get(11)?),
            })
        })?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Apunta una invitación nueva.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn invitar(
        &self,
        id: i64,
        carpeta: i64,
        nombre: &str,
        caduca: Option<u64>,
        usos: Usos,
    ) -> Result<()> {
        self.db().execute(
            "INSERT INTO carpetas_invitacion (id, carpeta, nombre, creada, caduca, bytes, una_vez)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![
                id,
                carpeta,
                nombre,
                ahora(),
                caduca.map(u64::cast_signed),
                usos != Usos::Muchos,
            ],
        )?;
        Ok(())
    }

    /// Apunta de quién es una de un solo uso. La primera vez que se dice es la que vale.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn coger_invitacion(&self, id: i64, quien: Quien) -> Result<()> {
        self.db().execute(
            "UPDATE carpetas_invitacion SET quien = ?2 WHERE id = ?1 AND una_vez AND quien IS NULL",
            params![id, quien.0],
        )?;
        Ok(())
    }

    /// Apunta que se ha llevado lo de una de un solo uso: desde ahora no vale.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn entregar_invitacion(&self, id: i64) -> Result<()> {
        self.db().execute(
            "UPDATE carpetas_invitacion SET entregada = ?2, retirada = COALESCE(retirada, ?2)
             WHERE id = ?1 AND una_vez AND entregada IS NULL",
            params![id, ahora()],
        )?;
        Ok(())
    }

    /// Apunta que se ha retirado. Lo que se llevó con ella sigue constando.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn retirar_invitacion(&self, id: i64) -> Result<()> {
        self.db().execute(
            "UPDATE carpetas_invitacion SET retirada = ?2 WHERE id = ?1 AND retirada IS NULL",
            params![id, ahora()],
        )?;
        Ok(())
    }

    /// Apunta lo que se ha llevado una invitación desde la última vez.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn anotar_bajado(
        &self,
        id: i64,
        bytes: u64,
        enteros: &[String],
        visto: Option<u64>,
    ) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute(
            "UPDATE carpetas_invitacion SET bytes = bytes + ?2, visto = COALESCE(?3, visto) WHERE id = ?1",
            params![id, bytes.cast_signed(), visto.map(u64::cast_signed)],
        )?;
        cambios.execute(
            "UPDATE carpetas SET dado = dado + ?2
             WHERE id = (SELECT carpeta FROM carpetas_invitacion WHERE id = ?1)",
            params![id, bytes.cast_signed()],
        )?;
        for ruta in enteros {
            cambios.execute(
                "INSERT INTO carpetas_bajado (invitacion, ruta, cuando) VALUES (?1, ?2, ?3)
                 ON CONFLICT (invitacion, ruta) DO UPDATE SET cuando = ?3",
                params![id, ruta, ahora()],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Lo último que se ha llevado entero una invitación, y cuándo.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn bajado_con(&self, id: i64, cuantos: usize) -> Result<Vec<(String, i64)>> {
        let db = self.db();
        let mut consulta = db.prepare(
            "SELECT ruta, cuando FROM carpetas_bajado WHERE invitacion = ?1
             ORDER BY cuando DESC, ruta LIMIT ?2",
        )?;
        let tope = i64::try_from(cuantos).unwrap_or(i64::MAX);
        let filas = consulta.query_map(params![id, tope], |f| Ok((f.get(0)?, f.get(1)?)))?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Las carpetas que han compartido con la persona.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn recibidas(&self) -> Result<Vec<Recibida>> {
        let db = self.db();
        let mut consulta = db.prepare(
            "SELECT id, senal, nombre, destino, creada, caduca, elegidos, bajando, quien
             FROM carpetas_recibida ORDER BY creada DESC, id DESC",
        )?;
        let filas = consulta.query_map([], |f| {
            Ok(Recibida {
                id: f.get(0)?,
                senal: f.get(1)?,
                nombre: f.get(2)?,
                destino: f.get::<_, Option<Vec<u8>>>(3)?.map(|b| en_ruta(&b)),
                creada: f.get(4)?,
                caduca: f.get::<_, Option<i64>>(5)?.map(i64::cast_unsigned),
                elegidos: f
                    .get::<_, Option<String>>(6)?
                    .and_then(|t| serde_json::from_str(&t).ok()),
                bajando: f.get(7)?,
                quien: Quien(f.get(8)?),
            })
        })?;
        Ok(filas.collect::<rusqlite::Result<_>>()?)
    }

    /// Guarda una recibida, nueva (con `id` cero) o cambiada, y da su número.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn guardar_recibida(&self, r: &Recibida) -> Result<i64> {
        let db = self.db();
        let sabida: Option<i64> = db
            .query_row(
                "SELECT id FROM carpetas_recibida WHERE id = ?1 OR senal = ?2",
                params![r.id, r.senal],
                |f| f.get(0),
            )
            .optional()?;
        let id = match sabida {
            Some(id) => id,
            None => numero_nuevo(&db, "carpetas_recibida")?,
        };
        let elegidos = r.elegidos.as_ref().map(serde_json::to_string).transpose()?;
        db.execute(
            "INSERT INTO carpetas_recibida (id, senal, nombre, destino, creada, caduca, elegidos, bajando,
                                            quien)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT (id) DO UPDATE SET nombre = ?3, destino = ?4, caduca = ?6, elegidos = ?7,
                 bajando = ?8",
            params![
                id,
                r.senal,
                r.nombre,
                r.destino.as_ref().map(|d| d.as_os_str().as_bytes()),
                ahora(),
                r.caduca.map(u64::cast_signed),
                elegidos,
                r.bajando,
                r.quien.0,
            ],
        )?;
        Ok(id)
    }

    /// Olvida una recibida, también en la copia de la base. Lo bajado se queda donde está.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn olvidar_recibida(&self, id: i64) -> Result<()> {
        self.borrar_del_todo(|cambios| {
            cambios.execute("DELETE FROM carpetas_recibida WHERE id = ?1", params![id])?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn una(store: &Store) -> Carpeta {
        let c = Carpeta {
            id: store.numero_de_carpeta().unwrap(),
            ruta: "/tmp/Fotos".into(),
            solo: None,
            nombre: "Fotos".into(),
            con: Con::Invitados,
            red: Red::LaVpn,
            ed2k: false,
            lo_nuevo: true,
            sin_lugar: true,
            parada: false,
            apodo: "c00".into(),
            creada: 5,
            dado: 0,
        };
        store.guardar_carpeta(&c).unwrap();
        c
    }

    #[test]
    fn se_guarda_se_cambia_y_se_olvida_con_todo_lo_suyo() {
        let store = Store::en_memoria().unwrap();
        let mut c = una(&store);
        assert_eq!(store.carpetas().unwrap(), [c.clone()]);
        let i = store.numero_de_invitacion().unwrap();
        store
            .invitar(i, c.id, "Marta", Some(99), Usos::Muchos)
            .unwrap();
        store
            .anotar_bajado(i, 40, &["a.txt".into()], Some(7))
            .unwrap();
        store
            .anotar_bajado(i, 2, &["a.txt".into(), "b.txt".into()], None)
            .unwrap();
        let [suya] = &store.invitaciones().unwrap()[..] else {
            panic!("una");
        };
        assert_eq!(
            (suya.bytes, suya.enteros, suya.visto, suya.caduca),
            (42, 2, Some(7), Some(99))
        );
        assert_eq!(store.bajado_con(i, 10).unwrap().len(), 2);
        // Guardar otra vez la carpeta no borra lo que ha dado.
        c.red = Red::Vpn("utun9".into());
        c.con = Con::Cualquiera;
        store.guardar_carpeta(&c).unwrap();
        assert_eq!(
            store.carpetas().unwrap(),
            [Carpeta {
                dado: 42,
                ..c.clone()
            }]
        );
        store.retirar_invitacion(i).unwrap();
        assert!(store.invitaciones().unwrap()[0].retirada.is_some());
        store.dejar_salir(c.id, ["a.txt", "b.txt"]).unwrap();
        store.dejar_salir(c.id, ["a.txt"]).unwrap();
        assert_eq!(store.admitido(c.id).unwrap().len(), 1);
        store.olvidar_carpeta(c.id).unwrap();
        assert!(store.carpetas().unwrap().is_empty() && store.invitaciones().unwrap().is_empty());
        assert!(
            store.bajado_con(i, 10).unwrap().is_empty() && store.admitido(c.id).unwrap().is_empty()
        );
        assert!(
            store.numero_de_carpeta().unwrap() > c.id,
            "su número no lo hereda otra"
        );
    }

    #[test]
    fn lo_olvidado_no_queda_ni_en_la_copia_de_ayer() {
        let base = std::env::temp_dir().join(format!("undaload-olvido-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let ruta = base.join("u.db");
        let store = Store::abrir(&ruta).unwrap();
        let (fuera, queda) = (una(&store), una(&store));
        let con = |c: &Carpeta, quien: &str| {
            let i = store.numero_de_invitacion().unwrap();
            store.invitar(i, c.id, quien, None, Usos::Muchos).unwrap();
            store
                .anotar_bajado(i, 1, &[format!("de-{quien}.txt")], None)
                .unwrap();
        };
        con(&fuera, "MARTARUIZ");
        con(&queda, "LUISPAZ");
        let recibida = store
            .guardar_recibida(&Recibida {
                id: 0,
                senal: "abc".into(),
                nombre: "BODADEANA".into(),
                destino: None,
                creada: 0,
                caduca: None,
                elegidos: None,
                bajando: false,
                quien: Quien([5; 16]),
            })
            .unwrap();
        store.copiar_si_toca().unwrap();
        let copia = rescate::copia_sana(&ruta);
        let era = std::fs::metadata(&copia).unwrap().modified().unwrap();
        let esta = |r: &std::path::Path, que: &str| {
            std::fs::read(r)
                .unwrap()
                .windows(que.len())
                .any(|v| v == que.as_bytes())
        };
        assert!(esta(&copia, "MARTARUIZ") && esta(&copia, "BODADEANA"));
        store.olvidar_carpeta(fuera.id).unwrap();
        store.olvidar_recibida(recibida).unwrap();
        for r in [&ruta, &copia] {
            assert!(!esta(r, "MARTARUIZ") && !esta(r, "BODADEANA"), "{r:?}");
            assert!(esta(r, "LUISPAZ"), "lo demás sigue en {r:?}");
        }
        assert_eq!(std::fs::metadata(&copia).unwrap().modified().unwrap(), era);
        // Una copia que no se deja cambiar se quita: no puede quedarse con lo que se ha olvidado.
        std::fs::write(&copia, b"esto no es una base LUISPAZ").unwrap();
        store.olvidar_carpeta(queda.id).unwrap();
        assert!(!copia.exists() && store.carpetas().unwrap().is_empty());
        let restos = std::fs::read_dir(&base).unwrap().count();
        drop(store);
        std::fs::remove_dir_all(&base).unwrap();
        assert_eq!(restos, 1, "solo la base");
    }

    #[test]
    fn la_de_un_solo_uso_es_del_primero_y_se_acaba_una_vez() {
        let store = Store::en_memoria().unwrap();
        let c = una(&store);
        let (suya, otra) = (
            store.numero_de_invitacion().unwrap(),
            store.numero_de_invitacion().unwrap() + 1,
        );
        store
            .invitar(suya, c.id, "", None, Usos::Uno(None))
            .unwrap();
        store.invitar(otra, c.id, "", None, Usos::Muchos).unwrap();
        for quien in [3, 4] {
            store.coger_invitacion(suya, Quien([quien; 16])).unwrap();
            store.coger_invitacion(otra, Quien([quien; 16])).unwrap();
        }
        store.entregar_invitacion(suya).unwrap();
        store.entregar_invitacion(otra).unwrap();
        let todas = store.invitaciones().unwrap();
        let de = |id| todas.iter().find(|i| i.id == id).unwrap();
        assert_eq!(de(suya).usos, Usos::Uno(Some(Quien([3; 16]))));
        assert!(de(suya).entregada.is_some() && de(suya).retirada.is_some());
        assert_eq!(
            (de(otra).usos, de(otra).entregada, de(otra).retirada),
            (Usos::Muchos, None, None)
        );
    }

    #[test]
    fn lo_que_no_se_entiende_se_queda_en_lo_que_menos_ensena() {
        assert_eq!(
            (Con::de("zzz"), Red::de("zzz")),
            (Con::Invitados, Red::LaVpn)
        );
        for red in [Red::LaVpn, Red::Vpn("utun4".into()), Red::Normal] {
            assert_eq!(Red::de(&red.clave()), red);
        }
    }

    #[test]
    fn una_invitacion_recibida_dos_veces_es_la_misma() {
        let store = Store::en_memoria().unwrap();
        let mut r = Recibida {
            id: 0,
            senal: "abc".into(),
            nombre: "Verano".into(),
            destino: None,
            creada: 0,
            caduca: None,
            elegidos: None,
            bajando: false,
            quien: Quien([5; 16]),
        };
        let id = store.guardar_recibida(&r).unwrap();
        r.elegidos = Some(vec!["a".into()]);
        r.destino = Some("/tmp/x".into());
        assert_eq!(store.guardar_recibida(&r).unwrap(), id);
        let [suya] = &store.recibidas().unwrap()[..] else {
            panic!("una");
        };
        assert_eq!((&suya.elegidos, &suya.destino), (&r.elegidos, &r.destino));
        store.olvidar_recibida(id).unwrap();
        assert!(store.recibidas().unwrap().is_empty());
    }

    /// Lo recibido está en una carpeta para ello solo: tomar por tal otra descarga se llevaría la carpeta entera.
    #[test]
    fn solo_lo_recibido_consta_como_recibido() {
        for si in [
            id_de_descarga(1),
            id_de_descarga(i64::MAX),
            format!("{DE_CASA}x"),
        ] {
            assert!(es_recibida(&si), "{si}");
        }
        for no in [
            "",
            "carpeta-",
            "carpeta-1a",
            "carpeta-1-2",
            "Carpeta-1",
            "cas",
        ] {
            assert!(!es_recibida(no), "{no}");
        }
        assert!(!es_recibida(&"ab".repeat(20)));
    }
}
