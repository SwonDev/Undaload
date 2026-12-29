//! Firma una versión con claves que nacen y mueren aquí, para ensayar sin tocar el Llavero. No vale para publicar:
//! ninguna app las conoce.
//!
//! `firma_de_ensayo CARPETA VERSIÓN CLAVES.txt`

#![forbid(unsafe_code)]

use std::path::PathBuf;

use rune_update::packaging::manifest::{
    ManifestBuildInput, TargetArtifactInput, build_and_sign_manifest, generate_keypair,
    sha256_reader,
};
use undaload_actualizar::{APLICACION, CANAL, MANIFIESTO, PIEZA, REPOSITORIO, secuencia};

fn main() {
    let mut argumentos = std::env::args().skip(1);
    let mut otro = |que| argumentos.next().unwrap_or_else(|| panic!("falta {que}"));
    let carpeta = PathBuf::from(otro("la carpeta"));
    let (version, claves) = (otro("la versión"), otro("dónde dejar las claves"));
    let paquete = format!("Undaload-{version}-darwin-aarch64.tar.zst");
    let mut contenido = std::fs::File::open(carpeta.join(&paquete)).expect("paquete");
    let (size, checksum) = sha256_reader(&mut contenido).expect("huella");
    let par = generate_keypair().expect("clave");
    let manifiesto = build_and_sign_manifest(
        &ManifestBuildInput {
            app: APLICACION.to_owned(),
            artifact: PIEZA.to_owned(),
            channel: CANAL.to_owned(),
            sequence: secuencia(&version).expect("mayor.menor.parche"),
            version: version.clone(),
            rollout_percent: 100,
            required: false,
            notes: None,
            targets: vec![TargetArtifactInput {
                target_key: "darwin-aarch64".to_owned(),
                url: format!(
                    "https://github.com/{REPOSITORIO}/releases/download/v{version}/{paquete}"
                ),
                size,
                checksum,
                patches: Vec::new(),
            }],
        },
        Some(par.secret_key()),
    )
    .expect("manifiesto");
    std::fs::write(carpeta.join(MANIFIESTO), manifiesto).expect("manifiesto");
    std::fs::write(claves, format!("{}\n", par.public_key_hex())).expect("claves");
}
