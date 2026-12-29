//! Qué puede contarse a otro aparato de la persona y qué no. De cada cosa que se apunta se dice, al apuntarla, que no fue
//! con la búsqueda privada. De lo que no lo diga no se sabe, y no sale: es lo que se apuntó antes de que existiera esto.
//!
//! En privado no se apunta solo nada. Lo que la persona hace a mano, sus notas y lo que marca como visto, sí se guarda, y
//! se queda aquí.

use rusqlite::{Connection, OptionalExtension as _, params};

use super::Store;
use crate::Result;

/// De qué es.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum De {
    /// Por dónde se iba en un vídeo o un audiolibro.
    Miradas,
    /// Por dónde se iba en algo que se lee.
    Lecturas,
    Vistos,
    /// Señales, subrayados y notas.
    Apuntes,
    /// Lo que se ha oído de cada canción y por dónde se iba.
    Oidas,
}

impl De {
    const fn nombre(self) -> &'static str {
        match self {
            Self::Miradas => "miradas",
            Self::Lecturas => "lecturas",
            Self::Vistos => "vistos",
            Self::Apuntes => "apuntes",
            Self::Oidas => "oidas",
        }
    }
}

/// Consta que no fue en privado.
const LIMPIA: i64 = 1;
/// Algo de ello se hizo en privado. Ya no deja de estarlo hasta que se borra.
const PRIVADA: i64 = 2;

pub(super) fn crear(destino: &Connection) -> Result<()> {
    // Con número de fila: reparar una base dañada recorre las tablas por él.
    destino.execute_batch(
        "CREATE TABLE IF NOT EXISTS salidas (
            de TEXT NOT NULL,
            clave BLOB NOT NULL,
            como INTEGER NOT NULL,
            PRIMARY KEY (de, clave)
        );",
    )?;
    Ok(())
}

/// Se acaba de apuntar, y no en privado.
pub(super) fn limpia(db: &Connection, de: De, clave: &[u8]) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO salidas (de, clave, como) VALUES (?1, ?2, ?3)",
        params![de.nombre(), clave, LIMPIA],
    )?;
    Ok(())
}

/// Lo que hay ahora vino de otro sitio y no se sabe cómo se apuntó. Lo que era privado lo sigue siendo.
pub(super) fn dudosa(db: &Connection, de: De, clave: &[u8]) -> Result<()> {
    db.execute(
        "DELETE FROM salidas WHERE de = ?1 AND clave = ?2 AND como <> ?3",
        params![de.nombre(), clave, PRIVADA],
    )?;
    Ok(())
}

pub(super) fn privada(db: &Connection, de: De, clave: &[u8]) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO salidas (de, clave, como) VALUES (?1, ?2, ?3)",
        params![de.nombre(), clave, PRIVADA],
    )?;
    Ok(())
}

/// Se ha borrado: de ello ya no hay nada que decir.
pub(super) fn olvidada(db: &Connection, de: De, clave: &[u8]) -> Result<()> {
    db.execute(
        "DELETE FROM salidas WHERE de = ?1 AND clave = ?2",
        params![de.nombre(), clave],
    )?;
    Ok(())
}

/// Las que son privadas, para que en otro Mac lo sigan siendo.
pub(super) fn las_privadas(db: &Connection, de: De) -> Result<Vec<String>> {
    let mut consulta =
        db.prepare("SELECT CAST(clave AS TEXT) FROM salidas WHERE de = ?1 AND como = ?2")?;
    let filas = consulta.query_map(params![de.nombre(), PRIVADA], |f| f.get(0))?;
    Ok(filas.collect::<rusqlite::Result<_>>()?)
}

impl Store {
    /// Lo que se acaba de hacer a mano con esto ha sido con la búsqueda privada: se queda aquí.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn no_sale(&self, de: De, clave: &str) -> Result<()> {
        privada(&self.db(), de, clave.as_bytes())
    }

    /// ¿Consta que esto no se hizo en privado? Si no se sabe, no.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn puede_salir(&self, de: De, clave: &[u8]) -> Result<bool> {
        let como: Option<i64> = self
            .db()
            .query_row(
                "SELECT como FROM salidas WHERE de = ?1 AND clave = ?2",
                params![de.nombre(), clave],
                |f| f.get(0),
            )
            .optional()?;
        Ok(como == Some(LIMPIA))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{LoSuyo, Marca, Mirada, Visto};
    use super::*;

    fn mirada(cuando: i64) -> Mirada {
        Mirada {
            obra: "serie:silo".into(),
            ruta: "/v/Silo S01E03.mkv".into(),
            segundo: 600.0,
            cuando,
            ..Mirada::default()
        }
    }

    fn sale(s: &Store, de: De, clave: &str) -> bool {
        s.puede_salir(de, clave.as_bytes()).expect("lee")
    }

    #[test]
    fn lo_que_ya_estaba_no_sale_hasta_que_se_vuelve_a_ver() {
        let s = Store::en_memoria().expect("base");
        super::super::recuerdos::poner_mirada(&s.db(), &mirada(10)).expect("de antes");
        assert!(!sale(&s, De::Miradas, "serie:silo"));
        // Quitarla de «Continuar viendo» la vuelve a escribir, y no es haberla visto.
        let quitada = Mirada {
            oculta: true,
            ..mirada(10)
        };
        s.guardar_miradas(&[quitada]).expect("la quita");
        assert!(!sale(&s, De::Miradas, "serie:silo"));
        s.guardar_miradas(&[mirada(20)]).expect("la ve");
        assert!(sale(&s, De::Miradas, "serie:silo"));
        s.quitar_mirada("serie:silo").expect("la olvida");
        assert!(!sale(&s, De::Miradas, "serie:silo"));
    }

    #[test]
    fn una_nota_escrita_en_privado_deja_dentro_las_de_su_libro() {
        let s = Store::en_memoria().expect("base");
        s.guardar_apuntes("epub:1:1", Some("{}"), 1).expect("nota");
        assert!(sale(&s, De::Apuntes, "epub:1:1"));
        s.no_sale(De::Apuntes, "epub:1:1").expect("en privado");
        s.guardar_apuntes("epub:1:1", Some("{\"a\":1}"), 2)
            .expect("otra, ya sin él");
        assert!(!sale(&s, De::Apuntes, "epub:1:1"));
        // Las que ya tenía un libro de antes no se sabe cómo se escribieron.
        s.db()
            .execute("INSERT INTO apuntes VALUES ('pdf:2:2', '{}', 1)", [])
            .expect("de antes");
        s.guardar_apuntes("pdf:2:2", Some("{\"a\":1}"), 2)
            .expect("otra");
        assert!(!sale(&s, De::Apuntes, "pdf:2:2"));
    }

    #[test]
    fn lo_leido_y_lo_marcado_a_mano() {
        let s = Store::en_memoria().expect("base");
        s.guardar_lectura("epub:1:1", &Marca::default(), 1)
            .expect("lee");
        assert!(sale(&s, De::Lecturas, "epub:1:1"));
        let visto = Visto {
            visto: true,
            ..Visto::default()
        };
        let suyo = [("cine:metropolis".to_owned(), Some(visto))];
        s.guardar_vistos(&suyo).expect("marca");
        assert!(sale(&s, De::Vistos, "cine:metropolis"));
        s.guardar_vistos(&suyo).expect("marca");
        s.no_sale(De::Vistos, "cine:metropolis")
            .expect("en privado");
        assert!(!sale(&s, De::Vistos, "cine:metropolis"));
    }

    #[test]
    fn lo_que_viene_de_otro_mac_no_sale_y_lo_privado_lo_sigue_siendo() {
        let de = Store::en_memoria().expect("base");
        de.guardar_miradas(&[mirada(20)]).expect("la ve");
        de.guardar_apuntes("epub:1:1", Some("{}"), 1).expect("nota");
        de.no_sale(De::Apuntes, "epub:1:1").expect("en privado");
        let suyo: LoSuyo = de.lo_suyo().expect("lo saca");
        assert_eq!(suyo.apuntes_privados, ["epub:1:1"]);
        let a = Store::en_memoria().expect("base");
        let como = super::super::Como {
            aporta: &|_, _| true,
            juntar: &|_, alli| Some(alli.to_owned()),
            quiero_ver: None,
        };
        a.sumar_lo_suyo(&suyo, &como, 30).expect("lo trae");
        assert!(!sale(&a, De::Miradas, "serie:silo"));
        a.guardar_apuntes("epub:1:1", Some("{\"a\":1}"), 40)
            .expect("otra");
        assert!(!sale(&a, De::Apuntes, "epub:1:1"));
    }
}
