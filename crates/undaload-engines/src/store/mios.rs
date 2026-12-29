//! Los otros Mac de la persona y por dónde iban las cosas en ellos. Lo que cuenta cada uno se guarda aparte y con su
//! nombre, sin tocar lo de aquí: dejar de ser suyo es borrar lo suyo, y ya está.
//!
//! De lo de aquí se lleva un número por obra, que sube cada vez que se apunta: con él se sabe qué le falta a cada uno.

use rusqlite::{Connection, OptionalExtension as _, Transaction, params};

use super::{De, Store};
use crate::Result;
use crate::mios::{AProposito, Ficha, POR_ENVIO, Punto};

/// Obras que se guardan de cada uno. Las más antiguas se van.
const DE_CADA_UNO: i64 = 20_000;

pub(super) fn crear(destino: &Connection) -> Result<()> {
    destino.execute_batch(
        "CREATE TABLE IF NOT EXISTS mios (
            aparato TEXT PRIMARY KEY,
            tengo INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS mios_llegado (
            aparato TEXT NOT NULL,
            obra TEXT NOT NULL,
            numero INTEGER NOT NULL,
            cuando INTEGER NOT NULL,
            datos TEXT NOT NULL,
            PRIMARY KEY (aparato, obra)
        );
        CREATE TABLE IF NOT EXISTS mios_sabido (
            obra TEXT NOT NULL,
            aparato TEXT NOT NULL,
            numero INTEGER NOT NULL,
            PRIMARY KEY (obra, aparato)
        );
        CREATE INDEX IF NOT EXISTS mios_llegado_obra ON mios_llegado (obra);
        CREATE TABLE IF NOT EXISTS mios_mio (
            numero INTEGER PRIMARY KEY,
            obra TEXT NOT NULL UNIQUE,
            datos TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS mios_cuenta (
            cual INTEGER PRIMARY KEY,
            ultimo INTEGER NOT NULL
        );",
    )?;
    Ok(())
}

fn numero(n: i64) -> u64 {
    u64::try_from(n).unwrap_or_default()
}

/// El último número que se ha dado aquí, aunque lo suyo ya no esté.
fn ultimo(db: &Connection) -> Result<i64> {
    let dado: Option<i64> = db
        .query_row("SELECT ultimo FROM mios_cuenta WHERE cual = 1", [], |f| {
            f.get(0)
        })
        .optional()?;
    // Si la cuenta se perdió al reparar la base, al menos lo que hay.
    let hay: i64 = db.query_row("SELECT COALESCE(MAX(numero), 0) FROM mios_mio", [], |f| {
        f.get(0)
    })?;
    Ok(dado.unwrap_or_default().max(hay))
}

fn seguir_desde(db: &Connection, ultimo: i64) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO mios_cuenta (cual, ultimo) VALUES (1, ?1)",
        params![ultimo],
    )?;
    Ok(())
}

/// Lo último que se contó de una obra.
fn contada(db: &Connection, obra: &str) -> Result<Option<Ficha>> {
    let datos = db
        .prepare_cached("SELECT datos FROM mios_mio WHERE obra = ?1")?
        .query_row(params![obra], |f| f.get::<_, String>(0))
        .optional()?;
    Ok(datos.and_then(|d| serde_json::from_str(&d).ok()))
}

/// Lo apunta con un número nuevo. El de antes de esa obra ya no hace falta: solo se cuenta el último.
fn poner(cambios: &Transaction<'_>, ficha: impl FnOnce(u64) -> Ficha) -> Result<()> {
    let n = ultimo(cambios)? + 1;
    let ficha = ficha(numero(n));
    cambios.execute(
        "DELETE FROM mios_mio WHERE obra = ?1",
        params![ficha.obra()],
    )?;
    cambios.execute(
        "INSERT INTO mios_mio (numero, obra, datos) VALUES (?1, ?2, ?3)",
        params![n, ficha.obra(), serde_json::to_string(&ficha)?],
    )?;
    seguir_desde(cambios, n)
}

/// Lo de los demás que la persona ya conocía aquí. Se apunta aunque lo de aquí no se cuente.
fn ya_se_sabe(cambios: &Transaction<'_>, punto: &Punto) -> Result<()> {
    for (aparato, n) in &punto.sabe {
        cambios.execute(
            "INSERT INTO mios_sabido (obra, aparato, numero) VALUES (?1, ?2, ?3)
             ON CONFLICT (obra, aparato) DO UPDATE SET numero = MAX(numero, excluded.numero)",
            params![punto.obra, aparato, i64::try_from(*n).unwrap_or(i64::MAX)],
        )?;
    }
    Ok(())
}

/// Lo que ha llegado de los otros y lo que se necesita para elegir entre ello y lo de aquí.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contado {
    /// De cada aparato, un punto por obra, y cuándo llegó aquí, en segundos Unix.
    pub llegado: Vec<(String, Punto, i64)>,
    /// Obra, aparato y hasta qué número suyo se conocía aquí.
    pub sabido: Vec<(String, String, u64)>,
    /// Lo último que se contó de aquí de esas mismas obras.
    pub mia: Vec<Punto>,
}

impl Store {
    /// Apunta por dónde va algo de aquí, para contárselo a los otros. Solo si consta que no es de lo privado: `de` dice
    /// dónde está apuntado, con la obra por clave. Lo que ya se contó igual no se repite. Devuelve cuántas se van a contar.
    ///
    /// # Errors
    /// Si no se puede escribir; entonces no cambia nada.
    pub fn contar_a_los_mios(&self, de: De, puntos: Vec<Punto>) -> Result<usize> {
        let mut salen = Vec::with_capacity(puntos.len());
        for punto in puntos {
            let sale = self.puede_salir(de, punto.obra.as_bytes())?;
            salen.push((punto, sale));
        }
        let mut db = self.db();
        let cambios = db.transaction()?;
        let mut cuantas = 0;
        for (mut punto, sale) in salen {
            ya_se_sabe(&cambios, &punto)?;
            if !sale {
                continue;
            }
            let antes = contada(&cambios, &punto.obra)?;
            if let Some(Ficha::Va(antes)) = &antes {
                // Se volvió a empezar queriendo, y sigue siendo verdad aunque ya vaya por otro sitio.
                if punto.a_proposito.is_none()
                    && antes.parte == punto.parte
                    && antes.a_proposito == Some(AProposito::Empezado)
                {
                    punto.a_proposito = antes.a_proposito;
                }
                punto.numero = antes.numero;
                if *antes == punto {
                    continue;
                }
            }
            poner(&cambios, |numero| Ficha::Va(Punto { numero, ..punto }))?;
            cuantas += 1;
        }
        cambios.commit()?;
        Ok(cuantas)
    }

    /// De esto ya no se cuenta nada, y quien lo tuviera lo olvida: se ha sabido que es de Adultos, o se ha quitado.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn callar_a_los_mios(&self, obra: &str) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        // Lo que nunca se contó no se nombra ni para olvidarlo, y olvidado una vez, ya está.
        if matches!(contada(&cambios, obra)?, Some(Ficha::Va(_))) {
            poner(&cambios, |numero| Ficha::Olvida {
                numero,
                obra: obra.to_owned(),
            })?;
        }
        cambios.commit()?;
        Ok(())
    }

    /// Lo que le falta por saber a otro, que dice tener hasta `desde`. Como mucho, un envío; detrás puede haber más.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn para_los_mios(&self, desde: u64) -> Result<Vec<Ficha>> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        let tiene = i64::try_from(desde).unwrap_or(i64::MAX);
        // Sabe de mí más que yo: esta base es una copia de antes. Lo que hay en ella él ya lo sabía, y más nuevo; lo que
        // se apunte desde ahora va por encima, o lo tomaría por viejo.
        if tiene > ultimo(&cambios)? {
            seguir_desde(&cambios, tiene.min(i64::MAX / 2))?;
        }
        let fichas = cambios
            .prepare("SELECT datos FROM mios_mio WHERE numero > ?1 ORDER BY numero LIMIT ?2")?
            .query_map(params![tiene, POR_ENVIO as i64], |f| f.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        cambios.commit()?;
        Ok(fichas
            .iter()
            .filter_map(|datos| serde_json::from_str(datos).ok())
            .collect())
    }

    /// Hasta qué número se ha guardado lo de ese aparato.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn tengo_de(&self, aparato: &str) -> Result<u64> {
        let tengo = self.db().query_row(
            "SELECT tengo FROM mios WHERE aparato = ?1",
            params![aparato],
            |f| f.get(0),
        );
        Ok(numero(tengo.optional()?.unwrap_or_default()))
    }

    /// Guarda lo que cuenta otro. Lo que no tiene sentido se tira, y lo que ya se tenía, también. Cuando vuelve ya está
    /// en el disco: solo entonces se le puede decir hasta dónde se tiene, que es lo que devuelve.
    ///
    /// # Errors
    /// Si no se puede escribir; entonces no cambia nada, y volverá a mandarlo.
    pub fn llega_de(&self, aparato: &str, fichas: &[Ficha]) -> Result<u64> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        cambios.execute(
            "INSERT OR IGNORE INTO mios (aparato) VALUES (?1)",
            params![aparato],
        )?;
        let mut tengo: i64 = cambios.query_row(
            "SELECT tengo FROM mios WHERE aparato = ?1",
            params![aparato],
            |f| f.get(0),
        )?;
        for ficha in fichas.iter().take(POR_ENVIO) {
            let Ok(n) = i64::try_from(ficha.numero()) else {
                continue;
            };
            if n <= tengo {
                continue;
            }
            // Aunque no valga, ya se ha visto: si no, la mandaría siempre.
            tengo = n;
            if !ficha.vale() {
                continue;
            }
            match ficha {
                Ficha::Va(punto) => cambios.execute(
                    "INSERT OR REPLACE INTO mios_llegado (aparato, obra, numero, cuando, datos)
                     VALUES (?1, ?2, ?3, unixepoch(), ?4)",
                    params![aparato, punto.obra, n, serde_json::to_string(punto)?],
                )?,
                Ficha::Olvida { obra, .. } => cambios.execute(
                    "DELETE FROM mios_llegado WHERE aparato = ?1 AND obra = ?2",
                    params![aparato, obra],
                )?,
            };
        }
        cambios.execute(
            "UPDATE mios SET tengo = ?2 WHERE aparato = ?1",
            params![aparato, tengo],
        )?;
        cambios.execute(
            "DELETE FROM mios_llegado WHERE aparato = ?1 AND numero <=
                (SELECT numero FROM mios_llegado WHERE aparato = ?1
                 ORDER BY numero DESC LIMIT 1 OFFSET ?2)",
            params![aparato, DE_CADA_UNO],
        )?;
        cambios.commit()?;
        Ok(numero(tengo))
    }

    /// Todo lo que han contado los otros, con lo de aquí que hace falta para elegir.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn contado_por_los_mios(&self) -> Result<Contado> {
        let db = self.db();
        let llegado = db
            .prepare("SELECT aparato, datos, cuando FROM mios_llegado ORDER BY aparato, numero")?
            .query_map([], |f| {
                Ok((f.get(0)?, f.get::<_, String>(1)?, f.get::<_, i64>(2)?))
            })?
            .collect::<rusqlite::Result<Vec<(String, _, _)>>>()?;
        let sabido = db
            .prepare(
                "SELECT obra, aparato, numero FROM mios_sabido
                 WHERE obra IN (SELECT obra FROM mios_llegado)",
            )?
            .query_map([], |f| Ok((f.get(0)?, f.get(1)?, numero(f.get(2)?))))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mia = db
            .prepare("SELECT datos FROM mios_mio WHERE obra IN (SELECT obra FROM mios_llegado)")?
            .query_map([], |f| f.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Contado {
            llegado: llegado
                .into_iter()
                .filter_map(|(de, datos, cuando)| {
                    Some((de, serde_json::from_str(&datos).ok()?, cuando))
                })
                .collect(),
            sabido,
            mia: mia
                .iter()
                .filter_map(|datos| match serde_json::from_str(datos).ok()? {
                    Ficha::Va(punto) => Some(punto),
                    Ficha::Olvida { .. } => None,
                })
                .collect(),
        })
    }

    /// Ya no es de la persona, o lo ha dicho él: se borra todo lo que llegó de él. Lo de aquí se queda.
    ///
    /// # Errors
    /// Si no se puede escribir; entonces no cambia nada.
    pub fn ya_no_es_mio(&self, aparato: &str) -> Result<()> {
        let mut db = self.db();
        let cambios = db.transaction()?;
        for tabla in ["mios_llegado", "mios_sabido", "mios"] {
            cambios.execute(
                &format!("DELETE FROM {tabla} WHERE aparato = ?1"),
                params![aparato],
            )?;
        }
        cambios.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::Mirada;
    use super::*;
    use crate::mios::{Archivo, Sitio, elegir};

    /// Un Mac con su base.
    struct Mac(&'static str, Store);

    impl Mac {
        fn nuevo(nombre: &'static str) -> Self {
            Self(nombre, Store::en_memoria().expect("base"))
        }

        /// Ve algo hasta ahí, y se apunta para contarlo.
        fn ve(&self, obra: &str, parte: &str, segundo: f64) -> bool {
            let antes = self.1.miradas().expect("lee");
            let cuando = antes.iter().map(|m| m.cuando).max().unwrap_or(0) + 1;
            let mirada = Mirada {
                obra: obra.into(),
                segundo,
                cuando,
                ..Mirada::default()
            };
            self.1.guardar_miradas(&[mirada]).expect("apunta");
            self.cuenta(obra, parte, segundo)
        }

        fn cuenta(&self, obra: &str, parte: &str, segundo: f64) -> bool {
            self.cuenta_asi(obra, parte, segundo, None)
        }

        /// Lo de los otros lo tiene delante: al apuntar lo suyo, ya lo conoce.
        fn cuenta_asi(
            &self,
            obra: &str,
            parte: &str,
            segundo: f64,
            que: Option<AProposito>,
        ) -> bool {
            let otros = self.de(obra);
            let punto = Punto {
                numero: 0,
                obra: obra.into(),
                parte: Some(parte.into()),
                sitio: Sitio::Segundo(segundo),
                archivo: Archivo::default(),
                a_proposito: que,
                sabe: otros.into_iter().map(|(de, p)| (de, p.numero)).collect(),
            };
            let salen = self.1.contar_a_los_mios(De::Miradas, vec![punto]);
            salen.expect("apunta") == 1
        }

        /// Por dónde iba una obra en cada uno de los otros.
        fn de(&self, obra: &str) -> BTreeMap<String, Punto> {
            let hay = self.1.contado_por_los_mios().expect("lee").llegado;
            let suyos = hay.into_iter().filter(|(_, p, _)| p.obra == obra);
            suyos.map(|(de, p, _)| (de, p)).collect()
        }

        /// Le cuenta a otro lo que le falta, en los envíos que hagan falta.
        fn a(&self, otro: &Self) {
            loop {
                let desde = otro.1.tengo_de(self.0).expect("lee");
                let fichas = self.1.para_los_mios(desde).expect("lee");
                if fichas.is_empty() {
                    return;
                }
                otro.1.llega_de(self.0, &fichas).expect("guarda");
            }
        }

        fn segundo_en(&self, obra: &str) -> Vec<(String, f64)> {
            let hay = self.de(obra);
            let segundo = |p: &Punto| match p.sitio {
                Sitio::Segundo(s) => s,
                Sitio::Leido { .. } => f64::NAN,
            };
            hay.iter().map(|(de, p)| (de.clone(), segundo(p))).collect()
        }
    }

    #[test]
    fn llega_una_vez_y_sin_tocar_lo_de_aqui() {
        let (a, b) = (Mac::nuevo("a"), Mac::nuevo("b"));
        b.ve("serie:silo", "1.03", 100.0);
        assert!(a.ve("serie:silo", "1.03", 750.0));
        a.ve("cine:metropolis", "", 60.0);
        a.a(&b);
        assert_eq!(b.segundo_en("serie:silo"), [("a".to_owned(), 750.0)]);
        assert_eq!(b.1.miradas().expect("lee")[0].segundo.round(), 100.0);
        // Sin nada nuevo, no hay nada que mandar; con algo, solo lo nuevo y solo lo último de cada obra.
        let desde = b.1.tengo_de("a").expect("lee");
        assert!(a.1.para_los_mios(desde).expect("lee").is_empty());
        a.ve("serie:silo", "1.03", 800.0);
        a.ve("serie:silo", "1.03", 900.0);
        assert_eq!(a.1.para_los_mios(desde).expect("lee").len(), 1);
        a.a(&b);
        assert_eq!(b.segundo_en("serie:silo"), [("a".to_owned(), 900.0)]);
    }

    #[test]
    fn lo_que_no_cambia_no_se_vuelve_a_contar_y_haber_vuelto_a_empezar_se_recuerda() {
        let (a, b) = (Mac::nuevo("a"), Mac::nuevo("b"));
        assert!(a.ve("serie:silo", "1.03", 750.0));
        assert!(!a.cuenta("serie:silo", "1.03", 750.0), "igual que antes");
        assert!(a.cuenta_asi("serie:silo", "1.03", 5.0, Some(AProposito::Empezado)));
        assert!(a.cuenta("serie:silo", "1.03", 300.0));
        a.a(&b);
        let suyo = |mac: &Mac| mac.de("serie:silo")["a"].a_proposito;
        assert_eq!(suyo(&b), Some(AProposito::Empezado));
        // Hasta que lo acaba o pasa a otro episodio.
        assert!(a.cuenta("serie:silo", "1.04", 60.0));
        a.a(&b);
        assert_eq!(suyo(&b), None);
    }

    /// Lo que no se cuenta también vale para saber qué se conocía aquí.
    #[test]
    fn se_recuerda_lo_que_ya_se_conocia_aunque_lo_de_aqui_no_salga() {
        let (a, b) = (Mac::nuevo("a"), Mac::nuevo("b"));
        a.ve("cine:x", "", 600.0);
        a.a(&b);
        assert!(!b.cuenta("cine:x", "", 60.0), "de aquí no consta");
        let sabido = b.1.contado_por_los_mios().expect("lee").sabido;
        assert_eq!(sabido, [("cine:x".to_owned(), "a".to_owned(), 1)]);
    }

    /// A un lector se le perdió lo último porque lo dio por entregado antes de estarlo.
    #[test]
    fn si_no_llega_a_guardarse_se_vuelve_a_mandar() {
        let (a, b) = (Mac::nuevo("a"), Mac::nuevo("b"));
        a.ve("serie:silo", "1.03", 750.0);
        let fichas = a.1.para_los_mios(0).expect("lee");
        // Se corta antes de guardar: b no dice tener nada, y a vuelve a mandar lo mismo.
        assert_eq!(b.1.tengo_de("a").expect("lee"), 0);
        assert_eq!(a.1.para_los_mios(0).expect("lee"), fichas);
        b.1.llega_de("a", &fichas).expect("guarda");
        // Llega dos veces, y tarde: no hace volver atrás.
        a.ve("serie:silo", "1.03", 900.0);
        a.a(&b);
        b.1.llega_de("a", &fichas).expect("otra vez");
        assert_eq!(b.segundo_en("serie:silo"), [("a".to_owned(), 900.0)]);
    }

    #[test]
    fn son_muchas_y_pasan_todas_en_varios_envios() {
        let (a, b) = (Mac::nuevo("a"), Mac::nuevo("b"));
        for n in 0..POR_ENVIO + 20 {
            a.ve(&format!("cine:{n}"), "", 60.0 + n as f64);
        }
        a.a(&b);
        let ultima = format!("cine:{}", POR_ENVIO + 19);
        assert_eq!(b.segundo_en(&ultima).len(), 1);
        assert_eq!(b.segundo_en("cine:0").len(), 1);
    }

    /// Los dos avanzan sin verse.
    #[test]
    fn los_dos_avanzan_sin_verse_y_no_se_pierde_ninguno() {
        let (a, b) = (Mac::nuevo("a"), Mac::nuevo("b"));
        a.ve("serie:silo", "1.03", 750.0);
        b.ve("serie:silo", "1.03", 1_900.0);
        a.a(&b);
        b.a(&a);
        let eligen = |mac: &Mac| {
            let mio = mac.1.para_los_mios(0).expect("lee");
            let Ficha::Va(mio) = &mio[0] else { panic!() };
            let otros = mac.de("serie:silo");
            let mut hay = vec![(mac.0, mio)];
            hay.extend(otros.iter().map(|(de, p)| (de.as_str(), p)));
            let e = elegir(&hay, Ord::cmp).expect("hay");
            (e.de.to_owned(), e.volver.map(|(de, _)| de.to_owned()))
        };
        assert_eq!(eligen(&a), ("b".into(), Some("a".into())));
        assert_eq!(eligen(&a), eligen(&b));
        // En a se sigue desde lo de b y se vuelve atrás queriendo: ya sabía lo de b, y manda.
        a.ve("serie:silo", "1.03", 300.0);
        a.a(&b);
        assert_eq!(eligen(&b), ("a".into(), None));
        assert_eq!(eligen(&a), eligen(&b));
    }

    #[test]
    fn lo_privado_y_lo_de_antes_no_se_cuentan_ni_se_nombran() {
        let a = Mac::nuevo("a");
        super::super::recuerdos::poner_mirada(
            &a.1.db(),
            &Mirada {
                obra: "cine:de-antes".into(),
                cuando: 1,
                ..Mirada::default()
            },
        )
        .expect("de antes");
        assert!(!a.cuenta("cine:de-antes", "", 60.0));
        a.ve("cine:privada", "", 60.0);
        a.1.no_sale(De::Miradas, "cine:privada").expect("privada");
        assert!(!a.cuenta("cine:privada", "", 90.0));
        assert!(!a.cuenta("cine:que-no-consta", "", 90.0));
        a.1.callar_a_los_mios("cine:nunca-contada").expect("calla");
        let sale = serde_json::to_string(&a.1.para_los_mios(0).expect("lee")).expect("escribe");
        for no in ["de-antes", "que-no-consta", "nunca-contada"] {
            assert!(!sale.contains(no), "{sale}");
        }
    }

    #[test]
    fn si_se_sabe_despues_que_no_debia_salir_el_otro_lo_olvida() {
        let (a, b) = (Mac::nuevo("a"), Mac::nuevo("b"));
        a.ve("cine:x", "", 600.0);
        a.a(&b);
        assert_eq!(b.segundo_en("cine:x").len(), 1);
        a.1.callar_a_los_mios("cine:x").expect("calla");
        a.a(&b);
        assert!(b.segundo_en("cine:x").is_empty());
    }

    #[test]
    fn al_dejar_de_ser_mio_se_borra_lo_suyo_y_solo_lo_suyo() {
        let (a, b, c) = (Mac::nuevo("a"), Mac::nuevo("b"), Mac::nuevo("c"));
        b.ve("serie:silo", "1.03", 100.0);
        a.ve("serie:silo", "1.03", 750.0);
        c.ve("serie:silo", "1.03", 800.0);
        a.a(&b);
        c.a(&b);
        b.1.ya_no_es_mio("a").expect("borra");
        assert_eq!(b.segundo_en("serie:silo"), [("c".to_owned(), 800.0)]);
        assert_eq!(b.1.miradas().expect("lee").len(), 1);
        // Si vuelve a serlo, se empieza de nuevo.
        a.a(&b);
        assert_eq!(b.segundo_en("serie:silo").len(), 2);
    }

    /// Lo viejo de un Mac restaurado de una copia no tapa lo nuevo que el otro ya sabía de él, y lo que se ve
    /// después sí se cuenta.
    #[test]
    fn un_mac_restaurado_de_una_copia_vieja_no_hace_volver_atras() {
        let (a, b) = (Mac::nuevo("a"), Mac::nuevo("b"));
        for n in 1..=9 {
            a.ve("serie:silo", "1.03", f64::from(n) * 100.0);
        }
        a.a(&b);
        let restaurado = Mac::nuevo("a");
        restaurado.ve("serie:silo", "1.02", 40.0);
        restaurado.a(&b);
        assert_eq!(b.segundo_en("serie:silo"), [("a".to_owned(), 900.0)]);
        restaurado.ve("serie:silo", "1.04", 60.0);
        restaurado.a(&b);
        assert_eq!(b.segundo_en("serie:silo"), [("a".to_owned(), 60.0)]);
    }

    #[test]
    fn lo_que_no_vale_no_se_guarda_ni_se_vuelve_a_pedir() {
        let b = Mac::nuevo("b");
        let mala = Ficha::Va(Punto {
            numero: 7,
            obra: "/Users/ana/x.mkv".into(),
            parte: None,
            sitio: Sitio::Segundo(1.0),
            archivo: Archivo::default(),
            a_proposito: None,
            sabe: BTreeMap::new(),
        });
        assert_eq!(b.1.llega_de("a", &[mala]).expect("sigue"), 7);
        assert!(b.segundo_en("/Users/ana/x.mkv").is_empty());
    }
}
