//! La lista firmada: qué versión de cada pieza está probada, con su huella.
//!
//! Son tres partes: una cabecera, la firma y un JSON. Lo firmado son los bytes exactos del JSON con el nombre
//! del formato delante, para que esa firma no valga para otra cosa.

use std::collections::BTreeMap;
use std::fmt;

use rune_update::{Ed25519Verifier, SignatureVerifier as _, VerificationKey};
use serde::{Deserialize, Serialize};
use undaload_sistema::{Arquitectura, SistemaMac, VersionMac};

use crate::MAXIMO;
use crate::pieza::{Pieza, numeros};

const CABECERA: &str = "undaload-piezas-1";

/// Las versiones que valen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lista {
    /// Va subiendo: una con un número menor que la última vista no se acepta.
    pub numero: u64,
    /// Cuándo se firmó, en segundos desde 1970.
    pub fecha: u64,
    /// Lo que vale de cada pieza, por su nombre. Las que esta versión de la app no conozca no cuentan.
    pub piezas: BTreeMap<String, Ficha>,
    /// Por qué servidores se encuentran este Mac y quien abre un enlace. Vacía, los que lleva la app.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repetidores: Vec<String>,
}

/// Por qué se cambia una pieza.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Aviso {
    /// Ha salido otra.
    #[default]
    Ninguno,
    /// La anterior tiene un fallo de seguridad: va por delante de las demás.
    Seguridad,
}

/// Lo que vale de una pieza.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ficha {
    /// Por qué hay que cambiarla.
    #[serde(default)]
    pub aviso: Aviso,
    /// Versiones que ya no valen: quien tenga una pasa a la que haya aquí, aunque sea anterior.
    #[serde(default)]
    pub retiradas: Vec<String>,
    /// Cuándo entró en la lista, en segundos desde 1970.
    #[serde(default)]
    pub desde: u64,
    /// Qué se baja según el Mac.
    pub entregas: Vec<Entrega>,
}

/// Una versión para un tipo de Mac.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entrega {
    /// La versión, como la dice su autor.
    pub version: String,
    /// `arm64`, `x86_64` o nada si vale para los dos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub procesador: Option<String>,
    /// El macOS más antiguo en el que funciona.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos: Option<String>,
    /// Lo que hay que bajar, en el orden en que lo espera quien la instala.
    pub partes: Vec<Parte>,
}

/// Un archivo de una entrega.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parte {
    /// Dirección.
    pub url: String,
    /// Lo que ocupa.
    pub bytes: u64,
    /// SHA-256 en hexadecimal.
    pub sha256: String,
}

/// Por qué no vale una lista.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rechazo {
    /// No tiene la forma esperada.
    Formato,
    /// No la hemos firmado nosotros, o se ha tocado.
    Firma,
    /// Es anterior a la última que se vio.
    Vieja,
    /// Pide algo que una lista no puede pedir, como otra web.
    Fuera(Pieza),
}

impl fmt::Display for Rechazo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Formato => f.write_str("la lista de piezas no se entiende"),
            Self::Firma => f.write_str("la firma de la lista de piezas no es la nuestra"),
            Self::Vieja => f.write_str("la lista de piezas es anterior a la que ya había"),
            Self::Fuera(p) => write!(f, "la lista pide {} de otro sitio", p.nombre()),
        }
    }
}

impl std::error::Error for Rechazo {}

/// Lo que se firma de una lista: su JSON con el formato delante.
#[must_use]
pub fn mensaje(json: &str) -> Vec<u8> {
    [CABECERA.as_bytes(), b"\0", json.as_bytes()].concat()
}

impl Lista {
    /// Junta un JSON con su firma en base64.
    #[must_use]
    pub fn sellar(json: &str, firma: &str) -> String {
        format!("{CABECERA}\n{firma}\n{json}")
    }

    /// Abre una lista firmada con alguna de esas claves.
    ///
    /// # Errors
    /// Si no la hemos firmado, no se entiende o pide algo que no puede.
    pub fn abrir(sellada: &str, claves: &[[u8; 32]]) -> Result<Self, Rechazo> {
        if sellada.len() > MAXIMO {
            return Err(Rechazo::Formato);
        }
        let mut partes = sellada.splitn(3, '\n');
        let (Some(CABECERA), Some(firma), Some(json)) =
            (partes.next(), partes.next(), partes.next())
        else {
            return Err(Rechazo::Formato);
        };
        let claves: Vec<_> = claves
            .iter()
            .copied()
            .map(VerificationKey::ed25519)
            .collect();
        // Antes de leerla: a lo que no es nuestro no se le hace caso ni para decir qué le pasa.
        Ed25519Verifier
            .verify(&claves, &mensaje(json), firma)
            .map_err(|_| Rechazo::Firma)?;
        let lista: Self = serde_json::from_str(json).map_err(|_| Rechazo::Formato)?;
        lista.revisar()?;
        Ok(lista)
    }

    /// Lo que se le exige aunque la firma sea buena: con la clave robada tampoco se puede traer nada de otra web.
    ///
    /// # Errors
    /// Con lo primero que no pueda ser.
    pub fn revisar(&self) -> Result<(), Rechazo> {
        for (id, ficha) in &self.piezas {
            let Some(pieza) = Pieza::de_id(id) else {
                continue;
            };
            for e in &ficha.entregas {
                let sana = numeros(&e.version).is_some()
                    && !e.partes.is_empty()
                    && e.partes.iter().all(|p| {
                        p.bytes > 0
                            && p.sha256.len() == 64
                            && p.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                    && e.macos
                        .as_deref()
                        .is_none_or(|m| VersionMac::parsear(m).is_some());
                if !sana {
                    return Err(Rechazo::Formato);
                }
                if !e.partes.iter().all(|p| pieza.admite(&p.url)) {
                    return Err(Rechazo::Fuera(pieza));
                }
            }
        }
        Ok(())
    }

    /// Lo que dice de una pieza.
    #[must_use]
    pub fn ficha(&self, pieza: Pieza) -> Option<&Ficha> {
        self.piezas.get(pieza.id())
    }
}

impl Ficha {
    /// La entrega para ese Mac: de las que le valen, la del macOS más nuevo.
    #[must_use]
    pub fn para(&self, mac: SistemaMac) -> Option<&Entrega> {
        let suyo = match mac.arquitectura {
            Arquitectura::Arm64 => "arm64",
            Arquitectura::X86_64 => "x86_64",
        };
        let minimo = |e: &Entrega| e.macos.as_deref().and_then(VersionMac::parsear);
        self.entregas
            .iter()
            .filter(|e| e.procesador.as_deref().is_none_or(|p| p == suyo))
            .filter(|e| minimo(e).is_none_or(|m| mac.version >= m))
            .max_by_key(|e| minimo(e))
    }
}

impl Entrega {
    /// Lo que la distingue de otra con la misma versión: a veces el autor cambia una parte sin cambiar el número.
    #[must_use]
    pub fn huella(&self) -> String {
        let todas: Vec<&str> = self.partes.iter().map(|p| &p.sha256[..16]).collect();
        todas.join("-").to_ascii_lowercase()
    }

    /// Lo que hay que bajar, en bytes.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.partes.iter().map(|p| p.bytes).sum()
    }
}

#[cfg(test)]
pub(crate) mod pruebas {
    use rune_update::packaging::manifest::{Ed25519Keypair, generate_keypair};
    use rune_update::trust::sign_message;

    use super::*;

    pub(crate) fn clave() -> Ed25519Keypair {
        generate_keypair().expect("clave")
    }

    pub(crate) fn entrega(version: &str) -> Entrega {
        Entrega {
            version: version.to_owned(),
            procesador: None,
            macos: None,
            partes: vec![Parte {
                url: format!(
                    "https://github.com/denoland/deno/releases/download/v{version}/deno.zip"
                ),
                bytes: 3,
                sha256: format!("{:0>64}", version.replace('.', "")),
            }],
        }
    }

    pub(crate) fn lista(numero: u64, version: &str) -> Lista {
        let ficha = Ficha {
            entregas: vec![entrega(version)],
            ..Ficha::default()
        };
        Lista {
            numero,
            fecha: 1_798_000_000,
            piezas: BTreeMap::from([("deno".to_owned(), ficha)]),
            repetidores: Vec::new(),
        }
    }

    pub(crate) fn firmada(lista: &Lista, clave: &Ed25519Keypair) -> String {
        let json = serde_json::to_string_pretty(lista).expect("json");
        Lista::sellar(&json, &sign_message(clave.secret_key(), &mensaje(&json)))
    }

    #[test]
    fn solo_vale_la_que_firmamos_y_sin_tocar() {
        let (una, reserva, ajena) = (clave(), clave(), clave());
        let claves = [una.public_key, reserva.public_key];
        let l = lista(4, "2.9.10");
        for buena in [&una, &reserva] {
            assert_eq!(Lista::abrir(&firmada(&l, buena), &claves), Ok(l.clone()));
        }
        let sellada = firmada(&l, &una);
        let tocada = sellada.replace("2.9.10", "2.9.11");
        assert_ne!(sellada, tocada);
        for (caso, texto, rechazo) in [
            ("otra clave", firmada(&l, &ajena), Rechazo::Firma),
            ("tocada", tocada, Rechazo::Firma),
            ("un espacio de más", format!("{sellada} "), Rechazo::Firma),
            (
                "sin cabecera",
                sellada.replacen("piezas-1", "piezas-2", 1),
                Rechazo::Formato,
            ),
            ("una página", "<html>\n\n".to_owned(), Rechazo::Formato),
            ("enorme", "x".repeat(MAXIMO + 1), Rechazo::Formato),
        ] {
            assert_eq!(Lista::abrir(&texto, &claves), Err(rechazo), "{caso}");
        }
        assert_eq!(Lista::abrir(&sellada, &[]), Err(Rechazo::Firma));
    }

    /// Una firma hecha para otra cosa con la misma clave no vale para una lista.
    #[test]
    fn la_firma_es_solo_de_la_lista() {
        let una = clave();
        let json = serde_json::to_string(&lista(1, "2.9.10")).expect("json");
        let suelta = Lista::sellar(&json, &sign_message(una.secret_key(), json.as_bytes()));
        assert_eq!(
            Lista::abrir(&suelta, &[una.public_key]),
            Err(Rechazo::Firma)
        );
    }

    #[test]
    fn ni_con_la_clave_robada_se_trae_algo_de_otra_web() {
        let una = clave();
        let abrir = |cambiar: fn(&mut Entrega)| {
            let mut l = lista(1, "2.9.10");
            let ficha = l.piezas.get_mut("deno").expect("deno");
            cambiar(&mut ficha.entregas[0]);
            Lista::abrir(&firmada(&l, &una), &[una.public_key]).err()
        };
        assert_eq!(abrir(|_| {}), None);
        assert_eq!(
            abrir(|e| e.partes[0].url = "https://malo.example/deno.zip".into()),
            Some(Rechazo::Fuera(Pieza::Deno))
        );
        for mala in [
            (|e| e.version = "../2".into()) as fn(&mut Entrega),
            |e| e.partes[0].sha256 = "corta".into(),
            |e| e.partes[0].bytes = 0,
            |e| e.partes.clear(),
            |e| e.macos = Some("nuevo".into()),
        ] {
            assert_eq!(abrir(mala), Some(Rechazo::Formato));
        }
    }

    #[test]
    fn las_piezas_que_no_conoce_no_estorban() {
        let una = clave();
        let mut l = lista(1, "2.9.10");
        let suya = l.piezas["deno"].clone();
        l.piezas.insert("la-de-manana".into(), suya);
        let leida = Lista::abrir(&firmada(&l, &una), &[una.public_key]).expect("vale");
        assert!(leida.ficha(Pieza::Deno).is_some());
    }

    #[test]
    fn cada_mac_recibe_la_suya() {
        let de = |version: &str, procesador: Option<&str>, macos: Option<&str>| Entrega {
            procesador: procesador.map(Into::into),
            macos: macos.map(Into::into),
            ..entrega(version)
        };
        let ficha = Ficha {
            entregas: vec![
                de("0.42.0", Some("arm64"), Some("15")),
                de("0.42.1", Some("arm64"), Some("27.2")),
                de("0.41.0", Some("arm64"), Some("14")),
                de("0.40.0", Some("x86_64"), Some("15")),
            ],
            ..Ficha::default()
        };
        let para = |a, v| {
            ficha
                .para(SistemaMac::nuevo(v, a))
                .map(|e| e.version.as_str())
        };
        let v = VersionMac::nueva;
        assert_eq!(para(Arquitectura::Arm64, v(27, 2, 1)), Some("0.42.1"));
        assert_eq!(para(Arquitectura::Arm64, v(26, 0, 0)), Some("0.42.0"));
        assert_eq!(para(Arquitectura::Arm64, v(14, 5, 0)), Some("0.41.0"));
        assert_eq!(para(Arquitectura::Arm64, v(13, 0, 0)), None);
        assert_eq!(para(Arquitectura::X86_64, v(27, 0, 0)), Some("0.40.0"));
    }
}
