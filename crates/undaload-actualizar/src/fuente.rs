//! El manifiesto de la última versión, con lo que `rune-update` no firma puesto a salvo.
//!
//! La firma cubre la app, la versión, su lugar en la serie, la plataforma, el tamaño y la huella del
//! paquete. No cubre las notas, la urgencia, la dirección ni el reparto por tandas: quien asalte el
//! sitio puede cambiarlos. Por eso las notas no se enseñan nunca (las novedades van dentro de la app),
//! la urgencia se ignora y la dirección tiene que ser de las publicaciones. El reparto solo puede
//! retrasar una versión, que es lo mismo que puede hacer quien borre el archivo.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rune_update::engine::UpdateEngine;
use rune_update::feed::{CheckCtx, Feed, FeedCandidate, FeedOutcome, StaticJsonFeed};
use rune_update::model::{
    DeliveryMode, InstallKind, TargetArch, TargetOs, TargetPlatform, UpdateError,
};
use rune_update::store::{MemoryUpdateStore, StoreData};
use rune_update::transport::{HttpRequest, HttpResponse, Transport, TransportError};

use crate::origen::{CANAL, Origen, PIEZA, secuencia};
use crate::registro::{Descartada, Fallida, Registro};
use crate::servicio::configurar;

/// Esta copia no va firmada con un certificado: solo la hay en el Mac de quien la compila.
pub(crate) const SIN_CERTIFICADO: &str = "esta copia va sin certificado";

/// La última versión publicada.
pub(crate) struct Fuente {
    manifiesto: StaticJsonFeed,
    paquetes: String,
    /// Donde se apunta la que no va en este Mac.
    carpeta: Option<PathBuf>,
}

impl Fuente {
    pub(crate) fn nueva(origen: &Origen) -> Self {
        Self {
            manifiesto: StaticJsonFeed::new(&origen.manifiesto)
                .with_id("undaload")
                // También descarta el formato antiguo, que no lleva firma.
                .with_require_rollout_percent(true)
                .with_expected_identity(&origen.aplicacion, PIEZA, CANAL),
            paquetes: origen.paquetes.clone(),
            carpeta: None,
        }
    }

    /// Sin ofrecer la que se apuntó en `carpeta` como que no va en este Mac, o que no se deja poner.
    pub(crate) fn sin_la_descartada(mut self, carpeta: &Path) -> Self {
        self.carpeta = Some(carpeta.to_owned());
        self
    }

    fn descartada(&self, version: &FeedCandidate) -> bool {
        let Some(carpeta) = self.carpeta.as_deref() else {
            return false;
        };
        let r = Registro::leer(carpeta);
        let descartada = r.descartada.filter(Descartada::vale).map(|d| d.huella);
        let fallida = r.fallida.filter(Fallida::descansa).map(|f| f.huella);
        let suya = version.offer.payload.as_ref().map(|p| p.checksum.to_hex());
        suya.is_some_and(|h| [descartada, fallida].contains(&Some(h)))
    }

    fn mirar(
        &self,
        mut version: FeedCandidate,
        actual: &str,
    ) -> Result<FeedCandidate, UpdateError> {
        let oferta = &mut version.offer;
        let suya = secuencia(&oferta.version);
        if suya.is_none() || suya != oferta.sequence {
            return Err(UpdateError::verification(
                "el número de la versión no cuadra con su lugar en la serie",
            ));
        }
        if suya <= secuencia(actual) {
            return Err(UpdateError::verification(
                "la versión ofrecida no es posterior a esta",
            ));
        }
        let paquete = oferta
            .payload
            .as_ref()
            .ok_or_else(|| UpdateError::format("la versión no trae paquete"))?;
        // Con `..` o una `?` se saldría de la carpeta de publicaciones sin dejar de empezar por ella.
        let resto = paquete.url.strip_prefix(&self.paquetes);
        let limpia = resto.is_some_and(|r| {
            r.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b))
                && !r.contains("..")
        });
        if !limpia || !matches!(oferta.delivery, DeliveryMode::InAppRestart) {
            return Err(UpdateError::verification(
                "el paquete no está en las publicaciones de Undaload",
            ));
        }
        oferta.notes = None;
        version.required = false;
        // Un solo paquete por plataforma: lo que no se ha comprobado aquí no se usa.
        version.fallback = None;
        version.fallback_target_key = None;
        Ok(version)
    }
}

impl Feed for Fuente {
    fn id(&self) -> &str {
        self.manifiesto.id()
    }

    fn check(&self, ctx: &CheckCtx<'_>) -> Result<FeedOutcome, UpdateError> {
        // Ni preguntar: no podría comprobar lo que llegara. Se mira aquí, que es otro hilo.
        if self.carpeta.is_some() && crate::mac::los_mios().is_none() {
            return Err(UpdateError::verification(SIN_CERTIFICADO));
        }
        match self.manifiesto.check(ctx)? {
            FeedOutcome::Available(version) => {
                let version = self.mirar(*version, ctx.current_version)?;
                Ok(if self.descartada(&version) {
                    FeedOutcome::UpToDate
                } else {
                    FeedOutcome::Available(Box::new(version))
                })
            }
            otra => Ok(otra),
        }
    }
}

/// Lo que haría la versión `actual` de la app con este manifiesto: la que instalaría, o por qué no. Con
/// esto se comprueba uno antes de publicarlo, con el mismo código que lo leerá después.
///
/// # Errors
/// Si la app lo rechazaría.
pub fn aceptaria(
    origen: &Origen,
    manifiesto: &str,
    actual: &str,
) -> Result<Option<String>, String> {
    match mirar(origen, manifiesto, actual, StoreData::default())? {
        FeedOutcome::Available(version) => Ok(Some(version.offer.version)),
        _ => Ok(None),
    }
}

fn mirar(
    origen: &Origen,
    manifiesto: &str,
    actual: &str,
    guardado: StoreData,
) -> Result<FeedOutcome, String> {
    let sin_prisa = Duration::ZERO;
    let motor = UpdateEngine::new(
        configurar(actual, origen, true, sin_prisa, sin_prisa),
        Arc::new(Fuente::nueva(origen)),
        Arc::new(Escrito(manifiesto.to_owned())),
        Arc::new(MemoryUpdateStore::new(guardado)),
    );
    let este = TargetPlatform {
        os: TargetOs::Macos,
        arch: TargetArch::Aarch64,
        install: InstallKind::MacosApp,
    };
    motor
        .check_feed_required(este, &[])
        .map_err(|e| e.to_string())
}

/// Contesta siempre lo mismo.
struct Escrito(String);

impl Transport for Escrito {
    fn get(&self, _: &HttpRequest) -> Result<HttpResponse, TransportError> {
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: Box::new(Cursor::new(self.0.clone())),
        })
    }
}

#[cfg(test)]
mod pruebas {
    use rune_update::packaging::manifest::{
        Ed25519Keypair, ManifestBuildInput, TargetArtifactInput, build_and_sign_manifest,
        generate_keypair, sha256_checksum,
    };
    use rune_update::trust::SequenceState;

    use super::*;

    const PAQUETES: &str = "https://github.com/cuenta/undaload/releases/download/";

    fn origen(claves: &[&Ed25519Keypair]) -> Origen {
        Origen {
            manifiesto: "https://github.com/cuenta/undaload/releases/latest/download/m.json".into(),
            paquetes: PAQUETES.to_owned(),
            claves: claves.iter().map(|c| c.public_key).collect(),
            aplicacion: "es.undaload.app".to_owned(),
        }
    }

    fn manifiesto(
        clave: Option<&Ed25519Keypair>,
        cambiar: impl FnOnce(&mut ManifestBuildInput),
    ) -> String {
        let mut m = ManifestBuildInput {
            app: "es.undaload.app".to_owned(),
            artifact: PIEZA.to_owned(),
            channel: CANAL.to_owned(),
            sequence: 2_000,
            version: "0.2.0".to_owned(),
            rollout_percent: 100,
            required: false,
            notes: None,
            targets: vec![TargetArtifactInput {
                target_key: "darwin-aarch64".to_owned(),
                url: format!("{PAQUETES}v0.2.0/Undaload.tar.zst"),
                size: 3,
                checksum: sha256_checksum(b"abc"),
                patches: Vec::new(),
            }],
        };
        cambiar(&mut m);
        build_and_sign_manifest(&m, clave.map(Ed25519Keypair::secret_key)).expect("manifiesto")
    }

    /// Lo que diría la app 0.1.0 al recibir `cuerpo`.
    fn mirar(origen: &Origen, cuerpo: &str, guardado: StoreData) -> Result<FeedOutcome, String> {
        super::mirar(origen, cuerpo, "0.1.0", guardado)
    }

    fn vale(r: &Result<FeedOutcome, String>) -> bool {
        matches!(r, Ok(FeedOutcome::Available(_)))
    }

    #[test]
    fn vale_lo_firmado_con_cualquiera_de_las_claves_y_nada_mas() {
        let [una, otra, ajena] = [(); 3].map(|()| generate_keypair().expect("clave"));
        let o = origen(&[&una, &otra]);
        let probar = |cuerpo: &str| mirar(&o, cuerpo, StoreData::default());
        assert!(vale(&probar(&manifiesto(Some(&una), |_| {}))));
        assert!(
            vale(&probar(&manifiesto(Some(&otra), |_| {}))),
            "la de reserva"
        );
        for (caso, cuerpo) in [
            ("otra clave", manifiesto(Some(&ajena), |_| {})),
            ("sin firma", manifiesto(None, |_| {})),
            (
                "otra app",
                manifiesto(Some(&una), |m| m.app = "es.otra.app".into()),
            ),
            (
                "otra pieza",
                manifiesto(Some(&una), |m| m.artifact = "motor".into()),
            ),
            (
                "otro canal",
                manifiesto(Some(&una), |m| m.channel = "beta".into()),
            ),
            (
                "secuencia inventada",
                manifiesto(Some(&una), |m| m.sequence = 9_000_000),
            ),
            (
                "otro sitio",
                manifiesto(Some(&una), |m| {
                    m.targets[0].url = "https://github.com/otra/cosa/a.tar.zst".into();
                }),
            ),
            (
                "se sale de la carpeta",
                manifiesto(Some(&una), |m| {
                    m.targets[0].url = format!("{PAQUETES}../../../otra/a.tar.zst");
                }),
            ),
            (
                "una de prueba",
                manifiesto(Some(&una), |m| m.version = "0.2.0-beta.1".into()),
            ),
            ("no es JSON", "<html>".to_owned()),
        ] {
            let r = probar(&cuerpo);
            assert!(r.is_err(), "{caso}: {r:?}");
        }
    }

    /// Lo firmado no se puede retocar, y lo que va sin firmar no llega a ninguna parte.
    #[test]
    fn quien_asalte_el_sitio_no_cuela_nada() {
        let clave = generate_keypair().expect("clave");
        let o = origen(&[&clave]);
        let bueno = manifiesto(Some(&clave), |_| {});
        for (que, por) in [
            ("\"version\": \"0.2.0\"", "\"version\": \"0.3.0\""),
            ("\"sequence\": 2000", "\"sequence\": 2001"),
            ("\"size\": 3", "\"size\": 4"),
            ("\"sha256\": \"ba", "\"sha256\": \"bb"),
            ("darwin-aarch64\"", "darwin-universal\""),
        ] {
            assert!(bueno.contains(que), "{que} en {bueno}");
            let r = mirar(&o, &bueno.replace(que, por), StoreData::default());
            assert!(!vale(&r), "{por}: {r:?}");
        }
        let retocado = bueno.replacen(
            "\"rollout_percent\": 100",
            "\"rollout_percent\": 100, \"required\": true, \"notes\": \"Baja esto otro\"",
            1,
        );
        let Ok(FeedOutcome::Available(v)) = mirar(&o, &retocado, StoreData::default()) else {
            panic!("lo firmado sigue valiendo");
        };
        assert!(!v.required && v.offer.notes.is_none());
    }

    #[test]
    fn nunca_se_baja_de_version() {
        let clave = generate_keypair().expect("clave");
        let o = origen(&[&clave]);
        for vieja in ["0.0.9", "0.1.0"] {
            let cuerpo = manifiesto(Some(&clave), |m| {
                m.version = vieja.to_owned();
                m.sequence = secuencia(vieja).expect("secuencia");
            });
            let r = mirar(&o, &cuerpo, StoreData::default());
            assert!(!vale(&r), "{vieja}: {r:?}");
        }
        // Vio la 0.3.0 y ahora le enseñan la 0.2.0, que también es posterior a la suya: es un manifiesto
        // viejo.
        let mut visto = StoreData::default();
        let vista = SequenceState {
            last_sequence: 3_000,
            last_digest: sha256_checksum(b"la 0.3.0").to_hex(),
        };
        visto.record_channel_sequence(CANAL, CANAL, vista);
        let r = mirar(&o, &manifiesto(Some(&clave), |_| {}), visto);
        assert!(r.is_err(), "{r:?}");
    }
}
